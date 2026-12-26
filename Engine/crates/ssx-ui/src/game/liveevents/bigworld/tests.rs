use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ssx_ridernet_proto::bigworld::envelope::{self, Direction, StreamKey};
use ssx_ridernet_proto::bigworld::packet::{self, Kind};
use ssx_ridernet_proto::bigworld::{
    Bigd, Datagrams, FLAG_HEAD_TO_HEAD, HashingConfig, InterestingPlayer, InterestingPlayers,
    InterestingPlayersRequest, Join, JoinRequest, JoinResponse, Leave, Ping, PingResponse, RejectInterestingPlayer,
    RejectRequest, RequestInterestingPlayers, SEND_STREAMS, ScriptedDatagrams, SendConfig, SessionRequest, UdpAddress,
};
use ssx_ridernet_proto::liveevents::EventId;
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{BigWorldAttribute, ExtendedData};
use ssx_ridernet_proto::{Endpoint, EntityId, Online, OnlineError};

use super::records::{self, FLAG_GONE, FLAG_REFUSED};
use super::{BigWorld, Directory, Local, NoDirectory, RETRY_MS, State};
use crate::game::notifications::Notifications;
use crate::game::ridernet::{Link, RiderNet, Session as SignIn, SignInFailure};

const PLID: u32 = 0x0102_0304;
const TIME: u64 = 5_000_000;

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<ScriptedDatagrams>>);

impl Shared {
    fn get(&self) -> MutexGuard<'_, ScriptedDatagrams> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Datagrams for Shared {
    fn open(&mut self, server: SocketAddrV4) -> Result<(), String> {
        self.get().open(server)
    }
    fn send(&mut self, datagram: &[u8]) {
        self.get().send(datagram);
    }
    fn receive(&mut self, buffer: &mut [u8]) -> Option<usize> {
        self.get().receive(buffer)
    }
    fn close(&mut self) {
        self.get().close();
    }
    fn is_open(&self) -> bool {
        self.get().is_open()
    }
}

struct Hub {
    net: Scripted,
    table: Notifications,
    channel: Shared,
}

impl Hub {
    fn new() -> Self {
        Self { net: Scripted::new(), table: Notifications::default(), channel: Shared::default() }
    }

    fn sent<E: ssx_ridernet_proto::Endpoint>(&self) -> Vec<E::Request> {
        (0..self.net.sent().len())
            .filter(|&i| self.net.sent()[i].path == E::PATH)
            .filter_map(|i| self.net.sent_request::<E>(i).and_then(Result::ok))
            .collect()
    }
}

impl RiderNet for Hub {
    fn online(&mut self) -> &mut dyn Online {
        &mut self.net
    }
    fn entered(&mut self) -> SignIn {
        SignIn::NotSignedIn
    }
    fn can_sign_in(&self) -> bool {
        false
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        Ok(())
    }
    fn poll_sign_in(&mut self) -> Option<Result<SignIn, SignInFailure>> {
        None
    }
    fn cancel_sign_in(&mut self) {}
    fn link(&self) -> Link {
        Link::Connected
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
    fn notifications(&self) -> &Notifications {
        &self.table
    }
    fn datagrams(&self) -> Box<dyn Datagrams> {
        Box::new(self.channel.clone())
    }
}

fn seconds(ms: i32) -> f32 {
    ms as f32 * 0.001
}

fn server() -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, 7), 3659)
}

fn key() -> StreamKey {
    StreamKey::from_bytes([0x5A; 32])
}

fn event() -> EventId {
    EventId::new(41).unwrap()
}

fn bigd(name: &[u8]) -> Bigd {
    Bigd::new(7, 0x0000_0001_0000_0002, name, 1)
}

fn send_config() -> SendConfig {
    SendConfig { flags: SEND_STREAMS, min_period: 0.1, max_period: 1.0, current: 0, keep_alive: 30 }
}

fn join_response() -> JoinResponse {
    let address = UdpAddress::new(server()).unwrap();
    JoinResponse {
        time: TIME,
        player: PLID,
        servers: vec![address],
        downstream: vec![address],
        hashing: HashingConfig { min: -4096.0, max: 4096.0, bits: 10 },
        send: send_config(),
        head_to_head_send: Some(SendConfig { min_period: 0.5, ..send_config() }),
        stream_key: key(),
    }
}

