use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use ureq::Agent;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::Certificate;
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;

pub type Roots = ssx_https::Roots;

// PORT(choice): 5 s to connect and 2 s for the lookup (the join's connect and the browser's lookup; a working name
// service answers in milliseconds); the console had Blaze's own connection to EA's redirector.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
pub const RESOLVE_TIMEOUT: Duration = Duration::from_secs(2);
pub const MAX_HEAD: usize = 8 * 1024;
// PORT(choice): 4 (the client's one worker and the service's few outside calls, with room for lookups that outlived
// their time); the console had no thread per lookup.
pub const MAX_LOOKUPS: usize = 4;
const CANCEL_POLL: Duration = Duration::from_millis(50);
static UNDER_WAY: AtomicUsize = AtomicUsize::new(0);

pub fn system_roots() -> Arc<Vec<Certificate<'static>>> {
    ssx_https::system_roots()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    https: bool,
    host: Host,
    port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Host {
    Name(String),
    Ip(IpAddr),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OriginError {
    #[error("{0:?} is not an address (scheme://host[:port])")]
    NotAnAddress(String),
    #[error("{0:?}: HTTPS, or plain HTTP to a loopback address only")]
    Scheme(String),
    #[error("{0:?}: only the scheme, the host and the port (no user, path, query or fragment)")]
    Parts(String),
}

impl Origin {
    pub fn parse(text: &str) -> Result<Self, OriginError> {
        let url = url::Url::parse(text).map_err(|_| OriginError::NotAnAddress(text.into()))?;
        let host = match url.host() {
            Some(url::Host::Domain(d)) => Host::Name(d.to_string()),
            Some(url::Host::Ipv4(ip)) => Host::Ip(IpAddr::V4(ip)),
            Some(url::Host::Ipv6(ip)) => Host::Ip(IpAddr::V6(ip)),
            None => return Err(OriginError::NotAnAddress(text.into())),
        };
        let https = match url.scheme() {
            "https" => true,
            "http" if matches!(host, Host::Ip(ip) if ip.is_loopback()) => false,
            _ => return Err(OriginError::Scheme(text.into())),
        };
        if !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(OriginError::Parts(text.into()));
        }
        let port = url.port_or_known_default().ok_or_else(|| OriginError::NotAnAddress(text.into()))?;
        Ok(Self { https, host, port })
    }

    pub fn url(&self, path: &str) -> String {
        format!("{self}{path}")
    }

    pub fn is_https(&self) -> bool {
        self.https
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scheme = if self.https { "https" } else { "http" };
        let default = if self.https { 443 } else { 80 };
        match &self.host {
            Host::Name(n) => write!(f, "{scheme}://{n}")?,
            Host::Ip(IpAddr::V6(ip)) => write!(f, "{scheme}://[{ip}]")?,
            Host::Ip(ip) => write!(f, "{scheme}://{ip}")?,
        }
        if self.port != default {
            write!(f, ":{}", self.port)?;
        }
        Ok(())
    }
}

#[derive(Debug)]
struct OriginResolver {
    origin: Origin,
    cancel: Arc<AtomicBool>,
}

impl Resolver for OriginResolver {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let asked = uri.host().map(|h| h.trim_start_matches('[').trim_end_matches(']'));
        let mut out = self.empty();
        match &self.origin.host {
            Host::Ip(ip) if asked.and_then(|h| h.parse::<IpAddr>().ok()) == Some(*ip) => {
                out.push(SocketAddr::new(*ip, self.origin.port));
            }
            Host::Name(name) if asked.is_some_and(|h| h.eq_ignore_ascii_case(name)) => {
                let found = lookup(name, self.origin.port, RESOLVE_TIMEOUT, &self.cancel)
                    .map_err(|e| ureq::Error::Io(std::io::Error::other(e)))?;
                for addr in found.into_iter().take(8) {
                    out.push(addr);
                }
            }
            _ => return Err(ureq::Error::HostNotFound),
        }
        Ok(out)
    }
}

