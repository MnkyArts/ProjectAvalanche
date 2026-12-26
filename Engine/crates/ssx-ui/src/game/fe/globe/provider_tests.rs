use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView};
use ssx_assets::career::profile::DropState;
use ssx_assets::career::{CareerDb, DropType, Peak, Range};

use super::scene::GlobeEntry;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::drops::record;
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

const RANGE: u32 = 0x70;
const CLOSED: u32 = 0x71;
const PEAK: u32 = 0x60;
const OTHER_PEAK: u32 = 0x61;
const SEED: u32 = 0x0063_0001;
const CUSTOM: u32 = 0x0063_0002;
const TOUR_LOCKED: u32 = 0x0063_0003;
const TOUR_OPEN: u32 = 0x0063_0004;
const TOUR_DONE: u32 = 0x0063_0005;
const EXPLORE: u32 = 0x0063_0006;
const GONE: u32 = 0x0063_0009;

fn range(key: u32) -> Range {
    Range { key, name: String::new(), title: String::new(), movie: String::new(), unk_index: 0, selectable: true }
}

fn peak(key: u32) -> Peak {
    Peak {
        key,
        name: String::new(),
        range: RANGE,
        title: String::new(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 0,
        unk_flag: false,
        unk_floats: [0.0; 3],
    }
}

fn drop(key: u32, drop_type: DropType, status: i64) -> ssx_assets::career::Event {
    let mut e = record(key, 9, drop_type, 3, status);
    e.peak_ref = PEAK;
    e
}

fn front_end() -> FrontEnd {
    let career = CareerDb {
        ranges: vec![range(RANGE), range(CLOSED)],
        peaks: vec![peak(PEAK), peak(OTHER_PEAK)],
        events: vec![
            drop(SEED, DropType::Custom, 1),
            drop(CUSTOM, DropType::Custom, 2),
            drop(TOUR_LOCKED, DropType::Campaign, 0),
            drop(TOUR_OPEN, DropType::Campaign, 0),
            drop(TOUR_DONE, DropType::Campaign, 0),
            drop(EXPLORE, DropType::Explore, 0),
            drop(crate::game::fe::menu::GROUND_TUTORIAL, DropType::Campaign, 0),
        ],
        ..Default::default()
    };
    let mut fe = FrontEnd::without_data(career);
    fe.profile.drop_states.extend([(TOUR_OPEN, DropState::Unlocked), (TOUR_DONE, DropState::Completed)]);
    fe.profile.range_modes.insert(RANGE, [RANGE, 0, 2, 0, 1]);
    fe.profile.campaign_globe.peak_drop.insert(PEAK, TOUR_OPEN);
    fe
}

fn entry(kind: i32, key: u32) -> GlobeEntry {
    GlobeEntry { kind, key, selectable: true, ..GlobeEntry::default() }
}

fn word(fe: &mut FrontEnd, mode: i64, e: &GlobeEntry) -> u32 {
    fe.game_mode = mode;
    super::entry_word(fe, e)
}

#[test]
fn the_builder_s_word_by_mode_and_kind() {
    let mut fe = front_end();
    for mode in [0, 1, 2, 3] {
        assert_eq!(word(&mut fe, mode, &entry(0, 0)), 1, "kind 0, mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(2, PEAK)), 1, "a peak, mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(4, 0)), 3, "kind 4, mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(-1, 0)), 3, "kind −1 (unsigned above 3), mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(3, GONE)), 0, "no handle, mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(3, SEED)), 1, "the custom seed, mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(3, CUSTOM)), 1, "a custom event, mode {mode}");
        assert_eq!(word(&mut fe, mode, &entry(3, EXPLORE)), 1, "an Explore drop, mode {mode}");
        let tour = [TOUR_LOCKED, TOUR_OPEN, TOUR_DONE].map(|k| word(&mut fe, mode, &entry(3, k)));
        assert_eq!(tour, [0, 1, 2], "World Tour drops, mode {mode}");
    }
    let ranges = [0, 1, 2, 3].map(|mode| word(&mut fe, mode, &entry(1, RANGE)));
    assert_eq!(ranges, [0, 2, 1, 1], "the range's words; free ride 1");
    assert_eq!([0, 1, 2, 3].map(|mode| word(&mut fe, mode, &entry(1, CLOSED))), [0, 0, 1, 0], "no record");
    let store = GlobeEntry { content: 5, ..entry(1, CLOSED) };
    assert_eq!([0, 1, 2, 3].map(|mode| word(&mut fe, mode, &store)), [1, 0, 1, 1], "a content id above 0");
}

