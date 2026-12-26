use super::*;
use crate::game::activity::wall_menu::global::{self, Participants};
use crate::game::liveevents::drops::DropHandle;
use ssx_ridernet_proto::liveevents::{EventSetting, EventSettings};

const FIRST: u32 = 0x1000;

fn custom(w: &mut World, n: u32) -> u32 {
    let key = FIRST + n;
    let mut e = crate::game::activity::tests::event(key, key + 0x100, 2, 0);
    (e.drop_type, e.peak_ref) = (DropType::Custom, 0x60);
    w.career.events.push(e);
    w.career.event_titles.insert(key, format!("TXT_D{n}"));
    w.loc.add_port_string(&format!("TXT_D{n}"), &format!("D{n}")).expect("a test string");
    key
}

fn cached(w: &mut World, n: u32) -> &mut CacheEntry {
    let key = custom(w, n);
    let mut c = CacheEntry::new(EventId::new(n + 1).expect("an event"));
    c.drop = DropHandle { collection: key, run_time: false, word: key + 0x100 };
    w.events.answered = true;
    w.events.entries.push(c);
    w.events.entries.last_mut().expect("just pushed")
}

fn templates(w: &mut World) {
    for (key, text) in [
        ("TXT_WALL_NOW", "Now"),
        ("TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING_WITH_FRIENDS", "you+%1u on %2s"),
        ("TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING_WITH_A_FRIEND", "you+%1s on %2s"),
        ("TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING", "you on %1s"),
        ("TXT_WALL_GLOBALEVENT_JOE_AND_ONE_FRIEND_COMPETING", "%1s+%2u friend on %3s"),
        ("TXT_WALL_GLOBALEVENT_FRIENDS_COMPETING", "%1s+%2u friends on %3s"),
        ("TXT_WALL_GLOBALEVENT_FRIEND_COMPETING", "%1s on %2s"),
        ("TXT_WALL_GLOBALEVENT_JOE_AND_ONE_FRIEND_COMPETING_RIGHTNOW", "%1s+%2d friend now on %3s"),
        ("TXT_WALL_GLOBALEVENT_FRIENDS_COMPETING_RIGHTNOW", "%1s+%2d friends now on %3s"),
        ("TXT_WALL_GLOBALEVENT_FRIEND_COMPETING_RIGHTNOW", "%1s now on %2s"),
        ("TXT_WALL_GLOBALEVENT_LARGEST_POT_FREE", "pot free %1s"),
        ("TXT_WALL_GLOBALEVENT_LARGEST_POT_AFFORDABLE", "pot %1s"),
        ("TXT_WALL_GLOBALEVENT_MOST_PLAYERS_COMPETING_FREE", "players free %1s"),
        ("TXT_WALL_GLOBALEVENT_MOST_PLAYERS_COMPETING_AFFORDABLE", "players %1s"),
    ] {
        w.loc.add_port_string(key, text).expect("a test string");
    }
}

