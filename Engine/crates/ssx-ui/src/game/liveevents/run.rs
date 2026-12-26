use ssx_physics::event::EventResult;
use ssx_ridernet_proto::Empty;
use ssx_ridernet_proto::activityfeed::{NoticeRequest, OutgoingPost, PostAnswer, PostId, PostNotification, PostToWall};
use ssx_ridernet_proto::liveevents::{
    BracketInfo, CompetingState, EndCompeting, EventId, EventRequest, EventSetting, JoinEvent, PostResult,
    PostResultRequest, ScoreId, StartCompeting, StartCompetingRequest, SubscribeBrackets, TimingPing,
    TimingPingResponse, UnsubscribeBrackets,
};
use ssx_ridernet_proto::online::{self, Online, OnlineError, Pending, Status};
use ssx_ridernet_proto::wall::{LiveEventJoined, LiveEventStartedCompeting};

use super::brackets::{self, NONE, beats};
use super::cache::Entry;
use super::clock::{self, Style};
use super::ride_end::{RideEnd, XpBounds};
pub use super::ride_end::{RideResult, ride_result};
use super::{Leader, LiveEvents, Message, Parts, lane, ui};
use crate::game::activity::wall::{Wall, post_request};
use crate::game::fe::setup::CHARACTER_KEY;
use ssx_assets::career::profile::{ATTRIB_CREDITS, ATTRIB_EARNED, ATTRIB_MPUR};
use ssx_ridernet_proto::heat::PlayerState;

pub mod stat {
    pub const COMPETED_RACE: &str = "NumTimesCompetedRaceLiveEvent";
    pub const COMPETED_TRICK: &str = "NumTimesCompetedTrickLiveEvent";
    pub const COMPETED_SURVIVE: &str = "NumTimesCompetedSurviveLiveEvent";
    pub const COMPETED_CUSTOM: &str = "NumTimesCompetedCustomLiveEvent";
    pub const RIDERS_IN_EVENT: &str = "NumRidersInEvent_Track";
    pub const EVENT_DROP_COST: &str = "EventDropCost_Track";
    pub const PARTICIPATING: &str = "NumParticipatingEvents_Track";
    pub const GLOBAL_EVENT: &str = "GlobalEvent";
}

#[derive(Debug, Default)]
pub struct Requests {
    join: Option<Pending<JoinEvent>>,
    start: Option<Pending<StartCompeting>>,
    post: Option<Pending<PostResult>>,
    ping: Option<Pending<TimingPing>>,
    pub(super) create: Option<Pending<ssx_ridernet_proto::liveevents::CreateEvent>>,
    walls: Vec<(Pending<PostToWall>, EventId, u32)>,
    pub(super) notices: Vec<Pending<PostNotification>>,
}

fn join_code(blaze: u32) -> i32 {
    match blaze {
        0x0002_0800 => 2,
        0x000B_0800 => 1,
        0x001E_0800 => 3,
        _ => 4,
    }
}

// PORT(choice): the port's transport ends that have no Blaze code (offline, an answer that breaks its type, a request
// not in flight) hand the callback ERR_SYSTEM (0x40010000), the code the service's own refusals carry. The console's
// BlazeSDK handed its own connection codes there; the callbacks test only "0 or not" and the codes named in them.
pub(super) fn status(e: &OnlineError) -> u32 {
    match e {
        OnlineError::Refused(a) => a.code.blaze_code(),
        OnlineError::TimedOut => ssx_ridernet_proto::error::ERR_TIMEOUT,
        OnlineError::Offline | OnlineError::InvalidAnswer(_) | OnlineError::UnknownRequest => {
            ssx_ridernet_proto::error::ERR_SYSTEM
        }
    }
}

impl LiveEvents {
    pub fn select(&mut self, entry: Entry) {
        self.ready = false;
        self.charge = false;
        self.record = Some(entry);
        self.shown = true;
    }

    pub fn event(&self) -> Option<EventId> {
        self.record.as_ref().map(|r| r.event)
    }

