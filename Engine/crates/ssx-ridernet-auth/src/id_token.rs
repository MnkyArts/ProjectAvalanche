use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;

use crate::error::AuthError;

// PORT(choice): 60 s of clock difference allowed between this computer and the account server, for a PC whose clock
// is a minute off; OpenID Connect Core 1.0, section 3.1.3.7, item 9 allows "some small leeway" for `exp`. The console
// had Xbox Live's sign-in.
const LEEWAY_SECS: u64 = 60;
pub(crate) const MAX_SUB_BYTES: usize = 255;
pub(crate) const MAX_NAME_BYTES: usize = 255;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub sub: String,
    pub name: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct Header {
    alg: String,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: u64,
    iat: u64,
    nonce: Option<String>,
    preferred_username: Option<String>,
}

pub(crate) fn is_sub(sub: &str) -> bool {
    !sub.is_empty() && sub.len() <= MAX_SUB_BYTES && sub.bytes().all(|b| b.is_ascii_graphic())
}

pub(crate) fn is_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME_BYTES && !name.chars().any(char::is_control)
}

pub(crate) fn check(
    token: &str,
    issuer: &str,
    client_id: &str,
    nonce: Option<&str>,
    now: u64,
) -> Result<Identity, AuthError> {
    let bad = |why: &str| AuthError::Malformed(format!("its ID token: {why}"));
    let parts: Vec<&str> = token.split('.').collect();
    let [header, payload, _signature] = parts.as_slice() else {
        return Err(bad("not three parts"));
    };
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).map_err(|_| bad("not base64url"));
    let header: Header = serde_json::from_slice(&decode(header)?).map_err(|_| bad("its header does not read"))?;
    if header.alg == "none" {
        return Err(bad("unsigned (alg none)"));
    }
    let claims: Claims = serde_json::from_slice(&decode(payload)?).map_err(|_| bad("its claims do not read"))?;
    if claims.iss != issuer {
        return Err(bad("issued by another issuer"));
    }
    let audience = match &claims.aud {
        Audience::One(a) => vec![a.as_str()],
        Audience::Many(all) => all.iter().map(String::as_str).collect(),
    };
    if !audience.contains(&client_id) {
        return Err(bad("not for this client"));
    }
    match claims.azp.as_deref() {
        Some(azp) if azp != client_id => return Err(bad("authorized another client")),
        None if audience.len() > 1 => return Err(bad("for several clients without naming this one (azp)")),
        _ => {}
    }
    if claims.iat > claims.exp {
        return Err(bad("issued after it expires (iat after exp)"));
    }
    if now > claims.exp.saturating_add(LEEWAY_SECS) {
        return Err(AuthError::Clock);
    }
    if let Some(expected) = nonce
        && claims.nonce.as_deref() != Some(expected)
    {
        return Err(bad("not this sign-in's (nonce)"));
    }
    if !is_sub(&claims.sub) {
        return Err(bad("an account id that is empty, longer than 255 or not visible ASCII"));
    }
    let name = claims.preferred_username.ok_or_else(|| bad("no user name (preferred_username)"))?;
    if !is_name(&name) {
        return Err(bad("a user name that is empty, longer than 255 bytes or holds a control character"));
    }
    Ok(Identity { sub: claims.sub, name })
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
