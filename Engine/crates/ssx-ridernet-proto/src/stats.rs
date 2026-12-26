use serde::{Deserialize, Serialize};

use crate::association::MAX_FRIENDS;
use crate::command::define_command;
use crate::common::{
    DropKey, Empty, EntityId, Invalid, Reason, Validate, check_all, check_len, check_name, check_text, check_unique,
    invalid,
};

pub const STAT_GROUP: &str = "explore_stats";
pub const KEY_SCOPE: &str = "track";

pub const TIMEOUT_MS: u32 = 10_000;

pub const MAX_ENTITIES: usize = MAX_FRIENDS + 1;

// PORT(choice): at most 32 columns, a bound on a hostile answer: the game asks four columns by name (score, ghostid,
// score_modified_time, equip_wall_id; 0x8289E4D8) and sizes its name map by the answer's count (0x824FC128), with no
// limit of its own.
pub const MAX_COLUMNS: usize = 32;
// PORT(choice): at most 64 bytes, a bound on a hostile answer: StatDescSummary NAME is a TDF string without a decoded
// buffer; the longest name the game asks for is score_modified_time (19 bytes, 0x82101A50).
pub const MAX_COLUMN_NAME_BYTES: usize = 64;
// PORT(choice): at most 32 bytes, a bound on a hostile answer: EntityStats STAT is a list of strings without a decoded
// buffer; the game parses each as a decimal integer with the CRT's 64-bit strtoull / strtoll (0x82FF0CF0), at most 20
// digits and a sign.
pub const MAX_VALUE_BYTES: usize = 32;

define_command! {
    GetKeyScopesMap: Stats "stats", 15 "getKeyScopesMap",
    Empty => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetStatGroup: Stats "stats", 4 "getStatGroup",
    Empty => StatGroup,
    request 64, response 8_192, timeout TIMEOUT_MS
}

define_command! {
    GetStatsByGroupAsync: Stats "stats", 16 "getStatsByGroupAsync",
    BoardRequest => BoardValues,
    request 4_096, response 262_144, timeout TIMEOUT_MS
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatGroup {
    pub columns: Vec<StatColumn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatColumn {
    pub name: String,
}

impl Validate for StatColumn {
    fn validate(&self) -> Result<(), Invalid> {
        check_name("columns.name", &self.name, MAX_COLUMN_NAME_BYTES)
    }
}

impl Validate for StatGroup {
    fn validate(&self) -> Result<(), Invalid> {
        check_all("columns", &self.columns, MAX_COLUMNS)?;
        let names: Vec<&str> = self.columns.iter().map(|column| column.name.as_str()).collect();
        check_unique("columns.name", &names)
    }
}

// PORT(choice): the request's VID (uint32 @0x60, the view's unique id from 0x82C1EA90, which the async answer echoes so
// the handler 0x82C60920 finds its view) is not carried: the answer comes back as this request's HTTP response, and
// the client gives the game's handler the view's own id. The console matched the
// notification to the view by VID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardRequest {
    pub entities: Vec<EntityId>,
    pub track: DropKey,
}

impl Validate for BoardRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if self.entities.is_empty() {
            return Err(invalid("entities", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("entities", &self.entities, MAX_ENTITIES)?;
        check_unique("entities", &self.entities)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardValues {
    pub rows: Vec<EntityStats>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityStats {
    pub entity: EntityId,
    pub values: Vec<String>,
}

impl Validate for EntityStats {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("rows.values", &self.values, MAX_COLUMNS)?;
        self.values.iter().try_for_each(|value| check_text("rows.values", value, MAX_VALUE_BYTES))
    }
}

impl Validate for BoardValues {
    fn validate(&self) -> Result<(), Invalid> {
        check_all("rows", &self.rows, MAX_ENTITIES)?;
        let entities: Vec<EntityId> = self.rows.iter().map(|row| row.entity).collect();
        check_unique("rows.entity", &entities)
    }
}

impl BoardValues {
    pub fn answers(&self, request: &BoardRequest) -> Result<(), Invalid> {
        if self.rows.iter().all(|row| request.entities.contains(&row.entity)) {
            Ok(())
        } else {
            Err(invalid("rows.entity", Reason::Inconsistent("an entity the request did not name")))
        }
    }
}
