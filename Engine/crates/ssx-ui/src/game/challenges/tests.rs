use std::collections::{BTreeMap, BTreeSet, VecDeque};

use ssx_formats::save::chunks::RecommendChunk;
use ssx_ridernet_proto::association::ListMember;
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::entries::{self, DropFacts, EventReads, KIND_EXPLORE, Reads, Selected, Start};
use super::save::{self, Loaded};
use super::{BoardDrop, CountSource, DAY_S, FriendCounts, Since, friend_counts};
use crate::game::friends::lists::{Lists, Names};
use crate::game::loc::{Language, Localization};
use crate::game::records::board::{Boards, Columns};
use crate::game::records::rows::{FriendSource, OwnBest};

const ME: u64 = 7;
const ANNA: u64 = 11;
const BEN: u64 = 12;
const TRICK: DropKey = DropKey(0x0053_5D34);
const RACE: DropKey = DropKey(0x0066_C699);

fn lists() -> Lists {
    let member = |id: u64, name: &str| ListMember {
        entity: EntityId::new(id).expect("an id"),
        name: AccountName::from_username(name).expect("a name"),
    };
    Lists { friends: Some(vec![member(ANNA, "anna"), member(BEN, "ben")].into()), pending: Some(Vec::new().into()) }
}

type Board<'a> = (DropKey, &'a [(u64, u32, u32, i32)]);

fn boards(drops: &[Board]) -> Boards {
    let group = StatGroup {
        columns: ["score", "score_modified_time", "equip_wall_id", "ghostid"]
            .iter()
            .map(|n| StatColumn { name: (*n).into() })
            .collect(),
    };
    let columns = Columns::new(&group);
    let mut b = Boards::default();
    for (drop, entries) in drops {
        let rows = entries
            .iter()
            .map(|&(id, value, modified, ghost)| EntityStats {
                entity: EntityId::new(id).expect("an id"),
                values: vec![value.to_string(), modified.to_string(), u32::MAX.to_string(), ghost.to_string()],
            })
            .collect();
        assert_eq!(b.keep(*drop, &columns, &BoardValues { rows }), Ok(true));
    }
    b
}

fn best(value: u32) -> OwnBest {
    OwnBest { value, modified: 5, key: 0x1234, name: "me".into(), picture: String::new(), ghost: None }
}

fn drops(trick_best: Option<u32>, race_best: Option<u32>) -> Vec<BoardDrop> {
    vec![
        BoardDrop { key: TRICK, event_type: 2, own: trick_best.map(best) },
        BoardDrop { key: RACE, event_type: 6, own: race_best.map(best) },
    ]
}

#[test]
fn the_counts_take_the_drops_whose_board_has_the_friend_ahead_and_the_new_ones_after_since() {
    let (lists, hidden) = (lists(), BTreeSet::new());
    let mut names = Names::default();
    names.rebuild(&lists);
    let friends = FriendSource { lists: &lists, names: &names, hidden: &hidden, controller: 0, own: EntityId::new(ME) };
    let b = boards(&[
        (TRICK, &[(ANNA, 900, 2000, 3), (BEN, 400, 10, -1), (ME, 950, 1, -1)]),
        (RACE, &[(ANNA, 61_000, 3000, -1), (BEN, 59_000, 50, 9)]),
    ]);
    let ds = drops(Some(500), Some(60_000));
    let src = CountSource { boards: &b, drops: &ds, since: 1000, customs: &[] };
    assert_eq!(friend_counts(&src, &friends, ANNA), FriendCounts { challenges: 1, new_challenges: 1, events: 0 });
    assert_eq!(friend_counts(&src, &friends, BEN), FriendCounts { challenges: 1, new_challenges: 0, events: 0 });
    let ds = drops(None, Some(59_000));
    let src = CountSource { boards: &b, drops: &ds, since: 1000, customs: &[] };
    assert_eq!(friend_counts(&src, &friends, BEN).challenges, 1);
    assert_eq!(friend_counts(&src, &friends, ANNA).challenges, 1);
    let hidden: BTreeSet<u64> = [ANNA].into();
    let friends = FriendSource { hidden: &hidden, ..friends };
    assert_eq!(friend_counts(&src, &friends, ANNA).challenges, 1);
}

#[test]
fn since_is_a_day_before_now_when_unset() {
    let mut s = Since::default();
    assert_eq!(s.counting(100_000), 100_000 - DAY_S);
    assert_eq!(s.counting(200_000), 100_000 - DAY_S, "kept once set");
    assert_eq!(Since(0).counting(5), 5u32.wrapping_sub(DAY_S));
}

