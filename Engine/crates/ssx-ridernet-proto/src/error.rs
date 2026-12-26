use std::fmt;

use serde::{Deserialize, Serialize};

use crate::command::{Component, DecodeError, EncodeError, decode, encode};
use crate::common::{Invalid, Reason, Validate, check_name, check_text, invalid};

// PORT(choice): an error body of at most 4096 bytes, a code's name of at most 64 bytes of `[a-z0-9_]` and a message of
// at most 512 bytes of text without control characters: the code is what the client acts on, the message a line for
// the log; 64 holds the longest decoded name lower-cased (`associationlist_err_paired_list_modification_not_supported`,
// 58 bytes), and 4096 holds the longest code with a message of 512 escaped `"` (1 024 bytes in JSON) and a
// suspension's reason of 500 escaped `"` (1 000 bytes) with its end (round rnmod1; 2048 before the suspension). The
// console's error was the 32-bit code in a Blaze reply's header (header +6 and the component at +2, read at
// 0x82BF0F04-0x82BF0F5C).
pub const MAX_ERROR_BODY: usize = 4096;
/// Bytes of a code's name at most; the PORT(choice) above.
pub const MAX_CODE: usize = 64;
/// Bytes of a message at most; the PORT(choice) above.
pub const MAX_MESSAGE: usize = 512;
pub const MAX_REASON: usize = 500;

pub const ERR_SYSTEM: u32 = 0x4001_0000;
pub const ERR_TIMEOUT: u32 = 0x4005_0000;

// PORT(choice): 422 for every decoded component error: the command was read and checked, and the component's rules
// refused it; 422 is none of the statuses the client reads otherwise (401 takes a fresh token; 502, 503 and 504
// without the service's answer mean unreachable). The console had the error in the Blaze reply's header, with no
// status of its own.
pub const COMPONENT_ERROR_STATUS: u16 = 422;

// PORT(choice): RiderNet's refusals, each with its HTTP status, for what EA's Blaze servers answered with errors of
// their own (the framework's `ERR_*` and the components' tables): the game's callbacks for these commands test zero /
// non-zero only (or tell apart only their component's decoded codes, which no refusal is), so the client hands the
// game one non-zero error for every refusal, Blaze's [`ERR_SYSTEM`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    BadRequest,
    TooLarge,
    UnsupportedType,
    Unauthorized,
    Forbidden,
    NotFound,
    MethodNotAllowed,
    RateLimited,
    Busy,
    Forwarded,
    Internal,
}

impl Refusal {
    pub const ALL: [Self; 11] = [
        Self::BadRequest,
        Self::TooLarge,
        Self::UnsupportedType,
        Self::Unauthorized,
        Self::Forbidden,
        Self::NotFound,
        Self::MethodNotAllowed,
        Self::RateLimited,
        Self::Busy,
        Self::Forwarded,
        Self::Internal,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::BadRequest => "bad_request",
            Self::TooLarge => "too_large",
            Self::UnsupportedType => "unsupported_type",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::MethodNotAllowed => "method_not_allowed",
            Self::RateLimited => "rate_limited",
            Self::Busy => "busy",
            Self::Forwarded => "forwarded",
            Self::Internal => "internal",
        }
    }

    pub const fn status(self) -> u16 {
        match self {
            Self::BadRequest | Self::Forwarded => 400,
            Self::Unauthorized => 401,
            Self::Forbidden => 403,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::TooLarge => 413,
            Self::UnsupportedType => 415,
            Self::RateLimited => 429,
            Self::Internal => 500,
            Self::Busy => 503,
        }
    }
}

pub mod code {
    use super::Refusal;

