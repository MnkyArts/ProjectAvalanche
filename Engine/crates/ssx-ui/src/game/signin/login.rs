use std::collections::VecDeque;

use ssx_ridernet_proto::authentication::Logout;
use ssx_ridernet_proto::online::{self, Pending};
use ssx_ridernet_proto::{Empty, Online, Status};

use super::online::{ERR_NETWORK_INIT, Transition, hub};
use crate::game::ridernet::Link;

pub mod refusal {
    pub const USER_STATE: u32 = 0x8006_0000;
    pub const PRIVILEGE: u32 = 0x8011_0000;
    pub const SERVER_DISCONNECT: u32 = 0x800E_0000;
    pub const AUTH_BANNED: u32 = 0x002B_0001;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AccountPopup {
    #[default]
    None,
    Wanted,
    Up,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Refusal(u32),
    AccountNotAnswered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginData {
    pub gate: bool,
}

#[derive(Debug)]
pub struct UserComponent {
    unk_7bf: bool,
    login_data: Option<LoginData>,
    published: Vec<Event>,
    logouts: Vec<LogoutJob>,
    pub logouts_sent: u32,
    login_in_flight: bool,
    pub account_popup: AccountPopup,
    pub notes: Vec<String>,
}

#[derive(Debug)]
enum LogoutJob {
    Sent(Pending<Logout>),
    NotWritten,
}

impl Default for UserComponent {
    fn default() -> Self {
        let mut c = UserComponent {
            unk_7bf: true,
            login_data: None,
            published: Vec::new(),
            logouts: Vec::new(),
            logouts_sent: 0,
            login_in_flight: false,
            account_popup: AccountPopup::None,
            notes: Vec::new(),
        };
        c.login_data();
        c
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Login {
    Refused(u32),
    Sending,
}

impl UserComponent {
    fn login_data(&mut self) -> &mut LoginData {
        let gate = self.unk_7bf;
        self.login_data.get_or_insert(LoginData { gate })
    }

    pub fn gate(&mut self) -> bool {
        self.login_data().gate
    }

    pub fn slot_b0(&mut self, value: bool) {
        self.unk_7bf = value;
        if let Some(data) = self.login_data.as_mut() {
            data.gate = value;
        }
    }

    fn reset_login_data(&mut self) {
        self.login_data().gate = true;
    }

    pub fn on_hub(&mut self, t: Transition) {
        if t.old >= hub::CONNECTED && t.new < hub::CONNECTED {
            if std::mem::take(&mut self.login_in_flight) {
                self.published.push(Event::Refusal(refusal::SERVER_DISCONNECT));
            }
            self.reset_login_data();
            self.notes.push(format!("the hub fell {} → {}: the login data reset (0x82C55F00), gate set", t.old, t.new));
        }
    }

    // PORT(choice): `XamUserGetXUID` and `XamUserGetName` (refusals 0x80090000, 0x800A0000) read the RiderNet session's
    // account, which a session always has; the privilege is the port's (`signin::status::refresh_user`: held with a
    // session). The console asked Xbox Live for the user's XUID, gamertag and multiplayer privilege.
    pub fn login(&mut self, hub_state: u32, privilege: bool) -> Login {
        if hub_state < hub::CONNECTED {
            return self.publish(refusal::USER_STATE);
        }
        if self.gate() && !privilege {
            return self.publish(refusal::PRIVILEGE);
        }
        Login::Sending
    }

    fn publish(&mut self, value: u32) -> Login {
        self.notes.push(format!("the XboxLogin sender refused: {value:#x} published (0x82C573F0)"));
        self.published.push(Event::Refusal(value));
        Login::Refused(value)
    }

    pub fn publish_event(&mut self, event: Event) {
        self.published.push(event);
    }

    pub fn take_published(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.published)
    }
}

impl UserComponent {
    pub fn cancel_logouts(&mut self, online: &mut dyn Online) {
        for job in self.logouts.drain(..) {
            if let LogoutJob::Sent(pending) = job {
                pending.cancel(online);
                self.notes.push("logout: the waiting request cancelled by the next (0x82BF15D0)".into());
            }
        }
    }

    pub fn send_logout(&mut self, online: &mut dyn Online, connected: bool) {
        if !connected {
            self.logouts.push(LogoutJob::NotWritten);
            self.notes.push("logout: not written (the connection is down), its job carries 0x80060000".into());
            return;
        }
        match online::send::<Logout>(online, &Empty::default()) {
            Ok(pending) => {
                self.logouts_sent = self.logouts_sent.saturating_add(1);
                self.logouts.push(LogoutJob::Sent(pending));
                self.notes.push("logout sent (component 1, command 0x46)".into());
            }
            Err(e) => {
                self.logouts.push(LogoutJob::NotWritten);
                self.notes.push(format!("logout: not written: {e}"));
            }
        }
    }

    pub fn poll_logouts(&mut self, online: &mut dyn Online) -> u32 {
        let mut done = 0;
        let mut i = 0;
        while i < self.logouts.len() {
            let ended = match &self.logouts[i] {
                LogoutJob::NotWritten => true,
                LogoutJob::Sent(pending) => !matches!(pending.poll(online), Status::Pending),
            };
            if ended {
                self.logouts.remove(i);
                self.reset_login_data();
                done += 1;
                self.notes.push("logout completed (0x82C4BD50): the login data reset, gate set".into());
            } else {
                i += 1;
            }
        }
        done
    }

    pub fn logout_waiting(&self) -> bool {
        !self.logouts.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Connect,
    Fetch,
    Wait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectJob {
    phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Connecting,
    Fetching,
    Ended(u32),
}

impl ConnectJob {
    // PORT(choice): the port's check is Util `fetchClientConfig` over HTTPS, and it is the connection as well: below 8
    // it is the connection (its answer is CONNECTED and the configuration at once), above 8 it is FetchClientConfig
    // again; the client configuration is reset to its defaults before each (0x8289CC30 → 0x8289BE38,
    // `RiderNet::connect`). The console connected to Blaze through the redirector first and sent FetchClientConfig
    // once CONNECTED.
    pub fn start(hub_state: u32) -> (Self, Start) {
        match hub_state {
            hub::CONNECT_TRANSITION => (ConnectJob { phase: Phase::Connecting }, Start::Wait),
            s if s < hub::CONNECT_TRANSITION => (ConnectJob { phase: Phase::Connecting }, Start::Connect),
            _ => (ConnectJob { phase: Phase::Fetching }, Start::Fetch),
        }
    }

    pub fn notify(&mut self, t: Transition) {
        if matches!(self.phase, Phase::Ended(_)) {
            return;
        }
        if t.error != 0 {
            self.phase = Phase::Ended(if t.error == ERR_NETWORK_INIT { 1 } else { 2 });
        } else if t.new >= hub::CONNECTED && self.phase == Phase::Connecting {
            self.phase = Phase::Ended(0);
        }
    }

    pub fn poll(&mut self, link: Link) {
        if self.phase == Phase::Fetching && link == Link::Connected {
            self.phase = Phase::Ended(0);
        }
    }

    pub fn end(&self) -> Option<u32> {
        match self.phase {
            Phase::Ended(reason) => Some(reason),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Hub {
    pub manager: super::online::OnlineManager,
    pub component: UserComponent,
    log: VecDeque<(u64, Transition)>,
    seq: u64,
}

const HUB_LOG: usize = 32;

impl Hub {
    pub fn set(&mut self, new: u32, error: u32) {
        if let Some(t) = self.manager.set_hub(new, error) {
            self.listeners(t);
        }
    }

    pub fn pump(&mut self, link: Link) {
        for t in self.manager.pump(link) {
            self.listeners(t);
        }
    }

    fn listeners(&mut self, t: Transition) {
        self.component.on_hub(t);
        self.seq += 1;
        if self.log.len() == HUB_LOG {
            self.log.pop_front();
        }
        self.log.push_back((self.seq, t));
    }

    pub fn register(&self) -> u64 {
        self.seq
    }

    pub fn notifies(&self, cursor: &mut u64) -> Vec<Transition> {
        let out = self.log.iter().filter(|(n, _)| *n > *cursor).map(|(_, t)| *t).collect();
        *cursor = self.seq;
        out
    }

    pub fn state(&self) -> u32 {
        self.manager.hub()
    }
}

pub fn start_connect(hub: &mut Hub) -> (ConnectJob, u64, Start) {
    let cursor = hub.register();
    let (job, start) = ConnectJob::start(hub.state());
    if start == Start::Connect {
        hub.set(hub::NETWORK_INITIALIZE_TRANSITION, 0);
    }
    (job, cursor, start)
}

pub fn selector_kind(value: u32) -> u32 {
    match value {
        0x0013_0001 | 0x0029_0001 | 0x002B_0001 | 0x0020_0001 | 0x002C_0001 => 4,
        0x0010_0001 => 7,
        0x800B_0000 => 5,
        0x800E_0000 | 0x800D_0000 | 0x801C_0000 | 0x4006_0000 => 3,
        _ => 1,
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Asks {
    pub connect: bool,
}

pub struct Ctx<'a> {
    pub online: &'a mut dyn Online,
    pub hub: &'a mut Hub,
    pub link: Link,
    pub account_known: bool,
    pub account_not_answered: bool,
    pub account_suspended: bool,
    pub port_popup: bool,
    pub privilege: bool,
}

impl Ctx<'_> {
    fn login(&mut self) -> Login {
        let state = self.hub.state();
        let login = self.hub.component.login(state, self.privilege);
        if login == Login::Sending {
            self.hub.set(hub::AUTHENTICATE_TRANSITION, 0);
            self.hub.component.login_in_flight = true;
        }
        login
    }

    // PORT(choice): the `XboxLogin` request (component 1, command 0xAA) and its answer are the port's session and the
    // ask of its account (`/v1/session`): the login succeeds once the account is known on a connected link; an ask that
    // ended without it is a failed login that leaves the user connected (a login response's error, the connect
    // transition table's state-9 rows), its listeners told the port's failure (the controller's selector gives it the kind 1 of an error it does
    // not name, 0x8253226C). The console's login was Blaze's, over Xbox Live.
    fn login_answer(&mut self) -> Option<bool> {
        if !self.hub.component.login_in_flight || self.hub.state() != hub::AUTHENTICATE_TRANSITION {
            return None;
        }
        if self.link == Link::Connected && self.account_known {
            self.hub.component.login_in_flight = false;
            self.hub.set(hub::AUTHENTICATED, 0);
            return Some(true);
        }
        if self.link == Link::Connected && self.account_suspended {
            self.hub.component.login_in_flight = false;
            self.hub.set(hub::CONNECTED, 0);
            self.hub.component.publish_event(Event::Refusal(refusal::AUTH_BANNED));
            return Some(false);
        }
        if self.link == Link::Connected && self.account_not_answered {
            self.hub.component.login_in_flight = false;
            self.hub.set(hub::CONNECTED, 0);
            self.hub.component.publish_event(Event::AccountNotAnswered);
            return Some(false);
        }
        None
    }

    pub fn logout(&mut self) {
        self.hub.component.cancel_logouts(self.online);
        if self.hub.state() > hub::AUTHENTICATE_TRANSITION {
            self.hub.set(hub::AUTHENTICATE_TRANSITION, 0);
        }
        let connected = self.link == Link::Connected;
        self.hub.component.send_logout(self.online, connected);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Controller {
    phase: CPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CPhase {
    Start,
    Waiting,
    Delay { kind: u32, count: i32 },
    Popup { kind: u32 },
    Ending { status: u32, at_d: bool },
}

impl Default for Controller {
    fn default() -> Self {
        Controller { phase: CPhase::Start }
    }
}

impl Controller {
    pub fn update(&mut self, cx: &mut Ctx<'_>, events: &[Event]) -> Option<u32> {
        match self.phase {
            CPhase::Start => {
                if cx.hub.manager.state() < super::CONNECTED {
                    self.phase = CPhase::Ending { status: 3, at_d: false };
                } else {
                    // PORT(choice): state 2 (0x8252F350) sends the login without its first post: the disc's EA sign-in
                    // screens are not built (the user's decision of 2026-12-23; `nav::REFUSED`). On the console it
                    // posted 0xC9F7C7E2 (0x8252F370) first, whose flow handler 0x82598160 is GoToScreen(0x13)
                    // `go_to_ssx_login`: `ssxgame.nav`'s SSXBootLogin / SSXReconnectLogin with the `loginbanner` view,
                    // inside which the error screen of `Controller::exit` lives.
                    cx.login();
                    self.phase = CPhase::Waiting;
                }
                None
            }
            CPhase::Waiting => {
                for event in events {
                    match *event {
                        Event::Refusal(refusal::PRIVILEGE) => {
                            cx.hub.component.slot_b0(false);
                            cx.hub.component.notes.push("the controller: privilege refused, the gate cleared".into());
                            cx.login();
                        }
                        Event::Refusal(refusal::AUTH_BANNED) if cx.port_popup && cx.account_suspended => {
                            return self.popup(cx, selector_kind(refusal::AUTH_BANNED));
                        }
                        Event::Refusal(value) => return self.refused(cx, selector_kind(value)),
                        Event::AccountNotAnswered => return self.refused(cx, selector_kind(0)),
                    }
                }
                match cx.login_answer() {
                    Some(true) => Some(0),
                    Some(false) | None => None,
                }
            }
            CPhase::Delay { kind, count } => {
                let count = count - 1;
                if count >= 0 {
                    self.phase = CPhase::Delay { kind, count };
                    return None;
                }
                if super::status::xam_state(cx.link) != 2 {
                    self.phase = CPhase::Ending { status: 2, at_d: false };
                    return None;
                }
                self.exit(cx, kind)
            }
            CPhase::Popup { kind } => {
                if cx.hub.component.account_popup != AccountPopup::Closed {
                    return None;
                }
                cx.hub.component.account_popup = AccountPopup::None;
                self.exit(cx, kind)
            }
            CPhase::Ending { status, at_d: false } => {
                self.phase = CPhase::Ending { status, at_d: true };
                None
            }
            // PORT(choice): without the end's post and its UI writes: the EA sign-in screens are not built (the user's
            // decision of 2026-12-23). On the console 0x8252EDC0 posted 0x9FD4566C (0x8252EE68), whose flow handler
            // 0x825981E0 is GoToScreen(0x1A) `complete_ssx_login` (back out of SSXBootLogin / SSXReconnectLogin), and
            // cleared UI 0x1F8 SSXLOGIN_OPERATION_MODE and, through 0x8252CE50, UI 0x1F5 … 0x1F7, values only those
            // screens' providers read.
            CPhase::Ending { status, at_d: true } => {
                if status != 0 {
                    cx.logout();
                }
                Some(status)
            }
        }
    }

    fn refused(&mut self, cx: &mut Ctx<'_>, kind: u32) -> Option<u32> {
        if super::status::xam_state(cx.link) != 2 {
            self.phase = CPhase::Ending { status: 2, at_d: false };
            return None;
        }
        if kind == 3 || kind == 1 {
            self.phase = CPhase::Delay { kind, count: 10 };
            return None;
        }
        self.exit(cx, kind)
    }

    // PORT(choice): a suspended account's refusal opens the port's own popup in the place of the disc's `loginerror`
    // screen (not built: the user's decision of 2026-12-23), with the selector's text `TXT_ONLINE_ACCOUNT_BANNED` and
    // the suspension's reason and end beside it (the user's decision of 2026-12-25); its OK is the screen's one row
    // `A_OnlineLoginErrorExitLogin` (message 0x46BABF35, handler 0x8252D148), which ran the exit 0x8252CF88. The other
    // refusals keep [`Self::exit`]'s button that runs at once.
    fn popup(&mut self, cx: &mut Ctx<'_>, kind: u32) -> Option<u32> {
        if super::status::xam_state(cx.link) != 2 {
            self.phase = CPhase::Ending { status: 2, at_d: false };
            return None;
        }
        cx.hub.component.account_popup = AccountPopup::Wanted;
        self.phase = CPhase::Popup { kind };
        None
    }

    // PORT(choice): the popup's one button runs at once: its screen `loginerror` is one of the disc's EA sign-in
    // screens, which are not built (the user's decision of 2026-12-23, "leave them out": the browser sign-in is the
    // only one; `nav::REFUSED`). `ssxgame.nav` takes `go_to_ssx_login_error` only inside SSXBootLogin /
    // SSXReconnectLogin, entered by `go_to_ssx_login` (state 2's post, refused too). On the console 0x82531890 wrote
    // UI 0x203 … 0x208 (the kind, the selector's text, "", "", "", `TXT_OK`), posted 0xB58BC475 (flow handler
    // 0x825981F8: GoToScreen(0x18) `go_to_ssx_login_error`) and waited in state 10; the LoginErrorProvider (ctor
    // 0x825AFDA0) showed the text with one row, `A_OnlineLoginErrorExitLogin` (Retry and Cancel need UI 0x206 /
    // 0x207, empty here), whose message 0x46BABF35 (0x825B1420, handler 0x8252D148) ran this exit 0x8252CF88. The
    // player then saw the op's end text, as the port shows it (`super::failure_text` in UI 0x99).
    fn exit(&mut self, cx: &mut Ctx<'_>, status: u32) -> Option<u32> {
        cx.logout();
        self.phase = CPhase::Ending { status, at_d: false };
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntitlementJob {
    phase: EPhase,
    cursor: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EPhase {
    Start,
    Connecting(ConnectJob, u64),
    Login,
    Waiting,
    Ended(u32),
}

impl Default for EntitlementJob {
    fn default() -> Self {
        EntitlementJob { phase: EPhase::Start, cursor: 0 }
    }
}

fn by_value(value: u32) -> u32 {
    if value == ERR_NETWORK_INIT { 2 } else { 1 }
}

impl EntitlementJob {
    fn notified(&mut self, cx: &Ctx<'_>) -> Option<u32> {
        let mut cursor = self.cursor;
        let transitions = cx.hub.notifies(&mut cursor);
        self.cursor = cursor;
        transitions.into_iter().find_map(|t| match t {
            t if t.error != 0 => Some(by_value(t.error)),
            t if t.new == hub::AUTHENTICATED => Some(0),
            _ => None,
        })
    }

    pub fn update(&mut self, cx: &mut Ctx<'_>, events: &[Event]) -> (Option<u32>, Asks) {
        let mut asks = Asks::default();
        loop {
            match self.phase {
                EPhase::Start if cx.hub.manager.state() < super::CONNECTED => {
                    let (job, cursor, start) = start_connect(cx.hub);
                    asks.connect = start != Start::Wait;
                    self.phase = EPhase::Connecting(job, cursor);
                    return (None, asks);
                }
                EPhase::Start => self.phase = EPhase::Login,
                EPhase::Connecting(mut job, mut cursor) => {
                    for t in cx.hub.notifies(&mut cursor) {
                        job.notify(t);
                    }
                    job.poll(cx.link);
                    self.phase = match job.end() {
                        None => EPhase::Connecting(job, cursor),
                        Some(0) => EPhase::Login,
                        Some(reason) => EPhase::Ended(reason),
                    };
                    if matches!(self.phase, EPhase::Connecting(..)) {
                        return (None, asks);
                    }
                }
                EPhase::Login => {
                    self.cursor = cx.hub.register();
                    cx.login();
                    self.phase = EPhase::Waiting;
                    return (None, asks);
                }
                EPhase::Waiting => {
                    let result = self.notified(cx).or_else(|| {
                        events.first().map(|e| match *e {
                            Event::Refusal(value) => by_value(value),
                            Event::AccountNotAnswered => 1,
                        })
                    });
                    let result = result.or_else(|| {
                        cx.login_answer();
                        self.notified(cx)
                    });
                    match result {
                        Some(result) => self.phase = EPhase::Ended(result),
                        None => return (None, asks),
                    }
                }
                EPhase::Ended(result) => {
                    if result != 0 {
                        cx.logout();
                    }
                    return (Some(result), asks);
                }
            }
        }
    }
}
