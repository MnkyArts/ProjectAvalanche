use std::collections::BTreeSet;
use std::fmt;
use std::marker::PhantomData;

use crate::command::{EncodeError, Endpoint, decode_response, encode_request};
use crate::error::ErrorAnswer;
use crate::locker::ContentId;
pub use crate::notifications::Frame;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(u64);

impl RequestId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    NotSignedIn,
    Connecting,
    Online,
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnlineError {
    Offline,
    TimedOut,
    Refused(ErrorAnswer),
    InvalidAnswer(String),
    UnknownRequest,
}

impl fmt::Display for OnlineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offline => write!(f, "offline"),
            Self::TimedOut => write!(f, "no answer within the timeout"),
            Self::Refused(answer) => write!(f, "refused: {answer}"),
            Self::InvalidAnswer(why) => write!(f, "invalid answer: {why}"),
            Self::UnknownRequest => write!(f, "no such request in flight"),
        }
    }
}

impl std::error::Error for OnlineError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status<T> {
    Pending,
    Ready(Result<T, OnlineError>),
}

pub trait Online: Send {
    fn state(&self) -> ConnectionState;
    fn send(&mut self, path: &'static str, body: Vec<u8>, timeout_ms: u32) -> RequestId;
    fn send_bytes(&mut self, request: BytesRequest) -> RequestId;
    fn poll(&mut self, id: RequestId) -> Status<Vec<u8>>;
    fn cancel(&mut self, id: RequestId);
    fn set_frame(&mut self, frame: Frame);
    fn take_pushed(&mut self) -> Vec<Vec<u8>>;
}

#[must_use = "a request is polled until it ends, or cancelled"]
pub struct Pending<E: Endpoint> {
    id: RequestId,
    endpoint: PhantomData<fn() -> E>,
}

impl<E: Endpoint> Pending<E> {
    pub const fn id(&self) -> RequestId {
        self.id
    }

    pub fn poll(&self, online: &mut dyn Online) -> Status<E::Response> {
        match online.poll(self.id) {
            Status::Pending => Status::Pending,
            Status::Ready(Err(error)) => Status::Ready(Err(error)),
            Status::Ready(Ok(bytes)) => match decode_response::<E>(&bytes) {
                Ok(response) => Status::Ready(Ok(response)),
                Err(error) => Status::Ready(Err(OnlineError::InvalidAnswer(error.to_string()))),
            },
        }
    }

    pub fn cancel(self, online: &mut dyn Online) {
        online.cancel(self.id);
    }
}

impl<E: Endpoint> fmt::Debug for Pending<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pending").field("path", &E::PATH).field("id", &self.id).finish()
    }
}

impl<E: Endpoint> Clone for Pending<E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E: Endpoint> Copy for Pending<E> {}

pub fn send<E: Endpoint>(online: &mut dyn Online, request: &E::Request) -> Result<Pending<E>, EncodeError> {
    let body = encode_request::<E>(request)?;
    Ok(Pending { id: online.send(E::PATH, body, E::TIMEOUT_MS), endpoint: PhantomData })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BytesMethod {
    Get,
    Post,
    Put,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BytesPath(String);

impl BytesPath {
    pub fn locker_content(id: ContentId) -> Self {
        Self(format!("{}{}", crate::locker::CONTENT_PATH, id.get()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BytesPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BytesRequest {
    pub method: BytesMethod,
    pub path: BytesPath,
    pub body: Option<Vec<u8>>,
    pub max_answer: usize,
    pub idle_ms: u32,
}

#[must_use = "a request is polled until it ends, or cancelled"]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingBytes {
    id: RequestId,
    max_answer: usize,
}

impl PendingBytes {
    pub const fn id(&self) -> RequestId {
        self.id
    }

    pub fn poll(&self, online: &mut dyn Online) -> Status<Vec<u8>> {
        match online.poll(self.id) {
            Status::Ready(Ok(bytes)) if bytes.len() > self.max_answer => {
                Status::Ready(Err(OnlineError::InvalidAnswer(format!(
                    "an answer of {} bytes where at most {} are taken",
                    bytes.len(),
                    self.max_answer
                ))))
            }
            status => status,
        }
    }

    pub fn cancel(self, online: &mut dyn Online) {
        online.cancel(self.id);
    }
}

pub fn send_bytes(online: &mut dyn Online, request: BytesRequest) -> PendingBytes {
    let max_answer = request.max_answer;
    PendingBytes { id: online.send_bytes(request), max_answer }
}

#[derive(Debug, Default)]
pub struct Offline {
    next: u64,
    unanswered: BTreeSet<RequestId>,
}

impl Offline {
    fn unanswered_request(&mut self) -> RequestId {
        let id = RequestId(self.next);
        self.next = self.next.wrapping_add(1);
        self.unanswered.insert(id);
        id
    }
}

impl Online for Offline {
    fn state(&self) -> ConnectionState {
        ConnectionState::NotSignedIn
    }

    fn send(&mut self, _path: &'static str, _body: Vec<u8>, _timeout_ms: u32) -> RequestId {
        self.unanswered_request()
    }

    fn send_bytes(&mut self, _request: BytesRequest) -> RequestId {
        self.unanswered_request()
    }

    fn poll(&mut self, id: RequestId) -> Status<Vec<u8>> {
        if self.unanswered.remove(&id) {
            Status::Ready(Err(OnlineError::Offline))
        } else {
            Status::Ready(Err(OnlineError::UnknownRequest))
        }
    }

    fn cancel(&mut self, id: RequestId) {
        self.unanswered.remove(&id);
    }

    fn set_frame(&mut self, _frame: Frame) {}

    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        Vec::new()
    }
}
