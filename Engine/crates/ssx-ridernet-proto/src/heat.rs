use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{AccountName, EntityId, Invalid, Reason, Validate, check_all, invalid};
use crate::liveevents::{EventId, TIMEOUT_MS};

pub const MAX_MEMBERS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerState {
    Join = 0,
    WaitingToStart = 1,
    ReadyToStart = 2,
    Competing = 3,
    Finished = 4,
    Quit = 5,
}

impl PlayerState {
    pub const fn value(self) -> u32 {
        self as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatState {
    WaitingToStart = 0,
    Starting = 1,
    Running = 2,
    Complete = 3,
    Results = 4,
    FinishAt = 5,
}

impl HeatState {
    pub const fn value(self) -> u32 {
        self as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CountdownSpeed {
    Slow = 0,
    #[default]
    Normal = 1,
    Fast = 2,
}

impl CountdownSpeed {
    pub const fn value(self) -> u32 {
        self as u32
    }

    pub const fn of(value: u32) -> Option<Self> {
        match value {
            0 => Some(Self::Slow),
            1 => Some(Self::Normal),
            2 => Some(Self::Fast),
            _ => None,
        }
    }
}

define_command! {
    RequestPlayerHeatState: LiveEvents "liveevents", 12 "requestPlayerHeatState",
    HeatPlayerStateRequest => HeatPlayerStateResponse,
    request 128, response 128, timeout TIMEOUT_MS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatPlayerStateRequest {
    pub event: EventId,
    pub heat: u32,
    pub data: u32,
    pub state: PlayerState,
}

impl Validate for HeatPlayerStateRequest {
    fn validate(&self) -> Result<(), Invalid> {
        match self.state {
            PlayerState::Competing => Err(invalid("state", Reason::Inconsistent("a state the game never sends"))),
            PlayerState::Finished if self.data == 0 => {
                Err(invalid("data", Reason::Inconsistent("a finish's value the game never sends")))
            }
            PlayerState::Finished => Ok(()),
            _ if self.data != 0 => Err(invalid("data", Reason::Inconsistent("a value only a finish carries"))),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatPlayerStateResponse {
    pub event: EventId,
    pub heat: u32,
    pub state: PlayerState,
    pub server_state: HeatState,
}

impl Validate for HeatPlayerStateResponse {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatMember {
    pub id: EntityId,
    pub name: AccountName,
    pub state: PlayerState,
    pub payout: u32,
    pub score: Option<u32>,
    pub stream_id: Option<u32>,
}

impl Validate for HeatMember {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatUpdate {
    pub event: EventId,
    pub heat: u32,
    pub members: Vec<HeatMember>,
    pub pot: u32,
    pub state: HeatState,
    pub time: u32,
}

impl Validate for HeatUpdate {
    fn validate(&self) -> Result<(), Invalid> {
        check_all("members", &self.members, MAX_MEMBERS)?;
        let mut ids: Vec<EntityId> = self.members.iter().map(|m| m.id).collect();
        ids.sort_unstable();
        if ids.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(invalid("members", Reason::Inconsistent("a member twice")));
        }
        Ok(())
    }
}
