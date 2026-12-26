use core::time::Duration;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crate::account::Account;
use crate::discovery::{Endpoints, discover};
use crate::error::AuthError;
use crate::id_token;
use crate::issuer::Issuer;
use crate::loopback::{Callback, Expect, Listener, Program};
use crate::pkce::Secrets;
use crate::session::{self, Session, session_path};
use crate::token::{self, Failure};

// PORT(choice): 30 minutes for the sign-in in the browser, Keycloak's "Login timeout" of realm community
// (accessCodeLifespanLogin 1800 s in its export): the port stays open as long as a login there can still end, so a
// slow sign-in (a password reset by e-mail) still reaches the launcher. The console signed in through Xbox Live's
// own sign-in screen (XamShowSigninUI).
pub const BROWSER_TIME_LIMIT: Duration = Duration::from_secs(30 * 60);

const MAX_REPLACED_BYTES: u64 = 1024 * 1024;

const SCOPE: &str = "openid offline_access";

pub struct SignIn {
    issuer: Issuer,
    endpoints: Endpoints,
    listener: Listener,
    secrets: Secrets,
    url: String,
    began: Instant,
    program: Program,
}

impl std::fmt::Debug for SignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignIn").field("issuer", &self.issuer.url()).finish_non_exhaustive()
    }
}

impl SignIn {
    pub fn begin(issuer: &Issuer) -> Result<SignIn, AuthError> {
        Self::begin_in(issuer, Program::Launcher)
    }

    pub fn begin_in(issuer: &Issuer, program: Program) -> Result<SignIn, AuthError> {
        let endpoints = discover(issuer)?;
        let listener = Listener::bind()?;
        let secrets = Secrets::new()?;
        let mut url = endpoints.authorization.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", ssx_core::ridernet::CLIENT_ID)
            .append_pair("redirect_uri", &listener.redirect_uri())
            .append_pair("scope", SCOPE)
            .append_pair("state", &secrets.state)
            .append_pair("nonce", &secrets.nonce)
            .append_pair("code_challenge", &secrets.challenge())
            .append_pair("code_challenge_method", "S256");
        let began = Instant::now();
        Ok(SignIn { issuer: issuer.clone(), endpoints, listener, secrets, url: url.into(), began, program })
    }

    pub fn browser_url(&self) -> &str {
        &self.url
    }

    pub fn finish(self, app_folder: &Path, cancel: &AtomicBool) -> Result<Account, AuthError> {
        let deadline = self.began + BROWSER_TIME_LIMIT;
        self.finish_by(app_folder, cancel, deadline)
    }

    pub(crate) fn finish_by(
        self,
        app_folder: &Path,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<Account, AuthError> {
        let expect = Expect {
            state: self.secrets.state.clone(),
            issuer: self.issuer.url().to_owned(),
            port: self.listener.port(),
            program: self.program,
        };
        let code = match self.listener.wait(expect, deadline, cancel)? {
            Callback::Code(code) => code,
            Callback::Error { error, description } => {
                return Err(AuthError::Denied(match description {
                    Some(d) => format!("{} ({})", AuthError::outside(&error), AuthError::outside(&d)),
                    None => AuthError::outside(&error),
                }));
            }
        };
        let redirect_uri = self.listener.redirect_uri();
        drop(self.listener);
        let tokens = match token::exchange(&self.endpoints.token, &code, &redirect_uri, self.secrets.verifier()) {
            Ok(tokens) => tokens,
            Err(Failure::InvalidGrant(why)) => {
                return Err(AuthError::Refused(format!("the sign-in's code ({why}); sign in again")));
            }
            Err(Failure::Other(e)) => return Err(e),
        };
        if tokens.scope.as_deref().is_some_and(|s| !s.split(' ').any(|s| s == "offline_access")) {
            return Err(AuthError::Refused(
                "the account server gave no offline access (scope offline_access) to this client".into(),
            ));
        }
        let refresh = tokens
            .refresh
            .clone()
            .ok_or_else(|| AuthError::Malformed("its token endpoint gave no refresh token".into()))?;
        let id = tokens.id_token.as_deref().ok_or_else(|| AuthError::Malformed("no ID token".into()))?;
        let who = id_token::check(
            id,
            self.issuer.url(),
            ssx_core::ridernet::CLIENT_ID,
            Some(&self.secrets.nonce),
            id_token::now(),
        )?;
        let s = Session {
            issuer: self.issuer.url().to_owned(),
            client_id: ssx_core::ridernet::CLIENT_ID.to_owned(),
            refresh_token: refresh,
            sub: who.sub,
            name: who.name,
        };
        let path = session_path(app_folder);
        write(&path, &s)?;
        Ok(Account::of(&self.issuer, path, &s, Some((self.endpoints, &tokens))))
    }
}

fn write(path: &Path, s: &Session) -> Result<(), AuthError> {
    if let Some(folder) = path.parent() {
        ssx_files::create_dir_all(folder)?;
    }
    let mut bytes = s.to_bytes()?;
    ssx_files::update(path, &session::options(), MAX_REPLACED_BYTES, |old: Option<Vec<u8>>| {
        if let Some(old) = old {
            ssx_files::newer::Syntax::Json.check(&old, session::SESSION_FORMAT).map_err(AuthError::Newer)?;
        }
        Ok::<_, AuthError>(std::mem::take(&mut *bytes))
    })
}
