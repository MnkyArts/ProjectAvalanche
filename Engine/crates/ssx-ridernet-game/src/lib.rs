pub mod lanes;
pub mod sign_in;
pub mod tokens;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ssx_ridernet_auth::{Account, Issuer};
use ssx_ridernet_proto::session::{Session as SessionEndpoint, SessionUser};
use ssx_ridernet_proto::util::{ClientConfig, FetchClientConfig};
use ssx_ridernet_proto::{
    ConnectionState, Empty, ErrorAnswer, Offline, Online, OnlineError, Pending, Status, Suspension, Switch,
};
use ssx_ui::game::notifications::{Notifications, Poller};
use ssx_ui::game::ridernet::{Account as AccountAsk, Link, RiderNet, Session, SignInFailure};

pub use lanes::Lanes;
pub use sign_in::{Opener, system_browser};
pub use tokens::AccountTokens;

#[derive(Clone)]
pub struct Setup {
    pub app_folder: PathBuf,
    pub issuer: Result<Issuer, String>,
    pub service: Option<String>,
    pub options: ssx_ridernet::Options,
    pub opener: Opener,
}

impl Setup {
    pub fn of_build(app_folder: PathBuf) -> Self {
        Self {
            app_folder,
            issuer: Issuer::of_build().map_err(|e| e.to_string()),
            service: ssx_core::ridernet::service().url().map(str::to_owned),
            options: ssx_ridernet::Options::default(),
            opener: Arc::new(system_browser),
        }
    }
}

pub const SESSION_RETRY_FIRST: Duration = Duration::from_secs(1);

pub const SESSION_RETRY_MAX: Duration = Duration::from_secs(300);

pub const LOGIN_SESSION_ASKS: u32 = 4;

pub fn session_retry_wait(failures: u32) -> Duration {
    let doubled = SESSION_RETRY_FIRST.saturating_mul(1 << failures.saturating_sub(1).min(20));
    doubled.min(SESSION_RETRY_MAX)
}

struct Current {
    tokens: Arc<AccountTokens>,
    check: Check,
    me: Me,
    me_failures: u32,
    me_due: Option<Instant>,
    config: Option<ClientConfig>,
}

impl Current {
    fn me_failed(&mut self, now: Instant) {
        self.me = Me::Unknown;
        self.me_failures = self.me_failures.saturating_add(1);
        self.me_due = Some(now + session_retry_wait(self.me_failures));
    }
}

enum Me {
    Unknown,
    Pending(Pending<SessionEndpoint>),
    Known(SessionUser),
    Suspended(Suspension),
}

enum Check {
    NotSent,
    Pending(Pending<FetchClientConfig>),
    Answered,
    Failed,
}

pub struct GameRiderNet {
    setup: Setup,
    online: Switch,
    current: Option<Current>,
    sign_in: Option<sign_in::Running>,
    notes: Vec<String>,
    notifications: Notifications,
    poller: Poller,
}

impl std::fmt::Debug for GameRiderNet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GameRiderNet")
            .field("signed_in", &self.current.is_some())
            .field("signing_in", &self.sign_in.is_some())
            .finish_non_exhaustive()
    }
}

impl GameRiderNet {
    pub fn start(setup: Setup) -> Self {
        let mut rn = Self {
            setup,
            online: Switch::default(),
            current: None,
            sign_in: None,
            notes: Vec::new(),
            notifications: Notifications::default(),
            poller: Poller::held(),
        };
        if rn.can_sign_in() {
            let session = rn.entered();
            rn.notes.push(format!("ridernet: at the start {}", described(&session)));
        } else {
            let why = match &rn.setup.issuer {
                Err(e) => e.clone(),
                Ok(_) => "no service in this build".into(),
            };
            rn.notes.push(format!("ridernet: offline: {why}"));
        }
        rn
    }

    fn install(&mut self, account: Account, issuer: &Issuer) -> Result<Session, String> {
        let service = self.setup.service.as_deref().ok_or("no service in this build")?;
        let tokens = Arc::new(AccountTokens::new(account, self.setup.app_folder.clone(), issuer.clone()));
        let source: Arc<dyn ssx_ridernet::TokenSource> = tokens.clone();
        let client = |source| ssx_ridernet::Client::with_options(service, source, self.setup.options.clone());
        let commands = client(Arc::clone(&source)).map_err(|e| e.to_string())?;
        let polls = client(source).map_err(|e| e.to_string())?;
        let session = Session::SignedIn { name: tokens.name().to_owned() };
        self.poller.restart(&mut self.online);
        // PORT(choice): two clients of the session, each its own worker and HTTPS connections: the commands' serial
        // worker and the polls' lane, whose poll the service holds up to 20 s, so that a push reaches the game at its
        // settlement and no command waits behind the poll; the order of the console's one connection is kept across
        // them (`Lanes`). The console's Blaze hub had one connection that carried the answers and the pushes.
        self.online.replace(Box::new(Lanes::new(Box::new(commands), Box::new(polls))));
        let current =
            Current { tokens, check: Check::NotSent, me: Me::Unknown, me_failures: 0, me_due: None, config: None };
        self.current = Some(current);
        Ok(session)
    }

