use ssx_assets::career::Profile;
use ssx_physics::event::EventResult;
use ssx_ridernet_proto::activityfeed::{OutgoingPost, PostAnswer, PostId, PostNotification, PostToWall};
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::error::{ErrorAnswer, LiveEventsError};
use ssx_ridernet_proto::liveevents::{
    CompetingState, EventData, EventId, EventSettings, EventUserData, JoinEvent, Network, PostResult, PublicEvents,
    QueryEvent, QueryPublicEvents, ScoreId, SortOrder, StartCompeting, TimingPing, TimingPingResponse, WinCondition,
};
use ssx_ridernet_proto::online::OnlineError;
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::useridentification::{UserDataEntry, UserDataResponse};
use ssx_ridernet_proto::{AccountName, DropKey, Empty, Endpoint, EntityId};

use super::super::cache::Entry;
use super::super::ride_end::{RideEnd, XpBounds};
use super::super::{LiveEvents, Message, Parts, ui};
use super::trick_brackets;
use crate::game::loc::{Language, Localization};
use crate::game::notifications::Notifications;
use crate::game::values::UiValues;

pub(super) fn record(event: u32, track: u32, score: ScoreId, cost: i32, fee: i32, ends_at: u32) -> EventData {
    let sort = if score == ScoreId::Time { SortOrder::Ascending } else { SortOrder::Descending };
    EventData {
        event: EventId::new(event).expect("an id"),
        name: String::new(),
        settings: EventSettings::default(),
        win: WinCondition { score, sort },
        track: DropKey(track),
        duration_ms: 3_600_000,
        ride_cost: cost,
        entry_fee: fee,
        unk_matt: 0,
        presentation: "p".into(),
        max_gear_level: 0,
        network: Network::Everyone,
        pool: 0,
        players: 1,
        ends_at,
        countdown_speed: None,
        h2h_members: None,
    }
}

fn entry(d: &EventData) -> Entry {
    Entry::from_record(d)
}

struct World {
    online: Scripted,
    values: UiValues,
    profile: Profile,
    notes: Notifications,
    me: SessionUser,
    loc: Localization,
    now: u32,
    mode: bool,
    friends: crate::game::friends::Friends,
    drops: super::super::drops::Records,
    wall: crate::game::activity::wall::Wall,
}

impl World {
    fn new() -> Self {
        let me = SessionUser {
            id: EntityId::new(7).expect("an id"),
            name: AccountName::try_from("me".to_owned()).expect("a name"),
        };
        World {
            online: Scripted::new(),
            values: UiValues::new(),
            profile: Profile::new(),
            notes: Notifications::default(),
            me,
            loc: Localization::empty(Language::English),
            now: 1000,
            mode: true,
            friends: crate::game::friends::Friends::default(),
            drops: super::super::drops::Records::explore((1..=0x100).filter(|&k| k != 0xBAD)),
            wall: crate::game::activity::wall::Wall::default(),
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Parts<'_>) -> R) -> R {
        let mut p = Parts {
            online: &mut self.online,
            values: &mut self.values,
            profile: &mut self.profile,
            notifications: &self.notes,
            me: Some(&self.me),
            now: self.now,
            drops: &mut self.drops,
            loc: &mut self.loc,
            event_mode: self.mode,
            friends: &self.friends,
            wall: &mut self.wall,
        };
        f(&mut p)
    }

    fn frames(&mut self, m: &mut LiveEvents, n: usize) {
        for _ in 0..n {
            self.with(|p| m.frame(p, 1.0 / 30.0));
        }
    }
}

fn competing(best: Option<u32>, bracket: Option<u32>, joined: bool) -> CompetingState {
    CompetingState {
        pool: 9000,
        players: 4,
        brackets: trick_brackets(),
        ends_at: 5000,
        user: EventUserData { best_score: best, share: 0, bracket, joined, unk_natt: 0 },
        h2h_members: None,
    }
}

fn refusal(e: LiveEventsError) -> OnlineError {
    OnlineError::Refused(ErrorAnswer::new(e, ""))
}

fn path<E: Endpoint>() -> &'static str {
    E::PATH
}

#[test]
fn a_join_charges_nothing_and_posts_the_joined_wall_post() {
    let mut w = World::new();
    let (ann, bob) = (EntityId::new(31).expect("an id"), EntityId::new(32).expect("an id"));
    let name = |s: &str| AccountName::try_from(s.to_owned()).expect("a name");
    let members = vec![ListMember { entity: ann, name: name("ann") }, ListMember { entity: bob, name: name("bob") }];
    w.friends.lists.file(FriendLists { friends: members, pending: Vec::new() });
    let users = vec![
        UserDataEntry { entity: ann, name: name("ann"), flags: 3, data: Default::default() },
        UserDataEntry { entity: bob, name: name("bob"), flags: 1, data: Default::default() },
    ];
    w.friends.users.answered(&UserDataResponse { users }, std::time::Instant::now());
    let mut m = LiveEvents::default();
    m.select(entry(&record(11, 70, ScoreId::Views, 1000, 0, 5000)));
    w.online.answer::<JoinEvent>(&Empty {}, 0).expect("scripted");
    w.with(|p| m.join(p));
    assert_eq!(m.messages, [Message::Busy(true)]);
    m.messages.clear();
    w.frames(&mut m, 1);
    assert_eq!(m.messages[0], Message::Busy(false));
    assert!(m.messages.contains(&Message::JoinResult(0)));
    assert!(m.messages.contains(&Message::TrackStat { name: super::super::run::stat::EVENT_DROP_COST, n: 0 }));
    assert_eq!(w.profile.credits(), 4500, "0x82429FC8 moves no credit");
    assert_eq!(m.joined_count, 1);
    let posted = w.online.sent().iter().position(|s| s.path == path::<PostToWall>()).expect("the joined post");
    let post = w.online.sent_request::<PostToWall>(posted).expect("a post").expect("read");
    let OutgoingPost::LiveEventJoined(j) = post.post else { panic!("not the joined post") };
    assert_eq!((j.drop, j.event.get(), j.unk_bscr, j.unk_expr), (DropKey(70), 11, None, 5000));
    assert_eq!(j.unk_sprt, u32::MAX, "a public entry's SPRT is the constructor's -1");
    assert_eq!(post.targets, [ann], "the online friend");
}

