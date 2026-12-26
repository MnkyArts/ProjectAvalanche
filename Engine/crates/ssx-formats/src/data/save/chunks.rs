use crate::reader::Reader;
use crate::t3db::Database;
use crate::{Error, Result};

fn put(out: &mut Vec<u8>, w: u32) {
    out.extend(w.to_be_bytes());
}

fn pairs(r: &mut Reader) -> Result<Vec<(u32, u32)>> {
    let n = r.u32()? as usize;
    (0..n).map(|_| Ok((r.u32()?, r.u32()?))).collect()
}

fn put_pairs(out: &mut Vec<u8>, v: &[(u32, u32)]) {
    put(out, v.len() as u32);
    for &(k, x) in v {
        put(out, k);
        put(out, x);
    }
}

fn done(r: &Reader, what: &str) -> Result<()> {
    if r.remaining() != 0 {
        return Err(Error::invalid(format!("save: {what} chunk has {} bytes left", r.remaining())));
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatabaseChunk {
    pub stream: Vec<u8>,
}

impl DatabaseChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let n = r.u32()? as usize;
        let stream = r.bytes(n)?.to_vec();
        done(&r, "database")?;
        Ok(DatabaseChunk { stream })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.stream.len() + 4);
        put(&mut out, self.stream.len() as u32);
        out.extend(&self.stream);
        out
    }

    pub fn database(&self) -> Result<Database> {
        Database::parse(&self.stream)
    }

    pub fn from_database(db: &Database) -> Self {
        DatabaseChunk { stream: db.write() }
    }
}

pub const ONLINE_BYTES: usize = 0x410;
pub const ONLINE_AUTH_BYTES: usize = 0x400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineRecord {
    pub auth: Box<[u8; ONLINE_AUTH_BYTES]>,
    pub kind: u32,
    pub unk_404: u32,
    pub pid: u64,
}

impl Default for OnlineRecord {
    fn default() -> Self {
        OnlineRecord { auth: Box::new([0; ONLINE_AUTH_BYTES]), kind: 0, unk_404: 0, pid: 0 }
    }
}

