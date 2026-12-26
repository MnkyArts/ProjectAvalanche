use bevy::prelude::*;
use ssx_ui::game::GameUi;
use ssx_ui::game::fe::host::Step;
use ssx_ui::game::fe::pause::GameRequest;
use ssx_ui::game::input::Button;
use ssx_ui::game::records::results::ResultsRun;

use super::online::Posted;
use super::results::{RideOutcome, exchange_stats, post_results, results_message, sync_named_flags};
use super::{LevelGame, OwnGhostReload, RestartSwitches};
use crate::audio::music::Music;
use crate::audio::music::frontend::FrontEndAudio;
use crate::ride::Ride;
use crate::shell::game_mode::{self, GameUiRes, UiPipelinesReady};
use crate::ui;

const AUTOPLAY_POPUP_SECONDS: f64 = 2.0;

const SCRIPT_A_HOLD: f64 = 0.1;

// PORT(choice): one loop and no streaming in the port: the switches come on the iterations above, the fewest the
// console takes. The console's frame-state machine switches once both loop threads' clients have answered the request
// (the render loop's 0x8236E158 answers 1 in its next 60 Hz frame; the simulation loop's is the master, 0x82895968
// at 0x8236F1C8), and its loading state waits for the resource manager's pending reads (`[0x838F2298]+0x400A0`); the
// port's level stays resident through a restart.
pub(super) const RESTART_SWITCH_OUT: u64 = 2;
pub(super) const RESTART_SWITCH_IN: u64 = 4;

const DRAWN_FRAMES: u32 = 20;

