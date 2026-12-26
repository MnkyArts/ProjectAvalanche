use serde::{Deserialize, Serialize};

use crate::association::MAX_FRIENDS;
use crate::command::define_command;
use crate::common::{
    AccountName, Empty, EntityId, Invalid, Reason, Validate, check_all, check_len, check_max, check_text, check_unique,
    invalid,
};
use crate::wall::{
    EquipmentUpdate, ExploreRecord, GenericDrop, LiveEventFinished, LiveEventJoined, LiveEventStartedCompeting,
};

pub const TIMEOUT_MS: u32 = 10_000;
pub const MAX_PAGE_SIZE: u32 = 50;
pub const PAGE_SIZES: [u32; 2] = [10, MAX_PAGE_SIZE];
pub const MAX_QUERY_TYPES: usize = 3;
// PORT(choice): at most 127 bytes: the receive handler 0x824530A8 copies a title into a 0x80-byte field
// (0x82FEE5E0, item +0x350), the largest copy of a post's text the research records. EA's server had its own bound.
pub const MAX_TITLE_BYTES: usize = 127;
// PORT(choice): at most 95 bytes: 0x8245B018 copies a body into a 0x60-byte field (item +0x348), the smallest copy of a
// body the research records. EA's server had its own bound.
pub const MAX_BODY_BYTES: usize = 95;
// PORT(choice): pages 0 to 99: the game asks for the next page while a page comes back with 10 entries
// (0x82509770, 0x82509C50), with no limit of its own; the feed keeps 100 items (0x82452680). EA's server ended it.
pub const MAX_PAGE_INDEX: u32 = 99;
// PORT(choice): at most 16 walls: GetDevWallResponse.MGID has no decoded cap; each wall costs one more getWallPosts
// (0x8250A12C). EA's server chose them.
pub const MAX_DEV_WALLS: usize = 16;
// PORT(choice): at most MAX_FRIENDS (100), each once: 0x82452598 fills TGTS from the members of the friend list (the
// AssociationLists list of type 1, 0x82C061A0 with `li r4,0x1` at 0x824525AC), which the port's lists hold at most 100
// and each once (`association::FriendLists::validate`); TGTS has no decoded cap. The console's list came from the Xbox
// Live friends list, which held at most 100.
pub const MAX_TARGETS: usize = MAX_FRIENDS;

define_command! {
    PeekWhileOut: ActivityFeed "activityfeed", 1 "peekWhileOut",
    Empty => WhileOut,
    request 64, response 512, timeout TIMEOUT_MS
}

define_command! {
    Withdraw: ActivityFeed "activityfeed", 2 "withdraw",
    WhileOut => WhileOut,
    request 512, response 512, timeout TIMEOUT_MS
}

define_command! {
    PostToWall: ActivityFeed "activityfeed", 10 "postToWall",
    PostRequest => PostAnswer,
    request 8_192, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetWallPosts: ActivityFeed "activityfeed", 11 "getWallPosts",
    WallQuery => WallPosts,
    request 256, response 262_144, timeout TIMEOUT_MS
}

define_command! {
    DeleteWallPosts: ActivityFeed "activityfeed", 12 "deleteWallPosts",
    PostRef => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    PostNotification: ActivityFeed "activityfeed", 14 "postNotification",
    NoticeRequest => Empty,
    request 4_096, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetDevWalls: ActivityFeed "activityfeed", 15 "getDevWalls",
    Empty => DevWalls,
    request 64, response 1_024, timeout TIMEOUT_MS
}

define_command! {
    TouchWallPost: ActivityFeed "activityfeed", 16 "touchWallPost",
    PostRef => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    GetGameUpdateDescs: ActivityFeed "activityfeed", 18 "getGameUpdateDescs",
    GameUpdateDescsRequest => GameUpdateDescriptions,
    request 64, response 16_384, timeout TIMEOUT_MS
}

pub const MAX_GAME_UPDATE_TITLE_BYTES: usize = 0x3F;
pub const MAX_GAME_UPDATE_IMAGE_BYTES: usize = 0x7F;
pub const MAX_GAME_UPDATE_DESC_BYTES: usize = 0x257;
pub const GAME_UPDATE_SLOTS: usize = 15;
// PORT(choice): 64 entries: the completion copies the first 15 and walks no further, so more only cost the transport;
// GUDL has no decoded cap. EA's server chose its list.
pub const MAX_GAME_UPDATES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameUpdateDescsRequest {
    pub lang: u32,
}

impl GameUpdateDescsRequest {
    pub fn lang_is_packed(lang: u32) -> bool {
        let [l0, l1, r0, r1] = lang.to_be_bytes();
        l0.is_ascii_lowercase() && l1.is_ascii_lowercase() && r0.is_ascii_uppercase() && r1.is_ascii_uppercase()
    }
}