#[test]
fn the_table_holds_a_challenge_per_drop_the_friend_leads_highest_reward_first_and_starts_the_selected_one() {
    let (lists, hidden) = (lists(), BTreeSet::new());
    let mut names = Names::default();
    names.rebuild(&lists);
    let friends = FriendSource { lists: &lists, names: &names, hidden: &hidden, controller: 0, own: EntityId::new(ME) };
    let b = boards(&[(TRICK, &[(ANNA, 900, 2000, 3)]), (RACE, &[(ANNA, 59_000, 10, -1)])]);
    let ds = drops(Some(500), None);
    let src = CountSource { boards: &b, drops: &ds, since: 1000, customs: &[] };
    let mut loc = Localization::empty(Language::English);
    let facts = |key: u32| DropFacts {
        name: format!("drop {key:x}"),
        difficulty: if key == TRICK.0 { 2 } else { 9 },
        requirements: "x".repeat(80),
    };
    let reward = |d: &BoardDrop, value: u32| if d.key == RACE { 2_000 } else { i64::from(value) };
    let reads =
        Reads { explore_menu: true, events: EventReads { now: 0, events_menu: true }, facts: &facts, reward: &reward };
    let table = entries::build(&src, &friends, ANNA, &reads, &mut loc);
    assert_eq!(
        table.iter().map(|e| (e.drop, e.reward, e.new)).collect::<Vec<_>>(),
        [(RACE.0, 2_000, false), (TRICK.0, 900, true)]
    );
    let race = &table[0];
    assert_eq!(race.heading, "TXT_RACE_CHALLENGE_COLON drop 66c699");
    assert!(race.to_beat.starts_with("TXT_TIME_TO_BEAT_COLON ") && race.your_best.is_empty(), "no best of the race");
    assert_eq!(race.difficulty, race.to_beat["TXT_TIME_TO_BEAT_COLON ".len()..]);
    assert_eq!(race.description.len(), 63, "cut to 63 bytes");
    let trick = &table[1];
    assert_eq!((trick.kind, trick.friend, trick.valid), (KIND_EXPLORE, ANNA, true));
    assert_eq!(trick.difficulty, "TXT_DIFFICULTY_HARD");
    assert_eq!(trick.your_best, "TXT_YOUR_BEST_COLON 500");
    assert_eq!(trick.label, "TXT_CHALLENGE");
    let hidden: BTreeSet<u64> = [ANNA].into();
    let shy = FriendSource { hidden: &hidden, ..friends };
    assert!(entries::build(&src, &shy, ANNA, &reads, &mut loc).is_empty());

    assert_eq!(entries::select(&table, 0, 1, 0, 300), Some(Selected { refund: Some(300), selected: 1 }));
    assert_eq!(entries::select(&table, 0, 0, 0, -1), Some(Selected { refund: None, selected: 0 }));
    assert_eq!(entries::select(&table, 5, 0, 0, 0), None, "outside the table");
    let mut locked = table.clone();
    locked[0].valid = false;
    assert_eq!(entries::select(&locked, 0, 1, 0, 0), None, "UI 0xA2 off");
    assert_eq!(entries::start(&table, 1), Some(Start::Explore { drop: TRICK.0, friend: ANNA }));
    assert_eq!(entries::start(&locked, 0), None);
}

#[test]
fn chunk_six_saves_the_time_ring_and_map_and_loads_them_back_with_the_day_bound() {
    let ring: VecDeque<u32> = [4, 5, 6].into();
    let map: BTreeMap<u32, u32> = [(9, 1), (3, 2)].into();
    let chunk = save::save(500_000, &ring, &map, 0xDEAD);
    assert_eq!(
        chunk,
        RecommendChunk {
            online_time: 500_000,
            liked_drops: vec![4, 5, 6],
            gear_likes: vec![(3, 2), (9, 1)],
            unk_skipped: 0xDEAD
        }
    );
    let later = save::load(&chunk, 500_000 + 2 * DAY_S);
    assert_eq!(later, Loaded { since: Since(500_000), ring: ring.clone(), map: map.clone() });
    assert_eq!(save::load(&chunk, 500_000).since, Since(500_000 - DAY_S));
    let long = RecommendChunk {
        online_time: 0,
        liked_drops: (1..=7).collect(),
        gear_likes: vec![(1, 1), (1, 8)],
        unk_skipped: 0,
    };
    let loaded = save::load(&long, 1);
    assert_eq!(loaded.ring, VecDeque::from([3, 4, 5, 6, 7]));
    assert_eq!(loaded.map, BTreeMap::from([(1, 8)]));
    assert_eq!(loaded.since, Since(0), "now below a day: the bound wraps and keeps the time");
}