#[allow(clippy::too_many_arguments)]
pub fn level_frame(
    mut commands: Commands,
    time: Res<Time>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    (pads, slots): (Query<(Entity, &Gamepad)>, Res<game_mode::PadSlots>),
    level: Option<ResMut<LevelGame>>,
    ride: Option<ResMut<Ride>>,
    mut ui: ResMut<GameUiRes>,
    ready: Res<UiPipelinesReady>,
    (meshes, uploads): (Query<(), With<Mesh3d>>, Option<ResMut<crate::render::uploads::LevelUploads>>),
    (mut audio, music): (Option<ResMut<FrontEndAudio>>, Option<Res<Music>>),
    (ui_frame, mut world_check): (Res<ui::UiFrame>, ResMut<game_mode::WorldCheck>),
) {
    let (Some(mut level), Some(mut ride)) = (level, ride) else { return };
    let l = &mut *level;
    let ui = &mut ui.0;
    let dt = time.delta_secs_f64();
    // PORT(choice): a network session's ride and a map's ride hand the front end no race interface, so their restart
    // and their leaving read it as absent (the request's +0x18 0 and +0x1C 0.0) and 0x825175C8's gate sends nothing:
    // those rides give the career nothing, as their results do not. The console had neither kind of ride.
    if let Some(fe) = ui.fe.as_mut() {
        let career = !l.live && l.launch.map.is_none();
        fe.race_interface = career.then(|| ssx_ui::game::liveevents::ride_end::RideEnd {
            progress: ride.session.event.progress,
            racer_loops: ride.session.racer_loops,
        });
    }
    ssx_ui::game::feed::score_manager_flow(ui, &mut ride.session.event.setup);
    l.live_ride_frame(&mut ride, ui);
    if !l.up {
        let uploaded = uploads.as_ref().is_none_or(|u| !u.pending());
        let hooks = !crate::render::hooks::runtime::composing();
        l.ready_frames = if ready.0 && !meshes.is_empty() && uploaded && hooks { l.ready_frames + 1 } else { 0 };
        let mode_ready = ui.live_level_start(ride.session.bots.as_mut().and_then(|b| b.spawner.as_mut()));
        if l.ready_frames >= DRAWN_FRAMES && !ui.views_loading() && mode_ready {
            l.up = true;
            ui.live_level_started();
            ride.hold = false;
            if let Some(mut uploads) = uploads {
                info!("{}", crate::render::uploads::finish(&mut uploads));
            }
            ui.values.set_bool(ssx_ui::game::values::id::READY, true);
            ui.fe_call(ssx_ui::game::fe::pads::hud_ready);
            ui.fe_call(ssx_ui::game::fe::flow::hud_ready);
            // PORT(choice): the world drawn for `DRAWN_FRAMES` frames stands for the camera's streaming query finding
            // its entries resident (0x824D1998 +0x74, 0x82980620; 0x824D0A00 / 0x824D1AC8 only place it in the level's
            // start); the port does not stream the level from a disc.
            ui.fe_call(ssx_ui::game::fe::flow::stream_ready);
            if let Some(a) = audio.as_mut() {
                a.gameplay_start();
            }
            info!("level: drawn after {:.1} s: go_to_hud, the ride starts", l.spawned.elapsed().as_secs_f32());
            if ui.nav.is_active("backgroundcontainer_on") {
                error!("level: the boot's background view is still loaded: it covers the level's world");
            }
        }
        return;
    }
    if ui.fe.as_ref().is_some_and(|f| f.level_start.query) {
        info!("level: the survive loop's streaming report at ride time {:.2} s", ride.seconds());
        ui.fe_call(ssx_ui::game::fe::flow::stream_ready);
    }
    let badges = ride.session.stats.awards[2].len();
    let badge_new = std::mem::replace(&mut l.badges_seen, badges) != badges;
    if l.live {
        if badge_new {
            info!("level: a network session's ride awarded a badge: not into the profile, no notification");
        }
    } else if l.launch.map.is_some() {
        if badge_new {
            info!("level: a map's ride awarded a badge: not into the profile, no notification");
        }
    } else {
        exchange_stats(ui, &mut ride.session.stats);
    }
    sync_named_flags(l, &mut ride, ui);
    if !l.live && l.launch.map.is_none() {
        l.results_request.frame(&mut ride, ui);
        repost_frame(l, ui);
    }
    for id in [ssx_ui::game::values::id::READY, ssx_ui::game::values::id::RACE_STARTED] {
        ride.session.set_ui_flag(id, ui.values.bool(id));
    }
    let secs = ride.seconds();
    l.ride_seconds = secs;
    l.frame_ms.push(dt * 1000.0);
    if secs >= l.next_log {
        let n = l.frame_ms.len().min(300);
        let recent = &l.frame_ms[l.frame_ms.len() - n..];
        let avg = recent.iter().sum::<f64>() / n.max(1) as f64;
        let max = recent.iter().copied().fold(0.0, f64::max);
        let m = l.ui_ms.len().min(300);
        let ui_avg = l.ui_ms[l.ui_ms.len() - m..].iter().sum::<f64>() / m.max(1) as f64;
        info!(
            "level: {secs:.0} s: frame time {avg:.2} ms average, {max:.1} ms max over the last {n} frames; the UI's \
             CPU {ui_avg:.2} ms"
        );
        l.next_log += 10.0;
    }
    while l.shots.first().is_some_and(|(t, _)| secs >= *t) {
        let (_, path) = l.shots.remove(0);
        if let Some(op) = game_mode::ui_cover(&ui_frame) {
            world_check.covered_by_ui(&path, op);
        }
        game_mode::screenshot(&mut commands, path, true);
    }
    l.clock += dt;
    match l.prompts.as_mut() {
        Some(p) if l.results_posted => p.release(keys.bypass_change_detection()),
        Some(p) => {
            for name in p.frame(l.clock, ui, keys.bypass_change_detection()) {
                game_mode::screenshot(&mut commands, l.shot_dir.join(format!("{name}.png")), false);
            }
        }
        None => {}
    }
    if l.takes_input() {
        pause_input(&mut commands, l, ui, keys.bypass_change_detection(), &pads, &slots);
    } else if l.live && l.results_posted {
        results_script(&mut commands, l, ui);
    }
    for r in std::mem::take(&mut l.requests) {
        match r {
            GameRequest::Restart { update } => {
                ride.hold = true;
                l.restart_at = Some(RestartSwitches { asked: update, out_done: false });
            }
            GameRequest::Quit => ride.hold = true,
            _ => {}
        }
    }
    l.ui_frames += 1;
    let updates = ui.fe.as_ref().map_or(0, |fe| fe.updates);
    if let Some(r) = l.restart_at.as_mut().filter(|r| r.out_due(updates)) {
        r.out_done = true;
        if let Some(fe) = ui.fe.as_mut() {
            fe.switch_frame_state(ssx_ui::game::fe::frame_state::FrameState::Loading);
        }
        if let Some(m) = music.as_deref() {
            m.restart();
        }
        // PORT(choice): the port posts the pause's end to the audio at a restart, so the next song plays at once (the
        // user's decision, 2026-11-15: keep the music playing) and the speech with it. The console posts none: the
        // audio event 0xEA473DCC comes only from the BE step's pause end 0x823D2D40, and the BE shutdown 0x823D1198
        // frees the pause manager and clears +0x22 without it. Its SFX level end 0x83094808 sets the eight
        // `*_send_pause_on` globals to 1 as the pause end 0x83094530 does, so the SFX are the same; the music and the
        // speech stay paused. The MusicBox player's +0x24 and its voice's Pause input are cleared only by
        // `UnpauseMusic` 0x8310FA90 (its one caller the MusicBox's handler 0x831125E0), not by `StopMusic` 0x83110C68
        // or a song's start 0x8310BF18; the speech level end 0x8308E468 posts `StopSpeech`, `Clear Follow`, `Clear
        // Triggered Contexts`, `Reset Context Variables` and clears +0x49 but not +0x18, `UnpauseSpeech` is posted
        // only by 0x8308E288 / 0x8308E2E8 and the speech voices' Pause input is written only by 0x835E90A8 /
        // 0x835E9100. On the console the new song and the speech were silent until the next pause ended.
        if std::mem::take(&mut l.paused)
            && let Some(a) = audio.as_mut()
        {
            a.game_pause(false);
        }
        let gamertag = ui.values.str(0x22B).to_string();
        l.take_ghost_at_restart(&ride, &gamertag);
    }
    if l.restart_at.is_some_and(|r| r.in_due(updates)) {
        l.restart_at = None;
        if let Some(fe) = ui.fe.as_mut() {
            fe.switch_frame_state(ssx_ui::game::fe::frame_state::FrameState::Level);
            fe.game_pause.reset();
        }
        let bots = ride.session.bots.as_ref();
        match (bots.and_then(|b| b.own_ghost_slot()), bots.and_then(|b| b.friend_ghost())) {
            (Some(slot), _) => {
                info!("level: the restart loads the own ghost's request (slot {slot}) again");
                l.own_ghost_reload = OwnGhostReload::Due(slot);
            }
            (None, Some(id)) => {
                info!("level: the restart fetches the friend's ghost {id} again");
                l.own_ghost_reload = OwnGhostReload::FriendDue(id);
            }
            (None, None) => restart_level(l, &mut ride, ui, None),
        }
    }
    if let OwnGhostReload::Loaded(_) = l.own_ghost_reload
        && let OwnGhostReload::Loaded(replay) = std::mem::take(&mut l.own_ghost_reload)
    {
        restart_level(l, &mut ride, ui, Some(replay));
    }
    if !l.stopped && l.result.is_none() && l.stop_after.is_some_and(|s| secs >= s) {
        l.stopped = true;
        info!("level: the ride's time limit ({secs:.1} s): go_to_quit_stage");
        ui.nav.raise("go_to_quit_stage");
    }
    if l.live
        && !l.live_rounds
        && l.restart_at.is_none()
        && let Some(r) = l.result.as_ref()
    {
        info!(
            "level: a network session's run ended (time {} ms, points {}, failed {}): no results; the run starts over",
            r.time_ms, r.points, r.failed
        );
        ride.hold = true;
        ui.fe_call(ssx_ui::game::fe::pause::do_restart);
    }
    if !l.live
        && !l.results_posted
        && let Some(r) = l.result.as_ref()
    {
        l.results_posted = true;
        results_message(ui, &ride.session, r);
    }
    if !l.live
        && l.results_posted
        && let Some(r) = l.result.clone()
        && let Some(done) = ride.session.results_job.take_processed()
    {
        let posted = if l.launch.map.is_some() {
            let event_type = l.launch.event_type as i32;
            let mode = ride.map.as_ref().and_then(|m| Some((m.id.to_string(), m.mode.as_ref()?)));
            let run = mode.as_ref().map(|(map, mode)| ssx_ui::game::ride::MapRun {
                map,
                mode: &mode.name,
                rules: &mode.rules,
                gamemode: mode.gamemode.is_some(),
                sim_content_id: ride.sim_content_id(),
            });
            let exe = ride.world().tuning.executable;
            ssx_ui::game::ride::post_map_results(ui, event_type, &l.launch.rider, &r, run.as_ref(), exe)
        } else {
            let bonuses = done.track_bonuses;
            if !bonuses.is_empty() {
                info!("level: track bonuses awarded: {bonuses:?}");
            }
            let splits = ride.session.event.explore_splits().unwrap_or_default();
            let (results_time, entry) = l.results_request.processed(ui, l.launch.drop);
            if let Some(e) = entry {
                info!(
                    "level: 0x8251D858: the player's board entry {} (value {}, ghost {})",
                    e.entity, e.value, e.ghost
                );
            }
            let leaderboard_live = l.results_request.leaderboard_live(ui);
            let outcome = RideOutcome {
                results_time,
                leaderboard_live,
                track_bonuses: bonuses,
                bot_scores: l.bot_scores.clone(),
                splits,
                sim_content_id: ride.sim_content_id().map(str::to_string),
                executable: ride.world().tuning.executable,
            };
            let (posted, passed) = post_results(ui, &l.launch, &r, outcome, &mut ride.session.stats);
            let kept = posted.keep_ghost;
            let request = done.request;
            l.results_request.posted(ui, l.launch.drop, &r, Posted { entry, kept, passed: &passed, request });
            posted
        };
        if let Some(why) = posted.best_not_kept {
            ssx_assets::content::data::simid::best_not_kept(ride.big_root(), &l.launch.event, why);
        }
        let won = posted.won;
        l.save_due = true;
        let mask = ui.fe.as_ref().and_then(|f| f.results_run.as_ref()).map_or(0, ResultsRun::mask);
        let upload = mask & ssx_ui::game::records::results::UPLOAD_EXPLORE != 0;
        let keep = posted.keep_ghost;
        let score = if keep {
            ui.fe.as_ref().and_then(|f| f.profile.explore_scores.get(&l.launch.drop)).map(|e| e.score)
        } else {
            upload.then_some(r.value)
        };
        let drop = l.launch.drop;
        let due = score.map(|score| super::GhostDue { drop, score, keep, upload, live: None, new_slot: false });
        l.ghost_due.extend(due);
        let summary = ui.fe.as_ref().map_or_else(String::new, |f| game_mode::summary(&f.profile));
        info!(
            "level: results posted ({}, medal {:?} against the rows {:?}): {summary}; Results_Process at step {}",
            if won { "won" } else { "not won" },
            posted.medal,
            r.rivals,
            ride.steps
        );
        ui.fe_call(ssx_ui::game::fe::flow::results_processed);
    }
}

