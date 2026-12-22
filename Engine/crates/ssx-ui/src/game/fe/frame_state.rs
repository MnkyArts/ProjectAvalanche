use super::FrontEnd;
use crate::game::input::reader::{BUTTONS, DEVICES, PadValues};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrameState {
    #[default]
    Startup,
    FrontEnd,
    Loading,
    Level,
}

impl FrameState {
    pub fn polls(self) -> bool {
        self != FrameState::Loading
    }
}

const BITS: [u32; BUTTONS] =
    [0x1, 0x4, 0x2, 0x8, 0x40, 0x80, 0x20, 0x10, 0x4000, 0x8000, 0x100, 0x800, 0x200, 0x1000, 0x400, 0x2000];
const LEFT: u32 = 0x1;
const RIGHT: u32 = 0x2;
const UP: u32 = 0x4;
const DOWN: u32 = 0x8;
const A: u32 = 0x10;
const B: u32 = 0x20;
const X: u32 = 0x40;
const Y: u32 = 0x80;
const START: u32 = 0x8000;
const SKIP_A: u32 = A;
const STICK_DIRECTION: f32 = 0.28;
pub const REPEAT_MS: u32 = 250;
pub const GATE_UPDATES: i32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Record {
    pub held: u32,
    pub sticks: [f32; 4],
    pub pressed: u32,
    pub released: u32,
    pub time: u32,
    pub repeat: u32,
    pub connected: bool,
}

impl Record {
    fn fill(&mut self, v: &PadValues) {
        self.connected = v.connected;
        if !v.connected {
            return;
        }
        let mut held = 0;
        for (value, bit) in v.buttons.iter().zip(BITS) {
            if *value > 0.5 {
                held |= bit;
            }
        }
        self.sticks = v.sticks.map(|s| s.clamp(-1.0, 1.0));
        let [lx, ly, rx, ry] = self.sticks;
        let d = STICK_DIRECTION;
        for (on, bit) in [
            (lx < -d, 0x10000),
            (lx > d, 0x20000),
            (ly > d, 0x40000),
            (ly < -d, 0x80000),
            (rx < -d, 0x100000),
            (rx > d, 0x200000),
            (ry > d, 0x400000),
            (ry < -d, 0x800000),
        ] {
            if on {
                held |= bit;
            }
        }
        self.held = held;
    }
}

// PORT(choice): a fifth record for the PC keyboard (the port's device 4, read as a pad: its keys' buttons, W / A / S /
// D as its left stick), so its A, B, X and Y gate the UI manager's reader, its A and START skip a movie and its arrows
// and W / A / S / D move the globe; the console's frame states poll the four pads into four records (0x82BD6CF0) and
// read no keyboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PadRecords {
    pub records: [Record; DEVICES],
    prev: [Record; DEVICES],
}

fn fill(records: &mut [Record; DEVICES], polled: &[PadValues; DEVICES], active_pad: Option<usize>) {
    for (d, (r, v)) in records.iter_mut().zip(polled).enumerate() {
        if d >= crate::game::input::PADS || active_pad.is_none_or(|a| a == d) {
            r.fill(v);
        }
    }
}