    // PORT(choice): the game counts as connected to RiderNet once the service answered a check that a connect job
    // sends (`RiderNet::connect`: a sign-in op's first check since the count's reset, the entitlement job below 4);
    // the requests since keep it so or not (the client's state). The check is Util `fetchClientConfig` (`CFID` "ssx",
    // no body), its answer kept for the online managers. The console was connected through its Blaze hub over Xbox
    // Live, which the port does not have (the sign-in and HTTPS replace Blaze's session); its connect job 0x828A8BC8
    // connected below 8 (0x8289BD70) and sent the same request (0x828A8CC0 → 0x8289CC30) once CONNECTED.
    fn send_check(&mut self) {
        let Some(current) = self.current.as_mut() else { return };
        current.check = match ssx_ridernet_proto::online::send::<FetchClientConfig>(&mut self.online, &Empty::default())
        {
            Ok(pending) => Check::Pending(pending),
            Err(e) => {
                self.notes.push(format!("ridernet: the connection's check was not sent: {e}"));
                Check::Failed
            }
        };
        // PORT(choice): the signed-in account's entity id and name are asked from the port's endpoint `/v1/session`
        // with the connection's check, once a session (while unanswered again with the next check, and by itself while
        // connected: `retry_me`), and kept until the session ends (a sign-out, another account); the console's online
        // managers read the entity id at +0x20 of the hub's first local user (`FUN_825050B0`), which its Blaze login
        // filled; the port's sign-in replaces Blaze's session.
        if matches!(current.me, Me::Unknown) {
            current.me_failures = 0;
            current.me_due = None;
            self.ask_me(Instant::now());
        }
    }

    fn ask_me(&mut self, now: Instant) {
        let Some(current) = self.current.as_mut() else { return };
        match ssx_ridernet_proto::online::send::<SessionEndpoint>(&mut self.online, &Empty::default()) {
            Ok(pending) => current.me = Me::Pending(pending),
            Err(e) => {
                current.me_failed(now);
                self.notes.push(format!("ridernet: the account's ask was not sent: {e}"));
            }
        }
    }

    // PORT(choice): while connected without the account's id (`/v1/session` not answered: refused, failed, an answer
    // that does not read), `/v1/session` is asked again by itself, 1 s after the first failure, the wait doubling with
    // each failure in a row up to 5 min (the notifications' poll's wait after failures), one ask at a time; an answer
    // ends it. Without it a failed ask stayed failed until a check was sent again, which only a sign-in op's
    // connect job does, and every online manager that needs the id (the feed's
    // sync, the live events) failed for the whole session. The console asked nothing: the online managers read the id
    // at +0x20 of the hub's first local user (FUN_825050B0), which its Blaze login filled before any of them ran.
    fn retry_me(&mut self, now: Instant) {
        let connected = self.link() == Link::Connected;
        let Some(current) = self.current.as_ref() else { return };
        if connected && matches!(current.me, Me::Unknown) && current.me_due.is_none_or(|due| now >= due) {
            self.ask_me(now);
        }
    }

    fn poll_me(&mut self, now: Instant) {
        let Some(current) = self.current.as_mut() else { return };
        let Me::Pending(pending) = &current.me else { return };
        match pending.poll(&mut self.online) {
            Status::Pending => {}
            Status::Ready(Ok(user)) => {
                let name = ssx_core::text::shown_max(user.name.as_str(), 32);
                self.notes.push(format!("ridernet: the account is {name} (id {})", user.id.get()));
                current.me = Me::Known(user);
                current.me_failures = 0;
                current.me_due = None;
            }
            Status::Ready(Err(OnlineError::Refused(ErrorAnswer { suspension: Some(suspension), .. }))) => {
                self.notes.push(format!("ridernet: the account is suspended (until {:?})", suspension.until));
                current.me = Me::Suspended(suspension);
                current.me_failures = 0;
                current.me_due = None;
            }
            Status::Ready(Err(e)) => {
                current.me_failed(now);
                let why = e.to_string();
                let why = ssx_core::text::shown_max(&why, 160);
                let wait = session_retry_wait(current.me_failures).as_secs();
                self.notes.push(format!("ridernet: the account was not answered: {why} (asked again in {wait} s)"));
            }
        }
    }

