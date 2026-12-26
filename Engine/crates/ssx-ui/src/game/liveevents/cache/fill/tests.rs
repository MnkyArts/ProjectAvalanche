use ssx_assets::career::DropType;
use ssx_assets::career::quick_select::Counter;
use ssx_formats::attrib::fnv1;
use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::liveevents::{EventData, EventId, EventSettings, Network, ScoreId, SortOrder, WinCondition};
use ssx_ridernet_proto::testkit::Scripted;

use super::super::super::Message;
use super::super::super::drops::{self, DropHandle, Records, STATUS_CUSTOM, STATUS_FROM_TEMPLATE, UiDrops, record};
use super::super::{Entry, EventCache, Frame};
use super::{fill, kind_of, sprt_admits};
use crate::game::notifications::Notifications;

fn generated(n: u32) -> u32 {
    fnv1(format!("generated_liveevent_drop_{n:08x}").as_bytes())
}

fn class() -> Records {
    let mut c = Records::default();
    for (key, kind) in [(0x10, 2), (0x20, 4), (0x30, 6)] {
        c.events.push(record(key, 0x100 + key, DropType::Explore, kind, 0));
    }
    c.events.push(record(0x40, 0x140, DropType::Campaign, 6, 0));
    let mut custom = record(0x50, 0x150, DropType::Custom, 0, STATUS_CUSTOM);
    custom.unk_links = [0x70, 0x99, 0x60];
    (custom.goal_body, custom.results_title) = ("source goal".into(), "source results".into());
    c.events.push(custom);
    let mut template = record(0x60, 0x160, DropType::Custom, 6, 0);
    (template.goal_body, template.results_title) = ("template goal".into(), "template results".into());
    c.events.push(template);
    c.own.insert(0x60, [0x8DEC_513D].into());
    c
}

fn data(event: u32, track: u32, score: ScoreId, network: Network) -> EventData {
    EventData {
        event: EventId::new(event).expect("an id"),
        name: String::new(),
        settings: EventSettings::default(),
        win: WinCondition { score, sort: SortOrder::Ascending },
        track: DropKey(track),
        duration_ms: 3_600_000,
        ride_cost: 0,
        entry_fee: 0,
        unk_matt: 0,
        presentation: "p".into(),
        max_gear_level: 0,
        network,
        pool: 0,
        players: 1,
        ends_at: 5_000,
        countdown_speed: None,
        h2h_members: None,
    }
}

fn run(cache: &mut EventCache, class: &mut Records, e: &mut Entry, d: &EventData) -> Vec<Message> {
    let (mut online, mut messages, notifications) = (Scripted::new(), Vec::new(), Notifications::default());
    let mut f = Frame {
        online: &mut online,
        now: 1_000,
        dt: 0.0,
        clock_ms: 0,
        messages: &mut messages,
        notifications: &notifications,
        drops: class,
    };
    let (_, mut g) = cache.split();
    fill(&mut g, e, &mut f, d);
    messages
}

fn tick(cache: &mut EventCache, class: &mut Records) {
    let (mut online, mut messages, notifications) = (Scripted::new(), Vec::new(), Notifications::default());
    let mut f = Frame {
        online: &mut online,
        now: 1_000,
        dt: 0.0,
        clock_ms: 0,
        messages: &mut messages,
        notifications: &notifications,
        drops: class,
    };
    cache.tick(&mut f);
}

fn public(event: u32) -> Entry {
    Entry::new(EventId::new(event).expect("an id"))
}

#[test]
fn the_kind_by_scid_and_the_sprt_test() {
    assert_eq!([0, 1, 2, 3, u32::MAX].map(kind_of), [6, 2, 4, 0xA, 0xA]);
    assert!(sprt_admits(0, 0) && sprt_admits(1, 0) && !sprt_admits(2, 0));
    assert!(sprt_admits(3, 2) && !sprt_admits(4, 2));
    assert!(!sprt_admits(u32::MAX, 2) && !sprt_admits(u32::MAX, u8::MAX), "0xFFFFFFFF passes for no DEGS");
}

