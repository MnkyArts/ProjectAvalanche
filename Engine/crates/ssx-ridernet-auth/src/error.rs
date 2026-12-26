use ssx_core::text::{MESSAGE_CHARS, shown_max};

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("RiderNet's account server is not set in this build: {0}")]
    NoIssuer(String),

    #[error("the account server cannot be reached: {0}")]
    Unreachable(String),

    #[error("the account server answered what OpenID Connect does not allow: {0}")]
    Malformed(String),

    #[error("the account server refused: {0}")]
    Refused(String),

    #[error("the sign-in in the browser did not end with a sign-in: {0}")]
    Denied(String),

    #[error("the sign-in was cancelled")]
    Cancelled,

    #[error("the browser did not come back within {} minutes; sign in again", crate::BROWSER_TIME_LIMIT.as_secs() / 60)]
    TimedOut,

    #[error("the launcher's sign-in page on this computer: {0}")]
    Loopback(String),

    #[error(
        "the account server's sign-in is not valid at this computer's time (its clock may be wrong: set it right and \
         sign in again)"
    )]
    Clock,

    #[error("signed out: the account server no longer accepts this sign-in; sign in again in the launcher")]
    SignedOut,

    #[error("signed out in another program (the launcher, or another game)")]
    SignedOutElsewhere,

    #[error("another account was signed in meanwhile; start again to use it")]
    AccountChanged,

    #[error("the sign-in's file: {0}")]
    File(String),

    #[error("the sign-in's file: {0}")]
    Newer(ssx_files::newer::Newer),

    #[error("another program has been changing the sign-in's file for 10 s; try again")]
    Busy,
}

impl AuthError {
    pub(crate) fn outside(text: &str) -> String {
        shown_max(text, MESSAGE_CHARS).to_string()
    }

    pub fn is_transient(&self) -> bool {
        matches!(self, AuthError::Unreachable(_) | AuthError::Busy)
    }
}

impl From<ssx_files::Error> for AuthError {
    fn from(e: ssx_files::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::WouldBlock => AuthError::Busy,
            _ => AuthError::File(e.to_string()),
        }
    }
}