fn repost_frame(l: &mut LevelGame, ui: &mut GameUi) {
    let drop = l.launch.drop;
    let Some(done) = l.results_request.repost_frame(ui, drop, l.result.as_ref()) else { return };
    l.save_due = true;
    let mask = ui.fe.as_ref().and_then(|f| f.results_run.as_ref()).map_or(0, ResultsRun::mask);
    let upload = mask & ssx_ui::game::records::results::UPLOAD_EXPLORE != 0;
    let keep = mask & ssx_ui::game::records::results::SAVE_LOCAL != 0;
    info!("level: the repost's object: the profile saved again, its mask {mask:#x} (upload {upload}, keep {keep})");
    if keep || upload {
        let score = done.result.value;
        l.ghost_due.push(super::GhostDue { drop: done.drop, score, keep, upload, live: None, new_slot: keep });
    }
}

fn restart_level(
    l: &mut LevelGame,
    ride: &mut Ride,
    ui: &mut GameUi,
    own: Option<Option<ssx_assets::ghosts::GhostReplay>>,
) {
    LevelGame::ghosts_module_reloaded(ride, ui);
    ride.respawn();
    ui.bigworld_restart();
    if let Some(replay) = own {
        match &replay {
            Some(g) => info!(
                "level: the restart's own ghost: {} samples over {:.2} s (score {})",
                g.posi.times.len(),
                g.duration(),
                g.header.score
            ),
            None => info!("level: the restart's own ghost did not load: its request has no racer in this run"),
        }
        if let Some(race) = ride.session.bots.as_mut()
            && let Err(e) = race.reload_own_ghost(replay)
        {
            warn!("level: the restart's own ghost has no racer: {e:#}");
        }
    }
    if let Some(sp) = ride.session.bots.as_mut().and_then(|b| b.spawner.as_mut()) {
        ui.bigworld_spawner_apply(sp);
    }
    l.feed = l.feed0.clone();
    l.feed.score_manager_feed(ui, &ride.state, &ride.session);
    l.sim_hold = None;
    l.ghosts = l.ghosts0.clone();
    l.result = None;
    l.results_posted = false;
    l.restarts += 1;
    let launch = l.launch.clone();
    let name = ui.fe.as_ref().and_then(|fe| ssx_ui::game::fe::flow::range_visit_name(fe, &launch));
    if let Some(n) = ui.fe.as_mut().and_then(|fe| ssx_ui::game::fe::flow::count_range_visit(fe, &launch)) {
        info!("level: the restart's game simulation counts visit {n} of the range by {}", launch.rider);
    }
    if let Some(name) = name {
        let key = ssx_formats::attrib::fnv1(name.as_bytes());
        ride.session.stats.add_int_key(key, ssx_physics::stats::PERSISTENT, 1, true);
    }
    ui.live_simulation_begin();
    if ui.live_level_start(ride.session.bots.as_mut().and_then(|b| b.spawner.as_mut())) {
        ui.live_level_started();
        restart_started(ride, ui);
    } else {
        info!("level: the restarted Global Event ride waits for the live event manager");
        l.live_start_due = true;
    }
}