impl Validate for GameUpdateDescsRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if !Self::lang_is_packed(self.lang) {
            return Err(invalid("lang", Reason::OutOfRange));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameUpdateDesc {
    pub text: String,
    pub time: u32,
}

impl Validate for GameUpdateDesc {
    fn validate(&self) -> Result<(), Invalid> {
        check_text("text", &self.text, MAX_GAME_UPDATE_DESC_BYTES)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameUpdateDescriptions {
    pub body: String,
    pub descriptions: Vec<GameUpdateDesc>,
    pub image: String,
    pub title: String,
}

impl Validate for GameUpdateDescriptions {
    fn validate(&self) -> Result<(), Invalid> {
        check_text("body", &self.body, MAX_GAME_UPDATE_TITLE_BYTES)?;
        check_text("image", &self.image, MAX_GAME_UPDATE_IMAGE_BYTES)?;
        check_text("title", &self.title, MAX_GAME_UPDATE_TITLE_BYTES)?;
        check_all("descriptions", &self.descriptions, MAX_GAME_UPDATES)
    }
}

impl Validate for LiveEventStartedCompeting {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WhileOut {
    pub unk_gwin: u32,
    pub unk_gchl: u32,
    pub unk_gern: u32,
    pub unk_leea: u32,
    pub unk_gcea: u32,
}

impl Validate for WhileOut {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct PostId(u32);

impl PostId {
    pub const fn new(value: u32) -> Option<Self> {
        if value == u32::MAX { None } else { Some(Self(value)) }
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

impl TryFrom<u32> for PostId {
    type Error = &'static str;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or("0xFFFFFFFF is no post id")
    }
}

impl From<PostId> for u32 {
    fn from(id: PostId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostType {
    Message,
    #[serde(rename = "unk_03f6")]
    Unk03F6,
    LikeIt,
    ExploreRecord,
    #[serde(rename = "unk_03fe")]
    Unk03FE,
    #[serde(rename = "unk_03ff")]
    Unk03FF,
    GeotagPlaced,
    LiveEventStartedCompeting,
    LiveEventJoined,
    LiveEventFinished,
    EquipmentUpdate,
}

impl PostType {
    pub const fn code(self) -> u32 {
        match self {
            Self::Message => 0x3F3,
            Self::Unk03F6 => 0x3F6,
            Self::LikeIt => 0x3F9,
            Self::ExploreRecord => 0x3FD,
            Self::Unk03FE => 0x3FE,
            Self::Unk03FF => 0x3FF,
            Self::GeotagPlaced => 0x400,
            Self::LiveEventStartedCompeting => 0x404,
            Self::LiveEventJoined => 0x406,
            Self::LiveEventFinished => 0x408,
            Self::EquipmentUpdate => 0x409,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OutgoingPost {
    LikeIt(GenericDrop),
    ExploreRecord(ExploreRecord),
    GeotagPlaced(GenericDrop),
    LiveEventJoined(LiveEventJoined),
    EquipmentUpdate(EquipmentUpdate),
}

impl OutgoingPost {
    pub const fn kind(&self) -> PostType {
        match self {
            Self::LikeIt(_) => PostType::LikeIt,
            Self::ExploreRecord(_) => PostType::ExploreRecord,
            Self::GeotagPlaced(_) => PostType::GeotagPlaced,
            Self::LiveEventJoined(_) => PostType::LiveEventJoined,
            Self::EquipmentUpdate(_) => PostType::EquipmentUpdate,
        }
    }
}

impl Validate for OutgoingPost {
    fn validate(&self) -> Result<(), Invalid> {
        match self {
            Self::LikeIt(_) | Self::GeotagPlaced(_) => Ok(()),
            Self::ExploreRecord(record) => record.validate(),
            Self::LiveEventJoined(joined) => joined.validate(),
            Self::EquipmentUpdate(update) => update.validate(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostRequest {
    pub post: OutgoingPost,
    pub targets: Vec<EntityId>,
}

impl Validate for PostRequest {
    fn validate(&self) -> Result<(), Invalid> {
        self.post.validate()?;
        check_targets(&self.targets)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoticeRequest {
    pub notice: LiveEventStartedCompeting,
    pub targets: Vec<EntityId>,
}

impl Validate for NoticeRequest {
    fn validate(&self) -> Result<(), Invalid> {
        self.notice.validate()?;
        check_targets(&self.targets)
    }
}

// PORT(choice): each target is carried as the entity id alone. The console wrote a BlazeObjectId: the user's key
// (+0x20) with the two 16-bit words 0x82C0EE00 reads from 0x838FECCC / 0x838FECCE (0 in the image), three varints on
// the wire (0x82BFF6B0); every target in the port is an account the service names by its id.
pub fn check_targets(targets: &[EntityId]) -> Result<(), Invalid> {
    check_len("targets", targets, MAX_TARGETS)?;
    check_unique("targets", targets)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostAnswer {
    pub post: PostId,
}

impl Validate for PostAnswer {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostRef {
    pub post: PostId,
}

impl Validate for PostRef {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DevWalls {
    pub walls: Vec<EntityId>,
}

impl Validate for DevWalls {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("walls", &self.walls, MAX_DEV_WALLS)?;
        check_unique("walls", &self.walls)
    }
}

// PORT(choice): TARG (a BlazeObjectId: int64 id with two uint16 type words, {0x7802, 1} for the developer walls at
// 0x82509458 and the session slot's words for players) is carried as the entity id alone: every wall in the port is an
// account or a developer wall the service names. The console sent Blaze's whole BlazeObjectId.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallQuery {
    pub wall: EntityId,
    pub types: Vec<PostType>,
    pub unk_stat: u32,
    pub page_size: u32,
    pub page: u32,
}

impl Validate for WallQuery {
    fn validate(&self) -> Result<(), Invalid> {
        if self.types.is_empty() {
            return Err(invalid("types", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("types", &self.types, MAX_QUERY_TYPES)?;
        check_unique("types", &self.types)?;
        if !matches!(self.unk_stat, 0 | 2) {
            return Err(invalid("unk_stat", Reason::OutOfRange));
        }
        if !PAGE_SIZES.contains(&self.page_size) {
            return Err(invalid("page_size", Reason::OutOfRange));
        }
        check_max("page", u64::from(self.page), u64::from(MAX_PAGE_INDEX))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallPosts {
    pub posts: Vec<WallPost>,
}

impl Validate for WallPosts {
    fn validate(&self) -> Result<(), Invalid> {
        check_all("posts", &self.posts, MAX_PAGE_SIZE as usize)?;
        let ids: Vec<PostId> = self.posts.iter().map(|post| post.post).collect();
        check_unique("posts.post", &ids)
    }
}

impl WallPosts {
    pub fn answers(&self, query: &WallQuery) -> Result<(), Invalid> {
        check_len("posts", &self.posts, query.page_size as usize)?;
        if self.posts.iter().any(|post| !query.types.contains(&post.content.kind())) {
            return Err(invalid("posts.content", Reason::Inconsistent("a type the query did not ask for")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallPost {
    pub sender: EntityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<AccountName>,
    pub post: PostId,
    pub time: u32,
    pub title: String,
    pub body: String,
    pub unk_stat: u8,
    pub content: WallContent,
}

impl Validate for WallPost {
    fn validate(&self) -> Result<(), Invalid> {
        check_text("posts.title", &self.title, MAX_TITLE_BYTES)?;
        check_text("posts.body", &self.body, MAX_BODY_BYTES)?;
        check_max("posts.unk_stat", u64::from(self.unk_stat), 3)?;
        self.content.validate()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum WallContent {
    Message,
    #[serde(rename = "unk_03f6")]
    Unk03F6(GenericDrop),
    LikeIt(GenericDrop),
    ExploreRecord(ExploreRecord),
    #[serde(rename = "unk_03fe")]
    Unk03FE,
    #[serde(rename = "unk_03ff")]
    Unk03FF(GenericDrop),
    GeotagPlaced(GenericDrop),
    LiveEventStartedCompeting(LiveEventStartedCompeting),
    LiveEventJoined(LiveEventJoined),
    LiveEventFinished(LiveEventFinished),
    EquipmentUpdate(EquipmentUpdate),
}

impl WallContent {
    pub const fn kind(&self) -> PostType {
        match self {
            Self::Message => PostType::Message,
            Self::Unk03F6(_) => PostType::Unk03F6,
            Self::LikeIt(_) => PostType::LikeIt,
            Self::ExploreRecord(_) => PostType::ExploreRecord,
            Self::Unk03FE => PostType::Unk03FE,
            Self::Unk03FF(_) => PostType::Unk03FF,
            Self::GeotagPlaced(_) => PostType::GeotagPlaced,
            Self::LiveEventStartedCompeting(_) => PostType::LiveEventStartedCompeting,
            Self::LiveEventJoined(_) => PostType::LiveEventJoined,
            Self::LiveEventFinished(_) => PostType::LiveEventFinished,
            Self::EquipmentUpdate(_) => PostType::EquipmentUpdate,
        }
    }
}

impl Validate for WallContent {
    fn validate(&self) -> Result<(), Invalid> {
        match self {
            Self::ExploreRecord(record) => record.validate(),
            Self::LiveEventJoined(joined) => joined.validate(),
            Self::LiveEventFinished(finished) => finished.validate(),
            Self::EquipmentUpdate(update) => update.validate(),
            _ => Ok(()),
        }
    }
}

impl From<OutgoingPost> for WallContent {
    fn from(post: OutgoingPost) -> Self {
        match post {
            OutgoingPost::LikeIt(drop) => Self::LikeIt(drop),
            OutgoingPost::ExploreRecord(record) => Self::ExploreRecord(record),
            OutgoingPost::GeotagPlaced(drop) => Self::GeotagPlaced(drop),
            OutgoingPost::LiveEventJoined(joined) => Self::LiveEventJoined(joined),
            OutgoingPost::EquipmentUpdate(update) => Self::EquipmentUpdate(update),
        }
    }
}
