use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{
    AccountName, DropKey, Empty, EntityId, Invalid, Reason, Validate, check_all, check_len, check_max, check_name,
    check_text, check_unique, invalid,
};
use crate::locker::{ContentId, GhostRef, check_ghost_ref};

pub const TIMEOUT_MS: u32 = 10_000;

pub const MAX_QUERY_TRACKS: usize = 265;
// PORT(choice): at most 256 events: the game's event cache and globe lists have no cap of their own (0x82416878 adds one
// entry per element, with no count cap), so the service bounds its answer. EA's server chose its own count.
pub const MAX_EVENTS: usize = 256;
// PORT(choice): at most 16 brackets: the bracket lists (CALC.BRKS, BLST) have no decoded cap; the game builds one UI row
// per bracket (0x8241D800, lists 0x19E / 0x19F). The service's bracket split is its own; EA's server had its own.
pub const MAX_BRACKETS: usize = 16;
// PORT(choice): at most 32 bytes: a custom event is named after its creator (CreateEventRequest NAME is "%s" of the
// creator's name, at most 16 bytes; 0x8242B098), a public event by the service. EA's server named its own events.
pub const MAX_EVENT_NAME_BYTES: usize = 32;
// PORT(choice): at most 64 bytes of ASCII letters, digits, '_', '-' and '.': the game formats ICON and BBRD into the
// text of TXT_URL_IMAGE (0x8201C8F4) with FUN_82FFD670 (0x82414498), and the custom events' id is "default"
// (0x82137A50). The names are the service's; EA's server had its own.
pub const MAX_PRESENTATION_BYTES: usize = 64;

pub const CREATE_DURATIONS_MS: [u32; 9] =
    [600_000, 1_200_000, 1_800_000, 3_600_000, 10_800_000, 43_200_000, 86_400_000, 259_200_000, 604_800_000];
pub const MAX_CREATE_FEE: i32 = 1_000_000;
pub const MAX_GEAR_LEVEL: u8 = 10;

// PORT(choice): COST 0 to 0x7FFFFFFF, an amount of credits: 0x8242D6D0 takes min(bank, COST) from the bank when COST is
// above 0 (0x8242DC8C-0x8242DD1C: `cmpwi`/`ble`, `subf.`, `neg`) through Profile_AddCredits' 32-bit int (0x824A9DF8),
// and the drop screen shows it in an int (UI 0x191, 0x8239FE40 at 0x82427458). The console stored COST as an int32
// (cache +0x230) and showed a negative one as it came.
pub const MAX_RIDE_COST: i32 = i32::MAX;
// PORT(choice): EFEE 0 to MAX_CREATE_FEE (1 000 000), the creator's own range: every custom event's fee is the
// creator's, at most min(bank, 1 000 000) (0x82607040). The game takes the fee whole: the create's answer hands the
// negated int to Profile_AddCredits (0x8242A5A4-0x8242A5E4: `cmpwi`/`ble`, `neg`), which empties the bank at most but
// adds the whole amount to LifetimeSpending (stat 44); a join adds it to EventDropCost_Track by the stats' unsigned
// saturating add (0x8242A144-0x8242A154; 0x82587F10), whose 1 000 000 awards globalevents_badge_10_gold
// (stats/awards.lua), and writes it to the joined post's uint32 EFEE (0x8245DDF8). A negative fee would add its 32
// bits there. The console tested only EFEE > 0 and took the server's fee.
pub const MAX_ENTRY_FEE: i32 = MAX_CREATE_FEE;
// PORT(choice): POOL 0 to 0x7FFFFFFF: the pot is paid out through the brackets' pots (BracketInfo.BPOT, uint32 a
// player), each pay credited as Profile_AddCredits' (0x824A9DF8) 32-bit int, where a word above 0x7FFFFFFF would be a
// charge (the port's balance itself has no cap). The console kept POOL as an int64 (cache +0x240) and showed it with
// its 64-bit setter (0x8239FED8 at 0x8241D510), a negative one as it came.
pub const MAX_POOL: i64 = i32::MAX as i64;
// PORT(choice): PCNT at most 0x7FFFFFFF: the drop screen shows it in an int (UI 0x178, NumUsers: 0x823A00D0 at
// 0x8241D538), where a larger count reads as a negative one. The console stored the uint32 (cache +0x248) and showed
// the server's count's 32 bits.
pub const MAX_PLAYERS: u32 = i32::MAX.unsigned_abs();

