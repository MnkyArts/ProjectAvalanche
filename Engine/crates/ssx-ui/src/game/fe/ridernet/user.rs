use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::activity::welcome::{Member, Selected};
use crate::game::fe::savemgr::{self, SaveEnd};
use crate::game::fe::screens::id::{MAIN_MENU, WELCOME_HUB};
use crate::game::fe::{FeEnv, FrontEnd, busy};
use crate::game::loc::Localization;
use crate::game::ridernet::Link;
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

const USER_GAMERTAG: u16 = ui_key("USER_gamertag");
const USER_IMAGEURL: u16 = ui_key("USER_imageurl");
const USER_ONLINESTATUS: u16 = ui_key("USER_onlinestatus");

#[derive(Clone, Debug, Default)]
pub struct UserData {
    pub drop_info_shown: bool,
    pub adjust: i64,
}

pub const DP_DIMMER: &str = "dp_dimmer_state";

#[derive(Clone, Debug, Default)]
pub struct Dimmer {
    pub state: String,
    pub action: i32,
    pub queue: std::collections::VecDeque<(i32, String)>,
}

impl Dimmer {
    pub fn nav(&mut self, name: &str, arg: &str) {
        let entry = match name {
            "set_dimmer_state" => (0, arg.to_string()),
            "push_dimmer_state" => (1, arg.to_string()),
            _ => (2, String::new()),
        };
        self.queue.push_back(entry);
    }

    pub fn drain(&mut self) -> Vec<(i32, String)> {
        let out: Vec<(i32, String)> = self.queue.drain(..).collect();
        if let Some((a, s)) = out.last() {
            self.action = *a;
            self.state = s.clone();
        }
        out
    }
}

pub fn dimmer_object(cx: &mut Ctx, action: i32, state: &str) -> Value {
    let o = Value::Object(cx.new_object());
    let _ = cx.set_member(&o, "action", Value::Number(f64::from(action)));
    let _ = cx.set_member(&o, "state", Value::str(state));
    o
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    use crate::game::bank;
    let v = &mut *env.values;
    let adjust = bank::adjustment(v);
    if [bank::USER_BANK, USER_GAMERTAG, USER_ONLINESTATUS].iter().any(|&i| v.is_dirty(i)) || adjust != 0 {
        fe.publish.push("dp_user_data".into());
        fe.user.adjust = adjust;
        if adjust != 0 {
            let now = bank::balance(v);
            bank::set_balance(v, now.saturating_add(adjust));
            bank::clear_adjustment(v);
        }
    }
}

pub fn activate_feed(fe: &mut FrontEnd, env: &mut FeEnv) {
    let listed = fe.feed.listed.clone();
    fe.welcome.activate(&listed, env.values);
    publish_welcome(fe, env);
}

fn publish_welcome(fe: &mut FrontEnd, env: &mut FeEnv) {
    let pass = fe.signin.licensed;
    fe.welcome.build(env.values, env.loc, &fe.career, pass);
    fe.publish.push("dp_welcome_screen_data".into());
}

pub fn feed_action(fe: &mut FrontEnd, _env: &mut FeEnv, action: &str) {
    if fe.welcome.exiting {
        return;
    }
    match action {
        "A_GameTriggerAnimation" if fe.screen == WELCOME_HUB => fe.note("FEGlobeUiTransRequestMessage (0x628144DE)"),
        "A_ActivityFeedSelectItem" => fe.welcome.select = true,
        _ => {}
    }
}

pub fn feed_update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.welcome.exiting {
        if fe.exit_save {
            return;
        }
        fe.welcome.exiting = false;
        fe.busy.release(env, busy::LEVEL);
        if fe.ava.hub.on {
            fe.go_to_screen_by(env, MAIN_MENU, crate::game::fe::ava::hub::OPEN);
        } else {
            fe.go_to_screen(env, MAIN_MENU);
        }
        fe.note("FEGlobeUiTransRequestMessage (0x628144DE)");
    }
    if !fe.welcome.active || !fe.welcome.select {
        return;
    }
    fe.welcome.select = false;
    let pass = fe.signin.licensed;
    let selected = fe.welcome.hub.select(env.values, &mut fe.counters, &mut fe.profile, pass);
    fe.note(format!("activityfeed: A_ActivityFeedSelectItem → {selected:?}"));
    if selected == Selected::Exit {
        fe.busy.set_music(env, None);
        fe.busy.add(env, busy::LEVEL);
        fe.exit_save = true;
        savemgr::request(fe, env, SaveEnd::WelcomeExit);
        fe.welcome.exiting = true;
        fe.note("the welcome hub's exit (0x826128B8): FE manager +0x54 (0x82403B18) → 0x82457FE8 {user, 1}");
    }
    if !fe.welcome.hub.panels.is_empty() {
        publish_welcome(fe, env);
        fe.welcome.active = true;
    }
}

