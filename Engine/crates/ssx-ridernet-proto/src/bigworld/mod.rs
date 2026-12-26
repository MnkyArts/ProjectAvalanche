mod datagrams;
pub mod envelope;
pub mod packet;

#[cfg(any(test, feature = "testkit"))]
pub use datagrams::ScriptedDatagrams;
pub use datagrams::{Datagrams, NoDatagrams};

use std::fmt;
use std::net::{Ipv4Addr, SocketAddrV4};

use serde::{Deserialize, Serialize};

use crate::association::MAX_FRIENDS;
use crate::command::define_command;
use crate::common::{Empty, Invalid, Reason, Validate, check_finite, check_len, check_unique, invalid};
use crate::liveevents::EventId;

pub const TIMEOUT_MS: u32 = 10_000;

// PORT(choice): 256: the client adds every accepted `SNDR` to its set at manager+0x6C (0x8289F69C) and empties it only
// at the next join answer (0x8289FE18…0x8289FE40), and command 3 sends that whole set (0x828A0378…0x828A03F0), so the
// service's bound on what it offers bounds the list it is sent; a live event has fewer riders. EA's bound was its own.
pub const MAX_OFFERED: usize = 256;
// PORT(choice): 16 records, each 0x28 bytes of data and its id, well within a queued notification's 4000 bytes
// (`crate::notifications::MAX_NOTIFICATION_BYTES`); the handler 0x8289F5F8 walks any count.
pub const MAX_OFFERED_AT_ONCE: usize = 16;
pub const MAX_INTERESTING: usize = MAX_OFFERED + MAX_FRIENDS;
pub const MAX_STREAM_PAIRS: usize = MAX_OFFERED;
// PORT(choice): 8: the client picks one `SLIP` entry at random (0x8289FC78 `bl 0x831500D0`) and sends a heartbeat to
// every `DNST` entry on the ping timer (0x8289F0CC…0x8289F120); the port's service names one of each. EA's lists were
// its own.
pub const MAX_ADDRESSES: usize = 8;

pub const FLAG_HEAD_TO_HEAD: u32 = 0x4;
pub const SEND_STREAMS: u32 = 0x1;

pub const MASK_POSITION: u32 = 1;
pub const MASK_POSE: u32 = 3;

define_command! {
    Join: BigWorld "bigworld", 1 "join",
    JoinRequest => JoinResponse,
    request 256, response 1024, timeout TIMEOUT_MS
}

define_command! {
    Leave: BigWorld "bigworld", 2 "leave",
    SessionRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    RequestInterestingPlayers: BigWorld "bigworld", 3 "requestInterestingPlayers",
    InterestingPlayersRequest => Empty,
    request 8192, response 64, timeout TIMEOUT_MS
}

define_command! {
    UpdatePlayerStreams: BigWorld "bigworld", 4 "updatePlayerStreams",
    PlayerStreamsRequest => Empty,
    request 8192, response 64, timeout TIMEOUT_MS
}

define_command! {
    RejectInterestingPlayer: BigWorld "bigworld", 5 "rejectInterestingPlayer",
    RejectRequest => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}

define_command! {
    Ping: BigWorld "bigworld", 6 "ping",
    SessionRequest => PingResponse,
    request 64, response 64, timeout TIMEOUT_MS
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bigd([u8; Bigd::BYTES]);

impl Bigd {
    pub const BYTES: usize = 0x28;
    pub const TAG: u32 = 0x4249_4744;
    pub const KIND: u16 = 0x001A;
    pub const VERSION: u8 = 1;
    pub const NAME_BYTES: usize = 0x10;
    pub const FLAGS: u8 = 0x3;

    pub fn new(word: u32, user: u64, name: &[u8], flags: u8) -> Self {
        let mut b = [0u8; Self::BYTES];
        b[0..4].copy_from_slice(&Self::TAG.to_be_bytes());
        b[4..8].copy_from_slice(&word.to_be_bytes());
        b[8..16].copy_from_slice(&user.to_be_bytes());
        let name = name.iter().take(Self::NAME_BYTES).take_while(|c| **c != 0).copied().collect::<Vec<u8>>();
        b[0x10..0x10 + name.len()].copy_from_slice(&name);
        b[0x22..0x24].copy_from_slice(&Self::KIND.to_be_bytes());
        b[0x24] = Self::VERSION;
        b[0x25] = flags & Self::FLAGS;
        Self(b)
    }

    pub const fn from_bytes(bytes: [u8; Self::BYTES]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(&self) -> &[u8; Self::BYTES] {
        &self.0
    }

    fn word_at(&self, at: usize) -> u32 {
        u32::from_be_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }

    pub fn passes(&self) -> bool {
        self.word_at(0) == Self::TAG
            && self.0[0x24] == Self::VERSION
            && u16::from_be_bytes([self.0[0x22], self.0[0x23]]) == Self::KIND
    }

    pub fn word(&self) -> u32 {
        self.word_at(4)
    }

    pub fn user(&self) -> u64 {
        (u64::from(self.word_at(8)) << 32) | u64::from(self.word_at(12))
    }

    pub fn name(&self) -> &[u8] {
        let field = &self.0[0x10..0x10 + Self::NAME_BYTES + 1];
        let end = field.iter().position(|c| *c == 0).unwrap_or(field.len());
        &field[..end]
    }

    pub fn flags(&self) -> u8 {
        self.0[0x25]
    }
}

impl fmt::Debug for Bigd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bigd({})", hex(&self.0))
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        text.push(char::from(DIGITS[usize::from(b >> 4)]));
        text.push(char::from(DIGITS[usize::from(b & 0xF)]));
    }
    text
}