#[test]
fn join_refusals_map_to_their_codes() {
    for (error, code, post) in [
        (LiveEventsError::EventFull, 1, false),
        (LiveEventsError::InvalidEventId, 2, false),
        (LiveEventsError::PermissionDenied, 3, false),
        (LiveEventsError::Unknown, 4, false),
        (LiveEventsError::PlayerAlreadyJoined, 0, false),
    ] {
        let mut w = World::new();
        let mut m = LiveEvents::default();
        m.select(entry(&record(11, 70, ScoreId::Views, 0, 0, 5000)));
        w.online.fail(path::<JoinEvent>(), refusal(error), 0);
        w.with(|p| m.join(p));
        w.frames(&mut m, 1);
        assert!(m.messages.contains(&Message::JoinResult(code)), "{error:?}");
        assert_eq!(w.online.sent().iter().any(|s| s.path == path::<PostToWall>()), post);
        assert_eq!(m.create_state, if code == 0 { 0 } else { 2 });
    }
}

fn charged_start(w: &mut World, m: &mut LiveEvents, cost: i32, answer: CompetingState) {
    m.select(entry(&record(12, 70, ScoreId::Views, cost, 0, 5000)));
    w.with(|p| m.race_start(p));
    assert!(m.charge_latch && !m.charge);
    w.with(|p| m.gameplay_state(p, 2));
    assert!(m.charge && !m.charge_latch, "state 2 copies the latch, the cleanup clears it");
    w.online.answer::<StartCompeting>(&answer, 0).expect("scripted");
    w.with(|p| m.start_ride(p));
    let start = w.online.sent().iter().position(|s| s.path == path::<StartCompeting>()).expect("sent");
    let req = w.online.sent_request::<StartCompeting>(start).expect("a start").expect("read");
    assert!(req.unk_res, "RES is +0x3FA");
    w.frames(m, 1);
}

#[test]
fn a_charged_start_takes_the_ride_cost_and_pings_not() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 1000, competing(Some(600), Some(1), true));
    assert_eq!(w.profile.credits(), 3500, "min(bank, COST)");
    assert_eq!(crate::game::bank::adjustment(&w.values), -1000, "shown");
    assert!(m.messages.contains(&Message::Save));
    assert!(!w.online.sent().iter().any(|s| s.path == path::<TimingPing>()), "0x8242DCA4 skips 0x82422970");
    assert!(!m.ready);
    assert_eq!(w.values.int(ui::USER_BEST), 600);
    assert_eq!(w.values.int(ui::USER_BRACKET), 1);
    assert_eq!(m.leader.score, 800, "the BTM of the bracket above");
    let rows = w.values.bracket_rows(ui::BRACKET_PLAYER_SCORE);
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["bob", "me", "eve"]);
    assert_eq!(w.values.bracket_rows(ui::IN_GAME_LEADERBOARD_BRACKETS).len(), 3, "0x8241D800: every bracket's BTM");
    let cached = m.cache.get(EventId::new(12).expect("id"));
    assert!(cached.is_none(), "the manager's record is not in the cache: 0x82413830 finds nothing");
}

#[test]
fn the_start_raises_the_riders_stat_to_the_event_s_players() {
    let riders = |p: &Profile| {
        let key = ssx_formats::attrib::fnv1(super::super::run::stat::RIDERS_IN_EVENT.as_bytes());
        p.stats.records.get(&key).map(|r| (r.value, r.scope))
    };
    let mut w = World::new();
    assert_eq!(riders(&w.profile), None);
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, CompetingState { players: 1, ..competing(None, None, true) });
    assert_eq!(riders(&w.profile), Some((1, 2)), "one rider");
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, CompetingState { players: 7, ..competing(None, None, true) });
    assert_eq!(riders(&w.profile), Some((7, 2)), "more riders raise it");
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, CompetingState { players: 3, ..competing(None, None, true) });
    assert_eq!(riders(&w.profile), Some((7, 2)), "fewer leave it");
}

#[test]
fn a_poor_rider_pays_the_bank_and_a_free_ride_pings() {
    let mut w = World::new();
    w.profile.add_credits(-4000, false);
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 1000, competing(None, None, true));
    assert_eq!(w.profile.credits(), 0, "the bank (500) is below the cost");
    let mut w = World::new();
    let mut m = LiveEvents::default();
    w.online.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 60_000 }, 0).expect("scripted");
    charged_start(&mut w, &mut m, 0, competing(None, None, true));
    assert_eq!(w.profile.credits(), 4500);
    assert!(w.online.sent().iter().any(|s| s.path == path::<TimingPing>()));
    w.frames(&mut m, 1);
    assert!(m.ready, "0x8241C4E0 sets +0x3F8");
    assert!(m.timing.estimate.is_some());
}

#[test]
fn a_first_run_after_the_selection_sends_res_0_and_is_not_charged() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    (m.charge, m.ready) = (true, true);
    m.select(entry(&record(12, 70, ScoreId::Views, 1000, 0, 5000)));
    assert!(!m.charge && !m.ready, "the selection clears RES and the spawn");
    w.online.answer::<StartCompeting>(&competing(None, None, true), 0).expect("scripted");
    w.online.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 60_000 }, 0).expect("scripted");
    w.with(|p| m.start_ride(p));
    let start = w.online.sent().iter().position(|s| s.path == path::<StartCompeting>()).expect("sent");
    assert!(!w.online.sent_request::<StartCompeting>(start).expect("a start").expect("read").unk_res);
    w.frames(&mut m, 1);
    assert_eq!(w.profile.credits(), 4500, "COST 1000 not taken with RES 0");
    assert!(!m.messages.contains(&Message::Save));
    assert!(w.online.sent().iter().any(|s| s.path == path::<TimingPing>()), "0x82422970");
    w.frames(&mut m, 1);
    assert!(m.ready, "0x8241C4E0 sets +0x3F8");
}

