use std::time::Instant;

use zeroize::Zeroizing;

pub const MAX_TOKEN: usize = 8 * 1024;

pub struct AccessToken(Zeroizing<String>);

impl AccessToken {
    pub fn new(token: String) -> Option<Self> {
        let token = Zeroizing::new(token);
        let ok = !token.is_empty()
            && token.len() <= MAX_TOKEN
            && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.');
        ok.then_some(Self(token))
    }

    pub(crate) fn header(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("Bearer {}", self.0.as_str()))
    }
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccessToken(…)")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenRequest {
    pub fresh: bool,
    pub until: Instant,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("not signed in")]
    SignedOut,
    #[error("no access token now: {0}")]
    Unavailable(String),
    #[error("no time is left for the request")]
    TimedOut,
}

pub trait TokenSource: Send + Sync + 'static {
    fn signed_in(&self) -> bool;

    fn access_token(&self, request: TokenRequest) -> Result<AccessToken, TokenError>;

    fn suspended(&self, _suspension: &ssx_ridernet_proto::Suspension) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_checked_and_never_printed() {
        let t = AccessToken::new("eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ4In0.c2ln".into()).expect("a token");
        assert_eq!(format!("{t:?}"), "AccessToken(…)");
        assert!(t.header().starts_with("Bearer eyJ"));
        for bad in ["", "a b", "a\nb", "Bearer x", "x=y"] {
            assert!(AccessToken::new(bad.into()).is_none(), "{bad:?}");
        }
        assert!(AccessToken::new("a".repeat(MAX_TOKEN + 1)).is_none());
    }
}