impl OnlineRecord {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let mut auth = Box::new([0u8; ONLINE_AUTH_BYTES]);
        auth.copy_from_slice(r.bytes(ONLINE_AUTH_BYTES)?);
        let (kind, unk_404, pid) = (r.u32()?, r.u32()?, r.u64()?);
        done(&r, "online")?;
        Ok(OnlineRecord { auth, kind, unk_404, pid })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(ONLINE_BYTES);
        out.extend_from_slice(&self.auth[..]);
        put(&mut out, self.kind);
        put(&mut out, self.unk_404);
        out.extend(self.pid.to_be_bytes());
        out
    }

    pub fn holds_login(&self) -> bool {
        self.auth[0] != 0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowChunk {
    pub peaks: Vec<(u32, [u32; 5])>,
    pub ranges: Vec<(u32, [u32; 5])>,
    pub drops: Vec<(u32, u32)>,
    pub chapter_drops: Vec<u32>,
    pub counts: Vec<(u32, u32, u32, u8)>,
    pub bought: Vec<(u32, u8)>,
    pub time: u32,
    pub new_game_state: u32,
    pub focus: [Vec<(u32, u32)>; 3],
    pub current_range: u32,
    pub last_drop: u32,
    pub audio: Vec<u8>,
}

impl FlowChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let modes = |r: &mut Reader| -> Result<Vec<(u32, [u32; 5])>> {
            let n = r.u32()? as usize;
            (0..n).map(|_| Ok((r.u32()?, [r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?]))).collect()
        };
        let peaks = modes(&mut r)?;
        let ranges = modes(&mut r)?;
        let drops = pairs(&mut r)?;
        let n = r.u32()? as usize;
        let chapter_drops = (0..n).map(|_| r.u32()).collect::<Result<_>>()?;
        let n = r.u32()? as usize;
        let counts = (0..n).map(|_| Ok((r.u32()?, r.u32()?, r.u32()?, r.u8()?))).collect::<Result<_>>()?;
        let n = r.u32()? as usize;
        let bought = (0..n).map(|_| Ok((r.u32()?, r.u8()?))).collect::<Result<_>>()?;
        let (time, new_game_state) = (r.u32()?, r.u32()?);
        let focus = [pairs(&mut r)?, pairs(&mut r)?, pairs(&mut r)?];
        let (current_range, last_drop) = (r.u32()?, r.u32()?);
        let audio = r.bytes(r.remaining())?.to_vec();
        Ok(FlowChunk {
            peaks,
            ranges,
            drops,
            chapter_drops,
            counts,
            bought,
            time,
            new_game_state,
            focus,
            current_range,
            last_drop,
            audio,
        })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for map in [&self.peaks, &self.ranges] {
            put(&mut out, map.len() as u32);
            for (k, words) in map {
                put(&mut out, *k);
                words.iter().for_each(|&w| put(&mut out, w));
            }
        }
        put_pairs(&mut out, &self.drops);
        put(&mut out, self.chapter_drops.len() as u32);
        self.chapter_drops.iter().for_each(|&d| put(&mut out, d));
        put(&mut out, self.counts.len() as u32);
        for &(d, c, f, u) in &self.counts {
            put(&mut out, d);
            put(&mut out, c);
            put(&mut out, f);
            out.push(u);
        }
        put(&mut out, self.bought.len() as u32);
        for &(d, b) in &self.bought {
            put(&mut out, d);
            out.push(b);
        }
        put(&mut out, self.time);
        put(&mut out, self.new_game_state);
        self.focus.iter().for_each(|m| put_pairs(&mut out, m));
        put(&mut out, self.current_range);
        put(&mut out, self.last_drop);
        out.extend(&self.audio);
        out
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatRecord {
    pub key: u32,
    pub value: u32,
    pub key_again: u32,
    pub scope: u32,
    pub kind: u32,
    pub initial: u32,
}

pub const MAX_AWARDS: usize = 0x400;
pub const MAX_PERSISTENT_STATS: usize = 5000;
pub const PERSISTENT_SCOPE: u32 = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatsChunk {
    pub awards: Vec<(u32, u32)>,
    pub persistent: Vec<StatRecord>,
}

impl StatsChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let awards = pairs(&mut r)?;
        if awards.len() > MAX_AWARDS {
            return Err(Error::invalid(format!(
                "save: stats chunk has {} awards (at most {MAX_AWARDS})",
                awards.len()
            )));
        }
        let n = r.u32()? as usize;
        if n > MAX_PERSISTENT_STATS {
            return Err(Error::invalid(format!("save: stats chunk has {n} stats (at most {MAX_PERSISTENT_STATS})")));
        }
        let persistent: Vec<StatRecord> = (0..n)
            .map(|_| {
                Ok(StatRecord {
                    key: r.u32()?,
                    value: r.u32()?,
                    key_again: r.u32()?,
                    scope: r.u32()?,
                    kind: r.u32()?,
                    initial: r.u32()?,
                })
            })
            .collect::<Result<_>>()?;
        done(&r, "stats")?;
        if let Some(s) = persistent.iter().find(|s| s.scope != PERSISTENT_SCOPE || s.kind > 1 || s.key_again != s.key) {
            return Err(Error::invalid(format!(
                "save: stats chunk record {:#010x} has key {:#010x}, scope {}, kind {}",
                s.key, s.key_again, s.scope, s.kind
            )));
        }
        Ok(StatsChunk { awards, persistent })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_pairs(&mut out, &self.awards);
        put(&mut out, self.persistent.len() as u32);
        for s in &self.persistent {
            [s.key, s.value, s.key_again, s.scope, s.kind, s.initial].iter().for_each(|&w| put(&mut out, w));
        }
        out
    }
}

pub const BADGE_RING_NODES: usize = 6;
pub const BADGE_RING_HELD: usize = BADGE_RING_NODES - 1;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BadgeChunk {
    pub badges: Vec<u32>,
}