    pub fn join(&mut self, p: &mut Parts<'_>) {
        let Some(event) = self.event() else { return };
        match online::send::<JoinEvent>(p.online, &EventRequest { event }) {
            Ok(pending) => self.requests.join = Some(pending),
            Err(e) => self.notes.push(format!("liveevents: join not sent: {e}")),
        }
        self.messages.push(Message::Busy(true));
    }

    fn join_answer(&mut self, p: &mut Parts<'_>, end: Result<Empty, OnlineError>) {
        self.messages.push(Message::Busy(false));
        let code = match end {
            Ok(_) => {
                self.joined(p);
                0
            }
            Err(e) if status(&e) == 0x000C_0800 => 0,
            Err(e) => {
                self.create_state = 2;
                join_code(status(&e))
            }
        };
        if code == 0 {
            self.notice = false;
        }
        self.messages.push(Message::JoinResult(code));
    }

    fn joined(&mut self, p: &mut Parts<'_>) {
        let Some(r) = self.record.clone() else { return };
        self.post_joined(p, &r, None, NONE);
        match r.score {
            ScoreId::Time => p.profile.add_persistent_stat(stat::COMPETED_RACE, 1),
            ScoreId::Views => p.profile.add_persistent_stat(stat::COMPETED_TRICK, 1),
            ScoreId::Descended => p.profile.add_persistent_stat(stat::COMPETED_SURVIVE, 1),
        }
        if !r.public {
            p.profile.add_persistent_stat(stat::COMPETED_CUSTOM, 1);
        }
        self.messages.push(Message::TrackStat { name: stat::EVENT_DROP_COST, n: r.fee() });
        self.count_joined();
        if self.selected.valid() {
            let peak = p.drops.peak(self.selected.key());
            p.profile.add_persistent_stat(&format!("{}{peak}", stat::GLOBAL_EVENT), 1);
        } else {
            // PORT(choice): a join with no shown drop at +8 adds no GlobalEvent%u. On the console the join comes from
            // the equipment screen (FEJoinCurrentEventMessage 0x430CBFC1 from 0x825FB660) after the drop screen kept
            // its valid handle at +8 (0x82426CC4…0x82426CE8); UiDrop_Peak 0x82EAC9B0 on the reset's invalid handle
            // finds no attribute (0x8313E240 returns 0 at 0x8313E250) and reads a ge_drop through the handle's +0x10
            // (0x82EACA08…0x82EACA24).
            self.notes.push("liveevents: the join's GlobalEvent%u: no drop shown at +8".into());
        }
    }

    pub(super) fn count_joined(&mut self) {
        self.joined_count = self.joined_count.saturating_add(1);
        // PORT(choice): a joined count below 0 adds 0 to the stat. 0x82423550 takes one off the count for every last
        // call (202), also of an event joined in an earlier session or never joined, so it can fall below 0; the
        // console handed the count's 32 bits to the stats' unsigned saturating add (0x82587FDC-0x82587FFC), which
        // turns a negative count into 0xFFFFFFFF. The count itself moves as the console's, saturating at the int's
        // ends instead of wrapping (2³¹ last calls away).
        let n = u32::try_from(self.joined_count).unwrap_or(0);
        self.messages.push(Message::TrackStat { name: stat::PARTICIPATING, n });
    }

