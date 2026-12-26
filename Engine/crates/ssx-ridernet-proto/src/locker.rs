use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{Empty, Invalid, Reason, Validate, invalid};
use crate::ghost::{LOAD_BUFFER_BYTES, MAX_FILE_BYTES};

pub const TIMEOUT_MS: u32 = 10_000;

define_command! {
    CreateContent: Locker "locker", 1 "createContent",
    CreateContentRequest => ContentInfo,
    request 256, response 256, timeout TIMEOUT_MS
}

define_command! {
    ConfirmUpload: Locker "locker", 3 "confirmUpload",
    ConfirmUploadRequest => ConfirmUploadAnswer,
    request 256, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetContentInfo: Locker "locker", 8 "getContentInfo",
    GetContentInfoRequest => ContentInfo,
    request 256, response 256, timeout TIMEOUT_MS
}

define_command! {
    SetOwnerGroup: Locker "locker", 14 "setOwnerGroup",
    SetOwnerGroupRequest => Empty,
    request 256, response 64, timeout TIMEOUT_MS
}

pub const CONTENT_PATH: &str = "/v1/locker/content/";

// PORT(choice): the service assigns content ids from 1 to i32::MAX: CID is an int32, -1 is the game's "no ghost" (the
// default of LiveEvents' GHST fields, 0xFFFFFFFF), and 0 is CID's TDF default. The console had the ids of EA's Locker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i32", into = "i32")]
pub struct ContentId(i32);

impl ContentId {
    pub const fn new(value: i32) -> Option<Self> {
        if value > 0 { Some(Self(value)) } else { None }
    }

    pub const fn get(self) -> i32 {
        self.0
    }
}

impl TryFrom<i32> for ContentId {
    type Error = &'static str;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or("a content id is 1 to 2147483647")
    }
}

impl From<ContentId> for i32 {
    fn from(id: ContentId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GhostCategory {
    #[serde(rename = "explore_ghost")]
    Explore = 1,
    #[serde(rename = "liveevent_ghost")]
    LiveEvent = 2,
    #[serde(rename = "developer_ghost")]
    Developer = 5,
}

impl GhostCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explore => "explore_ghost",
            Self::LiveEvent => "liveevent_ghost",
            Self::Developer => "developer_ghost",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateContentRequest {
    pub category: GhostCategory,
    pub expires: i32,
}

impl Validate for CreateContentRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if self.expires < 0 {
            return Err(invalid("expires", Reason::OutOfRange));
        }
        Ok(())
    }
}

// PORT(choice): the content's URLs (UURL @0x44, the upload's; GURL @0x50, the fetch's) are not carried: the bytes go to
// and come from /v1/locker/content/<id>, and the client hands the game's fetch that address. The
// size is carried so the client can bound the fetch. The console's Locker answered with URLs of EA's storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContentInfo {
    pub content: ContentId,
    pub category: GhostCategory,
    pub size: u32,
}

impl Validate for ContentInfo {
    fn validate(&self) -> Result<(), Invalid> {
        check_size("size", self.size, LOAD_BUFFER_BYTES)
    }
}

fn check_size(field: &'static str, size: u32, max: usize) -> Result<(), Invalid> {
    if usize::try_from(size).map_or(true, |size| size > max) {
        return Err(invalid(field, Reason::OutOfRange));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmUploadRequest {
    pub content: ContentId,
    pub category: GhostCategory,
    pub size: u32,
    pub failed: bool,
}

impl Validate for ConfirmUploadRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_size("size", self.size, MAX_FILE_BYTES)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfirmUploadAnswer {
    pub content: ContentId,
}

impl Validate for ConfirmUploadAnswer {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

pub type GhostRef = i32;

pub fn check_ghost_ref(field: &'static str, ghost: GhostRef) -> Result<(), Invalid> {
    if ghost == -1 || ContentId::new(ghost).is_some() { Ok(()) } else { Err(invalid(field, Reason::OutOfRange)) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetContentInfoRequest {
    pub content: ContentId,
    pub category: GhostCategory,
}

impl Validate for GetContentInfoRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetOwnerGroupRequest {
    pub content: ContentId,
    pub category: GhostCategory,
}

impl Validate for SetOwnerGroupRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}
