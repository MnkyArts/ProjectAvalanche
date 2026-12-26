use ssx_assets::career::profile::EventRule;
use ssx_assets::career::random::Source;
use ssx_assets::career::{DropType, Profile};
use ssx_physics::event::Course;
use ssx_physics::session::tombstones::{KIND_ONLINE, Mark, Tombstones};
use ssx_ridernet_proto::geocache::{
    DeleteGeoCache, DropTagsRequest, FriendsGeoCacheList, GeoCacheData, GeoCacheId, GeoCacheIds, GeoCacheList,
    GeoCacheType, GeoCacheUpdates, GetFriendsGeoCacheData, GetGeoCacheData, GetGeoCacheUpdates, GetUserGeoCacheData,
    SetGeoCacheData, UserTagsRequest,
};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{Empty, Endpoint};

use super::tests::{connected, record};
use super::tombstones::{Class, classify, event_class};
use super::*;

const COURSE: Option<Course> = Some(Course { start_y: 1_000.5, end_y: 100.25 });

fn parts<'a>(online: &'a mut Scripted, profile: &'a mut Profile, values: &'a mut UiValues, on: bool) -> Parts<'a> {
    Parts { online, values, profile, connected: on }
}

fn id(v: u64) -> GeoCacheId {
    GeoCacheId::new(v).expect("id")
}

fn rule(drop_type: DropType, event_type: i64) -> EventRule {
    EventRule {
        key: 70,
        name: "exp_test".into(),
        drop_type,
        event_type,
        reward: 0,
        places: None,
        goal: None,
        cost: 0,
        peak: 0,
        range: 0,
        ghost_drop: false,
        deadly_descent: false,
        rivals: Vec::new(),
    }
}

fn tomb(id: u64, owner: u64, distance: u32, at: [f32; 3]) -> GeoCacheData {
    let mut r = record(id, owner, 0, 0, at);
    r.group.kind = GeoCacheType::Tombstone;
    (r.group.option_2, r.group.equipment) = (distance, None);
    r
}

fn list(records: Vec<GeoCacheData>) -> GeoCacheList {
    GeoCacheList { records }
}

fn on_drop(online: &mut Scripted, profile: &mut Profile, values: &mut UiValues) -> (GeoCache, Tombstones) {
    let mut g = connected(online, profile, values);
    for _ in 0..2 {
        online.answer::<GetGeoCacheData>(&list(Vec::new()), 0).expect("scripted");
    }
    g.drop_load(&mut parts(online, profile, values, true), 7, 70, Vec::new(), Box::new(Source::seeded(Some(1))));
    g.drop_record(Some(&rule(DropType::Explore, 4)), None);
    g.frame(&mut parts(online, profile, values, true), 1.0 / 30.0);
    assert!(!g.drop_asked() && g.last_drop == Some(70));
    let start = g.tombstones_start().expect("a drop");
    assert_eq!((start.held.len(), start.entities), (0, g.cap));
    (g, Tombstones::online(None, None, start.held, start.entities))
}

#[test]
fn only_explore_survive_and_freeride_drops_take_tombstones() {
    let classes: Vec<u32> = (-1..=9).map(event_class).collect();
    assert_eq!(classes, [3, 1, 1, 1, 2, 2, 0, 0, 0, 2, 3]);
    let pass = Some(Class { option_1: 0, exclude_self: true });
    for t in [3, 4, 8] {
        assert_eq!(classify(Some(&rule(DropType::Explore, t)), None), pass, "type {t}");
    }
    for t in [-1, 0, 1, 2, 5, 6, 7, 9] {
        assert_eq!(classify(Some(&rule(DropType::Explore, t)), None), None, "type {t}");
    }
    for d in [DropType::Campaign, DropType::Type2, DropType::Custom, DropType::None] {
        assert_eq!(classify(Some(&rule(d, 4)), None), None, "{d:?}");
    }
    assert_eq!(classify(None, None), None);
}

