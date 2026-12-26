use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use ssx_ridernet_proto::online::{self, BytesMethod, BytesPath, BytesRequest, ConnectionState, Online, OnlineError};
use ssx_ridernet_proto::{ErrorAnswer, Refusal, Status};

use super::{connection_state, online_error};
use crate::{AccessToken, Client, Failure, State, TokenError, TokenRequest, TokenSource};

struct Fixed(bool);

impl TokenSource for Fixed {
    fn signed_in(&self) -> bool {
        self.0
    }
    fn access_token(&self, _: TokenRequest) -> Result<AccessToken, TokenError> {
        AccessToken::new("tok.en".into()).ok_or(TokenError::SignedOut)
    }
}

struct Seen {
    head: String,
    body: Vec<u8>,
}

fn server(answers: Vec<(u16, Vec<u8>)>) -> (String, Receiver<Seen>) {
    server_with(answers.into_iter().map(|(status, body)| (status, String::new(), body)).collect())
}

fn server_with(answers: Vec<(u16, String, Vec<u8>)>) -> (String, Receiver<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let origin = format!("http://{}", listener.local_addr().expect("its address"));
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for (status, headers, body) in answers {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let mut read = Vec::new();
            let mut chunk = [0u8; 4096];
            let end = loop {
                let n = stream.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    return;
                }
                read.extend_from_slice(&chunk[..n]);
                if let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                    break end;
                }
            };
            let head = String::from_utf8_lossy(&read[..end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            let mut sent = read[end + 4..].to_vec();
            while sent.len() < length {
                let n = stream.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                sent.extend_from_slice(&chunk[..n]);
            }
            let length = body.len();
            let reply =
                format!("HTTP/1.1 {status} X\r\ncontent-length: {length}\r\n{headers}connection: close\r\n\r\n");
            let _ = stream.write_all(reply.as_bytes()).and_then(|()| stream.write_all(&body));
            let _ = tx.send(Seen { head, body: sent });
        }
    });
    (origin, rx)
}

fn end_of(client: &mut Client, id: ssx_ridernet_proto::RequestId) -> Result<Vec<u8>, OnlineError> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Status::Ready(outcome) = Online::poll(client, id) {
            return outcome;
        }
        assert!(Instant::now() < until, "no end within 5 s");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn content(n: i32) -> BytesPath {
    BytesPath::locker_content(ssx_ridernet_proto::locker::ContentId::new(n).expect("an id"))
}

#[test]
fn a_command_goes_as_json_and_a_file_as_bytes() {
    let refusal = ErrorAnswer::new(Refusal::NotFound, "no such ghost").to_json().expect("an error answer");
    let answers =
        vec![(200, b"{\"n\":1}".to_vec()), (200, Vec::new()), (200, vec![7; 9]), (404, refusal), (200, vec![1; 3])];
    let (origin, seen) = server(answers);
    let mut client = Client::new(&origin, Arc::new(Fixed(true))).expect("a client");
    let id = client.send("/v1/notifications", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Ok(b"{\"n\":1}".to_vec()));
    let s = seen.recv().expect("the command");
    assert!(s.head.starts_with("post /v1/notifications http/1.1"), "{}", s.head);
    assert!(s.head.contains("content-type: application/json") && s.head.contains("authorization: bearer tok.en"));
    assert_eq!(s.body, b"{}");
    let put = BytesRequest {
        method: BytesMethod::Put,
        path: content(5),
        body: Some(vec![9; 20]),
        max_answer: 0,
        idle_ms: 30_000,
    };
    let id = client.send_bytes(put);
    assert_eq!(end_of(&mut client, id), Ok(Vec::new()));
    let s = seen.recv().expect("the upload");
    assert!(s.head.starts_with("put /v1/locker/content/5 http/1.1"), "{}", s.head);
    assert!(s.head.contains("content-type: application/octet-stream"));
    assert_eq!(s.body, vec![9; 20]);
    let get =
        |max| BytesRequest { method: BytesMethod::Get, path: content(5), body: None, max_answer: max, idle_ms: 30_000 };
    let id = client.send_bytes(get(8));
    assert!(matches!(end_of(&mut client, id), Err(OnlineError::InvalidAnswer(_))), "9 bytes where 8 are taken");
    let id = client.send_bytes(get(8));
    match end_of(&mut client, id) {
        Err(OnlineError::Refused(answer)) => assert_eq!(answer.status(), 404),
        other => panic!("not the refusal: {other:?}"),
    }
    let pending = online::send_bytes(&mut client, get(3));
    assert_eq!(end_of(&mut client, pending.id()), Ok(vec![1; 3]));
    assert_eq!((client.in_flight(), Online::state(&client)), (0, ConnectionState::Online));
}