pub(crate) fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    if digits.len() != 2 * N {
        return None;
    }
    let value = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; N];
    for (o, [high, low]) in out.iter_mut().zip(digits.as_chunks::<2>().0) {
        *o = (value(*high)? << 4) | value(*low)?;
    }
    Some(out)
}

impl Serialize for Bigd {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex(&self.0))
    }
}

impl<'de> Deserialize<'de> for Bigd {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        unhex::<{ Bigd::BYTES }>(&text)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("a BIGD block is 80 lowercase hex digits"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinRequest {
    pub event: EventId,
    pub data: Bigd,
}

impl Validate for JoinRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if !self.data.passes() {
            return Err(invalid("data", Reason::Inconsistent("not a BIGD block the game builds")));
        }
        if self.data.flags() & !Bigd::FLAGS != 0 {
            return Err(invalid("data", Reason::Inconsistent("a flag the game never sets")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct UdpAddress(SocketAddrV4);

impl UdpAddress {
    pub fn new(address: SocketAddrV4) -> Option<Self> {
        let ip = address.ip();
        let unicast = !ip.is_unspecified() && !ip.is_broadcast() && !ip.is_multicast();
        (unicast && address.port() != 0).then_some(Self(address))
    }

    pub const fn get(self) -> SocketAddrV4 {
        self.0
    }
}

impl TryFrom<String> for UdpAddress {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let address: SocketAddrV4 = text.parse().map_err(|_| "a UDP address is a.b.c.d:port")?;
        Self::new(address).ok_or("a UDP address is a unicast IPv4 address and a port other than 0")
    }
}

impl From<UdpAddress> for String {
    fn from(address: UdpAddress) -> Self {
        address.0.to_string()
    }
}

impl Default for UdpAddress {
    fn default() -> Self {
        Self(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1000))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HashingConfig {
    pub min: f32,
    pub max: f32,
    pub bits: i32,
}

pub const MAX_HASH_BITS: i32 = 10;

impl HashingConfig {
    pub fn shift(&self) -> i32 {
        let range = packet::fctidz_low(self.max - self.min);
        let k = (1..=31).find(|k| range <= 1u32 << k).unwrap_or(32);
        k - self.bits
    }
}

impl Validate for HashingConfig {
    // PORT(choice): these bounds refuse a hostile answer the console's quantiser would turn into shifts of 32 and more
    // (`srw`/`slw` then give 0) or a packed word whose coordinates overlap; the service's values (`config/bigworld.rs`)
    // are within them. The console trusted EA's server.
    fn validate(&self) -> Result<(), Invalid> {
        check_finite("hashing.min", self.min)?;
        check_finite("hashing.max", self.max)?;
        if !(1..=MAX_HASH_BITS).contains(&self.bits) {
            return Err(invalid("hashing.bits", Reason::OutOfRange));
        }
        let range = self.max - self.min;
        if !(range >= (1u32 << self.bits) as f32 && range <= (1u32 << 30) as f32) {
            return Err(invalid("hashing.max", Reason::OutOfRange));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendConfig {
    pub flags: u32,
    pub min_period: f32,
    pub max_period: f32,
    pub current: u8,
    pub keep_alive: u8,
}

// PORT(choice): 86 400 s (a day) on MINR and MAXR, and a ping period of at least 1 s (`KEEP` 0 would ping, heartbeat and
// send command 6 on every tick of the session, 0x828A044C…0x828A0490): a hostile answer gets no more from a client. The
// console's defaults are MINR 10 000, MAXR 10 001 and KEEP 600 (0x8289F970…0x8289F994).
pub const MAX_PERIOD_S: f32 = 86_400.0;

impl Validate for SendConfig {
    fn validate(&self) -> Result<(), Invalid> {
        check_finite("send.min_period", self.min_period)?;
        check_finite("send.max_period", self.max_period)?;
        if !(0.0..=MAX_PERIOD_S).contains(&self.min_period) {
            return Err(invalid("send.min_period", Reason::OutOfRange));
        }
        if !(self.min_period..=MAX_PERIOD_S).contains(&self.max_period) {
            return Err(invalid("send.max_period", Reason::OutOfRange));
        }
        if self.keep_alive == 0 {
            return Err(invalid("send.keep_alive", Reason::OutOfRange));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinResponse {
    pub time: u64,
    pub player: u32,
    pub servers: Vec<UdpAddress>,
    pub downstream: Vec<UdpAddress>,
    pub hashing: HashingConfig,
    pub send: SendConfig,
    pub head_to_head_send: Option<SendConfig>,
    pub stream_key: envelope::StreamKey,
}

impl Validate for JoinResponse {
    // PORT(choice): a client sends its datagrams only to the service's own addresses: a `DNST` entry that is not in
    // `SLIP` is refused, so a hostile answer cannot point a client's heartbeats at a third party. The console sent one
    // to every `DNST` entry EA's server named.
    fn validate(&self) -> Result<(), Invalid> {
        if self.player == 0 {
            return Err(invalid("player", Reason::OutOfRange));
        }
        if self.servers.is_empty() {
            return Err(invalid("servers", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("servers", &self.servers, MAX_ADDRESSES)?;
        check_len("downstream", &self.downstream, MAX_ADDRESSES)?;
        if self.downstream.iter().any(|d| !self.servers.contains(d)) {
            return Err(invalid("downstream", Reason::Inconsistent("an address that is not one of the servers")));
        }
        self.hashing.validate()?;
        self.send.validate()?;
        self.head_to_head_send.as_ref().map_or(Ok(()), Validate::validate)
    }
}

// PORT(choice): every command after the join names the session it is for, because the service answers an account's
// requests from any of its connections and two games of one account may each be in a session: a command of a game whose
// session ended (replaced by another game's join, or timed out) is then refused (`BIGWORLD_ERR_INVALID_STREAM_ID`)
// instead of acting on the other game's. The console's Blaze connection was its session's own; `leave` and `ping` carry
// no field of the game's (`Blaze::BigWorld` sends an empty request), commands 3 to 5 carry theirs beside this one.
pub type Session = u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRequest {
    pub session: Session,
}

impl Validate for SessionRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_session(self.session)
    }
}

fn check_session(session: Session) -> Result<(), Invalid> {
    if session == 0 {
        return Err(invalid("session", Reason::OutOfRange));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterestingPlayersRequest {
    pub session: Session,
    pub hash: u32,
    pub flags: u32,
    pub players: Vec<u32>,
}

impl Validate for InterestingPlayersRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_session(self.session)?;
        if self.flags & !FLAG_HEAD_TO_HEAD != 0 {
            return Err(invalid("flags", Reason::Inconsistent("a flag the game never sets")));
        }
        check_len("players", &self.players, MAX_INTERESTING)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StreamMask {
    pub player: u32,
    pub mask: u32,
}

impl Validate for StreamMask {
    fn validate(&self) -> Result<(), Invalid> {
        if self.mask != MASK_POSITION && self.mask != MASK_POSE {
            return Err(invalid("mask", Reason::Inconsistent("a mask the game never sends")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerStreamsRequest {
    pub session: Session,
    pub streams: Vec<StreamMask>,
}

impl Validate for PlayerStreamsRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_session(self.session)?;
        if self.streams.is_empty() {
            return Err(invalid("streams", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("streams", &self.streams, MAX_STREAM_PAIRS)?;
        self.streams.iter().try_for_each(Validate::validate)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RejectRequest {
    pub session: Session,
    pub player: u32,
}

impl Validate for RejectRequest {
    fn validate(&self) -> Result<(), Invalid> {
        check_session(self.session)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PingResponse {
    pub time: u64,
}

impl Validate for PingResponse {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterestingPlayer {
    pub player: u32,
    pub data: Bigd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterestingPlayers {
    // PORT(choice): the service queues a notification for an account's connections, and two games of one account may
    // each hold a session, so the notification names the session it is for and a game takes it only for its own; the
    // console's Blaze connection was its session's own.
    pub to: Session,
    pub players: Vec<InterestingPlayer>,
}

impl Validate for InterestingPlayers {
    fn validate(&self) -> Result<(), Invalid> {
        if self.to == 0 {
            return Err(invalid("to", Reason::OutOfRange));
        }
        if self.players.is_empty() {
            return Err(invalid("players", Reason::TooFew { min: 1, got: 0 }));
        }
        check_len("players", &self.players, MAX_OFFERED_AT_ONCE)?;
        let ids: Vec<u32> = self.players.iter().map(|p| p.player).collect();
        check_unique("players", &ids)
    }
}