#[test]
fn a_refused_start_lets_the_ride_spawn_and_takes_nothing() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    m.select(entry(&record(12, 70, ScoreId::Views, 1000, 0, 5000)));
    w.with(|p| m.race_start(p));
    w.with(|p| m.gameplay_state(p, 2));
    assert!(m.charge);
    w.online.fail(path::<StartCompeting>(), refusal(LiveEventsError::InvalidEventId), 0);
    w.with(|p| m.start_ride(p));
    w.frames(&mut m, 1);
    assert!(m.ready);
    assert_eq!(w.profile.credits(), 4500);
    assert!(!w.online.sent().iter().any(|s| s.path == path::<TimingPing>()));
    assert_eq!(m.event(), EventId::new(12));
}

#[test]
fn a_started_run_notifies_the_online_friends_with_the_character_key() {
    use crate::game::fe::setup::CHARACTER_KEY;
    let mut w = World::new();
    let (ann, bob) = (EntityId::new(31).expect("an id"), EntityId::new(32).expect("an id"));
    let name = |s: &str| AccountName::try_from(s.to_owned()).expect("a name");
    let members = vec![ListMember { entity: ann, name: name("ann") }, ListMember { entity: bob, name: name("bob") }];
    w.friends.lists.file(FriendLists { friends: members, pending: Vec::new() });
    let users = vec![
        UserDataEntry { entity: ann, name: name("ann"), flags: 3, data: Default::default() },
        UserDataEntry { entity: bob, name: name("bob"), flags: 1, data: Default::default() },
    ];
    w.friends.users.answered(&UserDataResponse { users }, std::time::Instant::now());
    w.values.set_int(CHARACTER_KEY, 0x9A0F_1C2B_u32.cast_signed());
    let notices = |w: &World| -> Vec<usize> {
        let sent = w.online.sent().iter().enumerate();
        sent.filter(|(_, s)| s.path == path::<PostNotification>()).map(|(i, _)| i).collect()
    };
    let mut m = LiveEvents::default();
    m.select(entry(&record(12, 70, ScoreId::Views, 1000, 0, 5000)));
    w.online.fail(path::<StartCompeting>(), refusal(LiveEventsError::InvalidPlayerStateAction), 0);
    w.with(|p| m.start_ride(p));
    w.frames(&mut m, 1);
    assert!(m.ready && notices(&w).is_empty(), "a refused start sends nothing");

    w.online.answer::<PostNotification>(&Empty {}, 0).expect("scripted");
    w.online.answer::<PostNotification>(&Empty {}, 1).expect("scripted");
    w.online.answer::<StartCompeting>(&competing(None, None, true), 0).expect("scripted");
    w.online.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 60_000 }, 0).expect("scripted");
    m.select(entry(&record(12, 70, ScoreId::Views, 1000, 0, 5000)));
    w.with(|p| m.start_ride(p));
    w.frames(&mut m, 1);
    let first = notices(&w);
    let ping = w.online.sent().iter().position(|s| s.path == path::<TimingPing>()).expect("the ping");
    assert!(matches!(first.as_slice(), [n] if *n > ping), "{first:?} after {ping}");
    let request = w.online.sent_request::<PostNotification>(first[0]).expect("the notice").expect("read");
    assert_eq!((request.notice.event.get(), request.notice.character), (12, 0x9A0F_1C2B));
    assert_eq!(request.targets, [ann], "the online friend");
    assert_eq!(w.online.sent()[first[0]].timeout_ms, 10_000, "0x82452EF0 li r8,0x2710");

    w.values = UiValues::new();
    w.with(|p| m.race_start(p));
    w.with(|p| m.gameplay_state(p, 2));
    assert!(m.charge, "RES 1");
    w.online.answer::<StartCompeting>(&competing(Some(600), Some(1), true), 0).expect("scripted");
    w.with(|p| m.start_ride(p));
    w.frames(&mut m, 1);
    assert!(m.messages.contains(&Message::Save) && w.profile.credits() == 3500, "charged");
    let both = notices(&w);
    assert_eq!(both.len(), 2, "one per start");
    let request = w.online.sent_request::<PostNotification>(both[1]).expect("the notice").expect("read");
    assert_eq!((request.notice.event.get(), request.notice.character, request.targets), (12, 0, vec![ann]));
    w.frames(&mut m, 2);
    assert!(m.requests.notices.is_empty(), "nothing kept");
    assert_eq!(w.online.unused_scripts(), 0);
}

fn run(time_ms: u32, points: u32) -> EventResult {
    EventResult {
        event_type: None,
        points,
        time_ms,
        descent_mm: 0,
        heat_ms: 0,
        rewinds: 0,
        loops: 0,
        failed: false,
        value: 0,
        rivals: Vec::new(),
        rank: None,
        medal: None,
        place: 0,
        geotag_credits: 0,
        geotag_count: 0,
    }
}

#[test]
fn a_better_result_is_posted_and_its_answer_shown() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.state_changed(6, 3);
    w.online.answer::<PostResult>(&competing(Some(900), Some(0), true), 0).expect("scripted");
    w.with(|p| m.finished(p, &run(0, 900), 3, RideEnd::default(), XpBounds::default()));
    let at = w.online.sent().iter().position(|s| s.path == path::<PostResult>()).expect("posted");
    let req = w.online.sent_request::<PostResult>(at).expect("a post").expect("read");
    assert_eq!((req.score, req.unk_flag, req.ghost), (900, true, -1));
    assert!(m.messages.contains(&Message::ShowResultsScreen));
    w.frames(&mut m, 1);
    assert!(w.values.bool(ui::POST_COMPLETED) && w.values.bool(ui::POST_SUCCESSFUL));
    assert_eq!((w.values.int(ui::USER_BEST), w.values.int(ui::USER_BRACKET)), (900, 0));
    assert!(w.online.sent().iter().any(|s| s.path == path::<PostToWall>()), "the joined post with the score");
}

#[test]
fn a_poorer_result_or_another_state_is_not_posted() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.state_changed(6, 3);
    w.with(|p| m.finished(p, &run(0, 500), 3, RideEnd::default(), XpBounds::default()));
    assert!(!w.online.sent().iter().any(|s| s.path == path::<PostResult>()));
    assert!(w.values.bool(ui::POST_SUCCESSFUL));
    let mut m2 = LiveEvents::default();
    charged_start(&mut w, &mut m2, 0, competing(Some(600), Some(1), true));
    w.with(|p| m2.finished(p, &run(0, 900), 3, RideEnd::default(), XpBounds::default()));
    assert_eq!(w.values.int(ui::POST_RESULT), 2, "not in state 6: 0x82428690(2)");
    assert!(!w.values.bool(ui::POST_SUCCESSFUL));
}

