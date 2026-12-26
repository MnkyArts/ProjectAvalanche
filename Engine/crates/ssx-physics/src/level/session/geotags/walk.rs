use std::cmp::Ordering::{self, Equal, Greater, Less};

use glam::Vec3;
use ssx_formats::vmx;

use super::GeotagEntity;
use super::placing::*;
use super::trail::{length, sub};

impl Placing {
    pub(super) fn update(&mut self, sample: Vec3, rewind: Rewind, dt: f32, entities: &mut [GeotagEntity]) {
        if !rewind.active && self.preview.is_some() && !self.state.latched {
            self.record(sample, dt, entities);
        } else if rewind.active && self.preview.is_some() && !self.state.latched {
            self.walk(sample, rewind, entities);
        } else if !rewind.active {
            self.state.latched = false;
        }
        self.tail(entities);
        self.grow(entities);
    }

    fn record(&mut self, sample: Vec3, dt: f32, entities: &mut [GeotagEntity]) {
        let s = &mut self.state;
        let len = s.trail.len();
        if len > 0 && s.cursor < len - 1 {
            s.trail.truncate_after(s.cursor);
            s.valid = false;
            if let Some(t) = self.transform {
                s.target = HIDDEN_AT;
                set_position(entities, t, s.target);
            }
        }
        let moved = match s.trail.point(s.trail.len().wrapping_sub(1)) {
            Some(last) => vmx::gt(d2(sample, last), MIN_MOVE_SQ),
            None => true,
        };
        if s.timer > 0.0 || !moved {
            s.timer -= dt;
            return;
        }
        s.trail.push(sample);
        if s.trail.len() >= MAX_POINTS {
            s.trail.erase_first();
        }
        s.valid = false;
        s.cursor = s.trail.len() - 1;
        s.timer = COOLDOWN_S;
        s.ahead = s.trail.len();
    }

    fn walk(&mut self, sample: Vec3, rewind: Rewind, entities: &mut [GeotagEntity]) {
        let speed = rewind.speed();
        let s = &mut self.state;
        let slot = |i: usize| s.trail.slot(i);
        if speed < 0.0 {
            if s.cursor > 0
                && let (Some(at), Some(before)) = (slot(s.cursor), slot(s.cursor - 1))
                && !vmx::gt(d2(sample, before), d2(sample, at))
            {
                s.cursor -= 1;
            }
        } else if speed > 0.0
            && s.cursor + 1 < s.trail.len()
            && let (Some(at), Some(after)) = (slot(s.cursor), slot(s.cursor + 1))
            && !vmx::gt(d2(sample, after), d2(sample, at))
        {
            s.cursor += 1;
        }
        let moving = fcmpu(speed, 0.0) != Some(Equal);
        if !s.valid && !s.joining && !matches!(fcmpu(speed, 0.0), Some(Greater | Equal)) {
            if !self.link.item.equipped() {
                return;
            }
            let end = s.trail.len().wrapping_sub(1);
            if fcmpu(s.trail.length(s.cursor, end), AHEAD_M) != Some(Less) {
                s.valid = true;
                s.ahead = end;
                s.target = s.trail.slot(end).unwrap_or(s.target);
                s.came_up_at = sample;
            }
            return;
        }
        if !s.valid {
            return;
        }
        if moving {
            if s.cursor + 1 < s.trail.len() {
                self.ahead(sample);
                return;
            }
            self.put_away(entities);
        } else if !matches!(fcmpu(speed, 0.0), Some(Less | Equal)) {
            self.put_away(entities);
        }
    }

    fn put_away(&mut self, entities: &mut [GeotagEntity]) {
        self.state.valid = false;
        if let Some(t) = self.transform {
            self.state.target = HIDDEN_AT;
            set_position(entities, t, self.state.target);
        }
    }
}

impl Placing {
    fn ahead(&mut self, sample: Vec3) {
        let s = &mut self.state;
        let first = s.cursor + 1;
        let Some(p) = s.trail.point(first) else { return };
        let mut total = length(sub(p, sample));
        let mut k = 2usize;
        if total < AHEAD_M {
            while let Some(p) = s.trail.point(s.cursor + k) {
                let Some(before) = s.trail.point(s.cursor + k - 1) else { break };
                total += length(sub(p, before));
                k += 1;
                if fcmpu(total, AHEAD_M) != Some(Less) {
                    break;
                }
            }
        }
        s.ahead = s.cursor + k;
        let below = s.trail.slot(s.ahead - 1);
        if total <= AHEAD_M {
            s.target = s.trail.slot(s.ahead).unwrap_or_else(|| unwritten(below, s.target));
            return;
        }
        let (Some(from), at) = (below, s.trail.slot(s.ahead)) else { return };
        let seg = sub(at.unwrap_or(from), from);
        let len = length(seg);
        let t = vmx::mul(vmx::recip(len), AHEAD_M - total);
        let t = if vmx::gt(MIN_SEGMENT, len) { 0.0 } else { t };
        let t = vmx::min(1.0, vmx::max(0.0, t));
        s.target = Vec3::new(vmx::madd(seg.x, t, from.x), vmx::madd(seg.y, t, from.y), vmx::madd(seg.z, t, from.z));
    }

    fn tail(&mut self, entities: &mut [GeotagEntity]) {
        if self.state.valid
            && let Some(t) = self.transform
        {
            self.ui = Some(Ui::Set(true));
            set_position(entities, t, self.state.target);
            return;
        }
        self.ui = Some(Ui::Set(false));
        if let Some(p) = self.preview
            && self.state.growing
            && self.state.scale == PREVIEW_SCALE
        {
            set_position(entities, p, HIDDEN_AT);
        }
    }

    fn grow(&mut self, entities: &mut [GeotagEntity]) {
        let Some(t) = self.transform else { return };
        if !self.state.growing {
            return;
        }
        if let Some(e) = entities.get_mut(t) {
            e.scale = self.state.scale;
        }
        if self.state.scale < 1.0 {
            self.state.scale += GROWTH;
            return;
        }
        self.state.growing = false;
        self.state.scale = PREVIEW_SCALE;
        if let Some(p) = self.preview {
            self.transform = Some(p);
        }
    }
}

// PORT(choice): such a slot reads as the slot below it (the trail's last point) or, without one, the preview's
// position stays; the console read the allocator's bytes there (the growth 0x8244CC98 copies only the points), or past
// the storage when it was full. Slots that were written keep their values as on the console ([`super::trail`]).
pub(super) fn unwritten(below: Option<Vec3>, fallback: Vec3) -> Vec3 {
    below.unwrap_or(fallback)
}

fn fcmpu(a: f32, b: f32) -> Option<Ordering> {
    a.partial_cmp(&b)
}
