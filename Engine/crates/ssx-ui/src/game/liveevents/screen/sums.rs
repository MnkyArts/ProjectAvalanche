use std::collections::BTreeSet;

use ssx_assets::career::CareerDb;
use ssx_ridernet_proto::EntityId;
use ssx_ridernet_proto::liveevents::EventSetting;

use super::super::cache::{Entry, EventCache};
use super::super::drops::DropHandle;
use super::DropRecords;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sums {
    pub friends: BTreeSet<EntityId>,
    pub players: u32,
    pub pool: i64,
    pub events: u32,
    pub joined: u32,
    pub friends_competing: u32,
}

impl Sums {
    fn add(&mut self, e: &Entry, tu302: bool) {
        let heat = tu302 && e.settings.contains(EventSetting::HeadToHead);
        self.events = self.events.wrapping_add(1);
        self.friends_competing = self.friends_competing.wrapping_add(if heat { 0 } else { e.friends_competing });
        self.players = self.players.wrapping_add(if heat { e.h2h_members } else { e.players });
        if e.joined {
            self.joined = self.joined.wrapping_add(1);
        }
        self.pool = self.pool.wrapping_add(e.pool);
    }

    fn add_friends(&mut self, e: &Entry) {
        self.friends.extend(e.friends.keys().copied());
    }
}

pub fn peak_of(drops: &dyn DropRecords, career: &CareerDb, drop: &DropHandle) -> u32 {
    drops.record(drop.key()).map_or(0, |e| career.peak_and_range(e).0)
}

pub fn in_range(drops: &dyn DropRecords, career: &CareerDb, e: &Entry, range: u32) -> bool {
    career.peak(peak_of(drops, career, &e.drop)).is_some_and(|p| p.range == range)
}

pub fn drop_sums(cache: &EventCache, drop: u32, tu302: bool) -> Sums {
    let mut s = Sums::default();
    if cache.answered {
        for e in cache.entries.iter().filter(|e| e.drop.valid() && cache.generated.parent(e.drop.key()) == drop) {
            s.add(e, tu302);
        }
    }
    s
}

pub fn range_sums(cache: &EventCache, drops: &dyn DropRecords, career: &CareerDb, range: u32, tu302: bool) -> Sums {
    let mut s = Sums::default();
    if cache.answered {
        for e in cache.entries.iter().filter(|e| e.drop.valid() && in_range(drops, career, e, range)) {
            s.add(e, tu302);
            s.add_friends(e);
        }
    }
    s
}

pub fn peak_sums(cache: &EventCache, drops: &dyn DropRecords, career: &CareerDb, peak: u32, tu302: bool) -> Sums {
    let mut s = Sums::default();
    if cache.answered {
        for e in cache.entries.iter().filter(|e| e.drop.valid() && peak_of(drops, career, &e.drop) == peak) {
            s.add(e, tu302);
            s.add_friends(e);
        }
    }
    s
}

pub fn joined_entries(cache: &EventCache) -> i32 {
    if !cache.answered {
        return 0;
    }
    let n = cache.entries.iter().filter(|e| e.joined).fold(0u32, |n, _| n.wrapping_add(1));
    n as i32
}

pub fn node_icon(cache: &EventCache, drops: &dyn DropRecords, career: &CareerDb, key: u32) -> String {
    use super::super::cache::presentation::DEFAULT;
    if cache.answered {
        let default = super::super::cache::presentation::key(DEFAULT);
        for e in &cache.entries {
            if !e.drop.valid() || super::super::cache::presentation::key(&e.presentation) == default {
                continue;
            }
            let peak = peak_of(drops, career, &e.drop);
            let on = key == e.drop.key() || key == peak || career.peak(peak).is_some_and(|p| p.range == key);
            if let Some(images) = cache.presentations.get(&e.presentation).filter(|_| on) {
                return images.icon.clone();
            }
        }
    }
    cache.presentations.get(DEFAULT).map(|i| i.icon.clone()).unwrap_or_default()
}
