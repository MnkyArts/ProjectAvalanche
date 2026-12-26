use glam::Vec3;

use super::BotRace;
use super::spawner::{ENTRIES, Holder, Spawner};

pub fn record_identity_kind(kind: u32) -> u32 {
    match kind {
        1 => 1,
        2 => 3,
        _ => 2,
    }
}

pub fn is_rival_kind(kind: u32, head_to_head: bool) -> bool {
    matches!(kind, 1 | 2) || (kind == 3 && head_to_head)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PooledEntity {
    pub posed: Option<(Vec3, bool)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamedRivals {
    pub entries: Vec<usize>,
    pub entities: [PooledEntity; ENTRIES],
}

impl StreamedRivals {
    pub fn track(&mut self, sp: &Spawner) {
        for (known, entry) in self.entities.iter_mut().zip(&sp.entries) {
            if entry.entity.is_none() {
                *known = PooledEntity::default();
                continue;
            }
            // PORT(choice): a pose block whose trajectory point is not finite (only a hostile or broken sender's: the
            // game's writes the rider's trajectory, 0x824BE554) does not move the rival, so it never ranks or finishes
            // on it; the console's entity took whatever floats the block held.
            if let (Some(p), Some(pose)) = (entry.position(), entry.pose()) {
                known.posed = Some((p, pose.flags & ssx_formats::ghost::FLAG_IN_AIR != 0));
            }
        }
    }

    pub fn input(&self, entry: usize, touches_end: impl Fn(Vec3) -> bool) -> crate::event::RacerInput {
        let posed = self.entities.get(entry).and_then(|e| e.posed);
        crate::event::RacerInput {
            y: posed.map(|(p, _)| p.y),
            touching_end: posed.is_some_and(|(p, _)| touches_end(p)),
            points: 0.0,
            trigger_wipeout: false,
            in_air: posed.is_some_and(|(_, air)| air),
        }
    }
}

impl BotRace {
    pub fn collect_streamed_rivals(&mut self, head_to_head: bool) {
        let rivals = &mut self.streamed_rivals;
        rivals.entries.clear();
        let Some(sp) = self.spawner.as_ref() else { return };
        for &entry in sp.group() {
            let Some(Holder::Record(key)) = sp.holder_of(entry) else { continue };
            let kind = sp.record(key).map_or(0, |r| record_identity_kind(r.kind));
            if is_rival_kind(kind, head_to_head) {
                rivals.entries.push(entry);
            }
        }
    }

    pub fn track_pooled_entities(&mut self) {
        if let Some(sp) = self.spawner.as_ref() {
            self.streamed_rivals.track(sp);
        }
    }

    pub fn streamed_rival_slots(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..crate::event::MAX_RACERS)
            .filter(move |&k| !self.racer_slot_taken(k))
            .zip(self.streamed_rivals.entries.iter().copied())
    }

    pub fn first_free_racer_slot(&self) -> usize {
        (0..crate::event::MAX_RACERS).find(|&k| !self.racer_slot_taken(k)).unwrap_or(crate::event::MAX_RACERS)
    }

    fn racer_slot_taken(&self, k: usize) -> bool {
        k < self.bots.len() || self.live_slots.occupants().any(|(o, _)| o == k)
    }
}

#[cfg(test)]
mod tests;
