use core::time::Duration;

use serde::Deserialize;
use url::Url;
use zeroize::Zeroizing;

use crate::error::AuthError;
use crate::http;

const MAX_ANSWER_BYTES: usize = 64 * 1024;
pub(crate) const MAX_TOKEN_BYTES: usize = 16 * 1024;
const MAX_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_ERROR_TEXT: usize = 256;

pub(crate) struct Tokens {
    pub access: Zeroizing<String>,
    pub lifetime: Duration,
    pub refresh: Option<Zeroizing<String>>,
    pub id_token: Option<Zeroizing<String>>,
    pub scope: Option<String>,
}

pub(crate) enum Failure {
    InvalidGrant(String),
    Other(AuthError),
}

impl From<AuthError> for Failure {
    fn from(e: AuthError) -> Self {
        Failure::Other(e)
    }
}

#[derive(Deserialize)]
struct Answer {
    access_token: String,
    token_type: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
    id_token: Option<String>,
    scope: Option<String>,
}

#[derive(Deserialize)]
struct ErrorAnswer {
    error: String,
    error_description: Option<String>,
}

pub(crate) fn is_token(token: &str) -> bool {
    let body = token.trim_end_matches('=');
    !body.is_empty()
        && token.len() <= MAX_TOKEN_BYTES
        && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'+' | b'/'))
}

fn told(text: &str) -> String {
    ssx_core::text::shown_max(text, MAX_ERROR_TEXT).to_string()
}

fn answer(status: u16, body: &[u8]) -> Result<Tokens, Failure> {
    if status != 200 {
        let Ok(e) = serde_json::from_slice::<ErrorAnswer>(body) else {
            return Err(AuthError::Malformed(format!("its token endpoint answered HTTP {status}")).into());
        };
        let words = match &e.error_description {
            Some(d) => format!("{} ({})", told(&e.error), told(d)),
            None => told(&e.error),
        };
        return Err(match e.error.as_str() {
            "invalid_grant" => Failure::InvalidGrant(words),
            _ => Failure::Other(AuthError::Refused(words)),
        });
    }
    let a: Answer = serde_json::from_slice(body)
        .map_err(|_| AuthError::Malformed("its token endpoint's answer does not read as one".into()))?;
    let bad = |why: &str| Failure::Other(AuthError::Malformed(format!("its token endpoint's answer: {why}")));
    if !a.token_type.eq_ignore_ascii_case("bearer") {
        return Err(bad("not a bearer token"));
    }
    if !is_token(&a.access_token) {
        return Err(bad("an access token of other characters or longer than 16 KiB"));
    }
    let lifetime = match a.expires_in {
        Some(s) if s > 0 && s <= MAX_LIFETIME.as_secs() => Duration::from_secs(s),
        _ => return Err(bad("no lifetime of the access token from 1 s to a day")),
    };
    if a.refresh_token.as_deref().is_some_and(|t| !is_token(t)) {
        return Err(bad("a refresh token of other characters or longer than 16 KiB"));
    }
    if a.id_token.as_deref().is_some_and(|t| t.len() > MAX_TOKEN_BYTES) {
        return Err(bad("an ID token longer than 16 KiB"));
    }
    if a.scope.as_deref().is_some_and(|s| s.len() > 1024) {
        return Err(bad("a scope longer than 1 KiB"));
    }
    Ok(Tokens {
        access: Zeroizing::new(a.access_token),
        lifetime,
        refresh: a.refresh_token.map(Zeroizing::new),
        id_token: a.id_token.map(Zeroizing::new),
        scope: a.scope,
    })
}

pub(crate) fn exchange(
    token_endpoint: &Url,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<Tokens, Failure> {
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", ssx_core::ridernet::CLIENT_ID),
        ("code_verifier", verifier),
    ];
    let a = http::post_form(token_endpoint.as_str(), &form, MAX_ANSWER_BYTES)?;
    answer(a.status, &a.body)
}

pub(crate) fn refresh(token_endpoint: &Url, refresh_token: &str) -> Result<Tokens, Failure> {
    let form = [
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", ssx_core::ridernet::CLIENT_ID),
    ];
    let a = http::post_form(token_endpoint.as_str(), &form, MAX_ANSWER_BYTES)?;
    answer(a.status, &a.body)
}

pub(crate) fn revoke(revocation_endpoint: &Url, refresh_token: &str) -> Result<(), AuthError> {
    let form =
        [("token", refresh_token), ("token_type_hint", "refresh_token"), ("client_id", ssx_core::ridernet::CLIENT_ID)];
    let a = http::post_form(revocation_endpoint.as_str(), &form, MAX_ANSWER_BYTES)?;
    match a.status {
        200 => Ok(()),
        status => Err(match serde_json::from_slice::<ErrorAnswer>(&a.body) {
            Ok(e) => AuthError::Refused(format!("the revocation: {} (HTTP {status})", told(&e.error))),
            Err(_) => AuthError::Unreachable(format!("its revocation endpoint answered HTTP {status}")),
        }),
    }
}

#[cfg(test)]
pub(crate) fn read_answer(status: u16, body: &[u8]) -> Result<Tokens, Failure> {
    answer(status, body)
}