fn friend(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn bodies(e: &[Entry]) -> Vec<(&str, u32)> {
    e.iter().map(|e| (e.body.as_str(), e.competing)).collect()
}

#[test]
fn the_joined_events_take_their_texts_by_the_friends_competing_and_sort_by_them() {
    let mut w = World::new();
    templates(&mut w);
    cached(&mut w, 1).joined = true;
    w.events.entries[0].friends_competing = 3;
    let c = cached(&mut w, 2);
    (c.joined, c.friends_competing) = (true, 1);
    c.friends.insert(friend(ALICE), 7);
    cached(&mut w, 3).joined = true;
    let c = cached(&mut w, 4);
    c.friends_competing = 2;
    c.friends.extend([(friend(BOB), 1), (friend(ALICE), 2)]);
    cached(&mut w, 5);
    let c = cached(&mut w, 6);
    c.friends_competing = 5;
    c.friends.insert(friend(STRANGER), 1);
    let c = cached(&mut w, 7);
    c.friends_competing = 4;
    c.friends.insert(friend(BOB), 1);
    let c = cached(&mut w, 8);
    c.friends_competing = 1;
    c.friends.insert(friend(ALICE), 1);
    let e = w.fill(3);
    assert_eq!(
        bodies(&e),
        [
            ("you+3 on D1", 503),
            ("you+alice on D2", 501),
            ("you on D3", 500),
            ("bob+3 friends on D7", 4),
            ("alice+1 friend on D4", 2),
            ("alice on D8", 1)
        ]
    );
    assert_eq!((e[0].icon.as_str(), e[0].name.as_str(), e[0].account), ("img://me.dds", "", 0));
    assert_eq!((e[1].icon.as_str(), e[1].name.as_str(), e[1].account), ("img://me.dds", "alice", ALICE));
    let alice = "img://gamerpic://3_alice_1.dds";
    assert_eq!((e[4].icon.as_str(), e[4].name.as_str(), e[4].account), (alice, "alice", ALICE));
    assert_eq!((e[3].name.as_str(), e[3].account), ("bob", BOB));
    for (entry, n) in e.iter().zip([1, 2, 3, 7, 4, 8]) {
        assert_eq!((entry.key, entry.time, entry.time_ago.as_str(), entry.kind), (ME, NOW, "Now", -1));
        assert_eq!((entry.drop, entry.drop_type, entry.title.as_str()), (FIRST + n, 3, "Alps: Peak"));
        assert!(!entry.finished && entry.score_kind == 0);
    }
    w.events.entries[1].friends = std::collections::BTreeMap::from([(friend(STRANGER), 1)]);
    let e = w.fill(3);
    assert_eq!((e[1].body.as_str(), e[1].name.as_str(), e[1].account), ("you on D2", "", 0));
}

#[test]
fn participants_take_the_right_now_texts() {
    let mut w = World::new();
    templates(&mut w);
    let mut c = CacheEntry::new(EventId::new(9).expect("an event"));
    (c.friends_competing, c.friends) = (1, std::collections::BTreeMap::from([(friend(ALICE), 1)]));
    assert_eq!(global::participants(&w.friends, c.event), Participants { count: 0, key: 0 }, "no friend's data");
    let drops = crate::game::drop_db::DropDb::of(&w.career);
    let s = Sources {
        wall: &w.wall,
        friends: &w.friends,
        profile: &w.profile,
        career: &w.career,
        drops: &drops,
        values: &w.values,
        own: ME,
        now: NOW,
        events: &w.events,
    };
    let mut one = |count: u32, key: u64| {
        let p = Participants { count, key };
        global::not_joined(&s, &mut w.loc, &c, "D9", p, 3, Entry::default()).map(|e| (e.body, e.competing, e.account))
    };
    assert_eq!(one(2, BOB), Some(("bob+1 friend now on D9".into(), 102, BOB)));
    assert_eq!(one(5, BOB), Some(("bob+4 friends now on D9".into(), 105, BOB)));
    assert_eq!(one(1, BOB), Some(("bob now on D9".into(), 101, BOB)));
    assert_eq!(one(2, STRANGER), None, "the name map lacks the participant");
    assert_eq!(one(0, 0), Some(("alice on D9".into(), 1, ALICE)), "no participant: the map's first friend");
    assert_eq!(one(0x8000_0001, BOB), None);
    c.friends_competing = 0x8000_0000;
    let p = Participants { count: 0, key: 0 };
    assert_eq!(global::not_joined(&s, &mut w.loc, &c, "D9", p, 3, Entry::default()), None, "+0x280 below 0");
}

#[test]
fn the_joined_events_keep_the_fifty_greatest() {
    let mut w = World::new();
    templates(&mut w);
    for n in 0..60 {
        let c = cached(&mut w, n);
        (c.joined, c.friends_competing) = (true, n + 2);
    }
    w.events.entries[0].friends_competing = u32::MAX;
    let e = w.fill(3);
    assert_eq!(e.len(), JOINED_MAX);
    let want: Vec<u32> = (12..62).rev().map(|n| n + 500).collect();
    assert_eq!(e.iter().map(|e| e.competing).collect::<Vec<_>>(), want, "u32::MAX + 500 wraps to 499: cut");
}

#[test]
fn the_suggestions_take_the_best_of_the_four_buffers() {
    let mut w = World::new();
    templates(&mut w);
    let start = w.profile.credits();
    w.profile.add_credits(1_000 - start, false);
    for (n, fee, pool, players) in [(1, 0, 300, 10), (2, 500, 900, 50), (3, 1_000, 5_000, 99), (4, 0, 300, 20)] {
        let c = cached(&mut w, n);
        (c.entry_fee, c.pool, c.players) = (fee, pool, players);
    }
    w.post(List::Feed, ME, 900, finished(CUSTOM, 1, 0));
    let result = format!("TXT_BRACKETNAME_0|{}|Drop C", w.loc.currency32(1, true));
    let e = w.fill(3);
    let got: Vec<(&str, i32, u32)> = e.iter().map(|e| (e.body.as_str(), e.kind, e.drop)).collect();
    assert_eq!(
        got,
        [
            ("pot free D1", -1, FIRST + 1),
            ("pot D2", -1, FIRST + 2),
            ("players free D4", -1, FIRST + 4),
            ("players D2", -1, FIRST + 2),
            (result.as_str(), 0xB, CUSTOM)
        ]
    );
    for s in &e[..4] {
        assert_eq!((s.icon.as_str(), s.name.as_str(), s.key, s.account, s.competing), (GE_DEFAULT_ICON, "", 0, 0, 0));
        assert_eq!((s.time, s.time_ago.as_str(), s.drop_type, s.title.as_str()), (NOW, "Now", 3, "Alps: Peak"));
    }
    w.profile.add_credits(1, false);
    let e = w.fill(3);
    assert_eq!(bodies(&e[..4]), [("pot free D1", 0), ("pot D3", 0), ("players free D4", 0), ("players D3", 0)]);
}

#[test]
fn the_suggestions_leave_out_a_repeated_drop_and_stay_bounded() {
    let mut w = World::new();
    templates(&mut w);
    let start = w.profile.credits();
    w.profile.add_credits(1 - start, false);
    for (n, pool, players) in [(1, 300, 10), (2, 300, 20), (3, -5, 0)] {
        let c = cached(&mut w, n);
        (c.pool, c.players) = (pool, players);
    }
    let e = w.fill(3);
    assert_eq!(bodies(&e), [("pot free D1", 0), ("players free D2", 0)]);
    for n in 4..40 {
        let c = cached(&mut w, n);
        (c.pool, c.players, c.entry_fee) = (i64::MAX - i64::from(n), u32::MAX - n, i32::from(n % 2 == 0));
    }
    let e = w.fill(3);
    assert_eq!(bodies(&e), [("pot free D5", 0), ("players free D5", 0)], "the first strictly largest of each");
    w.events.answered = false;
    assert_eq!(w.fill(3), Vec::new(), "no answer: 0x82414358 finds none");
}

fn h2h_templates(w: &mut World) {
    for (key, text) in [
        ("TXT_WALL_H2H_JOIN_TRICK", "h2h trick %1s"),
        ("TXT_WALL_H2H_JOIN_RACE", "h2h race %1s"),
        ("TXT_WALL_H2H_JOIN_FRIEND_TRICK", "%1s trick %2s"),
        ("TXT_WALL_H2H_JOIN_FRIENDS_TRICK", "%1s+%2d trick %3s"),
        ("TXT_WALL_H2H_JOIN_FRIEND_RACE", "%1s race %2s"),
        ("TXT_WALL_H2H_JOIN_FRIENDS_RACE", "%1s+%2d race %3s"),
    ] {
        w.loc.add_port_string(key, text).expect("a test string");
    }
}

fn h2h(w: &mut World, n: u32, score: ScoreId, fee: i32, riders: u32) {
    let c = cached(w, n);
    c.settings = EventSettings(vec![EventSetting::HeadToHead]);
    (c.score, c.entry_fee, c.h2h_members) = (score, fee, riders);
}

fn at_events(w: &mut World, at: &[(u64, u32)]) {
    use ssx_ridernet_proto::useridentification::{BigWorldAttribute, ExtendedData, UserDataEntry, UserDataResponse};
    let users = at
        .iter()
        .map(|&(v, n)| UserDataEntry {
            entity: friend(v),
            name: ssx_ridernet_proto::AccountName::try_from("x".to_owned()).expect("a name"),
            flags: 0,
            data: ExtendedData {
                bigworld: Some(BigWorldAttribute { event: EventId::new(n + 1).expect("an event"), player: 5 }),
            },
        })
        .collect();
    w.friends.users.answered(&UserDataResponse { users }, std::time::Instant::now());
}

fn h2h_entries(w: &mut World) -> Vec<Entry> {
    let drops = crate::game::drop_db::DropDb::of(&w.career);
    let s = Sources {
        wall: &w.wall,
        friends: &w.friends,
        profile: &w.profile,
        career: &w.career,
        drops: &drops,
        values: &w.values,
        own: ME,
        now: NOW,
        events: &w.events,
    };
    global::head_to_head(&s, &mut w.loc)
}

#[test]
fn the_head_to_head_entries_take_the_most_riders_of_an_affordable_event() {
    let mut w = World::new();
    templates(&mut w);
    h2h_templates(&mut w);
    let start = w.profile.credits();
    w.profile.add_credits(1_000 - start, false);
    let plain = cached(&mut w, 1);
    (plain.score, plain.h2h_members) = (ScoreId::Views, 50);
    h2h(&mut w, 2, ScoreId::Views, 0, 3);
    h2h(&mut w, 3, ScoreId::Views, 999, 4);
    h2h(&mut w, 4, ScoreId::Views, 1_000, 9);
    h2h(&mut w, 5, ScoreId::Views, 0, 4);
    h2h(&mut w, 6, ScoreId::Time, 0, 0);
    h2h(&mut w, 7, ScoreId::Time, -5, 2);
    h2h(&mut w, 8, ScoreId::Descended, 0, 8);
    let e = h2h_entries(&mut w);
    assert_eq!(bodies(&e), [("h2h trick D3", 0), ("h2h race D7", 0)], "4 riders first, the fee 1000 not below");
    for (entry, n) in e.iter().zip([3, 7]) {
        assert_eq!((entry.icon.as_str(), entry.name.as_str(), entry.key, entry.account), (global::H2H_ICON, "", 0, 0));
        assert_eq!((entry.time, entry.time_ago.as_str(), entry.kind), (NOW, "Now", -1));
        assert_eq!((entry.drop, entry.drop_type, entry.title.as_str()), (FIRST + n, 3, "Alps: Peak"));
    }
}

#[test]
fn participants_add_the_friends_head_to_head_entries() {
    let mut w = World::new();
    templates(&mut w);
    h2h_templates(&mut w);
    let start = w.profile.credits();
    w.profile.add_credits(1_000 - start, false);
    h2h(&mut w, 1, ScoreId::Views, 0, 2);
    h2h(&mut w, 2, ScoreId::Time, 0, 0);
    at_events(&mut w, &[(ALICE, 1), (BOB, 2)]);
    let one = h2h_entries(&mut w);
    assert_eq!(bodies(&one), [("h2h trick D1", 0), ("alice trick D1", 0), ("bob race D2", 0)]);
    at_events(&mut w, &[(ALICE, 2), (BOB, 2)]);
    let two = h2h_entries(&mut w);
    assert_eq!(bodies(&two), [("h2h trick D1", 0), ("bob+1 race D2", 0)]);
    w.friends.names.clear();
    let unnamed = h2h_entries(&mut w);
    assert_eq!(bodies(&unnamed), [("h2h trick D1", 0)]);
}

#[test]
fn the_3_02_mode_3_lists_head_to_head_then_suggestions_then_joined() {
    let mut w = World::new();
    templates(&mut w);
    h2h_templates(&mut w);
    let start = w.profile.credits();
    w.profile.add_credits(1_000 - start, false);
    h2h(&mut w, 1, ScoreId::Views, 0, 2);
    w.events.entries[0].pool = 300;
    cached(&mut w, 2).joined = true;
    let disc = w.fill(3);
    assert_eq!(bodies(&disc), [("you on D2", 500), ("pot free D1", 0)]);
    w.wall.head_to_head = true;
    let tu = w.fill(3);
    assert_eq!(bodies(&tu), [("h2h trick D1", 0), ("pot free D1", 0), ("you on D2", 500)]);
}

#[test]
fn participants_are_the_friends_whose_session_is_the_events() {
    use ssx_ridernet_proto::useridentification::{BigWorldAttribute, ExtendedData, UserDataEntry, UserDataResponse};
    let mut w = World::new();
    let event = EventId::new(9).expect("an event");
    let at =
        |e: u32| ExtendedData { bigworld: Some(BigWorldAttribute { event: EventId::new(e).expect("e"), player: 5 }) };
    let entry = |v: u64, data: ExtendedData| UserDataEntry {
        entity: friend(v),
        name: ssx_ridernet_proto::AccountName::try_from("x".to_owned()).expect("a name"),
        flags: 0,
        data,
    };
    let now = std::time::Instant::now();
    w.friends.users.answered(&UserDataResponse { users: vec![entry(ALICE, at(9)), entry(BOB, at(9))] }, now);
    assert_eq!(global::participants(&w.friends, event), Participants { count: 2, key: BOB });
    w.friends.users.answered(&UserDataResponse { users: vec![entry(BOB, at(8))] }, now);
    assert_eq!(global::participants(&w.friends, event), Participants { count: 1, key: ALICE });
}
