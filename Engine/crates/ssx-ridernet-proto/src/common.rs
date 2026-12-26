use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    pub field: &'static str,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    TooLong { max: usize, got: usize },
    TooMany { max: usize, got: usize },
    TooFew { min: usize, got: usize },
    OutOfRange,
    ControlCharacter,
    Empty,
    NotFinite,
    Inconsistent(&'static str),
}

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let field = self.field;
        match &self.reason {
            Reason::TooLong { max, got } => write!(f, "{field}: {got} bytes, at most {max}"),
            Reason::TooMany { max, got } => write!(f, "{field}: {got} entries, at most {max}"),
            Reason::TooFew { min, got } => write!(f, "{field}: {got} entries, at least {min}"),
            Reason::OutOfRange => write!(f, "{field}: out of range"),
            Reason::ControlCharacter => write!(f, "{field}: control character"),
            Reason::Empty => write!(f, "{field}: empty"),
            Reason::NotFinite => write!(f, "{field}: not a finite number"),
            Reason::Inconsistent(what) => write!(f, "{field}: {what}"),
        }
    }
}

impl std::error::Error for Invalid {}

pub trait Validate {
    fn validate(&self) -> Result<(), Invalid>;
}

pub(crate) fn invalid(field: &'static str, reason: Reason) -> Invalid {
    Invalid { field, reason }
}

pub(crate) fn check_text(field: &'static str, value: &str, max: usize) -> Result<(), Invalid> {
    if value.len() > max {
        return Err(invalid(field, Reason::TooLong { max, got: value.len() }));
    }
    if value.chars().any(char::is_control) {
        return Err(invalid(field, Reason::ControlCharacter));
    }
    Ok(())
}

pub(crate) fn check_name(field: &'static str, value: &str, max: usize) -> Result<(), Invalid> {
    if value.is_empty() {
        return Err(invalid(field, Reason::Empty));
    }
    check_text(field, value, max)
}

pub(crate) fn check_len<T>(field: &'static str, list: &[T], max: usize) -> Result<(), Invalid> {
    if list.len() > max {
        return Err(invalid(field, Reason::TooMany { max, got: list.len() }));
    }
    Ok(())
}

pub(crate) fn check_all<T: Validate>(field: &'static str, list: &[T], max: usize) -> Result<(), Invalid> {
    check_len(field, list, max)?;
    list.iter().try_for_each(Validate::validate)
}

pub(crate) fn check_max(field: &'static str, value: u64, max: u64) -> Result<(), Invalid> {
    if value > max {
        return Err(invalid(field, Reason::OutOfRange));
    }
    Ok(())
}

pub(crate) fn check_finite(field: &'static str, value: f32) -> Result<(), Invalid> {
    if !value.is_finite() {
        return Err(invalid(field, Reason::NotFinite));
    }
    Ok(())
}

pub(crate) fn check_unique<T: Ord + Copy>(field: &'static str, list: &[T]) -> Result<(), Invalid> {
    let mut seen = std::collections::BTreeSet::new();
    if list.iter().all(|value| seen.insert(*value)) {
        Ok(())
    } else {
        Err(invalid(field, Reason::Inconsistent("a value is listed twice")))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

impl Validate for Empty {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

// PORT(choice): the service assigns entity ids from 1 to i64::MAX. The game's slots for them are int64 (EntityStats
// EID, GeoCacheData BLID and CLID, ListMemberId BLID) or uint64 (the id word of the ActivityFeed BlazeObjectIds), so an
// id in that range is the same number in both, and 0 is the TDF default of every one of those fields (no account). The
// console had Xbox Live XUIDs and the Blaze ids of EA's servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct EntityId(u64);

impl EntityId {
    pub const MAX: u64 = i64::MAX as u64;

    pub const fn new(value: u64) -> Option<Self> {
        if value == 0 || value > Self::MAX { None } else { Some(Self(value)) }
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for EntityId {
    type Error = &'static str;

    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value).ok_or("an entity id is 1 to 9223372036854775807")
    }
}

impl From<EntityId> for u64 {
    fn from(id: EntityId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AccountName(String);

impl AccountName {
    pub const MAX_BYTES: usize = 16;

    pub fn from_username(username: &str) -> Option<Self> {
        let mut end = username.len().min(Self::MAX_BYTES);
        while !username.is_char_boundary(end) {
            end -= 1;
        }
        Self::try_from(username[..end].to_owned()).ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for AccountName {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() {
            return Err("an account name is not empty");
        }
        if value.len() > Self::MAX_BYTES {
            return Err("an account name is at most 16 bytes");
        }
        if value.chars().any(char::is_control) {
            return Err("an account name has no control characters");
        }
        Ok(Self(value))
    }
}

impl From<AccountName> for String {
    fn from(name: AccountName) -> Self {
        name.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DropKey(pub u32);