fn lookup(name: &str, port: u16, limit: Duration, cancel: &AtomicBool) -> Result<Vec<SocketAddr>, String> {
    if UNDER_WAY.fetch_add(1, Ordering::AcqRel) >= MAX_LOOKUPS {
        UNDER_WAY.fetch_sub(1, Ordering::AcqRel);
        return Err(format!("{name} cannot be looked up now: {MAX_LOOKUPS} name lookups are under way"));
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let owned = name.to_string();
    let spawned = std::thread::Builder::new().name("ridernet lookup".into()).spawn(move || {
        let answer = (owned.as_str(), port).to_socket_addrs().map(Iterator::collect::<Vec<_>>);
        UNDER_WAY.fetch_sub(1, Ordering::AcqRel);
        let _ = tx.send(answer);
    });
    if let Err(e) = spawned {
        UNDER_WAY.fetch_sub(1, Ordering::AcqRel);
        return Err(format!("{name} cannot be looked up: no thread for it ({e})"));
    }
    let deadline = Instant::now() + limit;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(format!("the lookup of {name} was cancelled"));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!("{name}: no answer from the name service within {} s", limit.as_secs()));
        }
        match rx.recv_timeout(left.min(CANCEL_POLL)) {
            Ok(Ok(found)) if !found.is_empty() => return Ok(found),
            Ok(Ok(_)) => return Err(format!("{name} has no address")),
            Ok(Err(e)) => return Err(format!("{name} cannot be found: {e}")),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(format!("the lookup of {name} ended without an answer")),
        }
    }
}

pub fn agent(origin: &Origin, roots: &Roots, timeout: Duration, cancel: Arc<AtomicBool>) -> Agent {
    let limits = ssx_https::Limits {
        request: timeout,
        connect: CONNECT_TIMEOUT.min(timeout),
        max_head: MAX_HEAD,
        user_agent: ssx_core::build::agent().to_owned(),
    };
    ssx_https::agent_with(&limits, roots, OriginResolver { origin: origin.clone(), cancel })
}

pub fn transfer_agent(origin: &Origin, roots: &Roots, idle: Duration, cancel: Arc<AtomicBool>) -> Agent {
    let limits = ssx_https::TransferLimits {
        connect: idle,
        idle,
        max_head: MAX_HEAD,
        user_agent: ssx_core::build::agent().to_owned(),
    };
    ssx_https::transfer_agent_with(&limits, roots, OriginResolver { origin: origin.clone(), cancel })
}

pub fn read_body(response: &mut ureq::http::Response<ureq::Body>, max: usize) -> Result<Vec<u8>, BodyError> {
    let bytes = response.body_mut().with_config().limit(max as u64 + 1).read_to_vec().map_err(|e| match e {
        ureq::Error::BodyExceedsLimit(_) => BodyError::TooLarge(max),
        ureq::Error::Timeout(_) => BodyError::Timeout,
        e => BodyError::Broken(e.to_string()),
    })?;
    if bytes.len() > max {
        return Err(BodyError::TooLarge(max));
    }
    Ok(bytes)
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BodyError {
    #[error("an answer of more than {0} bytes")]
    TooLarge(usize),
    #[error("the answer did not come whole in time")]
    Timeout,
    #[error("the answer does not read: {0}")]
    Broken(String),
}

pub fn retry_after(response: &ureq::http::Response<ureq::Body>) -> Option<u64> {
    let v = response.headers().get("retry-after")?.to_str().ok()?.trim();
    let ok = !v.is_empty() && v.len() <= 6 && v.bytes().all(|b| b.is_ascii_digit());
    ok.then(|| v.parse::<u64>().ok()).flatten().map(|s| s.min(86_400))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_read_strictly() {
        let o = Origin::parse("https://ridernet.example.org").expect("an origin");
        assert_eq!((o.url("/v1/me"), o.is_https()), ("https://ridernet.example.org/v1/me".into(), true));
        assert_eq!(
            Origin::parse("https://Ridernet.Example.org:8443/").map(|o| o.to_string()).ok().as_deref(),
            Some("https://ridernet.example.org:8443")
        );
        assert_eq!(
            Origin::parse("http://127.0.0.1:9000").map(|o| o.url("/x")).ok().as_deref(),
            Some("http://127.0.0.1:9000/x")
        );
        assert_eq!(
            Origin::parse("http://[::1]:9000").map(|o| o.to_string()).ok().as_deref(),
            Some("http://[::1]:9000")
        );
        for bad in [
            "http://ridernet.example.org",
            "http://192.0.2.1",
            "ftp://127.0.0.1",
            "https://user@ridernet.example.org",
            "https://ridernet.example.org/v1",
            "https://ridernet.example.org/?a=1",
            "https://ridernet.example.org/#x",
            "ridernet.example.org",
            "",
        ] {
            assert!(Origin::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_lookup_is_bounded_and_cancellable() {
        let cancel = AtomicBool::new(true);
        let e = lookup("localhost", 1, Duration::from_secs(2), &cancel).expect_err("cancelled");
        assert!(e.contains("cancelled"), "{e}");
        let cancel = AtomicBool::new(false);
        let found = lookup("localhost", 7, Duration::from_secs(2), &cancel).expect("localhost resolves");
        assert!(found.iter().all(|a| a.ip().is_loopback() && a.port() == 7), "{found:?}");
    }
}