#[test]
fn chunk_six_round_trips_through_the_likes() {
    use crate::game::fe::recommend::{Likes, gear_key};
    let time = 1_700_000_000;
    let now = time + 3 * DAY_S;
    for chunk in [
        RecommendChunk { online_time: time, liked_drops: Vec::new(), gear_likes: Vec::new(), unk_skipped: 0 },
        RecommendChunk {
            online_time: time,
            liked_drops: vec![7, 8, 9],
            gear_likes: vec![(2, 0), (0xFFFF_FFFF, 5)],
            unk_skipped: 0x1234_5678,
        },
    ] {
        let bytes = chunk.write();
        let parsed = RecommendChunk::parse(&bytes).expect("chunk 6");
        let loaded = save::load(&parsed, now);
        let likes = Likes { drops: loaded.ring, gear: loaded.map };
        let again = save::save(loaded.since.0, &likes.drops, &likes.gear, parsed.unk_skipped);
        assert_eq!(again.write(), bytes);
    }
    let parsed = RecommendChunk { online_time: time, liked_drops: vec![7], gear_likes: Vec::new(), unk_skipped: 0 };
    let loaded = save::load(&parsed, now);
    let mut likes = Likes { drops: loaded.ring, gear: loaded.map };
    likes.like(11, &[1]);
    let next = save::save(now, &likes.drops, &likes.gear, 0);
    assert_eq!((next.online_time, next.liked_drops.as_slice()), (now, [7, 11].as_slice()));
    assert_eq!(next.gear_likes, vec![(gear_key(1).expect("a type"), 1)]);
}

const CUSTOM: u32 = 0x00C0_0000;
const NOW: u32 = 1_800_000_000;

fn live_event(n: u32, left: u32, friends: &[u64]) -> crate::game::liveevents::cache::Entry {
    use crate::game::liveevents::drops::DropHandle;
    use ssx_ridernet_proto::liveevents::EventId;
    let mut e = crate::game::liveevents::cache::Entry::new(EventId::new(n).expect("an event"));
    e.drop = DropHandle { collection: CUSTOM + n, run_time: true, word: 0x77 };
    (e.ends_at, e.pool, e.entry_fee) = (NOW.wrapping_add(left), i64::from(n) * 25_000, 500);
    for &f in friends {
        e.friends.insert(EntityId::new(f).expect("an id"), 1000);
    }
    e
}

fn custom_facts(key: u32) -> DropFacts {
    DropFacts {
        name: format!("drop {key:x}"),
        difficulty: if key == CUSTOM + 3 { 9 } else { 1 },
        requirements: "r".into(),
    }
}

#[test]
fn the_custom_drops_are_the_querys_keys_whose_live_event_is_cached() {
    use super::custom_drops;
    use crate::game::liveevents::cache::EventCache;
    use crate::game::liveevents::drops::DropHandle;
    use ssx_assets::career::DropType;
    let mut cache = EventCache::default();
    cache.entries.extend([live_event(3, 600, &[]), live_event(1, 600, &[]), live_event(7, 600, &[])]);
    let keys = [CUSTOM + 1, CUSTOM + 2, CUSTOM + 3, CUSTOM + 5];
    let lookup = |key: u32| {
        let word = if key == CUSTOM + 5 { 0 } else { 0x77 };
        (DropHandle { collection: key, run_time: true, word }, DropType::Custom)
    };
    assert!(custom_drops(&keys, &cache, &lookup).is_empty(), "no public answer (+0x9C3E9): 0x82414358 finds none");
    cache.answered = true;
    let found: Vec<(u32, u32)> =
        custom_drops(&keys, &cache, &lookup).iter().map(|c| (c.key, c.entry.event.get())).collect();
    assert_eq!(found, [(CUSTOM + 1, 1), (CUSTOM + 3, 3)]);
    let explore = |key: u32| (DropHandle { collection: key, run_time: true, word: 0x77 }, DropType::Explore);
    assert!(custom_drops(&keys, &cache, &explore).is_empty(), "a handle not of UI_DropType 3");
}