#[test]
fn the_first_fill_builds_the_map_and_a_public_event_takes_its_node() {
    let (mut cache, mut c) = (EventCache::default(), class());
    let explore: Vec<u32> =
        c.order().into_iter().filter(|&k| c.record(k).is_some_and(|r| r.drop_type == DropType::Explore)).collect();
    assert_eq!(explore.len(), 3);
    let mut e = public(7);
    let messages = run(&mut cache, &mut c, &mut e, &data(7, 0x20, ScoreId::Time, Network::Everyone));
    assert!(cache.built);
    let made: Vec<(u32, u32)> = explore.iter().enumerate().map(|(i, &k)| (k, generated(i as u32 + 1))).collect();
    let node_of = |k: u32| made.iter().find(|m| m.0 == k).map(|m| m.1).expect("made");
    assert_eq!(*c.counter(), Counter(4), "three tries");
    assert_eq!(e.drop, DropHandle { collection: node_of(0x20), run_time: true, word: 0x120 });
    let r = c.record(node_of(0x20)).expect("the generated drop");
    assert_eq!((r.drop_type, r.event_type, r.custom_status), (DropType::Custom, 6, 0), "SCID 0: kind 6");
    let mut left: Vec<u32> = cache.map.keys().copied().collect();
    left.sort();
    assert_eq!(left, [0x10, 0x30], "the node erased");
    for k in [0x10, 0x30] {
        let r = c.record(node_of(k)).expect("a node's drop");
        assert_eq!((r.drop_type, r.event_type), (DropType::Custom, c.record(k).map_or(-1, |s| s.event_type)));
    }
    assert_eq!(messages, [Message::EntryFilled { track: DropKey(0x20), event: e.event }]);
    let messages = run(&mut cache, &mut c, &mut e, &data(7, 0x20, ScoreId::Views, Network::Everyone));
    assert_eq!((e.drop.collection, *c.counter()), (node_of(0x20), Counter(4)));
    assert_eq!(messages.len(), 1);
}

#[test]
fn a_track_without_a_drop_or_a_node_ends_the_entry() {
    let (mut cache, mut c) = (EventCache::default(), class());
    let mut e = public(8);
    assert!(run(&mut cache, &mut c, &mut e, &data(8, 0x99, ScoreId::Time, Network::Everyone)).is_empty());
    assert_eq!((e.ends_at, e.track, cache.built, e.drop.valid()), (0, DropKey(0x99), true, false));
    let mut e = public(9);
    let messages = run(&mut cache, &mut c, &mut e, &data(9, 0x40, ScoreId::Time, Network::Everyone));
    assert_eq!((e.ends_at, e.drop.valid()), (0, false));
    assert_eq!(messages, [Message::EntryFilled { track: DropKey(0x40), event: e.event }]);
}

#[test]
fn a_custom_drop_is_generated_from_its_template() {
    let (mut cache, mut c) = (EventCache::default(), class());
    let mut e = public(10);
    e.unk_sprt = 3;
    run(&mut cache, &mut c, &mut e, &data(10, 0x50, ScoreId::Time, Network::Everyone));
    assert_eq!(e.drop, DropHandle { collection: generated(4), run_time: true, word: 0x160 });
    let r = c.record(generated(4)).expect("made").clone();
    assert_eq!((r.drop_type, r.event_type, r.custom_status), (DropType::Custom, 6, STATUS_FROM_TEMPLATE));
    assert_eq!((r.results_title.as_str(), r.goal_body.as_str()), ("template results", "source goal"));
    assert_eq!(
        (r.hud_title.as_str(), r.hud_body.as_str()),
        ("TXT_DROP_GOAL_TITLE_EXP_148", "TXT_DROP_GOAL_BODY_EXP_148")
    );
    assert_eq!(cache.map.len(), 3, "the map path not taken");
    let mut e = public(11);
    e.unk_sprt = 1;
    run(&mut cache, &mut c, &mut e, &data(11, 0x50, ScoreId::Views, Network::Friends));
    assert_eq!(e.drop, DropHandle { collection: generated(5), run_time: true, word: 0x150 });
    let r = c.record(generated(5)).expect("made").clone();
    assert_eq!((r.drop_type, r.event_type, r.custom_status, r.drop), (DropType::Custom, 2, STATUS_FROM_TEMPLATE, 0));
    assert_eq!((r.results_title.as_str(), r.goal_body.as_str()), ("source results", "source goal"));
    let mut e = public(12);
    let messages = run(&mut cache, &mut c, &mut e, &data(12, 0x50, ScoreId::Time, Network::Everyone));
    assert_eq!((e.drop.valid(), e.ends_at, *c.counter()), (false, 5_000, Counter(6)), "SPRT 0xFFFFFFFF");
    assert_eq!(messages, [Message::EntryFilled { track: DropKey(0x50), event: e.event }]);
}