    fn poll_check(&mut self) {
        let Some(current) = self.current.as_mut() else { return };
        let Check::Pending(pending) = &current.check else { return };
        match pending.poll(&mut self.online) {
            Status::Pending => {}
            Status::Ready(Ok(config)) => {
                current.config = Some(config);
                current.check = Check::Answered;
                self.notes.push("ridernet: connected (the service answered the connection's check)".into());
            }
            Status::Ready(Err(e)) => {
                current.check = Check::Failed;
                let why = e.to_string();
                let why = ssx_core::text::shown_max(&why, 160);
                self.notes.push(format!("ridernet: not connected: the connection's check: {why}"));
            }
        }
    }

    fn poll_notifications(&mut self) {
        let connected = self.link() == Link::Connected;
        let failed = self.poller.update(&mut self.online, connected, Instant::now(), &self.notifications);
        if let Some(e) = failed
            && self.poller.failures() == 1
        {
            let why = e.to_string();
            let why = ssx_core::text::shown_max(&why, 160);
            self.notes.push(format!("ridernet: the notifications' poll failed: {why}"));
        }
    }

    // PORT(choice): a session whose account is suspended while it is logged in ends at its next request that the
    // service refuses so, as a lost connection ends it; on the console a ban took effect at the Blaze server (its
    // content commands' callbacks show no account text) and only the sign-in job's login reaches the selector's
    // `TXT_ONLINE_ACCOUNT_BANNED`, which the port's next connect job's login does.
    fn suspended(&mut self) {
        let Some(current) = self.current.as_mut() else { return };
        let Some(suspension) = current.tokens.take_suspension() else { return };
        if matches!(current.me, Me::Known(_)) {
            if let Check::Pending(pending) = std::mem::replace(&mut current.check, Check::NotSent) {
                pending.cancel(&mut self.online);
            }
            self.notes.push("ridernet: the account was suspended: the connection ends".into());
        }
        if let Me::Pending(pending) = std::mem::replace(&mut current.me, Me::Suspended(suspension)) {
            pending.cancel(&mut self.online);
        }
    }

    fn offline(&mut self, why: &str) {
        if self.current.take().is_some() {
            self.notes.push(format!("ridernet: offline: {why}"));
            self.poller.restart(&mut self.online);
            self.online.replace(Box::new(Offline::default()));
        }
    }
}

impl RiderNet for GameRiderNet {
    fn online(&mut self) -> &mut dyn Online {
        &mut self.online
    }

    fn entered(&mut self) -> Session {
        let Ok(issuer) = self.setup.issuer.clone() else { return Session::NotSignedIn };
        match Account::load(&self.setup.app_folder, &issuer) {
            Ok(Some(account)) => {
                if let Some(current) = &self.current {
                    let signed_in = ssx_ridernet::TokenSource::signed_in(&*current.tokens);
                    if signed_in && current.tokens.id() == account.id() {
                        return Session::SignedIn { name: current.tokens.name().to_owned() };
                    }
                    let why = match signed_in {
                        true => "another account was signed in meanwhile".to_owned(),
                        false => current.tokens.take_ended().unwrap_or_else(|| "the session ended".into()),
                    };
                    self.offline(&why);
                }
                match self.install(account, &issuer) {
                    Ok(session) => {
                        self.notes.push(format!("ridernet: {}", described(&session)));
                        session
                    }
                    Err(e) => {
                        self.notes.push(format!("ridernet: the client did not start: {e}"));
                        Session::NotSignedIn
                    }
                }
            }
            Ok(None) => {
                self.offline("signed out in another program");
                Session::NotSignedIn
            }
            Err(e) => {
                self.offline(&format!("the session cannot be read: {e}"));
                if self.current.is_none() {
                    self.notes.push(format!("ridernet: the session cannot be read: {e}"));
                }
                Session::NotSignedIn
            }
        }
    }

