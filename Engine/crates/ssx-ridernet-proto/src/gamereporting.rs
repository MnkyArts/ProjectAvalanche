use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{DropKey, Empty, Invalid, Reason, Validate, check_max, invalid};
use crate::locker::{GhostRef, check_ghost_ref};

define_command! {
    SubmitOfflineGameReport: GameReporting "gamereporting", 2 "submitOfflineGameReport",
    ExploreReport => Empty,
    request 1_024, response 64, timeout 10_000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreReport {
    pub track: DropKey,
    pub stats: ExploreStats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreStats {
    pub score: Option<u32>,
    pub ghost: GhostRef,
    pub unk_flag: bool,
    pub equip_wall_id: u32,
    pub unk_scha: i64,
    pub unk_tlst: bool,
    pub unk_dead: bool,
    pub unk_vald: bool,
    pub percent: u8,
}

pub const MAX_PERCENT: u8 = 100;

impl Validate for ExploreReport {
    fn validate(&self) -> Result<(), Invalid> {
        if self.stats.score == Some(u32::MAX) {
            return Err(invalid("stats.score", Reason::Inconsistent("0xFFFFFFFF is the absent value")));
        }
        check_ghost_ref("stats.ghost", self.stats.ghost)?;
        check_max("stats.percent", u64::from(self.stats.percent), u64::from(MAX_PERCENT))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultNotification {
    pub error: i32,
}