#[test]
fn the_custom_events_count_is_the_custom_drops_whose_live_event_holds_the_friend() {
    use super::CustomDrop;
    let (lists, hidden) = (lists(), BTreeSet::new());
    let mut names = Names::default();
    names.rebuild(&lists);
    let friends = FriendSource { lists: &lists, names: &names, hidden: &hidden, controller: 0, own: EntityId::new(ME) };
    let b = Boards::default();
    let none = CountSource { boards: &b, drops: &[], since: 0, customs: &[] };
    assert_eq!(friend_counts(&none, &friends, ANNA), FriendCounts::default());
    let events = [live_event(1, 600, &[ANNA]), live_event(2, 600, &[BEN, ANNA, 300]), live_event(3, 600, &[BEN])];
    let customs: Vec<CustomDrop> = events.iter().map(|e| CustomDrop { key: e.drop.collection, entry: e }).collect();
    let one = CountSource { customs: &customs[..1], ..none };
    assert_eq!((friend_counts(&one, &friends, ANNA).events, friend_counts(&one, &friends, BEN).events), (1, 0));
    let all = CountSource { customs: &customs, ..none };
    assert_eq!(friend_counts(&all, &friends, ANNA), FriendCounts { events: 2, ..FriendCounts::default() });
    assert_eq!(friend_counts(&all, &friends, BEN).events, 2);
    assert_eq!(friend_counts(&all, &friends, 300).events, 1, "an entity off the friend list is counted for its id");
    assert_eq!(friend_counts(&all, &friends, 0).events, 0, "no entity has id 0");
    let tally = super::tally(&all, &friends);
    for id in [ANNA, BEN, 300, ME] {
        assert_eq!(tally.of(id), friend_counts(&all, &friends, id), "entity {id}");
    }
}

#[test]
fn the_clock_text_has_hours_only_from_an_hour_on() {
    use super::entries::clock_text;
    assert_eq!(clock_text(0), "00:00");
    assert_eq!(clock_text(59_999), "00:59");
    assert_eq!(clock_text(61_000), "01:01");
    assert_eq!(clock_text(3_599_999), "59:59");
    assert_eq!(clock_text(3_600_000), "01:00:00");
    assert_eq!(clock_text(36_000_000 + 62_000), "10:01:02");
    assert_eq!(clock_text(u32::MAX), "1193:02:47");
}