impl BadgeChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let n = r.i32()?;
        let badges = if n > 0 { (0..n).map(|_| r.u32()).collect::<Result<_>>()? } else { Vec::new() };
        done(&r, "badges")?;
        Ok(BadgeChunk { badges })
    }

    pub fn ring(&self) -> Vec<u32> {
        self.badges[self.badges.len().saturating_sub(BADGE_RING_HELD)..].to_vec()
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, self.badges.len() as u32);
        self.badges.iter().for_each(|&b| put(&mut out, b));
        out
    }
}

pub const GEOTAG_SET_LIMIT: usize = 1000;

pub const GEOTAG_SLOTS: usize = 2000;

const _: () = assert!(
    GEOTAG_SET_LIMIT <= GEOTAG_SLOTS / 2,
    "a geotag set past chunk 5's 1000 slots needs a store for the keys past them (GEOTAG_SET_LIMIT's doc)"
);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeotagChunk {
    pub slots: Vec<u64>,
}

impl Default for GeotagChunk {
    fn default() -> Self {
        GeotagChunk { slots: vec![0; GEOTAG_SLOTS] }
    }
}

impl GeotagChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let n = r.u32()? as usize;
        if n != GEOTAG_SLOTS * 8 {
            return Err(Error::invalid(format!("save: geotag chunk of {n} bytes, the game writes 16000")));
        }
        let slots = (0..GEOTAG_SLOTS).map(|_| r.u64()).collect::<Result<_>>()?;
        done(&r, "geotag")?;
        Ok(GeotagChunk { slots })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.slots.len() * 8);
        put(&mut out, (self.slots.len() * 8) as u32);
        self.slots.iter().for_each(|s| out.extend(s.to_be_bytes()));
        out
    }

    pub fn sets(&self) -> (Vec<u64>, Vec<u64>) {
        let half = |r: std::ops::Range<usize>| self.slots[r].iter().copied().filter(|&k| k != 0).collect();
        (half(0..GEOTAG_SLOTS / 2), half(GEOTAG_SLOTS / 2..GEOTAG_SLOTS))
    }

    pub fn from_sets(collected: &[u64], online: &[u64]) -> Self {
        let mut c = GeotagChunk::default();
        for (half, keys) in [(0, collected), (GEOTAG_SLOTS / 2, online)] {
            let set: std::collections::BTreeSet<u64> = keys.iter().copied().filter(|&k| k != 0).collect();
            for (i, k) in set.into_iter().take(GEOTAG_SET_LIMIT).enumerate() {
                c.slots[half + i] = k;
            }
        }
        c
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecommendChunk {
    pub online_time: u32,
    pub liked_drops: Vec<u32>,
    pub gear_likes: Vec<(u32, u32)>,
    pub unk_skipped: u32,
}

impl RecommendChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let online_time = r.u32()?;
        let n = r.i32()?;
        let liked_drops = if n > 0 { (0..n).map(|_| r.u32()).collect::<Result<_>>()? } else { Vec::new() };
        let gear_likes = pairs(&mut r)?;
        let unk_skipped = r.u32()?;
        done(&r, "recommend")?;
        Ok(RecommendChunk { online_time, liked_drops, gear_likes, unk_skipped })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, self.online_time);
        put(&mut out, self.liked_drops.len() as u32);
        self.liked_drops.iter().for_each(|&w| put(&mut out, w));
        put_pairs(&mut out, &self.gear_likes);
        put(&mut out, self.unk_skipped);
        out
    }
}

pub const TUNING_BYTES: usize = 0x25800;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TuningChunk {
    pub version: u32,
    pub buffer: Vec<u8>,
}

impl Default for TuningChunk {
    fn default() -> Self {
        TuningChunk { version: 0, buffer: vec![0; TUNING_BYTES] }
    }
}

