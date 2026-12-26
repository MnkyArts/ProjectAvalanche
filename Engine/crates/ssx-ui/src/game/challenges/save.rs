use std::collections::{BTreeMap, VecDeque};

use ssx_formats::save::chunks::RecommendChunk;

use super::{DAY_S, Since};

pub const RING_SLOTS: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub since: Since,
    pub ring: VecDeque<u32>,
    pub map: BTreeMap<u32, u32>,
}

pub fn save(now: u32, ring: &VecDeque<u32>, map: &BTreeMap<u32, u32>, skipped: u32) -> RecommendChunk {
    RecommendChunk {
        online_time: now,
        liked_drops: ring.iter().copied().collect(),
        gear_likes: map.iter().map(|(&k, &v)| (k, v)).collect(),
        unk_skipped: skipped,
    }
}

pub fn load(chunk: &RecommendChunk, now: u32) -> Loaded {
    let floor = now.wrapping_sub(DAY_S);
    let since = Since(if floor < chunk.online_time { floor } else { chunk.online_time });
    let mut ring = VecDeque::with_capacity(RING_SLOTS);
    for &w in &chunk.liked_drops {
        if ring.len() == RING_SLOTS - 1 {
            ring.pop_front();
        }
        ring.push_back(w);
    }
    let map = chunk.gear_likes.iter().copied().collect();
    Loaded { since, ring, map }
}
