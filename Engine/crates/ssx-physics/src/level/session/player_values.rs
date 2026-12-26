use super::Session;
use crate::objectives::{GsValue, Name, game_state_name};

const PLAYER: &str = "Player1";

pub const TRACK_END_REACTION: u16 = 0x55;

pub const REWIND_ENABLED: u16 = 0x2C;

pub fn player_state_value(index: u32, value: u32) -> Option<(u16, GsValue)> {
    let id = u16::try_from(index).ok()?;
    let name = game_state_name(id);
    if name.starts_with("BLN_") {
        Some((id, GsValue::Bool(value != 0)))
    } else if name.starts_with("INT_") {
        Some((id, GsValue::Int(value.cast_signed())))
    } else {
        None
    }
}

impl Session {
    pub fn write_player_value(&mut self, id: u16, value: GsValue) -> bool {
        match (game_state_name(id), value) {
            ("BLN_RewindEnabled", GsValue::Bool(b)) => {
                self.manager.count.enabled = b;
                true
            }
            ("INT_TrackEndReaction", GsValue::Int(_)) => match self.objectives.as_mut() {
                Some(o) => {
                    o.overlay.insert((Name::new(PLAYER).hash, id), value);
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    pub fn track_end_reaction(&self) -> Option<i64> {
        let o = self.objectives.as_ref()?;
        match o.overlay.get(&(Name::new(PLAYER).hash, TRACK_END_REACTION)) {
            Some(GsValue::Int(v)) => Some(i64::from(*v)),
            _ => None,
        }
    }

    pub(super) fn forget_player_values(&mut self) {
        if let Some(o) = self.objectives.as_mut() {
            o.overlay.remove(&(Name::new(PLAYER).hash, TRACK_END_REACTION));
        }
    }
}

#[cfg(test)]
mod tests;
