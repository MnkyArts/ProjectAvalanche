use std::collections::VecDeque;

use ssx_lua::game::objectives::fnv1;

use super::StatsStore;

// PORT(choice): the log is the port's link from the ride's store to the profile's badge manager and the achievement
// manager (`ssx_ui`'s `StatsLink`), which take the entries in this order: the console's one badge manager queued the
// notification and pushed the ring at the award itself, its achievement manager queued the call at the node. It keeps
// the last [`BADGE_LOG_KEPT`] (the badge map's record limit 0x400, 0x8258C1B4): more entries between two takes, which
// only a script with that many award nodes in one update makes, leave the earliest untaken; the console's notification
// queue keeps 24 badges (0x82453D40), its ring 5 (0x82489910).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AwardLog<T> {
    first: u64,
    items: VecDeque<T>,
}

impl<T> Default for AwardLog<T> {
    fn default() -> Self {
        AwardLog { first: 0, items: VecDeque::new() }
    }
}

pub type BadgeLog = AwardLog<u32>;

pub const BADGE_LOG_KEPT: usize = ssx_formats::save::chunks::MAX_AWARDS;

impl<T: Copy> AwardLog<T> {
    pub fn end(&self) -> u64 {
        self.first + self.items.len() as u64
    }

    pub fn since(&self, from: u64) -> impl Iterator<Item = T> + '_ {
        let skip = usize::try_from(from.saturating_sub(self.first)).unwrap_or(usize::MAX);
        self.items.iter().skip(skip).copied()
    }

    fn push(&mut self, item: T) {
        if self.items.len() == BADGE_LOG_KEPT {
            self.items.pop_front();
            self.first += 1;
        }
        self.items.push_back(item);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AchievementCall {
    Named(u32),
    Raw(i32),
}

impl StatsStore {
    pub fn award_value(&self, hash: u32, kind: usize) -> u8 {
        match kind {
            0 | 2 => self.awards[kind].get(&hash).copied().unwrap_or(0),
            _ => 0,
        }
    }

    pub fn awarded(&self, hash: u32, kind: usize) -> bool {
        self.award_value(hash, kind) != 0
    }

    fn set_award(&mut self, name: &str, kind: usize, value: u8) {
        if !self.writeable || !matches!(kind, 0 | 2) {
            return;
        }
        let key = fnv1(name.as_bytes());
        let map = &mut self.awards[kind];
        if let Some(v) = map.get_mut(&key) {
            *v = value;
        } else if map.len() < ssx_formats::save::chunks::MAX_AWARDS {
            map.insert(key, value);
        }
        self.names.entry(key).or_insert_with(|| name.to_string());
    }

    pub fn award_track_bonus(&mut self, name: &str, flag: bool) {
        if self.writeable {
            self.set_award(name, 0, u8::from(flag));
        }
    }

    pub fn award_badge(&mut self, name: &str) {
        if !self.writeable {
            return;
        }
        self.badge_awards = self.badge_awards.wrapping_add(1);
        let key = fnv1(name.as_bytes());
        if !self.badge_definitions.contains(&key) || self.awarded(key, 2) {
            return;
        }
        self.set_award(name, 2, 1);
        self.badge_log.push(key);
    }

    pub fn award_achievement(&mut self, name: &str) {
        if self.writeable {
            self.achievement_log.push(AchievementCall::Named(fnv1(name.as_bytes())));
        }
    }

    pub fn award_achievement_raw(&mut self, id: i32) {
        self.achievement_log.push(AchievementCall::Raw(id));
    }

    pub fn badge_progress_report(&mut self, hash: u32, progress: f32) {
        if self.badge_definitions.contains(&hash) {
            self.badge_progress.insert(hash, progress);
        }
    }

    pub fn track_bonuses(&self) -> Vec<String> {
        let set = self.awards[0].iter().filter(|(_, v)| **v != 0);
        set.filter_map(|(h, _)| self.names.get(h).cloned()).collect()
    }
}
