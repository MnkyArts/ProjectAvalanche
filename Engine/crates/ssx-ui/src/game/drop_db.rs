#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use ssx_assets::career::{CareerDb, DropType, Event};

use crate::game::fe::globe::nodes::{self, Inputs};
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::screen::{FeRecords, sums};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    Set(u32),
    Frame,
}

impl Word {
    fn or(self, bits: u32) -> Word {
        match self {
            Word::Set(v) => Word::Set(v | bits),
            Word::Frame => Word::Frame,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub peak: u32,
    pub w48: Word,
    pub w4c: Word,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropIn {
    pub key: u32,
    pub peak: u32,
    pub drop_type: i64,
    pub event_type: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DropDb {
    peak_range: BTreeMap<u32, u32>,
    drops: BTreeMap<u32, Record>,
}

pub fn raw_drop_type(t: DropType) -> i64 {
    match t {
        DropType::Explore => 0,
        DropType::Campaign => 1,
        DropType::Type2 => 2,
        DropType::Custom => 3,
        DropType::None => -1,
    }
}

pub fn words(drop_type: i64, event_type: i64) -> (Word, Word) {
    let base = match u32::try_from(event_type) {
        Ok(0..=2) => Word::Set(0x18),
        Ok(3 | 4) => Word::Set(0x4D),
        Ok(5..=7) => Word::Set(0x7D),
        Ok(8) => Word::Set(0x15),
        _ => Word::Frame,
    };
    match drop_type {
        0 => (Word::Set(0x19), base.or(2)),
        1 => (Word::Set(0x15), base.or(2)),
        2 => (Word::Set(0x11), Word::Set(0)),
        3 => (Word::Set(0x11), base.or(0x80)),
        _ => (Word::Frame, base),
    }
}

impl DropDb {
    pub fn build(peaks: impl IntoIterator<Item = (u32, u32)>, drops: impl IntoIterator<Item = DropIn>) -> Self {
        let peak_range: BTreeMap<u32, u32> = peaks.into_iter().filter(|&(_, range)| range != 0).collect();
        let mut out = DropDb { peak_range, drops: BTreeMap::new() };
        for d in drops {
            if d.drop_type == -1 || d.peak == 0 || !out.peak_range.contains_key(&d.peak) {
                continue;
            }
            let (w48, w4c) = words(d.drop_type, d.event_type);
            out.drops.insert(d.key, Record { peak: d.peak, w48, w4c });
        }
        out
    }

    pub fn of(career: &CareerDb) -> Self {
        let peaks = career.peaks.iter().map(|p| (p.key, p.range));
        let drops = career.events.iter().chain(&career.runtime_events).map(|e| drop_in(career, e));
        Self::build(peaks, drops)
    }

    pub fn len(&self) -> usize {
        self.drops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.drops.is_empty()
    }

    pub fn record(&self, key: u32) -> Option<&Record> {
        self.drops.get(&key)
    }

    pub fn walk(&self) -> impl Iterator<Item = (u32, u32, u32)> + '_ {
        self.drops.iter().map(|(&key, r)| (key, r.peak, self.peak_range.get(&r.peak).copied().unwrap_or(0)))
    }

    pub fn query(&self, drop_type: i64, now: impl Fn(u32) -> Option<i64>) -> Vec<u32> {
        self.drops.keys().copied().filter(|&k| now(k).is_some_and(|t| drop_type == 4 || t == drop_type)).collect()
    }

    pub fn query_career(&self, career: &CareerDb, drop_type: i64) -> Vec<u32> {
        self.query(drop_type, |k| career.event(k).filter(|e| e.drop != 0).map(|e| raw_drop_type(e.drop_type)))
    }
}

fn drop_in(career: &CareerDb, e: &Event) -> DropIn {
    DropIn {
        key: e.key,
        peak: career.peak_and_range(e).0,
        drop_type: raw_drop_type(e.drop_type),
        event_type: e.event_type,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Live {
    No,
    Flags(u32),
    Undetermined,
}

pub fn live(db: &DropDb, career: &CareerDb, key: u32) -> Live {
    if key == 0 {
        return Live::No;
    }
    let peak = career.event(key).map_or(0, |e| career.peak_and_range(e).0);
    if peak == 0 || career.range(peak).is_none() {
        return Live::No;
    }
    match db.record(key).map(|r| r.w4c) {
        Some(Word::Set(flags)) => Live::Flags(flags),
        Some(Word::Frame) | None => Live::Undetermined,
    }
}

pub fn check_rebuild(fe: &mut crate::game::fe::FrontEnd, cache: &EventCache) {
    fe.drop_db = DropDb::of(&fe.career);
    rebuild_nodes(fe, cache);
}

pub fn rebuild_nodes(fe: &mut crate::game::fe::FrontEnd, cache: &EventCache) {
    let Some(scene) = fe.globe_scene.as_mut() else { return };
    let records = FeRecords { career: &fe.career, quick: &fe.quick_track.made, class: &fe.ui_drops };
    let data = &scene.data;
    let keys = data.ranges.iter().map(|r| r.key).chain(data.peaks.iter().filter(|p| p.range != 0).map(|p| p.key));
    let names = keys.map(|k| (k, sums::node_icon(cache, &records, &fe.career, k))).collect();
    let runtime = fe
        .career
        .runtime_events
        .iter()
        .map(|e| nodes::runtime_view(data, &fe.career, &fe.quick_track.made, e))
        .collect();
    scene.rebuild_nodes(Inputs { store: Vec::new(), runtime, names });
}

pub fn controller_rebuild(fe: &mut crate::game::fe::FrontEnd, cache: &EventCache) -> Option<usize> {
    if !fe.scene_made {
        return None;
    }
    fe.drop_db = DropDb::of(&fe.career);
    rebuild_nodes(fe, cache);
    let flagged: Vec<u32> =
        fe.career.events.iter().chain(&fe.career.runtime_events).filter(|e| e.unk_89d02fa4).map(|e| e.key).collect();
    for &key in &flagged {
        fe.profile.unlock_drop(&fe.rules, key);
    }
    Some(flagged.len())
}

pub fn notices_posted(fe: &mut crate::game::fe::FrontEnd, cache: &EventCache, notices: &[ssx_assets::career::Notice]) {
    for n in notices {
        if matches!(n, ssx_assets::career::Notice::ChapterUnlocked(_)) {
            controller_rebuild(fe, cache);
        }
    }
}

pub fn live_message(
    fe: &mut crate::game::fe::FrontEnd,
    cache: &EventCache,
    message: &crate::game::liveevents::Message,
) -> bool {
    matches!(message, crate::game::liveevents::Message::DataChanged) && controller_rebuild(fe, cache).is_some()
}
