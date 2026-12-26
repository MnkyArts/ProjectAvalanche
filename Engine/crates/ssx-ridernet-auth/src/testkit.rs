use core::time::Duration;
use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

pub const REALM_PATH: &str = "/realms/community";

const REALM_KEY: &str = include_str!("../testkit/realm.pk8.pem");
pub const KEY_ID: &str = "fake-realm";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Authorize {
    Approve,
    Deny(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdFault {
    None,
    WrongNonce,
    WrongIssuer,
    WrongAudience,
    Expired,
    NoName,
    OtherAccountOnRefresh,
}

#[derive(Clone, Debug)]
pub struct Behaviour {
    pub sub: String,
    pub name: String,
    pub access_lifetime: u64,
    pub rotate: bool,
    pub authorize: Authorize,
    pub id_fault: IdFault,
    pub grant_offline: bool,
    pub down: bool,
    pub token_delay: Duration,
    pub expired_access_tokens: u32,
}

impl Default for Behaviour {
    fn default() -> Self {
        Behaviour {
            sub: "8d4c7e2a-1f3b-4c5d-9e6f-0a1b2c3d4e5f".into(),
            name: "frosty".into(),
            access_lifetime: 300,
            rotate: false,
            authorize: Authorize::Approve,
            id_fault: IdFault::None,
            grant_offline: true,
            down: false,
            token_delay: Duration::ZERO,
            expired_access_tokens: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub discovery: usize,
    pub authorizations: usize,
    pub exchanges: usize,
    pub refreshes: usize,
    pub refused_refreshes: usize,
    pub revocations: usize,
}

struct Grant {
    challenge: String,
    nonce: String,
    redirect_uri: String,
}

struct State {
    behaviour: Behaviour,
    counts: Counts,
    codes: HashMap<String, Grant>,
    alive: HashSet<String>,
}

struct Shared {
    issuer: String,
    state: Mutex<State>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct FakeIssuer {
    shared: Arc<Shared>,
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeIssuer {
    pub fn start(behaviour: Behaviour) -> std::io::Result<FakeIssuer> {
        FakeIssuer::start_on(0, behaviour)
    }

    pub fn start_on(port: u16, behaviour: Behaviour) -> std::io::Result<FakeIssuer> {
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let state = State { behaviour, counts: Counts::default(), codes: HashMap::new(), alive: HashSet::new() };
        let issuer = format!("http://127.0.0.1:{port}{REALM_PATH}");
        let shared = Arc::new(Shared { issuer, state: Mutex::new(state) });
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (Arc::clone(&shared), Arc::clone(&stop));
        let thread =
            std::thread::Builder::new().name("fake-issuer".into()).spawn(move || accept(&listener, &s, &st))?;
        Ok(FakeIssuer { shared, port, stop, thread: Some(thread) })
    }

    pub fn issuer(&self) -> &str {
        &self.shared.issuer
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn as_issuer(&self) -> Result<crate::Issuer, String> {
        crate::Issuer::at(&self.shared.issuer)
    }

    pub fn change(&self, f: impl FnOnce(&mut Behaviour)) {
        f(&mut self.shared.lock().behaviour);
    }

    pub fn counts(&self) -> Counts {
        self.shared.lock().counts
    }

    pub fn end_all_sessions(&self) {
        self.shared.lock().alive.clear();
    }

    pub fn alive(&self) -> usize {
        self.shared.lock().alive.len()
    }

    pub fn is_alive(&self, token: &str) -> bool {
        self.shared.lock().alive.contains(token)
    }
}

impl Drop for FakeIssuer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn accept(listener: &TcpListener, shared: &Arc<Shared>, stop: &AtomicBool) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                let s = Arc::clone(shared);
                let _ = std::thread::Builder::new().name("fake-issuer-conn".into()).spawn(move || serve(stream, &s));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

fn random(n: usize) -> Option<String> {
    let mut bytes = vec![0u8; n];
    getrandom::fill(&mut bytes).ok()?;
    Some(URL_SAFE_NO_PAD.encode(bytes))
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    form: HashMap<String, String>,
}

struct Reply {
    status: &'static str,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn json(status: &'static str, value: &serde_json::Value) -> Reply {
        let body = value.to_string().into_bytes();
        Reply { status, headers: vec![("Content-Type", "application/json".into())], body }
    }

    fn error(status: &'static str, error: &str, description: &str) -> Reply {
        Reply::json(status, &serde_json::json!({ "error": error, "error_description": description }))
    }

    fn page(status: &'static str, text: &str) -> Reply {
        let body = format!("<!DOCTYPE html><html><body><p>{text}</p></body></html>").into_bytes();
        Reply { status, headers: vec![("Content-Type", "text/html; charset=utf-8".into())], body }
    }
}

fn pairs(text: &[u8]) -> Option<HashMap<String, String>> {
    let mut out = HashMap::new();
    for (k, v) in url::form_urlencoded::parse(text) {
        if out.insert(k.into_owned(), v.into_owned()).is_some() {
            return None;
        }
    }
    Some(out)
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if data.len() > 64 * 1024 {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        data.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&data[..end]).ok()?.to_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_owned(), first.next()?.to_owned());
    let length = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if length > 64 * 1024 {
        return None;
    }
    let mut body = data[end + 4..].to_vec();
    while body.len() < length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    Some(Request { method, path: path.to_owned(), query: pairs(query.as_bytes())?, form: pairs(&body)? })
}

fn serve(mut stream: TcpStream, shared: &Shared) {
    if shared.lock().behaviour.down {
        return;
    }
    let reply = match read_request(&mut stream) {
        Some(request) => route(&request, shared),
        None => Reply::page("400 Bad Request", "a request the fake does not read"),
    };
    let mut out = format!("HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n", reply.status, reply.body.len());
    for (name, value) in &reply.headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&reply.body);
    let _ = stream.write_all(&bytes);
}

fn route(r: &Request, shared: &Shared) -> Reply {
    let Some(rest) = r.path.strip_prefix(REALM_PATH) else { return Reply::page("404 Not Found", "not the realm") };
    match (r.method.as_str(), rest) {
        ("GET", "/.well-known/openid-configuration") => discovery(shared),
        ("GET", "/protocol/openid-connect/auth") => authorize(r, shared),
        ("POST", "/protocol/openid-connect/token") => token(r, shared),
        ("POST", "/protocol/openid-connect/revoke") => revoke(r, shared),
        ("GET", "/protocol/openid-connect/certs") => certs(),
        ("GET", "/account") => Reply::page("200 OK", "The fake issuer's account console."),
        _ => Reply::page("404 Not Found", "no such endpoint"),
    }
}

fn discovery(shared: &Shared) -> Reply {
    shared.lock().counts.discovery += 1;
    let i = &shared.issuer;
    Reply::json(
        "200 OK",
        &serde_json::json!({
            "issuer": i,
            "authorization_endpoint": format!("{i}/protocol/openid-connect/auth"),
            "token_endpoint": format!("{i}/protocol/openid-connect/token"),
            "revocation_endpoint": format!("{i}/protocol/openid-connect/revoke"),
            "end_session_endpoint": format!("{i}/protocol/openid-connect/logout"),
            "jwks_uri": format!("{i}/protocol/openid-connect/certs"),
            "response_types_supported": ["code", "none", "id_token", "token", "id_token token", "code id_token"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "code_challenge_methods_supported": ["plain", "S256"],
            "subject_types_supported": ["public", "pairwise"],
            "id_token_signing_alg_values_supported": ["RS256"],
        }),
    )
}

fn loopback_redirect(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix("http://127.0.0.1:") else { return false };
    let Some((port, path)) = rest.split_once('/') else { return false };
    port.parse::<u16>().is_ok_and(|p| p > 0) && path == "callback"
}

fn authorize(r: &Request, shared: &Shared) -> Reply {
    let q = |k: &str| r.query.get(k).map(String::as_str);
    let mut st = shared.lock();
    st.counts.authorizations += 1;
    let refuse = |why: &str| Reply::page("400 Bad Request", why);
    if q("client_id") != Some(ssx_core::ridernet::CLIENT_ID) {
        return refuse("Client not found.");
    }
    let Some(redirect) = q("redirect_uri").filter(|u| loopback_redirect(u)) else {
        return refuse("Invalid parameter: redirect_uri");
    };
    if q("response_type") != Some("code") {
        return refuse("Invalid parameter: response_type");
    }
    if !q("scope").is_some_and(|s| s.split(' ').any(|s| s == "openid")) {
        return refuse("Invalid parameter: scope");
    }
    if q("code_challenge_method") != Some("S256") {
        return refuse("Missing parameter: code_challenge_method");
    }
    let (Some(challenge), Some(state), Some(nonce)) = (q("code_challenge"), q("state"), q("nonce")) else {
        return refuse("Missing parameter: code_challenge, state or nonce");
    };
    let issuer = url::form_urlencoded::byte_serialize(shared.issuer.as_bytes()).collect::<String>();
    let state_q = url::form_urlencoded::byte_serialize(state.as_bytes()).collect::<String>();
    let location = match st.behaviour.authorize.clone() {
        Authorize::Approve => {
            let Some(code) = random(32) else { return Reply::page("500 Internal Server Error", "no random numbers") };
            let grant =
                Grant { challenge: challenge.to_owned(), nonce: nonce.to_owned(), redirect_uri: redirect.to_owned() };
            st.codes.insert(code.clone(), grant);
            format!("{redirect}?state={state_q}&session_state=fake&iss={issuer}&code={code}")
        }
        Authorize::Deny(error) => {
            format!("{redirect}?error={error}&error_description=The+fake+said+no&state={state_q}&iss={issuer}")
        }
    };
    Reply { status: "302 Found", headers: vec![("Location", location)], body: Vec::new() }
}

fn id_token(shared: &Shared, b: &Behaviour, nonce: Option<&str>, refresh: bool) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut claims = serde_json::json!({
        "iss": if b.id_fault == IdFault::WrongIssuer { "http://127.0.0.1:1/realms/other" } else { &shared.issuer },
        "aud": if b.id_fault == IdFault::WrongAudience { "another-client" } else { ssx_core::ridernet::CLIENT_ID },
        "azp": if b.id_fault == IdFault::WrongAudience { "another-client" } else { ssx_core::ridernet::CLIENT_ID },
        "sub": if refresh && b.id_fault == IdFault::OtherAccountOnRefresh { "someone-else" } else { &b.sub },
        "typ": "ID",
        "iat": if b.id_fault == IdFault::Expired { now.saturating_sub(7200) } else { now },
        "exp": if b.id_fault == IdFault::Expired { now.saturating_sub(3600) } else { now + b.access_lifetime },
        "email": "never-stored@example.org",
    });
    if b.id_fault != IdFault::NoName {
        claims["preferred_username"] = serde_json::Value::from(b.name.clone());
    }
    if let Some(n) = nonce {
        claims["nonce"] = serde_json::Value::from(if b.id_fault == IdFault::WrongNonce { "another" } else { n });
    }
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT","kid":"fake"}"#);
    format!("{header}.{}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()), URL_SAFE_NO_PAD.encode("fake"))
}

fn key_pair() -> Option<ring::signature::RsaKeyPair> {
    let b64: String = REALM_KEY.lines().filter(|l| !l.starts_with("-----")).collect();
    let der = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    ring::signature::RsaKeyPair::from_pkcs8(&der).ok()
}

fn certs() -> Reply {
    let Some(pair) = key_pair() else { return Reply::page("500 Internal Server Error", "no key") };
    let c = ring::rsa::PublicKeyComponents::<Vec<u8>>::from(ring::signature::KeyPair::public_key(&pair));
    let key = serde_json::json!({"kid": KEY_ID, "kty": "RSA", "alg": "RS256", "use": "sig",
        "n": URL_SAFE_NO_PAD.encode(c.n), "e": URL_SAFE_NO_PAD.encode(c.e)});
    Reply::json("200 OK", &serde_json::json!({ "keys": [key] }))
}

fn access_token(shared: &Shared, b: &Behaviour, expired: bool) -> Option<String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (iat, exp) =
        if expired { (now.saturating_sub(7200), now.saturating_sub(3600)) } else { (now, now + b.access_lifetime) };
    let claims = serde_json::json!({
        "iss": &shared.issuer, "azp": ssx_core::ridernet::CLIENT_ID, "typ": "Bearer", "sub": &b.sub,
        "preferred_username": &b.name, "iat": iat, "exp": exp, "jti": random(16)?,
    });
    let header = serde_json::json!({"alg": "RS256", "typ": "JWT", "kid": KEY_ID});
    let signing =
        format!("{}.{}", URL_SAFE_NO_PAD.encode(header.to_string()), URL_SAFE_NO_PAD.encode(claims.to_string()));
    let pair = key_pair()?;
    let mut signature = vec![0; pair.public().modulus_len()];
    let rng = ring::rand::SystemRandom::new();
    pair.sign(&ring::signature::RSA_PKCS1_SHA256, &rng, signing.as_bytes(), &mut signature).ok()?;
    Some(format!("{signing}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

fn tokens(shared: &Shared, st: &mut State, nonce: Option<&str>, refresh: bool) -> Reply {
    let expired = st.behaviour.expired_access_tokens > 0;
    st.behaviour.expired_access_tokens = st.behaviour.expired_access_tokens.saturating_sub(1);
    let (Some(access), Some(new_refresh)) = (access_token(shared, &st.behaviour, expired), random(48)) else {
        return Reply::page("500 Internal Server Error", "no random numbers or no key");
    };
    st.alive.insert(new_refresh.clone());
    let b = &st.behaviour;
    let scope = if b.grant_offline { "openid offline_access profile email" } else { "openid profile email" };
    Reply::json(
        "200 OK",
        &serde_json::json!({
            "access_token": access,
            "expires_in": b.access_lifetime,
            "refresh_expires_in": 0,
            "refresh_token": new_refresh,
            "token_type": "Bearer",
            "id_token": id_token(shared, b, nonce, refresh),
            "not-before-policy": 0,
            "session_state": "fake",
            "scope": scope,
        }),
    )
}

fn token(r: &Request, shared: &Shared) -> Reply {
    let delay = shared.lock().behaviour.token_delay;
    std::thread::sleep(delay);
    let f = |k: &str| r.form.get(k).map(String::as_str);
    if f("client_id") != Some(ssx_core::ridernet::CLIENT_ID) {
        return Reply::error("401 Unauthorized", "invalid_client", "Invalid client or Invalid client credentials");
    }
    let mut st = shared.lock();
    match f("grant_type") {
        Some("authorization_code") => {
            st.counts.exchanges += 1;
            let Some(grant) = f("code").and_then(|c| st.codes.remove(c)) else {
                return Reply::error("400 Bad Request", "invalid_grant", "Code not valid");
            };
            if f("redirect_uri") != Some(grant.redirect_uri.as_str()) {
                return Reply::error("400 Bad Request", "invalid_grant", "Incorrect redirect_uri");
            }
            if f("code_verifier").map(crate::pkce::challenge_of).as_deref() != Some(grant.challenge.as_str()) {
                return Reply::error("400 Bad Request", "invalid_grant", "PKCE verification failed");
            }
            tokens(shared, &mut st, Some(&grant.nonce), false)
        }
        Some("refresh_token") => {
            st.counts.refreshes += 1;
            let Some(old) = f("refresh_token").filter(|t| st.alive.contains(*t)) else {
                st.counts.refused_refreshes += 1;
                return Reply::error("400 Bad Request", "invalid_grant", "Offline user session not found");
            };
            if st.behaviour.rotate {
                st.alive.remove(old);
            }
            tokens(shared, &mut st, None, true)
        }
        _ => Reply::error("400 Bad Request", "unsupported_grant_type", "Unsupported grant_type"),
    }
}

fn revoke(r: &Request, shared: &Shared) -> Reply {
    let mut st = shared.lock();
    st.counts.revocations += 1;
    if r.form.get("client_id").map(String::as_str) != Some(ssx_core::ridernet::CLIENT_ID) {
        return Reply::error("400 Bad Request", "invalid_client", "Invalid client");
    }
    if let Some(t) = r.form.get("token") {
        st.alive.remove(t);
    }
    Reply { status: "200 OK", headers: Vec::new(), body: Vec::new() }
}

pub fn raw(addr: SocketAddr, request: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.write_all(request)?;
    let mut out = Vec::new();
    stream.take(1024 * 1024).read_to_end(&mut out)?;
    Ok(out)
}

pub fn status_of(answer: &[u8]) -> Option<u16> {
    std::str::from_utf8(answer.get(9..12)?).ok()?.parse().ok()
}

pub fn browse(url: &str) -> std::io::Result<u16> {
    let bad = |why: &str| std::io::Error::other(why.to_owned());
    let location = redirect_of(url)?;
    let target = url::Url::parse(&location).map_err(|_| bad("the redirect is not an address"))?;
    let addr = target.socket_addrs(|| None)?.into_iter().next().ok_or_else(|| bad("no address"))?;
    let path = &target[url::Position::BeforePath..];
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nUser-Agent: fake-browser\r\nAccept: text/html\r\nConnection: close\r\n\r\n",
        &target[url::Position::BeforeHost..url::Position::AfterPort]
    );
    status_of(&raw(addr, request.as_bytes())?).ok_or_else(|| bad("no status"))
}

pub fn redirect_of(url: &str) -> std::io::Result<String> {
    let bad = |why: &str| std::io::Error::other(why.to_owned());
    let u = url::Url::parse(url).map_err(|_| bad("not an address"))?;
    let addr = u.socket_addrs(|| None)?.into_iter().next().ok_or_else(|| bad("no address"))?;
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        &u[url::Position::BeforePath..],
        &u[url::Position::BeforeHost..url::Position::AfterPort]
    );
    let answer = raw(addr, request.as_bytes())?;
    let text = String::from_utf8_lossy(&answer);
    text.lines()
        .find_map(|l| l.strip_prefix("Location: "))
        .map(str::to_owned)
        .ok_or_else(|| bad(&format!("no redirect: {}", text.lines().next().unwrap_or(""))))
}