#[test]
fn the_published_selectable_is_the_entry_s_flag_and_its_word() {
    let mut fe = front_end();
    fe.game_mode = 3;
    let selectable = |fe: &FrontEnd, e: GlobeEntry| super::published_selectable(fe, &e);
    assert!(selectable(&fe, entry(3, SEED)), "the custom seed in mode 3");
    assert!(!selectable(&fe, GlobeEntry { selectable: false, ..entry(3, SEED) }), "its record not selectable");
    assert!(selectable(&fe, entry(3, TOUR_DONE)), "the word 2");
    assert!(!selectable(&fe, entry(3, TOUR_LOCKED)) && !selectable(&fe, entry(3, GONE)), "the word 0");
    assert!(!selectable(&fe, entry(1, CLOSED)) && selectable(&fe, entry(1, RANGE)), "a range's word");
    assert!(!selectable(&fe, entry(5, 0)), "the word 3");
}

#[test]
fn the_select_gate() {
    let mut fe = front_end();
    for mode in [0, 2, 3] {
        fe.game_mode = mode;
        assert!([SEED, TOUR_LOCKED, GONE, OTHER_PEAK, 0].iter().all(|&n| super::select::select_gate(&fe, n)));
    }
    fe.game_mode = 1;
    let gate = |fe: &FrontEnd, n: u32| super::select::select_gate(fe, n);
    assert!(gate(&fe, TOUR_OPEN) && gate(&fe, TOUR_DONE) && gate(&fe, EXPLORE), "the words 1 and 2");
    assert!(!gate(&fe, TOUR_LOCKED), "the word 0");
    assert!(gate(&fe, PEAK) && !gate(&fe, OTHER_PEAK), "the campaign's peak");
    assert!(gate(&fe, RANGE) && gate(&fe, CLOSED), "a range");
    assert!(!gate(&fe, GONE), "nothing");
}

fn with_env(fe: &mut FrontEnd, values: &mut UiValues, f: impl FnOnce(&mut FrontEnd, &mut FeEnv)) -> Vec<String> {
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let mut cache = EventCache::default();
    let geocache = crate::game::geocache::GeoCache::new(0);
    let mut env = FeEnv {
        values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (&mut cache, 0),
        geocache: &geocache,
    };
    f(fe, &mut env);
    nav
}

fn on_drop_screen(mode: i64, focus: u32) -> (FrontEnd, UiValues) {
    let mut fe = front_end();
    let view = |key, drop_type| DropView { key, peak: PEAK, drop_type, selectable: true, ..Default::default() };
    let data = GlobeData {
        ranges: vec![RangeView { key: RANGE, ..Default::default() }],
        peaks: vec![PeakView { key: PEAK, range: RANGE, ..Default::default() }],
        drops: vec![view(SEED, 3), view(CUSTOM, 3), view(TOUR_LOCKED, 1), view(EXPLORE, 0)],
        range_keys: [RANGE].into(),
        ..Default::default()
    };
    let mut scene = super::scene::GlobeScene::new(data);
    (scene.level, scene.drop_focus) = (Some(5), focus);
    fe.globe_scene = Some(scene);
    fe.scene_made = true;
    let screen = match mode {
        1 => 0x44,
        3 => 0x11,
        _ => 0xE,
    };
    (fe.game_mode, fe.screen) = (mode, screen);
    let mut values = UiValues::new();
    values.set_int(0xB3, 3);
    (fe, values)
}

fn frame(fe: &mut FrontEnd, values: &mut UiValues) {
    with_env(fe, values, |fe, env| {
        super::scene_update(fe, env, 1.0 / 30.0);
        super::provider_update(fe, env);
    });
}

#[test]
fn the_custom_seed_is_selectable_in_global_events() {
    let (mut fe, mut values) = on_drop_screen(3, SEED);
    frame(&mut fe, &mut values);
    let listed: Vec<(u32, bool)> = super::entries(&fe).iter().map(|e| (e.key, e.selected)).collect();
    assert!(listed.contains(&(SEED, true)), "{listed:?}");
    let g = &fe.globe;
    assert_eq!((g.provider_node, g.provider_is_drop, g.provider_selectable), (SEED, true, true));
    fe.globe.advance_free = true;
    with_env(&mut fe, &mut values, super::advance);
    assert!(!fe.log.iter().any(|l| l.contains("not selectable")), "{:?}", fe.log);
    assert!(fe.log.iter().any(|l| l.contains("Globe_SelectDrop on screen 0x11")), "{:?}", fe.log);
    assert!(!fe.globe.provider_selectable && !fe.globe.advance_free, "+0x88 and +0x10738 cleared (0x825EC150, …8F8)");

    let (mut fe, mut values) = on_drop_screen(1, TOUR_LOCKED);
    frame(&mut fe, &mut values);
    assert_eq!((fe.globe.provider_node, fe.globe.provider_selectable), (TOUR_LOCKED, false));
    fe.globe.advance_free = true;
    with_env(&mut fe, &mut values, super::advance);
    assert!(fe.log.iter().any(|l| l.contains("not selectable")), "{:?}", fe.log);
}

