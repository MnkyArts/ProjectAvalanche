pub mod records;
pub mod spawner;

#[cfg(test)]
mod tests;

use std::net::SocketAddrV4;

use ssx_ridernet_proto::Component;
use ssx_ridernet_proto::bigworld::envelope::{ClientChannel, Received};
use ssx_ridernet_proto::bigworld::packet::{self, Kind};
use ssx_ridernet_proto::bigworld::{
    Bigd, Datagrams, FLAG_HEAD_TO_HEAD, InterestingPlayersRequest, Join, JoinRequest, JoinResponse, Leave, Ping,
    PingResponse, PlayerStreamsRequest, RejectInterestingPlayer, RejectRequest, RequestInterestingPlayers,
    SEND_STREAMS, SessionRequest, StreamMask, UpdatePlayerStreams,
};
use ssx_ridernet_proto::liveevents::EventId;
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::online::{self, Online, OnlineError, Pending, RequestId, Status};
use ssx_ridernet_proto::useridentification::ExtendedData;

use crate::game::friends::Friends;
use crate::game::notifications::{Lane, Notifications, Subscription};

pub const LANE: Lane = Lane { component: Component::BigWorld, id: 0x65 };

pub const RETRY_MS: u32 = 5000;
pub const INTEREST_PERIOD_S: f32 = 3.0;
pub const DRAIN: usize = 99;
pub const DEFAULT_MIN_PERIOD: f32 = 10_000.0;
pub const DEFAULT_MAX_PERIOD: f32 = 10_001.0;
pub const DEFAULT_KEEP: f32 = 600.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Join = 0,
    Joining = 1,
    Running = 2,
    Leaving = 3,
    Retry = 4,
    Left = 5,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quantiser {
    pub base: f32,
    pub bits: i32,
    pub shift: i32,
}

impl Quantiser {
    pub fn pack(&self, p: [f32; 3]) -> u32 {
        packet::pack_position(p, self.base, self.bits, self.shift)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Local {
    pub position: [f32; 3],
    pub posi: Vec<u8>,
    pub gmpy: Vec<u8>,
}

pub struct Step<'a> {
    pub online: &'a mut dyn Online,
    pub datagrams: &'a mut dyn Datagrams,
    pub now: u32,
    pub dt: f32,
    pub local: Option<&'a Local>,
    pub directory: &'a dyn Directory,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    pub datagrams: u64,
    pub packets: u64,
}

pub struct Session {
    pub state: State,
    pub event: EventId,
    pub bigd: Bigd,
    pub head_to_head: bool,
    join: Option<(Pending<Join>, u32)>,
    retry_at: u32,
    pub player: u32,
    channel: Option<ClientChannel>,
    sample_ms: u32,
    local_base: u32,
    stream_base: u64,
    join_base: u64,
    pub quantiser: Quantiser,
    pub min_period: f32,
    pub max_period: f32,
    pub period: f32,
    pub keep: f32,
    pub flags: u32,
    send_timer: f32,
    interest_timer: f32,
    ping_timer: f32,
    enabled: bool,
    paused: bool,
    friends: Vec<(u64, u32)>,
    listening: bool,
    interesting: Vec<u32>,
    pub heat: Vec<u32>,
    lags: Vec<(u32, i64)>,
    server: Option<SocketAddrV4>,
    downstream: Vec<SocketAddrV4>,
    pings: Vec<(Pending<Ping>, u32)>,
    sent: Vec<RequestId>,
    note: Option<Subscription>,
    pub dropped: Dropped,
    pub notes: Vec<String>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("state", &self.state)
            .field("event", &self.event)
            .field("player", &self.player)
            .finish_non_exhaustive()
    }
}

