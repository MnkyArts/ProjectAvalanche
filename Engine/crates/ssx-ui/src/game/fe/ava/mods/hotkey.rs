use std::collections::BTreeMap;

use super::{Origin, Place};
use crate::game::fe::{FeEnv, FrontEnd, screens};

pub(super) const SWALLOW_FRAMES: u8 = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assigned {
    pub name: String,
    pub clash: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Hotkeys {
    pub keys: BTreeMap<String, Assigned>,
    pub capture: Option<String>,
    pub(super) swallow: u8,
    pub cleared: Vec<String>,
}

impl Hotkeys {
    pub fn set(&mut self, package: &str, key: Option<Assigned>) {
        if let Some(k) = key {
            self.keys.insert(package.to_string(), k);
        }
        if self.capture.as_deref() == Some(package) {
            self.capture = None;
            self.swallow = SWALLOW_FRAMES;
        }
    }

    pub fn holds_input(&self) -> bool {
        self.capture.is_some() || self.swallow > 0
    }

    pub fn frame(&mut self) {
        self.swallow = self.swallow.saturating_sub(1);
    }
}

pub(super) fn assign(fe: &mut FrontEnd) {
    let m = &mut fe.ava.mods;
    if !matches!(m.place(), Place::Packages) {
        return;
    }
    let Some(package) = m.menus.get(m.window().selected()).map(|x| x.package.clone()) else { return };
    fe.note(format!("mods: the key of {package} is read next"));
    fe.ava.mods.hotkeys.capture = Some(package);
}

pub(super) fn clear(fe: &mut FrontEnd) {
    let m = &mut fe.ava.mods;
    if !matches!(m.place(), Place::Packages) {
        return;
    }
    let Some(package) = m.menus.get(m.window().selected()).map(|x| x.package.clone()) else { return };
    if m.hotkeys.keys.remove(&package).is_some() {
        m.hotkeys.cleared.push(package.clone());
        fe.note(format!("mods: the key of {package} cleared"));
    }
}

pub fn hotkey(fe: &mut FrontEnd, env: &mut FeEnv, package: &str) -> bool {
    if fe.ava.mods.menu(package).is_none() || fe.ava.mods.holds_input() {
        return false;
    }
    let m = &fe.ava.mods;
    if m.active && m.origin == Origin::Pause {
        let own = match m.place() {
            Place::Packages => false,
            Place::Page { package: p, .. } | Place::List { package: p, .. } | Place::Colour { package: p, .. } => {
                p == package
            }
        };
        if own {
            fe.note(format!("mods: the key of {package}: back to the pause menu"));
            env.nav_events.push(super::CLOSE_PAUSE.into());
        }
        return own;
    }
    if m.active {
        return false;
    }
    match fe.screen {
        s if s == screens::id::HUD => {
            if !crate::game::fe::pause::pause_menu(fe, env) {
                return false;
            }
            fe.note(format!("mods: the key of {package}: the ride paused, its page next"));
            fe.ava.mods.pending = Some(package.to_string());
            true
        }
        s if s == screens::id::PAUSE && fe.pause.active => {
            fe.note(format!("mods: the key of {package}: its page over the pause menu"));
            over_pause(fe, env, package);
            true
        }
        _ => false,
    }
}

pub(super) fn pause_ready(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.pause.active
        && !fe.ava.mods.active
        && let Some(package) = fe.ava.mods.pending.take()
    {
        over_pause(fe, env, &package);
    }
}

fn over_pause(fe: &mut FrontEnd, env: &mut FeEnv, package: &str) {
    fe.pause.last = Some(super::PAUSE_ACTION);
    fe.pause.mods = true;
    super::open_page(fe, env, Origin::Pause, package);
}