#[test]
fn signed_out_requests_end_offline_without_the_network_and_ids_end_once() {
    let mut client = Client::new("http://127.0.0.1:9", Arc::new(Fixed(false))).expect("a client");
    assert_eq!(Online::state(&client), ConnectionState::NotSignedIn);
    let id = client.send("/v1/notifications", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Err(OnlineError::Offline));
    assert_eq!(Online::poll(&mut client, id), Status::Ready(Err(OnlineError::UnknownRequest)));
    let id = client.send("/v1/notifications", b"{}".to_vec(), 10_000);
    client.cancel(id);
    assert_eq!(Online::poll(&mut client, id), Status::Ready(Err(OnlineError::UnknownRequest)));
    assert_eq!(client.in_flight(), 0);
}

#[test]
fn the_states_and_failures_map_to_what_the_game_sees() {
    let now = Instant::now();
    assert_eq!(connection_state(State::SignedOut), ConnectionState::NotSignedIn);
    assert_eq!(connection_state(State::Connecting), ConnectionState::Connecting);
    assert_eq!(connection_state(State::Online), ConnectionState::Online);
    assert_eq!(connection_state(State::Unreachable { since: now, retry_at: now }), ConnectionState::Unreachable);
    for offline in
        [Failure::SignedOut, Failure::Offline { since: now }, Failure::Unreachable("x".into()), Failure::Busy]
    {
        assert_eq!(online_error(offline), OnlineError::Offline);
    }
    assert_eq!(online_error(Failure::TimedOut), OnlineError::TimedOut);
    let answer = ErrorAnswer::new(Refusal::Forbidden, "no");
    let refused = Failure::Refused { status: 403, answer: answer.clone(), retry_after: None };
    assert_eq!(online_error(refused), OnlineError::Refused(answer));
    assert_eq!(online_error(Failure::Malformed("m".into())), OnlineError::InvalidAnswer("m".into()));
    assert!(matches!(online_error(Failure::Invalid("p".into())), OnlineError::InvalidAnswer(w) if w.contains('p')));
}