#[test]
fn the_created_event_returns_its_generated_drop() {
    let (mut cache, mut c) = (EventCache::default(), class());
    let (mut online, mut messages, notifications) = (Scripted::new(), Vec::new(), Notifications::default());
    let mut f = Frame {
        online: &mut online,
        now: 1_000,
        dt: 0.0,
        clock_ms: 0,
        messages: &mut messages,
        notifications: &notifications,
        drops: &mut c,
    };
    let key = cache.insert_created(&mut f, &data(13, 0x50, ScoreId::Descended, Network::Friends), true);
    assert_eq!(key, generated(4));
    assert_eq!(cache.insert_created(&mut f, &data(14, 0x99, ScoreId::Time, Network::Friends), true), 0);
    let r = c.record(key).expect("made");
    assert_eq!((r.event_type, r.hud_title.as_str()), (4, "TXT_DROP_GOAL_TITLE_EXP_150"));
}

#[test]
fn the_entry_of_a_generated_drop() {
    let (mut cache, mut c) = (EventCache::default(), class());
    let mut e = public(15);
    e.unk_sprt = 0;
    run(&mut cache, &mut c, &mut e, &data(15, 0x50, ScoreId::Time, Network::Friends));
    cache.entries.push(e);
    let handle = c.lookup(generated(4));
    assert!(handle.valid());
    assert!(cache.generated_entry(&handle, DropType::Custom).is_none(), "no public answer yet");
    cache.answered = true;
    assert_eq!(cache.generated_entry(&handle, DropType::Custom).map(|e| e.event.get()), Some(15));
    assert!(cache.generated_entry(&handle, DropType::Explore).is_none(), "UI_DropType 0");
    assert!(cache.generated_entry(&c.lookup(0x50), DropType::Custom).is_none(), "the source is no entry's drop");
    assert!(cache.generated_entry(&DropHandle::default(), DropType::Custom).is_none(), "not valid");
}

#[test]
fn an_ended_entry_hands_its_drop_to_the_map_or_frees_it() {
    let (mut cache, mut c) = (EventCache::default(), class());
    let mut taken = public(16);
    run(&mut cache, &mut c, &mut taken, &data(16, 0x20, ScoreId::Views, Network::Everyone));
    let node = taken.drop;
    let mut custom = public(17);
    custom.unk_sprt = 0;
    run(&mut cache, &mut c, &mut custom, &data(17, 0x50, ScoreId::Time, Network::Friends));
    let made = custom.drop.collection;
    (taken.ends_at, custom.ends_at) = (0, 0);
    cache.entries.extend([taken, custom]);
    tick(&mut cache, &mut c);
    assert!(cache.entries.is_empty());
    assert_eq!(cache.map.get(&0x20), Some(&node), "the node back under its TRCK");
    assert!(c.record(made).is_none() && !cache.generated.refs.contains_key(&made), "status 2: freed");
    assert!(!cache.map.contains_key(&0x50));
    let mut again = public(18);
    run(&mut cache, &mut c, &mut again, &data(18, 0x30, ScoreId::Time, Network::Everyone));
    cache.entries.push(again);
    let before = cache.map.len();
    cache.reset(&mut c);
    assert!(cache.entries.is_empty() && cache.built);
    assert_eq!(cache.map.len(), before + 1);
    assert_eq!(cache.generated.refs.values().copied().collect::<Vec<_>>(), [1; 3], "one reference per node");
}

