use url::{Host, Url};

use crate::error::AuthError;

const MAX_ENDPOINT_BYTES: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issuer {
    url: String,
    origin: url::Origin,
}

impl Issuer {
    pub fn of_build() -> Result<Issuer, AuthError> {
        let address = ssx_core::ridernet::issuer();
        let url = address.url().ok_or_else(|| AuthError::NoIssuer(address.describe()))?;
        Issuer::at(url).map_err(|why| AuthError::NoIssuer(format!("{}: {why}", address.describe())))
    }

    pub(crate) fn at(url: &str) -> Result<Issuer, String> {
        let parsed = Url::parse(url).map_err(|e| format!("not an address: {e}"))?;
        let loopback = match parsed.host() {
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            Some(Host::Domain(_)) => false,
            None => return Err("no host".into()),
        };
        match parsed.scheme() {
            "https" => {}
            "http" if loopback && ssx_core::ridernet::DEVELOPMENT => {}
            "http" => return Err("not HTTPS".into()),
            _ => return Err("neither HTTPS nor HTTP".into()),
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err("a user name in the address".into());
        }
        if parsed.query().is_some() || parsed.fragment().is_some() || url.ends_with('/') {
            return Err("a query, a fragment or a / at its end".into());
        }
        if parsed.as_str() != url {
            return Err("not written as the address reads (upper case, a default port, an escape)".into());
        }
        Ok(Issuer { url: url.to_owned(), origin: parsed.origin() })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn is_official(&self) -> bool {
        self.url == ssx_core::ridernet::OFFICIAL_ISSUER
    }

    pub fn account_console(&self) -> String {
        format!("{}/account", self.url)
    }

    pub(crate) fn discovery(&self) -> String {
        format!("{}/.well-known/openid-configuration", self.url)
    }

    pub(crate) fn endpoint(&self, name: &str, endpoint: &str) -> Result<Url, String> {
        if endpoint.len() > MAX_ENDPOINT_BYTES {
            return Err(format!("its {name} is longer than {MAX_ENDPOINT_BYTES} bytes"));
        }
        let parsed = Url::parse(endpoint).map_err(|e| format!("its {name} is not an address: {e}"))?;
        if parsed.origin() != self.origin {
            return Err(format!(
                "its {name} {} is not on the account server's own address",
                AuthError::outside(endpoint)
            ));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(format!("its {name} has a user name"));
        }
        if parsed.query().is_some() || parsed.fragment().is_some() {
            return Err(format!("its {name} has a query or a fragment"));
        }
        Ok(parsed)
    }
}