fn joined(head_to_head: bool) -> (BigWorld, Hub) {
    let mut hub = Hub::new();
    let mut bw = BigWorld::default();
    bw.create(event(), bigd(b"me"), head_to_head, false, &hub.table);
    hub.net.answer::<Join>(&join_response(), 1).unwrap();
    bw.frame_at(&mut hub, &NoDirectory, &[], 1000, 0.0);
    assert_eq!(bw.session().unwrap().state, State::Joining);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1100, 0.0);
    assert_eq!(bw.session().unwrap().state, State::Running);
    (bw, hub)
}

fn local() -> Local {
    let position = [10.0, -20.0, 30.5];
    Local { position, posi: records::posi_payload(position).to_vec(), gmpy: vec![0x11; 0xF0] }
}

fn opened(hub: &Hub) -> Vec<(envelope::Kind, Vec<u8>)> {
    let keys = key().keys();
    let sent = hub.channel.get().sent.clone();
    sent.iter()
        .map(|d| {
            let o = envelope::open(&keys, Direction::ToService, d).unwrap();
            assert_eq!(o.session, PLID);
            (o.kind, o.body.to_vec())
        })
        .collect()
}

fn relayed(sender: u32, time: u64, sequence: u64, records: &[&[u8]]) -> Vec<u8> {
    let body = packet::pack(Kind::Stream, time, sender, 0, 0.0, records, packet::SEND_BUFFER_BYTES);
    envelope::seal(&key().keys(), envelope::Kind::Relay, PLID, sequence, &body).unwrap()
}

fn offer(hub: &Hub, to: u32, player: u32, name: &[u8]) {
    let players = vec![InterestingPlayer { player, data: bigd(name) }];
    assert!(hub.table.dispatch(Notification::InterestingPlayers(InterestingPlayers { to, players })));
}

#[test]
fn the_join_sends_the_event_and_the_block() {
    let (_, hub) = joined(false);
    let joins = hub.sent::<Join>();
    assert_eq!(joins, [JoinRequest { event: event(), data: bigd(b"me") }]);
    assert_eq!(hub.channel.get().server, Some(server()));
}

#[test]
fn the_join_answer_sets_the_clocks_from_half_the_round_trip() {
    let (bw, _) = joined(false);
    let s = bw.session().unwrap();
    assert_eq!(s.stream_time(1100), TIME + 50);
    assert_eq!(s.stream_time(1130), TIME + 80);
    assert_eq!(s.clock(1100), 0.0);
    assert_eq!(s.clock(1600), seconds(500));
    assert_eq!((s.min_period, s.max_period, s.period, s.keep), (0.1, 1.0, 0.1, 30.0));
    assert!(s.joined());
}

#[test]
fn a_head_to_head_session_takes_exsn() {
    let (bw, _) = joined(true);
    assert_eq!(bw.session().unwrap().min_period, 0.5);
}

#[test]
fn a_refused_join_tries_again_after_five_seconds() {
    let mut hub = Hub::new();
    let mut bw = BigWorld::default();
    bw.create(event(), bigd(b"me"), false, false, &hub.table);
    hub.net.fail(Join::PATH, OnlineError::TimedOut, 1);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1000, 0.0);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1010, 0.0);
    assert_eq!(bw.session().unwrap().state, State::Retry);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1010 + RETRY_MS - 1, 0.0);
    assert_eq!(bw.session().unwrap().state, State::Retry);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1010 + RETRY_MS, 0.0);
    assert_eq!(bw.session().unwrap().state, State::Join);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1020 + RETRY_MS, 0.0);
    assert_eq!(hub.sent::<Join>().len(), 2);
    assert_eq!(hub.channel.get().opens, 0);
}

