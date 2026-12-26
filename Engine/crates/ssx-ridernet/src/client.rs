use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use ssx_ridernet_proto::error::{ErrorAnswer, MAX_ERROR_BODY};
use ssx_ridernet_proto::notifications::{FRAME_HEADER, PUSHED_HEADER, Pushed};
use ureq::Agent;

use crate::https::{self, Origin, OriginError, Roots};
use crate::state::{FIRST_WAIT, Link, MAX_WAIT, State};
use crate::token::{AccessToken, TokenError, TokenRequest, TokenSource};

pub const REQUEST_TIMEOUT: Duration = Duration::from_millis(10_000);
// PORT(choice): 64 (a front-end screen asks a handful at once; the queue only bounds a caller that floods); the
// console's Blaze hub kept its own list of requests under way.
pub const QUEUE: usize = 64;
// PORT(choice): 1 MiB each (a ghost file goes by `submit_bytes` with its own bound; a command's JSON is far smaller);
// the console's Blaze frames had their own limits.
pub const MAX_BODY: usize = 1024 * 1024;
const MAX_PATH: usize = 256;
// PORT(choice): 8 threads at most (a ride's end uploads one ghost and a drop fetches its rivals' few; the cap only bounds
// a caller that floods). The console started a thread per transfer: the Locker task starts its upload worker 0x828AB090
// as a thread (0x828AB5A4-0x828AB61C), apart from the Blaze connection, so a transfer never held up a command.
pub const MAX_TRANSFERS: usize = 8;

#[derive(Clone, Debug)]
pub struct Options {
    pub timeout: Duration,
    pub queue: usize,
    pub roots: Roots,
    pub first_wait: Duration,
    pub max_wait: Duration,
    pub build: ssx_ridernet_proto::build::ClientBuild,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            timeout: REQUEST_TIMEOUT,
            queue: QUEUE,
            roots: None,
            first_wait: FIRST_WAIT,
            max_wait: MAX_WAIT,
            build: ssx_ridernet_proto::build::ClientBuild::Disc,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("not signed in")]
    SignedOut,
    #[error("offline")]
    Offline { since: Instant },
    #[error("the service cannot be reached: {0}")]
    Unreachable(String),
    #[error("no answer within the request's time")]
    TimedOut,
    #[error("the service answered {status} {}: {}", .answer.code, ssx_core::text::shown_max(&.answer.message, 200))]
    Refused { status: u16, answer: ErrorAnswer, retry_after: Option<u64> },
    #[error("the service's answer does not read: {0}")]
    Malformed(String),
    #[error("too many requests waiting")]
    Busy,
    #[error("the request cannot be made: {0}")]
    Invalid(String),
}

struct Spec {
    method: Method,
    url: String,
    body: Option<(Vec<u8>, &'static str)>,
    max_answer: usize,
    limit: Limit,
    frame: Option<String>,
}

#[derive(Clone, Copy, Debug)]
enum Limit {
    Until(Instant),
    Idle(Duration),
}

impl Limit {
    fn next_deadline(self) -> Instant {
        match self {
            Self::Until(deadline) => deadline,
            Self::Idle(idle) => Instant::now() + idle,
        }
    }
}

trait Job: Send + Sync {
    fn spec(&self) -> &Spec;
    fn cancel_flag(&self) -> Arc<AtomicBool>;
    fn cancelled(&self) -> bool;
    fn arm(&self, agent: &Agent) -> bool;
    fn disarm(&self);
    fn finish(&self, outcome: Result<Vec<u8>, Failure>, pushed: Option<Vec<u8>>);
}

struct Slot<R> {
    spec: Spec,
    cancel: Arc<AtomicBool>,
    agent: Mutex<Option<Agent>>,
    result: Mutex<Option<Result<R, Failure>>>,
    pushed: Mutex<Option<Vec<u8>>>,
    decode: fn(Vec<u8>) -> Result<R, String>,
}

impl<R> Slot<R> {
    fn new(spec: Spec, decode: fn(Vec<u8>) -> Result<R, String>) -> Self {
        Self {
            spec,
            cancel: Arc::new(AtomicBool::new(false)),
            agent: Mutex::new(None),
            result: Mutex::new(None),
            pushed: Mutex::new(None),
            decode,
        }
    }

