pub mod bigworld;
pub mod board;
pub mod brackets;
pub mod cache;
pub mod clock;
pub mod competing;
pub mod create;
pub mod disconnect;
pub mod drops;
pub mod enter;
pub mod front;
pub mod ghost_task;
pub mod heat;
pub mod results_screen;
pub mod ride_end;
pub mod roster;
pub mod run;
pub mod screen;
pub mod top_friends;

#[cfg(test)]
mod tests;

use ssx_assets::career::Profile;
use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::liveevents::{BracketInfo, EventId};
use ssx_ridernet_proto::online::Online;
use ssx_ridernet_proto::session::SessionUser;

use crate::game::loc::{FormatArg, Localization, format_positional};
use crate::game::notifications::Notifications;
use crate::game::values::UiValues;

pub mod lane {
    use crate::game::notifications::Lane;
    use ssx_ridernet_proto::Component;

    pub const BRACKETS: Lane = Lane { component: Component::LiveEvents, id: 200 };
    pub const INFO: Lane = Lane { component: Component::LiveEvents, id: 201 };
    pub const LAST_CALL: Lane = Lane { component: Component::LiveEvents, id: 202 };
    pub const OVER: Lane = Lane { component: Component::LiveEvents, id: 203 };
}

pub mod ui {
    use crate::game::value_names::ui_key;

