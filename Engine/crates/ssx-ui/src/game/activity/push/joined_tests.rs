use ssx_ridernet_proto::activityfeed::{DeleteWallPosts, WallContent, WallPost};
use ssx_ridernet_proto::liveevents::{EventId, QueryEvent, SubscribeBrackets};
use ssx_ridernet_proto::notifications::Notification;
use ssx_ridernet_proto::wall::{
    EquipmentStat, EquipmentUpdate, FeInfo, GenericDrop, LiveEventJoined, LiveEventStartedCompeting, NameInfo,
};
use ssx_ridernet_proto::{DropKey, Endpoint, EntityId};

use super::Parts;
use super::tests::{DROP, FRIEND, ME, World, post};
use crate::game::activity::equipment::MAX_UPDATES;
use crate::game::activity::wall::{List, Payload};
use crate::game::fe::notify::{Data, Record};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::liveevents::brackets::NONE;
use crate::game::liveevents::cache::Entry;

fn event() -> EventId {
    EventId::new(7).expect("an event")
}

fn id(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn joined(drop: u32, score: Option<u32>, sprt: u32) -> WallContent {
    WallContent::LiveEventJoined(LiveEventJoined {
        drop: DropKey(drop),
        event: event(),
        unk_bscr: score,
        unk_expr: 90_000,
        unk_efee: 300,
        unk_sprt: sprt,
    })
}

fn world() -> World {
    let mut w = World::new();
    w.friends.own = Some(id(ME));
    w
}

fn paths(w: &World) -> Vec<&'static str> {
    w.online.sent().iter().map(|s| s.path).collect()
}

fn cached(w: &mut World, best: u32, post: u32, friends: &[(u64, u32)]) {
    let mut e = Entry::new(event());
    e.track = DropKey(DROP);
    e.ends_at = 60_000;
    e.best = best;
    e.post = post;
    e.friends.extend(friends.iter().map(|&(f, s)| (id(f), s)));
    w.events.entries.push(e);
}

fn built(w: &mut World, p: &WallPost) -> Option<Record> {
    let WallContent::LiveEventJoined(data) = &p.content else { return None };
    let mut parts = Parts {
        values: &mut w.values,
        counters: &mut w.counters,
        profile: &mut w.profile,
        pass: false,
        queue: &mut w.queue,
        wall: &mut w.wall,
        loc: &mut w.loc,
        career: &w.career,
        friends: &mut w.friends,
        online: &mut w.online,
        boards: &mut w.boards,
        events: &mut w.events,
        store_now_ms: w.store_now_ms,
        now: w.now,
        pass_threshold: w.threshold,
    };
    super::joined_record(&mut parts, p, data)
}

#[test]
fn a_friend_s_join_is_type_9_in_the_feed_list_and_writes_the_cache() {
    let mut w = world();
    let r = built(&mut w, &post(FRIEND, Some("Alice_W"), 21, joined(DROP, Some(4_000), 2))).expect("built");
    assert_eq!((r.head.kind, r.head.title.as_str(), r.head.message.as_str(), r.head.icon.as_str()), (9, "", "", ""));
    assert_eq!(r.data, Data::Joined { event: event(), unk_sprt: 2 });
    assert_eq!((r.sender, r.post, r.time), (FRIEND, 21, 1_021));
    let mut w = world();
    assert!(w.push(post(FRIEND, Some("Alice_W"), 21, joined(DROP, Some(4_000), 2)), false).is_empty());
    assert_eq!(w.queue.queued().iter().map(|r| (r.head.kind, r.post)).collect::<Vec<_>>(), [(9, 21)]);
    assert_eq!(w.wall.items(List::Feed)[0].payload, Payload::LiveEventJoined { event: event(), unk_sprt: 2 });
    assert_eq!((w.wall.items(List::Feed)[0].sender, w.wall.items(List::Feed)[0].post.get()), (FRIEND, 21));
    let e = w.events.get(event()).expect("made by 0x82416C98");
    assert_eq!((e.friends.get(&id(FRIEND)).copied(), e.friends_competing, e.unk_sprt), (Some(4_000), 1, 3));
    assert_eq!((e.ends_at, e.entry_fee), (90_000, 300));
    assert_eq!(paths(&w), [QueryEvent::PATH]);
    let mut w = world();
    w.push(post(FRIEND, None, 22, joined(0x99, Some(4_000), 2)), false);
    assert!(w.queue.queued().is_empty() && w.wall.items(List::Feed).is_empty() && w.events.entries.is_empty());
    assert!(w.online.sent().is_empty());
}

