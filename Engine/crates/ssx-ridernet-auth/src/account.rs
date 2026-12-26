use core::time::Duration;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use zeroize::Zeroizing;

use crate::discovery::{Endpoints, discover};
use crate::error::AuthError;
use crate::id_token;
use crate::issuer::Issuer;
use crate::session::{self, MAX_SESSION_BYTES, Session, session_path};
use crate::token::{self, Failure, Tokens};

// PORT(choice): 30 s before an access token expires it is refreshed, as RiderNet's design asks: a request made with it
// still reaches the service before it expires, over a slow link and with the clocks 30 s apart; Keycloak's access
// tokens live 300 s in realm community, so one is used for 270 s. The console had Xbox Live's tokens.
pub(crate) const REFRESH_BEFORE: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct AccessToken(Zeroizing<String>);

impl AccessToken {
    pub fn secret(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccessToken(..)")
    }
}

struct Cached {
    token: AccessToken,
    until: Instant,
}

#[derive(Default)]
struct Kept {
    endpoints: Option<Endpoints>,
    access: Option<Cached>,
}

pub struct Account {
    issuer: Issuer,
    path: PathBuf,
    sub: String,
    name: String,
    kept: Mutex<Kept>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account").field("issuer", &self.issuer.url()).finish_non_exhaustive()
    }
}

enum Held {
    Failed(AuthError),
    SignedOut,
}

impl From<ssx_files::Error> for Held {
    fn from(e: ssx_files::Error) -> Self {
        Held::Failed(e.into())
    }
}

impl From<AuthError> for Held {
    fn from(e: AuthError) -> Self {
        Held::Failed(e)
    }
}

impl Account {
    pub fn load(app_folder: &Path, issuer: &Issuer) -> Result<Option<Account>, AuthError> {
        let path = session_path(app_folder);
        Ok(session::read(&path)?.filter(|s| s.is_for(issuer)).map(|s| Account::of(issuer, path, &s, None)))
    }

    pub(crate) fn of(issuer: &Issuer, path: PathBuf, s: &Session, first: Option<(Endpoints, &Tokens)>) -> Account {
        let mut kept = Kept::default();
        if let Some((endpoints, tokens)) = first {
            kept.endpoints = Some(endpoints);
            kept.access = cached(tokens);
        }
        Account { issuer: issuer.clone(), path, sub: s.sub.clone(), name: s.name.clone(), kept: Mutex::new(kept) }
    }

    pub fn id(&self) -> &str {
        &self.sub
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn issuer(&self) -> &Issuer {
        &self.issuer
    }

    pub fn access_token(&self) -> Result<AccessToken, AuthError> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(c) = kept.access.as_ref().filter(|c| Instant::now() < c.until) {
            return Ok(c.token.clone());
        }
        self.refresh(&mut kept)
    }

    pub fn fresh_access_token(&self) -> Result<AccessToken, AuthError> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.access = None;
        self.refresh(&mut kept)
    }
}

fn cached(tokens: &Tokens) -> Option<Cached> {
    let left = tokens.lifetime.checked_sub(REFRESH_BEFORE).filter(|d| !d.is_zero())?;
    Some(Cached { token: AccessToken(tokens.access.clone()), until: Instant::now() + left })
}

impl Account {
    fn endpoints(&self, kept: &mut Kept) -> Result<Endpoints, AuthError> {
        if let Some(e) = &kept.endpoints {
            return Ok(e.clone());
        }
        let e = discover(&self.issuer)?;
        kept.endpoints = Some(e.clone());
        Ok(e)
    }

    fn refresh(&self, kept: &mut Kept) -> Result<AccessToken, AuthError> {
        let endpoints = self.endpoints(kept)?;
        let mut got: Option<Tokens> = None;
        let result = ssx_files::update(&self.path, &session::options(), MAX_SESSION_BYTES, |old| {
            let old = Zeroizing::new(old.ok_or(Held::Failed(AuthError::SignedOutElsewhere))?);
            let mut s = Session::parse(&old)?;
            if !s.is_for(&self.issuer) || s.sub != self.sub {
                return Err(Held::Failed(AuthError::AccountChanged));
            }
            let tokens = match token::refresh(&endpoints.token, &s.refresh_token) {
                Ok(tokens) => tokens,
                Err(Failure::InvalidGrant(_)) => {
                    session::remove_held(&self.path)?;
                    return Err(Held::SignedOut);
                }
                Err(Failure::Other(e)) => return Err(Held::Failed(e)),
            };
            if let Some(id) = &tokens.id_token {
                let who = id_token::check(id, self.issuer.url(), ssx_core::ridernet::CLIENT_ID, None, id_token::now())?;
                if who.sub != self.sub {
                    return Err(Held::Failed(AuthError::Malformed(
                        "a refreshed ID token names another account".into(),
                    )));
                }
                s.name = who.name;
            }
            if let Some(newest) = &tokens.refresh {
                s.refresh_token = newest.clone();
            }
            let mut bytes = s.to_bytes()?;
            got = Some(tokens);
            Ok(std::mem::take(&mut *bytes))
        });
        match result {
            Ok(()) => {}
            Err(Held::SignedOut) => {
                kept.access = None;
                return Err(AuthError::SignedOut);
            }
            Err(Held::Failed(e)) => {
                if matches!(e, AuthError::SignedOutElsewhere | AuthError::AccountChanged) {
                    kept.access = None;
                }
                return Err(e);
            }
        }
        let tokens = got.ok_or_else(|| AuthError::File("the session's update ended without its tokens".into()))?;
        kept.access = cached(&tokens);
        Ok(AccessToken(tokens.access.clone()))
    }
}
