use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use ssx_lua::game::objectives::{Effect, Name, Runner, StatKey, StatValue, World};
use ssx_physics::objectives::{DropScripts, GAME_SCRIPTS, LevelObjectives, LoadWorld};
use ssx_physics::stats::StatsStore;

use super::FrontEnd;

#[derive(Clone, Debug)]
pub struct FeScripts {
    pub runner: Runner,
    pub problems: usize,
}

impl FeScripts {
    pub fn load(big_root: &Path, permanent_flags: &[u32]) -> Self {
        let scripts = DropScripts::load(big_root, Vec::new());
        let game = scripts.named(&GAME_SCRIPTS);
        let mut o = LevelObjectives::load(&game, &[], LoadWorld::default(), false, None, permanent_flags);
        o.runner.level_active = false;
        FeScripts { runner: o.runner, problems: o.report.problems.len() }
    }
}

struct FeWorld<'a> {
    store: &'a mut StatsStore,
    effects: Vec<(String, Effect)>,
}

impl World for FeWorld<'_> {
    fn stat(&mut self, key: &StatKey) -> Option<StatValue> {
        self.store.get(key)
    }
    fn badge_set(&mut self, badge: &Name, category: i32) -> Option<bool> {
        Some(self.store.awarded(badge.hash, usize::try_from(category).unwrap_or(2)))
    }
    fn track_bonus_set(&mut self, bonus: &Name) -> Option<bool> {
        Some(self.store.awarded(bonus.hash, 0))
    }
    fn effect(&mut self, objective: &Name, e: &Effect) {
        match e {
            Effect::AwardBadge { badge, .. } => self.store.award_badge(&badge.text),
            Effect::AwardAchievement(name) => self.store.award_achievement(&name.text),
            Effect::AwardAchievementRaw(id) => self.store.award_achievement_raw(*id),
            Effect::AwardTrackBonus { bonus, flag } => self.store.award_track_bonus(&bonus.text, *flag),
            Effect::BadgeProgress { badge, progress } => self.store.badge_progress_report(badge.hash, *progress),
            _ => {}
        }
        self.effects.push((objective.text.to_string(), e.clone()));
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut super::FeEnv, dt: f32) {
    if fe.in_drop {
        return;
    }
    let Some(mut scripts) = fe.scripts.take() else { return };
    let mut store = StatsStore::registered(fe.executable);
    store.badge_definitions = Arc::new(fe.rules.badge_texts.keys().copied().collect());
    crate::game::stats::into_session(&mut store, &fe.profile, &BTreeMap::new());
    let first = store.badge_log.end();
    let mut world = FeWorld { store: &mut store, effects: Vec::new() };
    scripts.runner.update(dt, &mut world);
    let effects = std::mem::take(&mut world.effects);
    fe.scripts = Some(scripts);
    let controller = env.values.int(super::pads::USER_CONTROLLER_ID);
    let signin = crate::game::signin::status::xam_state(env.ridernet.link());
    crate::game::achievements::take_calls(&mut fe.achievements, &store.achievement_log, 0, controller, signin);
    fe.badge_awards = fe.badge_awards.wrapping_add_unsigned(store.badge_awards);
    let reported = effects.iter().filter(|(_, e)| matches!(e, Effect::BadgeProgress { .. })).count();
    if reported > 0 {
        fe.note(format!("front end: set A: {reported} badge progress report(s)"));
    }
    fe.badge_progress.extend(store.badge_progress.iter().map(|(&k, &v)| (k, v)));
    for key in store.badge_log.since(first) {
        let objective = effects.iter().find_map(|(o, e)| match e {
            Effect::AwardBadge { badge, .. } if badge.hash == key => Some(o.as_str()),
            _ => None,
        });
        let Some(b) = fe.rules.badge_texts.get(&key).cloned() else { continue };
        if fe.profile.award_badge(key) {
            fe.note(format!("front end: {}: badge {} awarded ({})", objective.unwrap_or("?"), b.name, b.title));
            super::notify::post_badge(fe, env.loc, &b);
        }
    }
}