    fn resolved(spec: Spec, failure: Failure) -> Self {
        let slot = Self::new(spec, |_| Err(String::new()));
        *slot.result.lock().unwrap_or_else(PoisonError::into_inner) = Some(Err(failure));
        slot
    }

    fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let agent = self.agent.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(agent) = agent {
            agent.shutdown();
        }
    }
}

impl<R: Send + 'static> Job for Slot<R> {
    fn spec(&self) -> &Spec {
        &self.spec
    }

    fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn arm(&self, agent: &Agent) -> bool {
        let mut held = self.agent.lock().unwrap_or_else(PoisonError::into_inner);
        if self.cancelled() {
            return false;
        }
        *held = Some(agent.clone());
        true
    }

    fn disarm(&self) {
        self.agent.lock().unwrap_or_else(PoisonError::into_inner).take();
    }

    fn finish(&self, outcome: Result<Vec<u8>, Failure>, pushed: Option<Vec<u8>>) {
        let outcome = outcome.and_then(|body| (self.decode)(body).map_err(Failure::Malformed));
        let mut result = self.result.lock().unwrap_or_else(PoisonError::into_inner);
        if result.is_none() {
            *self.pushed.lock().unwrap_or_else(PoisonError::into_inner) = pushed;
            *result = Some(outcome);
        }
    }
}

pub struct Handle<R: Send + 'static> {
    slot: Arc<Slot<R>>,
    done: bool,
}

impl<R: Send + 'static> Handle<R> {
    fn refused(method: Method, max_answer: usize, limit: Limit, failure: Failure) -> Self {
        let spec = Spec { method, url: String::new(), body: None, max_answer, limit, frame: None };
        Self { slot: Arc::new(Slot::resolved(spec, failure)), done: false }
    }

    pub fn poll(&mut self) -> Option<Result<R, Failure>> {
        if self.done {
            return None;
        }
        let taken = self.slot.result.lock().unwrap_or_else(PoisonError::into_inner).take();
        let outcome = match taken {
            Some(outcome) => outcome,
            None if matches!(self.slot.spec.limit, Limit::Until(deadline) if Instant::now() >= deadline) => {
                self.slot.cancel();
                Err(Failure::TimedOut)
            }
            None => return None,
        };
        self.done = true;
        Some(outcome)
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub(crate) fn take_pushed(&self) -> Option<Vec<u8>> {
        self.slot.pushed.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl<R: Send + 'static> Drop for Handle<R> {
    fn drop(&mut self) {
        if !self.done {
            self.slot.cancel();
        }
    }
}

fn decode_json<R: DeserializeOwned>(body: Vec<u8>) -> Result<R, String> {
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

fn keep_bytes(body: Vec<u8>) -> Result<Vec<u8>, String> {
    Ok(body)
}

pub fn valid_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/v1/") else { return false };
    path.len() <= MAX_PATH
        && path.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'.' | b'~'))
        && rest.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
}

struct Shared {
    origin: Origin,
    roots: Roots,
    timeout: Duration,
    tokens: Arc<dyn TokenSource>,
    link: Mutex<Link>,
    transfers: AtomicUsize,
    build: Option<String>,
}

impl Shared {
    fn link(&self) -> std::sync::MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Client {
    shared: Arc<Shared>,
    jobs: SyncSender<Arc<dyn Job>>,
    pub(crate) flights: crate::online::Flights,
}

impl Client {
    pub fn new(origin: &str, tokens: Arc<dyn TokenSource>) -> Result<Self, ClientError> {
        Self::with_options(origin, tokens, Options::default())
    }

    pub fn with_options(origin: &str, tokens: Arc<dyn TokenSource>, options: Options) -> Result<Self, ClientError> {
        let origin = Origin::parse(origin)?;
        if options.timeout.is_zero() || options.queue == 0 || options.first_wait.is_zero() {
            return Err(ClientError::Options);
        }
        let link = Mutex::new(Link::new(tokens.signed_in()).with_waits(options.first_wait, options.max_wait));
        let shared = Arc::new(Shared {
            origin,
            roots: options.roots,
            timeout: options.timeout,
            tokens,
            link,
            transfers: AtomicUsize::new(0),
            build: options.build.header(),
        });
        let (jobs, queue) = std::sync::mpsc::sync_channel(options.queue);
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("ridernet".into())
            .spawn(move || work(&worker, &queue))
            .map_err(|e| ClientError::Thread(e.to_string()))?;
        Ok(Self { shared, jobs, flights: crate::online::Flights::default() })
    }