    pub fn race_start(&mut self, p: &mut Parts<'_>) {
        self.result = None;
        let v = &mut *p.values;
        let (pool, share, players, score) =
            self.record.as_ref().map_or((0, 0, 0, ScoreId::Time), |r| (r.pool, r.share, r.players, r.score));
        set_pot(v, pool);
        v.set_int(ui::USER_POT_SHARE, share as i32);
        let players = match self.record.as_ref() {
            Some(r) if self.h2h_record(r) => r.h2h_members,
            _ => players,
        };
        v.set_int(ui::NUM_USERS, players as i32);
        v.set_bool(ui::IS_EVENT_FINISHED, false);
        v.set_str(ui::LEADER_GAMERTAG, "");
        v.set_int(ui::LEADER_SCORE, -1);
        v.set_bool(ui::LEADERBOARD_COMPACT, true);
        v.set_int(ui::SCORE_ID, score_kind(score));
        self.ended = false;
        self.charge = false;
        self.charge_latch = true;
        v.set_int(ui::HUD_PLAYER_RANK, 0);
        for id in [ui::HUD_LEADER_NAME, ui::HUD_LEADER_TIME, ui::HUD_GHOST1_NAME, ui::HUD_GHOST1_TIME] {
            v.set_str(id, "");
        }
        v.set_int(ui::HUD_GHOST1_RANK, 0);
        v.set_str(ui::HUD_GHOST2_NAME, "");
        v.set_str(ui::HUD_GHOST2_TIME, "");
        v.set_int(ui::HUD_GHOST2_RANK, 0);
    }

    pub fn gameplay_state(&mut self, p: &mut Parts<'_>, state: i32) {
        if !p.event_mode {
            return;
        }
        match state {
            2 => {
                self.charge = self.charge_latch;
                self.cleanup(p);
            }
            5 => {
                self.cleanup(p);
                self.cache.renew_after_level();
                self.in_event_level = false;
            }
            _ => {}
        }
    }
}

pub(super) fn score_kind(score: ScoreId) -> i32 {
    match score {
        ScoreId::Time => 0,
        ScoreId::Views => 1,
        ScoreId::Descended => 2,
    }
}

pub(super) fn set_pot(v: &mut crate::game::values::UiValues, pool: i64) {
    v.set_long(ui::POT_SIZE, pool);
}

impl LiveEvents {
    pub fn start_ride(&mut self, p: &mut Parts<'_>) {
        let Some(event) = self.event() else { return };
        self.cache.no_completion.send::<SubscribeBrackets>(p.online, event, &mut self.notes);
        self.last_call_note = Some(p.notifications.subscribe(lane::LAST_CALL));
        self.over_note = Some(p.notifications.subscribe(lane::OVER));
        self.heat_subscribe(p);
        self.cache.listener = true;
        self.cache.set_active(event);
        let request = StartCompetingRequest { event, unk_res: self.charge };
        match online::send::<StartCompeting>(p.online, &request) {
            Ok(pending) => self.requests.start = Some(pending),
            Err(e) => self.notes.push(format!("liveevents: start not sent: {e}")),
        }
        self.roster_copies = self.roster_copies.wrapping_add(1);
    }

    fn start_answer(&mut self, p: &mut Parts<'_>, end: Result<CompetingState, OnlineError>) {
        let state = match end {
            Ok(state) => state,
            Err(e) => {
                self.notes.push(format!("liveevents: start refused: {e}"));
                self.ready = true;
                return;
            }
        };
        let Some(mut r) = self.record.take() else { return };
        self.cache.update(r.event, &state);
        self.cache.follow(p.online, p.notifications, Some(r.event));
        r.pool = state.pool;
        r.players = state.players;
        r.best = brackets::raw(state.user.best_score);
        r.bracket = brackets::raw(state.user.bracket);
        r.share = state.user.share;
        r.unk_natt = state.user.unk_natt;
        r.h2h_members = state.h2h_members.unwrap_or(0);
        let h2h = self.h2h_record(&r);
        if let Some(l) = brackets::leader(r.ascending, &state.brackets, r.best) {
            let name = l.name.as_ref().map(|n| n.as_str().to_owned()).unwrap_or_default();
            self.leader = Leader { name, ghost: l.ghost, score: brackets::raw(l.score) };
        }
        let v = &mut *p.values;
        v.set_int(ui::USER_BEST, r.best as i32);
        v.set_int(ui::USER_BRACKET, r.bracket as i32);
        v.set_int(ui::PREV_BEST, r.best as i32);
        v.set_int(ui::PREV_RANK, r.bracket as i32);
        let own = p.me.map(|m| m.name.as_str().to_owned()).unwrap_or_default();
        if !h2h {
            super::board::publish_rows(v, &state.brackets, r.bracket, r.best, &own);
        }
        if r.settings.contains(EventSetting::HideLeaderboard) {
            v.set_bool(ui::HUD_LEADERBOARD_IS_ACTIVE, false);
            v.set_bool(ui::LEADERBOARD_ENABLED, false);
        } else {
            v.set_bool(ui::HUD_LEADERBOARD_IS_ACTIVE, true);
            v.set_bool(ui::LEADERBOARD_ENABLED, true);
            v.set_bool(ui::LEADERBOARD_COMPACT, false);
        }
        if r.settings.contains(EventSetting::DisallowRewind) {
            self.messages.push(Message::PlayerStateValue { index: 0x2C, value: 0 });
        }
        v.set_bool(ui::HUD_RACE_STARTED, true);
        self.bigworld_start(p, &r);
        if r.ride_cost < 1 || !self.charge {
            self.leader_or_ping(p, &r);
        } else {
            if !h2h {
                let bill = u32::try_from(p.profile.credits().clamp(0, i64::from(u32::MAX))).unwrap_or(u32::MAX);
                let amount = bill.min(r.ride_cost as u32);
                fe_credit(p, -(amount as i32), false, true);
            }
            self.messages.push(Message::Save);
        }
        self.notify_started(p, r.event);
        let players = state.players;
        self.record = Some(r);
        raise_riders(p.profile, players);
    }

