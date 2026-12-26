use serde::{Deserialize, Serialize};

use crate::association::MAX_FRIENDS;
use crate::command::define_command;
use crate::common::{AccountName, EntityId, Invalid, Reason, Validate, check_len, check_unique, invalid};
use crate::liveevents::EventId;

define_command! {
    LookupUser: UserSessions "useridentification", 12 "lookupUser",
    LookupUserRequest => UserData,
    request 64, response 128, timeout 10_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookupUserRequest {
    pub entity: EntityId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserData {
    pub entity: EntityId,
    pub name: AccountName,
}

impl Validate for LookupUserRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

impl Validate for UserData {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

// PORT(choice): at most MAX_FRIENDS (100): the port looks up the members of its friend list, which holds at most 100.
// The console looked up the external ids of its Xbox Live roster (friends and requests, at most 100 by Xbox Live), and
// its UserManager refused a lookup that would hold more than its cap of 0x80 users (0x82C0D6F0).
pub const MAX_LOOKUP_USERS: usize = MAX_FRIENDS;

define_command! {
    LookupUsers: UserSessions "useridentification", 13 "lookupUsers",
    LookupUsersRequest => UserDataResponse,
    request 4_096, response 16_384, timeout 10_000
}

// PORT(choice): `LTYP` is always `BLAZE_ID` (0), so it is not carried, and each `ULST` entry carries only `ID` (int64
// @0x18): the port looks up its friend list's members by their entity ids, as BlazeSDK's own `BLAZE_ID` builder
// 0x82C0E188 fills `ID` (0x82C0E2F0) after the type (0x82C0E228). The console's one sender, 0x82C0E550 (from
// 0x828AA198), sent `LTYP` `EXTERNAL_ID` (2) with one entry per Xbox Live roster id the UserManager held no valid user
// for, only `EXID` (@0x20) filled (0x82C0E688); 0x82C0E188 has no caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookupUsersRequest {
    pub users: Vec<EntityId>,
}

impl Validate for LookupUsersRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if self.users.is_empty() {
            return Err(invalid("users", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("users", &self.users, MAX_LOOKUP_USERS)?;
        check_unique("users", &self.users)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserDataResponse {
    pub users: Vec<UserDataEntry>,
}

impl Validate for UserDataResponse {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("users", &self.users, MAX_LOOKUP_USERS)?;
        let ids: Vec<EntityId> = self.users.iter().map(|user| user.entity).collect();
        check_unique("users.entity", &ids)
    }
}

impl UserDataResponse {
    // PORT(choice): an answer with an entry the request did not name is refused whole (the sync's lookup then ends with
    // an error), so a service cannot make users the game did not ask for: each one is a user object, and a new one at
    // the cap evicts a cached one (0x82C0C628-0x82C0C660). The console's completion 0x82C0D2F0 applied every entry of
    // the answer whatever was asked (0x82C0D338-0x82C0D388).
    pub fn answers(&self, request: &LookupUsersRequest) -> Result<(), Invalid> {
        check_len("users", &self.users, request.users.len())?;
        if self.users.iter().all(|user| request.users.contains(&user.entity)) {
            Ok(())
        } else {
            Err(invalid("users.entity", Reason::Inconsistent("a user the request did not name")))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserDataEntry {
    pub entity: EntityId,
    pub name: AccountName,
    pub flags: u32,
    pub data: ExtendedData,
}

impl Validate for UserDataEntry {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserAdded {
    pub entity: EntityId,
    pub name: AccountName,
    pub data: ExtendedData,
}

impl Validate for UserAdded {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserRemoved {
    pub entity: EntityId,
}

impl Validate for UserRemoved {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserStatus {
    pub entity: EntityId,
    pub flags: u32,
}

impl Validate for UserStatus {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtendedData {
    pub bigworld: Option<BigWorldAttribute>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BigWorldAttribute {
    pub event: EventId,
    pub player: u32,
}

impl BigWorldAttribute {
    pub const fn value(self) -> u64 {
        ((self.player as u64) << 32) | self.event.get() as u64
    }
}

impl Validate for ExtendedData {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserExtendedData {
    pub entity: EntityId,
    pub data: ExtendedData,
}

impl Validate for UserExtendedData {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}