#[test]
fn a_running_session_sends_its_packet_command_3_the_heartbeat_and_the_ping() {
    let (mut bw, mut hub) = joined(false);
    bw.local = Some(local());
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let sent = opened(&hub);
    assert_eq!(sent.len(), 2, "the position packet and one heartbeat (DNST holds the one server)");
    let (kind, body) = &sent[0];
    assert_eq!(*kind, envelope::Kind::Stream);
    let stream = packet::Stream::new(body).unwrap();
    assert_eq!((stream.sender(), stream.time()), (PLID, TIME + 66));
    let records: Vec<_> = stream.records().map(|r| r.payload.to_vec()).collect();
    assert_eq!(records, [local().posi, local().gmpy]);
    assert_eq!(sent[1].1, packet::heartbeat(PLID));
    let interest = hub.sent::<RequestInterestingPlayers>();
    let hash = bw.session().unwrap().quantiser.pack(local().position);
    assert_eq!(interest, [InterestingPlayersRequest { session: PLID, hash, flags: 0, players: vec![] }]);
    assert_eq!(hub.sent::<Ping>(), [SessionRequest { session: PLID }]);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1166, 0.05);
    assert_eq!(opened(&hub).len(), 2);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1226, 0.06);
    assert_eq!(opened(&hub).len(), 3);
}

#[test]
fn no_packet_while_paused_disabled_or_without_send_streams() {
    let (mut bw, mut hub) = joined(false);
    bw.local = Some(local());
    bw.set_paused(true);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(opened(&hub).len(), 1);
    bw.set_paused(false);
    bw.enable = Some(false);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1300, 0.2);
    assert_eq!(opened(&hub).len(), 1);
    bw.enable = Some(true);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1301, 0.001);
    assert_eq!(opened(&hub).len(), 2);
}

#[test]
fn the_ping_answer_moves_the_clocks() {
    let (mut bw, mut hub) = joined(false);
    hub.net.answer::<Ping>(&PingResponse { time: TIME + 200 }, 1).unwrap();
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(bw.session().unwrap().clock(1216), seconds(116));
    bw.frame_at(&mut hub, &NoDirectory, &[], 1216, 0.016);
    let s = bw.session().unwrap();
    assert_eq!(s.stream_time(1216), TIME + 250);
    assert_eq!(s.stream_time(1226), TIME + 260);
    assert_eq!(s.clock(1216), seconds(200));
}

#[test]
fn an_offered_player_streams_into_a_record() {
    let (mut bw, mut hub) = joined(false);
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let key = bw.owner.key_of(77).unwrap();
    assert_eq!(bw.owner.record(key).unwrap().name, b"them");
    let posi = records::posi_payload([1.0, 2.0, 3.0]);
    let gmpy = [0x22u8; 0xF0];
    let incoming = [relayed(77, TIME, 1, &[&posi, &gmpy]), relayed(77, TIME + 100, 2, &[&posi, &gmpy])];
    hub.channel.get().incoming.extend(incoming);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1200, 0.016);
    let record = bw.owner.record(key).unwrap();
    assert_eq!(record.store(records::Tag::Posi).unwrap().count(), 2);
    assert_eq!(bw.taken.len(), 2);
    assert_eq!(record.store(records::Tag::Gmpy).map_or(0, |s| s.count()), 0);
    assert_eq!(bw.session().unwrap().dropped.datagrams, 0);
}

