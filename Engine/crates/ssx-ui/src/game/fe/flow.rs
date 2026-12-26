use ssx_assets::career::new_game::{FlowAction, FrontEnd as FlowState, NEW_GAME_DONE};
use ssx_assets::career::profile::DropState;

use super::{FeEnv, FrontEnd, Launch, MovieRequest, screens};
use crate::game::liveevents::disconnect::{FeNotification, post, queue};

#[derive(Clone, Debug, Default)]
pub struct NewGameHost {
    pub last_state: u32,
}

pub fn signed_in(fe: &mut FrontEnd, env: &mut FeEnv, device: i32) {
    // PORT(choice): the port's sign-in writes the player name — the profile's (the launcher's profiles; without a
    // profile, `--save FILE` alone, `settings.json`'s `player_name`), else `Player` —, which the Options and the name
    // prompt write again when they rename it (in the port this sign-in and a confirmed player name are the only writers
    // of `USER_gamertag`, UI 0x22B); the game's gamertag and picture are the dashboard profile's (`XamUserGetName` at
    // 0x82413128, the picture by 0x823BD358).
    let gamertag = super::ava::profile_name(fe);
    env.values.set_str(0x22B, gamertag.clone());
    env.values.set_bool(0x22D, false);
    env.values.set_bool(0x22E, false);
    use crate::game::gamerpic::{LARGE, USER_IMAGEURL, local};
    env.values.set_str(USER_IMAGEURL, local(i64::from(device), &gamertag, LARGE));
    env.values.set_int(0x22F, 0);
    fe.busy.add(env, super::busy::LEVEL);
    fe.busy.add(env, super::busy::LEVEL);
    crate::game::drop_db::controller_rebuild(fe, env.live_events.0);
    fe.signin.reset_checks();
    profile_into_sign_in(fe, env);
    fe.note(format!("Profile_OnSignIn (controller {device}): Explore drops unlocked"));
    super::pads::sign_in(fe, device);
    super::saveload::lead_profile_load(fe, env, device);
}

/// own job after it). The port runs it at the job's step after state 7 (`savemgr`, a `PORT(choice)` there).
pub fn sign_in_online(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("do_bootlogin_fail (0x8259E698): message 0xDA43403F, the sign-in job's state 11; the FE manager's save");
    fe.savemgr.online_sign_in_ended();
    super::savemgr::fe_manager_save(fe, env);
}

pub fn profile_into_sign_in(fe: &mut FrontEnd, env: &mut FeEnv) {
    crate::game::bank::set_balance(env.values, fe.profile.credits());
    fe.profile.unlock_explore(&fe.rules);
}

pub fn profile_job_done(fe: &mut FrontEnd, env: &mut FeEnv, _device: i32) {
    if !fe.scene_made {
        fe.note("the front end's 3-D scene made (0x823F5D38): the globe is drawn from now on");
    }
    fe.scene_made = true;
    fe.drop_db_post_due = true;
    fe.busy.release(env, super::busy::LEVEL);
    crate::game::signin::status::refresh_user(fe, env.values, env.ridernet.link());
    fe.note("the sign-in job's callback (0x82396B58): the save manager's job (0x82457FE8 {user, 0})");
}

pub fn sign_in_save_ended(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("FEBootFlowCompleteMessage (0xB17A59F5)");
    fe.frame_state_due = true;
    let earnings: i32 =
        [(0u16, 5u16), (1, 6), (3, 4)].iter().map(|&(a, b)| (env.values.int(a) - env.values.int(b)).max(0)).sum();
    if earnings == 0 {
        fe.note("FEGlobeUiTransRequestMessage {0, 0}");
        env.values.set_int(0x11, 1);
        if fe.ava.hub.on {
            fe.go_to_screen_by(env, screens::id::MAIN_MENU, super::ava::hub::OPEN);
        } else {
            fe.go_to_screen(env, screens::id::MAIN_MENU);
        }
    } else {
        let t = env.loc.text("TXT_WYWA_TITLE");
        env.values.set_str(0x32, t);
        env.values.set_int(0x11, 2);
        fe.go_to_screen(env, screens::id::WELCOME_HUB);
    }
    let threshold = env
        .ridernet
        .client_config()
        .and_then(|c| c.online_pass_reminder_threshold)
        .unwrap_or(crate::game::activity::push::PASS_THRESHOLD);
    let listed = &fe.feed.listed;
    if let Some(notice) = crate::game::activity::push::pass_notice(env.loc, env.values, listed, threshold, 0) {
        super::notify::add(fe, notice);
    }
}

pub fn launch(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32, direct: bool) {
    env.values.set_int(0xB4, drop as i32);
    let mut l: Launch = super::globe::launch_info(fe, drop);
    l.direct = direct;
    l.generated = env.live_events.0.generated.launch(drop, &fe.career);
    if fe.free_ride_drop == Some(drop) {
        fe.free_ride_drop = None;
        l.free_ride = true;
    }
    launch_with(fe, env, l);
}

