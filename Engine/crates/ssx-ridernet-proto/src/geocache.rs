pub mod value;

use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{
    AccountName, Empty, EntityId, Invalid, Reason, Validate, check_all, check_finite, check_len, check_max, check_name,
    check_unique, invalid,
};

pub const TIMEOUT_MS: u32 = 10_000;

pub const MAX_FLAGS: usize = 99;
// PORT(choice): at most 32 records: a drop shows at most MFDT tags (the client's default 25, manager+0xBDD0) and asks
// for MFTC − n others (NUMB), both counts the service's to send; an honest service keeps them within this bound. EA's
// server chose its own counts.
pub const MAX_RECORDS: usize = 32;
// PORT(choice): at most 128 records: the friends' answer fills the cache +0xBCAC for every drop (0x82443698) with no
// cap of its own. EA's server chose its own count.
pub const MAX_FRIEND_RECORDS: usize = 128;
// PORT(choice): at most 100 ids: CLST has no decoded cap (one id per owned geotag item, 0x82446C60; the offline
// queue +8 drained at state 6). The console's inventory decided; the service bounds it.
pub const MAX_ITEMS: usize = 100;
// PORT(choice): at most 32 sponsors: SPON has no decoded cap; the service's sponsors are its own. EA's server had its
// own list.
pub const MAX_SPONSORS: usize = 32;
// PORT(choice): at most 32 levels of at most 8 qualities: RWRD and QLDL have no decoded cap; the game indexes them by
// level (an item's or the rider's) and by rarity (FUN_82443C38). EA's server had its own tables.
pub const MAX_REWARD_LEVELS: usize = 32;
/// The qualities of one reward level (`RewardLevelData.QLDL`); the PORT(choice) above.
pub const MAX_QUALITIES: usize = 8;
// PORT(choice): at most 64 bytes of ASCII letters, digits, '_', '-' and '.': the game hands BURL to the placed tag's
// GeoCache component (slot +0x2C, 0x824496CC); in the port it names a banner the service serves, never an address of
// another host. EA's server sent its own URLs.
pub const MAX_BANNER_BYTES: usize = 64;

define_command! {
    SetGeoCacheData: GeoCache "geocache", 1 "SetGeoCacheData",
    PlaceRequest => Empty,
    request 8_192, response 64, timeout TIMEOUT_MS
}

define_command! {
    AddGeoCacheRecord: GeoCache "geocache", 2 "AddGeoCacheRecord",
    ItemsRequest => Empty,
    request 2_048, response 64, timeout TIMEOUT_MS
}

define_command! {
    DeleteGeoCacheRecord: GeoCache "geocache", 3 "DeleteGeoCacheRecord",
    ItemsRequest => Empty,
    request 2_048, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetGeoCacheData: GeoCache "geocache", 10 "GetGeoCacheData",
    DropTagsRequest => GeoCacheList,
    request 256, response 262_144, timeout TIMEOUT_MS
}

define_command! {
    GetFriendsGeoCacheData: GeoCache "geocache", 11 "GetFriendsGeoCacheData",
    Empty => FriendsGeoCacheList,
    request 64, response 1_048_576, timeout TIMEOUT_MS
}

define_command! {
    GetUserGeoCacheData: GeoCache "geocache", 12 "GetUserGeoCacheData",
    UserTagsRequest => GeoCacheList,
    request 256, response 262_144, timeout TIMEOUT_MS
}

define_command! {
    GeoCacheDisplayed: GeoCache "geocache", 20 "GeoCacheDisplayed",
    RecordIds => Empty,
    request 2_048, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetGeoCacheUpdates: GeoCache "geocache", 21 "GetGeoCacheUpdates",
    Empty => GeoCacheUpdates,
    request 64, response 1_048_576, timeout TIMEOUT_MS
}

define_command! {
    DeleteGeoCache: GeoCache "geocache", 22 "DeleteGeoCache",
    GeoCacheIds => GeoCacheIds,
    request 2_048, response 2_048, timeout TIMEOUT_MS
}

define_command! {
    GeoCacheCollected: GeoCache "geocache", 23 "GeoCacheCollected",
    RecordIds => GeoCacheIds,
    request 2_048, response 2_048, timeout TIMEOUT_MS
}

define_command! {
    GetGeoCacheConfig: GeoCache "geocache", 24 "GetGeoCacheConfig",
    Empty => GeoCacheConfig,
    request 64, response 65_536, timeout TIMEOUT_MS
}