pub const CREATE_EVENT_TYPE: i32 = 5;
pub const CREATE_MATT: i16 = 0x7FFF;
pub const CREATE_PRESENTATION: &str = "default";
pub const CREATE_BILLING_WINNER_TAKES_ALL: &str = "winnertakeall";
pub const CREATE_BILLING_DEFAULT: &str = "default";

define_command! {
    CreateEvent: LiveEvents "liveevents", 1 "createEvent",
    CreateEventRequest => CreateEventResponse,
    request 512, response 2_048, timeout TIMEOUT_MS
}

define_command! {
    JoinEvent: LiveEvents "liveevents", 3 "joinEvent",
    EventRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    StartCompeting: LiveEvents "liveevents", 4 "startCompeting",
    StartCompetingRequest => CompetingState,
    request 128, response 8_192, timeout TIMEOUT_MS
}

define_command! {
    EndCompeting: LiveEvents "liveevents", 5 "endCompeting",
    EventRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    PostResult: LiveEvents "liveevents", 6 "postResult",
    PostResultRequest => CompetingState,
    request 128, response 8_192, timeout TIMEOUT_MS
}

define_command! {
    SubscribeBrackets: LiveEvents "liveevents", 8 "subscribeBrackets",
    EventRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    UnsubscribeBrackets: LiveEvents "liveevents", 9 "unsubscribeBrackets",
    EventRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    SubscribeEventInfo: LiveEvents "liveevents", 10 "subscribeEventInfo",
    EventRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    UnsubscribeEventInfo: LiveEvents "liveevents", 11 "unsubscribeEventInfo",
    EventRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    TimingPing: LiveEvents "liveevents", 30 "timingPing",
    EventRequest => TimingPingResponse,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    QueryPublicEvents: LiveEvents "liveevents", 31 "queryPublicEvents",
    QueryPublicEventsRequest => PublicEvents,
    request 4_096, response 262_144, timeout TIMEOUT_MS
}

define_command! {
    QueryEvent: LiveEvents "liveevents", 32 "queryEvent",
    EventRequest => EventData,
    request 64, response 1_024, timeout TIMEOUT_MS
}

define_command! {
    GetPresentationInformation: LiveEvents "liveevents", 33 "getPresentationInformation",
    PresentationRequest => Presentation,
    request 128, response 512, timeout TIMEOUT_MS
}

// PORT(choice): the service assigns event ids from 1 to u32::MAX: EID is a uint32 whose TDF default is 0 (no event). The
// console had the ids of EA's LiveEvents server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct EventId(u32);

impl EventId {
    pub const fn new(value: u32) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for EventId {
    type Error = &'static str;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or("an event id is 1 to 4294967295")
    }
}