impl TuningChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let version = r.u32()?;
        let buffer = r.bytes(TUNING_BYTES)?.to_vec();
        done(&r, "tuning")?;
        Ok(TuningChunk { version, buffer })
    }

    pub fn mounted(&self) -> bool {
        self.version != 0
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.buffer.len());
        put(&mut out, self.version);
        out.extend(&self.buffer);
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ActivityChunk {
    pub hidden_friends: Vec<u64>,
    pub while_out: [u32; 3],
}

impl ActivityChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let n = r.i32()?;
        let hidden_friends = if n > 0 { (0..n).map(|_| r.u64()).collect::<Result<_>>()? } else { Vec::new() };
        let while_out = [r.u32()?, r.u32()?, r.u32()?];
        done(&r, "activity")?;
        Ok(ActivityChunk { hidden_friends, while_out })
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put(&mut out, self.hidden_friends.len() as u32);
        self.hidden_friends.iter().for_each(|i| out.extend(i.to_be_bytes()));
        self.while_out.iter().for_each(|&w| put(&mut out, w));
        out
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrontEndChunk {
    pub controller_scheme: u32,
    pub low_survive_never_show: u8,
    pub restart_never_show: u8,
}

impl FrontEndChunk {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::be(data);
        let c =
            FrontEndChunk { controller_scheme: r.u32()?, low_survive_never_show: r.u8()?, restart_never_show: r.u8()? };
        done(&r, "front end")?;
        Ok(c)
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = self.controller_scheme.to_be_bytes().to_vec();
        out.push(self.low_survive_never_show);
        out.push(self.restart_never_show);
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeySetChunk {
    pub keys: Vec<u32>,
}

impl KeySetChunk {
    pub fn parse(data: &[u8], after: &[u8]) -> Result<Self> {
        let mut padded = data.to_vec();
        padded.extend((0..3).map(|i| after.get(i).copied().unwrap_or(0)));
        let mut r = Reader::be(&padded);
        let n = r.u32()? as usize;
        if data.len() != 4 * n + 1 {
            return Err(Error::invalid(format!("save: key set of {n} keys in {} bytes", data.len())));
        }
        let keys = (0..n).map(|_| r.u32()).collect::<Result<_>>()?;
        Ok(KeySetChunk { keys })
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + 4 * self.keys.len());
        put(&mut out, self.keys.len() as u32);
        self.keys.iter().for_each(|&k| put(&mut out, k));
        out
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = self.bytes();
        out.truncate(4 * self.keys.len() + 1);
        out
    }