#[test]
fn a_kept_friend_is_taken_only_for_a_better_score() {
    let mut w = world();
    cached(&mut w, NONE, NONE, &[(FRIEND, 5_000)]);
    for (mgid, score) in [(31, 6_000), (32, 5_000), (33, NONE)] {
        w.push(post(FRIEND, None, mgid, joined(DROP, (score != NONE).then_some(score), 0)), false);
    }
    assert!(w.wall.items(List::Feed).is_empty(), "a race: higher, equal and none are no improvement");
    assert_eq!(w.events.get(event()).and_then(|e| e.friends.get(&id(FRIEND)).copied()), Some(5_000));
    assert!(w.push(post(FRIEND, None, 34, joined(DROP, Some(4_999), 0)), false).is_empty());
    assert_eq!(w.wall.items(List::Feed).len(), 1);
    assert_eq!(w.queue.queued().len(), 1);
    assert_eq!(w.events.get(event()).and_then(|e| e.friends.get(&id(FRIEND)).copied()), Some(4_999));
    assert!(w.online.sent().is_empty(), "a cached entry: no ask, no delete");
}

#[test]
fn the_player_s_own_join_against_its_best() {
    let mut w = world();
    cached(&mut w, 5_000, 0x44, &[]);
    assert!(w.push(post(ME, None, 41, joined(DROP, Some(5_001), 1)), false).is_empty());
    assert!(w.wall.items(List::Feed).is_empty());
    assert_eq!(paths(&w), [DeleteWallPosts::PATH]);
    assert!(w.push(post(ME, None, 42, joined(DROP, Some(5_000), 1)), false).is_empty());
    assert_eq!(paths(&w), [DeleteWallPosts::PATH, DeleteWallPosts::PATH, SubscribeBrackets::PATH]);
    let e = w.events.get(event()).expect("cached");
    assert_eq!((e.best, e.post, e.joined, e.unk_sprt), (5_000, 42, true, 1));
    assert_eq!(w.queue.queued().len(), 1);
    assert_eq!(w.wall.items(List::Feed).iter().map(|i| i.post.get()).collect::<Vec<_>>(), [42]);
    assert_eq!(w.events.joined, [event()]);
}

#[test]
fn no_time_left_deletes_the_post_and_takes_nothing() {
    let mut w = world();
    cached(&mut w, NONE, NONE, &[]);
    w.events.entries[0].ends_at = 50_000;
    w.push(post(FRIEND, None, 51, joined(DROP, Some(10), 0)), false);
    assert!(w.queue.queued().is_empty() && w.wall.items(List::Feed).is_empty());
    assert_eq!(paths(&w), [DeleteWallPosts::PATH]);
    assert!(w.events.get(event()).is_some_and(|e| e.friends.is_empty() && e.friends_competing == 0));
}

#[test]
fn a_start_notice_counts_and_lists_nothing() {
    let mut w = world();
    let notice =
        |chid| WallContent::LiveEventStartedCompeting(LiveEventStartedCompeting { event: event(), character: chid });
    let notes = w.push(post(FRIEND, None, 61, notice(0x33)), false);
    assert_eq!(notes, ["ServerActivity 0x404: event 7 is not cached"]);
    cached(&mut w, NONE, NONE, &[]);
    for (mgid, chid) in [(62, 0x33), (63, 0x33), (64, 0x10)] {
        assert!(w.push(post(FRIEND, None, mgid, notice(chid)), false).is_empty());
    }
    let counts: Vec<_> = w.events.entries[0].character_counts.iter().map(|(&k, &n)| (k, n)).collect();
    assert_eq!(counts, [(0x10, 1), (0x33, 2)]);
    assert!(w.queue.queued().is_empty() && w.wall.items(List::Feed).is_empty());
}