    pub const BAD_REQUEST: &str = Refusal::BadRequest.name();
    pub const TOO_LARGE: &str = Refusal::TooLarge.name();
    pub const UNSUPPORTED_TYPE: &str = Refusal::UnsupportedType.name();
    pub const UNAUTHORIZED: &str = Refusal::Unauthorized.name();
    pub const FORBIDDEN: &str = Refusal::Forbidden.name();
    pub const NOT_FOUND: &str = Refusal::NotFound.name();
    pub const METHOD_NOT_ALLOWED: &str = Refusal::MethodNotAllowed.name();
    pub const RATE_LIMITED: &str = Refusal::RateLimited.name();
    pub const BUSY: &str = Refusal::Busy.name();
    pub const FORWARDED: &str = Refusal::Forwarded.name();
    pub const INTERNAL: &str = Refusal::Internal.name();
}

macro_rules! blaze_errors {
    (
        $(#[$meta:meta])*
        $ty:ident: $component:ident, [$($(#[$doc:meta])* $variant:ident = $number:literal $name:literal,)+]
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $ty {
            $($(#[$doc])* $variant,)+
        }

        impl $ty {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];
            pub const COMPONENT: Component = Component::$component;

            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            pub const fn blaze_code(self) -> u32 {
                match self {
                    $(Self::$variant => $number,)+
                }
            }
        }
    };
}

blaze_errors! {
    LiveEventsError: LiveEvents, [
        Unknown = 0x0001_0800 "liveevents_err_unknown",
        InvalidEventId = 0x0002_0800 "liveevents_err_invalid_event_id",
        PlayerNotFound = 0x0003_0800 "liveevents_err_player_not_found",
        InvalidEventStateAction = 0x0004_0800 "liveevents_err_invalid_event_state_action",
        InvalidPlayerStateAction = 0x0005_0800 "liveevents_err_invalid_player_state_action",
        InvalidPostResult = 0x0006_0800 "liveevents_err_invalid_post_result",
        GhostIdNotNeeded = 0x0007_0800 "liveevents_err_ghostid_not_needed",
        InvalidEventType = 0x0008_0800 "liveevents_err_invalid_event_type",
        LbNoPlayersFound = 0x0009_0800 "liveevents_err_lb_no_players_found",
        LbNameNotFound = 0x000A_0800 "liveevents_err_lb_name_not_found",
        EventFull = 0x000B_0800 "liveevents_err_event_full",
        PlayerAlreadyJoined = 0x000C_0800 "liveevents_err_player_already_joined",
        NoAttemptsRemaining = 0x000D_0800 "liveevents_err_no_attempts_remaining",
        CustomEventMax = 0x000E_0800 "liveevents_err_custom_event_max",
        PermissionDenied = 0x001E_0800 "liveevents_err_permission_denied",
        HeatStarted = 0x000F_0800 "liveevents_err_heat_started",
    ]
}

blaze_errors! {
    UtilError: Util, [
        UssRecordNotFound = 0x00C8_0009 "util_uss_record_not_found",
    ]
}

blaze_errors! {
    AssociationListsError: AssociationLists, [
        UserNotFound = 0x0001_0019 "associationlist_err_user_not_found",
        DuplicateUserFound = 0x0002_0019 "associationlist_err_duplicate_user_found",
        CannotIncludeSelf = 0x0003_0019 "associationlist_err_cannot_include_self",
        InvalidUser = 0x0004_0019 "associationlist_err_invalid_user",
        MemberAlreadyInTheList = 0x0005_0019 "associationlist_err_member_already_in_the_list",
        MemberNotFoundInTheList = 0x0006_0019 "associationlist_err_member_not_found_in_the_list",
        ListAlreadySubscribed = 0x0007_0019 "associationlist_err_list_already_subscribed",
        ListNotSubscribed = 0x0008_0019 "associationlist_err_list_not_subscribed",
        InvalidListName = 0x0009_0019 "associationlist_err_invalid_list_name",
        ListNotFound = 0x000A_0019 "associationlist_err_list_not_found",
        ListIsFullOrTooManyUsers = 0x000B_0019 "associationlist_err_list_is_full_or_too_many_users",
        ListIsEmpty = 0x000C_0019 "associationlist_err_list_is_empty",
        ListDbError = 0x000D_0019 "associationlist_err_list_db_error",
        MutualActionNotSupported = 0x000E_0019 "associationlist_err_mutual_action_not_supported",
        NonMutualActionNotSupported = 0x000F_0019 "associationlist_err_non_mutual_action_not_supported",
        PairedListModificationNotSupported = 0x0010_0019 "associationlist_err_paired_list_modification_not_supported",
        PairedListIsFullOrTooManyUsers = 0x0011_0019 "associationlist_err_paired_list_is_full_or_too_many_users",
    ]
}

blaze_errors! {
    UserSessionsError: UserSessions, [
        UserNotFound = 0x0001_7802 "user_err_user_not_found",
    ]
}

blaze_errors! {
    AuthenticationError: Authentication, [
        Banned = 0x002B_0001 "auth_err_banned",
    ]
}

blaze_errors! {
    BigWorldError: BigWorld, [
        Unknown = 0x0001_0801 "bigworld_err_unknown",
        InvalidEvent = 0x0002_0801 "bigworld_err_invalid_event",
        InvalidPlayerState = 0x0003_0801 "bigworld_err_invalid_player_state",
        InvalidStreamId = 0x0004_0801 "bigworld_err_invalid_stream_id",
        Disabled = 0x0005_0801 "bigworld_err_disabled",
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "&'static str")]
pub enum ErrorCode {
    Refused(Refusal),
    LiveEvents(LiveEventsError),
    Util(UtilError),
    AssociationLists(AssociationListsError),
    UserSessions(UserSessionsError),
    Authentication(AuthenticationError),
    BigWorld(BigWorldError),
}

impl ErrorCode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Refused(refusal) => refusal.name(),
            Self::LiveEvents(error) => error.name(),
            Self::Util(error) => error.name(),
            Self::AssociationLists(error) => error.name(),
            Self::UserSessions(error) => error.name(),
            Self::Authentication(error) => error.name(),
            Self::BigWorld(error) => error.name(),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let refusal = Refusal::ALL.iter().find(|refusal| refusal.name() == name).map(|r| Self::Refused(*r));
        refusal
            .or_else(|| LiveEventsError::ALL.iter().find(|e| e.name() == name).map(|e| Self::LiveEvents(*e)))
            .or_else(|| UtilError::ALL.iter().find(|e| e.name() == name).map(|e| Self::Util(*e)))
            .or_else(|| {
                AssociationListsError::ALL.iter().find(|e| e.name() == name).map(|e| Self::AssociationLists(*e))
            })
            .or_else(|| UserSessionsError::ALL.iter().find(|e| e.name() == name).map(|e| Self::UserSessions(*e)))
            .or_else(|| AuthenticationError::ALL.iter().find(|e| e.name() == name).map(|e| Self::Authentication(*e)))
            .or_else(|| BigWorldError::ALL.iter().find(|e| e.name() == name).map(|e| Self::BigWorld(*e)))
    }

    pub const fn status(self) -> u16 {
        match self {
            Self::Refused(refusal) => refusal.status(),
            Self::LiveEvents(_)
            | Self::Util(_)
            | Self::AssociationLists(_)
            | Self::UserSessions(_)
            | Self::Authentication(_)
            | Self::BigWorld(_) => COMPONENT_ERROR_STATUS,
        }
    }

    /// PORT(choice) at [`Refusal`]). Never 0, the code of success.
    pub const fn blaze_code(self) -> u32 {
        match self {
            Self::Refused(_) => ERR_SYSTEM,
            Self::LiveEvents(error) => error.blaze_code(),
            Self::Util(error) => error.blaze_code(),
            Self::AssociationLists(error) => error.blaze_code(),
            Self::UserSessions(error) => error.blaze_code(),
            Self::Authentication(error) => error.blaze_code(),
            Self::BigWorld(error) => error.blaze_code(),
        }
    }

    pub const fn component(self) -> Option<Component> {
        match self {
            Self::Refused(_) => None,
            Self::LiveEvents(_) => Some(LiveEventsError::COMPONENT),
            Self::Util(_) => Some(UtilError::COMPONENT),
            Self::AssociationLists(_) => Some(AssociationListsError::COMPONENT),
            Self::UserSessions(_) => Some(UserSessionsError::COMPONENT),
            Self::Authentication(_) => Some(AuthenticationError::COMPONENT),
            Self::BigWorld(_) => Some(BigWorldError::COMPONENT),
        }
    }
}

impl From<Refusal> for ErrorCode {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl From<LiveEventsError> for ErrorCode {
    fn from(error: LiveEventsError) -> Self {
        Self::LiveEvents(error)
    }
}

impl From<UtilError> for ErrorCode {
    fn from(error: UtilError) -> Self {
        Self::Util(error)
    }
}

impl From<AssociationListsError> for ErrorCode {
    fn from(error: AssociationListsError) -> Self {
        Self::AssociationLists(error)
    }
}

impl From<UserSessionsError> for ErrorCode {
    fn from(error: UserSessionsError) -> Self {
        Self::UserSessions(error)
    }
}

impl From<AuthenticationError> for ErrorCode {
    fn from(error: AuthenticationError) -> Self {
        Self::Authentication(error)
    }
}

impl From<BigWorldError> for ErrorCode {
    fn from(error: BigWorldError) -> Self {
        Self::BigWorld(error)
    }
}

impl TryFrom<String> for ErrorCode {
    type Error = &'static str;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::from_name(&name).ok_or("not one of RiderNet's error codes")
    }
}

impl From<ErrorCode> for &'static str {
    fn from(code: ErrorCode) -> Self {
        code.name()
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

// PORT(choice): a suspension's reason and end travel with the refusal and the port's own popup shows them beside the
// disc's `TXT_ONLINE_ACCOUNT_BANNED` (the user's decision of 2026-12-25: "we want a custom reason, also like i said temp
// bans that show until when"); the console's refusal was the Blaze code alone (header +6 of the reply), and its
// selector 0x82532180 had only the disc's text for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suspension {
    pub reason: String,
    pub until: Option<i64>,
}

impl Validate for Suspension {
    fn validate(&self) -> Result<(), Invalid> {
        check_name("suspension.reason", &self.reason, MAX_REASON)?;
        if self.until.is_some_and(|until| until <= 0) {
            return Err(invalid("suspension.until", Reason::OutOfRange));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorAnswer {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suspension: Option<Suspension>,
}

impl ErrorAnswer {
    pub fn new(code: impl Into<ErrorCode>, message: &str) -> Self {
        let mut text: String = message.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let mut end = text.len().min(MAX_MESSAGE);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        Self { code: code.into(), message: text, suspension: None }
    }

    pub fn suspended(suspension: Suspension, message: &str) -> Self {
        Self { suspension: Some(suspension), ..Self::new(AuthenticationError::Banned, message) }
    }

    pub fn from_json(body: &[u8]) -> Result<Self, DecodeError> {
        decode(body, MAX_ERROR_BODY)
    }

    pub fn to_json(&self) -> Result<Vec<u8>, EncodeError> {
        encode(self, MAX_ERROR_BODY)
    }

    pub const fn status(&self) -> u16 {
        self.code.status()
    }

    pub const fn blaze_code(&self) -> u32 {
        self.code.blaze_code()
    }
}

impl Validate for ErrorAnswer {
    fn validate(&self) -> Result<(), Invalid> {
        check_text("message", &self.message, MAX_MESSAGE)?;
        let banned = self.code == ErrorCode::Authentication(AuthenticationError::Banned);
        match &self.suspension {
            Some(suspension) if banned => suspension.validate(),
            None if !banned => Ok(()),
            Some(_) => Err(invalid("suspension", Reason::Inconsistent("only auth_err_banned carries a suspension"))),
            None => Err(invalid("suspension", Reason::Inconsistent("auth_err_banned carries its suspension"))),
        }
    }
}

impl fmt::Display for ErrorAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