impl From<EventId> for u32 {
    fn from(id: EventId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventRequest {
    pub event: EventId,
}

impl Validate for EventRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreId {
    Time = 0,
    Views = 1,
    Descended = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    Ascending = 0,
    Descending = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WinCondition {
    pub score: ScoreId,
    pub sort: SortOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Network {
    Friends = 0,
    FriendsOfFriends = 1,
    Everyone = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventSetting {
    DisallowWingsuit,
    DisallowIceAxe,
    DisallowArmour,
    DisallowThermal,
    DisallowOxygen,
    DisallowHeadLamp,
    DisallowPulseGoggles,
    #[serde(rename = "unk_0080")]
    Unk0080,
    #[serde(rename = "unk_0100")]
    Unk0100,
    #[serde(rename = "unk_0200")]
    Unk0200,
    HideLeaderGhost,
    HideLeaderboard,
    DisallowRewind,
    WinnerTakeAll,
    HeadToHead,
}

impl EventSetting {
    pub const ALL: [Self; 15] = [
        Self::DisallowWingsuit,
        Self::DisallowIceAxe,
        Self::DisallowArmour,
        Self::DisallowThermal,
        Self::DisallowOxygen,
        Self::DisallowHeadLamp,
        Self::DisallowPulseGoggles,
        Self::Unk0080,
        Self::Unk0100,
        Self::Unk0200,
        Self::HideLeaderGhost,
        Self::HideLeaderboard,
        Self::DisallowRewind,
        Self::WinnerTakeAll,
        Self::HeadToHead,
    ];

    pub const fn bit(self) -> u32 {
        match self {
            Self::DisallowWingsuit => 0x0001,
            Self::DisallowIceAxe => 0x0002,
            Self::DisallowArmour => 0x0004,
            Self::DisallowThermal => 0x0008,
            Self::DisallowOxygen => 0x0010,
            Self::DisallowHeadLamp => 0x0020,
            Self::DisallowPulseGoggles => 0x0040,
            Self::Unk0080 => 0x0080,
            Self::Unk0100 => 0x0100,
            Self::Unk0200 => 0x0200,
            Self::HideLeaderGhost => 0x0800,
            Self::HideLeaderboard => 0x1000,
            Self::DisallowRewind => 0x4000,
            Self::WinnerTakeAll => 0x8000,
            Self::HeadToHead => 0x20000,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EventSettings(pub Vec<EventSetting>);

impl EventSettings {
    pub fn bits(&self) -> u32 {
        self.0.iter().fold(0, |bits, setting| bits | setting.bit())
    }

    pub fn from_bits(bits: u32) -> Result<Self, u32> {
        let settings: Vec<EventSetting> =
            EventSetting::ALL.into_iter().filter(|setting| bits & setting.bit() != 0).collect();
        let known = settings.iter().fold(0, |known, setting| known | setting.bit());
        if bits == known { Ok(Self(settings)) } else { Err(bits & !known) }
    }

    pub fn contains(&self, setting: EventSetting) -> bool {
        self.0.contains(&setting)
    }
}

impl Validate for EventSettings {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("settings", &self.0, EventSetting::ALL.len())?;
        check_unique("settings", &self.0)
    }
}

// PORT(choice): NAME (string @0x24, "%s" of the creator's name, FUN_8289E718) is not carried: the service names the
// event after the signed-in account instead of a name the client claims. The console sent the gamertag and EA's server
// took it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateEventRequest {
    pub settings: EventSettings,
    pub win: WinCondition,
    pub track: DropKey,
    pub duration_ms: u32,
    pub entry_fee: i32,
    pub max_gear_level: u8,
    pub network: Network,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub countdown_speed: Option<u8>,
}

pub const CREATE_DISALLOW_GEAR: [EventSetting; 6] = [
    EventSetting::DisallowIceAxe,
    EventSetting::DisallowArmour,
    EventSetting::DisallowThermal,
    EventSetting::DisallowOxygen,
    EventSetting::DisallowHeadLamp,
    EventSetting::DisallowPulseGoggles,
];

const CREATE_SETTINGS: [EventSetting; 8] = [
    EventSetting::DisallowWingsuit,
    EventSetting::Unk0080,
    EventSetting::Unk0100,
    EventSetting::Unk0200,
    EventSetting::HideLeaderGhost,
    EventSetting::HideLeaderboard,
    EventSetting::DisallowRewind,
    EventSetting::WinnerTakeAll,
];

impl CreateEventRequest {
    pub fn of_tu302(&self) -> bool {
        self.countdown_speed.is_some()
            || self.settings.contains(EventSetting::HeadToHead)
            || CREATE_DISALLOW_GEAR.iter().any(|s| self.settings.contains(*s))
    }

    pub fn billing(&self) -> &'static str {
        if self.settings.contains(EventSetting::WinnerTakeAll) {
            CREATE_BILLING_WINNER_TAKES_ALL
        } else {
            CREATE_BILLING_DEFAULT
        }
    }
}

impl Validate for CreateEventRequest {
    fn validate(&self) -> Result<(), Invalid> {
        self.settings.validate()?;
        let tu302 = |s: &EventSetting| *s == EventSetting::HeadToHead || CREATE_DISALLOW_GEAR.contains(s);
        if self.settings.0.iter().any(|setting| !CREATE_SETTINGS.contains(setting) && !tu302(setting)) {
            return Err(invalid("settings", Reason::Inconsistent("a setting the creator does not send")));
        }
        let gear = CREATE_DISALLOW_GEAR.iter().filter(|s| self.settings.contains(**s)).count();
        if gear != 0 && gear != CREATE_DISALLOW_GEAR.len() {
            return Err(invalid("settings", Reason::Inconsistent("not all of the gear bits")));
        }
        if self.of_tu302() && self.countdown_speed.is_none() {
            return Err(invalid("countdown_speed", Reason::Inconsistent("3.02's creator always sends it")));
        }
        let normal = crate::heat::CountdownSpeed::Normal.value();
        if !self.settings.contains(EventSetting::HeadToHead)
            && self.countdown_speed.is_some_and(|s| u32::from(s) != normal)
        {
            return Err(invalid("countdown_speed", Reason::Inconsistent("set only for a head-to-head event")));
        }
        let (sort, group) = match self.win.score {
            ScoreId::Time => (SortOrder::Ascending, EventSetting::Unk0100),
            ScoreId::Views => (SortOrder::Descending, EventSetting::Unk0100),
            ScoreId::Descended => (SortOrder::Descending, EventSetting::Unk0200),
        };
        if self.win.sort != sort {
            return Err(invalid("win.sort", Reason::Inconsistent("not the creator's sort for this score")));
        }
        let other = if group == EventSetting::Unk0100 { EventSetting::Unk0200 } else { EventSetting::Unk0100 };
        if !self.settings.contains(EventSetting::Unk0080)
            || !self.settings.contains(group)
            || self.settings.contains(other)
        {
            return Err(invalid("settings", Reason::Inconsistent("not the creator's bits for this score")));
        }
        if !CREATE_DURATIONS_MS.contains(&self.duration_ms) {
            return Err(invalid("duration_ms", Reason::OutOfRange));
        }
        if !(0..=MAX_CREATE_FEE).contains(&self.entry_fee) {
            return Err(invalid("entry_fee", Reason::OutOfRange));
        }
        check_max("max_gear_level", u64::from(self.max_gear_level), u64::from(MAX_GEAR_LEVEL))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateEventResponse {
    pub event: EventData,
    pub joined: bool,
}

impl Validate for CreateEventResponse {
    fn validate(&self) -> Result<(), Invalid> {
        self.event.validate()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventData {
    pub event: EventId,
    pub name: String,
    pub settings: EventSettings,
    pub win: WinCondition,
    pub track: DropKey,
    pub duration_ms: u32,
    pub ride_cost: i32,
    pub entry_fee: i32,
    pub unk_matt: i16,
    pub presentation: String,
    pub max_gear_level: u8,
    pub network: Network,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub countdown_speed: Option<crate::heat::CountdownSpeed>,
    pub pool: i64,
    pub players: u32,
    pub ends_at: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h2h_members: Option<u32>,
}

fn check_presentation(field: &'static str, value: &str) -> Result<(), Invalid> {
    check_name(field, value, MAX_PRESENTATION_BYTES)?;
    if value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')) {
        Ok(())
    } else {
        Err(invalid(field, Reason::Inconsistent("a character outside A-Z a-z 0-9 _ - .")))
    }
}

fn check_amount(field: &'static str, value: i64, max: i64) -> Result<(), Invalid> {
    if (0..=max).contains(&value) { Ok(()) } else { Err(invalid(field, Reason::OutOfRange)) }
}

pub(crate) fn check_pool(field: &'static str, pool: i64) -> Result<(), Invalid> {
    check_amount(field, pool, MAX_POOL)
}

pub(crate) fn check_players(field: &'static str, players: u32) -> Result<(), Invalid> {
    check_max(field, u64::from(players), u64::from(MAX_PLAYERS))
}

impl Validate for EventData {
    fn validate(&self) -> Result<(), Invalid> {
        check_text("name", &self.name, MAX_EVENT_NAME_BYTES)?;
        self.settings.validate()?;
        check_presentation("presentation", &self.presentation)?;
        check_max("max_gear_level", u64::from(self.max_gear_level), u64::from(MAX_GEAR_LEVEL))?;
        check_amount("ride_cost", i64::from(self.ride_cost), i64::from(MAX_RIDE_COST))?;
        check_amount("entry_fee", i64::from(self.entry_fee), i64::from(MAX_ENTRY_FEE))?;
        check_pool("pool", self.pool)?;
        check_players("players", self.players)?;
        self.h2h_members.map_or(Ok(()), |n| check_players("h2h_members", n))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartCompetingRequest {
    pub event: EventId,
    pub unk_res: bool,
}

impl Validate for StartCompetingRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostResultRequest {
    pub event: EventId,
    pub score: u32,
    pub unk_flag: bool,
    pub ghost: GhostRef,
}

impl Validate for PostResultRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_ghost_ref("ghost", self.ghost)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompetingState {
    pub pool: i64,
    pub players: u32,
    pub brackets: Vec<BracketInfo>,
    pub ends_at: u32,
    pub user: EventUserData,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h2h_members: Option<u32>,
}

impl Validate for CompetingState {
    fn validate(&self) -> Result<(), Invalid> {
        check_pool("pool", self.pool)?;
        check_players("players", self.players)?;
        self.h2h_members.map_or(Ok(()), |n| check_players("h2h_members", n))?;
        check_all("brackets", &self.brackets, MAX_BRACKETS)?;
        self.user.validate()?;
        match self.user.bracket {
            Some(index) if usize::try_from(index).map_or(true, |index| index >= self.brackets.len()) => {
                Err(invalid("user.bracket", Reason::Inconsistent("no such bracket")))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventUserData {
    pub best_score: Option<u32>,
    pub share: u32,
    pub bracket: Option<u32>,
    pub joined: bool,
    pub unk_natt: i16,
}

fn check_present(field: &'static str, value: Option<u32>) -> Result<(), Invalid> {
    if value == Some(u32::MAX) {
        return Err(invalid(field, Reason::Inconsistent("0xFFFFFFFF is the absent value")));
    }
    Ok(())
}

impl Validate for EventUserData {
    fn validate(&self) -> Result<(), Invalid> {
        check_present("user.best_score", self.best_score)?;
        check_present("user.bracket", self.bracket)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BracketInfo {
    pub pot: u32,
    pub top: BracketPlayer,
    pub bottom: BracketPlayer,
}

impl Validate for BracketInfo {
    fn validate(&self) -> Result<(), Invalid> {
        check_present("brackets.top.score", self.top.score)?;
        check_present("brackets.bottom.score", self.bottom.score)?;
        check_named("brackets.top.account", &self.top)?;
        check_named("brackets.bottom.account", &self.bottom)
    }
}

fn check_named(field: &'static str, player: &BracketPlayer) -> Result<(), Invalid> {
    if player.account.is_some() && player.name.is_none() {
        return Err(invalid(field, Reason::Inconsistent("an account without its name")));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BracketPlayer {
    pub name: Option<AccountName>,
    pub ghost: Option<ContentId>,
    pub score: Option<u32>,
    // PORT(choice): the row carries the named player's account id, which the results screens' card acts on (a friend
    // request by id, as the friends page's and the wall's): the shown names are Keycloak's preferred_username cut to
    // 16 bytes (AccountName), and only the id is one account each. The console's BracketPlayerInfo (descriptor
    // 0x82137D14) has three fields, NAME (string @0x08), GHST (int32 @0x14) and SCRE (uint32 @0x18); its card was the
    // Xbox guide's for the gamertag NAME (message 0x6E033C40, 0x82385650), one account each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<EntityId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimingPingResponse {
    pub remaining_ms: u32,
}

impl Validate for TimingPingResponse {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueryPublicEventsRequest {
    pub tracks: Vec<DropKey>,
}

impl Validate for QueryPublicEventsRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if self.tracks.is_empty() {
            return Err(invalid("tracks", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("tracks", &self.tracks, MAX_QUERY_TRACKS)?;
        check_unique("tracks", &self.tracks)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicEvents {
    pub events: Vec<EventData>,
}

impl Validate for PublicEvents {
    fn validate(&self) -> Result<(), Invalid> {
        check_all("events", &self.events, MAX_EVENTS)?;
        let ids: Vec<EventId> = self.events.iter().map(|event| event.event).collect();
        check_unique("events.event", &ids)
    }
}

impl PublicEvents {
    // PORT(choice): an answer with an event on a drop the query did not name is refused whole: 0x82416878 erases each
    // record's TRCK from the wanted set (+0x9A634) and adds an entry for it with no check of the drop, and the expiry
    // (0x82417E68) puts an expired public entry's drop into the set; drops nobody asked for would grow the set past
    // the query's MAX_QUERY_TRACKS. The console took every record EA's server sent.
    pub fn answers(&self, request: &QueryPublicEventsRequest) -> Result<(), Invalid> {
        if self.events.iter().all(|event| request.tracks.contains(&event.track)) {
            Ok(())
        } else {
            Err(invalid("events.track", Reason::Inconsistent("a drop the query did not name")))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentationRequest {
    pub id: String,
}

impl Validate for PresentationRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_presentation("id", &self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presentation {
    pub id: String,
    pub icon: String,
    pub billboard: String,
}

impl Validate for Presentation {
    fn validate(&self) -> Result<(), Invalid> {
        check_presentation("id", &self.id)?;
        check_presentation("icon", &self.icon)?;
        check_presentation("billboard", &self.billboard)
    }
}

impl Presentation {
    pub fn answers(&self, request: &PresentationRequest) -> Result<(), Invalid> {
        if self.id == request.id { Ok(()) } else { Err(invalid("id", Reason::Inconsistent("not the asked id"))) }
    }
}
