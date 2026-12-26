use anyhow::Result;

use super::{Bot, BotRace, BotRequest, RacerName, own_ghost_request};

pub const GHOST_TYPE_LIVE_EVENT: u32 = 2;

pub fn leader_ghost_request(ghost: i32, name: String) -> BotRequest {
    BotRequest {
        ghost_id: ghost,
        ghost_type: GHOST_TYPE_LIVE_EVENT,
        name: RacerName::Player(name),
        ..own_ghost_request(0)
    }
}

impl BotRace {
    // PORT(choice): the port loads a level's racers' looks (and their sprays) with the level, one per request, so the
    // leader's hologram has its place before the start's answer names the leader; the console's racers' pool held the
    // `ghost_gameobject` entities its type-0 racers bind (`Racers_Activate` 0x82501438 finds one in the pool's list,
    // 0x82501538…0x8250156C), built by 0x82500DA8 (from the list +0x94 plus `ghost_gameobject`; in a Global Event
    // ride called at 0x8242F33C).
    pub fn reserve_leader_ghost(&mut self) {
        if self.leader_request.is_none() {
            self.leader_request = Some(leader_ghost_request(-1, String::new()));
        }
    }

    pub fn add_leader_ghost(&mut self, request: BotRequest, replay: ssx_assets::ghosts::GhostReplay) -> Result<()> {
        self.remove_leader_ghost();
        let idle = self.racer_idle(&request)?;
        self.leader_request = Some(request.clone());
        self.storage.take(&request, &replay)?;
        let bot = Bot::new(request, None, replay, self.wipeout.as_deref(), idle);
        let at = self.bots.len();
        self.bots.push(bot);
        self.slot_made(at);
        Ok(())
    }

    pub fn remove_leader_ghost(&mut self) -> bool {
        let before = self.bots.len();
        self.forget_racers(|b| b.request.ghost_type != GHOST_TYPE_LIVE_EVENT);
        self.bots.len() != before
    }

    pub(super) fn leader_vacant(&self) -> bool {
        self.leader_request.is_some() && !self.bots.iter().any(|b| b.request.ghost_type == GHOST_TYPE_LIVE_EVENT)
    }
}

#[cfg(test)]
mod tests;