    fn can_sign_in(&self) -> bool {
        self.setup.issuer.is_ok() && self.setup.service.is_some()
    }

    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        let issuer = match &self.setup.issuer {
            Ok(issuer) if self.setup.service.is_some() => issuer.clone(),
            Ok(_) => return Err(SignInFailure::Failed("no service in this build".into())),
            Err(e) => return Err(SignInFailure::Failed(e.clone())),
        };
        if self.sign_in.is_some() {
            return Err(SignInFailure::Failed("a sign-in is under way".into()));
        }
        let setup = &self.setup;
        self.sign_in = Some(sign_in::Running::start(setup.app_folder.clone(), issuer, Arc::clone(&setup.opener))?);
        self.notes.push("ridernet: the sign-in started".into());
        Ok(())
    }

    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        let end = self.sign_in.as_ref()?.poll()?;
        self.sign_in = None;
        let account = match end {
            Ok(account) => account,
            Err(failure) => return Some(Err(failure)),
        };
        let issuer = account.issuer().clone();
        self.offline("the sign-in replaces the session there was");
        Some(self.install(account, &issuer).map_err(SignInFailure::Failed))
    }

    fn cancel_sign_in(&mut self) {
        if let Some(running) = self.sign_in.take() {
            running.cancel();
            self.notes.push("ridernet: the sign-in under way was told to end".into());
        }
    }

    fn link(&self) -> Link {
        let Some(current) = &self.current else { return Link::SignedOut };
        match current.check {
            Check::Pending(_) => Link::Connecting,
            Check::NotSent | Check::Failed => Link::Unreachable,
            Check::Answered => match self.online.state() {
                ConnectionState::Online => Link::Connected,
                ConnectionState::Connecting => Link::Connecting,
                ConnectionState::Unreachable => Link::Unreachable,
                ConnectionState::NotSignedIn => Link::SignedOut,
            },
        }
    }

    fn connect(&mut self) {
        let Some(current) = self.current.as_mut() else { return };
        if matches!(current.check, Check::Pending(_)) {
            return;
        }
        current.config = None;
        if matches!(current.me, Me::Suspended(_)) {
            current.me = Me::Unknown;
        }
        self.notes.push("ridernet: the connection's check sent (a connect job)".into());
        self.send_check();
    }

    fn reset_client_config(&mut self) {
        if let Some(current) = self.current.as_mut() {
            current.config = None;
        }
    }

    // PORT(choice): a sign-out or another account that a request's token found (the launcher signed out or in while
    // the game runs) turns the game's `Online` back to `Offline` at the next frame, and every request then ends on the
    // game's offline path; a RiderNet entry does the same from the session file; on the console a profile's sign-out
    // was the system's (the Guide), which restarted the game.
    fn frame(&mut self) {
        let now = Instant::now();
        self.poll_check();
        self.poll_me(now);
        self.suspended();
        let ended = self.current.as_ref().filter(|c| !ssx_ridernet::TokenSource::signed_in(&*c.tokens));
        if let Some(current) = ended {
            let why = current.tokens.take_ended().unwrap_or_else(|| "the session ended".into());
            self.offline(&why);
        }
        self.retry_me(now);
        self.poll_notifications();
    }

    fn notifications(&self) -> &Notifications {
        &self.notifications
    }

    fn me(&self) -> Option<&SessionUser> {
        match &self.current.as_ref()?.me {
            Me::Known(user) => Some(user),
            Me::Unknown | Me::Pending(_) | Me::Suspended(_) => None,
        }
    }

    // PORT(choice): the account is being asked while an ask of `/v1/session` is under way, without a session, and
    // while fewer than 4 asks in a row have failed (LOGIN_SESSION_ASKS: the first and the re-asks after 1 s, 2 s and
    // 4 s, all within the 10 s the console's Blaze requests had before ERR_TIMEOUT 0x40050000: `li r8,0x2710` at
    // 0x82BF319C, 0x82C544D8 passes 10000); after the 4th failure it is not answered, and the sign-in op's login,
    // which waits while it is asked, ends with its failure (result 1) instead of waiting for as long as the link stays
    // connected (a refusal that lasts would hold it for good).
    // The re-asks go on (up to 5 min apart), so a later answer brings the account for the managers and the next op.
    // The console's login job 0x82537360 waited for its Blaze login, which filled the hub's local user.
    fn account(&self) -> AccountAsk {
        let Some(current) = self.current.as_ref() else { return AccountAsk::Asking };
        match current.me {
            Me::Known(_) => AccountAsk::Known,
            Me::Suspended(_) => AccountAsk::Suspended,
            Me::Pending(_) => AccountAsk::Asking,
            Me::Unknown if current.me_failures < LOGIN_SESSION_ASKS => AccountAsk::Asking,
            Me::Unknown => AccountAsk::NotAnswered,
        }
    }

    fn suspension(&self) -> Option<&Suspension> {
        match &self.current.as_ref()?.me {
            Me::Suspended(suspension) => Some(suspension),
            Me::Unknown | Me::Pending(_) | Me::Known(_) => None,
        }
    }

    fn client_config(&self) -> Option<&ClientConfig> {
        self.current.as_ref()?.config.as_ref()
    }

    fn take_notes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notes)
    }

    fn datagrams(&self) -> Box<dyn ssx_ridernet_proto::bigworld::Datagrams> {
        Box::new(ssx_ridernet::UdpDatagrams::new())
    }
}

fn described(session: &Session) -> String {
    match session {
        Session::NotSignedIn => "not signed in".into(),
        Session::SignedIn { name } => format!("signed in as {}", ssx_core::text::shown_max(name, 32)),
    }
}

#[cfg(test)]
mod tests;