    fn notify_started(&mut self, p: &mut Parts<'_>, event: EventId) {
        let notice = LiveEventStartedCompeting { event, character: p.values.int(CHARACTER_KEY).cast_unsigned() };
        let request = NoticeRequest { notice, targets: p.friends.post_targets() };
        match online::send::<PostNotification>(p.online, &request) {
            Ok(pending) => self.requests.notices.push(pending),
            Err(e) => self.notes.push(format!("liveevents: the start's notice not sent: {e}")),
        }
    }

    fn leader_or_ping(&mut self, p: &mut Parts<'_>, r: &Entry) {
        let heat = self.executable.runs_head_to_head() && r.settings.contains(EventSetting::HeadToHead);
        if let Some(ghost) = self.leader.ghost
            && !heat
            && !r.settings.contains(EventSetting::HideLeaderGhost)
            && r.score != ScoreId::Descended
        {
            self.messages.push(Message::LeaderGhost { ghost, name: self.leader.name.clone() });
            return;
        }
        self.send_ping(p, r.event);
    }

    pub fn ping(&mut self, p: &mut Parts<'_>) {
        if let Some(event) = self.event() {
            self.send_ping(p, event);
        }
    }

    fn send_ping(&mut self, p: &mut Parts<'_>, event: EventId) {
        match online::send::<TimingPing>(p.online, &EventRequest { event }) {
            Ok(pending) => self.requests.ping = Some(pending),
            Err(e) => self.notes.push(format!("liveevents: ping not sent: {e}")),
        }
        self.timing.sent(self.clock_ms);
    }

    fn ping_answer(&mut self, end: Result<TimingPingResponse, OnlineError>) {
        if let Ok(t) = end {
            self.timing.answered(t.remaining_ms, self.clock_ms);
        }
        self.ready = true;
    }
}

pub(super) fn fe_credit(p: &mut Parts<'_>, amount: i32, earned: bool, shown: bool) {
    p.profile.add_credits(i64::from(amount), earned);
    if shown {
        crate::game::bank::adjust(p.values, i64::from(amount));
    } else {
        crate::game::bank::set_balance(p.values, p.profile.credits());
    }
}

fn raise_riders(profile: &mut ssx_assets::career::Profile, players: u32) {
    let key = ssx_formats::attrib::fnv1(stat::RIDERS_IN_EVENT.as_bytes());
    let current = profile.stats.records.get(&key).map_or(0, |r| r.value);
    if current < players {
        profile.add_persistent_stat(stat::RIDERS_IN_EVENT, players - current);
    }
}