impl Session {
    pub fn new(event: EventId, bigd: Bigd, head_to_head: bool, notifications: &Notifications) -> Self {
        Self {
            state: State::Join,
            event,
            bigd,
            head_to_head,
            join: None,
            retry_at: 0,
            player: 0,
            channel: None,
            sample_ms: 0,
            local_base: 0,
            stream_base: 0,
            join_base: 0,
            quantiser: Quantiser::default(),
            min_period: DEFAULT_MIN_PERIOD,
            max_period: DEFAULT_MAX_PERIOD,
            period: 0.0,
            keep: DEFAULT_KEEP,
            flags: 0,
            send_timer: 0.0,
            interest_timer: 0.0,
            ping_timer: 0.0,
            enabled: true,
            paused: false,
            friends: Vec::new(),
            listening: false,
            interesting: Vec::new(),
            heat: Vec::new(),
            lags: Vec::new(),
            server: None,
            downstream: Vec::new(),
            pings: Vec::new(),
            sent: Vec::new(),
            note: Some(notifications.subscribe(LANE)),
            dropped: Dropped::default(),
            notes: Vec::new(),
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        let was = self.enabled;
        self.enabled = enabled;
        if !was {
            self.send_timer = 0.0;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    pub fn leave(&mut self) {
        self.state = State::Leaving;
    }

    pub fn joined(&self) -> bool {
        self.player != 0 && self.channel.is_some()
    }

    pub fn clock(&self, now: u32) -> f32 {
        let elapsed = if self.local_base == 0 { 0 } else { now.wrapping_sub(self.local_base) as i32 };
        elapsed as f32 * 0.001
    }

    pub fn stream_time(&self, now: u32) -> u64 {
        let elapsed = if self.sample_ms == 0 { 0 } else { now.wrapping_sub(self.sample_ms) as i32 };
        self.stream_base.wrapping_add_signed(i64::from(elapsed))
    }

    pub fn add_friend(&mut self, user: u64, player: u32) {
        match self.friends.binary_search_by_key(&user, |&(u, _)| u) {
            Ok(i) if self.friends[i].1 == player => return,
            Ok(i) => self.friends[i].1 = player,
            Err(i) => self.friends.insert(i, (user, player)),
        }
        if let Err(i) = self.interesting.binary_search(&player) {
            self.interesting.insert(i, player);
        }
    }

    pub fn holds(&self, user: u64) -> bool {
        self.friends.binary_search_by_key(&user, |&(u, _)| u).is_ok()
    }

    fn attribute(&self, user: Option<(u8, ExtendedData)>) -> Option<u32> {
        let (status, data) = user?;
        let attribute = data.bigworld.filter(|_| status != 1)?;
        (attribute.event == self.event).then_some(attribute.player)
    }

    pub fn told(&mut self, key: u64, directory: &dyn Directory) {
        if !self.listening {
            return;
        }
        match self.attribute(directory.user(key)) {
            Some(player) if player != self.player => self.add_friend(key, player),
            Some(_) => {}
            None => {
                if let Ok(i) = self.friends.binary_search_by_key(&key, |&(u, _)| u) {
                    self.friends.remove(i);
                }
            }
        }
    }
}

pub trait Directory {
    fn friend_keys(&self) -> Vec<u64>;
    fn user(&self, key: u64) -> Option<(u8, ExtendedData)>;
}

impl Directory for Friends {
    fn friend_keys(&self) -> Vec<u64> {
        self.lists.friends.iter().flatten().map(|m| m.entity.get()).collect()
    }

    fn user(&self, key: u64) -> Option<(u8, ExtendedData)> {
        self.users.get(key).map(|user| (user.status(), user.data))
    }
}

pub struct NoDirectory;

impl Directory for NoDirectory {
    fn friend_keys(&self) -> Vec<u64> {
        Vec::new()
    }

    fn user(&self, _: u64) -> Option<(u8, ExtendedData)> {
        None
    }
}

impl Session {
    pub fn step(&mut self, s: &mut Step<'_>, owner: &mut records::Owner, taken: &mut Vec<records::Taken>) -> bool {
        match self.state {
            State::Join => self.send_join(s),
            State::Joining => {}
            State::Running => self.run(s, owner, taken),
            State::Leaving => self.send_leave(s),
            State::Retry => {
                if (s.now.wrapping_sub(self.retry_at) as i32) >= 0 {
                    self.retry_at = 0;
                    self.state = State::Join;
                }
            }
            State::Left => {
                self.poll_sent(s.online);
                return true;
            }
        }
        self.poll(s);
        self.take_notes(s, owner);
        self.poll_sent(s.online);
        false
    }

    fn send_join(&mut self, s: &mut Step<'_>) {
        let request = JoinRequest { event: self.event, data: self.bigd };
        match online::send::<Join>(s.online, &request) {
            Ok(pending) => {
                self.join = Some((pending, s.now));
                self.state = State::Joining;
            }
            Err(e) => {
                self.notes.push(format!("bigworld: join not sent: {e}"));
                self.refused(s.now);
            }
        }
    }

    fn refused(&mut self, now: u32) {
        self.state = State::Retry;
        self.retry_at = now.wrapping_add(RETRY_MS);
    }

    fn poll(&mut self, s: &mut Step<'_>) {
        if let Some((pending, sent)) = self.join {
            match pending.poll(s.online) {
                Status::Pending => {}
                Status::Ready(answer) => {
                    self.join = None;
                    self.join_answer(s, answer, sent);
                }
            }
        }
        let mut answers = Vec::new();
        self.pings.retain(|(pending, sent)| match pending.poll(s.online) {
            Status::Pending => true,
            Status::Ready(answer) => {
                answers.push((answer, *sent));
                false
            }
        });
        for (answer, sent) in answers {
            match answer {
                Ok(PingResponse { time }) => self.ping_answer(time, sent, s.now),
                Err(e) => self.notes.push(format!("bigworld: ping failed: {e}")),
            }
        }
    }

    fn poll_sent(&mut self, online: &mut dyn Online) {
        self.sent.retain(|id| matches!(online.poll(*id), Status::Pending));
    }

    fn fire<E: ssx_ridernet_proto::Endpoint>(&mut self, online: &mut dyn Online, request: &E::Request) {
        match online::send::<E>(online, request) {
            Ok(pending) => self.sent.push(pending.id()),
            Err(e) => self.notes.push(format!("bigworld: {} not sent: {e}", E::PATH)),
        }
    }
}

impl Session {
    fn join_answer(&mut self, s: &mut Step<'_>, answer: Result<JoinResponse, OnlineError>, sent: u32) {
        let r = match answer {
            Ok(r) => r,
            Err(e) => {
                self.notes.push(format!("bigworld: join refused: {e}"));
                self.refused(s.now);
                return;
            }
        };
        let now = s.now;
        self.quantiser = Quantiser { base: r.hashing.min, bits: r.hashing.bits, shift: r.hashing.shift() };
        let half = (now.wrapping_sub(sent) as i32) >> 1;
        let base = r.time.wrapping_add_signed(i64::from(half));
        self.sample_ms = now;
        self.local_base = now;
        self.state = State::Running;
        self.interest_timer = 0.0;
        self.send_timer = 0.0;
        self.join_base = base;
        self.stream_base = base;
        let send = match (self.head_to_head, r.head_to_head_send) {
            (true, Some(exsn)) => exsn,
            _ => r.send,
        };
        self.flags = send.flags;
        let server = r.servers[ssx_assets::career::random::below(r.servers.len() as u32) as usize].get();
        if let Err(e) = s.datagrams.open(server) {
            self.notes.push(format!("bigworld: no UDP channel: {e}"));
            self.refused(now);
            return;
        }
        self.server = Some(server);
        self.player = r.player;
        self.channel = Some(ClientChannel::new(&r.stream_key, r.player));
        self.min_period = send.min_period;
        self.max_period = send.max_period;
        let curs = f32::from(send.current) * f32::from_bits(0x3B80_8081);
        self.period = curs.mul_add(send.max_period - send.min_period, send.min_period);
        self.keep = f32::from(send.keep_alive);
        self.downstream = r.downstream.iter().map(|a| a.get()).collect();
        self.ping_timer = 0.0;
        self.friends.clear();
        self.interesting.clear();
        self.listening = true;
        for key in s.directory.friend_keys() {
            if let Some(player) = self.attribute(s.directory.user(key)) {
                self.add_friend(key, player);
            }
        }
        self.notes.push(format!("bigworld: joined as stream {} toward {server}", r.player));
    }

    fn ping_answer(&mut self, time: u64, sent: u32, now: u32) {
        let half = i64::from((now.wrapping_sub(sent) as i32) >> 1);
        let elapsed = if self.sample_ms == 0 { 0 } else { now.wrapping_sub(self.sample_ms) as i32 };
        let predicted = self.stream_base.wrapping_add_signed(i64::from(elapsed)) as u32;
        self.sample_ms = now;
        self.stream_base = time.wrapping_add_signed(half);
        let drift = predicted.wrapping_sub(time as u32).wrapping_sub(half as u32);
        self.local_base = drift.wrapping_add(self.local_base);
    }

    fn send_leave(&mut self, s: &mut Step<'_>) {
        if let Some((pending, _)) = self.join.take() {
            pending.cancel(s.online);
        }
        for (pending, _) in self.pings.drain(..) {
            pending.cancel(s.online);
        }
        s.datagrams.close();
        self.channel = None;
        self.note = None;
        // PORT(choice): the port's commands after the join name their session ([`SessionRequest`]); a session the
        // service never answered has none to name, so its leave is not sent (the service ends that session on its
        // timeout or at the account's next join). The console sent command 2 in every case.
        if self.player != 0 {
            self.fire::<Leave>(s.online, &SessionRequest { session: self.player });
        }
        self.state = State::Left;
    }
}

impl Session {
    fn take_notes(&mut self, s: &mut Step<'_>, owner: &mut records::Owner) {
        let Some(note) = self.note.as_mut() else { return };
        let mut notes = Vec::new();
        while let Some(n) = note.take() {
            notes.push(n);
        }
        for n in notes {
            let Notification::InterestingPlayers(list) = n else { continue };
            if self.player == 0 || list.to != self.player {
                self.notes.push(format!("bigworld: a notification 0x65 for session {} is not ours", list.to));
                continue;
            }
            for p in &list.players {
                // PORT(choice): +0x6C takes at most `MAX_OFFERED` ids in a session, the bound the service keeps; an id
                // beyond it from a hostile service is refused as the validator refuses one. The console's set grew
                // without a bound.
                let room = self.interesting.len() < ssx_ridernet_proto::bigworld::MAX_OFFERED;
                if room && owner.add(p.player, &p.data, s.now) {
                    if let Err(i) = self.lags.binary_search_by_key(&p.player, |&(id, _)| id) {
                        self.lags.insert(i, (p.player, 0));
                    }
                    if let Err(i) = self.interesting.binary_search(&p.player) {
                        self.interesting.insert(i, p.player);
                    }
                } else {
                    self.reject(s.online, p.player);
                }
            }
        }
    }

    pub fn reject(&mut self, online: &mut dyn Online, player: u32) {
        if self.player != 0 {
            self.fire::<RejectInterestingPlayer>(online, &RejectRequest { session: self.player, player });
        }
        if let Ok(i) = self.lags.binary_search_by_key(&player, |&(id, _)| id) {
            self.lags.remove(i);
        }
    }

    pub fn update_streams(&mut self, online: &mut dyn Online, pairs: &[records::StreamPair]) {
        if pairs.is_empty() || self.player == 0 {
            return;
        }
        let streams = pairs.iter().map(|p| StreamMask { player: p.player, mask: p.mask }).collect();
        self.fire::<UpdatePlayerStreams>(online, &PlayerStreamsRequest { session: self.player, streams });
    }

    fn run(&mut self, s: &mut Step<'_>, owner: &mut records::Owner, taken: &mut Vec<records::Taken>) {
        self.drain(s, owner, taken);
        self.send_timer -= s.dt;
        if ran_out(self.send_timer) {
            self.send_position(s);
            self.send_timer = self.period;
        }
        self.interest_timer -= s.dt;
        if ran_out(self.interest_timer) {
            self.send_interest(s);
            self.interest_timer = INTEREST_PERIOD_S;
        }
        self.ping_timer -= s.dt;
        if ran_out(self.ping_timer) {
            self.send_heartbeat(s);
            self.send_ping(s);
            self.ping_timer = self.keep;
        }
    }
}

fn ran_out(t: f32) -> bool {
    t.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater)
}

impl Session {
    fn drain(&mut self, s: &mut Step<'_>, owner: &mut records::Owner, taken: &mut Vec<records::Taken>) {
        let Some(server) = self.server.filter(|_| self.channel.is_some() && s.datagrams.is_open()) else { return };
        let mut buffer = [0u8; ssx_ridernet_proto::bigworld::envelope::MAX_DATAGRAM_BYTES];
        for _ in 0..DRAIN {
            let Some(n) = s.datagrams.receive(&mut buffer) else { break };
            let Some(channel) = self.channel.as_mut() else { return };
            match channel.receive(&buffer[..n]) {
                Ok(Received::Answer(answer)) => s.datagrams.send(&answer),
                Ok(Received::Packet(body)) => match packet::accepts(body) {
                    Some(Kind::Stream) => {
                        let body = body.to_vec();
                        self.apply(&body, server, s.now, owner, taken);
                    }
                    Some(Kind::Heartbeat) | None => self.dropped.packets += 1,
                },
                Err(_) => self.dropped.datagrams += 1,
            }
        }
    }
}

impl Session {
    fn apply(
        &mut self,
        body: &[u8],
        source: SocketAddrV4,
        now: u32,
        owner: &mut records::Owner,
        taken: &mut Vec<records::Taken>,
    ) {
        let Some(stream) = packet::Stream::new(body) else { return };
        let time = stream.time();
        let lag = (self.stream_time(now) as i64).wrapping_sub(time as i64).max(0);
        let sender = stream.sender();
        let lag = match self.lags.binary_search_by_key(&sender, |&(id, _)| id) {
            Ok(i) => {
                let held = &mut self.lags[i].1;
                if lag > *held {
                    *held = lag;
                }
                *held
            }
            Err(_) => lag,
        };
        let period = packet::period_ms(stream.scale(), self.min_period, self.max_period);
        let sum = period.wrapping_sub(self.join_base as i64).wrapping_add(lag).wrapping_add(time as i64);
        let seconds = ((sum as u64) as f64) as f32 * f32::from_bits(0x3A83_126F);
        for record in stream.records() {
            if let Some(t) = owner.receive(sender, record.index, record.payload, seconds, source, now) {
                taken.push(t);
            }
        }
    }

    fn send_position(&mut self, s: &mut Step<'_>) {
        if !self.enabled || self.flags & SEND_STREAMS == 0 || self.paused {
            return;
        }
        let Some(local) = s.local else { return };
        let packed = self.quantiser.pack(local.position);
        let scale = packet::send_scale(self.period, self.min_period, self.max_period);
        let time = self.stream_time(s.now);
        let records: [&[u8]; 2] = [&local.posi, &local.gmpy];
        let body = packet::pack(Kind::Stream, time, self.player, packed, scale, &records, packet::SEND_BUFFER_BYTES);
        if body.is_empty() {
            return;
        }
        if let Some(datagram) = self.channel.as_mut().and_then(|c| c.stream(&body)) {
            s.datagrams.send(&datagram);
        }
    }

    fn send_interest(&mut self, s: &mut Step<'_>) {
        let hash = s.local.map(|l| self.quantiser.pack(l.position)).unwrap_or(0);
        let (flags, players) =
            if self.head_to_head { (FLAG_HEAD_TO_HEAD, self.heat.clone()) } else { (0, self.interesting.clone()) };
        let request = InterestingPlayersRequest { session: self.player, hash, flags, players };
        self.fire::<RequestInterestingPlayers>(s.online, &request);
    }

    fn send_heartbeat(&mut self, s: &mut Step<'_>) {
        let beat = packet::heartbeat(self.player);
        // PORT(choice): the channel speaks to the one `SLIP` address it opened (`Datagrams::open`), so a `DNST` entry
        // gets its heartbeat only when it is that address (every `DNST` entry is a `SLIP` one, `JoinResponse`'s check;
        // the port's service names one of each). The console's socket sent to each `DNST` address.
        let server = self.server;
        for _ in self.downstream.iter().filter(|d| Some(**d) == server) {
            if let Some(datagram) = self.channel.as_mut().and_then(|c| c.stream(&beat)) {
                s.datagrams.send(&datagram);
            }
        }
    }

    fn send_ping(&mut self, s: &mut Step<'_>) {
        match online::send::<Ping>(s.online, &SessionRequest { session: self.player }) {
            Ok(pending) => self.pings.push((pending, s.now)),
            Err(e) => self.notes.push(format!("bigworld: ping not sent: {e}")),
        }
    }
}

struct Job {
    session: Session,
    channel: Option<Box<dyn Datagrams>>,
    controller: u64,
    id: u64,
}

#[derive(Default)]
pub struct BigWorld {
    pub owner: records::Owner,
    jobs: Vec<Job>,
    link: Option<u64>,
    next_id: u64,
    controller: u64,
    sent: Vec<RequestId>,
    round: Vec<(ssx_ridernet_proto::EntityId, u32)>,
    last_round: Vec<(ssx_ridernet_proto::EntityId, u32)>,
    pub local: Option<Local>,
    pub gear: u8,
    pub enable: Option<bool>,
    pub taken: Vec<records::Taken>,
    pub removed: Vec<u32>,
    poses: Vec<records::Taken>,
    synced: bool,
    spawner_controller: Option<u64>,
    pub notes: Vec<String>,
    origin: Option<std::time::Instant>,
}

impl std::fmt::Debug for BigWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BigWorld")
            .field("session", &self.session())
            .field("jobs", &self.jobs.len())
            .field("records", &self.owner.records().len())
            .finish_non_exhaustive()
    }
}