#[test]
fn a_ghost_upload_is_asked_on_a_drop_with_ghosts() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.state_changed(6, 3);
    w.with(|p| m.finished(p, &run(0, 900), 0, RideEnd::default(), XpBounds::default()));
    assert!(m.messages.iter().any(|x| matches!(x, Message::UploadGhost { score: 900, .. })));
    w.online.answer::<PostResult>(&competing(Some(900), Some(0), true), 0).expect("scripted");
    w.with(|p| m.ghost_uploaded(p, 0, Some(42)));
    let at = w.online.sent().iter().position(|s| s.path == path::<PostResult>()).expect("posted");
    assert_eq!(w.online.sent_request::<PostResult>(at).expect("a post").expect("read").ghost, 42);
}

#[test]
fn the_public_events_are_asked_for_the_drops_that_want_one_and_expire() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    m.cache.want([DropKey(70), DropKey(71), DropKey(0xBAD)]);
    let events = vec![record(21, 70, ScoreId::Time, 1000, 0, 1500), record(22, 0xBAD, ScoreId::Views, 1000, 0, 9000)];
    w.online.answer::<QueryPublicEvents>(&PublicEvents { events }, 0).expect("scripted");
    w.frames(&mut m, 1);
    let req = w.online.sent_request::<QueryPublicEvents>(0).expect("asked").expect("read");
    assert_eq!(req.tracks, [DropKey(70), DropKey(71), DropKey(0xBAD)]);
    w.frames(&mut m, 1);
    assert!(m.cache.answered);
    let wanted = m.cache.tracks.iter().copied().collect::<Vec<_>>();
    assert_eq!(wanted, [71], "70 got one; 0xBAD's expired at once and, not a drop of the game, is not wanted again");
    let e = m.cache.get(EventId::new(21).expect("id")).expect("cached");
    assert!(e.public && e.ascending && e.ride_cost == 1000);
    assert!(m.messages.contains(&Message::EntryFilled { track: DropKey(70), event: EventId::new(21).expect("id") }));
    assert!(m.cache.get(EventId::new(22).expect("id")).is_none(), "not the game's drop: ENDT 0, expired");
    assert!(m.messages.iter().any(|x| matches!(x, Message::Expired { event, .. } if event.get() == 22)));
    m.messages.clear();
    w.now = 1500;
    w.frames(&mut m, 1);
    assert!(m.cache.get(EventId::new(21).expect("id")).is_none(), "now >= ENDT");
    assert!(m.cache.tracks.contains(&70), "a public entry's drop wants one again");
    assert!(m.messages.contains(&Message::DataChanged));
    assert_eq!(w.online.sent().iter().filter(|s| s.path == path::<QueryPublicEvents>()).count(), 1, "30 s apart");
}

#[test]
fn an_invalid_event_id_expires_the_asked_entry() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    let event = EventId::new(31).expect("id");
    w.online.fail(path::<QueryEvent>(), refusal(LiveEventsError::InvalidEventId), 0);
    w.with(|p| m.cache.query_event(p.online, event, DropKey(70), 9000, 500));
    assert_eq!(m.cache.get(event).map(|e| (e.unk_matt, e.unk_natt, e.public)), Some((0x7FFF, 1, false)));
    w.frames(&mut m, 1);
    assert!(m.messages.contains(&Message::EventGone { event }));
    assert!(m.cache.get(event).is_none(), "ENDT 0: expired by the same tick");
}

#[test]
fn the_last_call_and_the_end_come_to_the_ride() {
    use ssx_ridernet_proto::notifications::{EventBrackets, EventRef, Notification};
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    let event = EventId::new(12).expect("id");
    m.joined_count = 2;
    assert!(w.notes.dispatch(Notification::EventLastCall(EventRef { event })));
    let other = EventId::new(99).expect("id");
    assert!(w.notes.dispatch(Notification::EventLastCall(EventRef { event: other })));
    w.frames(&mut m, 1);
    assert_eq!(m.joined_count, 0, "every last call counts");
    assert_eq!(m.messages.iter().filter(|x| matches!(x, Message::LastCall { score: 1 })).count(), 1);
    assert!(w.notes.dispatch(Notification::EventOver(EventBrackets { event, brackets: trick_brackets() })));
    w.frames(&mut m, 1);
    assert!(w.values.bool(ui::IS_EVENT_FINISHED));
    w.with(|p| m.cleanup(p));
    assert!(!w.notes.dispatch(Notification::EventOver(EventBrackets { event, brackets: Vec::new() })));
    assert!(w.notes.dispatch(Notification::EventLastCall(EventRef { event })), "0x824259D0 keeps record 3");
}

#[test]
fn a_joined_count_below_zero_adds_nothing_to_the_stat() {
    use ssx_ridernet_proto::notifications::{EventRef, Notification};
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    w.with(|p| m.cleanup(p));
    m.joined_count = 0;
    for id in [91, 92] {
        assert!(w.notes.dispatch(Notification::EventLastCall(EventRef { event: EventId::new(id).expect("id") })));
    }
    w.frames(&mut m, 1);
    assert_eq!(m.joined_count, -2);
    m.messages.clear();
    m.select(entry(&record(11, 70, ScoreId::Views, 0, 0, 5000)));
    w.online.answer::<JoinEvent>(&Empty {}, 0).expect("scripted");
    w.with(|p| m.join(p));
    w.frames(&mut m, 1);
    assert!(m.messages.contains(&Message::JoinResult(0)));
    assert_eq!(m.joined_count, -1);
    let stat = super::super::run::stat::PARTICIPATING;
    assert!(m.messages.contains(&Message::TrackStat { name: stat, n: 0 }), "{:?}", m.messages);
    m.joined_count = i32::MIN;
    assert!(w.notes.dispatch(Notification::EventLastCall(EventRef { event: EventId::new(93).expect("id") })));
    w.frames(&mut m, 1);
    assert_eq!(m.joined_count, i32::MIN, "the count stops at the int's end");
}