#[test]
fn the_main_menu_selects_nothing() {
    let (mut fe, mut values) = on_drop_screen(3, SEED);
    frame(&mut fe, &mut values);
    fe.screen = crate::game::fe::screens::id::MAIN_MENU;
    values.set_int(0xB3, 0);
    with_env(&mut fe, &mut values, super::provider_update);
    assert_eq!((fe.globe.provider_node, fe.globe.provider_selectable), (SEED, false));
}

#[test]
fn the_update_completes_the_tutorial_stat_once() {
    let mut fe = front_end();
    fe.profile.stats.writeable = true;
    let mut values = UiValues::new();
    with_env(&mut fe, &mut values, super::provider_update);
    assert_eq!(fe.profile.persistent_stat("TutorialComplete"), 0, "the tutorial not completed");
    fe.profile.drop_states.insert(crate::game::fe::menu::GROUND_TUTORIAL, DropState::Completed);
    with_env(&mut fe, &mut values, super::provider_update);
    with_env(&mut fe, &mut values, super::provider_update);
    assert_eq!(fe.profile.persistent_stat("TutorialComplete"), 1);
    assert_eq!(fe.publish.iter().filter(|p| *p == super::DP_PROFILE_CALLOUT).count(), 3, "the callout every update");
}

const ONLINE_STATUS: u16 = 0x22F;
const GAMERTAG_NAME: u16 = 0xC9;

#[test]
fn the_profile_callout_names_the_custom_event_or_the_recommendation() {
    let mut fe = front_end();
    let mut v = UiValues::new();
    v.set_str(crate::game::liveevents::ui::EVENT_NAME, "bob");
    v.set_str(GAMERTAG_NAME, "carol");
    v.set_int(ONLINE_STATUS, 2);
    (fe.globe.custom_list_open, fe.globe.provider_node) = (true, CUSTOM);
    assert_eq!(super::callout_name(&fe, &v).as_deref(), Some("bob"));
    fe.globe.provider_node = SEED;
    assert_eq!(super::callout_name(&fe, &v), None, "the seed (status 1)");
    fe.globe.custom_list_open = false;
    assert_eq!(super::callout_name(&fe, &v), None, "no recommendation");
    (fe.globe.recommended_selected, fe.globe.recommended_gamertag) = (true, 0x1234);
    assert_eq!(super::callout_name(&fe, &v).as_deref(), Some("carol"));
    v.set_int(ONLINE_STATUS, 1);
    assert_eq!(super::callout_name(&fe, &v), None, "offline");
    v.set_int(ONLINE_STATUS, 2);
    v.set_str(GAMERTAG_NAME, "");
    assert_eq!(super::callout_name(&fe, &v), None, "an empty name");
    v.set_str(GAMERTAG_NAME, "carol");
    fe.globe.recommended_gamertag = 0;
    assert_eq!(super::callout_name(&fe, &v), None, "+0x98 0");

    let (mut fe, mut values) = on_drop_screen(0, EXPLORE);
    values.set_long(0xC8, 0x1234);
    fe.recommend.flow_drop = EXPLORE;
    frame(&mut fe, &mut values);
    assert_eq!((fe.globe.recommended_selected, fe.globe.recommended_gamertag), (true, 0x1234));
    fe.recommend.flow_drop = 0;
    frame(&mut fe, &mut values);
    assert_eq!((fe.globe.recommended_selected, fe.globe.recommended_gamertag), (false, 0));
}