pub fn server_activity(fe: &mut FrontEnd, env: &mut FeEnv) {
    take_pushes(fe, env);
    if fe.feed.take_globe_repost() {
        crate::game::signin::feed::globe_repost(fe, env);
    }
}

fn take_pushes(fe: &mut FrontEnd, env: &mut FeEnv) {
    // PORT(choice): a sign-out of the port's RiderNet account drops the functor, so another account signing in never
    // takes the last one's pushes before its own op's end; the console never cleared it (0x82460850 installs it only
    // when it differs from +0x14CA4, which only the feed manager's constructor writes) and had one profile's session.
    if env.ridernet.link() == Link::SignedOut {
        fe.server_activity = None;
        return;
    }
    let Some(functor) = fe.server_activity.as_mut() else { return };
    let config = env.ridernet.client_config();
    let pass = fe.signin.licensed;
    let pass_threshold =
        config.and_then(|c| c.online_pass_reminder_threshold).unwrap_or(crate::game::activity::push::PASS_THRESHOLD);
    let mut parts = crate::game::activity::push::Parts {
        values: env.values,
        counters: &mut fe.counters,
        profile: &mut fe.profile,
        pass,
        queue: &mut fe.notifications,
        wall: &mut fe.feed,
        loc: env.loc,
        career: &fe.career,
        friends: &mut fe.friends,
        online: env.ridernet.online(),
        boards: &mut fe.boards,
        events: &mut *env.live_events.0,
        store_now_ms: (fe.time * 1000.0) as i64,
        now: crate::game::signin::glue::hub_clock(),
        pass_threshold,
    };
    let notes = functor.take(&mut parts);
    for note in notes {
        fe.note(note);
    }
}

pub fn build(fe: &mut FrontEnd, cx: &mut Ctx, values: &UiValues, loc: &mut Localization, dp: &str) -> Option<Value> {
    let o = Value::Object(cx.new_object());
    if dp == "dp_drop_data" {
        let shown = fe.user.drop_info_shown && fe.equipment.map.is_none();
        let _ = cx.set_member(&o, "dropSelected", Value::Bool(shown));
        if shown {
            let panel = values.panel(crate::game::fe::globe::panel::DROP_PANEL).cloned().unwrap_or_default();
            let p = crate::game::fe::globe::panel::object(cx, &panel);
            let _ = cx.set_member(&o, "dropPanel", p);
        }
        return Some(o);
    }
    // PORT(choice): the three amounts are 64-bit (`game::bank`) and written by the game's doubleword currency formatter
    // 0x8256C670 (`Localization::currency`: the same grouping below 10⁹ and the same "N.N Billion" from 10⁹, so the
    // text of 0 … 0x7FFFFFFF is the console's); the console's are words written by 0x8256C628.
    let adjust = fe.user.adjust;
    let new = crate::game::bank::balance(values);
    let bank = new.saturating_sub(adjust);
    let status = values.int(USER_ONLINESTATUS);
    for (k, v) in [
        ("imageurl", Value::str(values.str(USER_IMAGEURL))),
        ("username", Value::str(values.str(USER_GAMERTAG))),
        ("bankBalance", Value::str(&loc.currency(bank, true))),
        ("bankAdjustment", Value::str(&loc.currency(adjust, true))),
        ("newBankBalance", Value::str(&loc.currency(new, true))),
        ("isBankAdjustmentPositive", Value::Bool(adjust >= 0)),
        ("isBankAdjustmentEnabled", Value::Bool(adjust != 0)),
        ("onlinestatus", Value::str(&loc.text(&format!("TXT_ONLINE_STATUS_{status}")))),
    ] {
        let _ = cx.set_member(&o, k, v);
    }
    Some(o)
}

pub fn build_welcome(fe: &mut FrontEnd, cx: &mut Ctx) -> Option<Value> {
    if fe.welcome.panel.is_empty() {
        return None;
    }
    let o = Value::Object(cx.new_object());
    for (key, member) in &fe.welcome.panel {
        let v = match member {
            Member::Int(n) => Value::Number(f64::from(*n)),
            Member::Str(t) => Value::str(t),
            Member::Bool(b) => Value::Bool(*b),
        };
        let _ = cx.set_member(&o, key, v);
    }
    Some(o)
}

#[cfg(test)]
mod tests;
