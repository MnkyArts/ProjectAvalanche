use core::time::Duration;
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use zeroize::Zeroizing;

use crate::error::AuthError;

pub(crate) const CALLBACK_PATH: &str = "/callback";
pub(crate) const MAX_CONNECTIONS: usize = 8;
pub(crate) const CONNECTION_TIME: Duration = Duration::from_secs(10);
pub(crate) const MAX_REFUSED: usize = 64;
const POLL: Duration = Duration::from_millis(50);

pub(crate) enum Callback {
    Code(Zeroizing<String>),
    Error { error: String, description: Option<String> },
}

pub(crate) enum Outcome {
    Dropped,
    Refused,
    Final(Result<Callback, AuthError>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Launcher,
    Game,
}

pub(crate) struct Expect {
    pub state: String,
    pub issuer: String,
    pub port: u16,
    pub program: Program,
}

pub(crate) struct Listener {
    listener: TcpListener,
    port: u16,
}

struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Listener {
    pub fn bind() -> Result<Listener, AuthError> {
        let failed = |e: std::io::Error| AuthError::Loopback(format!("no port could be opened: {e}"));
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        Ok(Listener { listener, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}{CALLBACK_PATH}", self.port)
    }

    pub fn wait(&self, expect: Expect, deadline: Instant, cancel: &AtomicBool) -> Result<Callback, AuthError> {
        let expect = Arc::new(expect);
        let (tx, rx) = mpsc::channel::<Outcome>();
        let active = Arc::new(AtomicUsize::new(0));
        let mut refused = 0usize;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(AuthError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(AuthError::TimedOut);
            }
            for _ in 0..=MAX_CONNECTIONS {
                match self.listener.accept() {
                    Ok((stream, _)) => self.start(stream, &expect, &tx, &active),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                    Err(e)
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::Interrupted
                                | std::io::ErrorKind::ConnectionAborted
                                | std::io::ErrorKind::ConnectionReset
                        ) => {}
                    Err(e) => return Err(AuthError::Loopback(format!("the port stopped taking connections: {e}"))),
                }
            }
            match rx.recv_timeout(POLL) {
                Ok(Outcome::Final(result)) => return result,
                Ok(Outcome::Refused) => {
                    refused += 1;
                    if refused >= MAX_REFUSED {
                        return Err(AuthError::Loopback(format!(
                            "{MAX_REFUSED} requests came that were not the account server's answer to this sign-in"
                        )));
                    }
                }
                Ok(Outcome::Dropped) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {}
            }
        }
    }

    fn start(&self, stream: TcpStream, expect: &Arc<Expect>, tx: &mpsc::Sender<Outcome>, active: &Arc<AtomicUsize>) {
        if active.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
            active.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        let slot = Slot(Arc::clone(active));
        let (expect, tx) = (Arc::clone(expect), tx.clone());
        let _ = std::thread::Builder::new().name("ridernet-redirect".into()).spawn(move || {
            let _slot = slot;
            let _ = tx.send(serve(stream, &expect));
        });
    }
}

pub(crate) const MAX_REQUEST_LINE: usize = 8 * 1024;
pub(crate) const MAX_HEADER_LINE: usize = 8 * 1024;
pub(crate) const MAX_HEAD: usize = 32 * 1024;
pub(crate) const MAX_HEADER_LINES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Received,
    NotSignedIn,
    Refused,
    NotFound,
    MethodNotAllowed,
    UriTooLong,
    HeadTooLarge,
    BadRequest,
}

impl Page {
    fn status(self) -> &'static str {
        match self {
            Page::Received | Page::NotSignedIn => "200 OK",
            Page::Refused | Page::BadRequest => "400 Bad Request",
            Page::NotFound => "404 Not Found",
            Page::MethodNotAllowed => "405 Method Not Allowed",
            Page::UriTooLong => "414 URI Too Long",
            Page::HeadTooLarge => "431 Request Header Fields Too Large",
        }
    }

    // PORT(choice): the loopback page names the program the sign-in was started in — "Go back to the launcher" for
    // the launcher's Account section, "Go back to the game" for the game's sign-in at RiderNet's gate — in English as
    // the launcher's pages are; the console signed in to Xbox Live through its own guide, outside the game, and had no
    // such page.
    fn words(self, program: Program) -> (&'static str, &'static str) {
        match (self, program) {
            (Page::Received, Program::Launcher) => (
                "Project Avalanche has your sign-in",
                "Go back to the launcher: it finishes signing you in to RiderNet. You can close this tab.",
            ),
            (Page::Received, Program::Game) => (
                "Project Avalanche has your sign-in",
                "Go back to the game: it finishes signing you in to RiderNet. You can close this tab.",
            ),
            (Page::NotSignedIn, Program::Launcher) => (
                "Not signed in",
                "The sign-in did not finish. Go back to the launcher, which says why, and sign in again from there.",
            ),
            (Page::NotSignedIn, Program::Game) => (
                "Not signed in",
                "The sign-in did not finish. Go back to the game, which says why, and sign in again from there.",
            ),
            (_, Program::Launcher) => (
                "Not a sign-in",
                "This address on your computer belongs to Project Avalanche's sign-in and takes only the account \
                 server's answer to it. Go back to the launcher.",
            ),
            (_, Program::Game) => (
                "Not a sign-in",
                "This address on your computer belongs to Project Avalanche's sign-in and takes only the account \
                 server's answer to it. Go back to the game.",
            ),
        }
    }
}