#[test]
fn the_clock_runs_while_the_event_is_shown() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    m.select(entry(&record(12, 70, ScoreId::Views, 0, 0, 1060)));
    w.frames(&mut m, 1);
    assert!(!w.values.written(ui::REMAINING_MS), "the frame is not the FE update's slot +0x48");
    assert!(!w.with(|p| m.meta_update(p, 2)), "no notice: +0x3FE and +0x3FF clear");
    assert_eq!(w.values.int(ui::REMAINING_MS), 60_000);
    assert_eq!(w.values.int(ui::REMAINING_TIME_STATE), 1, "60 s of an hour: at most 5 %");
    assert!(!w.values.bool(ui::IS_EVENT_TIME_ZERO));
    w.now = 2000;
    w.with(|p| m.meta_update(p, 2));
    assert!(w.values.bool(ui::IS_EVENT_TIME_ZERO));
    assert_eq!(w.values.int(ui::REMAINING_TIME_STATE), 0);
}

#[test]
fn the_online_notice_needs_both_flags_and_clears_the_ending_one() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    for (ending, online) in [(true, false), (false, true)] {
        (m.ending_notice, m.notice) = (ending, online);
        assert!(!w.with(|p| m.meta_update(p, 2)));
        assert_eq!((m.ending_notice, m.notice), (ending, online), "nothing written");
    }
    assert!(!w.values.written(crate::game::fe::popup::POPUP_BODY));
    (m.ending_notice, m.notice) = (true, true);
    assert!(w.with(|p| m.meta_update(p, 2)), "posted with the event not shown");
    assert_eq!(w.values.str(crate::game::fe::popup::POPUP_BODY), "TXT_FAILED_TO_CONECT_TO_EASERVERS");
    assert_eq!((m.ending_notice, m.notice), (false, true));
    assert!(!w.with(|p| m.meta_update(p, 2)), "once");
    m.ending_notice = true;
    assert!(w.with(|p| m.meta_update(p, 1)));
    assert_eq!(w.values.str(crate::game::fe::popup::POPUP_BODY), "TXT_FAILED_SIGN_IN_TO_FIRST_PARTY_NETWORK");
}

#[test]
fn the_front_end_s_notifications_write_the_flags_as_the_handlers_do() {
    use super::super::disconnect::FeNotification as N;
    let mut m = LiveEvents::default();
    let cases = [
        ((true, true), N::PendDisconnect(1), false, (false, false)),
        ((true, true), N::PendDisconnect(0), false, (true, false)),
        ((true, true), N::PendDisconnect(2), true, (true, false)),
        ((false, false), N::ResumeDisconnect, false, (false, true)),
        ((true, true), N::EnterOnlineMode, true, (false, true)),
        ((true, false), N::EnterOnlineMode, true, (true, true)),
        ((true, true), N::EnterOnlineMode, false, (true, true)),
        ((true, true), N::LoadLatched, true, (true, false)),
        ((true, true), N::LoadLatched, false, (true, true)),
        ((true, false), N::EnterGameplay, true, (true, true)),
        ((true, false), N::EnterGameplay, false, (true, false)),
        ((true, true), N::EndGameplay, true, (true, false)),
        ((true, true), N::EndGameplay, false, (true, true)),
        ((true, true), N::CompleteUnloadingGameplay, true, (false, false)),
        ((true, true), N::CompleteUnloadingGameplay, false, (true, true)),
        ((true, true), N::RestartGameplay, true, (true, false)),
        ((true, true), N::RestartGameplay, false, (true, true)),
    ];
    for (before, n, mode, after) in cases {
        (m.ending_notice, m.notice) = before;
        m.fe_notification(n, mode);
        assert_eq!((m.ending_notice, m.notice), after, "{n:?} in game mode 3: {mode}");
    }
}

#[test]
fn leaving_the_mode_empties_the_followed_events_and_syncs_at_once() {
    use ssx_ridernet_proto::liveevents::{UnsubscribeBrackets, UnsubscribeEventInfo};
    for joined in [false, true] {
        let mut w = World::new();
        let mut m = LiveEvents::default();
        let (followed, ride) = (EventId::new(41).expect("id"), EventId::new(42).expect("id"));
        m.cache.active = vec![followed];
        m.cache.current = Some(ride);
        if joined {
            m.cache.joined = vec![ride];
        }
        w.frames(&mut m, 1);
        assert_eq!(m.cache.info_subscribed, [followed], "the sync's pass");
        let sent = w.online.sent().len();
        w.with(|p| m.cache.leave(p.online, p.notifications));
        assert!(m.cache.active.is_empty() && m.cache.current.is_none());
        w.frames(&mut m, 1);
        let paths: Vec<&str> = w.online.sent()[sent..].iter().map(|s| s.path).collect();
        let mut want = vec![path::<UnsubscribeBrackets>(), path::<UnsubscribeEventInfo>()];
        if joined {
            want.remove(0);
        }
        assert_eq!(paths, want, "joined: {joined}");
        assert!(m.cache.info_subscribed.is_empty());
    }
}

