use ssx_assets::career::Profile;
use ssx_ridernet_proto::ConnectionState;
use ssx_ridernet_proto::Endpoint;
use ssx_ridernet_proto::geocache::{
    FriendsGeoCacheList, GeoCacheCollected, GeoCacheData, GeoCacheDisplayed, GeoCacheList, GetFriendsGeoCacheData,
    GetGeoCacheData, MAX_RECORDS,
};
use ssx_ridernet_proto::testkit::Scripted;

use super::tests::{config, record};
use super::thin::DropRecord;
use super::*;

fn parts<'a>(online: &'a mut Scripted, profile: &'a mut Profile, values: &'a mut UiValues, on: bool) -> Parts<'a> {
    Parts { online, values, profile, connected: on }
}

fn manager(online: &mut Scripted) -> GeoCache {
    online.set_state(ConnectionState::Online);
    let mut g = GeoCache::new(15);
    g.config = Some(Config::accept(config(), 15).expect("kept"));
    g.dirty = false;
    g
}

fn ids(list: &[GeoCacheData]) -> Vec<u64> {
    list.iter().map(|r| r.id.get()).collect()
}

fn friends(records: Vec<GeoCacheData>) -> FriendsGeoCacheList {
    FriendsGeoCacheList { records }
}

fn asked(online: &Scripted) -> usize {
    online.sent().iter().filter(|s| s.path == GetFriendsGeoCacheData::PATH).count()
}

#[test]
fn an_ask_while_one_is_in_flight_sends_and_both_answers_are_taken() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = manager(&mut online);
    let at = |id: u64, owner: u64| record(id, owner, 1, 0, [id as f32 * 200.0, 0.0, 0.0]);
    online.answer::<GetFriendsGeoCacheData>(&friends(vec![at(41, 2), at(42, 3)]), 1).expect("scripted");
    online.answer::<GetFriendsGeoCacheData>(&friends(vec![at(42, 3), at(43, 4), at(44, 4)]), 0).expect("scripted");
    profile.online_geotags.insert(44);
    g.friends = vec![at(40, 2)];
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    assert!(g.friends.is_empty() && g.friends_reqs.len() == 1);
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    assert_eq!((asked(&online), g.friends_reqs.len()), (2, 2));
    g.poll(&mut parts(&mut online, &mut profile, &mut values, true));
    assert_eq!(ids(&g.friends), [42, 43]);
    g.poll(&mut parts(&mut online, &mut profile, &mut values, true));
    assert_eq!(ids(&g.friends), [42, 43, 41, 42]);
    assert!(g.friends_reqs.is_empty());
    assert_eq!(g.friends_on_drop(7, 70), 4, "each copy counted (0x824402A0)");
    online.fail(GetFriendsGeoCacheData::PATH, ssx_ridernet_proto::online::OnlineError::TimedOut, 0);
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    g.poll(&mut parts(&mut online, &mut profile, &mut values, true));
    assert!(g.friends.is_empty() && g.friends_reqs.is_empty());
    g.friends = vec![at(45, 2)];
    let before = (asked(&online), g.friends_at);
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, false));
    g.config = None;
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    assert_eq!((asked(&online), g.friends_at, ids(&g.friends)), (before.0, before.1, vec![45]));
}

#[test]
fn every_ask_restarts_the_timer_and_the_results_ask_moves_the_next_refresh() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = manager(&mut online);
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 0.5);
    assert_eq!((asked(&online), g.friends_at), (1, Some(0.5)));
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 30.0);
    assert_eq!(asked(&online), 1, "30 s are not more than 30");
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    assert_eq!((asked(&online), g.friends_reqs.len(), g.friends_at), (2, 2, Some(30.5)));
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 30.0);
    assert_eq!(asked(&online), 2, "the timer restarted at 30.5 s");
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 0.25);
    assert_eq!((asked(&online), g.friends_at), (3, Some(60.75)));
    g.in_drop = true;
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 100.0);
    assert_eq!(asked(&online), 3);
}