// PORT(choice): the service assigns geotag ids from 1: 0 is the empty slot of the save's collected-tag table (chunk 5,
// GeotagDb_Load 0x82505AC8 ignores zero keys). The console had the ids of EA's GeoCache server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct GeoCacheId(u64);

impl GeoCacheId {
    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 { None } else { Some(Self(value)) }
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for GeoCacheId {
    type Error = &'static str;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value).ok_or("a geotag id is not 0")
    }
}

impl From<GeoCacheId> for u64 {
    fn from(id: GeoCacheId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeoCacheType {
    Normal = 0,
    Sponsored = 1,
    Tombstone = 2,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flag {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Validate for Flag {
    fn validate(&self) -> Result<(), Invalid> {
        check_finite("flags.x", self.x)?;
        check_finite("flags.y", self.y)?;
        check_finite("flags.z", self.z)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoCacheGroup {
    pub kind: GeoCacheType,
    pub track_key: u32,
    pub drop_id: u32,
    pub option_1: u32,
    pub option_2: u32,
    pub flags: Vec<Flag>,
    pub equipment: Option<u32>,
}

impl Validate for GeoCacheGroup {
    fn validate(&self) -> Result<(), Invalid> {
        if self.flags.is_empty() {
            return Err(invalid("flags", Reason::TooFew { min: 1, got: 0 }));
        }
        check_all("flags", &self.flags, MAX_FLAGS)?;
        if self.equipment == Some(u32::MAX) {
            return Err(invalid("equipment", Reason::Inconsistent("0xFFFFFFFF is the absent value")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceRequest {
    pub group: GeoCacheGroup,
}

impl Validate for PlaceRequest {
    fn validate(&self) -> Result<(), Invalid> {
        self.group.validate()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemsRequest {
    pub items: Vec<u32>,
}

impl Validate for ItemsRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if self.items.is_empty() {
            return Err(invalid("items", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("items", &self.items, MAX_ITEMS)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum DropTagsRequest {
    Normal { track_key: u32, count: u32 },
    Sponsored { track_key: u32, count: u32 },
    Tombstone { track_key: u32, item: u32, min_distance: u32, max_distance: u32, exclude_self: bool },
}

impl Validate for DropTagsRequest {
    fn validate(&self) -> Result<(), Invalid> {
        match *self {
            Self::Normal { count, .. } | Self::Sponsored { count, .. } => {
                check_max("count", u64::from(count), MAX_RECORDS as u64)
            }
            Self::Tombstone { min_distance, max_distance, .. } => check_band(min_distance, max_distance),
        }
    }
}

fn check_band(min: u32, max: u32) -> Result<(), Invalid> {
    if min > max {
        return Err(invalid("min_distance", Reason::Inconsistent("above max_distance")));
    }
    Ok(())
}

// PORT(choice): BLID (int64 @0x10, the player's own id from FUN_8244C7B0) is not carried: the service answers for the
// signed-in account, so no request names another account. The console sent its own id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserTagsRequest {
    pub track_key: u32,
    pub item: u32,
    pub min_distance: u32,
    pub max_distance: u32,
}

impl Validate for UserTagsRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_band(self.min_distance, self.max_distance)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordIds {
    pub ids: Vec<GeoCacheId>,
}

impl Validate for RecordIds {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("ids", &self.ids, MAX_RECORDS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoCacheIds {
    pub ids: Vec<GeoCacheId>,
}

impl Validate for GeoCacheIds {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("ids", &self.ids, MAX_RECORDS)?;
        check_unique("ids", &self.ids)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoCacheData {
    pub id: GeoCacheId,
    pub owner: EntityId,
    pub owner_name: AccountName,
    pub collector: Option<EntityId>,
    pub collector_name: Option<AccountName>,
    pub group: GeoCacheGroup,
    pub displayed: u32,
    pub created_at: i64,
    pub collected_at: Option<i64>,
    pub age_s: i64,
}

const MAX_AGE_S: i64 = i64::MAX / 1000;

impl Validate for GeoCacheData {
    fn validate(&self) -> Result<(), Invalid> {
        self.group.validate()?;
        if self.created_at < 0 {
            return Err(invalid("created_at", Reason::OutOfRange));
        }
        match self.collected_at {
            Some(at) if at <= 0 => return Err(invalid("collected_at", Reason::OutOfRange)),
            Some(at) if at < self.created_at => {
                return Err(invalid("collected_at", Reason::Inconsistent("before created_at")));
            }
            _ => {}
        }
        if !(0..=MAX_AGE_S).contains(&self.age_s) {
            return Err(invalid("age_s", Reason::OutOfRange));
        }
        if self.collector.is_some() != self.collector_name.is_some() {
            return Err(invalid("collector_name", Reason::Inconsistent("a collector without a name or the reverse")));
        }
        Ok(())
    }
}

fn check_records(field: &'static str, records: &[GeoCacheData], max: usize) -> Result<(), Invalid> {
    check_all(field, records, max)?;
    let ids: Vec<GeoCacheId> = records.iter().map(|record| record.id).collect();
    check_unique(field, &ids)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoCacheList {
    pub records: Vec<GeoCacheData>,
}

impl Validate for GeoCacheList {
    fn validate(&self) -> Result<(), Invalid> {
        check_records("records", &self.records, MAX_RECORDS)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FriendsGeoCacheList {
    pub records: Vec<GeoCacheData>,
}

impl Validate for FriendsGeoCacheList {
    fn validate(&self) -> Result<(), Invalid> {
        check_records("records", &self.records, MAX_FRIEND_RECORDS)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoCacheUpdates {
    pub collected: Vec<GeoCacheData>,
    pub expired: Vec<GeoCacheData>,
    pub active: Vec<GeoCacheData>,
    pub tombstones: Vec<GeoCacheData>,
    pub items: Vec<u32>,
}

impl Validate for GeoCacheUpdates {
    fn validate(&self) -> Result<(), Invalid> {
        check_records("collected", &self.collected, MAX_RECORDS)?;
        check_records("expired", &self.expired, MAX_RECORDS)?;
        check_records("active", &self.active, MAX_RECORDS)?;
        check_records("tombstones", &self.tombstones, MAX_RECORDS)?;
        check_len("items", &self.items, MAX_ITEMS)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeoCacheConfig {
    pub constants: Constants,
    pub types: Vec<TypeData>,
    pub sponsors: Vec<Sponsor>,
    pub reward_levels: Vec<RewardLevel>,
}

const TYPE_COUNT: usize = 3;

impl Validate for GeoCacheConfig {
    fn validate(&self) -> Result<(), Invalid> {
        self.constants.validate()?;
        if self.types.len() != TYPE_COUNT {
            return Err(invalid("types", Reason::Inconsistent("not one entry per type")));
        }
        check_all("sponsors", &self.sponsors, MAX_SPONSORS)?;
        let ids: Vec<u32> = self.sponsors.iter().map(|sponsor| sponsor.id).collect();
        check_unique("sponsors.id", &ids)?;
        check_all("reward_levels", &self.reward_levels, MAX_REWARD_LEVELS)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constants {
    pub max_flags: u32,
    pub max_drop_tags: u32,
    pub max_shown_tags: u32,
    pub spacing_m: u32,
    pub priority_window_ms: u32,
    pub min_rider_level: u32,
}

impl Validate for Constants {
    fn validate(&self) -> Result<(), Invalid> {
        if self.max_flags == 0 {
            return Err(invalid("constants.max_flags", Reason::OutOfRange));
        }
        check_max("constants.max_flags", u64::from(self.max_flags), MAX_FLAGS as u64)?;
        check_max("constants.max_drop_tags", u64::from(self.max_drop_tags), MAX_RECORDS as u64)?;
        check_max("constants.max_shown_tags", u64::from(self.max_shown_tags), MAX_RECORDS as u64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeData {
    pub lifetime_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sponsor {
    pub id: u32,
    pub banner: String,
    pub banner_width: u16,
    pub banner_height: u16,
    pub lifetime_ms: u64,
    pub reward: f32,
}

impl Validate for Sponsor {
    fn validate(&self) -> Result<(), Invalid> {
        check_name("sponsors.banner", &self.banner, MAX_BANNER_BYTES)?;
        if !self.banner.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')) {
            return Err(invalid("sponsors.banner", Reason::Inconsistent("a character outside A-Z a-z 0-9 _ - .")));
        }
        check_finite("sponsors.reward", self.reward)?;
        if self.reward < 0.0 {
            return Err(invalid("sponsors.reward", Reason::OutOfRange));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RewardLevel {
    pub qualities: Vec<Quality>,
}

impl Validate for RewardLevel {
    fn validate(&self) -> Result<(), Invalid> {
        if self.qualities.is_empty() {
            return Err(invalid("reward_levels.qualities", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("reward_levels.qualities", &self.qualities, MAX_QUALITIES)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    pub placement_bonus: u32,
    pub price: u32,
    pub finder_per_hour: u32,
    pub owner_per_hour: u32,
    pub expiry_bonus: u32,
}

impl Validate for Quality {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

impl Validate for TypeData {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}