#[test]
fn a_create_keeps_its_limits_and_charges_the_record_fee() {
    use super::super::create::Definition;
    use ssx_ridernet_proto::liveevents::{CreateEvent, CreateEventResponse};
    let def = Definition {
        entry_fee: 2000,
        duration_ms: 3_600_000,
        track: DropKey(80),
        kind: 1,
        max_gear_level: 0,
        network: Network::Everyone,
        hide_leaderboard: false,
        show_leader_ghost: true,
        winner_takes_all: false,
        disallow_wingsuit: false,
        disallow_rewind: false,
    };
    let mut w = World::new();
    let mut m = LiveEvents::default();
    let mut own = entry(&record(41, 80, ScoreId::Views, 0, 0, 9000));
    own.name = "me".into();
    m.cache.entries.push(own);
    w.with(|p| m.create(p, &def));
    assert_eq!(m.messages, [Message::CreateResult(3)], "an own event on the drop");
    m.messages.clear();
    let mut answer = record(42, 81, ScoreId::Views, 0, 2000, 9000);
    answer.name = "me".into();
    let response = CreateEventResponse { event: answer, joined: true };
    w.online.answer::<CreateEvent>(&response, 0).expect("scripted");
    m.select(entry(&record(12, 70, ScoreId::Views, 0, 300, 9000)));
    w.with(|p| m.create(p, &Definition { track: DropKey(81), ..def }));
    assert_eq!(m.create_state, 1);
    w.frames(&mut m, 1);
    assert!(m.messages.contains(&Message::CreateResult(0)));
    assert_eq!(w.profile.credits(), 4200, "the manager's record's EFEE (+0x254), not the created event's");
    let created = m.cache.get(EventId::new(42).expect("id")).expect("inserted");
    assert!(created.joined && created.unk_sprt == 0);
    assert!(w.online.sent().iter().any(|s| s.path == path::<PostToWall>()));
    let mut third = entry(&record(43, 82, ScoreId::Views, 0, 0, 9000));
    third.name = "me".into();
    m.cache.entries.push(third);
    m.messages.clear();
    w.with(|p| m.create(p, &Definition { track: DropKey(83), ..def }));
    assert_eq!(m.messages, [Message::CreateResult(2)], "three own events");
}

#[test]
fn a_wall_answer_keeps_its_id_and_deletes_the_replaced_post() {
    use ssx_ridernet_proto::activityfeed::DeleteWallPosts;
    let mut w = World::new();
    let mut m = LiveEvents::default();
    let d = record(12, 70, ScoreId::Views, 0, 0, 9000);
    let mut cached = entry(&d);
    cached.post = 77;
    m.cache.entries.push(cached.clone());
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.record = Some(cached);
    m.state_changed(6, 3);
    w.online.answer::<PostResult>(&competing(Some(900), Some(0), true), 0).expect("scripted");
    w.online.answer::<PostToWall>(&PostAnswer { post: PostId::new(78).expect("id") }, 0).expect("scripted");
    w.online.answer::<DeleteWallPosts>(&Empty {}, 2).expect("scripted");
    w.with(|p| m.finished(p, &run(0, 900), 3, RideEnd::default(), XpBounds::default()));
    w.frames(&mut m, 3);
    let deleted: Vec<_> = (0..w.online.sent().len())
        .filter_map(|i| w.online.sent_request::<DeleteWallPosts>(i))
        .map(|r| r.expect("reads").post.get())
        .collect();
    assert_eq!(deleted, [77], "the post 78 replaced, by the wall's delete");
    assert_eq!(m.cache.get(EventId::new(12).expect("id")).map(|e| e.post), Some(78));
    assert!(w.wall.in_flight(), "the delete held by the wall, not dropped");
    let flying = w.online.in_flight();
    for _ in 0..3 {
        w.wall.poll(&mut w.online);
    }
    assert!(!w.wall.in_flight(), "polled to its end, its answer unread (0x82452F18: no completion)");
    assert_eq!(w.online.in_flight() + 1, flying, "its transport handle ended with it");
}

#[test]
fn a_replaced_post_s_delete_goes_with_the_wall_s_cancel_and_an_error_answer_deletes_too() {
    use ssx_ridernet_proto::activityfeed::DeleteWallPosts;
    let mut w = World::new();
    let mut m = LiveEvents::default();
    let d = record(12, 70, ScoreId::Views, 0, 0, 9000);
    let mut cached = entry(&d);
    cached.post = 77;
    m.cache.entries.push(cached.clone());
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.record = Some(cached);
    m.state_changed(6, 3);
    w.online.answer::<PostResult>(&competing(Some(900), Some(0), true), 0).expect("scripted");
    w.online.fail(path::<PostToWall>(), OnlineError::Offline, 0);
    w.with(|p| m.finished(p, &run(0, 900), 3, RideEnd::default(), XpBounds::default()));
    w.frames(&mut m, 3);
    assert!(w.online.sent().iter().any(|s| s.path == path::<DeleteWallPosts>()));
    assert_eq!(m.cache.get(EventId::new(12).expect("id")).map(|e| e.post), Some(77));
    w.wall.poll(&mut w.online);
    assert!(w.wall.in_flight(), "the delete pending");
    let flying = w.online.in_flight();
    w.wall.cancel(&mut w.online);
    assert!(!w.wall.in_flight(), "cancelled with the wall's");
    assert_eq!(w.online.in_flight() + 1, flying, "its transport handle cancelled");
}

#[test]
fn the_cache_takes_no_event_beyond_its_limit() {
    use super::super::cache::MAX_ENTRIES;
    let mut w = World::new();
    let mut m = LiveEvents::default();
    for i in 0..MAX_ENTRIES as u32 {
        m.cache.entries.push(entry(&record(1000 + i, 70, ScoreId::Time, 0, 0, 9000)));
    }
    m.cache.want([DropKey(70), DropKey(71)]);
    let events = vec![record(5, 71, ScoreId::Time, 0, 0, 9000), record(1000, 70, ScoreId::Views, 0, 0, 9000)];
    w.online.answer::<QueryPublicEvents>(&PublicEvents { events }, 0).expect("scripted");
    w.frames(&mut m, 2);
    assert!(m.cache.get(EventId::new(5).expect("id")).is_none(), "no room");
    assert!(m.cache.tracks.contains(&71), "its drop still wants one");
    assert!(m.cache.get(EventId::new(1000).expect("id")).is_some_and(|e| e.score == ScoreId::Views), "a held one");
    assert_eq!(m.cache.entries.len(), MAX_ENTRIES);
    assert!(m.cache.notes.iter().any(|n| n.contains("not cached")));
    w.with(|p| m.cache.query_event(p.online, EventId::new(6).expect("id"), DropKey(70), 9000, 0));
    assert!(!w.online.sent().iter().any(|s| s.path == path::<QueryEvent>()), "not asked");
}

