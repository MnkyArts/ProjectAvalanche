use super::{ActionParam, FeEnv, FrontEnd, screens};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::clip::Clip;
use crate::game::hud::{Component, HudEnv, le_leaderboard::LeLeaderboard};

pub const PROVIDER: &str = "raceresults";
pub const DP_UPLOAD: &str = "dp_race_results_upload";
pub const DP_CALLOUT: &str = "dp_race_results_callout";
pub const POPUP_EVENT: &str = "ghost_upload_failed_retry_popup";
pub const CONFIRM_ACTION: &str = "ghost_reupload_confirm";
pub const FORFEIT_ACTION: &str = "ghost_reupload_forfeit";
pub const POST_COMPLETED: u16 = 0x1B2;
pub const POST_SUCCESSFUL: u16 = 0x1B3;
pub const EVENT_FINISHED: u16 = 0x169;
pub const SERVERS_DOWN_TEXT: &str = "TXT_EA_SERVERS_DOWN_SSX_MESSAGE";
pub const UPLOAD_FAILED_TEXT: &str = "TXT_RESULTS_UPLOADFAILED_BODY";
const DESCRIPTION: &str = "  ";

#[derive(Debug, Default)]
pub struct RaceResults {
    pub live: bool,
    pub forfeited: bool,
    pub callout_due: bool,
    pub restart_allowed: Option<bool>,
    pub close: u32,
    pub upload: Option<bool>,
    pub callout: Option<(bool, String)>,
    pub leaderboard: LeLeaderboard,
    pub leaderboard_at: Vec<(String, Clip)>,
    pub leaderboard_due: Option<f64>,
}

pub fn construct(fe: &mut FrontEnd) {
    // PORT(choice): +0xC2 starts with no value, so the first update stores the restart flag and publishes the live
    // event menu and its index; no subscriber sees that publish, as the view model that made the provider subscribes
    // after its load and an unserved subscriber gets the objects anyway. The constructor (0x825CAE7C…0x825CAE98) writes
    // +0xC0, +0xC1, +0xC3 and +0xC4 but not +0xC2 (its one writer is 0x825CBC8C), so the console's first update
    // compared the allocation's old byte (the factory's allocator, vtable +8 with 0xC8 at 0x8259748C).
    fe.raceresults = RaceResults { live: true, ..RaceResults::default() };
    fe.results_hint_wait = false;
}

pub fn activate(fe: &mut FrontEnd) {
    fe.raceresults.close = 0;
    let drop = fe.current_drop;
    let drop_type = fe.career.event(drop).map(|e| crate::game::activity::wall_menu::drop_type_value(e.drop_type));
    if drop_type == Some(1) {
        fe.profile.drop_counts.entry(drop).or_default().unk_flag = 0;
    }
}

pub fn destroy(fe: &mut FrontEnd) {
    fe.raceresults = RaceResults::default();
    fe.results_hint_wait = false;
}

pub fn bind_leaderboard(fe: &mut FrontEnd, cx: &mut Ctx, env: &mut HudEnv, binding: &str, clip: Clip) -> bool {
    let r = &mut fe.raceresults;
    if !r.live || !r.leaderboard.bindings().contains(&binding) {
        return false;
    }
    let kept = clip.clone();
    r.leaderboard.bind(cx, env, binding, clip);
    match r.leaderboard_at.iter_mut().find(|(n, _)| n == binding) {
        Some((_, c)) => *c = kept,
        None => r.leaderboard_at.push((binding.to_string(), kept)),
    }
    true
}

pub fn unbind_leaderboard(fe: &mut FrontEnd, binding: &str) -> bool {
    let r = &mut fe.raceresults;
    if !r.leaderboard_at.iter().any(|(n, _)| n == binding) {
        return false;
    }
    r.leaderboard_at.retain(|(n, _)| n != binding);
    r.leaderboard.unbind(binding);
    true
}

pub fn leaderboard_update(fe: &mut FrontEnd, cx: &mut Ctx, env: &mut HudEnv) {
    if let Some(dt) = fe.raceresults.leaderboard_due.take() {
        fe.raceresults.leaderboard.update(cx, env, dt);
    }
}

