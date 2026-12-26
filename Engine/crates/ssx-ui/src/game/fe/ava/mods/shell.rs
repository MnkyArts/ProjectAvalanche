use std::collections::BTreeMap;

use super::controls::Binding;
use super::hotkey::Assigned;
use super::overlay::MenuOverlay;
use super::{Event, InputKind, Place, limits};
use crate::game::GameUi;
use crate::game::fe::FrontEnd;

// PORT(choice): a row that hears input gets the right stick past 0.24 on its larger axis, about the dead zone the
// game's stick reads use (0.25 at 0x82555CAC, the ranges' globe); the console's menus give rows no stick.
const STICK_DEAD: f32 = 0.24;

fn of_package(place: &Place, package: &str) -> bool {
    match place {
        Place::Packages => false,
        Place::Page { package: p, .. } | Place::List { package: p, .. } | Place::Colour { package: p, .. } => {
            p == package
        }
    }
}

fn open_by_script(fe: &mut FrontEnd, package: &str, page: &str) -> bool {
    let m = &fe.ava.mods;
    let ok = m.active
        && of_package(m.place(), package)
        && m.stack.len() < limits::STACK
        && m.menu(package).and_then(|x| x.page(page)).is_some();
    if ok {
        fe.note(format!("mods: {package} opens its page {page}"));
        super::input::push(fe, Place::Page { package: package.to_string(), page: page.to_string() });
    }
    ok
}

fn close_by_script(fe: &mut FrontEnd, package: &str) -> bool {
    let m = &mut fe.ava.mods;
    if !m.active || !of_package(m.place(), package) {
        return false;
    }
    while m.stack.len() > 1 && of_package(m.place(), package) {
        m.stack.pop();
    }
    m.search.clear();
    m.shown.clear();
    fe.note(format!("mods: {package} closes its pages"));
    super::revalidate(fe);
    super::shown_changed(fe);
    true
}

impl GameUi {
    pub fn mod_menu_overlay(&self) -> Option<&MenuOverlay> {
        self.fe.as_ref().map(|f| &f.ava.mods.overlay).filter(|o| !o.items.is_empty() || o.input.is_some())
    }

    pub fn take_mod_menu_events_of(&mut self, packages: &[&str]) -> Vec<Event> {
        let Some(fe) = self.fe.as_mut() else { return Vec::new() };
        let (of, rest) = fe.ava.mods.take_events().into_iter().partition(|e| packages.contains(&e.package()));
        fe.ava.mods.events = rest;
        of
    }

    pub fn mod_menu_shown(&self) -> Option<(String, String)> {
        let m = &self.fe.as_ref()?.ava.mods;
        match m.place() {
            _ if !m.active => None,
            Place::Page { package, page } | Place::List { package, page, .. } | Place::Colour { package, page, .. } => {
                Some((package.clone(), page.clone()))
            }
            Place::Packages => None,
        }
    }

    pub fn open_mod_menu_page(&mut self, package: &str, page: &str) -> bool {
        let mut out = false;
        self.fe_call(|fe, _| out = open_by_script(fe, package, page));
        out
    }

    pub fn close_mod_menu(&mut self, package: &str) -> bool {
        let mut out = false;
        self.fe_call(|fe, _| out = close_by_script(fe, package));
        out
    }

    pub fn mod_menu_stick(&mut self, x: f32, y: f32) {
        if !(x.is_finite() && y.is_finite()) || x.abs().max(y.abs()) < STICK_DEAD {
            return;
        }
        self.fe_call(|fe, _| {
            let Some(r) = fe.ava.mods.overlay.input.clone() else { return };
            let (dx, dy) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
            let e = Event::RowInput { package: r.package, page: r.page, row: r.row, dx, dy, kind: InputKind::Stick };
            let _ = fe.ava.mods.push_event(e);
        });
    }

    pub fn mod_hotkey_capture(&self) -> Option<String> {
        self.fe.as_ref().and_then(|f| f.ava.mods.hotkeys.capture.clone())
    }

    pub fn set_mod_hotkey(&mut self, package: &str, key: Option<Assigned>) {
        self.fe_call(|fe, _| {
            fe.ava.mods.hotkeys.set(package, key);
            if fe.ava.mods.active {
                fe.publish.extend(super::ALL.map(String::from));
            }
        });
    }

    pub fn set_mod_hotkeys(&mut self, keys: BTreeMap<String, Assigned>) {
        self.fe_call(|fe, _| fe.ava.mods.hotkeys.keys = keys);
    }

    pub fn take_mod_hotkey_cleared(&mut self) -> Vec<String> {
        self.fe.as_mut().map(|f| std::mem::take(&mut f.ava.mods.hotkeys.cleared)).unwrap_or_default()
    }

    pub fn mod_hotkey(&mut self, package: &str) -> bool {
        let mut out = false;
        self.fe_call(|fe, env| out = super::hotkey::hotkey(fe, env, package));
        if let Some(fe) = self.fe.as_mut()
            && fe.ava.mods.pending.is_some()
            && fe.screen != crate::game::fe::screens::id::PAUSE
        {
            fe.ava.mods.pending = None;
            out = false;
        }
        out
    }

    pub fn mod_controls_capture(&self) -> Option<(String, String)> {
        self.fe.as_ref().and_then(|f| f.ava.mods.controls.capture.clone())
    }

    pub fn end_mod_controls_capture(&mut self) {
        self.fe_call(|fe, _| {
            fe.ava.mods.controls.read();
            if fe.ava.mods.active {
                fe.publish.extend(super::ALL.map(String::from));
            }
        });
    }

    pub fn set_mod_controls(&mut self, rows: BTreeMap<(String, String), Binding>) {
        self.fe_call(|fe, _| {
            fe.ava.mods.controls.set(rows);
            if fe.ava.mods.active {
                fe.publish.extend(super::ALL.map(String::from));
            }
        });
    }

    pub fn take_mod_controls_cleared(&mut self) -> Vec<(String, String)> {
        self.fe.as_mut().map(|f| std::mem::take(&mut f.ava.mods.controls.cleared)).unwrap_or_default()
    }

    pub fn mod_input_reading(&self) -> bool {
        self.fe.as_ref().is_some_and(|f| f.ava.mods.holds_input())
    }

    pub fn set_mod_recent(&mut self, mut recent: Vec<u32>) {
        recent.retain(|&c| c <= 0xFF_FFFF);
        recent.truncate(super::colour::RECENT);
        self.fe_call(|fe, _| fe.ava.mods.recent = recent);
    }

    pub fn take_mod_recent(&mut self) -> Option<Vec<u32>> {
        let m = &mut self.fe.as_mut()?.ava.mods;
        std::mem::take(&mut m.recent_changed).then(|| m.recent.clone())
    }

    pub fn mod_globe_level(&self) -> Option<u32> {
        let fe = self.fe.as_ref()?;
        fe.scene_made.then(|| fe.globe_scene.as_ref().and_then(|s| s.level)).flatten()
    }
}