    pub const DROP_COST: u16 = ui_key("DROP_DropCost");
    pub const DROP_COST_LOCALIZED: u16 = ui_key("DROP_DropCostLocalized");
    pub const DROP_IS_MEMBER: u16 = ui_key("DROP_IsMember");
    pub const HUD_EVENT_TIMER_ACTIVE: u16 = ui_key("HUD_EventTimerActive");
    pub const DROP_DATA_ENABLED: u16 = ui_key("LIVEEVENT_DropDataIsEnabled");
    pub const CUSTOM_EVENT_KEYS: u16 = ui_key("LIVEEVENT_DROPSCREEN_CustomEventKeys");
    pub const CUSTOM_EVENT_NAMES: u16 = ui_key("LIVEEVENT_DROPSCREEN_CustomEventNames");
    pub const IS_CUSTOM_EVENT: u16 = ui_key("LIVEEVENT_DROPSCREEN_IsCustomEvent");
    pub const IS_CUSTOM_SEED: u16 = ui_key("LIVEEVENT_DROPSCREEN_IsCustomSeed");
    pub const SETTING_WINNER_TAKE_ALL: u16 = ui_key("LIVEEVENT_DROPSCREEN_SettingWinnerTakeAll");
    pub const SETTING_SHOW_GHOST: u16 = ui_key("LIVEEVENT_DROPSCREEN_SettingShowGhost");
    pub const SETTING_NETWORK_SIZE: u16 = ui_key("LIVEEVENT_DROPSCREEN_SettingNetworkSize");
    pub const SETTING_REWIND_ENABLED: u16 = ui_key("LIVEEVENT_DROPSCREEN_SettingRewindEnabled");
    pub const GOAL_HEADING_ICON: u16 = ui_key("LIVEEVENT_DROPSCREEN_GoalHeadingIcon");
    pub const DURATION_TIME_TEXT: u16 = ui_key("LIVEEVENT_DROPSCREEN_durationTimeDisplayText");
    pub const LIFETIME_EARNINGS: u16 = ui_key("LIVEEVENT_LifetimeEarnings");
    pub const MODE_DATA_ENABLED: u16 = ui_key("LIVEEVENT_ModeDataIsEnabled");
    pub const NUM_FRIENDS_COMPETING: u16 = ui_key("LIVEEVENT_NumFriendsCompeting");
    pub const NUM_LIVE_EVENTS: u16 = ui_key("LIVEEVENT_NumLiveEvents");
    pub const NUM_USER_ACTIVE_EVENTS: u16 = ui_key("LIVEEVENT_NumUserActiveEvents");
    pub const RANGE_DATA_ENABLED: u16 = ui_key("LIVEEVENT_RangeDataIsEnabled");
    pub const USER_BEST_STRING: u16 = ui_key("LIVEEVENT_UserBestString");
    pub const BEST_RESULT_LABEL: u16 = ui_key("LIVEEVENT_UserBracketBestResultLabel");
    pub const USER_BRACKET_ICON: u16 = ui_key("LIVEEVENT_UserBracketIcon");
    pub const USER_BRACKET_STRING: u16 = ui_key("LIVEEVENT_UserBracketString");
    pub const USER_POT_SHARE_LOCALIZED: u16 = ui_key("LIVEEVENT_UserPotShareLocalized");
    pub const DROP_NAME: u16 = ui_key("LIVEEVENT_dropname");
    pub const EVENT_NAME: u16 = ui_key("LIVEEVENT_eventname");
    pub const PEAK_NAME: u16 = ui_key("LIVEEVENT_peakname");
    pub const DURATION: u16 = ui_key("LIVEEVENT_duration");
    pub const RESET_COST: u16 = ui_key("LIVEEVENT_resetcost");
    pub const BRACKET_PLAYER_SCORE: u16 = ui_key("LIVEEVENT_BracketPlayerScore");
    pub const IN_GAME_LEADERBOARD_BRACKETS: u16 = ui_key("LIVEEVENT_InGameLeaderboardBrackets");
    pub const SHOW_LEADER_GHOST: u16 = ui_key("LIVEEVENT_ShowLeaderGhost");
    pub const SHOW_LEADERBOARD: u16 = ui_key("LIVEEVENT_ShowLeaderboard");
    pub const DISALLOW_WINGSUIT: u16 = ui_key("LIVEEVENT_DisallowWingSuit");
    pub const DISALLOW_REWIND: u16 = ui_key("LIVEEVENT_DisallowRewind");
    pub const GEAR_LEVEL_RESTRICTION: u16 = ui_key("LIVEEVENT_GearLevelRestriction");
    pub const ENDED_MESSAGE: u16 = ui_key("LIVEEVENT_Ended_Message");
    pub const BANK: u16 = ui_key("USER_bank");
    pub const HUD_GHOST1_NAME: u16 = ui_key("HUD_Ghost1Name");
    pub const HUD_GHOST1_RANK: u16 = ui_key("HUD_Ghost1Rank");
    pub const HUD_GHOST1_TIME: u16 = ui_key("HUD_Ghost1Time");
    pub const HUD_GHOST2_NAME: u16 = ui_key("HUD_Ghost2Name");
    pub const HUD_GHOST2_RANK: u16 = ui_key("HUD_Ghost2Rank");
    pub const HUD_GHOST2_TIME: u16 = ui_key("HUD_Ghost2Time");
    pub const HUD_LEADER_NAME: u16 = ui_key("HUD_LeaderName");
    pub const HUD_LEADER_TIME: u16 = ui_key("HUD_LeaderTime");
    pub const HUD_LEADERBOARD_IS_ACTIVE: u16 = ui_key("HUD_LeaderboardIsActive");
    pub const HUD_PLAYER_RANK: u16 = ui_key("HUD_PlayerRank");
    pub const HUD_RACE_STARTED: u16 = ui_key("HUD_RaceStarted");
    pub const HUD_RANK_IS_ACTIVE: u16 = ui_key("HUD_RankIsActive");
    pub const REMAINING_TIME_TEXT: u16 = ui_key("LIVEEVENT_DROPSCREEN_remainingTimeDisplayText");
    pub const REMAINING_TIME_STATE: u16 = ui_key("LIVEEVENT_DROPSCREEN_remainingTimeState");
    pub const IS_EVENT_TIME_ZERO: u16 = ui_key("LIVEEVENT_IsEventTimeZero");
    pub const IS_EVENT_FINISHED: u16 = ui_key("LIVEEVENT_IsEventFinished");
    pub const LEADER_GAMERTAG: u16 = ui_key("LIVEEVENT_LeaderGamertag");
    pub const LEADER_SCORE: u16 = ui_key("LIVEEVENT_LeaderScore");
    pub const LEADERBOARD_ENABLED: u16 = ui_key("LIVEEVENT_LeaderboardEnabled");
    pub const LEADERBOARD_COMPACT: u16 = ui_key("LIVEEVENT_LeaderboardUseCompactState");
    pub const NEXT_BRACKET_EARNINGS: u16 = ui_key("LIVEEVENT_NextBracketEarnings");
    pub const NEXT_BRACKET_SCORE: u16 = ui_key("LIVEEVENT_NextBracketScore");
    pub const NEXT_BRACKET: u16 = ui_key("LIVEEVENT_NextBracket");
    pub const NUM_USERS: u16 = ui_key("LIVEEVENT_NumUsers");
    pub const POT_SIZE: u16 = ui_key("LIVEEVENT_PotSize");
    pub const USER_BEST: u16 = ui_key("LIVEEVENT_UserBest");
    pub const USER_BRACKET: u16 = ui_key("LIVEEVENT_UserBracket");
    pub const USER_POT_SHARE: u16 = ui_key("LIVEEVENT_UserPotShare");
    pub const CURRENT_SCORE: u16 = ui_key("LIVEEVENT_currentscore");
    pub const ENDED_WHILE_PAUSED: u16 = ui_key("LIVEEVENT_EndedWhilePaused");
    pub const POST_RESULT: u16 = ui_key("LIVEEVENT_postresult");
    pub const PREV_BEST: u16 = ui_key("LIVEEVENT_prevbest");
    pub const PREV_RANK: u16 = ui_key("LIVEEVENT_prevrank");
    pub const REMAINING_MS: u16 = ui_key("LIVEEVENT_remainingms");
    pub const SCORE_ID: u16 = ui_key("LIVEEVENT_scoreid");
    pub const PROJECTED_BRACKET: u16 = ui_key("LIVEEVENT_ProjectedCurrentRunBracketIndex");
    pub const POST_COMPLETED: u16 = ui_key("MODE_ispostcompleted");
    pub const POST_SUCCESSFUL: u16 = ui_key("MODE_ispostsuccessful");
    pub const IS_HEAD_TO_HEAD_ENABLED: u16 = ui_key("LIVEEVENT_IsHeadToHeadEnabled");
    pub const IS_HEAD_TO_HEAD_EVENT: u16 = ui_key("LIVEEVENT_IsHeadToHeadEvent");
    pub const IS_HEAD_TO_HEAD_HEAT_FINISHED: u16 = ui_key("LIVEEVENT_IsHeadToHeadHeatFinished");
    pub const HEAD_TO_HEAD_SERVER_STATE: u16 = ui_key("LIVEEVENT_HeadToHeadServerState");
    pub const SETTING_COUNT_DOWN_SPEED_H2H: u16 = ui_key("LIVEEVENT_DROPSCREEN_SettingCountDownSpeedH2H");
    pub const CREATE_H2H_EVENT: u16 = ui_key("LIVEEVENT_CreateH2HEvent");
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Expired { track: DropKey, event: EventId, pool: i64, players: u32 },
    DataChanged,
    EntryFilled { track: DropKey, event: EventId },
    EntryChanged { drop: u32, event: EventId },
    Brackets { event: EventId, brackets: Vec<BracketInfo> },
    BracketFell { event: EventId, from: u32, to: u32 },
    InfoUpdated { event: EventId, drop: u32 },
    EventGone { event: EventId },
    JoinResult(i32),
    CreateResult(i32),
    SelectedGlobeNode { event: EventId },
    LastCall { score: u32 },
    ShowResultsScreen,
    Busy(bool),
    Save,
    PlayerStateValue { index: u32, value: u32 },
    LeaderGhost { ghost: ssx_ridernet_proto::locker::ContentId, name: String },
    UploadGhost { score: u32, name: String },
    TrackStat { name: &'static str, n: u32 },
    HeatHold,
    HeatRelease,
    HeatGhosts(Vec<(ssx_ridernet_proto::EntityId, u32)>),
}

impl Message {
    pub fn reaches_ride(&self) -> bool {
        matches!(
            self,
            Self::PlayerStateValue { .. }
                | Self::LeaderGhost { .. }
                | Self::UploadGhost { .. }
                | Self::HeatHold
                | Self::HeatRelease
                | Self::HeatGhosts(_)
        )
    }
}

pub struct Parts<'a> {
    pub online: &'a mut dyn Online,
    pub values: &'a mut UiValues,
    pub profile: &'a mut Profile,
    pub notifications: &'a Notifications,
    pub me: Option<&'a SessionUser>,
    pub now: u32,
    pub drops: &'a mut dyn drops::UiDrops,
    pub loc: &'a mut Localization,
    pub event_mode: bool,
    pub friends: &'a crate::game::friends::Friends,
    pub wall: &'a mut crate::game::activity::wall::Wall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leader {
    pub name: String,
    pub ghost: Option<ssx_ridernet_proto::locker::ContentId>,
    pub score: u32,
}

