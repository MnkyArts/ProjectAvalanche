use ssx_assets::career::profile::DropState;
use ssx_assets::career::{CareerDb, DropType, Peak, Range};

use super::{DropDb, DropIn, Live, Word, controller_rebuild, live, raw_drop_type, words};
use crate::game::fe::flow::LevelStart;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::drops::record;
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

const RANGE: u32 = 0x70;
const PEAK: u32 = 0x60;
const PEAK_RANGE: u32 = 0x71;
const PEAK_NO_RANGE: u32 = 0x61;

fn peak(key: u32, range: u32) -> Peak {
    Peak {
        key,
        name: String::new(),
        range,
        title: String::new(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 0,
        unk_flag: false,
        unk_floats: [0.0; 3],
    }
}

fn range(key: u32) -> Range {
    Range { key, name: String::new(), title: String::new(), movie: String::new(), unk_index: 0, selectable: true }
}

fn career(drops: &[(u32, u32, DropType, i64)]) -> CareerDb {
    let mut c = CareerDb {
        ranges: vec![range(RANGE), range(PEAK_RANGE)],
        peaks: vec![peak(PEAK, RANGE), peak(PEAK_RANGE, RANGE), peak(PEAK_NO_RANGE, 0)],
        ..Default::default()
    };
    for &(key, peak, t, event_type) in drops {
        let mut e = record(key, 9, t, event_type, 0);
        e.peak_ref = peak;
        c.events.push(e);
    }
    c
}

#[test]
fn the_record_words_follow_the_event_and_drop_types() {
    use Word::{Frame, Set};
    let base = [0x18, 0x18, 0x18, 0x4D, 0x4D, 0x7D, 0x7D, 0x7D, 0x15];
    for (event_type, b) in base.into_iter().enumerate() {
        let t = event_type as i64;
        assert_eq!(words(0, t), (Set(0x19), Set(b | 2)), "Explore {t}");
        assert_eq!(words(1, t), (Set(0x15), Set(b | 2)), "World Tour {t}");
        assert_eq!(words(2, t), (Set(0x11), Set(0)), "type 2 {t}");
        assert_eq!(words(3, t), (Set(0x11), Set(b | 0x80)), "type 3 {t}");
        assert_eq!(words(4, t), (Frame, Set(b)), "type 4 {t}");
    }
    assert_eq!([2, 4, 6].map(|k| words(3, k).1), [Set(0x98), Set(0xCD), Set(0xFD)]);
    for t in [9, 10, -1, i64::from(u32::MAX) + 1] {
        assert_eq!(words(3, t), (Set(0x11), Frame), "{t}");
        assert_eq!(words(0, t).1, Frame, "{t}");
        assert_eq!(words(2, t).1, Set(0), "{t}");
    }
}

#[test]
fn the_rebuild_keeps_a_drop_whose_peak_has_a_range() {
    let d = |key, peak, drop_type| DropIn { key, peak, drop_type, event_type: 6 };
    let db = DropDb::build(
        [(PEAK, RANGE), (PEAK_NO_RANGE, 0)],
        [d(1, PEAK, 0), d(2, PEAK, -1), d(3, 0, 0), d(4, PEAK_NO_RANGE, 0), d(5, 0xEEEE, 3), d(6, PEAK, 3)],
    );
    assert_eq!(db.len(), 2);
    assert_eq!(db.record(1).map(|r| (r.peak, r.w4c)), Some((PEAK, Word::Set(0x7F))));
    assert_eq!(db.record(6).map(|r| (r.w48, r.w4c)), Some((Word::Set(0x11), Word::Set(0xFD))));
    for k in 2..=5 {
        assert!(db.record(k).is_none(), "{k}");
    }
    assert_eq!(raw_drop_type(DropType::None), -1);
}

#[test]
fn a_generated_drop_has_its_record_after_the_rebuild() {
    let mut c = career(&[(0x10, PEAK, DropType::Explore, 0)]);
    let before = DropDb::of(&c);
    let mut g = record(0x20, 9, DropType::Custom, 4, 0);
    g.peak_ref = PEAK;
    c.runtime_events.push(g);
    assert!(before.record(0x20).is_none(), "made after the last rebuild");
    let after = DropDb::of(&c);
    assert_eq!(after.record(0x20).map(|r| r.w4c), Some(Word::Set(0xCD)));
    assert_eq!(after.record(0x10).map(|r| r.w4c), Some(Word::Set(0x1A)));
}

#[test]
fn the_query_walks_the_records_by_the_drops_type_now() {
    let mut c = career(&[
        (0x33, PEAK, DropType::Custom, 2),
        (0x31, PEAK, DropType::Custom, 6),
        (0x32, PEAK, DropType::Explore, 0),
        (0x34, PEAK_NO_RANGE, DropType::Custom, 2),
        (0x35, PEAK, DropType::Custom, 2),
    ]);
    let mut g = record(0x30, 9, DropType::Custom, 6, 0);
    g.peak_ref = PEAK;
    c.runtime_events.push(g);
    let db = DropDb::of(&c);
    assert_eq!(db.query_career(&c, 3), [0x30, 0x31, 0x33, 0x35]);
    assert_eq!(db.query_career(&c, 0), [0x32]);
    assert_eq!(db.query_career(&c, 4), [0x30, 0x31, 0x32, 0x33, 0x35]);
    c.runtime_events.clear();
    if let Some(e) = c.events.iter_mut().find(|e| e.key == 0x35) {
        e.drop = 0;
    }
    assert_eq!(db.query_career(&c, 3), [0x31, 0x33]);
    assert!(DropDb::default().query(3, |_| Some(3)).is_empty());
}

#[test]
fn the_hud_test_reads_the_record_of_a_drop_on_a_ranges_key() {
    let mut c = career(&[
        (0x40, PEAK, DropType::Custom, 6),
        (0x41, PEAK_RANGE, DropType::Custom, 2),
        (0x42, PEAK_RANGE, DropType::Explore, 10),
        (0x43, RANGE, DropType::Custom, 2),
    ]);
    let db = DropDb::of(&c);
    assert_eq!(live(&db, &c, 0), Live::No);
    assert_eq!(live(&db, &c, 0x40), Live::No, "a peak's key");
    assert_eq!(live(&db, &c, 0x99), Live::No, "no such drop");
    assert_eq!(live(&db, &c, 0x41), Live::Flags(0x98));
    assert_eq!(live(&db, &c, 0x42), Live::Undetermined, "UI_EventType 10: +0x4C not stored");
    assert_eq!(live(&db, &c, 0x43), Live::Undetermined, "a range that is no peak: no record");
    let mut g = record(0x44, 9, DropType::Custom, 4, 0);
    g.peak_ref = PEAK_RANGE;
    c.runtime_events.push(g);
    assert_eq!(live(&db, &c, 0x44), Live::Undetermined);
    assert_eq!(live(&DropDb::of(&c), &c, 0x44), Live::Flags(0xCD));
}

#[test]
fn the_controller_rebuild_unlocks_the_flagged_drops() {
    let mut c = career(&[(0x50, PEAK, DropType::Campaign, 0), (0x51, PEAK, DropType::Campaign, 6)]);
    for e in &mut c.events {
        e.unk_89d02fa4 = e.key == 0x51;
    }
    let mut fe = FrontEnd::without_data(c);
    let mut g = record(0x52, 9, DropType::Custom, 2, 0);
    g.peak_ref = PEAK;
    fe.career.runtime_events.push(g);
    let cache = crate::game::liveevents::cache::EventCache::default();
    assert_eq!(controller_rebuild(&mut fe, &cache), None, "no entity yet");
    assert!(fe.drop_db.record(0x52).is_none());
    assert_eq!(fe.profile.drop_state(0x51), DropState::Locked);
    fe.scene_made = true;
    assert_eq!(controller_rebuild(&mut fe, &cache), Some(1));
    assert_eq!(fe.drop_db.record(0x52).map(|r| r.w4c), Some(Word::Set(0x98)));
    assert_eq!(fe.profile.drop_state(0x51), DropState::Unlocked);
    assert_eq!(fe.profile.drop_state(0x50), DropState::Locked, "not flagged");
}

const FLAGGED: u32 = 0x51;
const UNFLAGGED: u32 = 0x50;
const GENERATED: u32 = 0x52;

fn flagged_front_end() -> FrontEnd {
    let mut c = career(&[(UNFLAGGED, PEAK, DropType::Campaign, 0), (FLAGGED, PEAK, DropType::Campaign, 6)]);
    for e in &mut c.events {
        e.unk_89d02fa4 = e.key == FLAGGED;
    }
    let mut fe = FrontEnd::without_data(c);
    let mut g = record(GENERATED, 9, DropType::Custom, 2, 0);
    g.peak_ref = PEAK;
    fe.career.runtime_events.push(g);
    fe
}

fn update(fe: &mut FrontEnd, values: &mut UiValues) {
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let mut live = crate::game::liveevents::LiveEvents::default();
    crate::game::signin::glue::game_frame(&mut live, Some(&mut *fe), &mut ridernet, values, &mut loc, 1.0 / 30.0);
    let mut cache = EventCache::default();
    let mut env = FeEnv {
        values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (&mut cache, 0),
        geocache: &crate::game::geocache::GeoCache::new(0),
    };
    fe.update(&mut env, 1.0 / 30.0);
}

fn posts(fe: &FrontEnd) -> usize {
    fe.log.iter().filter(|l| l.contains("+0x1FD8 (0x823993CC): message 0xE8A4902F")).count()
}

#[test]
fn the_sign_in_jobs_callback_posts_at_the_next_meta_update() {
    let mut fe = flagged_front_end();
    let mut v = UiValues::new();
    fe.savemgr.sign_in_lead_done(0);
    let mut updates = 0;
    while !fe.scene_made {
        assert!(updates < 16, "the sign-in job's callback did not run");
        update(&mut fe, &mut v);
        updates += 1;
    }
    assert!(fe.drop_db_post_due);
    assert_eq!(posts(&fe), 0);
    assert!(fe.log.iter().any(|l| l.contains("the check's drop database step")), "{:?}", fe.log);
    assert!(fe.drop_db.record(GENERATED).is_some(), "the check's state 8 (0x823F4470) rebuilt it");
    assert_eq!(fe.profile.drop_state(FLAGGED), DropState::Locked, "0x823F4470 runs no unlock pass");
    let mut made = record(0x54, 9, DropType::Custom, 2, 0);
    made.peak_ref = PEAK;
    fe.career.runtime_events.push(made);
    update(&mut fe, &mut v);
    assert!(!fe.drop_db_post_due);
    assert_eq!(posts(&fe), 1);
    assert_eq!(fe.drop_db.record(GENERATED).map(|r| r.w4c), Some(Word::Set(0x98)));
    assert_eq!(fe.drop_db.record(0x54).map(|r| r.w4c), Some(Word::Set(0x98)));
    assert_eq!(fe.profile.drop_state(FLAGGED), DropState::Unlocked);
    assert_eq!(fe.profile.drop_state(UNFLAGGED), DropState::Locked, "not flagged");
    fe.profile.drop_states.remove(&FLAGGED);
    let mut late = record(0x53, 9, DropType::Custom, 2, 0);
    late.peak_ref = PEAK;
    fe.career.runtime_events.push(late);
    update(&mut fe, &mut v);
    assert_eq!(posts(&fe), 1);
    assert!(fe.drop_db.record(0x53).is_none());
    assert_eq!(fe.profile.drop_state(FLAGGED), DropState::Locked);
}

#[test]
fn the_post_comes_on_every_path_of_the_level_start_block() {
    for streamed in [true, false] {
        let mut fe = flagged_front_end();
        let mut v = UiValues::new();
        fe.scene_made = true;
        fe.drop_db_post_due = true;
        fe.level_start = LevelStart { set_up: true, due: true, streamed, ..LevelStart::default() };
        update(&mut fe, &mut v);
        assert_eq!(posts(&fe), 1, "streamed {streamed}");
        assert!(!fe.drop_db_post_due);
        assert_eq!(fe.profile.drop_state(FLAGGED), DropState::Unlocked);
        assert!(fe.drop_db.record(GENERATED).is_some());
        assert_eq!(fe.level_start.due, !streamed);
        let started = fe.game_actions.iter().any(|(a, _)| a == "A_GameGameplayStarted");
        assert_eq!(started, streamed);
        let at = |what: &str| fe.log.iter().position(|l| l.contains(what));
        let (post, arm) = (at("+0x1FD8 (0x823993CC)"), at("the level's start armed (0x824691E8)"));
        assert!(post.is_some());
        assert_eq!(arm.is_some(), streamed);
        assert!(arm.is_none_or(|a| Some(a) < post), "the start block (0x823993C4), then the post (0x823993C8)");
    }
}

fn globe_data() -> ssx_assets::career::globe::GlobeData {
    use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView};
    GlobeData {
        ranges: vec![RangeView { key: RANGE, midground_scale: [0.001; 3], drop_scale: 1.0, ..Default::default() }],
        peaks: vec![PeakView { key: PEAK, range: RANGE, ..Default::default() }],
        drops: vec![DropView { key: 0x50, peak: PEAK, drop_type: 1, ..Default::default() }],
        range_keys: [RANGE].into(),
        ..Default::default()
    }
}

