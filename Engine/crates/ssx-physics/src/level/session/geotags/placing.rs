use glam::Vec3;
use ssx_formats::vmx;

use super::GeotagEntity;
use super::trail::{Trail, sub};

pub const MAX_POINTS: usize = 100;
pub const MIN_MOVE_SQ: f32 = 0.04;
pub const COOLDOWN_S: f32 = 0.06;
pub const AHEAD_M: f32 = 2.0;
pub const HIDDEN: f32 = -10_000.0;
pub const PREVIEW_SCALE: f32 = 0.25;
pub const GROWTH: f32 = 0.1;
pub const MIN_SEGMENT: f32 = 1.525_878_9e-5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub key: u32,
    pub level: u32,
    pub rarity: u32,
    pub sponsor: u32,
}

impl Item {
    pub const NONE: u32 = u32::MAX;

    pub fn equipped(&self) -> bool {
        self.key != Self::NONE
    }
}

impl Default for Item {
    fn default() -> Self {
        Item { key: Self::NONE, level: 0, rarity: 0, sponsor: 0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Link {
    pub connected: bool,
    pub can_send: bool,
    pub suppressed: bool,
    pub item: Item,
    pub level_ok: bool,
    pub max_flags: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rewind {
    pub active: bool,
    pub speed: f32,
}

impl Rewind {
    pub fn speed(&self) -> f32 {
        if self.active { self.speed } else { 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ui {
    Set(bool),
    ClearIfSet,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub trail: Trail,
    pub timer: f32,
    pub cursor: usize,
    pub ahead: usize,
    pub valid: bool,
    pub joining: bool,
    pub latched: bool,
    pub target: Vec3,
    pub came_up_at: Vec3,
    pub growing: bool,
    pub scale: f32,
}

impl Default for State {
    fn default() -> Self {
        State {
            trail: Trail::default(),
            timer: 0.0,
            cursor: 0,
            ahead: 0,
            valid: false,
            joining: false,
            latched: false,
            target: Vec3::ZERO,
            came_up_at: Vec3::ZERO,
            growing: false,
            scale: PREVIEW_SCALE,
        }
    }
}

impl State {
    pub fn restart(&mut self) {
        self.timer = 0.0;
        self.valid = false;
        self.latched = false;
        self.trail.clear();
    }

    pub fn drop_end(&mut self) {
        self.trail.clear();
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub sponsored: bool,
    pub option_1: u32,
    pub option_2: u32,
    pub flags: Vec<Vec3>,
    pub item: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placing {
    pub state: State,
    pub link: Link,
    pub(super) previews: Vec<usize>,
    pub(super) next: usize,
    pub(super) preview: Option<usize>,
    // PORT(choice): +0xBDC4 is the ride's own: a ride whose spawn made no preview has none. The console's spawn left
    // +0xBDC4 as it was when it made none (0x8244B4F0…0x8244B4F8 write only +0xBDC0), the last ride's pointer to a
    // transform its level's end destroyed, which only the growth (0x82445D60) reads while +0xBDC8 holds from a press in
    // the ten updates before that end.
    pub transform: Option<usize>,
    pub a_held: bool,
    pub ui: Option<Ui>,
    pub requests: Vec<Request>,
    pub placed: u32,
}

impl Placing {
    pub(super) fn new(state: State, previews: Vec<usize>) -> Self {
        let preview = previews.first().copied();
        Placing { state, preview, transform: preview, previews, ..Default::default() }
    }
}

pub(super) fn set_position(entities: &mut [GeotagEntity], i: usize, p: Vec3) {
    if let Some(e) = entities.get_mut(i) {
        e.position = p;
    }
}

pub(super) const HIDDEN_AT: Vec3 = Vec3::splat(HIDDEN);

pub(super) fn d2(a: Vec3, b: Vec3) -> f32 {
    let v = sub(a, b).to_array();
    vmx::dot3(v, v)
}
