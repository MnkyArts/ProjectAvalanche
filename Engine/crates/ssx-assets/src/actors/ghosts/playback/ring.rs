use std::cmp::Ordering;

use ssx_formats::vmx;

use super::super::GhostPose;

pub const RING_ENTRIES: usize = 450;

pub trait RingItem: Copy {
    fn time(&self) -> f32;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingEntry {
    pub time: f32,
    pub stream: usize,
    pub sample: usize,
}

impl RingItem for RingEntry {
    fn time(&self) -> f32 {
        self.time
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseEntry {
    pub time: f32,
    pub pose: GhostPose,
}

impl RingItem for PoseEntry {
    fn time(&self) -> f32 {
        self.time
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingRead<E = RingEntry> {
    pub prev: E,
    pub next: E,
    pub index: usize,
    pub u: f32,
    pub at_end: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GhostRing<E = RingEntry> {
    entries: Vec<Option<E>>,
    head: usize,
    tail: usize,
    pub time: f32,
}

impl<E: RingItem> Default for GhostRing<E> {
    fn default() -> Self {
        Self { entries: vec![None; RING_ENTRIES], head: 0, tail: 0, time: 0.0 }
    }
}

impl<E: RingItem> GhostRing<E> {
    pub fn len(&self) -> usize {
        (self.head + RING_ENTRIES - self.tail) % RING_ENTRIES
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, k: usize) -> Option<E> {
        if k >= self.len() {
            return None;
        }
        self.entries[(self.tail + k) % RING_ENTRIES]
    }

    pub fn iter(&self) -> impl Iterator<Item = E> + '_ {
        (0..self.len()).filter_map(|k| self.get(k))
    }

    pub fn push(&mut self, entry: E) -> bool {
        if self.head == 0 && self.tail == 0 {
            self.time = entry.time();
        } else {
            let newest = self.entries[(self.head + RING_ENTRIES - 1) % RING_ENTRIES];
            if !newest.is_some_and(|n| entry.time() > n.time()) {
                return false;
            }
        }
        self.entries[self.head] = Some(entry);
        self.head = (self.head + 1) % RING_ENTRIES;
        if self.head == self.tail {
            self.tail = (self.tail + 1) % RING_ENTRIES;
        }
        true
    }

    pub fn clear(&mut self) {
        (self.head, self.tail) = (0, 0);
    }

    pub fn read(&self) -> Option<RingRead<E>> {
        self.read_at(self.time)
    }

    pub fn read_at(&self, t: f32) -> Option<RingRead<E>> {
        let n = self.len();
        if n < 2 {
            return None;
        }
        let found = (1..n).find(|&k| self.get(k).is_some_and(|e| e.time().partial_cmp(&t) != Some(Ordering::Less)));
        let (k, at_end) = match found {
            Some(k) => (k, false),
            None => (n - 1, true),
        };
        let (prev, next) = (self.get(k - 1)?, self.get(k)?);
        let span = vmx::sub(next.time(), prev.time());
        let u = if vmx::eq(span, 0.0) { 0.0 } else { vmx::mul(vmx::recip(span), vmx::sub(t, prev.time())) };
        Some(RingRead { prev, next, index: k, u, at_end })
    }
}

impl GhostRing<PoseEntry> {
    pub fn pose_at(&self, t: f32) -> Option<GhostPose> {
        let r = self.read_at(t)?;
        Some(super::ring_pose(&r.prev.pose, r.prev.time, &r.next.pose, r.next.time, r.u))
    }
}