#[test]
fn a_global_events_drop_takes_tombstones_by_its_entrys_scid() {
    use crate::game::liveevents::cache::Entry;
    use ssx_ridernet_proto::liveevents::{EventId, ScoreId};
    let mut e = Entry::new(EventId::new(77).expect("an id"));
    let custom = rule(DropType::Custom, 6);
    for (score, pass) in [(ScoreId::Descended, true), (ScoreId::Time, false), (ScoreId::Views, false)] {
        e.score = score;
        let class = pass.then_some(Class { option_1: 77, exclude_self: false });
        assert_eq!(classify(Some(&custom), Some(&e)), class, "{score:?}");
    }
    assert_eq!(classify(Some(&custom), None), None, "no entry (0x82445028)");
    e.score = ScoreId::Descended;
    assert_eq!(classify(Some(&rule(DropType::Campaign, 4)), Some(&e)), None, "type 1 never asks the cache");
}

#[test]
fn the_activation_and_each_lap_ask_the_own_and_the_drops_tombstones_in_the_laps_band() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let (mut g, mut t) = on_drop(&mut online, &mut profile, &mut values);
    let n = online.sent().len();
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    let user = online.sent_request::<GetUserGeoCacheData>(n).expect("sent").expect("decoded");
    assert_eq!(user, UserTagsRequest { track_key: 7, item: 0, min_distance: 0, max_distance: 900 });
    let drop = online.sent_request::<GetGeoCacheData>(n + 1).expect("sent").expect("decoded");
    let want =
        DropTagsRequest::Tombstone { track_key: 7, item: 0, min_distance: 0, max_distance: 900, exclude_self: true };
    assert_eq!((drop, online.sent().len()), (want, n + 2));
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(online.sent().len(), n + 2);
    t.on_loop();
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    let user = online.sent_request::<GetUserGeoCacheData>(n + 2).expect("sent").expect("decoded");
    assert_eq!((user.min_distance, user.max_distance), (900, 1_800));
    t.on_loop();
    g.user = None;
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, None);
    let drop = online.sent_request::<GetGeoCacheData>(n + 4).expect("sent").expect("decoded");
    let want =
        DropTagsRequest::Tombstone { track_key: 7, item: 0, min_distance: 0, max_distance: 0, exclude_self: true };
    assert_eq!((drop, online.sent().len()), (want, n + 5));
    t.on_loop();
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, false), &mut t, COURSE);
    g.drop_record(Some(&rule(DropType::Campaign, 4)), None);
    t.on_loop();
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(online.sent().len(), n + 5);
}

#[test]
fn the_answers_fill_the_pool_once_per_id_and_each_record_stands_on_its_entity() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let (mut g, mut t) = on_drop(&mut online, &mut profile, &mut values);
    let own_tomb = tomb(101, 5, 300, [0.0; 3]);
    online.answer::<GetUserGeoCacheData>(&list(vec![own_tomb.clone()]), 0).expect("scripted");
    let (other, after) = (tomb(102, 2, 500, [200.0, 0.0, 0.0]), record(104, 3, 1, 0, [400.0, 0.0, 0.0]));
    let own_tag = record(105, 5, 1, 0, [600.0, 0.0, 0.0]);
    let answer = list(vec![other, own_tomb, after, own_tag]);
    online.answer::<GetGeoCacheData>(&answer, 0).expect("scripted");
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    let pool: Vec<_> = t.pool.iter().map(|r| (r.id, r.kind, r.owner, r.distance_m)).collect();
    assert_eq!(pool, [(101, KIND_ONLINE, 5, 300), (102, KIND_ONLINE, 2, 500), (104, 0, 3, 0)]);
    let d = g.drop.as_ref().expect("a drop");
    assert_eq!(d.own.iter().map(|o| o.id).collect::<Vec<_>>(), [105], "the own geotag");
    assert!(d.tombstones.is_empty() && d.list.is_empty(), "the ride holds the pool");
    t.on_race_start();
    let shown: Vec<_> = t.shown().map(|e| (e.id, e.name.as_str(), e.distance_m, e.position)).collect();
    let want = [
        (101, "rider5", 300, [0.0; 3]),
        (102, "rider2", 500, [200.0, 0.0, 0.0]),
        (104, "rider3", 0, [400.0, 0.0, 0.0]),
    ];
    assert_eq!(shown, want);
    assert_eq!(t.entities.len(), g.cap);
}