#[test]
fn the_globe_s_view_profile_opens_the_card() {
    use crate::game::fe::ridernet::friend_card::{Origin, Stage};
    let view = |custom: Option<u32>, gamertag: i64, status: i32| {
        let mut fe = front_end();
        fe.ava.hub.on = true;
        (fe.globe.custom_list_open, fe.globe.provider_node) = (custom.is_some(), custom.unwrap_or(0));
        fe.globe.recommended_gamertag = gamertag;
        let mut v = UiValues::new();
        v.set_int(ONLINE_STATUS, status);
        v.set_str(crate::game::liveevents::ui::EVENT_NAME, "bob");
        v.set_str(GAMERTAG_NAME, "carol");
        let p = crate::game::fe::ActionParam::default();
        let nav = with_env(&mut fe, &mut v, |fe, env| {
            fe.data_action(env, "globe", super::DP_PROFILE_CALLOUT, "A_OnlineViewProfile", &p)
        });
        (fe, v, nav)
    };
    let (fe, ..) = view(Some(CUSTOM), 0, 2);
    let card = &fe.friend_screen.card;
    assert_eq!((card.stage, card.name.as_str(), card.origin, card.id), (Stage::Open, "bob", Origin::Globe, None));
    let (mut fe, mut v, _) = view(None, 0x1234, 2);
    let card = &fe.friend_screen.card;
    let id = ssx_ridernet_proto::EntityId::new(0x1234);
    assert_eq!((card.stage, card.name.as_str(), card.origin, card.id), (Stage::Open, "carol", Origin::Globe, id));
    with_env(&mut fe, &mut v, |fe, env| fe.deactivate(env, "globe", ""));
    assert_eq!(fe.friend_screen.card.stage, Stage::Idle, "ended with the provider");
    for (custom, gamertag, status, why) in
        [(Some(CUSTOM), 0, 1, "offline"), (Some(SEED), 0x1234, 2, "the seed"), (None, 0, 2, "+0x98 0")]
    {
        let (fe, ..) = view(custom, gamertag, status);
        assert_eq!(fe.friend_screen.card.stage, Stage::Idle, "{why}");
    }
}

#[test]
fn a_live_event_s_generated_drops_are_apart_on_the_drop_level() {
    use crate::game::liveevents::drops::{self, DropHandle, FeDrops, GeneratedDrops, UiDrops};
    use ssx_formats::attrib::fnv1;
    let names = ["exp_test_peak_drop_1_race", "exp_test_peak_drop_2_trick"];
    let (mut fe, mut values) = on_drop_screen(3, SEED);
    for n in names {
        let mut e = drop(fnv1(n.as_bytes()), DropType::Explore, 0);
        e.name = n.into();
        fe.career.events.push(e);
    }
    fe.career.drop_positions.entries =
        vec![(names[0].into(), 805.0, 384.0), (names[1].into(), 813.0, 375.0), (format!("{SEED:08x}"), 790.0, 300.0)];
    fe.career.drop_parents.insert(CUSTOM, SEED);
    let mut generated = GeneratedDrops::default();
    let mut made = Vec::new();
    for n in names {
        let mut class = FeDrops::of(&mut fe);
        let source = class.lookup(fnv1(n.as_bytes()));
        let mut out = DropHandle::default();
        assert_eq!(drops::make(&mut class, &mut generated, &mut out, drops::NAME, &source, 6), None);
        made.push(out.collection);
    }
    let [race, trick] = [made[0], made[1]];
    assert!(race != fnv1(names[0].as_bytes()) && fe.career.event(race).is_some_and(|e| e.name == names[0]));
    assert_eq!(crate::game::drop_db::controller_rebuild(&mut fe, &EventCache::default()), Some(0));
    let point = |fe: &FrontEnd, key| super::drop_panels::drop_point(fe, key);
    assert_eq!((point(&fe, race), point(&fe, trick)), ((805.0, 384.0), (813.0, 375.0)));

    fe.globe_scene.as_mut().expect("the scene").drop_focus = race;
    frame(&mut fe, &mut values);
    let listed: Vec<(u32, f32)> = super::entries(&fe).iter().map(|e| (e.key, e.x)).collect();
    let x_of = |key| listed.iter().find(|(k, _)| *k == key).map(|&(_, x)| x);
    assert_eq!((x_of(race), x_of(trick)), (Some(805.0), Some(813.0)), "{listed:?}");
    assert_eq!(x_of(CUSTOM), x_of(SEED), "a custom event at its parent's point (0x82552638…0x82552658)");
    assert_eq!((values.float(super::DROP_INDICATOR_X), values.float(super::DROP_INDICATOR_Y)), (805.0, 384.0));

    fe.globe.input = true;
    fe.globe_scene.as_mut().expect("the scene").dpad = 1.0;
    frame(&mut fe, &mut values);
    assert_eq!(fe.globe_scene.as_ref().map(|s| s.drop_focus), Some(trick), "{:?}", fe.log);
    assert_eq!((values.float(super::DROP_INDICATOR_X), values.float(super::DROP_INDICATOR_Y)), (805.0, 384.0));
    frame(&mut fe, &mut values);
    assert_eq!((values.float(super::DROP_INDICATOR_X), values.float(super::DROP_INDICATOR_Y)), (813.0, 375.0));
}