    pub fn state(&self) -> State {
        let signed_in = self.shared.tokens.signed_in();
        let mut link = self.shared.link();
        if signed_in {
            link.signed_in()
        } else {
            link.signed_out()
        }
        link.state()
    }

    pub fn submit<Req: Serialize, Resp: DeserializeOwned + Send + 'static>(
        &self,
        path: &str,
        request: &Req,
    ) -> Handle<Resp> {
        self.submit_within(path, request, self.shared.timeout)
    }

    pub fn submit_within<Req: Serialize, Resp: DeserializeOwned + Send + 'static>(
        &self,
        path: &str,
        request: &Req,
        timeout: Duration,
    ) -> Handle<Resp> {
        let body = serde_json::to_vec(request).map_err(|e| Failure::Invalid(format!("the request's JSON: {e}")));
        let body = body.map(|b| Some((b, "application/json")));
        let limit = Limit::Until(Instant::now() + timeout);
        self.enqueue(Draft { method: Method::Post, path, body, max_answer: MAX_BODY, limit, frame: None }, decode_json)
    }

    pub fn submit_json_bytes(
        &self,
        path: &str,
        body: Vec<u8>,
        max_answer: usize,
        timeout: Duration,
    ) -> Handle<Vec<u8>> {
        self.submit_framed(path, body, max_answer, timeout, None)
    }

    pub(crate) fn submit_framed(
        &self,
        path: &str,
        body: Vec<u8>,
        max_answer: usize,
        timeout: Duration,
        frame: Option<String>,
    ) -> Handle<Vec<u8>> {
        let limit = Limit::Until(Instant::now() + timeout);
        let body = Ok(Some((body, "application/json")));
        self.enqueue(Draft { method: Method::Post, path, body, max_answer, limit, frame }, keep_bytes)
    }

    pub fn submit_bytes(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        max_answer: usize,
    ) -> Handle<Vec<u8>> {
        self.submit_bytes_within(method, path, body, max_answer, self.shared.timeout)
    }

    pub fn submit_bytes_within(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        max_answer: usize,
        timeout: Duration,
    ) -> Handle<Vec<u8>> {
        let body = Ok(body.map(|b| (b, "application/octet-stream")));
        let limit = Limit::Until(Instant::now() + timeout);
        self.enqueue(Draft { method, path, body, max_answer, limit, frame: None }, keep_bytes)
    }

    pub fn submit_transfer(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        max_answer: usize,
        idle: Duration,
    ) -> Handle<Vec<u8>> {
        let body = Ok(body.map(|b| (b, "application/octet-stream")));
        let draft = Draft { method, path, body, max_answer, limit: Limit::Idle(idle), frame: None };
        let slot = match self.prepare(draft, keep_bytes) {
            Ok(slot) => slot,
            Err(refused) => return refused,
        };
        if self.shared.transfers.fetch_add(1, Ordering::AcqRel) >= MAX_TRANSFERS {
            self.shared.transfers.fetch_sub(1, Ordering::AcqRel);
            return Handle::refused(slot.spec.method, slot.spec.max_answer, slot.spec.limit, Failure::Busy);
        }
        let running = Transferring(Arc::clone(&self.shared));
        let job: Arc<dyn Job> = Arc::clone(&slot) as Arc<dyn Job>;
        let spawned = std::thread::Builder::new().name("ridernet transfer".into()).spawn(move || {
            if !job.cancelled() {
                let outcome = serve(&running.0, &*job);
                if !job.cancelled() {
                    job.finish(outcome.answer, outcome.pushed);
                }
            }
            drop(running);
        });
        match spawned {
            Ok(_) => Handle { slot, done: false },
            Err(e) => Handle::refused(
                slot.spec.method,
                slot.spec.max_answer,
                slot.spec.limit,
                Failure::Unreachable(format!("no thread for the transfer: {e}")),
            ),
        }
    }

    fn enqueue<R: Send + 'static>(&self, draft: Draft<'_>, decode: fn(Vec<u8>) -> Result<R, String>) -> Handle<R> {
        let (method, max_answer, limit) = (draft.method, draft.max_answer, draft.limit);
        let slot = match self.prepare(draft, decode) {
            Ok(slot) => slot,
            Err(refused) => return refused,
        };
        let job: Arc<dyn Job> = Arc::clone(&slot) as Arc<dyn Job>;
        match self.jobs.try_send(job) {
            Ok(()) => Handle { slot, done: false },
            Err(TrySendError::Full(_)) => Handle::refused(method, max_answer, limit, Failure::Busy),
            Err(TrySendError::Disconnected(_)) => {
                Handle::refused(method, max_answer, limit, Failure::Unreachable("the client's worker ended".into()))
            }
        }
    }

    fn prepare<R: Send + 'static>(
        &self,
        draft: Draft<'_>,
        decode: fn(Vec<u8>) -> Result<R, String>,
    ) -> Result<Arc<Slot<R>>, Handle<R>> {
        let Draft { method, path, body, max_answer, limit, frame } = draft;
        let url = self.shared.origin.url(path);
        let refused = |failure| Err(Handle::refused(method, max_answer, limit, failure));
        if !valid_path(path) {
            return refused(Failure::Invalid(format!("the path {}", ssx_core::text::quoted_max(path, 80))));
        }
        let body = match body {
            Ok(Some((b, _))) if b.len() > MAX_BODY => return refused(Failure::Invalid("the body is too large".into())),
            Ok(body) => body,
            Err(failure) => return refused(failure),
        };
        let no_time = match limit {
            Limit::Until(deadline) => Instant::now() >= deadline,
            Limit::Idle(idle) => idle.is_zero(),
        };
        if no_time {
            return refused(Failure::TimedOut);
        }
        if !self.shared.tokens.signed_in() {
            self.shared.link().signed_out();
            return refused(Failure::SignedOut);
        }
        if let Err(since) = self.shared.link().gate(Instant::now()) {
            return refused(Failure::Offline { since });
        }
        Ok(Arc::new(Slot::new(Spec { method, url, body, max_answer, limit, frame }, decode)))
    }
}