#[test]
fn a_notification_for_another_session_is_not_taken() {
    let (mut bw, mut hub) = joined(false);
    offer(&hub, PLID + 1, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(bw.owner.key_of(77), None);
    assert!(hub.sent::<RejectInterestingPlayer>().is_empty());
}

#[test]
fn a_failing_block_is_refused_with_command_5() {
    let (mut bw, mut hub) = joined(false);
    let mut bad = *bigd(b"x").bytes();
    bad[0x24] = 2;
    let players = vec![InterestingPlayer { player: 78, data: Bigd::from_bytes(bad) }];
    hub.table.dispatch(Notification::InterestingPlayers(InterestingPlayers { to: PLID, players }));
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(bw.owner.key_of(78), None);
    assert_eq!(hub.sent::<RejectInterestingPlayer>(), [RejectRequest { session: PLID, player: 78 }]);
}

#[test]
fn hostile_datagrams_are_dropped_and_counted() {
    let (mut bw, mut hub) = joined(false);
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let posi = records::posi_payload([1.0, 2.0, 3.0]);
    let good = relayed(77, TIME, 5, &[&posi]);
    let mut forged = good.clone();
    let at = forged.len() - 1;
    forged[at] ^= 1;
    let body = packet::pack(Kind::Stream, TIME, 77, 0, 0.0, &[&posi], packet::SEND_BUFFER_BYTES);
    let other_key = StreamKey::from_bytes([0x33; 32]).keys();
    let foreign = envelope::seal(&other_key, envelope::Kind::Relay, PLID, 6, &body).unwrap();
    let other_session = envelope::seal(&key().keys(), envelope::Kind::Relay, PLID + 1, 7, &body).unwrap();
    let own_direction = envelope::seal(&key().keys(), envelope::Kind::Stream, PLID, 8, &body).unwrap();
    let datagrams = [good.clone(), good, forged, foreign, other_session, own_direction, vec![0xFF; 40], vec![]];
    hub.channel.get().incoming.extend(datagrams);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1200, 0.016);
    let s = bw.session().unwrap();
    assert_eq!(
        s.dropped.datagrams, 7,
        "the replay, the forged tag, the other key, the other session, the wrong direction, junk, empty"
    );
    let key = bw.owner.key_of(77).unwrap();
    assert_eq!(bw.owner.record(key).unwrap().store(records::Tag::Posi).unwrap().count(), 1);
}

#[test]
fn a_flood_takes_99_datagrams_a_tick() {
    let (mut bw, mut hub) = joined(false);
    let posi = records::posi_payload([1.0, 2.0, 3.0]);
    let flood: Vec<Vec<u8>> = (1..=150).map(|n| relayed(77, TIME + n, n, &[&posi])).collect();
    hub.channel.get().incoming.extend(flood);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(hub.channel.get().incoming.len(), 51);
}

#[test]
fn a_silent_stream_is_refused_after_1500_ms() {
    let (mut bw, mut hub) = joined(false);
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let key = bw.owner.key_of(77).unwrap();
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116 + 1500, 0.016);
    assert!(hub.sent::<RejectInterestingPlayer>().is_empty(), "1500 ms is not more than 1500");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116 + 1501, 0.016);
    assert_eq!(hub.sent::<RejectInterestingPlayer>(), [RejectRequest { session: PLID, player: 77 }]);
    assert_eq!(bw.owner.key_of(77), None);
    let flags = bw.owner.record(key).map_or(FLAG_GONE | FLAG_REFUSED, |r| r.flags);
    assert_eq!(flags & (FLAG_GONE | FLAG_REFUSED), FLAG_GONE | FLAG_REFUSED);
}

#[test]
fn the_leave_sends_command_2_and_the_job_ends_a_tick_later() {
    let (mut bw, mut hub) = joined(false);
    bw.leave();
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(bw.session().unwrap().state, State::Left);
    assert_eq!(hub.sent::<Leave>(), [SessionRequest { session: PLID }]);
    assert!(!hub.channel.get().is_open());
    bw.frame_at(&mut hub, &NoDirectory, &[], 1132, 0.016);
    assert!(bw.session().is_none());
    assert_eq!(bw.jobs(), 0);
}

#[test]
fn a_reset_makes_a_running_session_leave() {
    let (mut bw, mut hub) = joined(false);
    bw.reset();
    assert!(bw.session().is_none());
    assert_eq!(bw.jobs(), 1);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    assert_eq!(hub.sent::<Leave>().len(), 1);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1132, 0.016);
    assert_eq!(bw.jobs(), 0);
}

#[test]
fn a_heat_round_names_its_members_and_refuses_those_who_left() {
    let (mut bw, mut hub) = joined(true);
    offer(&hub, PLID, 55, b"rival");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let blid = EntityId::new(9).unwrap();
    bw.heat_round(&mut hub.net, &[(blid, 55)]);
    assert_eq!(bw.session().unwrap().heat, [55]);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1200, 3.1);
    let interest = hub.sent::<RequestInterestingPlayers>();
    let last = interest.last().unwrap();
    assert_eq!((last.flags, last.players.as_slice()), (FLAG_HEAD_TO_HEAD, &[55][..]));
    bw.heat_round(&mut hub.net, &[]);
    assert!(bw.session().unwrap().heat.is_empty());
    assert_eq!(hub.sent::<RejectInterestingPlayer>(), [RejectRequest { session: PLID, player: 55 }]);
    assert_eq!(bw.owner.key_of(55), None);
}

