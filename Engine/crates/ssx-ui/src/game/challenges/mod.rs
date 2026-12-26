pub mod entries;
pub mod save;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use ssx_assets::career::DropType;
use ssx_ridernet_proto::{DropKey, EntityId};

use crate::game::liveevents::cache::{Entry as CacheEntry, EventCache};
use crate::game::liveevents::drops::DropHandle;
use crate::game::records::board::Boards;
use crate::game::records::rows::{self, FriendSource, KIND_FRIEND, KIND_OWN, OwnBest, Row, Take};

#[derive(Clone, Copy, Debug)]
pub struct CustomDrop<'a> {
    pub key: u32,
    pub entry: &'a CacheEntry,
}

impl CustomDrop<'_> {
    pub fn holds(&self, friend: u64) -> bool {
        EntityId::new(friend).is_some_and(|id| self.entry.friends.contains_key(&id))
    }
}

pub fn custom_drops<'a>(
    keys: &[u32],
    cache: &'a EventCache,
    lookup: &dyn Fn(u32) -> (DropHandle, DropType),
) -> Vec<CustomDrop<'a>> {
    let mut out = Vec::new();
    for &key in keys {
        let (handle, drop_type) = lookup(key);
        if let Some(entry) = cache.generated_entry(&handle, drop_type) {
            out.push(CustomDrop { key, entry });
        }
    }
    out
}

pub const DAY_S: u32 = 0x15180;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Since(pub u32);

impl Since {
    pub fn counting(&mut self, now: u32) -> u32 {
        if self.0 == 0 {
            self.0 = now.wrapping_sub(DAY_S);
        }
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardDrop {
    pub key: DropKey,
    pub event_type: i64,
    pub own: Option<OwnBest>,
}

impl BoardDrop {
    pub fn rows(&self, boards: &Boards, friends: &FriendSource, all: bool) -> Vec<Row> {
        let take = Take { own: true, friends: true, all };
        rows::build(Vec::new(), boards, self.key, Some(friends), self.own.as_ref(), take, ascending(self.event_type))
    }
}

pub fn ascending(event_type: i64) -> bool {
    matches!(event_type, 5..=7)
}

pub fn places(rows: &[Row], friend: u64) -> (Option<usize>, Option<usize>) {
    let at = rows.iter().position(|r| r.kind == KIND_FRIEND && r.entity == friend);
    (at, rows.iter().position(|r| r.kind == KIND_OWN))
}

pub fn ahead(friend: Option<usize>, own: Option<usize>) -> bool {
    friend.is_some_and(|f| own.is_none_or(|o| f < o))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FriendCounts {
    pub challenges: i32,
    pub new_challenges: i32,
    pub events: i32,
}

pub struct CountSource<'a> {
    pub boards: &'a Boards,
    pub drops: &'a [BoardDrop],
    pub since: u32,
    pub customs: &'a [CustomDrop<'a>],
}

pub fn friend_counts(src: &CountSource, friends: &FriendSource, friend: u64) -> FriendCounts {
    let events = src.customs.iter().filter(|d| d.holds(friend)).fold(0i32, |n, _| n.wrapping_add(1));
    let mut c = FriendCounts { events, ..FriendCounts::default() };
    for drop in src.drops {
        let rows = drop.rows(src.boards, friends, true);
        let (at, own) = places(&rows, friend);
        if let Some(f) = at.filter(|_| ahead(at, own)) {
            c.challenges += 1;
            if src.since < rows[f].modified {
                c.new_challenges += 1;
            }
        }
    }
    c
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally(BTreeMap<u64, FriendCounts>);

impl Tally {
    pub fn of(&self, friend: u64) -> FriendCounts {
        self.0.get(&friend).copied().unwrap_or_default()
    }
}

pub fn tally(src: &CountSource, friends: &FriendSource) -> Tally {
    let mut counts: BTreeMap<u64, FriendCounts> = BTreeMap::new();
    for custom in src.customs {
        for id in custom.entry.friends.keys() {
            let c = counts.entry(id.get()).or_default();
            c.events = c.events.wrapping_add(1);
        }
    }
    let mut seen = BTreeSet::new();
    for drop in src.drops {
        let rows = drop.rows(src.boards, friends, true);
        let own = rows.iter().position(|r| r.kind == KIND_OWN).unwrap_or(rows.len());
        seen.clear();
        for row in rows[..own].iter().filter(|r| r.kind == KIND_FRIEND) {
            if seen.insert(row.entity) {
                let c = counts.entry(row.entity).or_default();
                c.challenges += 1;
                if src.since < row.modified {
                    c.new_challenges += 1;
                }
            }
        }
    }
    Tally(counts)
}
