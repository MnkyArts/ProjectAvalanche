use core::time::Duration;

use ureq::Agent;
use zeroize::Zeroizing;

use crate::error::AuthError;

// PORT(choice): 8 s per request, 5 s to connect: below ssx-files' 10 s wait for an update of one file
// (`write.rs` UPDATE_WAIT), so that a program waiting to refresh while another one's refresh holds the session file
// gets its turn; Keycloak answers its token endpoint in milliseconds. The console had Xbox Live's sign-in.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HEADERS: usize = 16 * 1024;

pub(crate) struct Answer {
    pub status: u16,
    pub body: Zeroizing<Vec<u8>>,
}

fn agent() -> Result<Agent, AuthError> {
    let roots = ssx_https::system_roots();
    if roots.is_empty() {
        return Err(AuthError::Unreachable("no trusted certificates were found on this system".into()));
    }
    let limits = ssx_https::Limits {
        request: REQUEST_TIMEOUT,
        connect: CONNECT_TIMEOUT,
        max_head: MAX_HEADERS,
        user_agent: format!("ProjectAvalanche/{}", ssx_core::build::shown()),
    };
    Ok(ssx_https::agent(&limits, &Some(roots)))
}

fn unreachable(e: ureq::Error) -> AuthError {
    AuthError::Unreachable(match e {
        ureq::Error::Timeout(_) => format!("no answer within {} s", REQUEST_TIMEOUT.as_secs()),
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => "nothing answers there".into(),
        other => AuthError::outside(&other.to_string()),
    })
}

fn read(mut response: ureq::http::Response<ureq::Body>, max: usize) -> Result<Answer, AuthError> {
    let status = response.status().as_u16();
    let body =
        Zeroizing::new(response.body_mut().with_config().limit(max as u64 + 1).read_to_vec().map_err(|e| {
            AuthError::Unreachable(format!("the answer was cut: {}", AuthError::outside(&e.to_string())))
        })?);
    if body.len() > max {
        return Err(AuthError::Malformed(format!("an answer of more than {max} bytes")));
    }
    Ok(Answer { status, body })
}

pub(crate) fn get(url: &str, max: usize) -> Result<Answer, AuthError> {
    let response = agent()?.get(url).header("accept", "application/json").call().map_err(unreachable)?;
    read(response, max)
}

pub(crate) fn post_form(url: &str, form: &[(&str, &str)], max: usize) -> Result<Answer, AuthError> {
    let body = Zeroizing::new(url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish());
    let response = agent()?
        .post(url)
        .header("accept", "application/json")
        .header("content-type", "application/x-www-form-urlencoded")
        .send(body.as_bytes())
        .map_err(unreachable)?;
    read(response, max)
}
