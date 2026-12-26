use crate::game::fe::menus::menu;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::ridernet::{Link, Session, SignInFailure};
use crate::game::signin::glue::End;
use crate::game::signin::status::ONLINE_ENABLED;

pub const PROMPT: &str = "ava_ridernet_signin";
pub const WAIT: &str = "ava_ridernet_wait";
pub const WAIT_CLOSE: &str = "ava_ridernet_wait_close";
pub const MESSAGE: &str = "ava_ridernet_message";
pub const ACCOUNT: &str = "ava_ridernet_account";
pub const SIGN_IN_ACTION: &str = "do_ava_ridernet_signin";
pub const CANCEL_ACTION: &str = "do_ava_ridernet_cancel";
pub const CLOSED_ACTION: &str = "do_ava_ridernet_closed";
pub const ACCOUNT_ACTION: &str = "do_ava_ridernet_account_closed";
const RIDERNET_HOME: &str = "open_activity_feed";
const LIVE_EVENTS: &str = "A_MenuLiveEvents";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flow {
    #[default]
    Idle,
    Prompt,
    SigningIn,
    Connecting,
    Message,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Entry {
    #[default]
    LiveEvents,
    RiderNet,
    Connect,
}

#[derive(Clone, Debug, Default)]
pub struct SignInFlow {
    pub flow: Flow,
    pub entry: Entry,
    pub completed: Option<End>,
    pub posted: bool,
    pub wait_closed: bool,
}

pub fn sign_in_ended(fe: &mut FrontEnd, end: End) {
    if fe.ava.ridernet.flow == Flow::Connecting {
        fe.ava.ridernet.completed = Some(end);
    }
}

pub fn rider_net(fe: &mut FrontEnd, env: &mut FeEnv) -> bool {
    if !fe.ava.hub.on || !env.ridernet.can_sign_in() {
        return false;
    }
    if fe.ava.ridernet.flow != Flow::Idle {
        return true;
    }
    match env.ridernet.entered() {
        // PORT(choice): entering RiderNet's home with no RiderNet session (and a RiderNet in this build) brings the
        // port's sign-in prompt first; Sign in goes on as at Global Events' gate and then into the home, Cancel into
        // the home offline as the disc opens it (its Settings and Credits stay reachable). The console had no gate
        // there: `A_MenuRiderNet` raised `open_activity_feed` at once.
        Session::NotSignedIn => {
            fe.ava.ridernet.entry = Entry::RiderNet;
            prompt(fe, env);
            true
        }
        Session::SignedIn { name } => {
            fe.note(format!("ridernet: entered, signed in as {}", ssx_core::text::shown_max(&name, 32)));
            false
        }
    }
}

pub fn gate(fe: &mut FrontEnd, env: &mut FeEnv) -> bool {
    open(fe, env, Entry::LiveEvents)
}

pub fn connect_to_server(fe: &mut FrontEnd, env: &mut FeEnv) -> bool {
    open(fe, env, Entry::Connect)
}

fn open(fe: &mut FrontEnd, env: &mut FeEnv, entry: Entry) -> bool {
    if !fe.ava.hub.on || !env.ridernet.can_sign_in() {
        return false;
    }
    if fe.ava.ridernet.flow != Flow::Idle {
        return true;
    }
    fe.ava.ridernet.entry = entry;
    match env.ridernet.entered() {
        Session::NotSignedIn => prompt(fe, env),
        Session::SignedIn { name } => {
            fe.note(format!("ridernet: {entry:?}, signed in as {}", ssx_core::text::shown_max(&name, 32)));
            connecting(fe, env, true);
        }
    }
    true
}

fn prompt(fe: &mut FrontEnd, env: &mut FeEnv) {
    // PORT(choice): with no RiderNet session the gate's popup is the port's: RiderNet's words, Sign in (the disc's
    // `TXT_SIGN_IN`) opens the account server's sign-in page in the system browser, Cancel (`TXT_CANCEL`) closes it as
    // the disc's OK closed its own; the console's popup (`fe_online_user_required_gate.pop`, body
    // `TXT_ONLINE_REQUIRED`, one OK) asked for an Xbox Live account, whose sign-in was the console's (Xbox Live's guide,
    // outside the game).
    fe.note(format!("ridernet: the prompt asks for a sign-in ({:?})", fe.ava.ridernet.entry));
    env.nav_events.push(PROMPT.into());
    fe.ava.ridernet.flow = Flow::Prompt;
}

fn connecting(fe: &mut FrontEnd, env: &mut FeEnv, open: bool) {
    if open || fe.ava.ridernet.flow != Flow::Connecting {
        fe.ava.ridernet.posted = false;
    }
    {
        let completed = fe.ava.ridernet.completed.take();
        if let Some(end) = completed
            && let Some(key) = end.text
        {
            fe.note(format!("ridernet: the online sign-in op ended with result {}: {key}", end.result));
            if !open {
                fe.busy.set_connecting(env, false);
            }
            op_failed(fe, env, key, !open);
            return;
        }
        let ended = completed.is_some();
        if (fe.signin.logged_in() || ended) && !fe.signin.running() {
            if !open {
                close_wait(fe, env);
                fe.busy.set_connecting(env, false);
            }
            if fe.signin.logged_in() {
                fe.ava.ridernet.flow = Flow::Idle;
                go_on(fe, env);
            } else {
                offline(fe, env);
            }
            return;
        }
        // PORT(choice): the port's own sign-in flow (its prompt's Sign in, or the gate's connection for a player
        // signed in) posts `FEOnlineStartSigninMessage` (0x4F4EBFD3, handled by 0x82397890: the check
        // count reset, the online sign-in op made) as the console's screen 0x45 did when the player chose to sign in
        // there (`do_fe_signin` 0x825982D0); the port's sign-in screen takes the place of that action, and a failed
        // op's text (UI 0x99, from its end 0x823976C0) ends that screen in the port's message popup. After a drop the
        // disc's own reconnect route posts it (screen 0x45's `do_fe_signin`, `signin::reconnect`).
        if !fe.signin.running() && !fe.ava.ridernet.posted {
            fe.ava.ridernet.posted = true;
            fe.signin.start_sign_in_message(env.values);
            fe.note("ridernet: FEOnlineStartSigninMessage posted (0x82397890: the online sign-in op made)");
        }
    }
    if open {
        wait(fe, env, "TXT_AVA_RIDERNET_CONNECTING_BODY");
    }
    fe.ava.ridernet.flow = Flow::Connecting;
}

fn wait(fe: &mut FrontEnd, env: &mut FeEnv, body: &str) {
    let text = env.loc.text(body).to_string();
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, crate::game::fe::ava::shown(&text, glyphs.as_ref()));
    env.nav_events.push(WAIT.into());
    fe.ava.ridernet.wait_closed = false;
    fe.busy.set_connecting(env, true);
}

