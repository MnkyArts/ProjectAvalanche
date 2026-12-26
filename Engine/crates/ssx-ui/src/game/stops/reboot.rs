use anyhow::Result;

use crate::avm1::Vm;
use crate::avm1::pointer::PointerEvent;
use crate::display::Player;
use crate::library::Library;

use super::super::{GameUi, NavWait, fe};

impl GameUi {
    pub fn reboot_due(&self) -> bool {
        self.stops.reboot_due()
    }

    pub fn reboots(&self) -> u32 {
        self.stops.reboots
    }

    pub fn reboot_refused(&mut self, why: &str) {
        self.stops.reboot_refused();
        self.stop_note(format!("ui: the UI's stack is not made anew: {why}"));
    }

    // PORT(choice): a stopped framework movie of a package brings the front end back in a new stack (a new library,
    // VM and display list, the disc's framework booted as at the start) and the screens the nav had loaded come back
    // through its own view loads, the game's state kept; the console runs no package movies and never stops one.
    pub fn reboot(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player) -> Result<()> {
        if let Some(NavWait::Exit { view, .. }) = self.nav_wait.clone() {
            self.view_acknowledged(false, &view);
        }
        let mut views: Vec<String> = self
            .store
            .loaded_view_models
            .iter()
            .filter_map(|v| self.store.view_models.get(v).map(|m| m.view.clone()))
            .collect();
        if self.fe.as_ref().is_some_and(|f| !f.popups.stack.is_empty()) {
            views.push(fe::popup::VIEW.into());
        }
        if let Some(NavWait::Enter(v)) = &self.nav_wait
            && !views.contains(v)
        {
            views.push(v.clone());
        }
        self.handler = None;
        if let Some(path) = self.store.subscribers.iter().find(|s| s.dp == fe::user::DP_DIMMER).map(|s| s.path.clone())
        {
            self.dimmer_taken(vm, lib, player, &path);
        }
        self.store.subscribers.clear();
        self.input.subscribers.clear();
        self.hud.view_gone(None);
        if let Some(front) = self.fe.as_mut() {
            fe::raceresults::leaderboard_view_gone(front, None);
        }
        self.resources.clear();
        self.pending_views.clear();
        self.due_views.clear();
        self.loading_views.clear();
        self.relayout = None;
        self.relayout_due = false;
        self.views_display = self.display;
        if let Some(port) = self.port.as_mut() {
            port.registered = false;
        }
        *vm = vm.renewed();
        player.clear();
        self.stops.reboots += 1;
        let n = self.stops.reboots;
        let frames = match self.boot(vm, lib, player, self.display) {
            Ok(frames) => frames,
            Err(e) => {
                self.stops.reboot_refused();
                self.stop_note(format!("ui: the UI's stack {n} made anew did not boot: {e:#}"));
                return Err(e);
            }
        };
        self.stops.rebuild(&views);
        if let Some((x, y)) = self.pointer_position() {
            vm.pointer_event(PointerEvent::Move { x, y });
        }
        self.stop_note(format!(
            "ui: the UI's stack {n} made anew (a new library, VM and display list; the bootstrapper's {frames} frames \
             run): the views {views:?} come back in turn"
        ));
        Ok(())
    }
}