pub(super) fn restart_started(ride: &mut Ride, ui: &mut GameUi) {
    ui.values.set_bool(ssx_ui::game::values::id::READY, true);
    ui.fe_call(ssx_ui::game::fe::pads::hud_ready);
    ui.fe_call(ssx_ui::game::fe::flow::hud_ready);
    ui.fe_call(ssx_ui::game::fe::flow::stream_ready);
    ride.hold = false;
    info!("level: the event starts over");
}

fn results_script(commands: &mut Commands, l: &mut LevelGame, ui: &mut GameUi) {
    while l.script.first().is_some_and(|(t, _)| *t <= l.clock) {
        match l.script.remove(0).1 {
            Step::Press(b) => {
                info!("level: press {b:?} (script, under the round's results), UI frame {}", l.ui_frames);
                ui.press(ssx_ui::game::input::SCRIPT_DEVICE, b);
            }
            Step::Shot(name) => game_mode::screenshot(commands, l.shot_dir.join(format!("{name}.png")), false),
            step => info!("level: {step:?} (script) is not taken under the round's results"),
        }
    }
}

fn pause_input(
    commands: &mut Commands,
    l: &mut LevelGame,
    ui: &mut GameUi,
    keys: &mut ButtonInput<KeyCode>,
    pads: &Query<(Entity, &Gamepad)>,
    slots: &game_mode::PadSlots,
) {
    if l.script_a_until.is_some_and(|t| l.clock >= t) {
        keys.release(KeyCode::Space);
        l.script_a_until = None;
    }
    if l.script_back_until.is_some_and(|t| l.clock >= t) {
        keys.release(KeyCode::KeyC);
        l.script_back_until = None;
    }
    if let Some((key, _)) = l.script_bumper_until.filter(|(_, t)| l.clock >= *t) {
        keys.release(key);
        l.script_bumper_until = None;
    }
    let typing = ui.text_focused();
    let pad_start = pads.iter().any(|(e, p)| p.just_pressed(GamepadButton::Start) && slots.device(e).is_some());
    let mut start = pad_start || (!typing && keys.just_pressed(KeyCode::Escape));
    let mut script_presses = Vec::new();
    while l.script.first().is_some_and(|(t, _)| *t <= l.clock) {
        match l.script.remove(0).1 {
            Step::Press(b @ (Button::DigitalOne | Button::Select)) if typing => {
                info!("level: press {b:?} (script, the on-screen keyboard's), UI frame {}", l.ui_frames);
                script_presses.push(b);
            }
            Step::Press(Button::DigitalOne) => {
                info!("level: press DigitalOne (script: Space, the UI's and the ride's A), UI frame {}", l.ui_frames);
                keys.press(KeyCode::Space);
                l.script_a_until = Some(l.clock + SCRIPT_A_HOLD);
            }
            Step::Press(Button::Select) => {
                info!("level: press Back (script: C, the ride's Back), UI frame {}", l.ui_frames);
                keys.press(KeyCode::KeyC);
                l.script_back_until = Some(l.clock + SCRIPT_A_HOLD);
            }
            Step::Press(b @ (Button::LeftBumper | Button::RightBumper)) => {
                let key = if b == Button::LeftBumper { KeyCode::KeyQ } else { KeyCode::KeyE };
                info!("level: press {b:?} (script: the UI's and the keyboard's {key:?}), UI frame {}", l.ui_frames);
                keys.press(key);
                l.script_bumper_until = Some((key, l.clock + SCRIPT_A_HOLD));
                script_presses.push(b);
            }
            Step::Press(b) => {
                info!("level: press {b:?} (script), UI frame {}", l.ui_frames);
                start |= b == Button::Start;
                script_presses.push(b);
            }
            Step::Hold(b, down) => {
                info!("level: {} {b:?} (script), UI frame {}", if down { "hold" } else { "lift" }, l.ui_frames);
                ui.script_hold(b, down);
            }
            Step::Shot(name) => game_mode::screenshot(commands, l.shot_dir.join(format!("{name}.png")), false),
            Step::Nav(e) => {
                info!("level: nav event {e} (script)");
                ui.nav.raise(&e);
            }
            Step::TutorialPopup(text) => {
                info!("level: DO_TutorialPopup({text}) (script)");
                ui.tutorial_popup(&text);
            }
            Step::Chat(quick) => {
                let opened = ui.chat_open(quick);
                info!("level: the chat key (quick {quick}, script): {}", if opened { "opened" } else { "not opened" });
            }
            Step::Text(t) => {
                info!("level: type {t:?} (script)");
                for c in t.chars() {
                    ui.text_input(ssx_ui::game::fe::ava::keyboard::TextInput::Char(c));
                }
            }
            Step::TextKey(k) => {
                info!("level: key {k:?} (script)");
                ui.text_input(k);
            }
            step @ (Step::Pad(_) | Step::Focus(_)) => {
                info!("level: {step:?} (script) at ride UI frame {}", l.ui_frames);
                ssx_ui::game::fe::host::script_interrupt(ui, &step);
            }
            Step::Input { id, down } => {
                info!(
                    "level: {} {id} (script) at ride UI frame {}",
                    if down { "press" } else { "release" },
                    l.ui_frames
                );
                l.script_inputs.push((id, down));
            }
            Step::PointerMove(x, y) => {
                info!("level: pointer at ({x}, {y}) (script)");
                ui.pointer_move(x, y);
            }
            Step::Click(b) => {
                info!("level: pointer {b:?} click (script)");
                ui.pointer_button(b, true);
                ui.pointer_button(b, false);
            }
            Step::PointerHold(b, down) => {
                info!("level: pointer {b:?} {} (script)", if down { "held" } else { "let go" });
                ui.pointer_button(b, down);
            }
            Step::Wheel(n) => {
                info!("level: pointer wheel {n} (script)");
                ui.pointer_wheel(n);
            }
            _ => {}
        }
    }
    let mut presses = script_presses;
    if l.autoplay {
        let popup = ui.fe.as_ref().filter(|f| f.tutorial_pause.shown && !f.tutorial_pause.hidden);
        let text = popup.and_then(|f| f.tutorial_pause.current.as_ref()).map(|p| p.message.clone());
        if text != l.popup_text {
            (l.popup_text, l.popup_since, l.popup_presses) = (text, None, 0);
        }
        match (l.popup_text.is_some(), l.popup_since) {
            (true, None) => l.popup_since = Some(l.clock),
            (true, Some(since)) if l.clock - since >= AUTOPLAY_POPUP_SECONDS => {
                info!("level: press DigitalOne (autoplay: the tutorial popup)");
                presses.push(Button::DigitalOne);
                l.popup_since = None;
                l.popup_presses += 1;
            }
            _ => {}
        }
    }
    for b in presses {
        ui.press(ssx_ui::game::input::SCRIPT_DEVICE, b);
    }
    ui.game_input(start && !ui.chat_held());
}
