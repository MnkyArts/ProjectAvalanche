use std::net::{Ipv4Addr, SocketAddrV4};

use super::{fits, reason, refuses_unknown_field, round_trip};
use crate::bigworld::envelope::{self, Direction, Kind as Carried, Refusal, ReplayWindow, StreamKey};
use crate::bigworld::packet::{self, Kind, Stream};
use crate::bigworld::*;
use crate::liveevents::EventId;
use crate::notifications::{MAX_NOTIFICATION_BYTES, Notification};
use crate::{BigWorldError, Component, Endpoint, ErrorCode, Reason, Validate};

fn block() -> Bigd {
    Bigd::new(0xFFFF_FFFF, u64::MAX, b"sixteen_bytes_xx", 0x3)
}

fn address(n: u8) -> UdpAddress {
    UdpAddress::new(SocketAddrV4::new(Ipv4Addr::new(255, 255, 255, n), 65535)).expect("a unicast address")
}

fn join_response() -> JoinResponse {
    let servers: Vec<UdpAddress> = (0..MAX_ADDRESSES as u8).map(|n| address(200 + n)).collect();
    JoinResponse {
        time: i64::MAX as u64,
        player: u32::MAX,
        downstream: servers.clone(),
        servers,
        hashing: HashingConfig { min: -131_072.0, max: 131_072.0, bits: 10 },
        send: SendConfig { flags: u32::MAX, min_period: 0.1, max_period: 0.2, current: 255, keep_alive: 255 },
        head_to_head_send: Some(SendConfig {
            flags: u32::MAX,
            min_period: MAX_PERIOD_S / 3.0,
            max_period: MAX_PERIOD_S / 3.0,
            current: 255,
            keep_alive: 255,
        }),
        stream_key: StreamKey::from_bytes([0xAB; 32]),
    }
}