fn update(ewid: Option<u32>, etim: u32) -> EquipmentUpdate {
    EquipmentUpdate {
        unk_ewid: ewid,
        unk_type: 2,
        unk_grtp: 3,
        unk_stat: vec![EquipmentStat { unk_type: 11, unk_valu: 40 }, EquipmentStat { unk_type: 12, unk_valu: 7 }],
        unk_name: NameInfo { unk_name: 1, unk_desc: -2, unk_stat: 3, unk_equp: 4 },
        unk_fein: FeInfo { unk_cost: 1_500, unk_lvl: 6, unk_rare: 3 },
        unk_lock: 9,
        unk_dky1: 0x10,
        unk_dky2: 0x11,
        unk_etim: etim,
    }
}

#[test]
fn a_pushed_equipment_update_is_kept_in_the_list_of_25() {
    let mut w = world();
    w.store_now_ms = 2_000;
    w.push(post(ME, None, 71, WallContent::EquipmentUpdate(update(Some(0x77), 50_005))), false);
    assert!(w.queue.queued().is_empty() && w.wall.items(List::Feed).is_empty(), "it returns 0");
    let slot = w.wall.equipment_updates.first().cloned().expect("kept, the player's own too");
    assert_eq!(slot.sender, id(ME));
    let g = slot.grant;
    assert_eq!((g.kind, g.slot, g.level, g.rarity, g.cost, g.charlock), (2, 3, 6, 3, 1_500, 9));
    assert_eq!((g.descriptions, g.name_format, g.wall_id), ([0x10, 0x11], [1, -2, 3, 4], 0x77));
    assert_eq!(g.stats, [(11, 40), (12, 7), (-1, 0), (-1, 0), (-1, 0), (-1, 0)]);
    assert_eq!((g.duration_ms, g.expires_ms, g.special, g.mystery, g.id), (5_000, 7_000, false, false, u32::MAX));
    w.push(post(FRIEND, None, 72, WallContent::EquipmentUpdate(update(Some(0x78), 50_000))), false);
    w.push(post(FRIEND, None, 73, WallContent::EquipmentUpdate(update(None, 0))), false);
    assert_eq!(w.wall.equipment_updates.len(), 1);
    for mgid in 74..110 {
        w.push(post(FRIEND, None, mgid, WallContent::EquipmentUpdate(update(Some(mgid), 0))), false);
    }
    assert_eq!(w.wall.equipment_updates.len(), MAX_UPDATES);
    assert_eq!(w.wall.equipment_updates.last().map(|s| (s.grant.wall_id, s.grant.duration_ms)), Some((97, 10)));
}

fn receiving(w: &mut World) -> FrontEnd {
    cached(w, NONE, NONE, &[]);
    let mut fe = FrontEnd::without_data(w.career.clone());
    fe.friends = std::mem::take(&mut w.friends);
    let completed = ssx_assets::career::profile::DropState::Completed;
    fe.profile.drop_states.insert(crate::game::fe::menu::GROUND_TUTORIAL, completed);
    w.values.set_bool(0xA3, true);
    w.values.set_int(crate::game::values::id::FLOW_RECEIVE_NOTIFICATIONS, 1);
    (fe.notifications.request, fe.notifications.live) = (2, true);
    fe
}

fn push_to(w: &mut World, fe: &mut FrontEnd, p: WallPost) -> Vec<String> {
    assert!(w.lane.dispatch(Notification::ServerActivity(p)));
    w.functor.take(&mut Parts {
        values: &mut w.values,
        counters: &mut fe.counters,
        profile: &mut fe.profile,
        pass: false,
        queue: &mut fe.notifications,
        wall: &mut fe.feed,
        loc: &mut w.loc,
        career: &fe.career,
        friends: &mut fe.friends,
        online: &mut w.online,
        boards: &mut fe.boards,
        events: &mut w.events,
        store_now_ms: 0,
        now: w.now,
        pass_threshold: w.threshold,
    })
}