impl Default for Leader {
    fn default() -> Self {
        Leader { name: String::new(), ghost: None, score: brackets::NONE }
    }
}

#[derive(Debug, Default)]
pub struct LiveEvents {
    pub cache: cache::EventCache,
    pub selected: drops::DropHandle,
    pub record: Option<cache::Entry>,
    pub leader: Leader,
    pub next: brackets::Next,
    pub timing: clock::Timing,
    pub game_state: i32,
    pub result: Option<run::RideResult>,
    pub create_state: i32,
    pub ready: bool,
    pub ended: bool,
    pub charge: bool,
    pub charge_latch: bool,
    pub in_event_level: bool,
    pub shown: bool,
    pub roster_rows: Vec<roster::RacerRow>,
    pub roster_installs: u64,
    pub roster_copies: u64,
    pub ending_notice: bool,
    pub notice: bool,
    pub paused: bool,
    pub joined_count: i32,
    pub clock_ms: u64,
    requests: run::Requests,
    pub ghost_task: ghost_task::GhostTask,
    owner_groups: Vec<crate::game::records::upload::OwnerGroup>,
    last_call_note: Option<crate::game::notifications::Subscription>,
    over_note: Option<crate::game::notifications::Subscription>,
    pub executable: ssx_physics::executable::Executable,
    pub heat: heat::Heat,
    pub held_brackets: Option<(EventId, Vec<ssx_ridernet_proto::liveevents::BracketInfo>)>,
    pub nis_ready_loop: bool,
    pub bigworld_enabled: bool,
    pub bigworld: bigworld::BigWorld,
    pub messages: Vec<Message>,
    pub notes: Vec<String>,
}