#[test]
fn the_bigd_block_is_0x824b57a0s() {
    let b = Bigd::new(0x0102_0304, 0x1122_3344_5566_7788, b"rider\0garbage", 0xFF);
    let bytes = b.bytes();
    assert_eq!(&bytes[0..4], b"BIGD");
    assert_eq!(&bytes[4..8], &[1, 2, 3, 4]);
    assert_eq!(&bytes[8..16], &[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    assert_eq!(&bytes[0x10..0x16], b"rider\0");
    assert!(bytes[0x15..0x22].iter().all(|c| *c == 0), "after the NUL, +0x20 and +0x21: 0");
    assert_eq!(&bytes[0x22..0x26], &[0x00, 0x1A, 0x01, 0x03]);
    assert_eq!(&bytes[0x26..0x28], &[0, 0]);
    assert!(b.passes());
    assert_eq!((b.word(), b.user(), b.name(), b.flags()), (0x0102_0304, 0x1122_3344_5566_7788, &b"rider"[..], 3));
    assert_eq!(Bigd::new(0, 0, b"seventeen_bytes_x", 0).name(), b"seventeen_bytes_");
    let mut torn = *block().bytes();
    torn[0x24] = 2;
    assert!(!Bigd::from_bytes(torn).passes());
    torn = *block().bytes();
    torn[0x23] = 0x1B;
    assert!(!Bigd::from_bytes(torn).passes());
    torn = *block().bytes();
    torn[0] = b'b';
    assert!(!Bigd::from_bytes(torn).passes());
    let full = Bigd::from_bytes(*block().bytes());
    assert_eq!(full.name(), b"sixteen_bytes_xx");
}

#[test]
fn the_bigd_block_is_80_lowercase_hex_digits() {
    let json = serde_json::to_string(&block()).expect("writes");
    assert_eq!(json.len(), 82);
    assert_eq!(serde_json::from_str::<Bigd>(&json).expect("reads"), block());
    for bad in [&json[..80], &json.to_uppercase(), "\"\"", "1", &format!("\"{}0\"", &json[1..81])] {
        assert!(serde_json::from_str::<Bigd>(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_commands_and_their_limits() {
    let paths = [Join::PATH, Leave::PATH, RequestInterestingPlayers::PATH, UpdatePlayerStreams::PATH];
    assert_eq!(
        paths,
        [
            "/v1/bigworld/join",
            "/v1/bigworld/leave",
            "/v1/bigworld/requestInterestingPlayers",
            "/v1/bigworld/updatePlayerStreams"
        ]
    );
    assert_eq!(RejectInterestingPlayer::PATH, "/v1/bigworld/rejectInterestingPlayer");
    assert_eq!(Ping::PATH, "/v1/bigworld/ping");
    assert_eq!(Component::BigWorld.key(), 0x0801);

    let join = JoinRequest { event: EventId::new(u32::MAX).expect("event"), data: block() };
    round_trip::<Join>(&join, &join_response());
    fits(&join, Join::MAX_REQUEST_BYTES);
    fits(&join_response(), Join::MAX_RESPONSE_BYTES);
    refuses_unknown_field::<JoinRequest>(&join, &[]);
    refuses_unknown_field::<JoinResponse>(&join_response(), &[]);
    refuses_unknown_field::<JoinResponse>(&join_response(), &["hashing"]);
    refuses_unknown_field::<JoinResponse>(&join_response(), &["send"]);

    let most = InterestingPlayersRequest {
        session: u32::MAX,
        hash: u32::MAX,
        flags: FLAG_HEAD_TO_HEAD,
        players: vec![u32::MAX; MAX_INTERESTING],
    };
    fits(&most, RequestInterestingPlayers::MAX_REQUEST_BYTES);
    refuses_unknown_field::<InterestingPlayersRequest>(&most, &[]);
    let streams = PlayerStreamsRequest {
        session: u32::MAX,
        streams: vec![StreamMask { player: u32::MAX, mask: MASK_POSE }; MAX_STREAM_PAIRS],
    };
    fits(&streams, UpdatePlayerStreams::MAX_REQUEST_BYTES);
    refuses_unknown_field::<PlayerStreamsRequest>(&streams, &["streams", "0"]);
    fits(&RejectRequest { session: u32::MAX, player: u32::MAX }, RejectInterestingPlayer::MAX_REQUEST_BYTES);
    fits(&SessionRequest { session: u32::MAX }, Leave::MAX_REQUEST_BYTES);
    assert!(SessionRequest { session: 0 }.validate().is_err());
    assert!(RejectRequest { session: 0, player: 1 }.validate().is_err());
    fits(&PingResponse { time: u64::MAX }, Ping::MAX_RESPONSE_BYTES);
}

#[test]
fn hostile_join_answers_are_refused() {
    let mut answer = join_response();
    answer.player = 0;
    assert_eq!(reason(&answer), Reason::OutOfRange);
    answer = join_response();
    answer.servers.clear();
    answer.downstream.clear();
    assert!(matches!(reason(&answer), Reason::TooFew { .. }));
    answer = join_response();
    answer.servers.push(address(1));
    assert!(matches!(reason(&answer), Reason::TooMany { .. }));
    answer = join_response();
    answer.downstream = vec![UdpAddress::new(SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 1), 9)).expect("addr")];
    assert!(matches!(reason(&answer), Reason::Inconsistent(_)), "a heartbeat to a third party");
    for (min, max, bits) in [(0.0, 1023.0, 10), (0.0, 2f32.powi(31), 10), (0.0, 1024.0, 11), (0.0, 1024.0, 0)] {
        answer = join_response();
        answer.hashing = HashingConfig { min, max, bits };
        assert!(answer.validate().is_err(), "{min} {max} {bits}");
    }
    answer = join_response();
    answer.hashing.max = f32::NAN;
    assert_eq!(reason(&answer), Reason::NotFinite);
    for send in [
        SendConfig { keep_alive: 0, ..join_response().send },
        SendConfig { min_period: -0.1, ..join_response().send },
        SendConfig { min_period: 0.3, ..join_response().send },
        SendConfig { max_period: MAX_PERIOD_S * 2.0, ..join_response().send },
        SendConfig { max_period: f32::INFINITY, ..join_response().send },
    ] {
        answer = join_response();
        answer.send = send;
        assert!(answer.validate().is_err(), "{send:?}");
    }
    for text in ["0.0.0.0:1", "1.2.3.4:0", "255.255.255.255:1", "224.0.0.1:1", "[::1]:5", "host:5"] {
        assert!(serde_json::from_str::<UdpAddress>(&format!("\"{text}\"")).is_err(), "{text}");
    }
    let mut join = JoinRequest { event: EventId::new(1).expect("event"), data: block() };
    join.data = Bigd::from_bytes([0; Bigd::BYTES]);
    assert!(matches!(reason(&join), Reason::Inconsistent(_)));
    let mut flagged = *block().bytes();
    flagged[0x25] = 0x4;
    join.data = Bigd::from_bytes(flagged);
    assert!(matches!(reason(&join), Reason::Inconsistent(_)));
}

#[test]
fn the_quantisers_shift_is_0x8289e8c0s() {
    let port = HashingConfig { min: -131_072.0, max: 131_072.0, bits: 10 };
    assert_eq!(port.shift(), 8, "a range of 2^18 in 10 bits");
    assert_eq!(HashingConfig { min: 0.0, max: 2.0, bits: 1 }.shift(), 0);
    assert_eq!(HashingConfig { min: 0.0, max: 3.0, bits: 1 }.shift(), 1);
    assert_eq!(HashingConfig { min: 0.0, max: 1024.5, bits: 10 }.shift(), 0, "fctidz truncates");
    assert_eq!(HashingConfig { min: 0.0, max: 1025.0, bits: 10 }.shift(), 1);
    let packed = packet::pack_position([256.0, 512.0, 768.0], port.min, port.bits, port.shift());
    assert_eq!(packed, (((131_072 + 512) >> 8) << 20) | (((131_072 + 256) >> 8) << 10) | ((131_072 + 768) >> 8));
    assert_eq!(packet::pack_position([0.0; 3], 0.0, 10, 32), 0, "srw by 32 gives 0");
}

#[test]
fn the_interesting_players_requests_and_masks() {
    let mut request = InterestingPlayersRequest { session: 1, hash: 0, flags: 0, players: vec![0, 0, 7] };
    assert_eq!(request.validate(), Ok(()), "3.02 copies UID 0 and repeats as it holds them");
    request.flags = 0x1;
    assert!(matches!(reason(&request), Reason::Inconsistent(_)));
    request.flags = 0;
    request.players = vec![1; MAX_INTERESTING + 1];
    assert!(matches!(reason(&request), Reason::TooMany { .. }));
    for mask in [0, 2, 4, 7, u32::MAX] {
        let streams = PlayerStreamsRequest { session: 1, streams: vec![StreamMask { player: 1, mask }] };
        assert!(matches!(reason(&streams), Reason::Inconsistent(_)), "{mask}");
    }
    let streams =
        PlayerStreamsRequest { session: 1, streams: vec![StreamMask { player: 1, mask: 1 }; MAX_STREAM_PAIRS + 1] };
    assert!(matches!(reason(&streams), Reason::TooMany { .. }));
    let streams = PlayerStreamsRequest { session: 1, streams: Vec::new() };
    assert!(matches!(reason(&streams), Reason::TooFew { .. }));
    let streams = PlayerStreamsRequest { session: 0, streams: vec![StreamMask { player: 1, mask: 1 }] };
    assert_eq!(reason(&streams), Reason::OutOfRange);
}

#[test]
fn notification_0x65_and_its_limits() {
    let players = (1..=MAX_OFFERED_AT_ONCE as u32)
        .map(|n| InterestingPlayer { player: u32::MAX - n, data: block() })
        .collect::<Vec<_>>();
    let note = Notification::InterestingPlayers(InterestingPlayers { to: u32::MAX, players: players.clone() });
    assert_eq!((note.id(), note.component(), note.kind()), (0x65, Component::BigWorld, "interesting_players"));
    let bytes = note.to_json().expect("the largest fits");
    assert!(bytes.len() <= MAX_NOTIFICATION_BYTES, "{}", bytes.len());
    assert_eq!(Notification::from_json(&bytes).expect("reads"), note);
    let mut more = players.clone();
    more.push(InterestingPlayer { player: 1, data: block() });
    assert!(InterestingPlayers { to: 1, players: more }.validate().is_err());
    let mut twice = players[..2].to_vec();
    twice[1].player = twice[0].player;
    assert!(InterestingPlayers { to: 1, players: twice }.validate().is_err());
    assert!(InterestingPlayers { to: 0, players: players[..1].to_vec() }.validate().is_err());
    assert!(InterestingPlayers { to: 1, players: Vec::new() }.validate().is_err());
    let odd = InterestingPlayer { player: 1, data: Bigd::from_bytes([0xEE; Bigd::BYTES]) };
    assert_eq!(InterestingPlayers { to: 1, players: vec![odd] }.validate(), Ok(()));
}

#[test]
fn the_five_bigworld_errors() {
    let codes: Vec<u32> = BigWorldError::ALL.iter().map(|e| e.blaze_code()).collect();
    assert_eq!(codes, [0x0001_0801, 0x0002_0801, 0x0003_0801, 0x0004_0801, 0x0005_0801]);
    assert_eq!(BigWorldError::Disabled.name(), "bigworld_err_disabled");
    for error in BigWorldError::ALL {
        let code = ErrorCode::from(*error);
        assert_eq!(code.component(), Some(Component::BigWorld));
        assert_eq!(ErrorCode::from_name(error.name()), Some(code));
        assert_eq!(code.status(), crate::error::COMPONENT_ERROR_STATUS);
    }
}

fn stream_packet(id: u32) -> Vec<u8> {
    let posi = [0x11u8; packet::POSI_BYTES];
    let gmpy = [0x22u8; packet::GMPY_BYTES];
    packet::pack(Kind::Stream, 0x0102_0304_0506_0708, id, 0xA1B2_C3D4, 0.5, &[&posi, &gmpy], packet::SEND_BUFFER_BYTES)
}

#[test]
fn the_position_packet_is_0x828aaf70s() {
    let bytes = stream_packet(0xDEAD_BEEF);
    assert_eq!(bytes.len(), packet::STREAM_BYTES);
    assert_eq!(bytes.len(), 279);
    assert_eq!(&bytes[0..4], &[0x00, 0x01, 0x01, 0xB3]);
    assert_eq!(&bytes[4..8], &[0xEF, 0xBE, 0xAD, 0xDE]);
    assert_eq!(&bytes[8..16], &[8, 7, 6, 5, 4, 3, 2, 1]);
    assert_eq!(&bytes[16..20], &[0xD4, 0xC3, 0xB2, 0xA1]);
    assert_eq!(bytes[20], 127, "trunc(0.5 × 255)");
    assert_eq!(&bytes[21..24], &[0, 0, 0]);
    assert_eq!(bytes[24], 12);
    assert_eq!(bytes[37], 0xF0);
    assert_eq!(bytes[278], 0, "the terminator");
    let stream = Stream::new(&bytes).expect("the validator takes it");
    assert_eq!(
        (stream.sender(), stream.time(), stream.packed(), stream.scale()),
        (0xDEAD_BEEF, 0x0102_0304_0506_0708, 0xA1B2_C3D4, 127)
    );
    let records: Vec<_> = stream.records().collect();
    assert_eq!(records.len(), 2);
    assert_eq!((records[0].index, records[0].payload), (0, &[0x11u8; 12][..]));
    assert_eq!((records[1].index, records[1].payload.len()), (1, 0xF0));
    let cut = stream.first_records(1);
    assert_eq!(cut.len(), 0x18 + 13 + 1);
    let cut = Stream::new(&cut).expect("a packet");
    assert_eq!(cut.records().map(|r| r.payload.len()).collect::<Vec<_>>(), [12]);
    assert_eq!(packet::accepts(&packet::heartbeat(7)), Some(Kind::Heartbeat));
    assert_eq!(packet::heartbeat(7), [0, 0, 1, 0xB3, 7, 0, 0, 0]);
}

#[test]
fn the_packer_skips_what_does_not_fit_and_scales_as_the_console() {
    let big = [0u8; 476];
    assert_eq!(
        packet::pack(Kind::Stream, 0, 1, 0, 0.0, &[&big], 0x1F4).len(),
        0x19,
        "476 + 1 bytes do not fit 0x1F4 − 0x18"
    );
    let long = packet::pack(Kind::Stream, 0, 1, 0, 0.0, &[&[7u8; 300]], 0x1F4);
    assert_eq!((long.len(), long[0x18]), (0x18 + 1 + 44 + 1, 44));
    assert!(packet::pack(Kind::Stream, 0, 1, 0, 0.0, &[], 0x18).is_empty());
    assert_eq!(packet::pack(Kind::Heartbeat, 0, 1, 0, 0.0, &[], 0x32).len(), 8);
    assert_eq!(packet::scale_byte(2.0), 255);
    assert_eq!(packet::scale_byte(-1.0), 255, "the low word of a negative fctidz compared unsigned");
    assert_eq!(packet::scale_byte(f32::NAN), 0);
    assert_eq!(packet::send_scale(0.1, 0.1, 0.2), 0.0);
    assert_eq!(packet::send_scale(0.3, 0.1, 0.2), 1.0);
    assert_eq!(packet::send_scale(0.1, 0.1, 0.1), 1.0, "MAXR = MINR: NaN takes the 1");
    assert!((packet::send_scale(0.15, 0.1, 0.2) - 0.5).abs() < 1e-6);
    assert_eq!(packet::period_ms(0, 0.1, 0.2), 100);
    assert_eq!(packet::period_ms(255, 0.1, 0.2), 200);
    assert_eq!(packet::fctidz(f32::NAN), i64::MIN);
    assert_eq!(packet::fctidz(-1.5), -1);
    assert_eq!(packet::fctidz(1e30), i64::MAX);
}

#[test]
fn the_validator_and_the_walk_refuse_what_the_console_refuses() {
    assert_eq!(packet::accepts(&[0, 1, 1, 0xB3, 0, 0, 0]), None, "under 8 bytes");
    assert_eq!(packet::accepts(&[0, 2, 1, 0xB3, 0, 0, 0, 0]), None, "type 2");
    assert_eq!(packet::accepts(&[0, 0, 1, 0xB4, 0, 0, 0, 0]), None, "magic");
    assert_eq!(packet::accepts(&[0x55, 0, 1, 0xB3, 0, 0, 0, 0]), Some(Kind::Heartbeat), "the low byte is not tested");
    let mut short = stream_packet(1);
    short.truncate(0x18);
    assert_eq!(packet::accepts(&short), None, "a type 1 needs 0x19 bytes");
    let mut torn = stream_packet(1);
    torn.truncate(0x18 + 13 + 50);
    let walked: Vec<_> = Stream::new(&torn).expect("a packet").records().map(|r| r.payload.len()).collect();
    assert_eq!(walked, [12]);
    let mut zeros = stream_packet(1)[..0x18].to_vec();
    zeros.extend_from_slice(&[0; 10]);
    assert_eq!(Stream::new(&zeros).expect("a packet").records().count(), 9);
}

#[test]
fn hostile_bytes_never_panic() {
    let keys = StreamKey::from_bytes([7; 32]).keys();
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for round in 0..20_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let len = (state % (envelope::MAX_DATAGRAM_BYTES as u64 + 40)) as usize;
        let mut bytes: Vec<u8> = (0..len).map(|i| (state.rotate_left(i as u32 % 64) as u8) ^ i as u8).collect();
        if round % 3 == 0 && bytes.len() >= 8 {
            bytes[0..4].copy_from_slice(&[0, 1, 1, 0xB3]);
        }
        if let Some(stream) = Stream::new(&bytes) {
            assert!(stream.records().count() < bytes.len());
            let _ = stream.first_records(1);
        }
        let _ = envelope::header(&bytes);
        let _ = envelope::open(&keys, Direction::ToService, &bytes);
        let _ = envelope::open(&keys, Direction::ToClient, &bytes);
    }
}

#[test]
fn the_envelope_authenticates_numbers_and_directs() {
    let key = StreamKey::from_bytes([9; 32]);
    let keys = key.keys();
    let game = stream_packet(42);
    let datagram = envelope::seal(&keys, Carried::Stream, 42, 1, &game).expect("fits");
    assert_eq!(datagram.len(), envelope::HEADER_BYTES + 279 + envelope::TAG_BYTES);
    let opened = envelope::open(&keys, Direction::ToService, &datagram).expect("opens");
    assert_eq!((opened.kind, opened.session, opened.sequence, opened.body), (Carried::Stream, 42, 1, &game[..]));
    assert_eq!(envelope::open(&keys, Direction::ToClient, &datagram), Err(Refusal::Direction));
    let other = StreamKey::from_bytes([8; 32]).keys();
    assert_eq!(envelope::open(&other, Direction::ToService, &datagram), Err(Refusal::Tag));
    for at in [5usize, 8, 12, 30, datagram.len() - 1] {
        let mut flipped = datagram.clone();
        flipped[at] ^= 1;
        assert!(envelope::open(&keys, Direction::ToService, &flipped).is_err(), "byte {at}");
    }
    let spoof = envelope::seal(&keys, Carried::Stream, 43, 2, &game).expect("fits");
    assert_eq!(envelope::open(&keys, Direction::ToService, &spoof), Err(Refusal::Sender));
    let relay = envelope::seal(&keys, Carried::Relay, 43, 2, &game).expect("fits");
    assert_eq!(envelope::open(&keys, Direction::ToClient, &relay).map(|o| o.body.len()), Ok(279));
    let cookie = envelope::seal(&keys, Carried::Challenge, 42, 3, &[1; 8]).expect("fits");
    assert_eq!(cookie.len(), envelope::MIN_DATAGRAM_BYTES);
    assert_eq!(envelope::open(&keys, Direction::ToClient, &cookie).map(|o| o.kind), Ok(Carried::Challenge));
    assert_eq!(
        envelope::open(
            &keys,
            Direction::ToService,
            &envelope::seal(&keys, Carried::Answer, 42, 4, &[1; 9]).expect("fits")
        ),
        Err(Refusal::Body)
    );
    assert!(envelope::seal(&keys, Carried::Stream, 42, 0, &game).is_none(), "sequence 0");
    assert!(envelope::seal(&keys, Carried::Stream, 42, 5, &[0; packet::RECEIVE_BYTES + 1]).is_none(), "too long");
    assert_eq!(envelope::header(&datagram[..envelope::MIN_DATAGRAM_BYTES - 1]), Err(Refusal::Size));
    assert_eq!(format!("{key:?} {keys:?}"), "StreamKey(..) Keys(..)");
    let json = serde_json::to_string(&key).expect("writes");
    assert_eq!(serde_json::from_str::<StreamKey>(&json).expect("reads"), key);
    assert!(serde_json::from_str::<StreamKey>("\"00\"").is_err());
}

#[test]
fn the_replay_window_takes_each_number_once() {
    let mut window = ReplayWindow::default();
    assert!(window.take(1));
    assert!(!window.take(1));
    assert!(window.take(3));
    assert!(window.take(2), "late but in the window");
    assert!(!window.take(2));
    assert!(window.take(100));
    assert!(window.take(100 - 63));
    assert!(!window.take(100 - 64), "too old");
    assert!(window.take(u64::MAX));
    assert!(!window.take(u64::MAX));
    let restarted = ReplayWindow::from(1_000);
    assert!(!restarted.fresh(1_000) && !restarted.fresh(990) && restarted.fresh(1_001));
}
