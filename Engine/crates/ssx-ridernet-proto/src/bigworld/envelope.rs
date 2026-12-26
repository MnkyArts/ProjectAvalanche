// PORT(choice): the game's packet carries no key (its validator tests the magic, the type and the length alone,
// 0x828A08F8, and the receiver maps the u32 at +4 to a record, 0x82539588), so the port wraps it: the join answer hands
// the client a random 32-byte key over HTTPS, from which BLAKE3's key derivation makes one key per direction; every
// datagram is numbered and authenticated, so nobody without the key can send as a session, a datagram is taken once, and
// one direction's datagrams are never taken for the other's. The service relays a game packet only from the address the
// session proved it holds (a challenge's cookie answered from it) and only to such addresses (the service's
// relay). The console sent the bare packets to and from EA's servers over its own network.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::packet;

pub const MAGIC: [u8; 4] = *b"RNBW";
pub const VERSION: u8 = 1;
pub const HEADER_BYTES: usize = 0x14;
pub const TAG_BYTES: usize = 32;
pub const COOKIE_BYTES: usize = 8;
pub const MAX_DATAGRAM_BYTES: usize = HEADER_BYTES + packet::RECEIVE_BYTES + TAG_BYTES;
pub const MIN_DATAGRAM_BYTES: usize = HEADER_BYTES + packet::HEARTBEAT_BYTES + TAG_BYTES;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Stream = 1,
    Relay = 2,
    Challenge = 3,
    Answer = 4,
}

impl Kind {
    fn of(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::Stream),
            2 => Some(Self::Relay),
            3 => Some(Self::Challenge),
            4 => Some(Self::Answer),
            _ => None,
        }
    }

    pub const fn direction(self) -> Direction {
        match self {
            Self::Stream | Self::Answer => Direction::ToService,
            Self::Relay | Self::Challenge => Direction::ToClient,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    ToService,
    ToClient,
}

#[derive(Clone, PartialEq, Eq)]
pub struct StreamKey([u8; 32]);

impl StreamKey {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn keys(&self) -> Keys {
        Keys {
            to_service: blake3::derive_key("Project Avalanche RiderNet BigWorld 1 client to service", &self.0),
            to_client: blake3::derive_key("Project Avalanche RiderNet BigWorld 1 service to client", &self.0),
        }
    }
}

impl Drop for StreamKey {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

impl fmt::Debug for StreamKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StreamKey(..)")
    }
}

impl Serialize for StreamKey {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::hex(&self.0))
    }
}

impl<'de> Deserialize<'de> for StreamKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = zeroize::Zeroizing::new(String::deserialize(deserializer)?);
        super::unhex::<32>(&text)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom("a stream key is 64 lowercase hex digits"))
    }
}

#[derive(Clone)]
pub struct Keys {
    to_service: [u8; 32],
    to_client: [u8; 32],
}

impl Keys {
    fn of(&self, direction: Direction) -> &[u8; 32] {
        match direction {
            Direction::ToService => &self.to_service,
            Direction::ToClient => &self.to_client,
        }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.to_service);
        zeroize::Zeroize::zeroize(&mut self.to_client);
    }
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Keys(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opened<'a> {
    pub kind: Kind,
    pub session: u32,
    pub sequence: u64,
    pub body: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    Size,
    Header,
    Direction,
    Sequence,
    Tag,
    Replay,
    Body,
    Sender,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub kind: Kind,
    pub session: u32,
    pub sequence: u64,
}

pub fn header(datagram: &[u8]) -> Result<Header, Refusal> {
    if !(MIN_DATAGRAM_BYTES..=MAX_DATAGRAM_BYTES).contains(&datagram.len()) {
        return Err(Refusal::Size);
    }
    let kind = Kind::of(datagram[5]).ok_or(Refusal::Header)?;
    if datagram[0..4] != MAGIC || datagram[4] != VERSION || datagram[6..8] != [0, 0] {
        return Err(Refusal::Header);
    }
    let session = u32::from_le_bytes([datagram[8], datagram[9], datagram[10], datagram[11]]);
    let mut sequence = [0u8; 8];
    sequence.copy_from_slice(&datagram[12..20]);
    let sequence = u64::from_le_bytes(sequence);
    if sequence == 0 {
        return Err(Refusal::Sequence);
    }
    Ok(Header { kind, session, sequence })
}

fn tag(keys: &Keys, direction: Direction, signed: &[u8]) -> [u8; TAG_BYTES] {
    *blake3::keyed_hash(keys.of(direction), signed).as_bytes()
}