#[test]
fn the_table_lists_the_friends_custom_events_by_time_left_before_the_explore_challenges() {
    use super::CustomDrop;
    use super::entries::{KIND_CUSTOM, START_MIN_MS};
    let (lists, hidden) = (lists(), BTreeSet::new());
    let mut names = Names::default();
    names.rebuild(&lists);
    let friends = FriendSource { lists: &lists, names: &names, hidden: &hidden, controller: 0, own: EntityId::new(ME) };
    let b = boards(&[(TRICK, &[(ANNA, 900, 2000, 3)]), (RACE, &[(ANNA, 59_000, 10, -1)])]);
    let ds = drops(Some(500), None);
    let events = [
        live_event(1, 2 * 3600, &[ANNA]),
        live_event(2, 3600, &[BEN]),
        live_event(3, 30, &[ANNA, BEN]),
        live_event(4, 3900, &[ANNA]),
        live_event(5, 4_294_968, &[ANNA]),
        live_event(6, 0, &[ANNA]),
    ];
    let customs: Vec<CustomDrop> = events.iter().map(|e| CustomDrop { key: e.drop.collection, entry: e }).collect();
    let src = CountSource { boards: &b, drops: &ds, since: 1000, customs: &customs };
    let mut loc = Localization::empty(Language::English);
    let reward = |d: &BoardDrop, value: u32| if d.key == RACE { 2_000 } else { i64::from(value) };
    let reads = Reads {
        explore_menu: true,
        events: EventReads { now: NOW, events_menu: true },
        facts: &custom_facts,
        reward: &reward,
    };
    let table = entries::build(&src, &friends, ANNA, &reads, &mut loc);
    assert_eq!(
        table.iter().map(|e| (e.drop, e.kind, e.remaining_ms)).collect::<Vec<_>>(),
        [
            (CUSTOM + 1, KIND_CUSTOM, 7_200_000),
            (CUSTOM + 4, KIND_CUSTOM, 3_900_000),
            (CUSTOM + 3, KIND_CUSTOM, 30_000),
            (CUSTOM + 5, KIND_CUSTOM, 704),
            (CUSTOM + 6, KIND_CUSTOM, 0),
            (RACE.0, KIND_EXPLORE, 0),
            (TRICK.0, KIND_EXPLORE, 0),
        ]
    );
    let e = &table[0];
    assert_eq!(e.heading, format!("TXT_GLOBAL_EVENT_ON drop {:x}", CUSTOM + 1));
    assert_eq!((e.to_beat.as_str(), e.your_best.as_str()), ("", "TXT_LIVEEVENT_EVENT_DURATION"));
    assert_eq!((e.timer.as_str(), e.label.as_str()), ("02:00:00", "TXT_GO_TO_EVENT"));
    assert_eq!(e.reward_text, loc.currency(25_000, true));
    assert!(!e.reward_text.is_empty());
    assert_eq!((e.difficulty.as_str(), e.description.as_str()), ("TXT_DIFFICULTY_MEDIUM", "r"));
    assert_eq!(e.value_text, loc.currency32(500, true));
    assert_eq!((e.friend, e.reward, e.valid, e.new), (ANNA, 25_000, true, true));
    let three = &table[2];
    assert_eq!(
        (three.difficulty.as_str(), three.reward_text.as_str()),
        (three.reward_text.as_str(), &*loc.currency(75_000, true))
    );
    assert!(three.remaining_ms < START_MIN_MS && !three.valid && three.timer == "00:30");
    assert_eq!((table[3].timer.as_str(), table[3].valid), ("00:00", false));
    assert_eq!((table[4].timer.as_str(), table[4].valid), ("TXT_ACTIVITYFEED_GLOBALEVENTENDED", false));
    assert_eq!((table[5].reward, table[6].reward), (2_000, 900));
    let off = Reads { events: EventReads { now: NOW, events_menu: false }, ..reads };
    let table = entries::build(&src, &friends, ANNA, &off, &mut loc);
    assert!(table.iter().all(|e| e.valid == (e.kind == KIND_EXPLORE)));
    let table = entries::build(&src, &friends, BEN, &reads, &mut loc);
    assert_eq!(table.iter().map(|e| (e.drop, e.friend)).collect::<Vec<_>>(), [(CUSTOM + 2, BEN), (CUSTOM + 3, BEN)]);
    assert_eq!(entries::start(&table, 0), Some(Start::Custom { drop: CUSTOM + 2 }));
}

#[test]
fn the_refresh_rewrites_the_custom_entries_and_ends_the_ones_whose_event_is_gone() {
    use super::entries::{Entry, EventReads, KIND_CUSTOM, custom, refresh};
    let mut loc = Localization::empty(Language::English);
    let ended = "The Global Event has ended — this text is longer than sixty-three bytes on purpose";
    loc.add_port_string("TXT_ACTIVITYFEED_GLOBALEVENTENDED", ended).expect("a test string");
    let (one, two) = (live_event(1, 7200, &[ANNA]), live_event(2, 7200, &[ANNA]));
    let reads = EventReads { now: NOW, events_menu: true };
    let mut table = Vec::new();
    for ev in [&one, &two] {
        let mut e = Entry { friend: ANNA, ..Entry::default() };
        custom(&mut e, ev.drop.collection, ev, &custom_facts(ev.drop.collection), reads, &mut loc);
        table.push(e);
    }
    table[0].to_beat = "kept".into();
    let explore = Entry { kind: KIND_EXPLORE, drop: TRICK.0, timer: "x".into(), valid: true, ..Entry::default() };
    table.push(explore.clone());
    let before = table.clone();
    let find = |key: u32| (key == one.drop.collection).then_some(&one);
    let later = EventReads { now: NOW + 3600, events_menu: true };
    refresh(&mut table, &find, &custom_facts, later, &mut loc);
    assert_eq!((table[0].timer.as_str(), table[0].remaining_ms, table[0].valid), ("01:00:00", 3_600_000, true));
    assert_eq!((table[0].to_beat.as_str(), table[0].friend, table[0].kind), ("kept", ANNA, KIND_CUSTOM));
    assert_eq!((table[1].timer.as_str(), table[1].valid), (ended, false));
    assert_eq!(Entry { timer: before[1].timer.clone(), valid: true, ..table[1].clone() }, before[1], "nothing else");
    assert_eq!(table[2], explore);
    let at_end = EventReads { now: NOW + 7200, events_menu: true };
    refresh(&mut table, &find, &custom_facts, at_end, &mut loc);
    assert_eq!((table[0].timer.len(), table[0].valid), (63, false));
    assert!(ended.starts_with(&table[0].timer));
}
