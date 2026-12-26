use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use ssx_ridernet::{AccessToken, TokenError, TokenRequest, TokenSource};
use ssx_ridernet_auth::{Account, AuthError, Issuer};

pub struct AccountTokens {
    account: Account,
    app_folder: PathBuf,
    issuer: Issuer,
    signed_in: AtomicBool,
    ended: Mutex<Option<String>>,
    suspension: Mutex<Option<ssx_ridernet_proto::Suspension>>,
}

impl std::fmt::Debug for AccountTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountTokens").field("signed_in", &self.signed_in()).finish_non_exhaustive()
    }
}

impl AccountTokens {
    pub fn new(account: Account, app_folder: PathBuf, issuer: Issuer) -> Self {
        Self {
            account,
            app_folder,
            issuer,
            signed_in: AtomicBool::new(true),
            ended: Mutex::new(None),
            suspension: Mutex::new(None),
        }
    }

    pub fn id(&self) -> &str {
        self.account.id()
    }

    pub fn name(&self) -> &str {
        self.account.name()
    }

    pub fn take_suspension(&self) -> Option<ssx_ridernet_proto::Suspension> {
        self.suspension.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    pub fn take_ended(&self) -> Option<String> {
        self.ended.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn end(&self, why: &AuthError) -> TokenError {
        if self.signed_in.swap(false, Ordering::AcqRel) {
            *self.ended.lock().unwrap_or_else(PoisonError::into_inner) = Some(why.to_string());
        }
        TokenError::SignedOut
    }

    fn still_signed_in(&self) -> Result<(), TokenError> {
        match ssx_ridernet_auth::stored(&self.app_folder, &self.issuer) {
            Ok(Some(stored)) if stored.id == self.account.id() => Ok(()),
            Ok(Some(_)) => Err(self.end(&AuthError::AccountChanged)),
            Ok(None) => Err(self.end(&AuthError::SignedOutElsewhere)),
            Err(e) => Err(TokenError::Unavailable(e.to_string())),
        }
    }
}

impl TokenSource for AccountTokens {
    fn signed_in(&self) -> bool {
        self.signed_in.load(Ordering::Acquire)
    }

    fn suspended(&self, suspension: &ssx_ridernet_proto::Suspension) {
        *self.suspension.lock().unwrap_or_else(PoisonError::into_inner) = Some(suspension.clone());
    }

    fn access_token(&self, request: TokenRequest) -> Result<AccessToken, TokenError> {
        if !self.signed_in() {
            return Err(TokenError::SignedOut);
        }
        if Instant::now() >= request.until {
            return Err(TokenError::TimedOut);
        }
        self.still_signed_in()?;
        let token = if request.fresh { self.account.fresh_access_token() } else { self.account.access_token() };
        match token {
            Ok(token) => AccessToken::new(token.secret().to_owned()).ok_or_else(|| {
                TokenError::Unavailable("the account server's access token is not one a request can carry".into())
            }),
            Err(e @ (AuthError::SignedOut | AuthError::SignedOutElsewhere | AuthError::AccountChanged)) => {
                Err(self.end(&e))
            }
            Err(e) => Err(TokenError::Unavailable(e.to_string())),
        }
    }
}