impl LiveEvents {
    pub fn frame(&mut self, p: &mut Parts<'_>, dt: f32) {
        self.clock_ms = self.clock_ms.saturating_add((f64::from(dt.max(0.0)) * 1000.0) as u64);
        let mut f = cache::Frame {
            online: &mut *p.online,
            now: p.now,
            dt,
            clock_ms: self.clock_ms,
            messages: &mut self.messages,
            notifications: p.notifications,
            drops: &mut *p.drops,
        };
        self.cache.tick(&mut f);
        self.cache.notifications(&mut self.messages);
        for b in std::mem::take(&mut self.cache.forwarded) {
            self.ridden_brackets(p, &b);
        }
        self.top_friends(p);
        self.event_expired(p);
        self.poll(p);
        self.ghost_task_frame(p);
        self.take_notes(p);
        self.heat_notes(p);
    }
}

impl LiveEvents {
    fn event_expired(&mut self, p: &mut Parts<'_>) {
        let record = self.event();
        for m in &self.messages {
            let Message::Expired { track, event, pool, players } = *m else { continue };
            if !self.in_event_level && p.event_mode && players > 0 && pool > 0 {
                let pot = p.loc.currency(pool, true);
                // PORT(choice): a drop without a title key (no `ui_drop` of `TRCK`, or none of its `ge_drop`) shows an
                // empty name: the console read the key from the zeroed default record (0x82365400 → 0x82EAA0D8), a null
                // pointer that the localisation's lookup 0x8256A878 reads through; `TRCK` comes from the service, so it
                // is checked here.
                let drop = p.drops.title(track.0).map(|key| p.loc.text(key)).unwrap_or_default();
                let riders = p.loc.abbreviated_int(players);
                let text = p.loc.text("TXT_GLOBAL_EVENT_END_MESSAGE");
                let args = [FormatArg::Str(&pot), FormatArg::Str(&drop), FormatArg::Str(&riders)];
                p.values.set_str(ui::ENDED_MESSAGE, format_positional(&text, &args));
            }
            if self.in_event_level && p.event_mode && record == Some(event) {
                p.values.set_bool(ui::IS_EVENT_FINISHED, true);
            }
        }
    }

    fn top_friends(&mut self, p: &mut Parts<'_>) {
        let Some(record) = self.record.as_ref() else { return };
        for m in &self.messages {
            if let Message::Brackets { event, brackets } = m
                && *event == record.event
            {
                top_friends::publish(p.values, p.loc, &p.friends.names, record, Some(brackets));
            }
        }
    }
}