pub(crate) fn response(page: Page, program: Program) -> Vec<u8> {
    let (title, text) = page.words(program);
    let body = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title><style>\
         body{{font-family:system-ui,sans-serif;background:#0b1016;color:#e8eef4;display:flex;align-items:center;\
         justify-content:center;height:100vh;margin:0}}main{{max-width:32em;padding:2em}}h1{{font-size:1.4em}}\
         </style></head><body><main>\
         <h1>{title}</h1><p>{text}</p></main></body></html>\n"
    );
    let allow = if page == Page::MethodNotAllowed { "Allow: GET\r\n" } else { "" };
    let mut out = format!(
        "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         Connection: close\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
         Referrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\n{allow}\r\n",
        page.status(),
        body.len()
    )
    .into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

enum Unread {
    Gone,
    TooLong(Page),
}

fn serve(mut stream: TcpStream, expect: &Expect) -> Outcome {
    let deadline = Instant::now() + CONNECTION_TIME;
    if stream.set_nonblocking(false).is_err() {
        return Outcome::Dropped;
    }
    let (page, outcome) = match read_head(&mut stream, deadline) {
        Ok(head) => judge(&head, expect),
        Err(Unread::Gone) => return Outcome::Dropped,
        Err(Unread::TooLong(page)) => (page, Outcome::Refused),
    };
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = stream.write_all(&response(page, expect.program)).and_then(|()| stream.flush());
    let _ = stream.shutdown(Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut rest = [0u8; 4096];
    for _ in 0..16 {
        match stream.read(&mut rest) {
            Ok(n) if n > 0 => {}
            _ => break,
        }
    }
    outcome
}

fn read_head(stream: &mut TcpStream, deadline: Instant) -> Result<Zeroizing<Vec<u8>>, Unread> {
    let mut head = Zeroizing::new(Vec::with_capacity(2048));
    let mut chunk = Zeroizing::new([0u8; 2048]);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return Err(Unread::Gone);
        }
        let n = match stream.read(&mut chunk[..]) {
            Ok(0) => return Err(Unread::Gone),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(Unread::Gone),
        };
        let from = head.len().saturating_sub(3);
        head.extend_from_slice(&chunk[..n]);
        let line_end = find(&head, b"\r\n", 0);
        if line_end.unwrap_or(head.len()) > MAX_REQUEST_LINE {
            return Err(Unread::TooLong(Page::UriTooLong));
        }
        if let Some(end) = find(&head, b"\r\n\r\n", from) {
            if end > MAX_HEAD {
                return Err(Unread::TooLong(Page::HeadTooLarge));
            }
            head.truncate(end);
            return Ok(head);
        }
        if head.len() > MAX_HEAD {
            return Err(Unread::TooLong(Page::HeadTooLarge));
        }
    }
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

pub(crate) const MAX_PAIRS: usize = 32;
const MAX_PAIR_BYTES: usize = 4096;
const MAX_CODE_BYTES: usize = 2048;
const MAX_ERROR_BYTES: usize = 1024;