fn entry_drop_type(p: &Parts<'_>, r: &Entry) -> Option<u32> {
    p.drops.record(r.drop.key()).map(|e| e.event_type as u32)
}

fn post_state(v: &mut crate::game::values::UiValues, successful: bool, code: u32) {
    v.set_bool(ui::POST_COMPLETED, true);
    v.set_bool(ui::POST_SUCCESSFUL, successful);
    v.set_int(ui::POST_RESULT, code as i32);
}

impl LiveEvents {
    pub fn finished(
        &mut self,
        p: &mut Parts<'_>,
        record: &EventResult,
        drop_type: u32,
        ride: RideEnd,
        bounds: XpBounds,
    ) -> Option<i32> {
        if self.ended {
            return None;
        }
        self.charge_latch = false;
        p.values.set_bool(ui::HUD_RANK_IS_ACTIVE, false);
        let r = self.record.clone()?;
        let result = ride_result(r.score, record, self.h2h_record(&r));
        self.result = Some(result);
        self.show_result(p, &r, result);
        let tu302 = self.executable.runs_head_to_head();
        if tu302 {
            let data = if result.score == 0 { NONE } else { result.score };
            self.heat_send(p, PlayerState::Finished, data);
        }
        if beats(r.ascending, result.score, r.best) {
            self.upload_or_post(p, drop_type);
        } else if !(tu302 && r.settings.contains(EventSetting::HeadToHead)) {
            post_state(p.values, true, 0);
        }
        let entry_type = entry_drop_type(p, &r);
        let xp = if !tu302 {
            Some(super::ride_end::ride_xp(bounds, r.players, r.bracket, entry_type, ride))
        } else if self.h2h_record(&r) {
            None
        } else {
            let bracket = self.run_bracket(&r, result.score);
            Some(super::ride_end::ride_xp_302(bounds, r.players, bracket, entry_type, ride))
        };
        match entry_type {
            Some(t) => {
                if let Some(code) = super::ride_end::record_code(t, result.score, r.best, self.leader.score) {
                    self.messages.push(Message::PlayerStateValue { index: 0x55, value: code });
                }
            }
            None => self.notes.push(format!("liveevents: the record's drop {:#010x} has no collection", r.drop.key())),
        }
        self.ready = false;
        self.bigworld_leave();
        let attrib = |key| p.profile.attribs.get(&key).copied().unwrap_or(0);
        let (bill, earn, mpur) = (attrib(ATTRIB_CREDITS), attrib(ATTRIB_EARNED), attrib(ATTRIB_MPUR));
        self.notes.push(super::ride_end::telemetry(&result, bill, earn, mpur));
        xp
    }

    pub fn ended(&mut self, p: &mut Parts<'_>, record: &EventResult, ride: RideEnd, bounds: XpBounds) -> Option<i32> {
        let tu302 = self.executable.runs_head_to_head();
        if tu302 {
            self.heat_send(p, PlayerState::Finished, NONE);
        }
        self.ended = true;
        self.charge_latch = false;
        self.bigworld_leave();
        p.values.set_bool(ui::HUD_RANK_IS_ACTIVE, false);
        let r = self.record.clone()?;
        let result = ride_result(r.score, record, self.h2h_record(&r));
        self.result = Some(result);
        self.show_result(p, &r, result);
        if r.score != ScoreId::Descended {
            post_state(p.values, true, 0);
            return None;
        }
        if beats(r.ascending, result.score, r.best) {
            self.post(p, -1);
        } else {
            post_state(p.values, true, 0);
        }
        let xp = if tu302 {
            let bracket = self.run_bracket(&r, result.score);
            super::ride_end::ride_xp_302(bounds, r.players, bracket, entry_drop_type(p, &r), ride)
        } else {
            super::ride_end::ride_xp(bounds, r.players, r.bracket, entry_drop_type(p, &r), ride)
        };
        self.ready = false;
        Some(xp)
    }

