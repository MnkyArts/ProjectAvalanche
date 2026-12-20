use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

pub use ssx_content::rules::{
    GearKept, HELD_SPEED_MAX, HELD_SPEED_MIN, HeldSpeed, RARITIES, REWIND_HISTORY_GAME_S, REWIND_HISTORY_MAX_S, RULES,
    Rule, RuleKind, RuleSwitches, RuleValue, SessionRules, SwitchError,
};

// PORT(choice): the switches are the session's (the packages' of this run of the game, not a profile's): held
// process-wide as the mounted packages' folders and the tuner pack are (`data_roots`), each with the package that set
// it, set by the script host's rules after each frame, and left out while a network session lasts (single player only:
// [`hold`]). The console has no rule switches.
static SWITCHES: RwLock<SessionRules> = RwLock::new(SessionRules::OFF);
static HELD: AtomicBool = AtomicBool::new(false);

pub fn set_session(rules: SessionRules) {
    *SWITCHES.write().unwrap_or_else(std::sync::PoisonError::into_inner) = rules;
}

pub fn set(switches: RuleSwitches, by: &str) {
    set_session(SessionRules::all_by(switches, by));
}

pub fn current() -> RuleSwitches {
    session().switches
}

pub fn session() -> SessionRules {
    if HELD.load(Ordering::Acquire) {
        return SessionRules::OFF;
    }
    SWITCHES.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

pub fn reserve_history<R, E>(
    rules: &mut SessionRules,
    reserve: impl FnOnce(usize) -> Result<R, E>,
) -> Result<Option<R>, E> {
    if rules.switches.rewind_history_s == REWIND_HISTORY_GAME_S {
        return Ok(None);
    }
    match reserve(rules.switches.rewind_snapshots()) {
        Ok(ring) => Ok(Some(ring)),
        Err(e) => {
            rules.without_history();
            Err(e)
        }
    }
}

pub fn hold(held: bool) {
    HELD.store(held, Ordering::Release);
}

#[cfg(test)]
mod tests;
