use serde::{Deserialize, Serialize};

use crate::common::{DropKey, EntityId, Invalid, Reason, Validate, check_len, check_max, check_unique, invalid};
use crate::liveevents::{EventId, MAX_POOL};

// PORT(choice): at most 100 ids: PAST has no decoded cap; 100 is the friend list's bound (association::MAX_FRIENDS)
// and the receiver's add-friend list keeps at most 25 (manager+0x13120). The console's list came from its own roster.
pub const MAX_PAST: usize = 100;
// PORT(choice): at most 16 items: STAT has no decoded cap. The console's item came from its own inventory record.
pub const MAX_EQUIPMENT_STATS: usize = 16;
// PORT(choice): COST at most 0x7FFFFFFF. The receiver keeps it as the store item's int +0x34 (the grant 0x82451B88,
// copied by 0x825216C8), and the purchase 0x82498648 checks the bank against it signed (`cmpw` at 0x824986CC) and pays
// AddCredits(−cost) (`neg` at 0x824986E0, the FE manager's vtable +0xA0), so a larger uint32 is a negative cost that
// passes the check and pays the player its negation, earned, and 0x80000000 (whose 32-bit negation stays 0x80000000)
// empties the bank instead. A bought item's update carries the store's own cost (0x82453788 posts +0x34), an int of
// 0 or more. The console granted the server's COST as it came.
pub const MAX_EQUIPMENT_COST: u32 = i32::MAX as u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GenericDrop {
    pub drop: DropKey,
    pub mode: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExploreRecord {
    pub drop: DropKey,
    pub unk_pscr: u32,
    pub unk_scr: u32,
    pub unk_ghst: i32,
    pub unk_past: Vec<EntityId>,
    pub unk_ewid: u32,
}

impl Validate for ExploreRecord {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("unk_past", &self.unk_past, MAX_PAST)?;
        check_unique("unk_past", &self.unk_past)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveEventJoined {
    pub drop: DropKey,
    pub event: EventId,
    pub unk_bscr: Option<u32>,
    pub unk_expr: u32,
    pub unk_efee: u32,
    pub unk_sprt: u32,
}

impl Validate for LiveEventJoined {
    fn validate(&self) -> Result<(), Invalid> {
        if self.unk_bscr == Some(u32::MAX) {
            return Err(invalid("unk_bscr", Reason::Inconsistent("0xFFFFFFFF is the absent value")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveEventStartedCompeting {
    pub event: EventId,
    pub character: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveEventFinished {
    pub drop: DropKey,
    pub event: EventId,
    pub score: crate::liveevents::ScoreId,
    pub earned: u32,
    pub bracket: u32,
}

impl Validate for LiveEventFinished {
    fn validate(&self) -> Result<(), Invalid> {
        // PORT(choice): ERWD at most 0x7FFFFFFF (`MAX_POOL`, the most a Global Event's pot holds and the service pays
        // one player). The game credits it as an int (0x82460754-0x824607E4 → Profile_AddCredits 0x824A9DF8, whose
        // bank holds 0 to 0x7FFFFFFF and floors at 0), so a larger uint32 would take its 2^32 complement from the bank
        // instead of paying, and the same post pushed again would take it again. The console credited the server's
        // ERWD as it came.
        check_max("earned", u64::from(self.earned), MAX_POOL.unsigned_abs())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentUpdate {
    pub unk_ewid: Option<u32>,
    pub unk_type: u8,
    pub unk_grtp: u8,
    pub unk_stat: Vec<EquipmentStat>,
    pub unk_name: NameInfo,
    pub unk_fein: FeInfo,
    pub unk_lock: u32,
    pub unk_dky1: u32,
    pub unk_dky2: u32,
    pub unk_etim: u32,
}

impl Validate for EquipmentUpdate {
    fn validate(&self) -> Result<(), Invalid> {
        if self.unk_ewid == Some(u32::MAX) {
            return Err(invalid("unk_ewid", Reason::Inconsistent("0xFFFFFFFF is the absent value")));
        }
        check_max("unk_fein.unk_cost", u64::from(self.unk_fein.unk_cost), u64::from(MAX_EQUIPMENT_COST))?;
        check_len("unk_stat", &self.unk_stat, MAX_EQUIPMENT_STATS)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentStat {
    pub unk_type: u8,
    pub unk_valu: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NameInfo {
    pub unk_name: i32,
    pub unk_desc: i32,
    pub unk_stat: i32,
    pub unk_equp: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeInfo {
    pub unk_cost: u32,
    pub unk_lvl: u32,
    pub unk_rare: u32,
}