fn close_wait(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !std::mem::take(&mut fe.ava.ridernet.wait_closed) {
        env.nav_events.push(WAIT_CLOSE.into());
    }
}

fn op_failed(fe: &mut FrontEnd, env: &mut FeEnv, key: &str, wait_up: bool) {
    if wait_up {
        close_wait(fe, env);
    }
    let text = env.loc.text(key).to_string();
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, crate::game::fe::ava::shown(&text, glyphs.as_ref()));
    env.nav_events.push(MESSAGE.into());
    fe.ava.ridernet.flow = Flow::Message;
}

fn go_on(fe: &mut FrontEnd, env: &mut FeEnv) {
    match fe.ava.ridernet.entry {
        // PORT(choice): once the port's sign-in (or its connection) from Global Events' gate is done, the game runs the
        // player's choice again (the main menu's `A_MenuLiveEvents`), so that the disc's own route follows with the
        // values online (FE event 3, screen 4); the console's gate had one OK (`fe_online_user_required_gate.pop`) and
        // its sign-in was Xbox Live's, outside the game.
        Entry::LiveEvents if env.values.bool(ONLINE_ENABLED) => {
            fe.note("ridernet: connected; Global Events chosen again");
            menu::action(fe, env, LIVE_EVENTS);
        }
        Entry::LiveEvents => fe.note("ridernet: connected, but the online values are not shown yet"),
        Entry::RiderNet => {
            fe.note("ridernet: RiderNet entered");
            env.nav_events.push(RIDERNET_HOME.into());
        }
        Entry::Connect => fe.note("ridernet: connected from the main menu"),
    }
}