    fn show_result(&mut self, p: &mut Parts<'_>, r: &Entry, result: RideResult) {
        let shown = if r.score != ScoreId::Descended && result.failed { NONE } else { result.score };
        p.values.set_int(ui::CURRENT_SCORE, shown as i32);
        p.values.set_bool(ui::POST_COMPLETED, false);
        p.values.set_int(ui::POST_RESULT, 0);
        if self.paused {
            p.values.set_bool(ui::ENDED_WHILE_PAUSED, true);
        } else {
            self.messages.push(Message::ShowResultsScreen);
        }
    }

    fn upload_or_post(&mut self, p: &mut Parts<'_>, drop_type: u32) {
        if self.game_state != 6 {
            self.ghost_uploaded(p, 2, None);
            return;
        }
        if drop_type == 3 || drop_type == 4 || self.head_to_head() {
            self.ghost_uploaded(p, 0, None);
            return;
        }
        self.start_ghost_task();
        // PORT(choice): without a session user (`RiderNet::me` none: signed out during the ride) the user header's name
        // is empty and the upload is sent as any request without a session is. The console's 0x82434818 read the hub's
        // local user (`*(0x8289E780())+0x48`) without a test, which a signed-in hub always has.
        let name = p.me.map(|u| u.name.as_str().to_owned()).unwrap_or_default();
        self.messages.push(Message::UploadGhost { score: self.result.map_or(NONE, |r| r.score), name });
    }

    pub fn repost(&mut self, p: &mut Parts<'_>, drop: u32) {
        // PORT(choice): a drop the class does not hold is not reposted (a note); the console's `UiDrop_EventType`
        // reads the key's collection without a test, as the flow's drop (+0x7470) is the event level's loaded drop.
        let Some(event_type) = p.drops.record(drop).map(|e| e.event_type) else {
            self.notes.push(format!("liveevents: no repost: the class holds no drop {drop:#010x}"));
            return;
        };
        self.upload_or_post(p, u32::try_from(event_type).unwrap_or(u32::MAX));
    }

    pub fn ghost_uploaded(&mut self, p: &mut Parts<'_>, status: u32, ghost: Option<i32>) {
        let score = self.result.map_or(NONE, |r| r.score);
        if status == 0 && score != NONE {
            self.post(p, ghost.unwrap_or(-1));
            return;
        }
        post_state(p.values, false, status);
    }

    fn post(&mut self, p: &mut Parts<'_>, ghost: i32) {
        let (Some(event), Some(result)) = (self.event(), self.result) else { return };
        let request = PostResultRequest { event, score: result.score, unk_flag: !result.failed, ghost };
        match online::send::<PostResult>(p.online, &request) {
            Ok(pending) => self.requests.post = Some(pending),
            Err(e) => self.notes.push(format!("liveevents: result not posted: {e}")),
        }
    }
}

impl LiveEvents {
    fn post_answer(&mut self, p: &mut Parts<'_>, end: Result<CompetingState, OnlineError>) {
        match end {
            Ok(state) => self.posted(p, state),
            Err(e) => {
                self.notes.push(format!("liveevents: result refused: {e}"));
                post_state(p.values, false, status(&e));
            }
        }
        self.messages.push(Message::Save);
    }

    fn posted(&mut self, p: &mut Parts<'_>, state: CompetingState) {
        let Some(mut r) = self.record.take() else { return };
        self.cache.update(r.event, &state);
        r.players = state.players;
        r.pool = state.pool;
        let own = p.me.map(|m| m.name.as_str().to_owned()).unwrap_or_default();
        self.project(p.values, &mut r, &state.brackets, &own);
        r.unk_natt = state.user.unk_natt;
        r.bracket = brackets::raw(state.user.bracket);
        r.best = brackets::raw(state.user.best_score);
        r.joined = state.user.joined;
        r.share = state.user.share;
        let v = &mut *p.values;
        v.set_int(ui::USER_BEST, r.best as i32);
        v.set_int(ui::USER_BRACKET, r.bracket as i32);
        v.set_int(ui::USER_POT_SHARE, r.share as i32);
        v.set_int(ui::NEXT_BRACKET, self.next.bracket as i32);
        v.set_int(ui::NEXT_BRACKET_SCORE, self.next.score as i32);
        v.set_int(ui::NEXT_BRACKET_EARNINGS, self.next.earnings as i32);
        post_state(v, true, 0);
        self.post_joined(p, &r, brackets::raw(state.user.best_score).into(), r.post);
        self.record = Some(r);
    }