impl BigWorld {
    pub fn session(&self) -> Option<&Session> {
        let id = self.link?;
        self.jobs.iter().find(|j| j.id == id).map(|j| &j.session)
    }

    fn session_mut(&mut self) -> Option<&mut Session> {
        let id = self.link?;
        self.jobs.iter_mut().find(|j| j.id == id).map(|j| &mut j.session)
    }

    pub fn jobs(&self) -> usize {
        self.jobs.len()
    }

    pub fn create(
        &mut self,
        event: EventId,
        bigd: Bigd,
        head_to_head: bool,
        paused: bool,
        notifications: &Notifications,
    ) {
        let mut session = Session::new(event, bigd, head_to_head, notifications);
        session.set_paused(paused);
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.jobs.push(Job { session, channel: None, controller: self.controller, id });
        self.link = Some(id);
    }

    pub fn leave(&mut self) {
        if let Some(s) = self.session_mut() {
            s.leave();
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if let Some(s) = self.session_mut() {
            s.set_paused(paused);
        }
    }

    pub fn reset(&mut self) {
        for job in &mut self.jobs {
            if job.controller == self.controller && !matches!(job.session.state, State::Leaving | State::Left) {
                // PORT(choice): a session still running when its controller goes is made to leave. Its provider is
                // the controller's +4 (manager+0x1048, read by every position packet and every received record) and
                // its completion delegate writes the controller's +0x1F0 (0x824B56E0); the console's controller
                // destructor did not stop it, so its next tick read the freed controller.
                job.session.leave();
            }
            if job.controller == self.controller {
                job.session.note = None;
            }
        }
        self.owner = records::Owner::default();
        self.link = None;
        self.controller = self.controller.wrapping_add(1);
        self.round.clear();
        self.last_round.clear();
        self.local = None;
        self.enable = None;
        self.taken.clear();
        self.removed.clear();
    }

    pub fn restart(&mut self) {
        self.owner.clear();
        self.poses.clear();
    }

    pub fn frame(
        &mut self,
        ridernet: &mut dyn crate::game::ridernet::RiderNet,
        directory: &dyn Directory,
        told: &[u64],
        dt: f32,
    ) {
        let now = self.tick();
        self.frame_at(ridernet, directory, told, now, dt);
    }

    fn tick(&mut self) -> u32 {
        let origin = *self.origin.get_or_insert_with(std::time::Instant::now);
        (origin.elapsed().as_millis() & u128::from(u32::MAX)) as u32
    }
}

impl BigWorld {
    pub fn frame_at(
        &mut self,
        ridernet: &mut dyn crate::game::ridernet::RiderNet,
        directory: &dyn Directory,
        told: &[u64],
        now: u32,
        dt: f32,
    ) {
        self.taken.clear();
        if let Some(enable) = self.enable.take()
            && let Some(s) = self.session_mut()
        {
            s.set_enabled(enable);
        }
        for job in &mut self.jobs {
            if job.channel.is_none() {
                job.channel = Some(ridernet.datagrams());
            }
        }
        let online = ridernet.online();
        let mut scratch = records::Owner::default();
        let mut ended = Vec::new();
        for job in &mut self.jobs {
            let Some(channel) = job.channel.as_mut() else { continue };
            let owner = if job.controller == self.controller { &mut self.owner } else { &mut scratch };
            let mut step = Step { online: &mut *online, datagrams: channel.as_mut(), now, dt, local: None, directory };
            if job.controller == self.controller && self.link == Some(job.id) {
                step.local = self.local.as_ref();
            }
            if job.session.step(&mut step, owner, &mut self.taken) {
                ended.push((job.id, job.controller));
                self.sent.append(&mut job.session.sent);
            }
            self.notes.append(&mut job.session.notes);
        }
        for (id, controller) in ended {
            if controller == self.controller {
                self.link = None;
            }
            self.jobs.retain(|j| j.id != id);
        }
        for &key in told {
            for job in &mut self.jobs {
                job.session.told(key, directory);
            }
        }
        if !std::mem::take(&mut self.synced) {
            self.poses.clear();
        }
        self.poses.extend(self.taken.iter().filter(|t| t.tag == records::Tag::Gmpy).cloned());
        let online = ridernet.online();
        self.sent.retain(|id| matches!(online.poll(*id), Status::Pending));
        let clock = self.session().map_or(0.0, |s| s.clock(now));
        let refuse = self.session().is_some_and(|s| s.head_to_head);
        let friends = self.session().map(|s| s.friends.clone()).unwrap_or_default();
        let wanted = |user: u64| friends.binary_search_by_key(&user, |&(u, _)| u).is_ok();
        let mut asks = Vec::new();
        self.removed = self.owner.update(clock, now, refuse, &wanted, &mut asks);
        let Some(session) = self.session_mut() else { return };
        for ask in asks {
            match ask {
                records::Ask::Stream(player) => {
                    session.update_streams(online, &[records::StreamPair { player, mask: 1 }]);
                }
                records::Ask::Refuse(player) => session.reject(online, player),
            }
        }
    }
}

impl BigWorld {
    pub fn heat_round(&mut self, online: &mut dyn Online, members: &[(ssx_ridernet_proto::EntityId, u32)]) {
        if self.session().is_none() {
            return;
        }
        self.last_round = std::mem::take(&mut self.round);
        for &key in members {
            if !self.round.contains(&key) {
                self.round.push(key);
            }
            self.last_round.retain(|k| *k != key);
        }
        let mut heat: Vec<u32> = self.round.iter().map(|&(_, uid)| uid).collect();
        heat.sort_unstable();
        heat.dedup();
        let mut asks = Vec::new();
        for &(_, uid) in &self.last_round {
            if let Some(key) = self.owner.key_of(uid) {
                self.owner.refuse(key, &mut asks);
            }
        }
        self.last_round.clear();
        let Some(session) = self.session_mut() else { return };
        session.heat = heat;
        for ask in asks {
            if let records::Ask::Refuse(player) = ask {
                session.reject(online, player);
            }
        }
    }
}

impl super::LiveEvents {
    pub(super) fn bigworld_start(&mut self, p: &super::Parts<'_>, r: &super::cache::Entry) {
        if !self.bigworld_enabled {
            return;
        }
        let Some(me) = p.me else {
            self.notes.push("bigworld: no account to join with".into());
            return;
        };
        let word = p.values.int(crate::game::fe::setup::CHARACTER_KEY).cast_unsigned();
        let bigd = Bigd::new(word, me.id.get(), me.name.as_str().as_bytes(), self.bigworld.gear);
        let head_to_head = self.h2h_record(r);
        self.bigworld.create(r.event, bigd, head_to_head, self.paused, p.notifications);
    }
}

impl super::LiveEvents {
    pub(super) fn bigworld_leave(&mut self) {
        if self.bigworld_enabled {
            self.bigworld.leave();
        }
    }

    pub(super) fn bigworld_pause(&mut self, paused: bool) {
        if self.bigworld_enabled {
            self.bigworld.set_paused(paused);
        }
    }
}

pub fn gear_bits(setup: &crate::game::fe::setup::GameSetup) -> u8 {
    let has = |name: &str| {
        crate::game::fe::setup::GEAR_NAMES
            .iter()
            .position(|n| *n == name)
            .and_then(|i| setup.gear.get(i))
            .is_some_and(|g| !g.is_cleared())
    };
    u8::from(has("HeadLamp")) | (u8::from(has("IceAxe")) << 1)
}

impl crate::game::GameUi {
    pub fn bigworld_heat_round(&mut self, members: &[(ssx_ridernet_proto::EntityId, u32)]) {
        let online = self.ridernet.get().online();
        self.live_events.bigworld.heat_round(online, members);
    }

    pub fn bigworld_rider(&mut self, local: Option<Local>, enable: Option<bool>) {
        self.live_events.bigworld.local = local;
        self.live_events.bigworld.enable = enable;
    }

    pub fn bigworld_reset(&mut self) {
        self.live_events.bigworld.reset();
    }

    pub fn bigworld_restart(&mut self) {
        self.live_events.bigworld.restart();
    }
}