fn end_with_parts(client: &mut Client, id: ssx_ridernet_proto::RequestId) -> (Result<Vec<u8>, OnlineError>, usize) {
    let until = Instant::now() + Duration::from_secs(5);
    let mut parts = 0;
    loop {
        parts += client.take_pushed().len();
        if let Status::Ready(outcome) = Online::poll(client, id) {
            return (outcome, parts);
        }
        assert!(Instant::now() < until, "no end within 5 s");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_command_names_the_frame_and_its_answer_waits_for_the_part_pushed_ahead_of_it() {
    use ssx_ridernet_proto::notifications::{Frame, Notification, Pushed, Queued};
    let told = Notification::ReportResult(ssx_ridernet_proto::gamereporting::ResultNotification { error: 0 });
    let part = Pushed { items: vec![Queued { seq: 10, notification: told }] }.to_json().expect("written");
    let framed = |body: &[u8]| [&part[..], body].concat();
    let ahead = format!("ridernet-pushed: {}\r\n", part.len());
    let refusal = ErrorAnswer::new(Refusal::NotFound, "none").to_json().expect("an error answer");
    let answers = vec![
        (200, ahead.clone(), framed(b"{\"a\":1}")),
        (200, String::new(), b"{}".to_vec()),
        (404, ahead.clone(), framed(&refusal)),
        (200, String::new(), b"{\"b\":2}".to_vec()),
    ];
    let (origin, seen) = server_with(answers);
    let mut client = Client::new(&origin, Arc::new(Fixed(true))).expect("a client");
    client.set_frame(Frame { connection: 5, ack: 9 });
    let id = client.send("/v1/activityfeed/peekWhileOut", b"{}".to_vec(), 10_000);
    let until = Instant::now() + Duration::from_secs(5);
    let mut parts = Vec::new();
    while parts.is_empty() {
        assert_eq!(Online::poll(&mut client, id), Status::Pending, "not before its part was taken");
        parts = client.take_pushed();
        assert!(Instant::now() < until, "no part within 5 s");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(parts, std::slice::from_ref(&part));
    assert_eq!(Online::poll(&mut client, id), Status::Ready(Ok(b"{\"a\":1}".to_vec())));
    let s = seen.recv().expect("the command");
    assert!(s.head.contains("ridernet-frame: 5 9"), "{}", s.head);
    let id = client.send("/v1/notifications", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Ok(b"{}".to_vec()));
    assert!(!seen.recv().expect("the poll").head.contains("ridernet-frame"));
    let id = client.send("/v1/activityfeed/withdraw", b"{}".to_vec(), 10_000);
    match end_with_parts(&mut client, id) {
        (Err(OnlineError::Refused(answer)), 1) => assert_eq!(answer.status(), 404),
        other => panic!("not the refusal with its part: {other:?}"),
    }
    let _ = seen.recv();
    client.set_frame(Frame { connection: 0, ack: 9 });
    let id = client.send("/v1/activityfeed/peekWhileOut", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Ok(b"{\"b\":2}".to_vec()));
    assert!(!seen.recv().expect("the command").head.contains("ridernet-frame"));
}

#[test]
fn a_pushed_part_that_cannot_be_told_from_its_answer_makes_the_answer_malformed() {
    use ssx_ridernet_proto::notifications::Frame;
    let answers = vec![
        (200, "ridernet-pushed: 2\r\n".to_owned(), b"{}{}".to_vec()),
        (200, "ridernet-pushed: 9\r\n".to_owned(), b"{}".to_vec()),
        (200, "ridernet-pushed: 2\r\nridernet-pushed: 2\r\n".to_owned(), b"{}{}".to_vec()),
        (200, "ridernet-pushed: 0\r\n".to_owned(), b"{}".to_vec()),
        (200, "ridernet-pushed: 2x\r\n".to_owned(), b"{}{}".to_vec()),
        (200, "ridernet-pushed: 819201\r\n".to_owned(), b"{}{}".to_vec()),
    ];
    let count = answers.len();
    let (origin, _seen) = server_with(answers);
    let mut client = Client::new(&origin, Arc::new(Fixed(true))).expect("a client");
    let id = client.send("/v1/activityfeed/peekWhileOut", b"{}".to_vec(), 10_000);
    assert!(matches!(end_with_parts(&mut client, id), (Err(OnlineError::InvalidAnswer(_)), 0)));
    client.set_frame(Frame { connection: 1, ack: 0 });
    for n in 1..count {
        let id = client.send("/v1/activityfeed/peekWhileOut", b"{}".to_vec(), 10_000);
        let end = end_with_parts(&mut client, id);
        assert!(matches!(end, (Err(OnlineError::InvalidAnswer(_)), 0)), "answer {n}: {end:?}");
    }
    assert_eq!(client.in_flight(), 0);
}

struct Session {
    end: std::sync::Mutex<Result<(), TokenError>>,
    asked: std::sync::atomic::AtomicUsize,
    ended: std::sync::atomic::AtomicBool,
}

impl Session {
    fn set(&self, end: Result<(), TokenError>) {
        *self.end.lock().expect("the session's end") = end;
    }
    fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl TokenSource for Session {
    fn signed_in(&self) -> bool {
        !self.ended.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn access_token(&self, _: TokenRequest) -> Result<AccessToken, TokenError> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let end = self.end.lock().expect("the session's end").clone();
        if end == Err(TokenError::SignedOut) {
            self.ended.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        end.and_then(|()| AccessToken::new("tok.en".into()).ok_or(TokenError::SignedOut))
    }
}

#[test]
fn a_token_the_session_cannot_give_loses_the_link_and_a_refused_refresh_signs_it_out() {
    let (origin, seen) = server(vec![(200, b"{}".to_vec()), (200, b"{}".to_vec())]);
    let session =
        Arc::new(Session { end: std::sync::Mutex::new(Ok(())), asked: Default::default(), ended: Default::default() });
    let options = crate::Options {
        first_wait: Duration::from_millis(300),
        max_wait: Duration::from_millis(600),
        ..crate::Options::default()
    };
    let mut client = Client::with_options(&origin, session.clone(), options).expect("a client");
    let id = client.send("/v1/util/fetchClientConfig", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Ok(b"{}".to_vec()));
    assert!(seen.recv().is_ok());
    assert_eq!(Online::state(&client), ConnectionState::Online);
    session.set(Err(TokenError::Unavailable("the account server cannot be reached: nothing answers there".into())));
    let id = client.send("/v1/util/fetchClientConfig", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Err(OnlineError::Offline));
    assert_eq!(Online::state(&client), ConnectionState::Unreachable);
    let asked = session.asked();
    let id = client.send("/v1/util/fetchClientConfig", b"{}".to_vec(), 10_000);
    assert_eq!((end_of(&mut client, id), session.asked()), (Err(OnlineError::Offline), asked));
    session.set(Ok(()));
    std::thread::sleep(Duration::from_millis(400));
    let id = client.send("/v1/util/fetchClientConfig", b"{}".to_vec(), 10_000);
    assert_eq!(end_of(&mut client, id), Ok(b"{}".to_vec()));
    assert!(seen.recv().is_ok());
    assert_eq!(Online::state(&client), ConnectionState::Online);
    session.set(Err(TokenError::SignedOut));
    let id = client.send("/v1/util/fetchClientConfig", b"{}".to_vec(), 10_000);
    assert_eq!((end_of(&mut client, id), session.asked()), (Err(OnlineError::Offline), asked + 2));
    assert_eq!(Online::state(&client), ConnectionState::NotSignedIn);
}