    pub(super) fn ridden_brackets(&mut self, p: &mut Parts<'_>, b: &ssx_ridernet_proto::notifications::EventBrackets) {
        let Some(mut r) = self.record.take() else { return };
        if r.event == b.event {
            let own = p.me.map(|m| m.name.as_str().to_owned()).unwrap_or_default();
            self.project(p.values, &mut r, &b.brackets, &own);
        }
        self.record = Some(r);
    }

    pub(super) fn project(
        &mut self,
        v: &mut crate::game::values::UiValues,
        r: &mut Entry,
        list: &[BracketInfo],
        own: &str,
    ) {
        if self.executable.runs_head_to_head() {
            self.held_brackets = Some((r.event, list.to_vec()));
        }
        r.bracket = brackets::bracket_of(r.ascending, list, r.best);
        if !self.h2h_record(r) {
            super::board::publish_rows(v, list, r.bracket, r.best, own);
        }
        if let Some(b) = usize::try_from(r.bracket).ok().and_then(|i| list.get(i)) {
            r.share = b.pot;
            v.set_int(ui::USER_POT_SHARE, r.share as i32);
            let index = usize::try_from(r.bracket).unwrap_or(usize::MAX);
            self.next = brackets::next(r.ascending, list, index, r.best, r.share).unwrap_or_default();
            v.set_int(ui::NEXT_BRACKET, self.next.bracket as i32);
            v.set_int(ui::NEXT_BRACKET_SCORE, self.next.score as i32);
            v.set_int(ui::NEXT_BRACKET_EARNINGS, self.next.earnings as i32);
        }
        v.set_int(ui::USER_BRACKET, r.bracket as i32);
    }

    pub(super) fn post_joined(&mut self, p: &mut Parts<'_>, r: &Entry, score: Option<u32>, prev: u32) {
        let post = LiveEventJoined {
            drop: r.track,
            event: r.event,
            unk_bscr: score.filter(|&s| s != NONE),
            unk_expr: r.ends_at,
            unk_efee: r.fee(),
            unk_sprt: r.unk_sprt,
        };
        let request = post_request(OutgoingPost::LiveEventJoined(post), p.friends);
        match online::send::<PostToWall>(p.online, &request) {
            Ok(pending) => self.requests.walls.push((pending, r.event, prev)),
            Err(e) => self.notes.push(format!("liveevents: joined post not sent: {e}")),
        }
    }

    fn wall_answer(
        &mut self,
        wall: &mut Wall,
        online: &mut dyn Online,
        event: EventId,
        prev: u32,
        end: Result<PostAnswer, OnlineError>,
    ) {
        if prev != NONE
            && let Some(post) = PostId::new(prev)
        {
            wall.delete(online, post);
        }
        if let Ok(a) = end
            && let Some(e) = self.cache.entries.iter_mut().find(|e| e.event == event)
        {
            e.post = a.post.get();
        }
    }
}

impl LiveEvents {
    pub fn cleanup(&mut self, p: &mut Parts<'_>) {
        if self.shown
            && let Some(event) = self.event()
        {
            self.cache.no_completion.send::<UnsubscribeBrackets>(p.online, event, &mut self.notes);
            self.cache.no_completion.send::<EndCompeting>(p.online, event, &mut self.notes);
        }
        self.over_note = None;
        self.heat_unsubscribe();
        self.cache.clear_active();
        self.ready = false;
        self.bigworld_leave();
        self.charge_latch = false;
    }

    fn last_call(&mut self, event: EventId) {
        self.joined_count = self.joined_count.saturating_sub(1);
        if let Some(r) = self.record.as_ref().filter(|r| r.event == event) {
            self.messages.push(Message::LastCall { score: score_kind(r.score) as u32 });
        }
    }