#[test]
fn an_expired_event_writes_the_end_message_or_the_finished_flag() {
    let mut w = World::new();
    w.loc.add_port_string("TXT_GLOBAL_EVENT_END_MESSAGE", "%1s|%2s|%3s").expect("a test string");
    w.loc.add_port_string("TXT_NM_DRP_T", "Drop T").expect("a test string");
    w.drops.titles.insert(0x20, "TXT_NM_DRP_T".into());
    let mut m = LiveEvents::default();
    let expired = |event: u32, pool: i64, players: u32| Message::Expired {
        track: DropKey(0x20),
        event: EventId::new(event).expect("an id"),
        pool,
        players,
    };
    m.messages = vec![expired(21, 5000, 3)];
    w.with(|p| m.event_expired(p));
    let pot = w.loc.currency(5000, true);
    assert_eq!(w.values.str(ui::ENDED_MESSAGE), format!("{pot}|Drop T|3"));
    assert!(!w.values.bool(ui::IS_EVENT_FINISHED));

    let mut v = UiValues::new();
    std::mem::swap(&mut w.values, &mut v);
    for message in [expired(21, 0, 3), expired(21, 5000, 0)] {
        m.messages = vec![message];
        w.with(|p| m.event_expired(p));
    }
    w.mode = false;
    m.messages = vec![expired(21, 5000, 3)];
    w.with(|p| m.event_expired(p));
    assert!(!w.values.written(ui::ENDED_MESSAGE), "no pot, no players or another game mode: nothing");

    w.mode = true;
    m.in_event_level = true;
    m.record = Some(entry(&record(21, 0x20, ScoreId::Time, 0, 0, 9000)));
    m.messages = vec![expired(22, 5000, 3)];
    w.with(|p| m.event_expired(p));
    assert!(!w.values.written(ui::IS_EVENT_FINISHED), "another event");
    m.messages = vec![expired(21, 5000, 3)];
    w.with(|p| m.event_expired(p));
    assert!(w.values.bool(ui::IS_EVENT_FINISHED));
    assert!(!w.values.written(ui::ENDED_MESSAGE), "the end during the ride writes no message");
}

fn own_drop(w: &World, m: &mut LiveEvents, key: u32) {
    if let Some(r) = m.record.as_mut() {
        r.drop = super::super::drops::UiDrops::lookup(&w.drops, key);
    }
}

#[test]
fn the_ride_s_end_returns_the_xp_and_writes_the_record_s_code() {
    for (points, code) in [(900, 0), (500, 2)] {
        let mut w = World::new();
        let mut m = LiveEvents::default();
        charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
        own_drop(&w, &mut m, 70);
        m.state_changed(6, 3);
        m.ready = true;
        w.online.answer::<PostResult>(&competing(Some(900), Some(0), true), 0).expect("scripted");
        let xp = w.with(|p| m.finished(p, &run(0, points), 3, RideEnd::default(), XpBounds::default()));
        assert_eq!(xp, Some(320), "{points}");
        assert!(m.messages.contains(&Message::PlayerStateValue { index: 0x55, value: code }), "{points}");
        assert!(!m.ready);
        let line = m.notes.iter().find(|n| n.starts_with("GAME.SESS.REND")).expect("the record handed on");
        assert!(line.contains(&format!("scor={points}")) && line.contains("cmon=4500"), "{line}");
        m.ended = true;
        assert_eq!(w.with(|p| m.finished(p, &run(0, points), 3, RideEnd::default(), XpBounds::default())), None);
    }
}

#[test]
fn a_survive_drop_or_an_unknown_one_writes_no_record_code() {
    let half = RideEnd { progress: 0.5, racer_loops: 0 };
    let mut w = World::new();
    w.drops.events.iter_mut().filter(|e| e.key == 70).for_each(|e| e.event_type = 4);
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    own_drop(&w, &mut m, 70);
    let xp = w.with(|p| m.finished(p, &run(0, 900), 4, half, XpBounds::default()));
    assert_eq!(xp, Some(160));
    assert!(!m.messages.iter().any(|x| matches!(x, Message::PlayerStateValue { index: 0x55, .. })));

    let mut w = World::new();
    let mut m = LiveEvents::default();
    let mut e = entry(&record(13, 0xBAD, ScoreId::Views, 0, 0, 5000));
    e.players = 4;
    m.record = Some(e);
    let xp = w.with(|p| m.finished(p, &run(0, 900), 0, half, XpBounds::default()));
    assert_eq!(xp, Some(50));
    assert!(!m.messages.iter().any(|x| matches!(x, Message::PlayerStateValue { index: 0x55, .. })));
    assert!(m.notes.iter().any(|n| n.contains("has no collection")));
}

#[test]
fn an_ended_ride_gets_xp_only_in_a_survive_event() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.ready = true;
    let mut failed = run(0, 900);
    failed.failed = true;
    assert_eq!(w.with(|p| m.ended(p, &failed, RideEnd::default(), XpBounds::default())), None);
    assert!(m.ended && m.ready, "+0x3F8 untouched");
    assert!(w.values.bool(ui::POST_COMPLETED) && w.values.bool(ui::POST_SUCCESSFUL));
    assert_eq!(w.values.int(ui::CURRENT_SCORE), -1, "a failed run's score is none outside survive");
    assert!(!w.online.sent().iter().any(|s| s.path == path::<PostResult>()));

    let mut m = LiveEvents::default();
    let mut e = entry(&record(14, 70, ScoreId::Descended, 0, 0, 5000));
    (e.players, e.bracket, e.best) = (4, 0, 9_000);
    e.drop = super::super::drops::UiDrops::lookup(&w.drops, 70);
    m.record = Some(e);
    m.ready = true;
    let mut survive = run(0, 0);
    (survive.descent_mm, survive.failed) = (4_000, true);
    let xp = w.with(|p| m.ended(p, &survive, RideEnd { progress: 0.25, racer_loops: 1 }, XpBounds::default()));
    assert_eq!(xp, Some(400), "the Explore drop's type 2: unscaled");
    assert!(!m.ready);
    assert_eq!(w.values.int(ui::CURRENT_SCORE), 4_000);
    assert!(!w.online.sent().iter().any(|s| s.path == path::<PostResult>()), "4000 does not beat 9000");
}

