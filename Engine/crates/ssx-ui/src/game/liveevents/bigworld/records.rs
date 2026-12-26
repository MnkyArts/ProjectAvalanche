use std::net::SocketAddrV4;

use ssx_assets::ghosts::playback::{Held, Receipt, WINDOW_ENTRIES, Window, pick};
use ssx_ridernet_proto::bigworld::Bigd;
use ssx_ridernet_proto::bigworld::packet::{GMPY_BYTES, POSI_BYTES};

pub const CAPACITY: usize = 30;
pub const SILENT_MS: i32 = 1500;

pub const FLAG_STREAMED: u64 = 0x01;
pub const FLAG_KEPT: u64 = 0x02;
pub const FLAG_REFUSED: u64 = 0x08;
pub const FLAG_GONE: u64 = 0x10;
pub const FLAG_FED: u64 = 0x20;
pub const FLAG_GMPY_HELD: u64 = 0x40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Posi,
    Gmpy,
}

impl Tag {
    pub const fn of(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::Posi),
            1 => Some(Self::Gmpy),
            _ => None,
        }
    }

    pub const fn size(self) -> usize {
        match self {
            Self::Posi => POSI_BYTES,
            Self::Gmpy => GMPY_BYTES,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Store {
    pub tag: Tag,
    window: Window,
    payloads: Vec<(usize, Vec<u8>)>,
    next: usize,
}

impl Store {
    fn new(tag: Tag) -> Self {
        Self { tag, window: Window::default(), payloads: Vec::with_capacity(WINDOW_ENTRIES), next: 0 }
    }

    pub fn samples(&self) -> impl Iterator<Item = (f32, &[u8])> + '_ {
        self.window.held().filter_map(|h| {
            let bytes = self.payloads.iter().find(|(id, _)| *id == h.sample)?;
            Some((h.time, bytes.1.as_slice()))
        })
    }

    pub fn count(&self) -> usize {
        self.window.count()
    }

    fn clear(&mut self) {
        self.window.clear();
        self.payloads.clear();
    }

    fn receive(&mut self, time: f32, payload: &[u8]) -> Receipt {
        let id = self.next;
        let receipt = self.window.receive(time, Held { time, stream: self.tag as usize, sample: id });
        if receipt == Receipt::Accepted {
            self.next = self.next.wrapping_add(1);
            self.payloads.push((id, payload.to_vec()));
            let window = &self.window;
            self.payloads.retain(|(k, _)| window.held().any(|h| h.sample == *k));
        }
        receipt
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub key: u32,
    pub sender: u32,
    pub user: u64,
    pub word: u32,
    pub name: Vec<u8>,
    pub name_flags: u8,
    pub flags: u64,
    pub position: [f32; 3],
    pub last: u32,
    pub mask: u32,
    pub source: Option<SocketAddrV4>,
    pub stores: Vec<Store>,
}

impl Record {
    pub fn store(&self, tag: Tag) -> Option<&Store> {
        self.stores.iter().find(|s| s.tag == tag)
    }

    fn store_mut(&mut self, tag: Tag) -> Option<&mut Store> {
        self.stores.iter_mut().find(|s| s.tag == tag)
    }

    fn reset_gmpy(&mut self) {
        self.flags &= !FLAG_FED;
        if let Some(s) = self.store_mut(Tag::Gmpy) {
            s.clear();
        }
        self.flags &= !FLAG_GMPY_HELD;
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Taken {
    pub key: u32,
    pub tag: Tag,
    pub time: f32,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Stream(u32),
    Refuse(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owner {
    records: Vec<Record>,
    map: Vec<(u32, u32)>,
    counter: u32,
    others: usize,
    gmpy_resets: Vec<u32>,
}

impl Default for Owner {
    fn default() -> Self {
        Self {
            records: Vec::with_capacity(CAPACITY),
            map: Vec::with_capacity(CAPACITY),
            counter: 0,
            others: 0,
            gmpy_resets: Vec::new(),
        }
    }
}

impl Owner {
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    pub fn record(&self, key: u32) -> Option<&Record> {
        self.find(key).map(|i| &self.records[i])
    }

    pub fn key_of(&self, sender: u32) -> Option<u32> {
        self.map.binary_search_by_key(&sender, |&(s, _)| s).ok().map(|i| self.map[i].1)
    }

    pub fn set_others(&mut self, others: usize) {
        self.others = others;
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.map.clear();
        self.gmpy_resets.clear();
    }

    fn find(&self, key: u32) -> Option<usize> {
        self.records.binary_search_by_key(&key, |r| r.key).ok()
    }

    pub fn add(&mut self, sender: u32, bigd: &Bigd, now: u32) -> bool {
        if !bigd.passes() {
            return false;
        }
        self.counter = self.counter.wrapping_add(1);
        let key = self.counter;
        self.post(key, Tag::Gmpy, sender, bigd, now);
        self.post(key, Tag::Posi, sender, bigd, now);
        if let Some(i) = self.find(key) {
            let r = &mut self.records[i];
            r.name = bigd.name().to_vec();
            r.name_flags = bigd.flags();
        }
        true
    }

    fn post(&mut self, key: u32, tag: Tag, sender: u32, bigd: &Bigd, now: u32) {
        let i = match self.records.binary_search_by_key(&key, |r| r.key) {
            Ok(i) => i,
            Err(at) => {
                if self.records.len() + self.others >= CAPACITY {
                    return;
                }
                match self.map.binary_search_by_key(&sender, |&(s, _)| s) {
                    Ok(m) => self.map[m].1 = key,
                    Err(m) => self.map.insert(m, (sender, key)),
                }
                let record = Record {
                    key,
                    sender,
                    user: bigd.user(),
                    word: bigd.word(),
                    name: Vec::new(),
                    name_flags: 0,
                    flags: FLAG_STREAMED,
                    position: [0.0; 3],
                    last: now,
                    mask: 1,
                    source: None,
                    stores: Vec::with_capacity(2),
                };
                self.records.insert(at, record);
                at
            }
        };
        self.records[i].stores.push(Store::new(tag));
    }
}

impl Owner {
    pub fn receive(
        &mut self,
        sender: u32,
        index: usize,
        payload: &[u8],
        time: f32,
        source: SocketAddrV4,
        now: u32,
    ) -> Option<Taken> {
        let key = self.key_of(sender)?;
        let i = self.find(key)?;
        let record = &mut self.records[i];
        record.source = Some(source);
        let bit = u32::try_from(index).ok().and_then(|n| 1u32.checked_shl(n)).unwrap_or(0);
        if record.mask & bit == 0 {
            return None;
        }
        Self::store(record, Tag::of(index)?, payload, time, now)
    }

    fn store(record: &mut Record, tag: Tag, payload: &[u8], time: f32, now: u32) -> Option<Taken> {
        let s = record.store_mut(tag)?;
        // PORT(choice): a record whose length is not its kind's (12 for `POSI`, 0xF0 for `GMPY`) is dropped. The console
        // copied any length into the sample (0x8287D748 at 0x825396D4) and the `GMPY` handler into its 0x100-byte ring
        // entry (0x82C650F4), so a short `POSI` was read with the entry's earlier bytes and a long one ran past the entry;
        // the game's own sender writes exactly these lengths (0x824BE554, 0x82AC5BA0).
        if payload.len() != tag.size() {
            return None;
        }
        let receipt = s.receive(time, payload);
        let count = s.count();
        let mut taken = None;
        if receipt == Receipt::Accepted {
            if count > 1 {
                record.flags |= FLAG_FED;
            }
            record.last = now;
            taken = Some(Taken { key: record.key, tag, time, payload: payload.to_vec() });
        }
        if tag == Tag::Gmpy {
            if count > 1 {
                record.flags |= FLAG_GMPY_HELD;
            } else {
                record.flags &= !FLAG_GMPY_HELD;
            }
        }
        taken
    }

    pub fn update(
        &mut self,
        query: f32,
        now: u32,
        refuse: bool,
        wanted: &dyn Fn(u64) -> bool,
        asks: &mut Vec<Ask>,
    ) -> Vec<u32> {
        let mut gone = Vec::new();
        let mut silent = Vec::new();
        for r in &mut self.records {
            if r.flags & FLAG_GONE != 0 && r.flags & FLAG_KEPT == 0 {
                gone.push(r.key);
                continue;
            }
            if r.flags & FLAG_STREAMED != 0 && (now.wrapping_sub(r.last) as i32) > SILENT_MS {
                silent.push(r.key);
                continue;
            }
            let Some(posi) = r.stores.iter().find(|s| s.tag == Tag::Posi) else { continue };
            let mut times = [0.0f32; WINDOW_ENTRIES];
            let mut points = [[0.0f32; 3]; WINDOW_ENTRIES];
            let mut n = 0;
            for (time, payload) in posi.samples() {
                times[n] = time;
                points[n] = floats(payload);
                n += 1;
            }
            if let Some(p) = pick(&times[..n], query).and_then(|p| p.position(&points[..n])) {
                r.position = p;
            }
        }
        for key in silent {
            self.silent(key, refuse, wanted, asks);
        }
        self.records.retain(|r| !gone.contains(&r.key));
        gone
    }

    fn silent(&mut self, key: u32, refuse: bool, wanted: &dyn Fn(u64) -> bool, asks: &mut Vec<Ask>) {
        let Some(m) = self.map.iter().position(|&(_, k)| k == key) else { return };
        let sender = self.map[m].0;
        let Some(i) = self.find(key) else { return };
        let r = &mut self.records[i];
        let wants = r.flags & FLAG_STREAMED != 0 && wanted(r.user);
        if !wants || refuse {
            r.flags |= FLAG_REFUSED | FLAG_GONE;
            asks.push(Ask::Refuse(sender));
            self.map.remove(m);
            return;
        }
        r.reset_gmpy();
        if !self.gmpy_resets.contains(&key) {
            self.gmpy_resets.push(key);
        }
        if r.mask > 1 {
            asks.push(Ask::Stream(sender));
            r.mask = 1;
        }
    }

    pub fn set_mask(&mut self, key: u32, mask: u32) -> Option<StreamPair> {
        let i = self.find(key)?;
        let r = &mut self.records[i];
        r.mask = mask;
        Some(StreamPair { player: r.sender, mask })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamPair {
    pub player: u32,
    pub mask: u32,
}

fn floats(payload: &[u8]) -> [f32; 3] {
    let word = |i: usize| payload.get(4 * i..4 * i + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).unwrap_or_default();
    std::array::from_fn(|i| f32::from_be_bytes(word(i)))
}

pub fn posi_payload(p: [f32; 3]) -> [u8; POSI_BYTES] {
    let mut b = [0u8; POSI_BYTES];
    for (chunk, v) in b.as_chunks_mut::<4>().0.iter_mut().zip(p) {
        *chunk = v.to_be_bytes();
    }
    b
}

pub fn pose_block(payload: &[u8]) -> Option<ssx_formats::ghost::PoseBlock> {
    if payload.len() != GMPY_BYTES {
        return None;
    }
    ssx_formats::ghost::PoseBlock::parse(payload).ok()
}

impl Owner {
    pub fn take_gmpy_resets(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.gmpy_resets)
    }

    pub fn reset_gmpy_of(&mut self, key: u32) {
        let Some(i) = self.find(key) else { return };
        self.records[i].reset_gmpy();
        if !self.gmpy_resets.contains(&key) {
            self.gmpy_resets.push(key);
        }
    }

    pub fn far_silent(&mut self, key: u32, wanted: &dyn Fn(u64) -> bool, asks: &mut Vec<Ask>) {
        self.silent(key, false, wanted, asks);
    }

    pub fn set_spawner_flags(&mut self, key: u32, bits: u64, mask: u64) {
        if let Some(i) = self.find(key) {
            let r = &mut self.records[i];
            r.flags = (r.flags & !mask) | (bits & mask);
        }
    }
}

impl Owner {
    pub fn refuse(&mut self, key: u32, asks: &mut Vec<Ask>) {
        self.silent(key, true, &|_| false, asks);
    }
}