    fn over(&mut self, p: &mut Parts<'_>, event: EventId, list: &[BracketInfo]) {
        let Some(mut r) = self.record.take() else { return };
        if r.event == event {
            let own = p.me.map(|m| m.name.as_str().to_owned()).unwrap_or_default();
            self.project(p.values, &mut r, list, &own);
            p.values.set_bool(ui::IS_EVENT_FINISHED, true);
        }
        self.record = Some(r);
    }

    pub fn pause(&mut self) {
        self.paused = true;
        self.bigworld_pause(true);
    }

    pub fn resume(&mut self) {
        self.paused = false;
        self.bigworld_pause(false);
    }

    pub fn state_changed(&mut self, state: i32, previous: i32) {
        self.game_state = state;
        if state == 6 {
            self.ending_notice = false;
        } else {
            self.bigworld_leave();
        }
        if state < 6 && previous == 6 {
            self.ending_notice = true;
        }
    }

    pub(super) fn tick(&mut self, p: &mut Parts<'_>) {
        if !self.shown {
            return;
        }
        let Some(r) = self.record.as_ref() else { return };
        let (ends_at, duration_ms, kind) = (r.ends_at, r.duration_ms, score_kind(r.score));
        let mut left = clock::remaining_ms(ends_at, p.now);
        if self.executable.runs_head_to_head() {
            left = self.heat_tick(p, left, kind);
        }
        p.values.set_int(ui::REMAINING_MS, left as i32);
        let zero = p.values.bool(ui::IS_EVENT_TIME_ZERO);
        if left == 0 && !zero {
            p.values.set_bool(ui::IS_EVENT_TIME_ZERO, true);
        } else if left != 0 && zero {
            p.values.set_bool(ui::IS_EVENT_TIME_ZERO, false);
        }
        let text = clock::countdown(p.loc, left, Style::Both);
        p.values.set_str(ui::REMAINING_TIME_TEXT, text);
        p.values.set_int(ui::REMAINING_TIME_STATE, clock::state(left, duration_ms));
    }

    pub(super) fn take_notes(&mut self, p: &mut Parts<'_>) {
        use ssx_ridernet_proto::notifications::Notification;
        while let Some(n) = self.last_call_note.as_mut().and_then(|s| s.take()) {
            if let Notification::EventLastCall(e) = n {
                self.last_call(e.event);
            }
        }
        while let Some(n) = self.over_note.as_mut().and_then(|s| s.take()) {
            if let Notification::EventOver(b) = n {
                self.over(p, b.event, &b.brackets);
            }
        }
    }

    pub(super) fn poll(&mut self, p: &mut Parts<'_>) {
        if let Some(Status::Ready(end)) = self.requests.join.map(|r| r.poll(p.online)) {
            self.requests.join = None;
            self.join_answer(p, end);
        }
        if let Some(Status::Ready(end)) = self.requests.start.map(|r| r.poll(p.online)) {
            self.requests.start = None;
            self.start_answer(p, end);
        }
        if let Some(Status::Ready(end)) = self.requests.ping.map(|r| r.poll(p.online)) {
            self.requests.ping = None;
            self.ping_answer(end);
        }
        if let Some(Status::Ready(end)) = self.requests.post.map(|r| r.poll(p.online)) {
            self.requests.post = None;
            self.post_answer(p, end);
        }
        if let Some(Status::Ready(end)) = self.requests.create.map(|r| r.poll(p.online)) {
            self.requests.create = None;
            self.create_answer(p, end);
        }
        let mut ended = Vec::new();
        self.requests.walls.retain(|&(pending, event, prev)| match pending.poll(p.online) {
            Status::Ready(end) => {
                ended.push((event, prev, end));
                false
            }
            Status::Pending => true,
        });
        for (event, prev, end) in ended {
            self.wall_answer(p.wall, p.online, event, prev, end);
        }
        self.requests.notices.retain(|pending| matches!(pending.poll(p.online), Status::Pending));
    }
}
