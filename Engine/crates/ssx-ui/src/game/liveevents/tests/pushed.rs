use ssx_assets::career::random::{GameRandom, Mt19937};
use ssx_ridernet_proto::liveevents::{EventId, QueryEvent, ScoreId, SubscribeBrackets};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{DropKey, Endpoint, EntityId};

use super::super::brackets::NONE;
use super::super::cache::{Entry, EventCache};
use super::super::competing::{FRIENDS_KEPT, JoinedPost, MAX_CHIDS, friend_score, friend_takes, own_refused};
use super::super::roster::{RACERS, RacerRow, roster};
use super::super::top_friends::{TOP_FRIENDS, publish};
use super::trick_brackets;
use crate::game::friends::Friends;
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

const ME: u64 = 100;
const EVENT: u32 = 7;

fn id(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn event() -> EventId {
    EventId::new(EVENT).expect("an event")
}

fn joined(author: u64, score: u32, sprt: u32, post: u32) -> JoinedPost {
    JoinedPost {
        event: event(),
        track: DropKey(0x51),
        score,
        ends_at: 9_000,
        fee: 250,
        author: id(author),
        unk_sprt: sprt,
        post,
    }
}

fn paths(online: &Scripted) -> Vec<&'static str> {
    online.sent().iter().map(|s| s.path).collect()
}

#[test]
fn the_score_tests_at_both_orders_and_at_equality() {
    for race in [false, true] {
        assert!(!friend_takes(race, NONE, 5) && !friend_takes(race, NONE, NONE), "a new none never");
        assert!(friend_takes(race, 5, NONE), "a kept none always");
        assert!(!friend_takes(race, 5, 5), "equal: not taken");
    }
    assert!(friend_takes(true, 4, 5) && !friend_takes(true, 5, 4), "a race: lower wins");
    assert!(friend_takes(false, 5, 4) && !friend_takes(false, 4, 5), "else higher wins");
    for race in [false, true] {
        assert!(!own_refused(race, 5, NONE) && !own_refused(race, NONE, NONE), "no best: taken");
        assert!(own_refused(race, NONE, 5), "a new none against a best: refused");
        assert!(!own_refused(race, 5, 5), "equal: taken");
    }
    assert!(own_refused(true, 5, 4) && !own_refused(true, 4, 5), "a race: the lower best refuses");
    assert!(own_refused(false, 4, 5) && !own_refused(false, 5, 4), "else the higher best refuses");
}

#[test]
fn a_start_notice_counts_its_chid_in_the_entry_s_map() {
    let mut cache = EventCache::default();
    assert!(!cache.count_chid(event(), 3), "no entry: nothing");
    cache.entries.push(Entry::new(event()));
    for chid in [3, 0x8000_0000, 3, 1] {
        assert!(cache.count_chid(event(), chid));
    }
    let counts: Vec<_> = cache.get(event()).expect("cached").character_counts.iter().map(|(&k, &n)| (k, n)).collect();
    assert_eq!(counts, [(1, 1), (3, 2), (0x8000_0000, 1)], "keys in unsigned order");
    let mut copy = cache.get(event()).expect("cached").clone();
    copy.character_counts.remove(&3);
    assert_eq!(cache.get(event()).map(|e| e.character_counts.len()), Some(3), "a copy's map is its own");
}