#[test]
fn a_rewrite_keeps_the_collection_and_the_counter_wraps() {
    let mut c = class();
    let mut store = drops::GeneratedDrops::default();
    *c.counter() = Counter(u32::MAX);
    let source = c.lookup(0x10);
    let mut out = DropHandle::default();
    assert_eq!(drops::make(&mut c, &mut store, &mut out, drops::NAME, &source, 2), None);
    assert_eq!((out.collection, *c.counter()), (generated(u32::MAX), Counter(0)));
    let first = out.collection;
    let other = c.lookup(0x30);
    assert_eq!(drops::make(&mut c, &mut store, &mut out, drops::NAME, &other, 6), None);
    assert_eq!((out.collection, *c.counter()), (first, Counter(1)), "kept; one try taken");
    let r = c.record(first).expect("rewritten");
    assert_eq!((r.event_type, r.drop, out.word), (6, 0x130, 0x130));
    assert_eq!(store.refs.get(&first), Some(&1));
}

fn ridden() -> Records {
    use ssx_assets::career::generated;
    use ssx_physics::event::{EventType, FIELD_UI_DROP_SCRIPTS};
    let mut c = class();
    for e in c.events.clone() {
        let mut r = generated::blank(e.key);
        r.name = format!("drop_{:x}", e.key);
        r.drop_key = e.drop;
        r.event_type = EventType::from_raw(e.event_type as u32);
        r.kind = match e.drop_type {
            DropType::Explore => 0,
            DropType::Campaign => 1,
            _ => 3,
        };
        r.title = Some(format!("TITLE_{:x}", e.key));
        r.scripts = vec![format!("scripts_{:x}.lua", e.key)];
        r.goal = Some(i64::from(e.key));
        c.rides.insert(e.key, r);
    }
    let source = c.rides.get_mut(&0x50).expect("the source");
    (source.avalanche_scripts, source.places) = (vec!["avalanche_50.lua".into()], Some(2));
    c.own.get_mut(&0x60).expect("the template's own").insert(FIELD_UI_DROP_SCRIPTS);
    c
}

#[test]
fn a_generated_drop_is_ridden_by_the_record_the_maker_left() {
    use ssx_assets::career::generated::SetupFields;
    use ssx_physics::event::EventType;
    let (mut cache, mut c) = (EventCache::default(), ridden());
    c.events.iter_mut().find(|e| e.key == 0x50).expect("the source").helicopter = 0x0EE1;
    let mut e = public(20);
    e.unk_sprt = 0;
    run(&mut cache, &mut c, &mut e, &data(20, 0x50, ScoreId::Time, Network::Friends));
    let key = e.drop.collection;
    let r = cache.generated.records.get(&key).expect("its ride record").clone();
    assert_eq!((r.key, r.name.as_str(), r.drop_key, r.kind), (key, "drop_60", 0x160, 3));
    assert_eq!((r.event_type, r.title.as_deref()), (Some(EventType::RaceGhosts), Some("TXT_DROP_GOAL_TITLE_EXP_148")));
    assert_eq!(r.body.as_deref(), Some("TXT_DROP_GOAL_BODY_EXP_148"));
    assert_eq!(r.scripts, ["scripts_60.lua"], "the template's own");
    assert_eq!(r.avalanche_scripts, ["avalanche_50.lua"], "the source's");
    assert_eq!((r.places, r.goal), (Some(2), Some(0x50)), "the source's");
    let career = ssx_assets::career::CareerDb { runtime_events: c.runtime.clone(), ..Default::default() };
    let launch = cache.generated.launch(key, &career).expect("a generated drop's launch");
    assert_eq!((launch.record, launch.setup), (r, SetupFields { helicopter: 0x0EE1, peak: 0 }));
    assert!(cache.generated.launch(0x50, &career).is_none(), "a vault drop's launch carries none");
    let mut taken = public(21);
    run(&mut cache, &mut c, &mut taken, &data(21, 0x20, ScoreId::Views, Network::Everyone));
    let r = cache.generated.records.get(&taken.drop.collection).expect("the node's ride record");
    assert_eq!(
        (r.name.as_str(), r.drop_key, r.kind, r.event_type),
        ("drop_20", 0x120, 3, Some(EventType::TrickGhosts))
    );
    assert_eq!((r.scripts.clone(), r.goal), (vec!["scripts_20.lua".to_string()], Some(0x20)), "the source's");
    e.ends_at = 0;
    cache.entries.push(e);
    tick(&mut cache, &mut c);
    assert!(!cache.generated.records.contains_key(&key));
}