pub fn seal(keys: &Keys, kind: Kind, session: u32, sequence: u64, body: &[u8]) -> Option<Vec<u8>> {
    let len = HEADER_BYTES + body.len() + TAG_BYTES;
    if sequence == 0 || !(MIN_DATAGRAM_BYTES..=MAX_DATAGRAM_BYTES).contains(&len) {
        return None;
    }
    let mut datagram = Vec::with_capacity(len);
    datagram.extend_from_slice(&MAGIC);
    datagram.extend_from_slice(&[VERSION, kind as u8, 0, 0]);
    datagram.extend_from_slice(&session.to_le_bytes());
    datagram.extend_from_slice(&sequence.to_le_bytes());
    datagram.extend_from_slice(body);
    let mac = tag(keys, kind.direction(), &datagram);
    datagram.extend_from_slice(&mac);
    Some(datagram)
}

pub fn open<'a>(keys: &Keys, direction: Direction, datagram: &'a [u8]) -> Result<Opened<'a>, Refusal> {
    let head = header(datagram)?;
    if head.kind.direction() != direction {
        return Err(Refusal::Direction);
    }
    let (signed, mac) = datagram.split_at(datagram.len() - TAG_BYTES);
    let expected = blake3::Hash::from(tag(keys, direction, signed));
    let mut given = [0u8; TAG_BYTES];
    given.copy_from_slice(mac);
    if expected != blake3::Hash::from(given) {
        return Err(Refusal::Tag);
    }
    let body = &signed[HEADER_BYTES..];
    match head.kind {
        Kind::Stream | Kind::Relay => {
            packet::accepts(body).ok_or(Refusal::Body)?;
            if head.kind == Kind::Stream && u32::from_le_bytes([body[4], body[5], body[6], body[7]]) != head.session {
                return Err(Refusal::Sender);
            }
        }
        Kind::Challenge | Kind::Answer => {
            if body.len() != COOKIE_BYTES {
                return Err(Refusal::Body);
            }
        }
    }
    Ok(Opened { kind: head.kind, session: head.session, sequence: head.sequence, body })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplayWindow {
    highest: u64,
    seen: u64,
}

impl ReplayWindow {
    pub const SPAN: u64 = 64;

    pub const fn from(highest: u64) -> Self {
        Self { highest, seen: u64::MAX }
    }

    pub fn fresh(&self, sequence: u64) -> bool {
        if sequence > self.highest {
            return true;
        }
        let behind = self.highest - sequence;
        behind < Self::SPAN && self.seen & (1 << behind) == 0
    }

    pub fn take(&mut self, sequence: u64) -> bool {
        if !self.fresh(sequence) {
            return false;
        }
        if sequence > self.highest {
            let ahead = sequence - self.highest;
            self.seen = if ahead >= Self::SPAN { 0 } else { self.seen << ahead };
            self.seen |= 1;
            self.highest = sequence;
        } else {
            self.seen |= 1 << (self.highest - sequence);
        }
        true
    }

    pub const fn highest(&self) -> u64 {
        self.highest
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Received<'a> {
    Packet(&'a [u8]),
    Answer(Vec<u8>),
}

pub struct ClientChannel {
    keys: Keys,
    session: u32,
    next: u64,
    inbound: ReplayWindow,
}

impl fmt::Debug for ClientChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientChannel").field("session", &self.session).field("next", &self.next).finish()
    }
}

impl ClientChannel {
    pub fn new(key: &StreamKey, session: u32) -> Self {
        Self { keys: key.keys(), session, next: 1, inbound: ReplayWindow::default() }
    }

    pub const fn session(&self) -> u32 {
        self.session
    }

    pub fn stream(&mut self, packet: &[u8]) -> Option<Vec<u8>> {
        packet::accepts(packet)?;
        if packet.get(4..8)? != self.session.to_le_bytes() {
            return None;
        }
        self.sealed(Kind::Stream, packet)
    }

    pub fn receive<'a>(&mut self, datagram: &'a [u8]) -> Result<Received<'a>, Refusal> {
        let opened = open(&self.keys, Direction::ToClient, datagram)?;
        if opened.session != self.session {
            return Err(Refusal::Header);
        }
        if !self.inbound.take(opened.sequence) {
            return Err(Refusal::Replay);
        }
        match opened.kind {
            Kind::Relay => Ok(Received::Packet(opened.body)),
            Kind::Challenge => self.sealed(Kind::Answer, opened.body).map(Received::Answer).ok_or(Refusal::Body),
            Kind::Stream | Kind::Answer => Err(Refusal::Direction),
        }
    }

    fn sealed(&mut self, kind: Kind, body: &[u8]) -> Option<Vec<u8>> {
        let sequence = self.next;
        let datagram = seal(&self.keys, kind, self.session, sequence, body)?;
        self.next = self.next.checked_add(1)?;
        Some(datagram)
    }
}