#[test]
fn of_two_close_tombstones_the_players_own_stays() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let (mut g, mut t) = on_drop(&mut online, &mut profile, &mut values);
    let mut older = tomb(201, 9, 10, [0.0; 3]);
    older.age_s = 6_000;
    online.answer::<GetGeoCacheData>(&list(vec![older, tomb(202, 5, 20, [50.0, 0.0, 0.0])]), 0).expect("scripted");
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(t.pool.iter().map(|r| r.id).collect::<Vec<_>>(), [202]);
}

#[test]
fn the_results_leave_a_tombstone_and_ask_the_friends() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let (mut g, mut t) = on_drop(&mut online, &mut profile, &mut values);
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(g.friends_reqs.len(), 1);
    g.friends.push(record(50, 2, 1, 0, [0.0; 3]));
    t.lap = 2;
    t.leave_mark(123.9, [1.0, 2.0, 3.0], COURSE, true);
    online.answer::<SetGeoCacheData>(&Empty {}, 0).expect("scripted");
    online.answer::<GetFriendsGeoCacheData>(&FriendsGeoCacheList { records: Vec::new() }, 0).expect("scripted");
    let (n, credits) = (online.sent().len(), profile.credits());
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    let sent = online.sent_request::<SetGeoCacheData>(n).expect("sent").expect("decoded").group;
    assert_eq!((sent.kind, sent.track_key, sent.drop_id), (GeoCacheType::Tombstone, 7, 70));
    assert_eq!((sent.option_1, sent.option_2, sent.equipment), (0, 123 + 900, None));
    assert_eq!(sent.flags.iter().map(|f| [f.x, f.y, f.z]).collect::<Vec<_>>(), [[1.0, 2.0, 3.0]]);
    assert_eq!(online.sent()[n + 1].path, GetFriendsGeoCacheData::PATH, "the friends asked");
    assert!(g.friends.is_empty() && g.friends_reqs.len() == 2, "the list emptied, both in flight");
    assert!(g.place.joining && g.dirty && !g.updated);
    assert!(g.drop.as_ref().is_some_and(|d| d.own.is_empty()), "no own-list entry for type 2");
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 0.04);
    assert!(!g.place.joining, "the answer ends the join");
    assert_eq!((profile.credits(), profile.persistent_stat(STAT_NUM_PLACED)), (credits, 0));
    t.leave_mark(10.0, [0.0; 3], COURSE, false);
    let n = online.sent().len();
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(online.sent()[n..].iter().map(|s| s.path).collect::<Vec<_>>(), [SetGeoCacheData::PATH]);
    g.drop_record(Some(&rule(DropType::Explore, 0)), None);
    t.leave_mark(10.0, [0.0; 3], COURSE, true);
    let n = online.sent().len();
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(online.sent()[n..].iter().map(|s| s.path).collect::<Vec<_>>(), [GetFriendsGeoCacheData::PATH]);
    assert_eq!(t.online.as_ref().and_then(|o| o.mark), None::<Mark>);
}

fn updates_with(active: Vec<GeoCacheData>, tombstones: Vec<GeoCacheData>) -> GeoCacheUpdates {
    GeoCacheUpdates { collected: Vec::new(), expired: Vec::new(), active, tombstones, items: Vec::new() }
}

