use std::collections::{BTreeMap, VecDeque};

use ssx_assets::career::random::GameRandom;

use super::feed::{self, Feed};
use crate::game::records::rows::{KIND_OWN, Row};

pub mod kind {
    pub const FIRST_TRACKS: u32 = 0;
    pub const RIVAL: u32 = 2;
    pub const LARGEST_POT: u32 = 3;
    pub const MOST_USERS: u32 = 4;
    pub const AFFORDABLE: u32 = 5;
    pub const STANDING: u32 = 6;
    pub const FRIENDS_JOINED: u32 = 7;
    pub const FRIEND_RECORD: u32 = 8;
    pub const FRIEND_FAVORITE: u32 = 9;
    pub const POST: u32 = 10;
    pub const FAVORITE: u32 = 11;
    pub const GEAR: u32 = 12;
}

pub const BUCKETS: usize = 13;
pub const BUCKET_LEN: usize = 10;
pub const CAPS: [usize; BUCKETS] = [3, 1, 10, 2, 2, 2, 5, 5, 3, 2, 1, 2, 1];
pub const GEAR_TYPES: usize = 7;
pub const LIKED: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub kind: u32,
    pub id: u32,
    pub score: f32,
    pub drop: u32,
    pub mode: i64,
    pub gear: usize,
    pub rival: Rival,
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Extra {
    #[default]
    None,
    Pot {
        pool: i64,
    },
    Users {
        players: u32,
    },
    Fee {
        fee: i32,
    },
    Standing {
        pool: i64,
        friends: u32,
        author: u64,
    },
    Joined {
        author: u64,
        friends: u32,
    },
    Record {
        time: u32,
        value: u32,
        own: u32,
        poster: u64,
    },
    Favorite {
        time: u32,
        poster: u64,
    },
    Post {
        title: String,
        body: String,
        time: u32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rival {
    pub value: u32,
    pub at: i32,
    pub own: u32,
    pub entity: u64,
}

impl Candidate {
    pub fn new(kind: u32, score: f32, drop: u32) -> Self {
        Candidate { kind, id: 0, score, drop, mode: 0, gear: 0, rival: Rival::default(), extra: Extra::None }
    }
}

pub const MAP_CAP: usize = 0x190;

#[derive(Clone, Debug)]
pub struct Objects {
    map: BTreeMap<u32, (Candidate, i32)>,
    next: u32,
    dirty: bool,
}

impl Default for Objects {
    fn default() -> Self {
        Objects { map: BTreeMap::new(), next: 1, dirty: false }
    }
}

impl Objects {
    pub fn make(&mut self, mut c: Candidate) -> Option<Candidate> {
        if self.map.len() >= MAP_CAP {
            return None;
        }
        c.id = self.next;
        self.map.entry(c.id).or_insert_with(|| (c.clone(), 0));
        self.next = match self.next.wrapping_add(1) {
            0 => 1,
            n => n,
        };
        self.dirty = true;
        Some(c)
    }

    pub fn destroy(&mut self, id: u32) {
        self.map.remove(&id);
    }

    pub fn hold(&mut self, id: u32) {
        if let Some((_, refs)) = self.map.get_mut(&id) {
            *refs = refs.wrapping_add(1);
        }
    }

    pub fn release(&mut self, id: u32) {
        if let Some((_, refs)) = self.map.get_mut(&id) {
            *refs = refs.wrapping_sub(1);
            self.dirty = true;
        }
    }

    pub fn sweep(&mut self) {
        if self.dirty {
            self.map.retain(|_, (_, refs)| *refs > 0);
            self.dirty = false;
        }
    }

    pub fn get(&self, id: u32) -> Option<&Candidate> {
        self.map.get(&id).map(|(c, _)| c)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

pub fn weight(kind: u32) -> f64 {
    match kind {
        1 | 3 | 4 | 9 | 11 | 12 => 1.0,
        2 | 7 => 2.0,
        6 | 8 => 3.0,
        10 => 4.0,
        _ => 0.0,
    }
}

pub fn priority(c: &Candidate) -> f32 {
    (weight(c.kind) + f64::from(c.score)) as f32
}

fn sort(v: &mut [Candidate]) {
    for i in 1..v.len() {
        let p = priority(&v[i]);
        let mut j = i;
        while j > 0 && priority(&v[j - 1]) < p {
            j -= 1;
        }
        v[j..=i].rotate_right(1);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Collector {
    buckets: [Vec<Candidate>; BUCKETS],
}

impl Collector {
    pub fn add(&mut self, c: Candidate, objects: &mut Objects) {
        let Some(bucket) = usize::try_from(c.kind).ok().and_then(|k| self.buckets.get_mut(k)) else { return };
        if bucket.len() >= BUCKET_LEN {
            match bucket.last() {
                Some(last) if priority(last) < priority(&c) => {
                    if let Some(gone) = bucket.pop() {
                        objects.destroy(gone.id);
                    }
                }
                _ => {
                    objects.destroy(c.id);
                    return;
                }
            }
        }
        bucket.push(c);
        sort(bucket);
    }

    pub fn bucket(&self, kind: u32) -> &[Candidate] {
        usize::try_from(kind).ok().and_then(|k| self.buckets.get(k)).map_or(&[], Vec::as_slice)
    }

    pub fn len(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn best(&self) -> Option<&Candidate> {
        let mut best: Option<&Candidate> = None;
        let mut high = -1.0f32;
        for c in self.buckets.iter().filter_map(|b| b.first()) {
            let p = priority(c);
            if p > high {
                best = Some(c);
                high = p;
            }
        }
        best
    }

    pub fn draw(&self, n: usize, rng: &mut impl GameRandom) -> Vec<Candidate> {
        let mut pool: Vec<Candidate> =
            self.buckets.iter().zip(CAPS).flat_map(|(b, cap)| b.iter().take(cap).cloned()).collect();
        let mut out = Vec::with_capacity(n.min(pool.len()));
        for _ in 0..n.min(pool.len()) {
            let i = rng.below(pool.len() as u32) as usize;
            if i >= pool.len() {
                break;
            }
            out.push(pool.remove(i));
        }
        sort(&mut out);
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Likes {
    pub drops: VecDeque<u32>,
    pub gear: BTreeMap<u32, u32>,
}

pub fn gear_key(gear: usize) -> Option<u32> {
    super::GEAR_NAMES.get(gear).map(|name| crate::game::records::numbers::fnv1(name.as_bytes()))
}

impl Likes {
    pub fn like(&mut self, drop: u32, required: &[i64]) {
        if !self.drops.contains(&drop) {
            if self.drops.len() >= LIKED {
                self.drops.pop_front();
            }
            self.drops.push_back(drop);
        }
        for &g in required {
            // PORT(choice): a negative type is skipped — only a mod's record has one (the disc's 154 Explore drops
            // hold 0…7); the console's compare is signed and it read its seven-name table 0x837E90C8 before its start.
            // (0x8246C9B8…: the node found gets +1 as a 32-bit word, `addi r10,r10,0x1` at 0x8246C9D0; else a node of 1
            // is inserted, 0x82983D60)
            if let Some(key) = usize::try_from(g).ok().and_then(gear_key) {
                let n = self.gear.entry(key).or_insert(0);
                *n = n.wrapping_add(1);
            }
        }
    }

    pub fn count(&self, gear: usize) -> u32 {
        gear_key(gear).and_then(|key| self.gear.get(&key).copied()).unwrap_or(0)
    }

    pub fn pick_gear(&self, rng: &mut impl GameRandom) -> Option<usize> {
        let counts: Vec<u32> = (0..GEAR_TYPES).map(|t| self.count(t)).collect();
        let total = counts.iter().fold(0u32, |a, &n| a.wrapping_add(n));
        if total == 0 {
            return None;
        }
        let r = rng.below(total);
        let mut sum = 0u32;
        for (i, &n) in counts.iter().enumerate() {
            sum = sum.wrapping_add(n);
            if (n as i32) > 0 && r <= sum {
                return Some(i);
            }
        }
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PeakDrop {
    pub key: u32,
    pub cost: u32,
    pub event_type: i64,
    pub required: Vec<i64>,
    pub open: bool,
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropRow {
    pub key: u32,
    pub own: u32,
    pub rival: u32,
    pub own_at: i32,
    pub rival_at: i32,
    pub rival_entity: u64,
    pub event_type: i64,
}

impl DropRow {
    pub fn of(d: &PeakDrop) -> Self {
        let mut r = DropRow {
            key: d.key,
            own: u32::MAX,
            rival: u32::MAX,
            own_at: -1,
            rival_at: -1,
            rival_entity: 0,
            event_type: 9,
        };
        if d.rows.is_empty() {
            return r;
        }
        r.event_type = d.event_type;
        let friend = match d.rows.iter().position(|row| row.kind == KIND_OWN) {
            Some(at) => {
                r.own_at = at as i32;
                r.own = d.rows[at].value;
                at.checked_sub(1)
            }
            None => Some(d.rows.len() - 1),
        };
        if let Some(at) = friend {
            r.rival_at = at as i32;
            r.rival = d.rows[at].value;
            r.rival_entity = d.rows[at].entity;
        }
        r
    }
}

pub(super) fn unit(ratio: f32) -> f32 {
    let s = if -ratio >= 0.0 { 0.0 } else { ratio };
    if 1.0 - s >= 0.0 { s } else { 1.0 }
}

pub fn first_tracks_score(max: u32, cost: u32) -> f32 {
    let n = max.wrapping_sub(cost).wrapping_add(1);
    unit(n as f32 / max as f32)
}

pub fn rival(r: &DropRow) -> Option<Candidate> {
    if !matches!(r.event_type, 6 | 2 | 3) || r.rival == 0 || r.rival == u32::MAX {
        return None;
    }
    let friend = r.rival as i32;
    let mut m = friend;
    if r.own_at >= 0 {
        let d = r.rival.wrapping_sub(r.own) as i32;
        let a = d.wrapping_abs();
        let a = if a >= 0 { a } else { 0 };
        m = if friend >= a { a } else { friend };
    }
    let n = r.rival.wrapping_sub(m as u32).wrapping_add(1);
    let score = unit(n as f32 / r.rival as f32);
    let rival = Rival { value: r.rival, at: r.rival_at, own: r.own, entity: r.rival_entity };
    Some(Candidate { rival, ..Candidate::new(kind::RIVAL, score, r.key) })
}

pub fn peak(
    drops: &[PeakDrop],
    src: &Feed<'_>,
    likes: &Likes,
    collector: &mut Collector,
    objects: &mut Objects,
    rng: &mut impl GameRandom,
) {
    let max = drops.iter().fold(0u32, |m, d| m.max(d.cost));
    let open: Vec<&PeakDrop> = drops.iter().filter(|d| d.open).collect();
    let keys: Vec<u32> = open.iter().map(|d| d.key).collect();
    let boards = |key: u32| open.iter().find(|d| d.key == key).map(|d| (d.rows.as_slice(), d.event_type));
    feed::walk(src, &keys, feed::FLAG_EXPLORE, &boards, collector, objects);
    let gear = likes.pick_gear(rng);
    for d in &open {
        if likes.drops.contains(&d.key) {
            // PORT(choice): at the map's cap (0x190 candidates held; each listed post's candidate, kind 10, stays
            // counted for good) the favourite adds nothing; the console's inline factory (0x8246AC0C) then hands the
            // collector's add 0x82513910 the null in r24 (`0x8246AC84` `mr r4,r24`), whose first read
            // (`0x82513920` `lwz r28,0x4(r4)`) faults
            if let Some(c) = objects.make(Candidate::new(kind::FAVORITE, 1.0, d.key)) {
                collector.add(c, objects);
            }
            break;
        }
        if let Some(g) = gear
            && d.required.iter().any(|&r| usize::try_from(r).ok() == Some(g))
            // PORT(choice): at the map's cap (0x190 candidates held) the gear's candidate adds nothing; the console
            // hands the collector's add the factory's null unchecked (0x82479A78 → `0x8246ABBC` `mr r4,r3` →
            // 0x82513910), whose first read (`0x82513920` `lwz r28,0x4(r4)`) faults
            && let Some(c) = objects.make(Candidate { gear: g, ..Candidate::new(kind::GEAR, 0.5, d.key) })
        {
            collector.add(c, objects);
        }
    }
    for d in &open {
        let row = DropRow::of(d);
        if row.own == u32::MAX
            && let Some(c) = objects.make(Candidate::new(kind::FIRST_TRACKS, first_tracks_score(max, d.cost), d.key))
        {
            collector.add(c, objects);
        }
        if let Some(c) = rival(&row).and_then(|c| objects.make(c)) {
            collector.add(c, objects);
        }
    }
}

pub fn explore<'a>(
    peaks: impl IntoIterator<Item = &'a [PeakDrop]>,
    src: &Feed<'_>,
    likes: &Likes,
    collector: &mut Collector,
    objects: &mut Objects,
    rng: &mut impl GameRandom,
) {
    for p in peaks {
        peak(p, src, likes, collector, objects, rng);
    }
}

pub fn listed(
    collector: &Collector,
    objects: &mut Objects,
    count: usize,
    current: u32,
    rng: &mut impl GameRandom,
) -> Vec<Candidate> {
    let mut out = collector.draw(count, rng);
    out.retain(|c| c.drop != current);
    for c in &out {
        objects.hold(c.id);
    }
    out
}
