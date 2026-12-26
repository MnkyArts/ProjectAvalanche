use bevy::prelude::*;
use ssx_ui::game::GameUi;

use super::LevelGame;
use crate::audio::music::frontend::FrontEndAudio;
use crate::ride::Ride;
use crate::shell::game_mode::GameUiRes;

pub(super) fn pause_now(l: &mut LevelGame, ride: &mut Ride, ui: &mut GameUi, audio: Option<&mut FrontEndAudio>) {
    let Some(fe) = ui.fe.as_mut() else { return };
    let edge = fe.pause_step();
    ride.session.set_loop_step(fe.game_pause.holds_without_reason_2());
    let Some(paused) = edge else { return };
    let sound = fe.game_pause.audio_event();
    let event_mode = fe.game_mode == 3;
    l.paused = paused;
    if event_mode {
        if paused {
            ui.live_events.pause();
        } else {
            ui.live_events.resume();
        }
    }
    if l.live {
        // TODO(guess): a port choice — the game's pause holds the simulation (0x823D2590, only the score manager's
        // update runs; `Session::pause_begin`), and the original's pause in its online sessions (the live events) is
        // not decoded; a network session cannot hold the others' ride; settle: the live events' pause, if it is ever
        // decoded (the live-event manager 0x82426C18).
        ride.hold_pads(paused);
        if !paused && let Some(hold) = l.sim_hold.take() {
            hold.release(ui);
        }
    } else if paused {
        ride.pause();
    } else {
        ride.resume();
    }
    if let Some(a) = audio.filter(|_| !l.live && (!paused || sound.is_some())) {
        a.game_pause_event(paused, sound == Some(true));
    }
    info!(
        "level: the game {} at ride time {:.2} s, UI frame {}{}",
        if paused { "pauses" } else { "runs again" },
        ride.seconds(),
        l.ui_frames,
        if sound == Some(true) { " (a tutorial popup)" } else { "" }
    );
}

pub fn pause_frame(
    level: Option<ResMut<LevelGame>>,
    ride: Option<ResMut<Ride>>,
    mut ui: ResMut<GameUiRes>,
    mut audio: Option<ResMut<FrontEndAudio>>,
) {
    let by_ride = match (level, ride) {
        (Some(mut level), Some(mut ride)) => {
            pause_now(&mut level, &mut ride, &mut ui.0, audio.as_deref_mut());
            level.up && !ride.hold && !level.paused
        }
        _ => {
            _ = ui.0.fe.as_mut().and_then(|fe| fe.pause_step());
            false
        }
    };
    if let Some(fe) = ui.0.fe.as_mut() {
        fe.fader_by_ride = by_ride;
    }
}