#[test]
fn the_chid_map_stops_at_its_bound_and_counts_the_keys_it_holds() {
    let mut cache = EventCache::default();
    cache.entries.push(Entry::new(event()));
    for chid in 0..100_000u32 {
        assert!(cache.count_chid(event(), chid), "the entry found");
    }
    let held = |cache: &EventCache| cache.get(event()).map_or(0, |e| e.character_counts.len());
    assert_eq!(held(&cache), MAX_CHIDS);
    let last = u32::try_from(MAX_CHIDS).expect("fits") - 1;
    for chid in [0, last, last, 7, 7, 7] {
        assert!(cache.count_chid(event(), chid));
    }
    assert!(cache.count_chid(event(), u32::MAX), "a new key past the bound: the entry found, the key not counted");
    let e = cache.get(event()).expect("cached");
    assert_eq!(held(&cache), MAX_CHIDS);
    let count = |k: u32| e.character_counts.get(&k).copied();
    assert_eq!(
        (count(0), count(last), count(7), count(last + 1), count(u32::MAX)),
        (Some(2), Some(3), Some(4), None, None)
    );
    let mut copy = e.clone();
    let rows = roster(&mut copy, &[7, last, 0, 99_999], |c| c, &mut Mt19937::new(5489));
    let racers: Vec<u32> = rows.iter().skip(1).map(|r| r.character).collect();
    assert_eq!(racers, [7, last, 0], "the three counted most, the first of equal counts in key order");
}

#[test]
fn a_friend_s_join_makes_the_entry_keeps_ten_and_counts_past_them() {
    let (mut cache, mut online) = (EventCache::default(), Scripted::new());
    cache.joined_post(&mut online, Some(id(ME)), &joined(200, 900, 5, NONE));
    assert_eq!(paths(&online), [QueryEvent::PATH], "0x82416C98 asks the event it made");
    let e = cache.get(event()).expect("made");
    assert_eq!((e.track, e.ends_at, e.entry_fee), (DropKey(0x51), 9_000, 250));
    assert_eq!((friend_score(e, id(200)), e.friends_competing, e.unk_sprt), (Some(900), 1, 6), "SPRT + 1");
    cache.joined_post(&mut online, Some(id(ME)), &joined(200, 950, 9, NONE));
    let e = cache.get(event()).expect("cached");
    assert_eq!((friend_score(e, id(200)), e.friends_competing, e.unk_sprt), (Some(950), 1, 6));
    for friend in 201..=211 {
        cache.joined_post(&mut online, Some(id(ME)), &joined(friend, 1, 2, NONE));
    }
    let e = cache.get(event()).expect("cached");
    assert_eq!((e.friends.len(), e.friends_competing), (FRIENDS_KEPT, 12), "0x8241A300 only below ten");
    assert_eq!((friend_score(e, id(209)), friend_score(e, id(210))), (Some(1), None));
    assert_eq!(e.unk_sprt, 3);
    assert_eq!(paths(&online), [QueryEvent::PATH], "one ask; no subscription for a friend");
    assert!(cache.joined.is_empty() && !e.joined && e.best == NONE);
}

#[test]
fn the_player_s_own_join_takes_the_best_subscribes_and_renews() {
    let (mut cache, mut online) = (EventCache::default(), Scripted::new());
    let mut e = Entry::new(event());
    e.bracket = 2;
    e.share = 40;
    cache.entries.push(e);
    cache.joined = vec![EventId::new(3).expect("an id"), EventId::new(9).expect("an id")];
    cache.joined_post(&mut online, Some(id(ME)), &joined(ME, 700, 4, 0x55));
    let e = cache.get(event()).expect("cached");
    assert_eq!((e.best, e.bracket, e.joined, e.share, e.post), (700, NONE, true, 0, 0x55));
    assert_eq!((e.unk_sprt, e.friends_competing, e.friends.len()), (4, 0, 0), "SPRT itself, no friend");
    assert_eq!(paths(&online), [SubscribeBrackets::PATH]);
    let joined: Vec<u32> = cache.joined.iter().map(|e| e.get()).collect();
    assert_eq!(joined, [3, EVENT, 9], "0x8241ACE8: in rising order");
    cache.joined_post(&mut online, Some(id(ME)), &joined_post_again());
    assert_eq!(cache.joined.len(), 3, "once");
    assert_eq!(cache.get(event()).map(|e| e.unk_sprt), Some(4), "a higher SPRT keeps the bound");
}

fn joined_post_again() -> JoinedPost {
    joined(ME, 650, 8, 0x56)
}