    pub fn spill(&self) -> [u8; 3] {
        let b = self.bytes();
        [b[b.len() - 3], b[b.len() - 2], b[b.len() - 1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stats_chunk_past_what_the_console_writes_is_refused() {
        let rec = |key: u32| StatRecord { key, value: 1, key_again: key, scope: 2, kind: 0, initial: 0 };
        let full = StatsChunk {
            awards: (0..MAX_AWARDS as u32).map(|k| (k, 1 << 24)).collect(),
            persistent: (0..MAX_PERSISTENT_STATS as u32).map(rec).collect(),
        };
        assert_eq!(StatsChunk::parse(&full.write()).unwrap(), full);
        let float = StatsChunk { awards: vec![], persistent: vec![StatRecord { kind: 1, ..rec(9) }] };
        assert!(StatsChunk::parse(&float.write()).is_ok());
        let mut over = full.clone();
        over.awards.push((MAX_AWARDS as u32, 1 << 24));
        assert!(StatsChunk::parse(&over.write()).is_err(), "0x401 awards");
        let mut over = full.clone();
        over.persistent.push(rec(MAX_PERSISTENT_STATS as u32));
        assert!(StatsChunk::parse(&over.write()).is_err(), "5 001 stats");
        for bad in
            [StatRecord { scope: 0, ..rec(1) }, StatRecord { kind: 2, ..rec(1) }, StatRecord { key_again: 2, ..rec(1) }]
        {
            let one = StatsChunk { awards: vec![], persistent: vec![bad] };
            assert!(StatsChunk::parse(&one.write()).is_err(), "{bad:?}");
        }
        let mut huge = Vec::new();
        put(&mut huge, 0);
        put(&mut huge, u32::MAX);
        assert!(StatsChunk::parse(&huge).is_err());
    }

    #[test]
    fn chunks_round_trip() {
        let flow = FlowChunk {
            peaks: vec![(7, [7, 1, 0, 0, 1])],
            ranges: vec![(9, [0, 0, 2, 0, 0])],
            drops: vec![(1, 2), (5, 1)],
            chapter_drops: vec![1, 5],
            counts: vec![(1, 3, 1, 0)],
            bought: vec![(77, 1)],
            time: 1234,
            new_game_state: 22,
            focus: [vec![(9, 7)], vec![(7, 1)], vec![]],
            current_range: 9,
            last_drop: 1,
            audio: vec![1, 2, 3],
        };
        assert_eq!(FlowChunk::parse(&flow.write()).unwrap(), flow);
        assert_eq!(flow.write().len(), 4 + 24 + 4 + 24 + 4 + 16 + 4 + 8 + 4 + 13 + 4 + 5 + 8 + 12 + 12 + 4 + 8 + 3);
        let stats = StatsChunk {
            awards: vec![(1, 1 << 24)],
            persistent: vec![StatRecord { key: 5, value: 3, key_again: 5, scope: 2, kind: 0, initial: 0 }],
        };
        assert_eq!(StatsChunk::parse(&stats.write()).unwrap(), stats);
        let geo = GeotagChunk::from_sets(&[3, 9], &[4]);
        assert_eq!(GeotagChunk::parse(&geo.write()).unwrap().sets(), (vec![3, 9], vec![4]));
        assert_eq!(geo.write().len(), 16004);
        let rec = RecommendChunk { online_time: 5, liked_drops: vec![1, 2], gear_likes: vec![(3, 4)], unk_skipped: 0 };
        assert_eq!(RecommendChunk::parse(&rec.write()).unwrap(), rec);
        let act = ActivityChunk { hidden_friends: vec![1 << 40], while_out: [1, 2, 3] };
        assert_eq!(ActivityChunk::parse(&act.write()).unwrap(), act);
        let negative = [0xFFFF_FFFFu32, 4, 5, 6].iter().flat_map(|w| w.to_be_bytes()).collect::<Vec<u8>>();
        let none = ActivityChunk { hidden_friends: vec![], while_out: [4, 5, 6] };
        assert_eq!(ActivityChunk::parse(&negative).unwrap(), none);
        let mut past = negative.clone();
        past[..4].copy_from_slice(&0x7FFF_FFFFu32.to_be_bytes());
        assert!(ActivityChunk::parse(&past).is_err());
        let fe = FrontEndChunk { controller_scheme: 1, low_survive_never_show: 1, restart_never_show: 0 };
        assert_eq!(FrontEndChunk::parse(&fe.write()).unwrap(), fe);
        assert_eq!(BadgeChunk::parse(&BadgeChunk { badges: vec![8] }.write()).unwrap().badges, vec![8]);
        assert_eq!(TuningChunk::parse(&TuningChunk::default().write()).unwrap(), TuningChunk::default());
        let online = OnlineRecord::default();
        assert_eq!(online.write().len(), ONLINE_BYTES);
        assert_eq!(OnlineRecord::parse(&online.write()).unwrap(), online);
    }

    fn words(w: &[u32]) -> Vec<u8> {
        w.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    #[test]
    fn the_online_record_has_its_fields_at_their_offsets() {
        let mut auth = Box::new([0u8; ONLINE_AUTH_BYTES]);
        auth[..4].copy_from_slice(b"PCTK");
        let rec = OnlineRecord { auth, kind: 2, unk_404: 0x1122_3344, pid: 0x0102_0304_0506_0708 };
        let bytes = rec.write();
        assert_eq!(&bytes[..4], b"PCTK");
        assert_eq!(&bytes[0x400..0x410], &[0, 0, 0, 2, 0x11, 0x22, 0x33, 0x44, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(OnlineRecord::parse(&bytes).unwrap(), rec);
        assert!(rec.holds_login() && !OnlineRecord::default().holds_login());
        assert!(OnlineRecord::parse(&bytes[..0x40F]).is_err());
        let mut long = bytes.clone();
        long.push(0);
        assert!(OnlineRecord::parse(&long).is_err());
    }

    #[test]
    fn the_badge_ring_keeps_the_last_five_of_a_longer_file() {
        let negative = BadgeChunk::parse(&words(&[0x8000_0000])).unwrap();
        assert_eq!(negative.badges, Vec::<u32>::new());
        assert!(BadgeChunk::parse(&words(&[0x7FFF_FFFF])).is_err());
        let seven = BadgeChunk::parse(&words(&[7, 1, 2, 3, 4, 5, 6, 7])).unwrap();
        assert_eq!(seven.badges.len(), 7);
        assert_eq!(seven.ring(), vec![3, 4, 5, 6, 7]);
        let three = BadgeChunk { badges: vec![9, 8, 7] };
        assert_eq!(three.ring(), vec![9, 8, 7]);
    }

    #[test]
    fn the_geotag_halves_are_sorted_and_hold_at_most_a_thousand() {
        let geo = GeotagChunk::from_sets(&[9, 0, 3, 9, u64::MAX], &[7, 1 << 63, 2]);
        assert_eq!(geo.sets(), (vec![3, 9, u64::MAX], vec![2, 7, 1 << 63]));
        assert_eq!((geo.slots[3], geo.slots[999], geo.slots[1003]), (0, 0, 0));
        let many: Vec<u64> = (1..=1500).rev().collect();
        let (disc, online) = GeotagChunk::from_sets(&many, &many).sets();
        assert_eq!((disc.len(), online.len()), (1000, 1000));
        assert_eq!((disc[0], disc[999], online[999]), (1, 1000, 1000));
        let mut bad = geo.write();
        bad[..4].copy_from_slice(&15_992u32.to_be_bytes());
        assert!(GeotagChunk::parse(&bad).is_err());
    }

    #[test]
    fn the_recommend_ring_count_is_signed() {
        let negative = RecommendChunk::parse(&words(&[100, 0xFFFF_FFFF, 1, 5, 6, 0])).unwrap();
        let expect = RecommendChunk { online_time: 100, liked_drops: vec![], gear_likes: vec![(5, 6)], unk_skipped: 0 };
        assert_eq!(negative, expect);
        assert!(RecommendChunk::parse(&words(&[100, 0, 0xFFFF_FFFF, 0])).is_err());
        assert_eq!(RecommendChunk::default().write().len(), 16);
    }

    #[test]
    fn the_tuning_cache_is_mounted_by_its_version() {
        let mut t = TuningChunk::default();
        t.buffer[0] = b'E';
        assert!(!t.mounted());
        t.version = 4;
        assert!(t.mounted());
        assert_eq!(t.write().len(), 4 + TUNING_BYTES);
    }

    #[test]
    fn the_key_sets_last_key_spills_three_bytes_past_the_chunk() {
        assert_eq!(KeySetChunk::default().write(), vec![0]);
        assert_eq!(KeySetChunk::default().spill(), [0; 3]);
        assert_eq!(KeySetChunk::parse(&[0], &[]).unwrap().keys, Vec::<u32>::new());
        let k = KeySetChunk { keys: vec![0x1122_3344, 0x5566_7788] };
        let bytes = k.write();
        assert_eq!(bytes.len(), 9);
        assert_eq!(k.spill(), [0x66, 0x77, 0x88]);
        assert_eq!(KeySetChunk::parse(&bytes, &k.spill()).unwrap(), k);
        assert_eq!(KeySetChunk::parse(&bytes, &[]).unwrap().keys, vec![0x1122_3344, 0x5500_0000]);
    }
}
