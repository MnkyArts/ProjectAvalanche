// PORT(choice): RiderNet is the port's own service at this fixed address, HTTPS with JSON bodies; the console spoke
// Blaze's TDF to EA's servers through the redirector gosredirector.online.ea.com (0x821503A0), gone since 2014.
pub const OFFICIAL_SERVICE: &str = "https://ridernet.projavalanche.com";

// PORT(choice): accounts are the port's own Keycloak (OpenID Connect) at this fixed issuer; the console took the
// player's identity from Xbox Live (XamUserGetSigninState, the XUID) and Blaze's Authentication component.
pub const OFFICIAL_ISSUER: &str = "https://account.projavalanche.com/realms/community";

pub const CLIENT_ID: &str = "avalanche-game";

pub const DEVELOPMENT: bool = cfg!(feature = "dev-ridernet");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Service,
    Issuer,
}

impl Kind {
    fn official(self) -> &'static str {
        match self {
            Kind::Service => OFFICIAL_SERVICE,
            Kind::Issuer => OFFICIAL_ISSUER,
        }
    }

    fn named(self) -> &'static str {
        match self {
            Kind::Service => "the project's RiderNet service",
            Kind::Issuer => "the project's account server",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    kind: Kind,
    inner: Inner,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Inner {
    Official,
    #[cfg(feature = "dev-ridernet")]
    Off,
    #[cfg(feature = "dev-ridernet")]
    Local(String),
    #[cfg(feature = "dev-ridernet")]
    Refused(String),
}

impl Address {
    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn url(&self) -> Option<&str> {
        match &self.inner {
            Inner::Official => Some(self.kind.official()),
            #[cfg(feature = "dev-ridernet")]
            Inner::Local(url) => Some(url),
            #[cfg(feature = "dev-ridernet")]
            Inner::Off | Inner::Refused(_) => None,
        }
    }

    pub fn is_official(&self) -> bool {
        self.inner == Inner::Official
    }

    pub fn describe(&self) -> String {
        match &self.inner {
            Inner::Official => format!("{} ({})", self.kind.official(), self.kind.named()),
            #[cfg(feature = "dev-ridernet")]
            Inner::Off => format!("none (a development build: {} names none)", dev_env(self.kind)),
            #[cfg(feature = "dev-ridernet")]
            Inner::Local(url) => format!("{url} (a development build: {})", dev_env(self.kind)),
            #[cfg(feature = "dev-ridernet")]
            Inner::Refused(why) => format!("none (a development build: {} refused: {why})", dev_env(self.kind)),
        }
    }
}

#[cfg(not(feature = "dev-ridernet"))]
pub fn service() -> Address {
    Address { kind: Kind::Service, inner: Inner::Official }
}

#[cfg(not(feature = "dev-ridernet"))]
pub fn issuer() -> Address {
    Address { kind: Kind::Issuer, inner: Inner::Official }
}

#[cfg(feature = "dev-ridernet")]
pub const DEV_SERVICE_ENV: &str = "SSX_DEV_RIDERNET";

#[cfg(feature = "dev-ridernet")]
pub const DEV_ISSUER_ENV: &str = "SSX_DEV_RIDERNET_ISSUER";

#[cfg(feature = "dev-ridernet")]
fn dev_env(kind: Kind) -> &'static str {
    match kind {
        Kind::Service => DEV_SERVICE_ENV,
        Kind::Issuer => DEV_ISSUER_ENV,
    }
}

#[cfg(feature = "dev-ridernet")]
pub fn service() -> Address {
    static CHOSEN: std::sync::OnceLock<Address> = std::sync::OnceLock::new();
    CHOSEN.get_or_init(|| dev_service(std::env::var_os(DEV_SERVICE_ENV).as_deref())).clone()
}

#[cfg(feature = "dev-ridernet")]
pub fn issuer() -> Address {
    static CHOSEN: std::sync::OnceLock<Address> = std::sync::OnceLock::new();
    CHOSEN.get_or_init(|| dev_issuer(std::env::var_os(DEV_ISSUER_ENV).as_deref())).clone()
}

#[cfg(feature = "dev-ridernet")]
pub fn dev_service(value: Option<&std::ffi::OsStr>) -> Address {
    dev_address(Kind::Service, value)
}

#[cfg(feature = "dev-ridernet")]
pub fn dev_issuer(value: Option<&std::ffi::OsStr>) -> Address {
    dev_address(Kind::Issuer, value)
}

#[cfg(feature = "dev-ridernet")]
pub const MAX_DEV_PATH_SEGMENTS: usize = 4;

#[cfg(feature = "dev-ridernet")]
fn dev_address(kind: Kind, value: Option<&std::ffi::OsStr>) -> Address {
    let Some(value) = value else { return Address { kind, inner: Inner::Off } };
    let text = value.to_string_lossy();
    let inner = match local_address(&text, kind == Kind::Issuer) {
        Ok(url) => Inner::Local(url),
        Err(why) => Inner::Refused(format!(
            "{}: {why}; it takes http://127.0.0.1:<port>{} or http://[::1]:<port>{}",
            crate::text::quoted_max(&text, crate::text::VALUE_CHARS),
            if kind == Kind::Issuer { "/<path>" } else { "" },
            if kind == Kind::Issuer { "/<path>" } else { "" },
        )),
    };
    Address { kind, inner }
}

#[cfg(feature = "dev-ridernet")]
fn local_address(text: &str, path_allowed: bool) -> Result<String, &'static str> {
    use std::net::{IpAddr, Ipv6Addr};
    let rest = text.strip_prefix("http://").ok_or("not http://")?;
    let (ip, after) = match rest.strip_prefix('[') {
        Some(v6) => {
            let (ip, after) = v6.split_once(']').ok_or("an IPv6 address without its ]")?;
            let ip: Ipv6Addr = ip.parse().map_err(|_| "not an IPv6 address in [ ]")?;
            (IpAddr::V6(ip), after.strip_prefix(':').ok_or("no :port after the address")?)
        }
        None => {
            let (ip, after) = rest.split_once(':').ok_or("no :port after the address")?;
            (IpAddr::V4(ip.parse().map_err(|_| "not an IP address (no name is looked up)")?), after)
        }
    };
    if !ip.is_loopback() {
        return Err("not a loopback address");
    }
    let (port, path) = match after.find('/') {
        Some(at) => after.split_at(at),
        None => (after, ""),
    };
    let digits = !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit());
    let port: u16 = (digits && !port.starts_with('0'))
        .then(|| port.parse().ok())
        .flatten()
        .ok_or("the port is not 1 to 65535 (digits only)")?;
    if !path.is_empty() {
        if !path_allowed {
            return Err("a path after the port (the service is an address and a port alone)");
        }
        dev_path(path)?;
    }
    Ok(match ip {
        IpAddr::V4(v4) => format!("http://{v4}:{port}{path}"),
        IpAddr::V6(v6) => format!("http://[{v6}]:{port}{path}"),
    })
}

#[cfg(feature = "dev-ridernet")]
fn dev_path(path: &str) -> Result<(), &'static str> {
    let segments: Vec<&str> = path.strip_prefix('/').ok_or("the path does not start with /")?.split('/').collect();
    if segments.len() > MAX_DEV_PATH_SEGMENTS {
        return Err("more than 4 path segments");
    }
    for segment in segments {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-');
        if segment.is_empty() || segment.len() > 64 || !segment.bytes().all(allowed) {
            return Err("a path segment that is empty, longer than 64 or of other characters than A-Z a-z 0-9 . _ ~ -");
        }
        if segment == "." || segment == ".." {
            return Err("a path segment . or ..");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