fn offline(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.ava.ridernet.flow = Flow::Idle;
    if fe.ava.ridernet.entry == Entry::RiderNet {
        fe.note("ridernet: RiderNet entered offline");
        env.nav_events.push(RIDERNET_HOME.into());
    }
}

pub fn nav_action(fe: &mut FrontEnd, env: &mut FeEnv, name: &str) {
    match name {
        SIGN_IN_ACTION => match env.ridernet.begin_sign_in() {
            // PORT(choice): the game waits for the sign-in and the connection in a popup of its own with the busy icon
            // ("Connecting") and Cancel, the account server's page in the system browser; the console had Xbox Live's
            // sign-in UI.
            Ok(()) => {
                fe.note("ridernet: the sign-in waits for the browser");
                wait(fe, env, "TXT_AVA_RIDERNET_WAIT_BODY");
                fe.ava.ridernet.flow = Flow::SigningIn;
            }
            Err(failure) => failed(fe, env, &failure, false),
        },
        CANCEL_ACTION => {
            if fe.ava.ridernet.flow == Flow::SigningIn {
                env.ridernet.cancel_sign_in();
                fe.note("ridernet: the sign-in was cancelled");
            } else {
                fe.note("ridernet: the wait for the connection was cancelled");
            }
            fe.busy.set_connecting(env, false);
            offline(fe, env);
        }
        CLOSED_ACTION => offline(fe, env),
        ACCOUNT_ACTION => account::closed(fe),
        _ => {}
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    crate::game::fe::ridernet::friends::frame(fe, env);
    account::frame(fe, env);
    match fe.ava.ridernet.flow {
        Flow::SigningIn => match env.ridernet.poll_sign_in() {
            None => {}
            Some(Ok(session)) => {
                fe.note(format!("ridernet: {}; connecting", described(&session)));
                connecting(fe, env, false);
            }
            Some(Err(failure)) => {
                fe.busy.set_connecting(env, false);
                failed(fe, env, &failure, true);
            }
        },
        Flow::Connecting => match env.ridernet.link() {
            Link::Connecting | Link::Connected | Link::Unreachable => connecting(fe, env, false),
            Link::SignedOut => {
                fe.busy.set_connecting(env, false);
                fe.note("ridernet: signed out while connecting");
                close_wait(fe, env);
                offline(fe, env);
            }
        },
        Flow::Idle | Flow::Prompt | Flow::Message => {}
    }
}

fn failed(fe: &mut FrontEnd, env: &mut FeEnv, failure: &SignInFailure, wait_up: bool) {
    fe.note(format!("ridernet: the sign-in ended without a sign-in: {failure:?}"));
    let (key, detail) = match failure {
        SignInFailure::Cancelled => {
            if wait_up {
                close_wait(fe, env);
            }
            offline(fe, env);
            return;
        }
        SignInFailure::Denied(t) => ("TXT_AVA_RIDERNET_DENIED", t.as_str()),
        SignInFailure::TimedOut => ("TXT_AVA_RIDERNET_TIMED_OUT", ""),
        SignInFailure::Unreachable(t) => ("TXT_AVA_RIDERNET_UNREACHABLE", t.as_str()),
        SignInFailure::NoBrowser(t) => ("TXT_AVA_RIDERNET_NO_BROWSER", t.as_str()),
        SignInFailure::Failed(t) => ("TXT_AVA_RIDERNET_FAILED", t.as_str()),
    };
    message(fe, env, key, detail, wait_up);
}

fn message(fe: &mut FrontEnd, env: &mut FeEnv, key: &str, detail: &str, wait_up: bool) {
    if wait_up {
        close_wait(fe, env);
    }
    let body = env.loc.format(key, &[detail]);
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, crate::game::fe::ava::shown(&body, glyphs.as_ref()));
    env.nav_events.push(MESSAGE.into());
    fe.ava.ridernet.flow = Flow::Message;
}

fn described(session: &Session) -> String {
    match session {
        Session::NotSignedIn => "not signed in".into(),
        Session::SignedIn { name } => format!("signed in as {}", ssx_core::text::shown_max(name, 32)),
    }
}

pub mod account;
#[cfg(test)]
mod tests;
