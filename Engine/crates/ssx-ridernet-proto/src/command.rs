use std::fmt;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::common::{Invalid, Validate};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Component {
    Authentication,
    Stats,
    Util,
    Locker,
    AssociationLists,
    GameReporting,
    LiveEvents,
    BigWorld,
    ActivityFeed,
    GeoCache,
    UserSessions,
}

impl Component {
    pub const fn key(self) -> u16 {
        match self {
            Self::Authentication => 0x0001,
            Self::Stats => 0x0007,
            Self::Util => 0x0009,
            Self::Locker => 0x0014,
            Self::AssociationLists => 0x0019,
            Self::GameReporting => 0x001C,
            Self::LiveEvents => 0x0800,
            Self::BigWorld => 0x0801,
            Self::ActivityFeed => 0x0802,
            Self::GeoCache => 0x0803,
            Self::UserSessions => 0x7802,
        }
    }

    pub const fn path_segment(self) -> &'static str {
        match self {
            Self::Authentication => "authentication",
            Self::Stats => "stats",
            Self::Util => "util",
            Self::Locker => "locker",
            Self::AssociationLists => "association",
            Self::GameReporting => "gamereporting",
            Self::LiveEvents => "liveevents",
            Self::BigWorld => "bigworld",
            Self::ActivityFeed => "activityfeed",
            Self::GeoCache => "geocache",
            Self::UserSessions => "useridentification",
        }
    }
}

pub trait Endpoint {
    const PATH: &'static str;
    // PORT(choice): every endpoint's two byte limits are the port's, a power of two at least as large as the largest
    // body its type's field limits allow (the crate's tests write that body and check it fits), so a body is refused
    // by its size before it is parsed. The console's bodies were TDF over EA's Blaze connection with EA's bounds.
    const MAX_REQUEST_BYTES: usize;
    /// The largest response body accepted, in bytes; the PORT(choice) above.
    const MAX_RESPONSE_BYTES: usize;
    const TIMEOUT_MS: u32;
    type Request: Serialize + DeserializeOwned + Validate;
    type Response: Serialize + DeserializeOwned + Validate;
}

pub trait Command: Endpoint {
    const COMPONENT: Component;
    const ID: u16;
    const NAME: &'static str;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandInfo {
    pub component: Component,
    pub id: u16,
    pub name: &'static str,
    pub path: &'static str,
    pub max_request_bytes: usize,
    pub max_response_bytes: usize,
    pub timeout_ms: u32,
}

impl CommandInfo {
    pub const fn of<C: Command>() -> Self {
        Self {
            component: C::COMPONENT,
            id: C::ID,
            name: C::NAME,
            path: C::PATH,
            max_request_bytes: C::MAX_REQUEST_BYTES,
            max_response_bytes: C::MAX_RESPONSE_BYTES,
            timeout_ms: C::TIMEOUT_MS,
        }
    }
}

#[derive(Debug)]
pub enum DecodeError {
    TooLarge { max: usize, got: usize },
    Json(serde_json::Error),
    Invalid(Invalid),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { max, got } => write!(f, "body of {got} bytes is over the limit of {max}"),
            Self::Json(e) => write!(f, "body is not valid: {e}"),
            Self::Invalid(e) => write!(f, "body is not valid: {e}"),
        }
    }
}

impl std::error::Error for DecodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TooLarge { .. } => None,
            Self::Json(e) => Some(e),
            Self::Invalid(e) => Some(e),
        }
    }
}

#[derive(Debug)]
pub enum EncodeError {
    Invalid(Invalid),
    Json(serde_json::Error),
    TooLarge { max: usize, got: usize },
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "value is not valid: {e}"),
            Self::Json(e) => write!(f, "value could not be written: {e}"),
            Self::TooLarge { max, got } => write!(f, "body of {got} bytes is over the limit of {max}"),
        }
    }
}

impl std::error::Error for EncodeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(e) => Some(e),
            Self::Json(e) => Some(e),
            Self::TooLarge { .. } => None,
        }
    }
}

pub(crate) fn decode<T: DeserializeOwned + Validate>(bytes: &[u8], max: usize) -> Result<T, DecodeError> {
    if bytes.len() > max {
        return Err(DecodeError::TooLarge { max, got: bytes.len() });
    }
    let value: T = serde_json::from_slice(bytes).map_err(DecodeError::Json)?;
    value.validate().map_err(DecodeError::Invalid)?;
    Ok(value)
}

pub(crate) fn encode<T: Serialize + Validate>(value: &T, max: usize) -> Result<Vec<u8>, EncodeError> {
    value.validate().map_err(EncodeError::Invalid)?;
    let bytes = serde_json::to_vec(value).map_err(EncodeError::Json)?;
    if bytes.len() > max {
        return Err(EncodeError::TooLarge { max, got: bytes.len() });
    }
    Ok(bytes)
}

pub fn decode_request<C: Endpoint>(bytes: &[u8]) -> Result<C::Request, DecodeError> {
    decode(bytes, C::MAX_REQUEST_BYTES)
}

pub fn decode_response<C: Endpoint>(bytes: &[u8]) -> Result<C::Response, DecodeError> {
    decode(bytes, C::MAX_RESPONSE_BYTES)
}

pub fn encode_request<C: Endpoint>(request: &C::Request) -> Result<Vec<u8>, EncodeError> {
    encode(request, C::MAX_REQUEST_BYTES)
}

pub fn encode_response<C: Endpoint>(response: &C::Response) -> Result<Vec<u8>, EncodeError> {
    encode(response, C::MAX_RESPONSE_BYTES)
}

