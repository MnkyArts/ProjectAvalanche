use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ssx_ridernet_proto::online::{BytesMethod, BytesPath, BytesRequest, Online, OnlineError};
use ssx_ridernet_proto::{RequestId, Status};

use crate::{AccessToken, Client, TokenError, TokenRequest, TokenSource};

const IDLE_MS: u32 = 400;

struct Fixed;

impl TokenSource for Fixed {
    fn signed_in(&self) -> bool {
        true
    }
    fn access_token(&self, _: TokenRequest) -> Result<AccessToken, TokenError> {
        AccessToken::new("tok.en".into()).ok_or(TokenError::SignedOut)
    }
}

fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut read = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        let n = stream.read(&mut chunk).ok().filter(|&n| n > 0)?;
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
    let mut body = read.len() - (end + 4);
    while body < length {
        body += stream.read(&mut chunk).ok().filter(|&n| n > 0)?;
    }
    head.lines().next().map(str::to_owned)
}

fn server(gap: fn(u32) -> Option<Duration>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let origin = format!("http://{}", listener.local_addr().expect("its address"));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            std::thread::spawn(move || {
                let Some(line) = read_request(&mut stream) else { return };
                if line.starts_with("post /v1/notifications ") {
                    let _ = stream.write_all(b"HTTP/1.1 200 X\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}");
                    return;
                }
                let id = line.split_whitespace().nth(1).and_then(|p| p.rsplit('/').next()?.parse::<u32>().ok());
                let Some(id) = id else { return };
                let _ = stream.write_all(b"HTTP/1.1 200 X\r\ncontent-length: 50\r\nconnection: close\r\n\r\n");
                for piece in 0..5u8 {
                    match gap(id) {
                        Some(gap) => std::thread::sleep(gap),
                        None if piece == 3 => {
                            std::thread::sleep(Duration::from_secs(5));
                            return;
                        }
                        None => {}
                    }
                    if stream.write_all(&[piece; 10]).and_then(|()| stream.flush()).is_err() {
                        return;
                    }
                }
            });
        }
    });
    origin
}

fn get(id: i32) -> BytesRequest {
    let content = ssx_ridernet_proto::locker::ContentId::new(id).expect("an id");
    BytesRequest {
        method: BytesMethod::Get,
        path: BytesPath::locker_content(content),
        body: None,
        max_answer: 50,
        idle_ms: IDLE_MS,
    }
}

fn end_of(client: &mut Client, id: RequestId) -> (Result<Vec<u8>, OnlineError>, Instant) {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Status::Ready(outcome) = Online::poll(client, id) {
            return (outcome, Instant::now());
        }
        assert!(Instant::now() < until, "no end within 5 s");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_transfer_ends_after_its_time_without_bytes_not_after_its_time_in_all() {
    let origin = server(|id| (id == 1).then_some(Duration::from_millis(150)));
    let mut client = Client::new(&origin, Arc::new(Fixed)).expect("a client");
    let started = Instant::now();
    let id = client.send_bytes(get(1));
    let (answer, ended) = end_of(&mut client, id);
    let bytes: Vec<u8> = (0..5u8).flat_map(|p| [p; 10]).collect();
    assert_eq!(answer, Ok(bytes));
    assert!(ended - started >= Duration::from_millis(700), "the whole transfer took {:?}", ended - started);
    let started = Instant::now();
    let id = client.send_bytes(get(2));
    let (answer, ended) = end_of(&mut client, id);
    assert_eq!(answer, Err(OnlineError::TimedOut));
    let took = ended - started;
    assert!(took >= Duration::from_millis(400) && took < Duration::from_secs(3), "ended after {took:?}");
    assert_eq!(client.in_flight(), 0);
}

#[test]
fn a_slow_transfer_holds_up_no_command() {
    let origin = server(|_| Some(Duration::from_millis(300)));
    let mut client = Client::new(&origin, Arc::new(Fixed)).expect("a client");
    let transfer = client.send_bytes(get(3));
    std::thread::sleep(Duration::from_millis(50));
    let command = client.send("/v1/notifications", b"{}".to_vec(), 10_000);
    let (answer, command_ended) = end_of(&mut client, command);
    assert_eq!(answer, Ok(b"{}".to_vec()));
    let (answer, transfer_ended) = end_of(&mut client, transfer);
    assert_eq!(answer.map(|b| b.len()), Ok(50));
    assert!(command_ended < transfer_ended, "the command waited for the transfer");
}