#[test]
fn the_racers_are_the_counts_largest_then_draws() {
    let characters: Vec<u32> = (1..=12).map(|k| k * 0x10).collect();
    let go = |c: u32| if c == 0 { 0 } else { c + 1 };
    let mut e = Entry::new(event());
    e.character_counts.extend([(0x20, 1), (0x50, 3), (0x70, 0x8000_0000), (0x90, 3), (0xA0, 2)]);
    let mut rng = Mt19937::seeded(11);
    let rows = roster(&mut e, &characters, go, &mut rng);
    let base =
        RacerRow { game_object: ssx_formats::attrib::fnv1(b"ghost_gameobject"), unk_04: 0, unk_08: 0, character: 0 };
    let racer = |c: u32| RacerRow { game_object: c + 1, unk_04: 1, unk_08: 0, character: c };
    assert_eq!(rows, [base, racer(0x50), racer(0x90), racer(0xA0)]);
    let left: Vec<u32> = e.character_counts.keys().copied().collect();
    assert_eq!(left, [0x20, 0x70], "the picks' nodes erased from the record's map");
    let mut e = Entry::new(event());
    e.character_counts.insert(0x30, 4);
    let mut rng = Mt19937::seeded(11);
    let rows = roster(&mut e, &characters, go, &mut rng);
    let mut list: Vec<u32> = characters.iter().copied().filter(|&c| c != 0x30).collect();
    let mut expect = Mt19937::seeded(11);
    let first = list.remove(expect.below(11) as usize);
    let second = list.remove(expect.below(10) as usize);
    assert_eq!(rows.len(), RACERS + 1);
    assert_eq!(rows[1..], [racer(0x30), racer(first), racer(second)]);
    let mut e = Entry::new(event());
    let rows = roster(&mut e, &[0x10], go, &mut Mt19937::seeded(3));
    assert_eq!(
        rows[1..],
        [racer(0x10), RacerRow { game_object: 0, ..racer(0) }, RacerRow { game_object: 0, ..racer(0) }]
    );
}

#[test]
fn the_top_friends_list_sorts_none_last_and_names_the_brackets() {
    let mut friends = Friends::default();
    let member = |v: u64, name: &str| ssx_ridernet_proto::association::ListMember {
        entity: id(v),
        name: ssx_ridernet_proto::AccountName::try_from(name.to_owned()).expect("a name"),
    };
    let lists = vec![member(200, "alice"), member(300, "bob"), member(400, "cid")];
    friends.lists.file(ssx_ridernet_proto::association::FriendLists { friends: lists, pending: Vec::new() });
    friends.names.rebuild(&friends.lists);
    let mut values = UiValues::new();
    values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 1);
    let mut loc = Localization::empty(Language::English);
    let mut e = Entry::new(event());
    e.score = ScoreId::Views;
    e.friends.extend([(id(200), 600), (id(300), NONE), (id(400), 900), (id(500), 600)]);
    publish(&mut values, &mut loc, &friends.names, &e, Some(&trick_brackets()));
    let rows = values.friend_rows(TOP_FRIENDS);
    let seen: Vec<_> = rows.iter().map(|r| (r.name.as_str(), r.value, r.bracket)).collect();
    assert_eq!(seen, [("cid", 900, 0), ("alice", 600, 1), ("", 600, 1), ("bob", NONE, 5)], "falling, ties kept");
    assert_eq!(rows[0].icon, "img://gamerpic://1_cid_0.dds");
    assert_eq!(rows[2].icon, "img://gamerpic://1__0.dds", "a friend the name map lacks: the empty name");
    assert!(rows.iter().all(|r| !r.is_player));
    e.ascending = true;
    publish(&mut values, &mut loc, &friends.names, &e, None);
    let seen: Vec<_> = values.friend_rows(TOP_FRIENDS).iter().map(|r| (r.value, r.bracket)).collect();
    assert_eq!(seen, [(600, 5), (600, 5), (900, 5), (NONE, 5)]);
}