fn cache_on(drop: u32) -> EventCache {
    use crate::game::liveevents::cache::Entry;
    use crate::game::liveevents::drops::DropHandle;
    use ssx_ridernet_proto::liveevents::{EventId, GetPresentationInformation, Presentation};
    let mut cache = EventCache::default();
    let mut e = Entry::new(EventId::new(31).expect("an id"));
    e.drop = DropHandle { collection: drop, run_time: true, word: 9 };
    e.presentation = "pres".into();
    cache.entries.push(e);
    cache.answered = true;
    let mut online = ssx_ridernet_proto::testkit::Scripted::new();
    let answer = Presentation { id: "pres".into(), icon: "icon.png".into(), billboard: "bb.png".into() };
    online.answer::<GetPresentationInformation>(&answer, 0).expect("scripted");
    cache.presentations.ask(&mut online, "pres");
    assert!(cache.presentations.poll(&mut online, std::iter::empty()));
    cache
}

#[test]
fn a_rebuild_after_a_live_event_s_drop_arrives_gives_it_a_node_and_the_names() {
    let mut fe = FrontEnd::without_data(career(&[(0x50, PEAK, DropType::Campaign, 0)]));
    fe.globe_scene = Some(crate::game::fe::globe::scene::GlobeScene::new(globe_data()));
    fe.scene_made = true;
    let nodes = |fe: &FrontEnd| fe.globe_scene.as_ref().map(|s| s.nodes.clone()).expect("the scene");
    let offline = EventCache::default();
    assert_eq!(controller_rebuild(&mut fe, &offline), Some(0));
    assert!(nodes(&fe).drops.contains_key(&0x50) && nodes(&fe).ranges[&RANGE].icon.is_empty());
    let mut g = record(0x52, 9, DropType::Custom, 2, 2);
    g.peak_ref = PEAK;
    fe.career.runtime_events.push(g);
    assert!(!nodes(&fe).drops.contains_key(&0x52), "no node before the rebuild");
    let cache = cache_on(0x52);
    let message = crate::game::liveevents::Message::DataChanged;
    assert!(super::live_message(&mut fe, &cache, &message));
    let map = nodes(&fe);
    assert_eq!(map.drops.get(&0x52).map(|d| (d.peak, d.drop_type, d.custom_status)), Some((PEAK, 3, 2)));
    assert_eq!((map.ranges[&RANGE].icon.as_str(), map.peaks[&PEAK].icon.as_str()), ("icon.png", "icon.png"));
    assert_eq!(fe.drop_db.record(0x52).map(|r| r.peak), Some(PEAK));
    let scene = fe.globe_scene.as_mut().expect("the scene");
    scene.set_widescreen(false);
    assert_eq!(scene.nodes.peaks[&PEAK].icon, "icon.png");
    assert!(scene.nodes.drops.contains_key(&0x52));
}