pub fn launch_session(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    super::equipment::launch_loadout(fe, env, drop);
    #[cfg(feature = "net")]
    super::equipment::session_low_survival(fe, env, drop);
    launch(fe, env, drop, true);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchLoadout {
    Tutorial,
    FinalDrop,
    Equipment,
}

pub fn launch_loadout(drop: u32, state: DropState, chapter_done: bool, free_ride: bool) -> LaunchLoadout {
    use super::globe::{FINAL_DROP, TUTORIAL_DROPS};
    if free_ride {
        LaunchLoadout::Equipment
    } else if TUTORIAL_DROPS.contains(&drop) && !chapter_done {
        LaunchLoadout::Tutorial
    } else if drop == FINAL_DROP && state != DropState::Completed {
        LaunchLoadout::FinalDrop
    } else {
        LaunchLoadout::Equipment
    }
}

// PORT(choice): the test launch equips what the globe's path to the drop equips — the tutorial branch (Zoe and her
// items), the final drop's start 0x82577D60 → 0x8257DD30(1) (Zoe, her suit and the drop's four items) or the equipment
// screen's rider (the drop's forced rider while its World Tour chapter is unfinished, which the screen picks itself;
// where the player picks, the last rider, Zoe or the list's first) — and launches at once, without that path's screens
// and pre-launch movies; a locked drop is launched as its first play. The console launches a drop only from those
// menus (a locked World Tour drop is refused on the drop screen 0x44, 0x82578148) and every one of its launches equips
// a rider first; a launch with nothing equipped commits the inventory constructor's `default_equipment` (Elise,
// 0x824996C8).
pub fn test_launch(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32, free_ride: bool) {
    let state = fe.profile.drop_state(drop);
    let chapter_done = super::globe::chapter_done(fe, drop);
    match launch_loadout(drop, state, chapter_done, free_ride) {
        LaunchLoadout::Tutorial => {
            super::globe::tutorial_launch(fe, env, drop);
            return;
        }
        LaunchLoadout::FinalDrop => super::progression::final_drop_loadout(fe, env),
        LaunchLoadout::Equipment => {
            super::equipment::launch_offered_rider(fe, env, drop);
        }
    }
    if free_ride {
        launch_free_ride(fe, env, drop, true);
    } else {
        launch(fe, env, drop, true);
    }
}

pub fn launch_free_ride(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32, direct: bool) {
    fe.free_ride_drop = Some(drop);
    launch(fe, env, drop, direct);
}

pub const MAP_GAME_MODE: i64 = 2;

pub fn launch_map(fe: &mut FrontEnd, env: &mut FeEnv, map: super::MapLaunch, event_type: i64) {
    super::equipment::launch_loadout(fe, env, 0);
    launch_map_equipped(fe, env, map, event_type);
}

pub fn launch_map_equipped(fe: &mut FrontEnd, env: &mut FeEnv, map: super::MapLaunch, event_type: i64) {
    #[cfg(feature = "net")]
    {
        fe.ava.session.launch_notice = None;
    }
    env.values.set_int(0xB4, 0);
    let l = Launch {
        event: map.title.clone(),
        track: map.track.clone(),
        event_type,
        game_mode: MAP_GAME_MODE,
        map: Some(map),
        ..Launch::default()
    };
    launch_with(fe, env, l);
}

fn launch_with(fe: &mut FrontEnd, env: &mut FeEnv, mut l: Launch) {
    let (drop, direct) = (l.drop, l.direct);
    let rider = commit_setup(fe, env, &mut l);
    fe.set_game_mode(env, l.game_mode);
    fe.current_drop = drop;
    fe.ava.maps.riding = l.map.as_ref().map(|m| m.id.clone());
    level_set_up(fe);
    fe.equipment.drop = drop;
    fe.note(format!(
        "launch {} ({:#010x}) on {} — event type {}, game mode {}, rider {}{}",
        l.event,
        drop,
        l.track,
        l.event_type,
        l.game_mode,
        rider,
        if direct { ", direct" } else { "" }
    ));
    if l.free_ride {
        fe.note("free ride: the drop's event with the Freeride flag (no explore ghosts or objective messages, a loop)");
    }
    fe.in_drop = true;
    fe.game_pause.reset();
    fe.go_to_screen(env, screens::id::LOADING);
    fe.note("FENotificationPendingLoadBE (0x54A3F73C)");
    pending_load(fe, l);
}

fn commit_setup(fe: &mut FrontEnd, env: &mut FeEnv, l: &mut Launch) -> String {
    let mut inv = fe.equipment.inv.take().unwrap_or_else(|| Box::new(super::inventory::Inventory::new(&fe.career)));
    inv.store.clear_shown_special();
    l.setup = super::setup::commit(&inv, &fe.career, &fe.profile, env.loc);
    fe.equipment.inv = Some(inv);
    l.rider = match fe.career.riders.iter().find(|r| r.key == l.setup.character && l.setup.character != 0) {
        Some(r) => r.name.clone(),
        None => fe.equipment.rider_name(fe),
    };
    l.rider.clone()
}

#[derive(Clone, Debug, Default)]
pub struct LoadLatches {
    pub pending: bool,
    pub screen_loaded: bool,
    pub prepared: bool,
    pub job: Option<u8>,
    pub drop_asked: bool,
    pub setup_countdown: u8,
    pub commit_due: bool,
    pub quit_pending: bool,
    launch: Option<Launch>,
}

fn pending_load(fe: &mut FrontEnd, l: Launch) {
    let ll = &mut fe.load_latches;
    (ll.pending, ll.screen_loaded, ll.prepared) = (true, false, false);
    ll.job = Some(0);
    ll.launch = Some(l);
}

pub fn loading_screen_loaded(fe: &mut FrontEnd) {
    fe.load_latches.screen_loaded = true;
    fe.note("FELoadingScreenLoaded (0x142C97B6): +0xF57");
}

pub(super) fn prepare_job_step(fe: &mut FrontEnd) {
    let Some(state) = fe.load_latches.job else { return };
    fe.load_latches.job = match state {
        0 => {
            if let Some(l) = fe.load_latches.launch.as_ref() {
                let (drop, track) = (l.drop, l.track.clone());
                fe.geocache_calls.push(crate::game::geocache::Call::DropLoad { drop, track });
            }
            Some(1)
        }
        1 if fe.load_latches.drop_asked
            || fe.geocache_calls.iter().any(|c| matches!(c, crate::game::geocache::Call::DropLoad { .. })) =>
        {
            Some(1)
        }
        1 => Some(4),
        _ => {
            fe.load_latches.prepared = true;
            fe.note("the drop's StatsGroupFetcher job ends: FEPrepareLoadingResponse (0xFAC82297): +0xF58");
            None
        }
    };
}

#[cfg(test)]
pub fn load_latches(fe: &mut FrontEnd, env: &mut FeEnv) {
    prepare_job_step(fe);
    if fe.load_latches.commit_due {
        commit_poll(fe, env);
    }
    setup_countdown(fe);
    latches(fe, env);
}

pub fn commit_poll(fe: &mut FrontEnd, env: &mut FeEnv) {
    let request = if fe.game_mode == 3 { fe.live_request } else { 0 };
    if request != 0 {
        if request & 2 != 0 {
            fe.load_latches.commit_due = false;
            fe.note(format!("0x82393940: slot +0x3C answered {request}: LoadGameResponseMessage {{1}}, no commit"));
        }
        return;
    }
    fe.load_latches.commit_due = false;
    let Some(mut l) = fe.load_latches.launch.take() else { return };
    commit_setup(fe, env, &mut l);
    super::setup::publish(&l.setup, env.values);
    fe.note(format!(
        "0x82393940: the commit — game setup (0x82498BA0): {}; the load request 6 (0x82383610); \
         LoadGameResponseMessage {{0}} → view event Loaded",
        l.setup.describe(&fe.career)
    ));
    fe.launch = Some(l);
    fe.request_frame_state(super::frame_state::FrameState::Loading);
    fe.busy.add(env, super::busy::LEVEL);
    fe.game_actions.push(("Loaded".into(), super::ActionParam::default()));
}

pub fn setup_countdown(fe: &mut FrontEnd) {
    let ll = &mut fe.load_latches;
    if ll.setup_countdown == 0 {
        return;
    }
    ll.setup_countdown -= 1;
    ll.commit_due = ll.setup_countdown == 0;
    if ll.commit_due && fe.game_mode == 3 {
        fe.live_calls.push(crate::game::liveevents::front::Call::Enter);
    }
}

pub fn latches(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.load_latches.quit_pending && fe.load_latches.screen_loaded {
        (fe.load_latches.quit_pending, fe.load_latches.screen_loaded) = (false, false);
        fe.note("the quit latch: FENotificationEndGameplay, FE manager +0x40 (0xB0E2239A {5})");
        post(fe, FeNotification::EndGameplay);
        leave_level(fe, env);
        return;
    }
    let ll = &mut fe.load_latches;
    if !(ll.pending && ll.screen_loaded && ll.prepared) {
        return;
    }
    (ll.pending, ll.screen_loaded, ll.prepared) = (false, false, false);
    ll.setup_countdown = 1;
    let quick = env.values.bool(0x1AD);
    env.values.set_bool(0x1AD, false);
    fe.note(format!("the load latches: the level's setup (0x29FBCF22{})", if quick { ", quick select" } else { "" }));
    post(fe, FeNotification::LoadLatched);
}

pub fn simulation_begins(fe: &mut FrontEnd) {
    fe.switch_frame_state(super::frame_state::FrameState::Level);
    fe.game_pause.reset();
    fe.simulation = true;
    fe.note("FSGameSimulationBE begins: a new pause manager");
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelStart {
    pub set_up: bool,
    pub due: bool,
    pub streamed: bool,
    pub countdown: i32,
    pub query: bool,
    pub nis: bool,
}

impl Default for LevelStart {
    fn default() -> Self {
        LevelStart { set_up: false, due: false, streamed: false, countdown: -1, query: false, nis: false }
    }
}

pub fn level_set_up(fe: &mut FrontEnd) {
    fe.level_start = LevelStart { set_up: true, due: true, streamed: false, ..fe.level_start };
}

pub fn stream_ready(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("the camera's streaming is resident: 0xDAE83AFD {0} → 0x823837A8 (+0xF52)");
    fe.game_pause.set(super::pause::reason::R7, false);
    fe.level_start.query = false;
    fe.level_start.streamed = true;
    if fe.level_start.due && !fe.game_pause.paused {
        arm_level_start(fe, env);
    }
}

fn arm_level_start(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.level_start.due = false;
    let (seconds, delay) = if std::mem::take(&mut fe.loop_fade_in) {
        (super::fade::LOOP_IN_S, super::fade::LOOP_IN_DELAY_S)
    } else {
        (super::fade::LEVEL_START_IN_S, 0.0)
    };
    fe.fade_message(super::fade::FADE_IN, seconds, delay);
    fe.busy.release(env, super::busy::LEVEL);
    fe.level_start.countdown = 1;
    fe.note("the level's start armed (0x824691E8): the countdown 1");
}

pub fn survive_loop(fe: &mut FrontEnd, env: &mut FeEnv, loops: u32, descent_mm: u32) {
    fe.note(format!("the survive loop's message 0x78669743 {{{loops}, {descent_mm} mm}} → 0x823864E0"));
    crate::game::hud::elements_off(env.values);
    let label = env.loc.text("TXT_DROPS_SURVIVED_COLON");
    env.values.set_str(0xCF, label);
    env.values.set_str(0xD0, loops.to_string());
    let label = env.loc.text("TXT_TOTAL_DESCENT_COLON");
    env.values.set_str(0xD5, label);
    let descent = env.loc.distance_with_unit(descent_mm as f32 / 1000.0, 0);
    env.values.set_str(0xD6, descent);
    let message = env.loc.text("TXT_RESTART_DROP_HUD_MESSAGE");
    env.values.set_str(0xD3, message);
    env.values.set_bool(0xD2, true);
    env.values.set_bool(0xD1, true);
    fe.level_start.due = true;
    fe.level_start.streamed = false;
    fe.level_start.query = true;
    fe.game_pause.set(super::pause::reason::R7, true);
    fe.fade_message(super::fade::FADE_OUT, 0.0, 0.0);
    fe.loop_fade_in = true;
}

pub fn rebuild_post(fe: &mut FrontEnd, cache: &crate::game::liveevents::cache::EventCache) {
    if !fe.drop_db_post_due {
        return;
    }
    let heard = crate::game::drop_db::controller_rebuild(fe, cache);
    fe.drop_db_post_due = false;
    fe.note(match heard {
        Some(flagged) => format!(
            "the meta update's +0x1FD8 (0x823993CC): message 0xE8A4902F (0x82469FA8) → 0x824F1980: the drop database \
             rebuilt ({} records), {flagged} drops flagged (0x89D02FA4) to Profile_UnlockDrop",
            fe.drop_db.len()
        ),
        None => "the meta update's +0x1FD8 (0x823993CC): message 0xE8A4902F (0x82469FA8), no globe entity".into(),
    });
}

pub fn level_start_arm(fe: &mut FrontEnd, env: &mut FeEnv) {
    let s = fe.level_start;
    if s.set_up && s.due && s.streamed && !fe.game_pause.paused {
        arm_level_start(fe, env);
    }
}

pub fn level_start_countdown(fe: &mut FrontEnd) {
    if fe.level_start.countdown > 0 {
        fe.level_start.countdown -= 1;
        if fe.level_start.countdown == 0 {
            fe.level_start.countdown = -1;
            fe.note("0x12B9B0F8 → 0x824077F8: A_GameGameplayStarted");
            fe.game_actions.push(("A_GameGameplayStarted".into(), super::ActionParam::default()));
        }
    }
}

pub fn count_range_visit(fe: &mut FrontEnd, l: &Launch) -> Option<u32> {
    let (range, rider) = visit_range_and_rider(fe, l)?;
    Some(fe.profile.visit_range_by(range, &rider))
}

pub fn range_visit_name(fe: &FrontEnd, l: &Launch) -> Option<String> {
    let (range, rider) = visit_range_and_rider(fe, l)?;
    Some(ssx_assets::career::new_game::range_visit_stat(range, &rider))
}

fn visit_range_and_rider(fe: &FrontEnd, l: &Launch) -> Option<(u32, String)> {
    let e = fe.career.event(l.drop)?;
    let (peak, range) = fe.career.peak_and_range(e);
    fe.career.peak(peak)?;
    let rider = fe.career.riders.iter().find(|r| r.name == l.rider)?.display_name.clone();
    Some((range, rider))
}

pub fn do_continue(fe: &mut FrontEnd, _env: &mut FeEnv) {
    fe.note("FENotificationPendingQuitBE (0xCFFD4E8B): +0xF56 (0x82383A08)");
    (fe.load_latches.quit_pending, fe.load_latches.screen_loaded) = (true, false);
}

fn consume_mods(fe: &mut FrontEnd, env: &mut FeEnv) {
    // PORT(choice): a package's `mods_kept` skips the consumer: the worn mods and their owned rows stay, and reach the
    // next ride through the launch's commit as bought ones would. The console's case 5 always calls `FUN_82493450`.
    if ssx_assets::career::switches::current().mods_kept {
        fe.note("FUN_82493450 not called: the session keeps the mods (a package's rule)");
        return;
    }
    let mut inv = fe.equipment.inv.take().unwrap_or_else(|| Box::new(super::inventory::Inventory::new(&fe.career)));
    let consumed = inv.consume_mods(&mut fe.profile);
    if !inv.equipped[3].is_empty() && !inv.equipped[0].is_empty() {
        let drop = super::inventory::DropInfo::of(&fe.career, &fe.profile, fe.equipment.drop);
        inv.survival = inv.survival_score(&fe.career, &fe.profile, drop.as_ref());
        env.values.set_int(0x6C, inv.survival);
    }
    super::equipment::write_boosts(&mut inv, env.values);
    if !consumed.is_empty() {
        fe.note(format!("FUN_82493450: the mods {consumed:x?} consumed"));
    }
    fe.equipment.inv = Some(inv);
    fe.equipment.rebuild("dp_equipment_items");
    fe.publish.push("dp_equipment_items".into());
}

pub fn leave_level(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.load_latches.quit_pending = false;
    fe.playtime.race_end(super::playtime::time_base());
    fe.geocache_calls.push(crate::game::geocache::Call::DropEnd);
    fe.level_messages.push(5);
    consume_mods(fe, env);
    crate::game::records::restart::mode_slot(fe, true);
    fe.level_start = LevelStart::default();
    fe.busy.add(env, super::busy::LEVEL);
    fe.requests.push(super::pause::GameRequest::Quit);
    fe.in_drop = false;
    fe.launch = None;
    fe.request_frame_state(super::frame_state::FrameState::Loading);
    fe.game_pause.reset();
    fe.simulation = false;
    env.values.set_bool(0x1AE, false);
}

pub const SAVED_CAMERA_TYPES: [i32; 3] = [4, 0, 5];
pub const CAMERA_TYPE_REVERSE: i32 = 2;
pub const SPLITS_CALLOUT_FORCE_OFF: u16 = 0x12F;

pub fn store_camera_type(fe: &mut FrontEnd) {
    let Some(t) = results_store(fe.qol.keep_camera, fe.camera_type) else { return };
    if fe.profile.camera_type() != t {
        fe.note(format!("the camera type {t} into the profile (CTYP, 0x82399190)"));
    }
    fe.profile.set_camera_type(t);
}

pub fn store_camera_pick(fe: &mut FrontEnd, picked: i32) {
    let Some(t) = pick_store(fe.qol.keep_camera, picked) else { return };
    if fe.profile.camera_type() != t {
        fe.note(format!("the camera type {t} the player picked into the profile (CTYP; the switch keep_camera)"));
    }
    fe.profile.set_camera_type(t);
}

// PORT(choice): with the Camera Settings' switch `keep_camera` on (the user's decision of 2026-12-18) the profile's
// CTYP takes the player's Back presses as they are made and the results' (0x82399D90) and the pause menu's
// (0x82401D28) calls of 0x82399190 leave it alone; the race start (0x82399DA8) restores it as before. So a failed run
// (0x82396070 stores nothing), a survive or Freeride run's next loop, a Freeride death, the pause menu before the race
// start (the new actor's normal) and a script's type write keep the pick. The console stores the camera's type only at
// those two calls.
fn results_store(keep: bool, camera_type: Option<i32>) -> Option<i32> {
    if keep { None } else { stored_camera_type(camera_type) }
}

fn pick_store(keep: bool, picked: i32) -> Option<i32> {
    stored_camera_type(Some(picked)).filter(|_| keep)
}

pub fn race_start_camera(fe: &mut FrontEnd, values: &mut crate::game::values::UiValues) {
    let (restore, reverse) = camera_restore(fe.profile.camera_type(), fe.camera_type);
    if let Some(saved) = restore {
        fe.note(format!("race start (0x82399DA8): the camera's INT_CameraFallbackType = CTYP {saved}"));
        fe.camera_restore = Some(saved);
    }
    values.set_bool(SPLITS_CALLOUT_FORCE_OFF, reverse);
}

fn stored_camera_type(camera_type: Option<i32>) -> Option<i32> {
    camera_type.filter(|t| SAVED_CAMERA_TYPES.contains(t))
}

fn camera_restore(saved: i32, camera_type: Option<i32>) -> (Option<i32>, bool) {
    let reverse = camera_type == Some(CAMERA_TYPE_REVERSE);
    let restore = (saved >= 0 && SAVED_CAMERA_TYPES.contains(&saved) && !reverse).then_some(saved);
    (restore, reverse)
}

pub fn front_end_entered(fe: &mut FrontEnd, env: &mut FeEnv) {
    front_end_frame_state_begins(fe, env);
    fe.note("the front end's frame state begins: 0xCE72F936 {2} → 0x824079A8: A_GameQuitComplete");
    fe.game_actions.push(("A_GameQuitComplete".into(), super::ActionParam::default()));
}

pub fn front_end_frame_state_begins(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.switch_frame_state(super::frame_state::FrameState::FrontEnd);
    if front_end_meta_values(env.values, &mut fe.hud_ready_seen) {
        fe.messages.push(super::FeMessage::PopupState(1));
    }
    fe.note("0xCC21B341 → 0x82381C88: HUD_NONISPROMPT (0x11A) and HUD_NISTitleEnabled (0x117) on");
    fe.busy.release(env, super::busy::LEVEL);
}

pub fn front_end_meta_values(values: &mut crate::game::values::UiValues, hud_ready_seen: &mut bool) -> bool {
    use crate::game::values::id;
    let due = std::mem::take(hud_ready_seen);
    values.set_bool(id::NO_NIS_PROMPT, true);
    values.set_bool(id::NIS_TITLE_ENABLED, true);
    due
}

pub fn hud_ready(fe: &mut FrontEnd, _env: &mut FeEnv) {
    fe.hud_ready_seen = true;
}

pub const QUITSTAGE_DISCONNECT: &str = "globalevent_quitstage_disconnect";
pub const EA_SERVERS_TEXT: &str = "TXT_FAILED_TO_CONECT_TO_EASERVERS";
pub const FIRST_PARTY_TEXT: &str = "TXT_FAILED_SIGN_IN_TO_FIRST_PARTY_NETWORK";

pub fn game_quit_complete(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("A_GameQuitComplete: FENotificationCompleteUnloadingGameplay (0x0541811E)");
    queue(fe, FeNotification::CompleteUnloadingGameplay);
    if !fe.signin.hub.manager.service_connected() && fe.game_mode == 3 && !fe.quit_to_main_menu {
        if !super::level_lost::hold_disconnect(fe) {
            quitstage_disconnect(fe, env);
        }
        return;
    }
    quit_or_quick_select(fe, env);
}

pub fn quitstage_disconnect(fe: &mut FrontEnd, env: &mut FeEnv) {
    let (onln, plug) = crate::game::signin::status::platform_tags(env.ridernet.link());
    let key = if onln && plug { EA_SERVERS_TEXT } else { FIRST_PARTY_TEXT };
    let text = env.loc.text(key);
    env.values.set_str(super::popup::POPUP_BODY, text);
    env.nav_events.push(QUITSTAGE_DISCONNECT.into());
    fe.note(format!("A_GameQuitComplete: game mode 3, 0x82401E28 answered 0: UI 0x99 {key}, {QUITSTAGE_DISCONNECT}"));
}

pub const DO_QUIT_ACTION: &str = "do_quit_action";

pub fn set_quit_to_main_menu(fe: &mut FrontEnd, env: &mut FeEnv, args: &[String]) {
    fe.quit_to_main_menu = true;
    let quit = args.get(1).is_some_and(|a| a == DO_QUIT_ACTION);
    fe.note(format!("setQuitToMainMenu (0x825EF2E0): FE manager +0x2C = 1, quit {quit}"));
    if quit {
        quit_or_quick_select(fe, env);
    }
    env.nav_events.push("eventtimer_disable".into());
}

fn quit_or_quick_select(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.menu_selection != 4 {
        super::progression::quit_return(fe, env);
    } else {
        fe.go_to_screen(env, screens::id::QUICKTRACK);
    }
}

pub fn game_quit(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.note("FE manager +0x40 (message 0xB0E2239A)");
    fe.playtime.race_end(super::playtime::time_base());
    fe.geocache_calls.push(crate::game::geocache::Call::DropEnd);
    fe.level_messages.push(5);
    consume_mods(fe, env);
    crate::game::records::restart::mode_slot(fe, true);
    fe.level_start = LevelStart::default();
    fe.busy.add(env, super::busy::LEVEL);
    fe.requests.push(super::pause::GameRequest::Quit);
    fe.in_drop = false;
    fe.launch = None;
    fe.request_frame_state(super::frame_state::FrameState::Loading);
    fe.game_pause.reset();
    fe.simulation = false;
    quit_or_quick_select(fe, env);
}

pub fn campaign_drop_completed(values: &mut crate::game::values::UiValues, drop: u32) {
    if drop == 0x12A3_5AB4 {
        values.set_bool(0xA2, true);
        values.set_bool(0xA3, true);
    }
    if drop == super::globe::FINAL_DROP {
        values.set_bool(0x57, true);
    }
}

pub fn results_advance(fe: &mut FrontEnd, env: &mut FeEnv, success: bool) {
    env.values.set_int(0xA5, 0);
    if fe.game_mode != 0 && fe.game_mode != 3 {
        if !fe.unlocks.is_empty() {
            fe.go_to_screen(env, screens::id::UNLOCKS);
            return;
        }
        if fe.game_mode == 1 {
            if success {
                if env.values.bool(0x57) {
                    super::unlocks::end_of_campaign_hint(fe, env);
                    fe.results_hint_wait = true;
                } else {
                    fe.note("FENotificationPendingQuitBE (0xCFFD4E8B)");
                    fe.go_to_screen(env, screens::id::CONTINUE_STAGE);
                }
                return;
            }
            let drop = fe.current_drop;
            let c = fe.profile.drop_counts.entry(drop).or_default();
            if c.completions == 0 && c.failures > 2 && c.unk_flag == 0 && drop != super::globe::FINAL_DROP {
                c.unk_flag = 1;
                env.nav_events.push("go_to_skip_race_popup".into());
                return;
            }
            env.values.set_int(0xA5, 1);
            fe.go_to_screen(env, screens::id::EXPLORE_POST_MENU);
            return;
        }
    }
    env.values.set_int(0xA5, 0x19);
    fe.go_to_screen(env, screens::id::EXPLORE_POST_MENU);
}

pub fn do_skip_race(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.raceresults.live {
        fe.raceresults.close = 1;
    }
    let drop = fe.current_drop;
    let before = fe.profile.drop_state(drop);
    let reward = super::globe::drop_reward(fe, drop);
    let notices = fe.profile.skip_campaign_drop(&fe.rules, drop);
    crate::game::drop_db::notices_posted(fe, env.live_events.0, &notices);
    fe.profile.add_credits(reward, true);
    crate::game::bank::adjust(env.values, reward);
    if before == ssx_assets::career::profile::DropState::Unlocked
        && fe.profile.drop_state(drop) == ssx_assets::career::profile::DropState::Completed
    {
        campaign_drop_completed(env.values, drop);
    }
    fe.last_result_drop = drop;
    fe.note(format!(
        "skip race {drop:#010x}: {} notices, the FE manager's +0xA0({reward}, earned, animated)",
        notices.len()
    ));
    for n in &notices {
        let items = super::unlocks::items_of(n, &fe.career, env.loc);
        fe.unlocks.extend(items);
    }
    fe.last_success = Some(true);
    let screen = if fe.unlocks.is_empty() { screens::id::CONTINUE_STAGE } else { screens::id::UNLOCKS };
    fe.go_to_screen(env, screen);
}

pub fn results_posted(fe: &mut FrontEnd, env: &mut FeEnv, death: bool) {
    env.values.set_bool(0x1B2, false);
    let kind = if death { 4 } else { 2 };
    super::hud_provider::results_message(fe, kind);
    if fe.game_mode == 2 {
        env.values.set_bool(0x1B2, true);
        env.values.set_bool(0x1B3, true);
        super::hud_provider::results_message(fe, kind);
    }
}

pub fn results_processed(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.results_run.is_some() {
        fe.note("the results object runs on: 0x8247C180 at its end");
        return;
    }
    // PORT(choice): a run that made no results object — a map's or a gamemode's run (the port's own maps, M8b/M8c, which
    // post nothing into the career) and the headless front-end host's — has its upload's end at once, posted and
    // successful. Every drop's run on the console made one (0x82482058, 0x82481B78 → 0x8247D860 → 0x8251B520).
    env.values.set_bool(0x1B2, true);
    env.values.set_bool(0x1B3, true);
    fe.note("no results object: MODE_ispostcompleted, MODE_ispostsuccessful at once");
}

pub fn upload_ended(values: &mut crate::game::values::UiValues, outcome: u32, live: bool, hub_once: bool) -> String {
    values.set_bool(0x1B2, true);
    let successful = match outcome {
        0 | 2 => true,
        1 => !live || !hub_once,
        _ => false,
    };
    values.set_bool(0x1B3, successful);
    format!("the upload's end (0x8247C180, outcome {outcome}): MODE_ispostsuccessful {successful}")
}

pub fn evaluate_previous(fe: &mut FrontEnd, env: &mut FeEnv, args: &[String]) {
    let index = if args.len() < 2 { 0 } else { previous_index(fe.screen, fe.game_mode) };
    let Some(event) = args.get(index) else { return };
    match screens::SCREENS.iter().position(|s| s.0 == event.as_str()) {
        Some(screen) => {
            fe.note(format!("evaluatePrevious → {event}"));
            fe.go_to_screen(env, screen as u32);
        }
        None => env.nav_events.push(event.clone()),
    }
}

pub fn previous_index(screen: u32, mode: i64) -> usize {
    match screen {
        0x30 => match mode {
            3 => 1,
            1 => 2,
            _ => 0,
        },
        0x1E | 0x22..=0x26 | 0x28 | 0x37 | 0x40 => match mode {
            3 => 3,
            1 => 5,
            _ => 2,
        },
        0x45 if mode == 3 => 1,
        _ => 0,
    }
}

pub fn misc_nav(fe: &mut FrontEnd, env: &mut FeEnv, name: &str, arg: &str) {
    match name {
        "enterGameplay" => {
            fe.note("FENotificationEnterGameplay (0x886EE698)");
            queue(fe, FeNotification::EnterGameplay);
            env.values.set_bool(0x1AE, false);
        }
        "enterFE" => {
            if fe.current_drop != 0 {
                for movie in std::mem::take(&mut fe.profile.movie_queue) {
                    fe.note(format!("FLOW_PlayMovie {movie} (story, enterFE)"));
                    fe.queue_movie(super::MovieRequest::new(movie, "story"));
                }
            }
        }
        "setGlobeInputEnabled" => fe.globe.input = arg == "true",
        "enter_online_mode" => {
            fe.note(format!("enter_online_mode({arg}) (0x8259CC38): FENotificationEnterOnlineMode (0x361B3C4C)"));
            post(fe, FeNotification::EnterOnlineMode);
            if arg == "online_required" {
                if !env.values.bool(crate::game::signin::status::ONLINE_ENABLED) {
                    env.nav_events.push("fe_online_user_required_gate".into());
                } else if env.values.int(crate::game::signin::status::ONLINE_STATUS) == 2
                    && !env.values.bool(crate::game::signin::status::ONLINE_PRIVILEGE)
                {
                    env.nav_events.push("fe_online_privilege_required_gate".into());
                }
            }
        }
        "activityfeedwelcomestart" => fe.note("FEActivityWelcomeStart (0xE3455D04)"),
        _ => fe.note(format!("nav action {name}({arg})")),
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv, _dt: f64) {
    if !fe.profile.new_game_active() || fe.profile.new_game_state == 0 {
        return;
    }
    let state = FlowState {
        hint_done: env.values.bool(super::hint::HINT_DONE),
        front_end_idle: !fe.level_lost.message_up,
        movie_playing: fe.movie.is_some(),
        in_drop: fe.in_drop,
        screen: fe.screen,
        exit_save: fe.exit_save,
    };
    let before = fe.profile.new_game_state;
    let actions = fe.profile.new_game_update(&fe.rules, &state);
    if fe.profile.new_game_state != before {
        fe.note(format!("new game: state {before:#x} → {:#x}", fe.profile.new_game_state));
    }
    for a in actions {
        match a {
            FlowAction::ShowHint(h) => {
                env.values.set_bool(super::hint::HINT_DONE, false);
                fe.note(format!("new game: message 0x716B0EC4 (tutorial hint {h:#010x})"));
                super::hint::campaign_hint(fe, env, h);
            }
            FlowAction::GlobeFocus { drop, kind } => {
                env.values.set_int(0x2E, 1);
                fe.note(format!("FEGlobeGoToNode {{{drop:#010x}, {kind}}}"));
                let (peak, range) = fe.career.event(drop).map(|e| fe.career.peak_and_range(e)).unwrap_or((0, 0));
                fe.globe.drop = drop;
                fe.globe.peak = peak;
                fe.globe.range = range;
            }
            FlowAction::PlayMovie(m) => {
                fe.note(format!("FLOW_PlayMovie {m} (new game)"));
                fe.queue_movie(MovieRequest::new(m, "new_game"));
            }
            FlowAction::GlobeProgression { from, to, flag } => {
                fe.note(format!("Campaign_GlobeProgression from {from:#010x} to {to:x?} ({flag})"));
                fe.profile.campaign_progression(&fe.rules, from, &to, flag);
            }
            FlowAction::LaunchDrop(d) => {
                fe.messages.push(super::FeMessage::LoadoutRefresh);
                let rider = ssx_formats::attrib::fnv1(ssx_assets::career::world_tour::NEW_GAME_RIDER.as_bytes());
                super::equipment::flow_equip(fe, env, rider, 0);
                for key in ssx_assets::career::world_tour::NEW_GAME_ITEMS {
                    super::equipment::flow_equip(fe, env, key, 0);
                }
                launch(fe, env, d, true);
            }
            FlowAction::GotoScreen(s) => {
                fe.note(format!("FEGenericNavMsg {{{s:#x}}}"));
                fe.go_to_screen(env, s);
            }
            FlowAction::Save => {
                fe.note("new game: save (FE manager +0xC4)");
                super::savemgr::fe_manager_save(fe, env);
            }
            FlowAction::Loading(true) => fe.busy.add(env, super::busy::LEVEL),
            FlowAction::Loading(false) => fe.busy.release(env, super::busy::LEVEL),
        }
    }
    if fe.profile.new_game_state == NEW_GAME_DONE {
        fe.note("new game done");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropScreen {
    Explore,
    GlobalEvents,
}

impl DropScreen {
    pub const fn id(self) -> u32 {
        match self {
            Self::Explore => screens::id::EXPLORE_DROP,
            Self::GlobalEvents => screens::id::GLOBAL_DROP,
        }
    }
}

pub fn drop_message(fe: &mut FrontEnd, env: &mut FeEnv, screen: DropScreen, drop: u32) {
    if let Some(s) = fe.globe_scene.as_mut() {
        s.list.clear();
        s.rows.clear();
    }
    env.values.set_int(0xB3, 3);
    let (selection, mode) = match screen {
        DropScreen::Explore => (0, 0),
        DropScreen::GlobalEvents => (2, 3),
    };
    fe.menu_selection = selection;
    fe.set_game_mode(env, i64::from(mode));
    fe.fe_mode = mode;
    super::progression::go_to_node(fe, drop, 2);
    fe.go_to_screen(env, screen.id());
}

#[cfg(test)]
mod quit_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_launch_equips_what_the_globes_path_does() {
        use super::super::globe::{FINAL_DROP, TUTORIAL_DROPS};
        use LaunchLoadout::{Equipment, FinalDrop, Tutorial};
        assert_eq!(launch_loadout(FINAL_DROP, DropState::Locked, false, false), FinalDrop);
        assert_eq!(launch_loadout(FINAL_DROP, DropState::Unlocked, false, false), FinalDrop);
        assert_eq!(launch_loadout(FINAL_DROP, DropState::Completed, true, false), Equipment, "a replay");
        assert_eq!(launch_loadout(FINAL_DROP, DropState::Unlocked, false, true), Equipment, "a Freeride");
        for t in TUTORIAL_DROPS {
            assert_eq!(launch_loadout(t, DropState::Unlocked, false, false), Tutorial);
            assert_eq!(launch_loadout(t, DropState::Completed, false, false), Tutorial, "its chapter undone");
            assert_eq!(launch_loadout(t, DropState::Completed, true, false), Equipment, "chapter 2 done");
        }
        for name in ["chapter_1_drop_h2h", "chapter_8_drop_gen_1", "chapter_10_drop_dd", "exp_alps_vorassay_drop_3"] {
            let drop = ssx_formats::attrib::fnv1(name.as_bytes());
            for state in [DropState::Locked, DropState::Unlocked, DropState::Completed] {
                assert_eq!(launch_loadout(drop, state, false, false), Equipment, "{name}");
            }
        }
    }

    #[test]
    fn the_camera_type_is_kept_and_restored() {
        assert_eq!(stored_camera_type(Some(5)), Some(5));
        assert_eq!(stored_camera_type(Some(4)), Some(4));
        assert_eq!(stored_camera_type(Some(0)), Some(0));
        assert_eq!(stored_camera_type(Some(CAMERA_TYPE_REVERSE)), None, "a drop's reverse camera is not kept");
        assert_eq!(stored_camera_type(Some(6)), None, "nor the tutorial's");
        assert_eq!(stored_camera_type(None), None);
        assert_eq!(camera_restore(5, Some(4)), (Some(5), false), "after the hand-over's 15P intro type");
        assert_eq!(camera_restore(0, Some(4)), (Some(0), false));
        assert_eq!(camera_restore(-1, Some(4)), (None, false), "no saved type");
        assert_eq!(camera_restore(6, Some(4)), (None, false));
        assert_eq!(camera_restore(5, Some(CAMERA_TYPE_REVERSE)), (None, true), "the reverse camera keeps its type");
    }

    #[derive(Clone, Copy)]
    enum Run {
        Pick(i32),
        Results(i32),
        Failed,
        Pause(i32),
        RaceStart,
    }

    fn kept_types(keep: bool, mut ctyp: i32, events: &[Run]) -> (i32, Vec<Option<i32>>) {
        let mut restored = Vec::new();
        for e in events {
            match *e {
                Run::Pick(t) => ctyp = pick_store(keep, t).unwrap_or(ctyp),
                Run::Results(t) | Run::Pause(t) => ctyp = results_store(keep, Some(t)).unwrap_or(ctyp),
                Run::Failed => {}
                Run::RaceStart => restored.push(camera_restore(ctyp, Some(0)).0),
            }
        }
        (ctyp, restored)
    }

    #[test]
    fn the_keep_camera_switch_keeps_the_pick_where_the_console_loses_it() {
        use Run::*;
        let failed = [RaceStart, Pick(5), Failed, RaceStart];
        assert_eq!(kept_types(false, 0, &failed), (0, vec![Some(0), Some(0)]), "off: lost");
        assert_eq!(kept_types(true, 0, &failed), (5, vec![Some(0), Some(5)]), "on: kept");
        let next_loop = [RaceStart, Pick(5), RaceStart];
        assert_eq!(kept_types(false, 4, &next_loop), (4, vec![Some(4), Some(4)]), "off: lost");
        assert_eq!(kept_types(true, 4, &next_loop), (5, vec![Some(4), Some(5)]), "on: kept");
        let death = [RaceStart, Pick(4), Failed, RaceStart];
        assert_eq!(kept_types(false, 0, &death), (0, vec![Some(0), Some(0)]), "off: lost");
        assert_eq!(kept_types(true, 0, &death), (4, vec![Some(0), Some(4)]), "on: kept");
        let pause = [Pause(0), RaceStart];
        assert_eq!(kept_types(false, 5, &pause), (0, vec![Some(0)]), "off: the default over the pick");
        assert_eq!(kept_types(true, 5, &pause), (5, vec![Some(5)]), "on: kept");
        let won = [RaceStart, Pick(4), Results(4), RaceStart];
        assert_eq!(kept_types(false, 0, &won), (4, vec![Some(0), Some(4)]));
        assert_eq!(kept_types(true, 0, &won), (4, vec![Some(0), Some(4)]));
        assert_eq!(kept_types(false, -1, &[Results(0)]).0, 0, "off: the results store the type");
        assert_eq!(kept_types(true, -1, &[Results(0)]).0, -1, "on: only a pick is stored");
        assert_eq!(kept_types(true, 0, &[Pick(2), Pick(6)]).0, 0, "neither reverse nor the skydive's type");
    }
}
