use super::glue::Creator;
use super::status;
use crate::game::fe::popup::POPUP_BODY;
use crate::game::fe::screens::id;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::value_names::ui_key;

pub const RECONNECTING_MODE: u16 = ui_key("ONLINE_RECONNECTING_MODE");
pub const DO_FE_SIGNIN: &str = "do_fe_signin";
pub const DO_RECONNECT_SUCCESS: &str = "do_reconnect_success";
pub const DO_RECONNECT_CANCEL: &str = "do_reconnect_cancel";
pub const SIGNIN_SUCCESS: &str = "fe_signin_success";
pub const SIGNIN_FAILED: &str = "fe_signin_failed";
const BACKGROUND_ENABLE: &str = "backgroundcontainer_enable";

pub fn nav_action(fe: &mut FrontEnd, env: &mut FeEnv, name: &str) -> bool {
    match name {
        DO_FE_SIGNIN => do_fe_signin(fe, env),
        DO_RECONNECT_SUCCESS => success(fe, env),
        DO_RECONNECT_CANCEL => cancel(fe, env),
        _ => return false,
    }
    true
}

fn do_fe_signin(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.set_screen(id::FE_RECONNECT);
    fe.signin.start_sign_in_message(env.values);
    env.nav_events.push(BACKGROUND_ENABLE.into());
    fe.note("do_fe_signin (0x825982D0): screen 0x45, FEOnlineStartSigninMessage (0x82397890: the online sign-in op)");
}

pub fn complete(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(end) = fe.signin.take_end(Creator::StartSignIn) else { return };
    if let Some(key) = end.text {
        let text = env.loc.text(key).to_string();
        env.values.set_str(POPUP_BODY, text);
    }
    status::refresh_user(fe, env.values, env.ridernet.link());
    let event = if end.result == 0 { SIGNIN_SUCCESS } else { SIGNIN_FAILED };
    env.nav_events.push(event.into());
    fe.note(format!(
        "the online sign-in op ended (0x823976C0: result {}): FEOnlineCompleteSigninMessage {{{}}}, {event}",
        end.result,
        u8::from(end.result != 0)
    ));
    crate::game::fe::ava::ridernet::sign_in_ended(fe, end);
}

fn take_mode(env: &mut FeEnv) -> i32 {
    let mode = env.values.int(RECONNECTING_MODE);
    env.values.set_int(RECONNECTING_MODE, 0);
    mode
}

fn success(fe: &mut FrontEnd, env: &mut FeEnv) {
    let mode = take_mode(env);
    fe.note(format!("do_reconnect_success (0x82598600): ONLINE_RECONNECTING_MODE {mode}"));
    match mode {
        2 => {
            fe.note("FE manager event 2 (FEMoveFromModeSelectToGlobe {0}): game mode 0");
            fe.set_game_mode(env, 0);
            fe.go_to_screen(env, id::EXPLORE_WALL_MENU);
        }
        3 => {
            fe.note("FE manager event 3 (FEMoveFromModeSelectToGlobe {3}): game mode 3");
            fe.set_game_mode(env, 3);
            fe.go_to_screen(env, id::GLOBAL_WALL_MENU);
        }
        _ => fe.go_to_screen(env, id::MAIN_MENU),
    }
}

fn cancel(fe: &mut FrontEnd, env: &mut FeEnv) {
    let mode = take_mode(env);
    fe.note(format!("do_reconnect_cancel (0x82598710): ONLINE_RECONNECTING_MODE {mode}"));
    let screen = if mode == 2 { id::EXPLORE_RANGE } else { id::MAIN_MENU };
    fe.go_to_screen(env, screen);
}