macro_rules! define_command {
    (
        $(#[$meta:meta])*
        $ty:ident: $component:ident $segment:literal, $id:literal $name:literal,
        $request:ty => $response:ty,
        request $max_request:expr, response $max_response:expr, timeout $timeout:expr
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $ty;

        impl $crate::Command for $ty {
            const COMPONENT: $crate::Component = $crate::Component::$component;
            const ID: u16 = $id;
            const NAME: &'static str = $name;
        }

        impl $crate::Endpoint for $ty {
            const PATH: &'static str = concat!("/v1/", $segment, "/", $name);
            const MAX_REQUEST_BYTES: usize = $max_request;
            const MAX_RESPONSE_BYTES: usize = $max_response;
            const TIMEOUT_MS: u32 = $timeout;
            type Request = $request;
            type Response = $response;
        }
    };
}
pub(crate) use define_command;

pub const COMMANDS: &[CommandInfo] = &[
    CommandInfo::of::<crate::authentication::Logout>(),
    CommandInfo::of::<crate::stats::GetKeyScopesMap>(),
    CommandInfo::of::<crate::stats::GetStatGroup>(),
    CommandInfo::of::<crate::stats::GetStatsByGroupAsync>(),
    CommandInfo::of::<crate::util::FetchClientConfig>(),
    CommandInfo::of::<crate::util::GetTelemetryServer>(),
    CommandInfo::of::<crate::util::UserSettingsLoad>(),
    CommandInfo::of::<crate::util::UserSettingsSave>(),
    CommandInfo::of::<crate::locker::CreateContent>(),
    CommandInfo::of::<crate::locker::ConfirmUpload>(),
    CommandInfo::of::<crate::locker::GetContentInfo>(),
    CommandInfo::of::<crate::locker::SetOwnerGroup>(),
    CommandInfo::of::<crate::association::AddUsersToList>(),
    CommandInfo::of::<crate::association::RemoveUsersFromList>(),
    CommandInfo::of::<crate::association::GetListForUser>(),
    CommandInfo::of::<crate::association::GetLists>(),
    CommandInfo::of::<crate::gamereporting::SubmitOfflineGameReport>(),
    CommandInfo::of::<crate::liveevents::CreateEvent>(),
    CommandInfo::of::<crate::liveevents::JoinEvent>(),
    CommandInfo::of::<crate::liveevents::StartCompeting>(),
    CommandInfo::of::<crate::liveevents::EndCompeting>(),
    CommandInfo::of::<crate::liveevents::PostResult>(),
    CommandInfo::of::<crate::liveevents::SubscribeBrackets>(),
    CommandInfo::of::<crate::liveevents::UnsubscribeBrackets>(),
    CommandInfo::of::<crate::liveevents::SubscribeEventInfo>(),
    CommandInfo::of::<crate::liveevents::UnsubscribeEventInfo>(),
    CommandInfo::of::<crate::heat::RequestPlayerHeatState>(),
    CommandInfo::of::<crate::liveevents::TimingPing>(),
    CommandInfo::of::<crate::liveevents::QueryPublicEvents>(),
    CommandInfo::of::<crate::liveevents::QueryEvent>(),
    CommandInfo::of::<crate::liveevents::GetPresentationInformation>(),
    CommandInfo::of::<crate::bigworld::Join>(),
    CommandInfo::of::<crate::bigworld::Leave>(),
    CommandInfo::of::<crate::bigworld::RequestInterestingPlayers>(),
    CommandInfo::of::<crate::bigworld::UpdatePlayerStreams>(),
    CommandInfo::of::<crate::bigworld::RejectInterestingPlayer>(),
    CommandInfo::of::<crate::bigworld::Ping>(),
    CommandInfo::of::<crate::activityfeed::PeekWhileOut>(),
    CommandInfo::of::<crate::activityfeed::Withdraw>(),
    CommandInfo::of::<crate::activityfeed::PostToWall>(),
    CommandInfo::of::<crate::activityfeed::GetWallPosts>(),
    CommandInfo::of::<crate::activityfeed::DeleteWallPosts>(),
    CommandInfo::of::<crate::activityfeed::PostNotification>(),
    CommandInfo::of::<crate::activityfeed::GetDevWalls>(),
    CommandInfo::of::<crate::activityfeed::TouchWallPost>(),
    CommandInfo::of::<crate::activityfeed::GetGameUpdateDescs>(),
    CommandInfo::of::<crate::geocache::SetGeoCacheData>(),
    CommandInfo::of::<crate::geocache::AddGeoCacheRecord>(),
    CommandInfo::of::<crate::geocache::DeleteGeoCacheRecord>(),
    CommandInfo::of::<crate::geocache::GetGeoCacheData>(),
    CommandInfo::of::<crate::geocache::GetFriendsGeoCacheData>(),
    CommandInfo::of::<crate::geocache::GetUserGeoCacheData>(),
    CommandInfo::of::<crate::geocache::GeoCacheDisplayed>(),
    CommandInfo::of::<crate::geocache::GetGeoCacheUpdates>(),
    CommandInfo::of::<crate::geocache::DeleteGeoCache>(),
    CommandInfo::of::<crate::geocache::GeoCacheCollected>(),
    CommandInfo::of::<crate::geocache::GetGeoCacheConfig>(),
    CommandInfo::of::<crate::useridentification::LookupUser>(),
    CommandInfo::of::<crate::useridentification::LookupUsers>(),
];