#[test]
fn no_session_no_heat_round() {
    let mut hub = Hub::new();
    let mut bw = BigWorld::default();
    bw.heat_round(&mut hub.net, &[(EntityId::new(9).unwrap(), 55)]);
    assert!(hub.net.sent().is_empty());
}

#[derive(Default)]
struct Users {
    friends: Vec<u64>,
    users: Vec<(u64, u8, ExtendedData)>,
}

impl Users {
    fn with(mut self, key: u64, status: u8, attribute: Option<(u32, u32)>) -> Self {
        let bigworld =
            attribute.map(|(event, player)| BigWorldAttribute { event: EventId::new(event).unwrap(), player });
        self.users.retain(|u| u.0 != key);
        self.users.push((key, status, ExtendedData { bigworld }));
        self
    }

    fn friend(mut self, key: u64) -> Self {
        self.friends.push(key);
        self
    }
}

impl Directory for Users {
    fn friend_keys(&self) -> Vec<u64> {
        self.friends.clone()
    }

    fn user(&self, key: u64) -> Option<(u8, ExtendedData)> {
        self.users.iter().find(|u| u.0 == key).map(|u| (u.1, u.2))
    }
}

#[test]
fn the_join_answer_puts_the_friends_of_its_event_into_the_map() {
    let users = Users::default()
        .with(10, 2, Some((41, 77)))
        .with(11, 1, Some((41, 78)))
        .with(12, 2, Some((99, 79)))
        .with(13, 2, None)
        .friend(10)
        .friend(11)
        .friend(12)
        .friend(13)
        .friend(14);
    let mut hub = Hub::new();
    let mut bw = BigWorld::default();
    bw.create(event(), bigd(b"me"), false, false, &hub.table);
    hub.net.answer::<Join>(&join_response(), 1).unwrap();
    bw.frame_at(&mut hub, &users, &[], 1000, 0.0);
    bw.frame_at(&mut hub, &users, &[], 1100, 0.0);
    let s = bw.session().unwrap();
    assert_eq!(s.friends, [(10, 77)]);
    assert_eq!(s.interesting, [77]);
    bw.frame_at(&mut hub, &users, &[], 1116, 0.016);
    assert_eq!(
        hub.sent::<RequestInterestingPlayers>(),
        [InterestingPlayersRequest { session: PLID, hash: 0, flags: 0, players: vec![77] }]
    );
}

#[test]
fn a_told_user_is_put_in_or_taken_out_by_its_attribute() {
    let (mut bw, mut hub) = joined(false);
    let users = Users::default().with(20, 2, Some((41, 88))).with(21, 2, Some((41, PLID))).with(22, 0, Some((41, 90)));
    bw.frame_at(&mut hub, &users, &[20, 21, 22, 23], 1116, 0.016);
    assert_eq!(bw.session().unwrap().friends, [(20, 88), (22, 90)]);
    let users = users.with(20, 2, Some((42, 88))).with(22, 1, Some((41, 90)));
    bw.frame_at(&mut hub, &users, &[20, 22], 1132, 0.016);
    assert!(bw.session().unwrap().friends.is_empty());
    assert_eq!(bw.session().unwrap().interesting, [88, 90]);
}

#[test]
fn nobody_is_told_before_the_join_answer() {
    let mut hub = Hub::new();
    let mut bw = BigWorld::default();
    bw.create(event(), bigd(b"me"), false, false, &hub.table);
    let users = Users::default().with(20, 2, Some((41, 88)));
    bw.frame_at(&mut hub, &users, &[20], 1000, 0.0);
    assert_eq!(bw.session().unwrap().state, State::Joining);
    assert!(bw.session().unwrap().friends.is_empty());
}

#[test]
fn a_friend_in_the_map_keeps_its_silent_stream() {
    let (mut bw, mut hub) = joined(false);
    let user = bigd(b"them").user();
    let users = Users::default().with(user, 2, Some((41, 77)));
    bw.frame_at(&mut hub, &users, &[user], 1116, 0.016);
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &users, &[], 1132, 0.016);
    bw.frame_at(&mut hub, &users, &[], 1132 + 1501, 0.016);
    assert!(hub.sent::<RejectInterestingPlayer>().is_empty());
    assert!(bw.owner.key_of(77).is_some());
}