#[test]
fn a_join_adds_the_shown_drop_s_global_event_stat() {
    let mut w = World::new();
    w.drops.events.iter_mut().for_each(|e| e.peak_ref = 0x00C0_FFEE);
    let mut m = LiveEvents::default();
    m.select(entry(&record(11, 70, ScoreId::Views, 0, 0, 5000)));
    m.selected = super::super::drops::UiDrops::lookup(&w.drops, 70);
    w.online.answer::<JoinEvent>(&Empty {}, 0).expect("scripted");
    w.with(|p| m.join(p));
    w.frames(&mut m, 1);
    let key = ssx_formats::attrib::fnv1(format!("GlobalEvent{}", 0x00C0_FFEE).as_bytes());
    assert_eq!(w.profile.stats.records.get(&key).map(|r| (r.value, r.scope)), Some((1, 2)));

    let mut w = World::new();
    let mut m = LiveEvents::default();
    m.select(entry(&record(11, 70, ScoreId::Views, 0, 0, 5000)));
    w.online.answer::<JoinEvent>(&Empty {}, 0).expect("scripted");
    w.with(|p| m.join(p));
    w.frames(&mut m, 1);
    assert!(m.notes.iter().any(|n| n.contains("no drop shown at +8")));
    assert!(!w.profile.stats.records.contains_key(&ssx_formats::attrib::fnv1(b"GlobalEvent0")));
}

#[test]
fn a_repost_posts_or_uploads_again_by_the_drops_event_type() {
    let mut w = World::new();
    let mut m = LiveEvents::default();
    charged_start(&mut w, &mut m, 0, competing(Some(600), Some(1), true));
    m.state_changed(6, 3);
    w.with(|p| m.finished(p, &run(0, 900), 0, RideEnd::default(), XpBounds::default()));
    w.with(|p| m.ghost_uploaded(p, 2, None));
    assert!(!w.online.sent().iter().any(|s| s.path == path::<PostResult>()));
    w.drops.events.iter_mut().filter(|e| e.key == 71).for_each(|e| e.event_type = 4);
    w.online.answer::<PostResult>(&competing(Some(900), Some(0), true), 0).expect("scripted");
    w.with(|p| m.repost(p, 71));
    let at = w.online.sent().iter().position(|s| s.path == path::<PostResult>()).expect("posted again");
    let req = w.online.sent_request::<PostResult>(at).expect("a post").expect("read");
    assert_eq!((req.score, req.ghost), (900, -1));
    m.messages.clear();
    w.with(|p| m.repost(p, 70));
    assert!(m.messages.iter().any(|x| matches!(x, Message::UploadGhost { score: 900, .. })));
    assert!(m.awaits_ghost_recording());
    m.messages.clear();
    let sent = w.online.sent().len();
    w.with(|p| m.repost(p, 0xBAD));
    assert!(m.messages.is_empty() && w.online.sent().len() == sent);
    assert!(m.notes.iter().any(|n| n.contains("no repost")));
    let mut m2 = LiveEvents::default();
    charged_start(&mut w, &mut m2, 0, competing(Some(600), Some(1), true));
    w.values.set_int(ui::POST_RESULT, 0);
    w.with(|p| m2.repost(p, 70));
    assert_eq!(w.values.int(ui::POST_RESULT), 2, "0x82428690(2)");
}

#[test]
fn the_requests_with_no_completion_are_taken_unread_when_they_end() {
    use ssx_ridernet_proto::liveevents::{
        EndCompeting, SubscribeBrackets, SubscribeEventInfo, UnsubscribeBrackets, UnsubscribeEventInfo,
    };
    let mut w = World::new();
    let mut m = LiveEvents::default();
    let (followed, ride) = (EventId::new(41).expect("id"), EventId::new(42).expect("id"));
    w.online.answer::<SubscribeEventInfo>(&Empty {}, 1).expect("scripted");
    w.online.answer::<SubscribeBrackets>(&Empty {}, 0).expect("scripted");
    w.online.fail(path::<UnsubscribeBrackets>(), refusal(LiveEventsError::InvalidEventId), 0);
    w.online.fail(path::<UnsubscribeEventInfo>(), OnlineError::TimedOut, 2);
    m.cache.active = vec![followed];
    w.frames(&mut m, 1);
    w.with(|p| m.cache.follow(p.online, p.notifications, Some(ride)));
    assert_eq!(m.cache.no_completion.in_flight(), 2, "the info's and the brackets' subscriptions");
    w.frames(&mut m, 1);
    assert_eq!(m.cache.no_completion.in_flight(), 1, "the brackets' answer taken; the info's comes a poll later");
    w.frames(&mut m, 1);
    assert_eq!(m.cache.no_completion.in_flight(), 0, "both answers taken, unread");
    w.with(|p| m.cache.leave(p.online, p.notifications));
    w.frames(&mut m, 1);
    assert_eq!(m.cache.no_completion.in_flight(), 1, "the refusal taken; the unsubscribe of the info still pending");
    w.frames(&mut m, 3);
    assert_eq!(m.cache.no_completion.in_flight(), 0, "its failure taken");
    assert_eq!(w.online.in_flight(), 0, "nothing left in flight");
    assert_eq!(w.online.unused_scripts(), 0, "every scripted end came to a request");

    let mut w = World::new();
    let mut m = LiveEvents::default();
    m.select(entry(&record(12, 70, ScoreId::Views, 0, 0, 5000)));
    w.online.answer::<SubscribeBrackets>(&Empty {}, 0).expect("scripted");
    w.with(|p| m.start_ride(p));
    assert_eq!(m.cache.no_completion.in_flight(), 1, "the ride's subscription");
    w.frames(&mut m, 1);
    assert_eq!(m.cache.no_completion.in_flight(), 0, "its answer taken, unread");
    w.online.answer::<UnsubscribeBrackets>(&Empty {}, 1).expect("scripted");
    w.online.answer::<EndCompeting>(&Empty {}, 1).expect("scripted");
    w.with(|p| m.cleanup(p));
    assert_eq!(m.cache.no_completion.in_flight(), 2, "the cleanup's two requests");
    w.frames(&mut m, 1);
    assert_eq!(m.cache.no_completion.in_flight(), 2, "both pending a poll more");
    w.frames(&mut m, 1);
    assert_eq!(m.cache.no_completion.in_flight(), 0, "their answers taken, unread");
    assert_eq!(w.online.unused_scripts(), 0, "every scripted end came to a request");
}