struct Draft<'a> {
    method: Method,
    path: &'a str,
    body: Result<Option<(Vec<u8>, &'static str)>, Failure>,
    max_answer: usize,
    limit: Limit,
    frame: Option<String>,
}

struct Transferring(Arc<Shared>);

impl Drop for Transferring {
    fn drop(&mut self) {
        self.0.transfers.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClientError {
    #[error("the service's address: {0}")]
    Origin(#[from] OriginError),
    #[error("a request's time and the queue must be above zero")]
    Options,
    #[error("no thread for the client's worker: {0}")]
    Thread(String),
}

fn work(shared: &Shared, queue: &Receiver<Arc<dyn Job>>) {
    while let Ok(job) = queue.recv() {
        if job.cancelled() {
            continue;
        }
        let outcome = serve(shared, &*job);
        if !job.cancelled() {
            job.finish(outcome.answer, outcome.pushed);
        }
    }
}

struct Answer {
    status: u16,
    retry_after: Option<u64>,
    body: Vec<u8>,
    too_large: bool,
    pushed: Option<Vec<u8>>,
    framing: Option<String>,
}

impl Answer {
    fn new(status: u16, retry_after: Option<u64>, body: Vec<u8>) -> Self {
        Self { status, retry_after, body, too_large: false, pushed: None, framing: None }
    }
}

struct Outcome {
    answer: Result<Vec<u8>, Failure>,
    pushed: Option<Vec<u8>>,
}

fn serve(shared: &Shared, job: &dyn Job) -> Outcome {
    match reach(shared, job) {
        Ok(mut answer) => {
            let pushed = answer.pushed.take();
            Outcome { answer: judge(shared, answer), pushed }
        }
        Err(failure) => Outcome { answer: Err(failure), pushed: None },
    }
}

fn reach(shared: &Shared, job: &dyn Job) -> Result<Answer, Failure> {
    let limit = job.spec().limit;
    let deadline = limit.next_deadline();
    if Instant::now() >= deadline {
        return Err(Failure::TimedOut);
    }
    if !shared.tokens.signed_in() {
        shared.link().signed_out();
        return Err(Failure::SignedOut);
    }
    shared.link().signed_in();
    if let Err(since) = shared.link().gate(Instant::now()) {
        return Err(Failure::Offline { since });
    }
    let held = access_token(shared, false, deadline)?;
    shared.link().sending();
    let answer = exchange(shared, job, &held)?;
    drop(held);
    if answer.status == 401 {
        let fresh = access_token(shared, true, limit.next_deadline())?;
        return exchange(shared, job, &fresh);
    }
    Ok(answer)
}

fn access_token(shared: &Shared, fresh: bool, until: Instant) -> Result<AccessToken, Failure> {
    if Instant::now() >= until {
        return Err(Failure::TimedOut);
    }
    match shared.tokens.access_token(TokenRequest { fresh, until }) {
        Ok(token) => Ok(token),
        Err(TokenError::SignedOut) => {
            shared.link().signed_out();
            Err(Failure::SignedOut)
        }
        Err(TokenError::TimedOut) => Err(Failure::TimedOut),
        // PORT(choice): the client tells apart two ends of a token request. A session that ended (the account server
        // refused the refresh with `invalid_grant`: signed out, revoked, gone; or the session file names no account or
        // another one: `TokenError::SignedOut`) signs the link out. No token now (`TokenError::Unavailable`: the
        // account server not reached or not answering within its 8 s, an error answer other than `invalid_grant`, an
        // answer that does not read such as its proxy's page while it is down, a token the header cannot carry, the
        // session file busy or unreadable) ends the request as one that did not reach the service: the link
        // unreachable with the back-off, as when the service refuses the connection or does not answer, so the game's
        // status leaves 6 and the disconnect notice, the cache's reset and the reconnect route follow, and the
        // back-off's next request asks the account server again. The console asked no account server of its own: it
        // signed in to EA's servers through Xbox Live and its Blaze login, and every request went to EA's servers.
        Err(TokenError::Unavailable(why)) => {
            unreachable(shared);
            Err(Failure::Unreachable(format!("no access token: {why}")))
        }
    }
}

fn exchange(shared: &Shared, job: &dyn Job, token: &AccessToken) -> Result<Answer, Failure> {
    let spec = job.spec();
    let agent = match spec.limit {
        Limit::Until(deadline) => {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure::TimedOut);
            }
            https::agent(&shared.origin, &shared.roots, left, job.cancel_flag())
        }
        Limit::Idle(idle) => https::transfer_agent(&shared.origin, &shared.roots, idle, job.cancel_flag()),
    };
    if !job.arm(&agent) {
        return Err(Failure::TimedOut);
    }
    let result = send(&agent, spec, token, shared.build.as_deref()).and_then(|mut response| {
        let status = response.status().as_u16();
        let max = if (200..300).contains(&status) { spec.max_answer } else { MAX_ERROR_BODY };
        let retry_after = https::retry_after(&response);
        let ahead = match pushed_length(&response, spec.frame.is_some()) {
            Ok(ahead) => ahead,
            Err(why) => return Ok(Answer { framing: Some(why), ..Answer::new(status, retry_after, Vec::new()) }),
        };
        match https::read_body(&mut response, max + ahead) {
            Ok(body) if body.len() < ahead => {
                let why = "an answer shorter than the pushed part it names".to_owned();
                Ok(Answer { framing: Some(why), ..Answer::new(status, retry_after, Vec::new()) })
            }
            Ok(mut body) => {
                let rest = body.split_off(ahead);
                Ok(Answer { pushed: (ahead > 0).then_some(body), ..Answer::new(status, retry_after, rest) })
            }
            Err(https::BodyError::TooLarge(_)) if (200..300).contains(&status) => {
                Ok(Answer { too_large: true, ..Answer::new(status, retry_after, Vec::new()) })
            }
            Err(https::BodyError::Timeout) if (200..300).contains(&status) => {
                Err(ureq::Error::Timeout(ureq::Timeout::Global))
            }
            Err(why) if (200..300).contains(&status) => Err(ureq::Error::Io(std::io::Error::other(why.to_string()))),
            Err(_) => Ok(Answer::new(status, retry_after, Vec::new())),
        }
    });
    job.disarm();
    match result {
        Ok(answer) => Ok(answer),
        Err(_) if job.cancelled() => Err(Failure::TimedOut),
        Err(ureq::Error::Timeout(_)) => {
            unreachable(shared);
            Err(Failure::TimedOut)
        }
        Err(e) => {
            unreachable(shared);
            Err(Failure::Unreachable(e.to_string()))
        }
    }
}

fn send(
    agent: &Agent,
    spec: &Spec,
    token: &AccessToken,
    build: Option<&str>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let header = token.header();
    let auth = header.as_str();
    let accept = "application/json, application/octet-stream";
    match (spec.method, &spec.body) {
        (Method::Get, _) => {
            with_build(agent.get(&spec.url), build).header("authorization", auth).header("accept", accept).call()
        }
        (Method::Delete, _) => {
            with_build(agent.delete(&spec.url), build).header("authorization", auth).header("accept", accept).call()
        }
        (Method::Post, None) => with_build(agent.post(&spec.url), build).header("authorization", auth).send_empty(),
        (Method::Put, None) => with_build(agent.put(&spec.url), build).header("authorization", auth).send_empty(),
        (Method::Post, Some((body, kind))) => {
            let request =
                with_build(agent.post(&spec.url), build).header("authorization", auth).header("content-type", *kind);
            match &spec.frame {
                Some(frame) => request.header(FRAME_HEADER, frame.as_str()).send(&body[..]),
                None => request.send(&body[..]),
            }
        }
        (Method::Put, Some((body, kind))) => with_build(agent.put(&spec.url), build)
            .header("authorization", auth)
            .header("content-type", *kind)
            .send(&body[..]),
    }
}

fn with_build<B>(request: ureq::RequestBuilder<B>, build: Option<&str>) -> ureq::RequestBuilder<B> {
    match build {
        Some(value) => request.header(ssx_ridernet_proto::build::HEADER, value),
        None => request,
    }
}

fn pushed_length(response: &ureq::http::Response<ureq::Body>, framed: bool) -> Result<usize, String> {
    let mut lines = response.headers().get_all(PUSHED_HEADER).iter();
    match (lines.next(), lines.next()) {
        (None, _) => Ok(0),
        (Some(line), None) if framed => {
            Pushed::length(line.as_bytes()).ok_or_else(|| "a pushed part's length that does not read".to_owned())
        }
        (Some(_), None) => Err("a pushed part on the answer of a request that named no frame".to_owned()),
        _ => Err("more than one pushed part".to_owned()),
    }
}

fn unreachable(shared: &Shared) {
    let mut spread = [0u8; 8];
    let spread = getrandom::fill(&mut spread).map_or(0, |()| u64::from_le_bytes(spread));
    shared.link().unreachable(Instant::now(), spread);
}

fn judge(shared: &Shared, answer: Answer) -> Result<Vec<u8>, Failure> {
    if let Some(why) = answer.framing {
        shared.link().reached();
        return Err(Failure::Malformed(why));
    }
    let said = ErrorAnswer::from_json(&answer.body);
    match answer.status {
        200..=299 => {
            shared.link().reached();
            if answer.too_large {
                return Err(Failure::Malformed("the answer is longer than the request takes".into()));
            }
            Ok(answer.body)
        }
        502 | 504 => {
            unreachable(shared);
            Err(Failure::Unreachable(format!("its proxy answered {}", answer.status)))
        }
        503 if said.is_err() => {
            unreachable(shared);
            Err(Failure::Unreachable("its proxy answered 503".into()))
        }
        status => {
            shared.link().reached();
            match said {
                Ok(said) if said.status() == status => {
                    if let Some(suspension) = &said.suspension {
                        shared.tokens.suspended(suspension);
                    }
                    Err(Failure::Refused { status, answer: said, retry_after: answer.retry_after })
                }
                Ok(said) => Err(Failure::Malformed(format!("HTTP {status} with the code {}", said.code))),
                Err(e) => Err(Failure::Malformed(format!(
                    "HTTP {status} without the service's error answer ({})",
                    ssx_core::text::shown_max(&e.to_string(), 200)
                ))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Unreached(AtomicUsize);

    impl TokenSource for Unreached {
        fn signed_in(&self) -> bool {
            true
        }
        fn access_token(&self, _: TokenRequest) -> Result<AccessToken, TokenError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(TokenError::Unavailable("the account server cannot be reached".into()))
        }
    }

    #[test]
    fn a_request_out_of_time_asks_for_no_token_and_leaves_the_link() {
        let tokens = Arc::new(Unreached(AtomicUsize::new(0)));
        let shared = Shared {
            origin: Origin::parse("http://127.0.0.1:9").expect("an origin"),
            roots: None,
            timeout: REQUEST_TIMEOUT,
            tokens: tokens.clone(),
            link: Mutex::new(Link::new(true)),
            transfers: AtomicUsize::new(0),
            build: None,
        };
        let now = Instant::now();
        assert_eq!(access_token(&shared, true, now).err(), Some(Failure::TimedOut));
        assert_eq!((tokens.0.load(Ordering::SeqCst), shared.link().state()), (0, State::Connecting));
        assert!(matches!(access_token(&shared, true, now + Duration::from_secs(10)), Err(Failure::Unreachable(_))));
        assert_eq!(tokens.0.load(Ordering::SeqCst), 1);
        assert!(matches!(shared.link().state(), State::Unreachable { .. }));
    }

    struct Late;

    impl TokenSource for Late {
        fn signed_in(&self) -> bool {
            true
        }
        fn access_token(&self, _: TokenRequest) -> Result<AccessToken, TokenError> {
            Err(TokenError::TimedOut)
        }
    }

    #[test]
    fn a_source_out_of_time_ends_the_request_out_of_time_and_leaves_the_link() {
        let shared = Shared {
            origin: Origin::parse("http://127.0.0.1:9").expect("an origin"),
            roots: None,
            timeout: REQUEST_TIMEOUT,
            tokens: Arc::new(Late),
            link: Mutex::new(Link::new(true)),
            transfers: AtomicUsize::new(0),
            build: None,
        };
        let until = Instant::now() + Duration::from_secs(10);
        for fresh in [false, true] {
            assert_eq!(access_token(&shared, fresh, until).err(), Some(Failure::TimedOut), "not an outage");
            assert_eq!(shared.link().state(), State::Connecting, "the link as it is");
        }
    }

    #[derive(Default)]
    struct Told(Mutex<Vec<ssx_ridernet_proto::Suspension>>);

    impl TokenSource for Told {
        fn signed_in(&self) -> bool {
            true
        }
        fn access_token(&self, _: TokenRequest) -> Result<AccessToken, TokenError> {
            Err(TokenError::TimedOut)
        }
        fn suspended(&self, suspension: &ssx_ridernet_proto::Suspension) {
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(suspension.clone());
        }
    }

    #[test]
    fn a_suspended_accounts_refusal_tells_the_session_its_suspension() {
        let tokens = Arc::new(Told::default());
        let shared = Shared {
            origin: Origin::parse("http://127.0.0.1:9").expect("an origin"),
            roots: None,
            timeout: REQUEST_TIMEOUT,
            tokens: tokens.clone(),
            link: Mutex::new(Link::new(true)),
            transfers: AtomicUsize::new(0),
            build: None,
        };
        let answer = |said: ErrorAnswer| Answer {
            status: said.status(),
            retry_after: None,
            body: said.to_json().expect("writes"),
            too_large: false,
            pushed: None,
            framing: None,
        };
        let suspension = ssx_ridernet_proto::Suspension { reason: "boards".into(), until: Some(1_798_859_045) };
        let banned = ErrorAnswer::suspended(suspension.clone(), "the account is suspended");
        assert!(matches!(judge(&shared, answer(banned)), Err(Failure::Refused { status: 422, .. })));
        let other = ErrorAnswer::new(ssx_ridernet_proto::Refusal::Forbidden, "muted");
        assert!(matches!(judge(&shared, answer(other)), Err(Failure::Refused { status: 403, .. })));
        assert_eq!(*tokens.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner), [suspension]);
    }
}