#[test]
fn a_streamed_sample_is_timed_by_its_send_time_the_held_lag_and_the_period() {
    let (mut bw, mut hub) = joined(false);
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let key = bw.owner.key_of(77).unwrap();
    let posi = records::posi_payload([1.0, 2.0, 3.0]);
    let incoming = [relayed(77, TIME, 1, &[&posi]), relayed(77, TIME + 100, 2, &[&posi])];
    hub.channel.get().incoming.extend(incoming);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1200, 0.016);
    let times: Vec<(u32, f32)> = bw.taken.iter().map(|t| (t.key, t.time)).collect();
    let ms = f32::from_bits(0x3A83_126F);
    assert_eq!(times, [(key, 200.0 * ms), (key, 300.0 * ms)]);
}

#[test]
fn a_restart_empties_the_owner_and_the_next_offer_makes_the_record_again() {
    let (mut bw, mut hub) = joined(false);
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1116, 0.016);
    let first = bw.owner.key_of(77).unwrap();
    let mut sp = ssx_physics::session::bots::spawner::Spawner::new();
    bw.spawner_sync(&mut sp);
    assert_eq!(sp.records.iter().map(|r| r.key).collect::<Vec<_>>(), [first]);
    bw.restart();
    assert!(bw.owner.records().is_empty());
    assert_eq!(bw.owner.key_of(77), None);
    assert!(bw.session().is_some_and(|s| s.state == State::Running), "the session stays");
    let posi = records::posi_payload([1.0, 2.0, 3.0]);
    hub.channel.get().incoming.extend([relayed(77, TIME, 1, &[&posi])]);
    bw.frame_at(&mut hub, &NoDirectory, &[], 1200, 0.016);
    assert!(bw.taken.is_empty(), "its packet finds no record");
    assert!(bw.owner.records().is_empty());
    bw.spawner_sync(&mut sp);
    assert!(sp.records.is_empty(), "the spawner has no record to bind");
    offer(&hub, PLID, 77, b"them");
    bw.frame_at(&mut hub, &NoDirectory, &[], 1216, 0.016);
    assert_eq!(bw.owner.records().len(), 1);
    assert_eq!(bw.owner.key_of(77), Some(first + 1), "the counter goes on");
}

#[test]
fn the_level_start_poll_makes_a_missing_entity_again() {
    use ssx_physics::session::bots::spawner::{Spawner, Template};
    let mut m = super::super::LiveEvents::default();
    let row = |game_object: u32, character: u32| super::super::roster::RacerRow {
        game_object,
        unk_04: u32::from(character != 0),
        unk_08: 0,
        character,
    };
    let ghost = ssx_formats::attrib::fnv1(b"ghost_gameobject");
    m.roster_rows = vec![row(ghost, 0), row(0x1A, 0xA1), row(0x2B, 0xB2), row(0x3C, 0xC3)];
    (m.roster_installs, m.roster_copies) = (1, 1);
    let mut sp = Spawner::new();
    assert!(!m.level_start_poll(Some(&mut sp)), "+0x3F8 clear");
    assert!(sp.entries.iter().all(|e| e.entity.is_none()), "nothing made while the ride may not spawn");
    m.ready = true;
    assert!(m.level_start_poll(Some(&mut sp)));
    let made: Vec<Option<Template>> = sp.entries.iter().map(|e| e.entity).collect();
    let bot = |character| Some(Template::Bot { character });
    assert_eq!(made, [Some(Template::Ghost), bot(0xA1), bot(0xB2), bot(0xC3)], "the roster's styles");
    sp.teardown();
    assert!(m.level_start_poll(Some(&mut sp)));
    assert_eq!(sp.entries.iter().map(|e| e.entity).collect::<Vec<_>>(), made);
    assert!(sp.entries.iter().all(|e| e.entity_serial == 2), "each made again, a new entity");
    assert!(m.level_start_poll(None), "the answer without a spawner");
}
