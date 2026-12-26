use std::net::SocketAddr;
use std::sync::atomic::Ordering;

use super::flow::wait_for;
use super::{Scratch, fake};
use crate::AuthError;
use crate::loopback::MAX_REFUSED;
use crate::testkit::{Behaviour, raw, status_of};

fn split(location: &str) -> (SocketAddr, String) {
    let u = url::Url::parse(location).expect("the redirect");
    let addr = SocketAddr::from(([127, 0, 0, 1], u.port().expect("a port")));
    (addr, u[url::Position::BeforePath..].to_owned())
}

fn get(addr: SocketAddr, target: &str) -> Option<u16> {
    let request = format!("GET {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    status_of(&raw(addr, request.as_bytes()).expect("an answer"))
}

#[test]
fn hostile_requests_are_answered_and_the_real_redirect_still_signs_in() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("hostile");
    let (w, _cancel) = wait_for(&fake, &folder);
    let (addr, target) = split(&w.location);
    let query = target.strip_prefix("/callback?").expect("the callback's query");
    let state = url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned())
        .expect("its state");
    let host = format!("Host: {addr}\r\n");
    let cases: Vec<(String, u16)> = vec![
        (format!("GET /callback?state=wrong&code=x HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?code=x HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&code=a&code=b HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&state={state}&code=a HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&code=%zz HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&code=%ff%fe HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&&code=a HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback/../admin?state={state}&code=a HTTP/1.1\r\n{host}\r\n"), 404),
        (format!("GET /favicon.ico HTTP/1.1\r\n{host}\r\n"), 404),
        (format!("POST /callback?state={state}&code=a HTTP/1.1\r\n{host}Content-Length: 0\r\n\r\n"), 405),
        (format!("GET /callback?state={state}&code=a#x HTTP/1.1\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&code=a HTTP/2.0\r\n{host}\r\n"), 400),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\nHost: evil.example:{}\r\n\r\n", addr.port()), 400),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\n\r\n"), 400),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\n{host}{host}\r\n"), 400),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\n{host}X: a\u{1}b\r\n\r\n"), 400),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\n{host} folded\r\n\r\n"), 400),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\n{host}Bad Name: x\r\n\r\n"), 400),
        (format!("GET /callback?state={state}&x={} HTTP/1.1\r\n{host}\r\n", "a".repeat(9000)), 414),
        (format!("GET /callback?state={state}&code=a HTTP/1.1\r\n{host}X: {}\r\n\r\n", "b".repeat(9000)), 400),
        (format!("GET /callback HTTP/1.1\r\n{host}{}\r\n", "X: yyyyyyyy\r\n".repeat(3000)), 431),
        ("\u{0}\u{1}\u{2} nonsense\r\n\r\n".to_owned(), 400),
    ];
    for (request, expected) in &cases {
        let answer = raw(addr, request.as_bytes()).expect("an answer");
        assert_eq!(status_of(&answer), Some(*expected), "{}", request.chars().take(120).collect::<String>());
        assert!(!String::from_utf8_lossy(&answer).contains(&state), "the state echoed");
    }
    assert!(!w.thread.is_finished(), "the wait goes on");
    assert_eq!(get(addr, &target), Some(200));
    let account = w.thread.join().expect("the thread").expect("signed in");
    assert_eq!(account.name(), "frosty");
}

#[test]
fn this_sign_ins_redirect_naming_another_issuer_or_without_a_code_ends_it_as_malformed() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("iss");
    let (w, _cancel) = wait_for(&fake, &folder);
    let (addr, target) = split(&w.location);
    let mut u = url::Url::parse(&format!("http://127.0.0.1{target}")).expect("an address");
    let kept: Vec<(String, String)> = u.query_pairs().into_owned().filter(|(k, _)| k != "iss").collect();
    u.query_pairs_mut().clear().extend_pairs(kept).append_pair("iss", "http://127.0.0.1:1/realms/other");
    assert_eq!(get(addr, &u[url::Position::BeforePath..]), Some(200));
    let e = w.thread.join().expect("the thread").expect_err("malformed");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("another issuer")), "{e}");

    let (w, _cancel) = wait_for(&fake, &folder);
    let (addr, target) = split(&w.location);
    let state = target.split('&').find_map(|p| p.strip_prefix("/callback?state=")).expect("state first");
    assert_eq!(get(addr, &format!("/callback?state={state}")), Some(200));
    let e = w.thread.join().expect("the thread").expect_err("malformed");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("neither")), "{e}");
    assert!(!folder.session().exists());
    assert_eq!(fake.counts().exchanges, 0);
}

#[test]
fn a_flood_of_wrong_requests_ends_the_wait() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("flood");
    let (w, cancel) = wait_for(&fake, &folder);
    let (addr, _) = split(&w.location);
    for _ in 0..MAX_REFUSED {
        if w.thread.is_finished() {
            break;
        }
        assert_eq!(get(addr, "/callback?state=wrong&code=x"), Some(400));
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !w.thread.is_finished() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    cancel.store(true, Ordering::Release);
    let e = w.thread.join().expect("the thread").expect_err("given up");
    assert!(matches!(&e, AuthError::Loopback(m) if m.contains("64 requests")), "{e}");
}