fn edges(new: &mut [Record; DEVICES], prev: &mut [Record; DEVICES], now: u32) {
    for (n, p) in new.iter_mut().zip(prev.iter_mut()) {
        if !n.connected {
            p.connected = false;
            continue;
        }
        if p.connected {
            let (cur, old) = (n.held, p.held);
            (n.pressed, n.released, n.repeat) = (cur & !old, old & !cur, 0);
            if n.pressed != 0 {
                (n.repeat, n.time) = (n.pressed, now);
            } else if n.released != 0 {
                (n.repeat, n.time) = (0, 0);
            } else if cur != 0 && cur == old && now.wrapping_sub(p.time) > REPEAT_MS {
                (n.repeat, n.time) = (cur, now);
            }
        }
        *p = *n;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontEndPads {
    pub records: PadRecords,
    pub countdown: i32,
    pub remembered: [u32; DEVICES],
}

impl FrontEnd {
    pub fn switch_frame_state(&mut self, to: FrameState) {
        self.frame_state_request = None;
        switch_pads(self.frame_state, to, &mut self.reader_on, &mut self.front_end_pads);
        self.note(format!("the frame state: {:?} → {to:?}", self.frame_state));
        self.frame_state = to;
        self.switching = true;
    }

    pub fn request_frame_state(&mut self, to: FrameState) {
        self.frame_state_request = Some(to);
    }

    pub fn frame_state_start(&mut self, env: &mut super::FeEnv) -> bool {
        if std::mem::take(&mut self.frame_state_due) {
            super::flow::front_end_frame_state_begins(self, env);
        }
        self.take_frame_state_switch()
    }

    fn take_frame_state_switch(&mut self) -> bool {
        if let Some(to) = self.frame_state_request {
            self.switch_frame_state(to);
        }
        std::mem::take(&mut self.switching)
    }

    pub fn reader_reads(&self) -> bool {
        self.reader_on && self.reader_lock < 1 && !self.ava.photo.is_open()
    }
}

fn switch_pads(from: FrameState, to: FrameState, reader_on: &mut bool, pads: &mut FrontEndPads) {
    if from == FrameState::FrontEnd && to != FrameState::FrontEnd {
        *reader_on = true;
    }
    if to == FrameState::FrontEnd {
        *pads = FrontEndPads::default();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holds {
    pub globe_busy: bool,
    pub queue_plays: bool,
    pub movie: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepOut {
    pub reader_on: bool,
    pub skips: Vec<u32>,
    pub clear_pads: bool,
}

impl PadRecords {
    pub fn startup_step(
        &mut self,
        polled: &[PadValues; DEVICES],
        active: Option<usize>,
        movie: bool,
        now: u32,
    ) -> StepOut {
        fill(&mut self.records, polled, active);
        edges(&mut self.records, &mut self.prev, now);
        let skips = if movie {
            self.records
                .iter()
                .filter(|r| r.connected && r.pressed & (SKIP_A | START) != 0)
                .map(|r| r.pressed)
                .collect()
        } else {
            Vec::new()
        };
        StepOut { reader_on: true, skips, clear_pads: false }
    }
}

impl FrontEndPads {
    pub fn step(&mut self, polled: &[PadValues; DEVICES], active: Option<usize>, holds: Holds, now: u32) -> StepOut {
        let mut out = StepOut::default();
        if self.countdown < 1 && !holds.globe_busy && !holds.queue_plays {
            out.reader_on = true;
            fill(&mut self.records.records, polled, active);
            edges(&mut self.records.records, &mut self.records.prev, now);
        } else {
            self.countdown -= 1;
            self.records.records = [Record::default(); DEVICES];
            let mut scratch = [Record::default(); DEVICES];
            fill(&mut scratch, polled, active);
            edges(&mut scratch, &mut self.records.prev, now);
            for (kept, s) in self.remembered.iter_mut().zip(&scratch) {
                if s.pressed == 0 && s.repeat == 0 {
                    *kept = 0;
                }
                if self.countdown == 0 && *kept != 0 {
                    self.countdown = 1;
                }
            }
        }
        for (kept, r) in self.remembered.iter_mut().zip(&self.records.records) {
            if r.connected && r.pressed & (A | B | X | Y) != 0 {
                self.countdown = GATE_UPDATES;
                *kept = r.pressed;
            }
        }
        if holds.movie {
            for (kept, r) in self.remembered.iter_mut().zip(&self.records.records) {
                if r.connected && r.pressed & (A | START) != 0 {
                    self.countdown = GATE_UPDATES;
                    *kept = r.pressed;
                    out.skips.push(r.pressed);
                }
            }
            out.reader_on = false;
            self.records.records = [Record::default(); DEVICES];
            out.clear_pads = true;
        }
        out
    }

    pub fn globe_input(&self) -> (f32, f32, f32) {
        let (mut x, mut y, mut dpad) = (0.0f32, 0.0f32, 0.0f32);
        for r in self.records.records.iter().filter(|r| r.connected) {
            (x, y) = (x + r.sticks[0], y + r.sticks[1]);
            if r.pressed & LEFT != 0 {
                dpad -= 1.0;
            } else if r.pressed & RIGHT != 0 {
                dpad += 1.0;
            }
        }
        (x, y, dpad)
    }
}

pub fn step(fe: &mut FrontEnd, polled: &[PadValues; DEVICES]) -> bool {
    let now = (fe.time * 1000.0) as u32;
    let active = fe.pads.active_pad();
    let movie = fe.movie_queued();
    let out = match fe.frame_state {
        FrameState::Startup => fe.startup_pads.startup_step(polled, active, movie, now),
        FrameState::FrontEnd => {
            let holds = Holds {
                globe_busy: fe.globe_scene.as_ref().is_some_and(|s| s.entity_busy()),
                queue_plays: super::progression::plays(fe),
                movie,
            };
            let out = fe.front_end_pads.step(polled, active, holds, now);
            if out.reader_on != fe.reader_on {
                let c = fe.front_end_pads.countdown;
                fe.note(match out.reader_on {
                    true => "the UI manager's reader on (+0xBCC, 0x8237E478)".to_string(),
                    false => format!(
                        "the UI manager's reader off (+0xBCC, 0x8237E468): countdown {c}, globe busy {}, queue plays {}, \
                         movie {}",
                        holds.globe_busy, holds.queue_plays, holds.movie
                    ),
                });
            }
            fe.reader_on = out.reader_on;
            out
        }
        FrameState::Loading | FrameState::Level => return false,
    };
    for pressed in &out.skips {
        fe.note(format!("{:?}: a movie's skip on {pressed:#x} (0x823F94F0)", fe.frame_state));
        fe.skip_movie(fe.movie_frame);
    }
    if fe.frame_state == FrameState::FrontEnd {
        let (x, y, dpad) = fe.front_end_pads.globe_input();
        super::globe::stick(fe, x, y);
        if dpad != 0.0 {
            super::globe::dpad(fe, dpad);
        }
        // (Hidden Maps: the test peak's drops are up and down)
        let pressed = |b: u32| fe.front_end_pads.records.records.iter().any(|r| r.connected && r.pressed & b != 0);
        let y = f32::from(u8::from(pressed(DOWN))) - f32::from(u8::from(pressed(UP)));
        if y != 0.0 {
            super::globe::dpad_y(fe, y);
        }
    }
    out.clear_pads
}

#[cfg(test)]
mod tests;
