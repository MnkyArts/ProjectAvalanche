use std::collections::BTreeMap;

use ssx_ridernet_proto::stats::{BoardValues, StatGroup};
use ssx_ridernet_proto::{DropKey, OnlineError};

use super::numbers::{fnv1, strtol, strtoul};

pub const MAX_TRACKS: usize = 0x100;

pub const SCORE: &str = "score";
pub const GHOST_ID: &str = "ghostid";
pub const SCORE_MODIFIED_TIME: &str = "score_modified_time";
pub const EQUIP_WALL_ID: &str = "equip_wall_id";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub entity: u64,
    pub value: u32,
    pub modified: u32,
    pub wall: u32,
    pub ghost: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntryValues {
    pub value: u32,
    pub modified: u32,
    pub wall: u32,
    pub ghost: i32,
}

pub mod changed {
    pub const WRITTEN: u64 = 1;
    pub const ADDED: u64 = 2;
    pub const OTHER_PASSED: u64 = 8;
}

fn beats(timed: bool, new: u32, old: u32) -> bool {
    if new == u32::MAX {
        return false;
    }
    if old == u32::MAX {
        return true;
    }
    if timed { new < old } else { new > old }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns(Vec<(u32, usize)>);

impl Columns {
    pub fn new(group: &StatGroup) -> Self {
        let mut map: Vec<(u32, usize)> = Vec::with_capacity(group.columns.len());
        for (index, column) in group.columns.iter().enumerate() {
            let hash = fnv1(column.name.as_bytes());
            if let Err(at) = map.binary_search_by_key(&hash, |&(h, _)| h) {
                map.insert(at, (hash, index));
            }
        }
        Self(map)
    }

    pub fn index(&self, name: &str) -> usize {
        let hash = fnv1(name.as_bytes());
        self.0.binary_search_by_key(&hash, |&(h, _)| h).map_or(0, |at| self.0[at].1)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Boards {
    tracks: BTreeMap<DropKey, Vec<Entry>>,
}

impl Boards {
    pub fn clear(&mut self) {
        self.tracks.clear();
    }

    pub fn entries(&self, track: DropKey) -> Option<&[Entry]> {
        self.tracks.get(&track).map(Vec::as_slice)
    }

    pub fn entry(&self, track: DropKey, entity: u64) -> Option<&Entry> {
        self.entries(track)?.iter().find(|e| e.entity == entity)
    }

    pub fn keep(&mut self, track: DropKey, columns: &Columns, answer: &BoardValues) -> Result<bool, OnlineError> {
        let [score, modified, wall, ghost] =
            [SCORE, SCORE_MODIFIED_TIME, EQUIP_WALL_ID, GHOST_ID].map(|name| columns.index(name));
        let mut entries = Vec::with_capacity(answer.rows.len());
        for row in &answer.rows {
            // PORT(choice): a row without a value at a column's index refuses the drop's whole answer (the fetch's
            // error path, 0x40090000): the service's answer is checked before anything of it is kept. The console
            // indexed the row's value list without a bound (`lwzx` at 0x8289E5B0 and its three twins).
            let value = |index: usize| {
                row.values.get(index).map(String::as_str).ok_or_else(|| {
                    OnlineError::InvalidAnswer(format!(
                        "a row of {} values has none at column {index}",
                        row.values.len()
                    ))
                })
            };
            entries.push(Entry {
                entity: row.entity.get(),
                value: strtoul(value(score)?),
                ghost: strtol(value(ghost)?),
                modified: strtoul(value(modified)?),
                wall: strtoul(value(wall)?),
            });
        }
        if !self.tracks.contains_key(&track) && self.tracks.len() >= MAX_TRACKS {
            return Ok(false);
        }
        self.tracks.insert(track, entries);
        Ok(true)
    }

    pub fn put(&mut self, track: DropKey, key: u64, timed: bool, values: EntryValues, other: u64) -> Option<u64> {
        let entries = self.tracks.get_mut(&track)?;
        let mut bits = 0;
        let mut before = u32::MAX;
        match entries.iter_mut().find(|e| e.entity == key) {
            Some(entry) => {
                before = entry.value;
                if beats(timed, values.value, before) {
                    entry.value = values.value;
                    entry.modified = values.modified;
                    entry.wall = values.wall;
                    entry.ghost = values.ghost;
                    bits |= changed::WRITTEN;
                }
            }
            None => {
                let EntryValues { value, modified, wall, ghost } = values;
                entries.push(Entry { entity: key, value, modified, wall, ghost });
                bits |= changed::WRITTEN | changed::ADDED;
            }
        }
        if let Some(entry) = entries.iter().find(|e| e.entity == other)
            && beats(timed, entry.value, before)
            && beats(timed, values.value, entry.value)
        {
            bits |= changed::OTHER_PASSED;
        }
        Some(bits)
    }
}
