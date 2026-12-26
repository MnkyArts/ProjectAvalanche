use serde::Deserialize;
use url::Url;

use crate::error::AuthError;
use crate::http;
use crate::issuer::Issuer;

const MAX_DOCUMENT_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Endpoints {
    pub authorization: Url,
    pub token: Url,
    pub revocation: Url,
}

#[derive(Deserialize)]
struct Document {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    revocation_endpoint: Option<String>,
    response_types_supported: Vec<String>,
    code_challenge_methods_supported: Option<Vec<String>>,
}

pub(crate) fn discover(issuer: &Issuer) -> Result<Endpoints, AuthError> {
    let answer = http::get(&issuer.discovery(), MAX_DOCUMENT_BYTES)?;
    if answer.status != 200 {
        return Err(AuthError::Malformed(format!(
            "its discovery document answered HTTP {} (not the project's account server?)",
            answer.status
        )));
    }
    read(issuer, &answer.body)
}

pub(crate) fn read(issuer: &Issuer, bytes: &[u8]) -> Result<Endpoints, AuthError> {
    let bad = |why: String| AuthError::Malformed(format!("its discovery document: {why}"));
    let doc: Document = serde_json::from_slice(bytes)
        .map_err(|e| bad(format!("does not read ({})", AuthError::outside(&e.to_string()))))?;
    if doc.issuer != issuer.url() {
        return Err(bad(format!("names the issuer {}, not {}", AuthError::outside(&doc.issuer), issuer.url())));
    }
    if !doc.response_types_supported.iter().any(|t| t == "code") {
        return Err(bad("offers no authorization code flow".into()));
    }
    if doc.code_challenge_methods_supported.is_some_and(|m| !m.iter().any(|m| m == "S256")) {
        return Err(bad("offers no PKCE with S256".into()));
    }
    let revocation = doc.revocation_endpoint.ok_or_else(|| bad("names no revocation endpoint".into()))?;
    Ok(Endpoints {
        authorization: issuer.endpoint("authorization endpoint", &doc.authorization_endpoint).map_err(bad)?,
        token: issuer.endpoint("token endpoint", &doc.token_endpoint).map_err(bad)?,
        revocation: issuer.endpoint("revocation endpoint", &revocation).map_err(bad)?,
    })
}