pub(crate) fn judge(head: &[u8], expect: &Expect) -> (Page, Outcome) {
    let refused = |page: Page| (page, Outcome::Refused);
    let Some(lines) = lines_of(head) else { return refused(Page::BadRequest) };
    let Some((request, headers)) = lines.split_first() else { return refused(Page::BadRequest) };
    if !request.iter().all(|&b| b == b' ' || b.is_ascii_graphic()) {
        return refused(Page::BadRequest);
    }
    let parts: Vec<&[u8]> = request.split(|&b| b == b' ').collect();
    let [method, target, version] = parts.as_slice() else { return refused(Page::BadRequest) };
    if *version != b"HTTP/1.1" && *version != b"HTTP/1.0" {
        return refused(Page::BadRequest);
    }
    if *method != b"GET" {
        return refused(Page::MethodNotAllowed);
    }
    if !header_lines_ok(headers, expect.port) {
        return refused(Page::BadRequest);
    }
    let (path, query) = match target.iter().position(|&b| b == b'?') {
        Some(at) => (&target[..at], Some(&target[at + 1..])),
        None => (*target, None),
    };
    if target.contains(&b'#') {
        return refused(Page::BadRequest);
    }
    if path != CALLBACK_PATH.as_bytes() {
        return refused(Page::NotFound);
    }
    let Some(found) = query.and_then(parse_query) else { return refused(Page::Refused) };
    let ours = found.state.as_deref().is_some_and(|s| {
        use subtle::ConstantTimeEq as _;
        bool::from(expect.state.as_bytes().ct_eq(s.as_bytes()))
    });
    if !ours {
        return refused(Page::Refused);
    }
    let malformed = |why: &str| (Page::NotSignedIn, Outcome::Final(Err(AuthError::Malformed(why.into()))));
    if found.iss.as_deref().is_some_and(|iss| iss != expect.issuer) {
        return malformed("its redirect names another issuer (iss)");
    }
    match (found.code, found.error) {
        (Some(code), None) => {
            if code.is_empty() || code.len() > MAX_CODE_BYTES || !code.bytes().all(|b| b.is_ascii_graphic()) {
                return malformed("its redirect's code is empty, too long or of other characters");
            }
            (Page::Received, Outcome::Final(Ok(Callback::Code(code))))
        }
        (None, Some(error)) => {
            let fine = |t: &str| t.len() <= MAX_ERROR_BYTES && t.bytes().all(|b| (0x20..=0x7E).contains(&b));
            if error.is_empty() || !fine(&error) || found.description.as_deref().is_some_and(|d| !fine(d)) {
                return malformed("its redirect's error is not of OAuth's characters or too long");
            }
            (Page::NotSignedIn, Outcome::Final(Ok(Callback::Error { error, description: found.description })))
        }
        (Some(_), Some(_)) => malformed("its redirect carries a code and an error"),
        (None, None) => malformed("its redirect carries neither a code nor an error"),
    }
}

fn lines_of(head: &[u8]) -> Option<Vec<&[u8]>> {
    let mut lines = Vec::new();
    let mut rest = head;
    loop {
        let (line, next) = match find(rest, b"\r\n", 0) {
            Some(at) => (&rest[..at], Some(&rest[at + 2..])),
            None => (rest, None),
        };
        if line.iter().any(|&b| b == b'\r' || b == b'\n') || lines.len() > MAX_HEADER_LINES {
            return None;
        }
        lines.push(line);
        match next {
            Some(next) => rest = next,
            None => return Some(lines),
        }
    }
}

fn header_lines_ok(lines: &[&[u8]], port: u16) -> bool {
    let host = format!("127.0.0.1:{port}");
    let mut hosts = 0usize;
    if lines.len() > MAX_HEADER_LINES {
        return false;
    }
    for &line in lines {
        if line.len() > MAX_HEADER_LINE {
            return false;
        }
        let Some(colon) = line.iter().position(|&b| b == b':') else { return false };
        let (name, value) = (&line[..colon], &line[colon + 1..]);
        let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
        if name.is_empty() || !name.iter().all(|&b| token(b)) {
            return false;
        }
        if value.iter().any(|&b| (b < 0x20 && b != b'\t') || b == 0x7F) {
            return false;
        }
        if name.eq_ignore_ascii_case(b"host") {
            hosts += 1;
            if value.trim_ascii() != host.as_bytes() {
                return false;
            }
        }
    }
    hosts == 1
}

#[derive(Default)]
struct Found {
    code: Option<Zeroizing<String>>,
    state: Option<String>,
    error: Option<String>,
    description: Option<String>,
    iss: Option<String>,
}

fn parse_query(query: &[u8]) -> Option<Found> {
    let mut found = Found::default();
    let mut seen_uri = false;
    for (i, pair) in query.split(|&b| b == b'&').enumerate() {
        if i >= MAX_PAIRS || pair.is_empty() {
            return None;
        }
        let (key, value) = match pair.iter().position(|&b| b == b'=') {
            Some(at) => (&pair[..at], &pair[at + 1..]),
            None => (pair, &b""[..]),
        };
        let key = decode(key)?;
        let value = decode(value)?;
        let once = |slot: &mut Option<String>, value: String| slot.replace(value).is_none();
        let fresh = match key.as_str() {
            "code" => found.code.replace(Zeroizing::new(value)).is_none(),
            "state" => once(&mut found.state, value),
            "error" => once(&mut found.error, value),
            "error_description" => once(&mut found.description, value),
            "iss" => once(&mut found.iss, value),
            "error_uri" => !std::mem::replace(&mut seen_uri, true),
            _ => true,
        };
        if !fresh {
            return None;
        }
    }
    Some(found)
}

fn decode(text: &[u8]) -> Option<String> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len()));
    let mut bytes = text.iter();
    while let Some(&b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let hex = |b: Option<&u8>| b.and_then(|&b| (b as char).to_digit(16));
                let (hi, lo) = (hex(bytes.next())?, hex(bytes.next())?);
                u8::try_from(hi * 16 + lo).ok()?
            }
            b => b,
        });
        if out.len() > MAX_PAIR_BYTES {
            return None;
        }
    }
    String::from_utf8(std::mem::take(&mut *out)).ok()
}
