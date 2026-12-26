use std::collections::BTreeSet;
use std::time::Instant;

use bevy::ecs::system::SystemParam;
use bevy::input::gamepad::Gamepad;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseWheel};
use bevy::prelude::{
    AppExit, ButtonInput, KeyCode, MessageWriter, Messages, MouseButton, Query, Res, ResMut, Resource, error, info,
};
use bevy::time::TimeUpdateStrategy;
use bevy::window::Ime;
use ssx_ui::game::GameUi;

use super::display::DisplayState;
use super::{GameUiRes, Shell};

// PORT(choice): an exit asked while a writer still writes (the profile's, the ghosts', `settings.json`'s, the server
// lists') waits for it with the frames going on, the dock's "Saving" icon up (the save library's 0x10AD2001 …
// 0x10AD1001 form, +0xA4 `TXT_SAVING`) and no input taken, then the app ends; before (main 407047ec) the exit joined
// the writers on the frame's thread and the window stood still on its last frame (39.2 s once under another program's
// 3 GB write, btrfs). The console has no exit of its own: the game runs until the dashboard ends it, and its saves
// are jobs the frame loop runs over frames with the icon up (`FlowAutoSave` 0x83173E60).
pub(super) struct Exiting {
    asked: Instant,
    code: AppExit,
    why: &'static str,
    display_kept: bool,
    said: bool,
    done: bool,
}

#[derive(Resource, Default)]
pub(crate) struct ExitWait {
    asked: bool,
    holding: BTreeSet<&'static str>,
}

impl ExitWait {
    pub(crate) fn ask(&mut self) -> bool {
        !std::mem::replace(&mut self.asked, true)
    }

    pub(crate) fn holding(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.holding.iter().copied()
    }

    #[cfg(feature = "scripts")]
    pub(crate) fn asked(&self) -> bool {
        self.asked
    }

    #[cfg(feature = "scripts")]
    pub(crate) fn hold(&mut self, what: &'static str) {
        self.holding.insert(what);
    }

    #[cfg(feature = "scripts")]
    pub(crate) fn release(&mut self, what: &'static str) {
        self.holding.remove(what);
    }
}

impl Shell {
    pub(super) fn ask_exit(&mut self, code: AppExit, why: &'static str) {
        if let Some(x) = &self.exiting {
            if !x.done {
                info!("shell: exit ({why}) asked while the exit ({}) waits for the writers", x.why);
            }
            return;
        }
        info!("shell: exit asked ({why})");
        self.exiting =
            Some(Exiting { asked: Instant::now(), code, why, display_kept: false, said: false, done: false });
    }

    pub(super) fn exit_written(&self) -> bool {
        self.exiting.as_ref().is_some_and(|x| x.done)
    }

    pub(super) fn exit_frame(
        &mut self,
        ui: &GameUi,
        mut display: Option<&mut DisplayState>,
        parts: &mut ExitWait,
        exit: &mut MessageWriter<AppExit>,
    ) {
        let Some(x) = self.exiting.as_mut() else { return };
        if x.done {
            return;
        }
        if !std::mem::replace(&mut x.display_kept, true)
            && let Some(d) = display.as_deref_mut()
        {
            d.keep_at_exit();
        }
        if parts.ask() {
            self.exit_writing = true;
            return;
        }
        let mut waiting: Vec<&str> = [
            // PORT(choice): the exit does not wait for a save whose write failed and whose dialog asks (the exit clears
            // the input, so no answer comes; the log says the profile's state); the console has no exit.
            ("the save library's saves", ui.fe.as_ref().is_some_and(|fe| fe.savemgr.busy() && !fe.savemgr.asking())),
            ("the profile", self.save.writing()),
            ("the achievements", self.save.achievements_writing()),
            ("the ghosts", self.ghosts.writing()),
            ("the window's state", display.as_deref().is_some_and(DisplayState::writing)),
            ("the port's settings and server lists", ui.fe.as_ref().is_some_and(|fe| fe.files_writing())),
        ]
        .into_iter()
        .filter_map(|(what, busy)| busy.then_some(what))
        .collect();
        waiting.extend(parts.holding());
        self.exit_writing = !waiting.is_empty();
        if !waiting.is_empty() {
            if !std::mem::replace(&mut x.said, true) {
                info!(
                    "shell: Exit: waiting for the writers of {} (the frames go on, the Saving icon up, no input taken)",
                    waiting.join(", ")
                );
            }
            return;
        }
        x.done = true;
        let (why, waited, code) = (x.why, x.asked.elapsed(), x.code.clone());
        info!(
            "shell: Exit: the game closes (the profile {}) — {why}, {} ms after it was asked",
            self.save.describe(ui.fe.as_ref().is_some_and(|fe| fe.savemgr.no_saving)),
            waited.as_millis()
        );
        if code != AppExit::Success {
            error!("shell: the app ends with {code:?}");
        }
        exit.write(code);
    }

    fn settle_writers(&self, ui: &GameUi, display: Option<&DisplayState>) {
        self.save.settle();
        self.ghosts.settle();
        if let Some(d) = display {
            d.settle();
        }
        if let Some(fe) = ui.fe.as_ref() {
            fe.settle_files();
        }
    }
}

// PORT(choice): on a fixed clock every frame waits at its end for the writes it asked (the profile, the ghosts, the
// window's state, `settings.json`, the server lists, a profile rename), so the next frame sees them done. A write ran
// on the wall clock beside frames of fixed time: the sign-in's ghosts group took 382 ms in one run and 563 ms in
// another, so the save library's answer, and the front end's next state with it, came at 13.17 s of the front end's
// clock in one and at 13.53 s in the other (round determinism1: two `--record` runs of one script, the globe 143 762
// px apart). On the wall clock the frames go on while the disk writes, as the console's frame loop ran its save jobs
// over frames (`FlowAutoSave` 0x83173E60); the console had no fixed clock.
pub(super) fn settle_writers(
    strategy: Res<TimeUpdateStrategy>,
    shell: Res<Shell>,
    ui: Res<GameUiRes>,
    display: Option<Res<DisplayState>>,
) {
    if !matches!(*strategy, TimeUpdateStrategy::Automatic) {
        shell.settle_writers(&ui.0, display.as_deref());
    }
}

#[derive(SystemParam)]
pub(super) struct Devices<'w, 's> {
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    mouse: ResMut<'w, ButtonInput<MouseButton>>,
    pads: Query<'w, 's, &'static mut Gamepad>,
    typed: ResMut<'w, Messages<KeyboardInput>>,
    ime: ResMut<'w, Messages<Ime>>,
    clicks: ResMut<'w, Messages<MouseButtonInput>>,
    wheel: ResMut<'w, Messages<MouseWheel>>,
}

pub(super) fn exit_input(shell: Res<Shell>, mut d: Devices) {
    if shell.exiting.is_none() {
        return;
    }
    d.keys.reset_all();
    d.mouse.reset_all();
    for mut pad in &mut d.pads {
        pad.digital_mut().reset_all();
        let axes: Vec<_> = pad.analog().all_axes().copied().collect();
        for axis in axes {
            pad.analog_mut().set(axis, 0.0);
        }
    }
    d.typed.clear();
    d.ime.clear();
    d.clicks.clear();
    d.wheel.clear();
}