// PORT(choice): the component starts over when a stop takes its view away and the view comes back under the provider
// that stays (a stopped package movie, the UI's stack made anew); the console never reloads a view under a provider
// that stays, and its unbind (0x82622700) clears only the binding, not what was drawn.
pub fn leaderboard_view_gone(fe: &mut FrontEnd, container: Option<&str>) {
    let r = &mut fe.raceresults;
    let before = r.leaderboard_at.len();
    r.leaderboard_at.retain(|(_, clip)| container.is_some_and(|c| !crate::game::stops::under(&clip.path, c)));
    if r.leaderboard_at.len() != before {
        r.leaderboard_at.clear();
        r.leaderboard.view_gone();
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv, dt: f64) {
    if !fe.raceresults.live {
        return;
    }
    let allowed = super::pause::restart_allowed(fe, env.values);
    if fe.raceresults.restart_allowed != Some(allowed) {
        fe.raceresults.restart_allowed = Some(allowed);
        fe.publish.push(crate::game::liveevents::results_screen::MENU.into());
        fe.publish.push(crate::game::liveevents::results_screen::MENU_INDEX.into());
    }
    if fe.raceresults.forfeited && !env.values.bool(POST_COMPLETED) {
        env.values.set_bool(POST_COMPLETED, true);
        fe.raceresults.upload = Some(true);
        fe.publish.push(DP_UPLOAD.into());
        fe.note("raceresults: the forfeited upload completed (0x825CBCF0): isComplete 1");
    }
    if matches!(fe.raceresults.close, 1 | 2) {
        fe.go_to_screen(env, screens::id::EXPLORE_POST_MENU);
        fe.raceresults.close = 0;
    } else if !fe.raceresults.forfeited {
        if env.values.is_dirty(POST_COMPLETED) {
            upload(fe, env);
        }
        fe.raceresults.leaderboard_due = Some(dt);
    }
    if fe.raceresults.callout_due {
        fe.publish.push(DP_CALLOUT.into());
        fe.raceresults.callout_due = false;
    }
    if fe.results_hint_wait && env.values.bool(super::hint::HINT_DONE) {
        fe.results_hint_wait = false;
        fe.note("the end-of-campaign hint is done: FENotificationPendingQuitBE (0xCFFD4E8B), screen 0x41");
        fe.go_to_screen(env, screens::id::CONTINUE_STAGE);
    }
}

pub fn upload(fe: &mut FrontEnd, env: &mut FeEnv) {
    let completed = env.values.bool(POST_COMPLETED);
    let successful = env.values.bool(POST_SUCCESSFUL);
    let event_finished = fe.game_mode == 3 && env.values.bool(EVENT_FINISHED);
    // PORT(choice): a flow drop the career does not hold offers no dialog; the console's `UI_DropType` (0x82EABD90)
    // reads the drop's layout +0x2C without a test, as the flow's +0x7470 always names a loaded drop on its results.
    let drop_type =
        fe.career.event(fe.current_drop).map(|e| crate::game::activity::wall_menu::drop_type_value(e.drop_type));
    let raise = matches!(drop_type, Some(0 | 3)) && completed && !successful && !event_finished;
    let mut complete = completed;
    if raise {
        env.values.set_bool(POST_COMPLETED, false);
        let (onln, plug) = crate::game::signin::status::platform_tags(env.ridernet.link());
        let key = if onln && plug { SERVERS_DOWN_TEXT } else { UPLOAD_FAILED_TEXT };
        let text = env.loc.text(key);
        env.values.set_str(super::popup::POPUP_BODY, text);
        env.nav_events.push(POPUP_EVENT.into());
        fe.note(format!("raceresults: the upload failed (0x825C8BF0): {key}, {POPUP_EVENT}"));
        complete = false;
    }
    fe.raceresults.upload = Some(complete);
    fe.publish.push(DP_UPLOAD.into());
}

pub fn upload_view(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.raceresults.live {
        upload(fe, env);
    }
}

pub fn confirm(fe: &mut FrontEnd) {
    if !fe.raceresults.live {
        return;
    }
    let (mode, drop) = (fe.game_mode, fe.current_drop);
    match mode {
        0 => {
            fe.explore_reposts = fe.explore_reposts.saturating_add(1);
            fe.note("FERepostResultsMessage {0} → 0x82383AB8: 0x8247D860(Explore, 1), the held request again");
        }
        3 => {
            fe.live_calls.push(crate::game::liveevents::front::Call::Repost(drop));
            fe.note(format!("FERepostResultsMessage {{3, {drop:#010x}}} → 0x82383AB8: 0x824291F0, the post again"));
        }
        _ => fe.note(format!("ghost_reupload_confirm in game mode {mode}: no repost (0x825CA874…0x825CA880)")),
    }
}

pub fn forfeit(fe: &mut FrontEnd) {
    if fe.raceresults.live {
        fe.raceresults.forfeited = true;
        fe.note("raceresults: the upload forfeited (0x825C86C4: +0xC0 = 1)");
    }
}

pub fn get_callout(fe: &mut FrontEnd, env: &mut FeEnv, param: &ActionParam) {
    let show = param.field("showCallout") > 0.0;
    let gamertag = param.text("gamertag").unwrap_or_default();
    let callout = if gamertag.is_empty() { String::new() } else { env.loc.format("TXT_PROFILE_GAMERTAG", &[gamertag]) };
    fe.raceresults.callout = Some((show, callout));
    fe.raceresults.callout_due = true;
}

pub fn view_profile(fe: &mut FrontEnd, env: &mut FeEnv, param: &ActionParam) {
    let gamertag = param.text("gamertag").unwrap_or_default();
    let shown = ssx_core::text::shown_max(gamertag, 32).to_string();
    fe.note(format!("raceresults: message 0x6E033C40 {{{shown}, \"\"}}"));
    match row_account(env.values, gamertag) {
        Ok(id) => super::ridernet::friend_card::open_results(fe, env, id, gamertag),
        Err(why) => fe.note(format!("raceresults: {shown:?}: {why}: no card")),
    }
}

pub fn row_account(
    values: &crate::game::values::UiValues,
    gamertag: &str,
) -> Result<ssx_ridernet_proto::EntityId, &'static str> {
    let mut found = None;
    for row in crate::game::hud::results::shown_rows(values).filter(|row| row.name == gamertag) {
        match (row.account, found) {
            (None, _) => return Err("a row of that name has no account"),
            (Some(id), Some(other)) if id != other => return Err("rows of that name name different accounts"),
            (Some(id), _) => found = Some(id),
        }
    }
    found.ok_or("no row has that name")
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, dp: &str) -> Option<Value> {
    let o = Value::Object(cx.new_object());
    match dp {
        DP_UPLOAD => {
            if let Some(complete) = fe.raceresults.upload {
                let _ = cx.set_member(&o, "isComplete", Value::Bool(complete));
                let _ = cx.set_member(&o, "uploadDescription", Value::str(DESCRIPTION));
            }
        }
        DP_CALLOUT => {
            if let Some((show, callout)) = &fe.raceresults.callout {
                let _ = cx.set_member(&o, "isRecommended", Value::Bool(*show));
                let _ = cx.set_member(&o, "gamerTagCallout", Value::str(callout));
            }
        }
        _ => return None,
    }
    Some(o)
}

#[cfg(test)]
mod tests;