fn kinds(fe: &FrontEnd) -> Vec<u32> {
    fe.notifications.queued().iter().map(|r| r.head.kind).collect()
}

fn join_24(w: &mut World, fe: &mut FrontEnd, sender: impl Fn(u32) -> u64) {
    for i in 0..24 {
        let notes = push_to(w, fe, post(sender(i), None, 100 + i, joined(DROP, Some(90_000 - i), 1)));
        assert!(notes.is_empty(), "join {i}: {notes:?}");
    }
    assert_eq!(kinds(fe), [9; 24]);
    assert_eq!(fe.feed.items(List::Feed).len(), 24, "every join's feed item");
}

fn shown(w: &mut World, fe: &mut FrontEnd, n: usize) -> Vec<Record> {
    use crate::game::fe::notify;
    let mut shown = Vec::new();
    for _ in 0..n {
        fe.notifications.current = None;
        let (mut nav, mut rn) = (Vec::new(), crate::game::ridernet::NoRiderNet::default());
        let geo = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut w.values,
            loc: &mut w.loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut rn,
            live_events: (&mut w.events, w.now),
            geocache: &geo,
        };
        notify::update(fe, &mut env);
        shown.extend(fe.notifications.current.clone());
    }
    shown
}

#[test]
fn twenty_four_joins_without_a_generated_drop_jam_the_queue() {
    use crate::game::fe::notify::{self, KIND_BADGE, Notification as Head};
    let mut w = world();
    let mut fe = receiving(&mut w);
    join_24(&mut w, &mut fe, |_| FRIEND);
    let e = w.events.get(event()).expect("cached");
    assert_eq!((e.friends.get(&id(FRIEND)).copied(), e.friends_competing, e.unk_sprt), (Some(90_000 - 23), 1, 2));
    let like = WallContent::LikeIt(GenericDrop { drop: DropKey(DROP), mode: 0 });
    assert!(push_to(&mut w, &mut fe, post(FRIEND, None, 500, like)).is_empty());
    notify::add(&mut fe, Record::keyed(Head { kind: KIND_BADGE, title: "badge".into(), ..Head::default() }, u32::MAX));
    assert_eq!(kinds(&fe), [9; 24], "the favourite and the badge cut");
    assert!(shown(&mut w, &mut fe, 3).is_empty());
    assert_eq!(kinds(&fe), [9; 24]);
}

#[test]
fn twenty_four_friends_joins_are_shown_with_the_generated_drop() {
    use crate::game::liveevents::drops::DropHandle;
    let mut w = world();
    let mut fe = receiving(&mut w);
    join_24(&mut w, &mut fe, |i| FRIEND + u64::from(i));
    let e = w.events.entries.iter_mut().find(|e| e.event == event()).expect("cached");
    assert_eq!((e.friends.len(), e.friends_competing), (10, 24));
    e.drop = DropHandle { collection: 0xB0B0_0001, run_time: true, word: 0x77 };
    w.loc.add_port_string("TXT_FRIEND_JOINED_LIVE_EVENT_BODY", "%1s joined %2s").expect("a test string");
    let records = shown(&mut w, &mut fe, 25);
    assert_eq!(records.len(), 24);
    assert!(fe.notifications.queued().is_empty());
    let texts = |r: &Record| (r.head.kind, r.head.title.clone(), r.head.message.clone(), r.head.icon.clone());
    let subject = "TXT_FRIEND_JOINED_LIVE_EVENT_SUBJECT".to_string();
    let alice = (9, subject.clone(), "alice joined Test Peak".into(), "img://gamerpic://1_alice_1.dds".into());
    assert_eq!((records[0].sender, texts(&records[0])), (FRIEND, alice), "a friend of the name map");
    let unknown = (9, subject, " joined Test Peak".into(), crate::game::fe::notify::GENERIC_ICON.into());
    assert_eq!((records[1].sender, texts(&records[1])), (FRIEND + 1, unknown), "a sender the map lacks");
    assert!(!fe.log.iter().any(|l| l.contains("not selectable")), "{:#?}", fe.log);
}
