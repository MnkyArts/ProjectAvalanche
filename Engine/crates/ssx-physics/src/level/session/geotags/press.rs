use glam::Vec3;

use super::GeotagEntity;
use super::placing::*;
use super::walk::unwritten;

pub const FEW_POINTS: usize = 4;

impl Placing {
    pub(super) fn press(&mut self, entities: &mut [GeotagEntity]) {
        if !self.state.valid || self.link.suppressed || !self.link.level_ok {
            return;
        }
        let item = self.link.item;
        let (sponsored, option_1, option_2) = match item.sponsor {
            0 => (false, item.level, item.rarity),
            sponsor => (true, sponsor, item.level),
        };
        let flags = self.flags();
        self.placed += 1;
        if self.link.can_send {
            self.requests.push(Request { sponsored, option_1, option_2, flags, item: item.key });
            self.state.joining = true;
        }
        let s = &mut self.state;
        s.valid = false;
        s.ahead = s.trail.len();
        if self.transform.is_some() {
            s.scale = PREVIEW_SCALE;
            s.growing = true;
            if item.sponsor != 0
                && let Some(e) = self.preview.and_then(|p| entities.get_mut(p))
                && let super::GeotagSource::Online(o) = &mut e.source
            {
                o.key = u64::from(item.key);
            }
        }
        s.latched = true;
        self.next += 1;
        self.preview = self.previews.get(self.next).copied();
    }

    pub fn flags(&self) -> Vec<Vec3> {
        let s = &self.state;
        let count = s.ahead.saturating_sub(s.cursor);
        if count < FEW_POINTS {
            let below = s.trail.slot(s.ahead.wrapping_sub(1));
            return vec![s.trail.slot(s.ahead).unwrap_or_else(|| unwritten(below, s.target))];
        }
        let max = self.link.max_flags.max(1) as usize;
        // PORT(choice): the sampling's start is kept at the trail's first point; the console moved it (MFPG − count)
        // points before the cursor (0x82449500…0x8244950C) and read the slots before the trail's storage when the cursor
        // was closer than that to its begin, sending the allocator's bytes as flags. `MFPG` is 1 or more (the
        // configuration's check); the console's divide traps on 0 (`twllei` at 0x8244951C).
        let (start, n) = if count < max { (s.cursor.saturating_sub(max - count), max) } else { (s.cursor, count) };
        let step = n / max;
        let mut flags = Vec::new();
        for (j, i) in (start..s.ahead).enumerate() {
            if j % step == 0
                && flags.len() < max
                && let Some(p) = s.trail.point(i)
            {
                flags.push(p);
            }
        }
        flags
    }
}
