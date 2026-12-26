use std::path::Path;

use zeroize::Zeroizing;

use crate::discovery::discover;
use crate::error::AuthError;
use crate::issuer::Issuer;
use crate::session::{self, MAX_SESSION_BYTES, Session, session_path};
use crate::token;

#[derive(Debug)]
pub enum SignOut {
    Revoked,
    NotRevoked(AuthError),
    NotSignedIn,
}

enum Held {
    Removed(Option<AuthError>),
    NotSignedIn,
    Failed(AuthError),
}

impl From<ssx_files::Error> for Held {
    fn from(e: ssx_files::Error) -> Self {
        Held::Failed(e.into())
    }
}

pub fn sign_out(app_folder: &Path, issuer: &Issuer) -> Result<SignOut, AuthError> {
    let path = session_path(app_folder);
    let endpoints = discover(issuer);
    let result = ssx_files::update(&path, &session::options(), MAX_SESSION_BYTES, |old| {
        let Some(old) = old.map(Zeroizing::new) else { return Err(Held::NotSignedIn) };
        if let Err(newer) = ssx_files::newer::Syntax::Json.check(&old, session::SESSION_FORMAT) {
            return Err(Held::Failed(AuthError::Newer(newer)));
        }
        let why = match Session::parse(&old) {
            Ok(s) if s.is_for(issuer) => match endpoints {
                Ok(endpoints) => token::revoke(&endpoints.revocation, &s.refresh_token).err(),
                Err(e) => Some(e),
            },
            Ok(_) => Some(AuthError::File("the sign-in was another account server's; it is removed".into())),
            Err(e) => Some(e),
        };
        session::remove_held(&path).map_err(Held::Failed)?;
        Err(Held::Removed(why))
    });
    match result {
        Err(Held::Removed(None)) => Ok(SignOut::Revoked),
        Err(Held::Removed(Some(why))) => Ok(SignOut::NotRevoked(why)),
        Err(Held::NotSignedIn) => Ok(SignOut::NotSignedIn),
        Err(Held::Failed(e)) => Err(e),
        Ok(()) => Err(AuthError::File("the sign-out wrote the session file".into())),
    }
}
