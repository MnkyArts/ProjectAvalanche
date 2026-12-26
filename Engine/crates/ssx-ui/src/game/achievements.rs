use std::collections::{BTreeMap, VecDeque};

use ssx_assets::career::save::achievements::Unlocked;
use ssx_physics::stats::AchievementCall;

pub mod mirror;
pub mod notice;

pub const REGISTERED: [(&str, u32); 50] = [
    ("ThisGearIsBronze", 0x07),
    ("ThisGearIsSilver", 0x08),
    ("ThisGearIsGolden", 0x09),
    ("TheBronzeCampaign", 0x0A),
    ("TheSilverCampaign", 0x0B),
    ("TheGoldenCampaign", 0x2D),
    ("TheBronzeMiner", 0x2E),
    ("TheSilverMiner", 0x2F),
    ("TheGoldMiner", 0x30),
    ("TheBronzeSpender", 0x31),
    ("TheSilverSpender", 0x32),
    ("TheGoldSpender", 0x33),
    ("TheBronzeBadger", 0x34),
    ("TheSilverBoarder", 0x35),
    ("TheGoldenTricker", 0x36),
    ("TheBronzeFinish", 0x37),
    ("TheSilverFinish", 0x38),
    ("TheGoldFinish", 0x39),
    ("TheBronzeSurvivalGuide", 0x3A),
    ("TheSilverSurvivalGuide", 0x0C),
    ("TheGoldenSurvivalGuide", 0x0D),
    ("TeamSSX", 0x0E),
    ("TreeHugger", 0x0F),
    ("TheAppleTheory", 0x10),
    ("DoYouSeeWhatISee", 0x11),
    ("IceToSeeYou", 0x12),
    ("BuriedAlive", 0x13),
    ("PlayingFavorites", 0x14),
    ("ItsColdOutHere", 0x15),
    ("RockyRoad", 0x16),
    ("CautionLowVisibility", 0x17),
    ("ThatWasEasy", 0x18),
    ("IAmAGhost", 0x19),
    ("Grindage", 0x1A),
    ("AroundTheWorld", 0x1B),
    ("SSXorcist", 0x1C),
    ("TheGoldenTrickIT", 0x1D),
    ("TheGoldStandard", 0x1E),
    ("HeartOfGold", 0x1F),
    ("PeakABoo", 0x20),
    ("TagTeam", 0x21),
    ("PassTheBaton", 0x22),
    ("LeaveNoOneBehind", 0x23),
    ("Uberlesscious", 0x24),
    ("WhoNeedsBoost", 0x25),
    ("ImAlive", 0x26),
    ("ImFlying", 0x27),
    ("GearUp", 0x28),
    ("PassTheBoardWax", 0x29),
    ("INeedABoost", 0x2A),
];

pub fn is_registered(id: u16) -> bool {
    REGISTERED.iter().any(|&(_, r)| r == u32::from(id))
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

pub type AwardPair = (i32, u32);

pub const PENDING_KEPT: usize = 80;

#[derive(Clone, Debug)]
pub struct AchievementManager {
    pub enabled: bool,
    ids: BTreeMap<u32, u32>,
    pending: Vec<(u32, i32)>,
    jobs: VecDeque<Vec<AwardPair>>,
    pub unlocked: Unlocked,
    new: Vec<u16>,
}

impl Default for AchievementManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AchievementManager {
    pub fn new() -> Self {
        let ids = REGISTERED.iter().map(|(n, id)| (ssx_formats::attrib::fnv1(n.as_bytes()), *id)).collect();
        AchievementManager {
            enabled: true,
            ids,
            pending: Vec::new(),
            jobs: VecDeque::new(),
            unlocked: Unlocked::default(),
            new: Vec::new(),
        }
    }

    fn controller_ok(controller: i32, signin_state: u32) -> bool {
        controller <= 3 && signin_state != 0
    }

    fn queue(&mut self, id: u32, controller: i32) -> bool {
        // PORT(choice): the 81st pair queued before an update is dropped. The console's push tests no capacity
        // (0x8252BE94 `lwz r11,0x7d4(r31)` … 0x8252BEB8 `std r10,0x0(r11)`; the raw push 0x8252BF20 … 0x8252BF44 the
        // same), so it would write over the job list at +0xA60; `awards.lua` has 57 `DO_AwardAchievement` nodes in all,
        // so only a mod's script can make 81 in one update.
        if self.pending.len() >= PENDING_KEPT {
            return false;
        }
        self.pending.push((id, controller));
        true
    }

    pub fn award(&mut self, hash: u32, controller: i32, signin_state: u32) -> bool {
        if !self.enabled || !Self::controller_ok(controller, signin_state) {
            return false;
        }
        let Some(&id) = self.ids.get(&hash) else { return false };
        self.queue(id, controller)
    }

    pub fn award_raw(&mut self, id: i32, controller: i32, signin_state: u32) -> bool {
        if !self.enabled || !Self::controller_ok(controller, signin_state) {
            return false;
        }
        self.queue(u32::from_ne_bytes(id.to_ne_bytes()), controller)
    }

    pub fn call(&mut self, call: AchievementCall, controller: i32, signin_state: u32) -> bool {
        match call {
            AchievementCall::Named(hash) => self.award(hash, controller, signin_state),
            AchievementCall::Raw(id) => self.award_raw(id, controller, signin_state),
        }
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub fn jobs(&self) -> usize {
        self.jobs.len()
    }

    // PORT(choice): the write is the port's record of the pairs' ids with their first unlock at `now`, the PC's clock
    // ([`Self::unlocked`], written to the profile's achievements file by the host: [`Self::take_new`]), made and
    // finished in the update that starts it; an id that is not one of the 50 registered (a raw award of a mod's
    // script) is not recorded. The console started an Xbox Live write (`XMsgStartIORequest`, app 0xFB, message
    // 0xB0008, 0x8287CAE0) with the event `XAchievementGroup::Award` and removed the job in the first update that found
    // the request no longer pending (0x8252B838), whatever its status; XAM kept the unlock in the signed-in profile.
    pub fn update(&mut self, now: i64) -> Vec<AwardPair> {
        if !self.pending.is_empty() {
            let job = self.pending.drain(..).map(|(id, controller)| (controller, id)).collect();
            self.jobs.push_back(job);
        }
        let Some(job) = self.jobs.pop_front() else { return Vec::new() };
        for &(_, id) in &job {
            if let Ok(id) = u16::try_from(id)
                && is_registered(id)
                && self.unlocked.unlock(id, now)
            {
                self.new.push(id);
            }
        }
        job
    }

    pub fn take_new(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.new)
    }
}

pub fn take_calls(
    m: &mut AchievementManager,
    log: &ssx_physics::stats::AwardLog<AchievementCall>,
    from: u64,
    controller: i32,
    signin_state: u32,
) -> u64 {
    for call in log.since(from) {
        m.call(call, controller, signin_state);
    }
    log.end()
}

#[cfg(test)]
mod tests;
