mod curve;
mod ring;
mod window;

pub use curve::trajectory_point;
pub use ring::{GhostRing, PoseEntry, RING_ENTRIES, RingEntry, RingItem, RingRead};
pub use window::{Held, NEAR_MATCH, PAYLOAD_SIZE, Receipt, WINDOW_ENTRIES, Window};

use ssx_formats::vmx;

use super::{GhostPose, GhostReplay, Track, lerp3, velocity_of};

pub fn ring_pose(a: &GhostPose, ta: f32, b: &GhostPose, tb: f32, u: f32) -> GhostPose {
    let clamped = vmx::min(1.0, vmx::max(0.0, u));
    let (mut pose, speed) = GhostPose::blend_with_speed(a, b, clamped);
    let [x, y, z, w] = trajectory_point(a, ta, b, tb, u);
    pose.trajectory_position = [x, y, z];
    pose.velocity_code = w.to_bits();
    pose.velocity = velocity_of(pose.velocity_code, speed);
    pose
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Posi = 0,
    Gmpy = 1,
    Scor = 2,
}

pub const STREAMS: [Stream; 3] = [Stream::Posi, Stream::Gmpy, Stream::Scor];

impl GhostReplay {
    pub fn times(&self, s: Stream) -> &[f32] {
        match s {
            Stream::Posi => &self.posi.times,
            Stream::Gmpy => &self.gmpy.times,
            Stream::Scor => &self.scor.times,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feed {
    Idle,
    Fed,
    Ended,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GhostPlayback {
    pub clock: f32,
    base: f32,
    offset: f32,
    playing: bool,
    index: [usize; 3],
    windows: [Window; 3],
    fed: bool,
    gmpy_held: bool,
    player_clock: f32,
    position: Option<[f32; 3]>,
    active: bool,
    ring: GhostRing,
    points: f32,
}

impl GhostPlayback {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn running(replay: &GhostReplay) -> Self {
        let mut p = Self::new();
        p.activate(replay);
        p.start();
        p
    }

    pub fn start(&mut self) {
        if self.playing {
            return;
        }
        for s in STREAMS {
            self.clear_channel(s);
            self.index[s as usize] = 0;
        }
        self.playing = true;
        (self.base, self.clock) = (-self.offset, -self.offset);
    }

    fn clear_channel(&mut self, s: Stream) {
        self.fed = false;
        self.windows[s as usize].clear();
        if s == Stream::Gmpy {
            if self.active {
                self.ring.clear();
            }
            self.gmpy_held = false;
        }
    }

    pub fn advance(&mut self, replay: &GhostReplay, speed: f32, dt: f32) -> Feed {
        let clock = if self.playing { speed.mul_add(dt, self.clock) } else { self.clock };
        self.update_at(replay, clock)
    }

    pub fn update_at(&mut self, replay: &GhostReplay, clock: f32) -> Feed {
        let feed = if self.playing { self.feed(replay, clock) } else { Feed::Idle };
        self.read_position(replay);
        if self.active {
            self.ring.time = self.player_clock;
        }
        feed
    }
}

impl GhostPlayback {
    fn feed(&mut self, replay: &GhostReplay, clock: f32) -> Feed {
        self.clock = clock;
        self.player_clock = clock;
        let target = clock - self.base;
        let mut ended = false;
        for s in STREAMS {
            let times = replay.times(s);
            let limit = times.len();
            let mut i = self.index[s as usize];
            while i < limit && target > times[i] {
                i += 1;
            }
            if i >= limit {
                ended = true;
                continue;
            }
            if i == 0 {
                self.receive(replay, s, 0);
            } else {
                self.receive(replay, s, i - 1);
                self.receive(replay, s, i);
                self.index[s as usize] = i - 1;
                if i + 1 < limit {
                    self.receive(replay, s, i + 1);
                }
            }
        }
        if ended {
            self.playing = false;
            return Feed::Ended;
        }
        Feed::Fed
    }

    fn receive(&mut self, replay: &GhostReplay, s: Stream, k: usize) {
        let Some(&t) = replay.times(s).get(k) else { return };
        let time = self.base + t;
        let window = &mut self.windows[s as usize];
        let receipt = window.receive(time, Held { time, stream: s as usize, sample: k });
        let count = window.count();
        if receipt == Receipt::Accepted {
            self.fed |= count > 1;
            self.handle(replay, s, time, k);
        }
        if s == Stream::Gmpy {
            self.gmpy_held = count > 1;
        }
    }

    fn handle(&mut self, replay: &GhostReplay, s: Stream, time: f32, k: usize) {
        if !self.active {
            return;
        }
        match s {
            Stream::Gmpy => {
                self.ring.push(RingEntry { time, stream: s as usize, sample: k });
            }
            Stream::Scor => {
                if let Some(&p) = replay.scor.samples.get(k) {
                    self.points = p;
                }
            }
            Stream::Posi => {}
        }
    }

    fn read_position(&mut self, replay: &GhostReplay) {
        let window = &self.windows[Stream::Posi as usize];
        let mut times = [0.0; WINDOW_ENTRIES];
        let mut samples = [[0.0; 3]; WINDOW_ENTRIES];
        let mut n = 0;
        for (k, h) in window.held().enumerate() {
            let Some(&p) = replay.posi.samples.get(h.sample) else { return };
            (times[k], samples[k], n) = (h.time, p, k + 1);
        }
        if let Some(p) = pick(&times[..n], self.player_clock).and_then(|p| p.position(&samples[..n])) {
            self.position = Some(p);
        }
    }
}

impl GhostPlayback {
    pub fn activate(&mut self, replay: &GhostReplay) {
        self.active = true;
        self.points = 0.0;
        for s in STREAMS {
            let held: Vec<Held> = self.windows[s as usize].held().collect();
            for h in held {
                self.handle(replay, s, h.time, h.sample);
            }
        }
    }

    pub fn deactivate(&mut self) {
        self.active = false;
    }

    pub fn pose(&self, replay: &GhostReplay) -> Option<GhostPose> {
        self.blend(replay, self.ring.read()?)
    }

    pub fn blended_pose(&self, replay: &GhostReplay) -> Option<GhostPose> {
        let r = self.ring.read()?;
        let (a, b) = (replay.gmpy.samples.get(r.prev.sample)?, replay.gmpy.samples.get(r.next.sample)?);
        Some(GhostPose::blend(a, b, vmx::min(1.0, vmx::max(0.0, r.u))))
    }

    pub fn pose_at(&self, replay: &GhostReplay, t: f32) -> Option<GhostPose> {
        self.blend(replay, self.ring.read_at(t)?)
    }

    fn blend(&self, replay: &GhostReplay, r: RingRead) -> Option<GhostPose> {
        let (a, b) = (replay.gmpy.samples.get(r.prev.sample)?, replay.gmpy.samples.get(r.next.sample)?);
        Some(ring_pose(a, r.prev.time, b, r.next.time, r.u))
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn fed(&self) -> bool {
        self.fed
    }

    pub fn gmpy_held(&self) -> bool {
        self.gmpy_held
    }

    pub fn position(&self) -> Option<[f32; 3]> {
        self.position
    }

    pub fn player_clock(&self) -> f32 {
        self.player_clock
    }

    pub fn points(&self) -> f32 {
        self.points
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn ring(&self) -> &GhostRing {
        &self.ring
    }

    pub fn window(&self, s: Stream) -> &Window {
        &self.windows[s as usize]
    }
}

pub fn pick(times: &[f32], clock: f32) -> Option<Pick> {
    let last = times.len().checked_sub(1)?;
    Some(match times.iter().position(|t| t.partial_cmp(&clock) != Some(std::cmp::Ordering::Less)) {
        None => Pick::At(last),
        Some(0) => Pick::At(0),
        Some(next) => {
            let prev = next - 1;
            Pick::Between { prev, next, u: (clock - times[prev]) / (times[next] - times[prev]) }
        }
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    At(usize),
    Between { prev: usize, next: usize, u: f32 },
}

impl Pick {
    pub fn position(self, samples: &[[f32; 3]]) -> Option<[f32; 3]> {
        match self {
            Pick::At(k) => samples.get(k).copied(),
            Pick::Between { prev, next, u } => Some(lerp3(*samples.get(prev)?, *samples.get(next)?, u)),
        }
    }
}

impl Track<[f32; 3]> {
    pub fn read(&self, clock: f32) -> Option<[f32; 3]> {
        pick(&self.times, clock)?.position(&self.samples)
    }
}

impl GhostReplay {
    pub fn taken(&self, dt: f32) -> GhostReplay {
        let mut p = GhostPlayback::new();
        p.start();
        let mut taken: [Vec<usize>; 3] = Default::default();
        let mut seen = STREAMS.map(|s| vec![false; self.times(s).len()]);
        let finite = STREAMS.iter().flat_map(|&s| self.times(s)).copied().filter(|t| t.is_finite());
        let last = finite.fold(f32::NEG_INFINITY, f32::max);
        while dt > 0.0 && dt.is_finite() {
            let before = p.clock;
            let feed = p.advance(self, 1.0, dt);
            for s in STREAMS {
                for h in p.window(s).held() {
                    if let Some(flag) = seen[s as usize].get_mut(h.sample).filter(|f| !**f) {
                        *flag = true;
                        taken[s as usize].push(h.sample);
                    }
                }
            }
            if feed != Feed::Fed || p.clock > last || p.clock == before {
                break;
            }
        }
        let [posi, gmpy, scor] = taken;
        GhostReplay {
            id: self.id,
            header: self.header.clone(),
            posi: self.posi.subset(posi),
            gmpy: self.gmpy.subset(gmpy),
            scor: self.scor.subset(scor),
        }
    }
}

impl<T: Clone> Track<T> {
    fn subset(&self, mut k: Vec<usize>) -> Track<T> {
        k.retain(|&i| i < self.times.len() && i < self.samples.len());
        k.sort_by(|&a, &b| self.times[a].total_cmp(&self.times[b]));
        Track {
            times: k.iter().map(|&i| self.times[i]).collect(),
            samples: k.iter().map(|&i| self.samples[i].clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests;
