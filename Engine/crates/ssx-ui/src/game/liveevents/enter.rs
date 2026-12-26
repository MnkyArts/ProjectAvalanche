use super::LiveEvents;

pub mod request {
    pub const READY: i32 = 0;
    pub const SENT: i32 = 1;
    pub const FAILED: i32 = 2;
}

impl LiveEvents {
    pub fn enter(&mut self) -> i32 {
        if self.shown {
            self.in_event_level = true;
            self.create_state = request::READY;
        } else {
            self.create_state = request::FAILED;
        }
        self.create_state
    }

    pub fn build_roster(&mut self, career: &ssx_assets::career::CareerDb) {
        let Some(record) = self.record.as_mut() else { return };
        let game_object = |c: u32| career.riders.iter().find(|r| r.key == c).map_or(0, |r| r.game_object);
        let mut rng = ssx_assets::career::random::GlobalRandom;
        self.roster_rows = super::roster::roster(record, &career.rider_order, game_object, &mut rng);
        self.roster_installs = self.roster_installs.wrapping_add(1);
    }

    pub fn request_state(&self) -> i32 {
        self.create_state
    }

    pub fn spawn_ready(&self) -> bool {
        self.ready
    }
}