#[test]
fn past_the_bound_an_ask_cancels_the_oldest_request() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = manager(&mut online);
    for _ in 0..MAX_FRIENDS_IN_FLIGHT + 1 {
        g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    }
    assert_eq!(asked(&online), MAX_FRIENDS_IN_FLIGHT + 1);
    assert_eq!((g.friends_reqs.len(), online.in_flight()), (MAX_FRIENDS_IN_FLIGHT, MAX_FRIENDS_IN_FLIGHT));
    assert_eq!(g.friends_reqs[0].id(), online.sent()[1].id, "the first one cancelled");
}

fn named(online: &Scripted, path: &str) -> Vec<Vec<u64>> {
    let sent = online.sent().iter().enumerate().filter(|(_, s)| s.path == path);
    let decode = |i: usize| match path {
        p if p == GeoCacheDisplayed::PATH => online.sent_request::<GeoCacheDisplayed>(i).map(|r| r.expect("read").ids),
        _ => online.sent_request::<GeoCacheCollected>(i).map(|r| r.expect("read").ids),
    };
    sent.filter_map(|(i, _)| decode(i)).map(|ids| ids.iter().map(|id| id.get()).collect()).collect()
}

#[test]
fn a_tag_in_two_friends_answers_is_spawned_paid_and_named_twice() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = manager(&mut online);
    g.cap = Config::accept(config(), 15).expect("kept").cap();
    g.spacing = 100;
    let answer = friends(vec![record(21, 2, 1, 0, [0.0; 3]), record(22, 3, 1, 0, [500.0, 0.0, 0.0])]);
    online.answer::<GetFriendsGeoCacheData>(&answer, 1).expect("scripted");
    online.answer::<GetFriendsGeoCacheData>(&answer, 0).expect("scripted");
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values, true));
    for _ in 0..3 {
        g.poll(&mut parts(&mut online, &mut profile, &mut values, true));
    }
    assert_eq!(ids(&g.friends), [21, 22, 21, 22]);
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    let rng = Box::new(ssx_assets::career::random::Source::seeded(Some(1)));
    g.drop_load(&mut parts(&mut online, &mut profile, &mut values, true), 7, 70, Vec::new(), rng);
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    let spawned: Vec<u64> = g.spawned().iter().filter_map(|r| r.online().map(|o| o.id.get())).collect();
    assert_eq!(spawned.iter().filter(|id| **id == 21).count(), 2, "tag 21 spawned twice: {spawned:?}");
    g.drop_setup(&mut parts(&mut online, &mut profile, &mut values, true));
    assert_eq!(named(&online, GeoCacheDisplayed::PATH), [vec![21, 22, 21, 22]], "{:?}", g.notes);
    let (tag, credits) = (GeoCacheId::new(21).expect("id"), profile.credits());
    let first = g.pickup(&mut parts(&mut online, &mut profile, &mut values, true), tag, 4).expect("paid");
    let second = g.pickup(&mut parts(&mut online, &mut profile, &mut values, true), tag, 4).expect("paid again");
    assert_eq!(profile.credits(), credits + i64::from(first) + i64::from(second));
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert_eq!(named(&online, GeoCacheCollected::PATH), [vec![21, 21]], "{:?}", g.notes);
    assert!(g.announcing(), "the answer awaited");
}

#[test]
fn a_collected_list_the_vocabulary_refuses_is_dropped_and_logged() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = manager(&mut online);
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    let rng = Box::new(ssx_assets::career::random::Source::seeded(Some(1)));
    g.drop_load(&mut parts(&mut online, &mut profile, &mut values, true), 7, 70, Vec::new(), rng);
    let over = MAX_RECORDS as u64 + 1;
    let d = g.drop.as_mut().expect("a drop");
    d.list = (1..=over).map(|id| DropRecord::Online(record(id, 2, 1, 0, [id as f32 * 200.0, 0.0, 0.0]))).collect();
    for id in 1..=over {
        let tag = GeoCacheId::new(id).expect("id");
        g.pickup(&mut parts(&mut online, &mut profile, &mut values, true), tag, 4).expect("paid");
    }
    g.notes.clear();
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert!(named(&online, GeoCacheCollected::PATH).is_empty());
    assert!(!g.announcing(), "the ids are not kept");
    let lost = format!("geocache: {over} picked-up tags not announced");
    assert!(g.notes.iter().any(|n| n.starts_with(&lost)), "{:?}", g.notes);
}
