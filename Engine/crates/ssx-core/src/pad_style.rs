//! A port addition: whether the controller last pressed is a PlayStation one (its button pictures the
//! PlayStation's: the game's menus' and HUD's, and the mods' menus' through `isPlayStationController`).
use std::sync::atomic::{AtomicBool, Ordering};

static PLAYSTATION: AtomicBool = AtomicBool::new(false);

pub fn set_playstation(on: bool) {
    PLAYSTATION.store(on, Ordering::Relaxed);
}

pub fn playstation() -> bool {
    PLAYSTATION.load(Ordering::Relaxed)
}

/// Whether a controller was the last thing used (over the keyboard and the mouse).
static IN_USE: AtomicBool = AtomicBool::new(false);

pub fn set_in_use(on: bool) {
    IN_USE.store(on, Ordering::Relaxed);
}

pub fn in_use() -> bool {
    IN_USE.load(Ordering::Relaxed)
}