#[test]
fn the_tombstones_of_gone_live_events_are_deleted_and_leave_the_active_list() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let event_tomb = |id: u64, eid: u32| {
        let mut r = tomb(id, 5, 10, [0.0; 3]);
        r.group.option_1 = eid;
        r
    };
    let (explore, live, gone) = (event_tomb(301, 0), event_tomb(302, 55), event_tomb(303, 66));
    let tag = record(304, 5, 1, 0, [0.0; 3]);
    let active = vec![live.clone(), gone.clone(), tag.clone()];
    let u = updates_with(active, vec![explore, live, gone, tag]);
    online.answer::<GetGeoCacheUpdates>(&u, 0).expect("scripted");
    online.answer::<DeleteGeoCache>(&GeoCacheIds { ids: vec![id(303), id(999)] }, 0).expect("scripted");
    g.dirty = true;
    for _ in 0..2 {
        g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 0.04);
    }
    let n = online.sent().len();
    g.delete_tombstones(&mut parts(&mut online, &mut profile, &mut values, true), |eid| eid == 55);
    let sent = online.sent_request::<DeleteGeoCache>(n).expect("sent").expect("decoded");
    assert_eq!(sent.ids, [id(303)]);
    g.delete_tombstones(&mut parts(&mut online, &mut profile, &mut values, true), |_| false);
    assert_eq!(online.sent().len(), n + 1);
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 0.04);
    assert_eq!(g.active.iter().map(|r| r.id.get()).collect::<Vec<_>>(), [302, 304]);
}

#[test]
fn offline_no_deletion_is_sent() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let mut gone = tomb(303, 5, 10, [0.0; 3]);
    gone.group.option_1 = 66;
    online.answer::<GetGeoCacheUpdates>(&updates_with(Vec::new(), vec![gone]), 0).expect("scripted");
    g.dirty = true;
    for _ in 0..2 {
        g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 0.04);
    }
    let n = online.sent().len();
    g.delete_tombstones(&mut parts(&mut online, &mut profile, &mut values, false), |_| false);
    g.delete_tombstones(&mut parts(&mut online, &mut profile, &mut values, true), |_| false);
    assert_eq!(online.sent().len(), n);
}

#[test]
fn hostile_tombstone_answers_leave_the_pool_within_its_bounds() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let (mut g, mut t) = on_drop(&mut online, &mut profile, &mut values);
    let far = |k: u64| tomb(1_000 + k, 9, 1, [k as f32 * 300.0, 0.0, 0.0]);
    let json = |l: &GeoCacheList| serde_json::to_string(l).expect("json");
    let too_many = json(&list((0..33).map(far).collect()));
    let one = json(&list(vec![tomb(601, 9, 1, [0.0; 3])]));
    let (unknown, zero) = (one.replace("\"tombstone\"", "\"offline_tombstone\""), one.replace("601", "0"));
    assert!(unknown != one && zero != one);
    online.answer_bytes(GetUserGeoCacheData::PATH, too_many.into_bytes(), 0);
    online.answer_bytes(GetGeoCacheData::PATH, unknown.into_bytes(), 0);
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    t.on_loop();
    online.answer_bytes(GetUserGeoCacheData::PATH, zero.into_bytes(), 0);
    let mut elsewhere = tomb(602, 9, 1, [0.0; 3]);
    (elsewhere.group.track_key, elsewhere.group.drop_id) = (8, 80);
    online.answer::<GetGeoCacheData>(&list(vec![elsewhere]), 0).expect("scripted");
    g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
    assert_eq!(t.pool.iter().map(|r| r.id).collect::<Vec<_>>(), [602]);
    assert_eq!(g.notes.iter().filter(|n| n.contains("tombstones not answered")).count(), 3, "{:?}", g.notes);
    for round in 0..3u64 {
        t.on_loop();
        let records = (0..32).map(|k| far(100 * round + k)).collect();
        online.answer::<GetGeoCacheData>(&list(records), 0).expect("scripted");
        g.tombstone_step(&mut parts(&mut online, &mut profile, &mut values, true), &mut t, COURSE);
        assert!(!t.pool.is_empty() && t.pool.len() <= g.cap, "{}", t.pool.len());
    }
}
