use ssx_assets::career::DropType;
use ssx_ridernet_proto::DropKey;
use ssx_ridernet_proto::liveevents::{EventId, Network};

use super::custom_event::{self, CustomEvent, DP_ENTRY_FEE, DP_SCREEN_CONTROL};
use super::custom_list;
use crate::avm1::{Ctx, value::Value};
use crate::game::fe::{ActionParam, FeEnv, FrontEnd};
use crate::game::liveevents::cache::{Entry, EventCache};
use crate::game::liveevents::create::Definition;
use crate::game::liveevents::drops::{DropHandle, record};
use crate::game::liveevents::front::Call;
use crate::game::liveevents::ui;
use crate::game::loc::{Language, Localization};
use crate::game::values::{UiValue, UiValues};

const SEED: u32 = 0x0063_0001;
const GEN_A: u32 = 0x0063_0002;
const GEN_B: u32 = 0x0063_0003;
const PLAIN: u32 = 0x0063_0004;

fn front_end() -> FrontEnd {
    let events = vec![
        record(SEED, 0x71, DropType::Custom, 3, 1),
        record(GEN_A, 0x72, DropType::Custom, 2, 2),
        record(GEN_B, 0x73, DropType::Custom, 2, 2),
        record(PLAIN, 0x74, DropType::Explore, 2, 0),
    ];
    FrontEnd::without_data(ssx_assets::career::CareerDb { events, ..Default::default() })
}

fn cache() -> EventCache {
    let mut cache = EventCache::default();
    for (id, drop, name) in [(41, GEN_A, "A"), (42, GEN_B, "B")] {
        let mut e = Entry::new(EventId::new(id).expect("an id"));
        e.drop = DropHandle { collection: drop, run_time: false, word: 0x72 };
        e.name = name.into();
        cache.entries.push(e);
        cache.generated.parent.insert(drop, SEED);
    }
    cache.answered = true;
    cache
}

struct World {
    fe: FrontEnd,
    values: UiValues,
    cache: EventCache,
    loc: Localization,
}

impl World {
    fn new() -> Self {
        World { fe: front_end(), values: UiValues::new(), cache: cache(), loc: Localization::empty(Language::English) }
    }

    fn run<R>(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> (R, Vec<String>) {
        let mut nav = Vec::new();
        let mut ridernet = crate::game::ridernet::NoRiderNet::default();
        let geocache = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut self.values,
            loc: &mut self.loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut ridernet,
            live_events: (&mut self.cache, 0),
            geocache: &geocache,
        };
        let r = f(&mut self.fe, &mut env);
        (r, nav)
    }
}

fn number(v: f64) -> ActionParam {
    ActionParam::number(v)
}

#[test]
fn the_create_screen_starts_from_the_constructor_s_choices() {
    let p = CustomEvent::construct(Some(2));
    assert_eq!(p.controls.len(), 9);
    assert_eq!(p.fee, 0);
    assert_eq!((p.controls[1].index, p.controls[1].value()), (3, 3_600_000));
    assert!(p.controls.iter().enumerate().all(|(i, c)| i == 1 || c.index == 0));
    assert_eq!(p.controls[0].options.len(), 2);
    for t in [3, 4] {
        let p = CustomEvent::construct(Some(t));
        assert_eq!(p.controls[0].options.last(), Some(&("TXT_SURVIVE", 2)), "event type {t}");
    }
    assert_eq!(CustomEvent::construct(None).controls[0].options.len(), 2, "no record: the zeroed type 0");
    assert_eq!(p.controls[5].options.iter().map(|o| o.1).collect::<Vec<_>>(), [0, 1, 2]);
    assert_eq!(p.controls[6].options.len(), 11);
    assert_eq!((p.controls[3].options[0].1, p.controls[7].options[0].1, p.controls[8].options[0].1), (1, 0, 0));
}

#[test]
fn a_control_wraps_both_ways() {
    let mut w = World::new();
    custom_event::construct(&mut w.fe, &w.values);
    let dp = "dp_custom_event_entry_qualification";
    w.run(|fe, env| custom_event::data_action(fe, env, dp, "A_TogglePreviousItem", &number(1.0)));
    let p = w.fe.globe.custom_event.as_ref().expect("the provider");
    assert_eq!(p.controls[5].index, 2);
    assert_eq!(w.fe.publish.last().map(String::as_str), Some(dp));
    w.run(|fe, env| custom_event::data_action(fe, env, dp, "A_ToggleNextItem", &number(1.0)));
    assert_eq!(w.fe.globe.custom_event.as_ref().map(|p| p.controls[5].index), Some(0));
    let before = w.fe.publish.len();
    w.run(|fe, env| custom_event::data_action(fe, env, "dp_custom_event_unknown", "A_ToggleNextItem", &number(1.0)));
    assert_eq!(w.fe.publish.len(), before, "no such control: nothing published");
}

#[test]
fn the_entry_fee_steps_by_a_hundred_and_wraps_at_the_ceiling() {
    let mut p = CustomEvent::construct(Some(2));
    p.step_fee(true, 1, 5_000);
    assert_eq!(p.fee, 100);
    p.step_fee(false, 2, 5_000);
    assert_eq!(p.fee, 5_000, "below 0: the bank");
    p.step_fee(true, 1, 5_000);
    assert_eq!(p.fee, 0, "above the bank: 0");
    p.step_fee(false, 1, 9_000_000);
    assert_eq!(p.fee, 1_000_000, "the ceiling below a larger bank");
    p.step_fee(true, i32::MIN, 9_000_000);
    assert_eq!(p.fee, 1_000_000, "0x80000000 × 100 wraps to 0");
    let mut w = World::new();
    w.values.set_int(ui::BANK, 300);
    custom_event::construct(&mut w.fe, &w.values);
    w.run(|fe, env| custom_event::data_action(fe, env, DP_ENTRY_FEE, "A_ToggleNextItem", &number(2.0)));
    assert_eq!(w.fe.globe.custom_event.as_ref().map(|p| p.fee), Some(200));
    w.run(|fe, env| custom_event::data_action(fe, env, DP_ENTRY_FEE, "A_ToggleNextItem", &number(f64::NAN)));
    assert_eq!(w.fe.globe.custom_event.as_ref().map(|p| p.fee), Some(200));
    assert_eq!(w.fe.publish.last().map(String::as_str), Some(DP_ENTRY_FEE));
}

#[test]
fn the_advance_writes_the_settings_and_asks_for_the_creation() {
    let mut w = World::new();
    w.fe.globe.drop = SEED;
    w.values.set_int(ui::BANK, 10_000);
    custom_event::construct(&mut w.fe, &w.values);
    let actions = [
        ("dp_custom_event_win_condition", "A_TogglePreviousItem"),
        ("dp_custom_event_ghost_leader", "A_ToggleNextItem"),
        ("dp_custom_event_entry_qualification", "A_ToggleNextItem"),
        ("dp_custom_event_gear_level", "A_TogglePreviousItem"),
        ("dp_custom_event_rewind", "A_ToggleNextItem"),
        (DP_ENTRY_FEE, "A_ToggleNextItem"),
    ];
    for (dp, a) in actions {
        w.run(|fe, env| custom_event::data_action(fe, env, dp, a, &number(5.0)));
    }
    w.run(|fe, env| {
        custom_event::data_action(fe, env, "dp_custom_event_screen_control", "A_GameAdvanceScreen", &number(0.0))
    });
    let v = &w.values;
    assert_eq!((v.int(0x197), v.int(0x195), v.int(0x19B), v.int(0x196), v.int(0x194)), (2, 3_600_000, 1, 10, 500));
    assert!(!v.bool(0x198) && !v.bool(0x199) && !v.bool(0x19A) && !v.bool(0x19C) && v.bool(0x19D));
    let want = Definition {
        entry_fee: 500,
        duration_ms: 3_600_000,
        track: DropKey(SEED),
        kind: 2,
        max_gear_level: 10,
        network: Network::FriendsOfFriends,
        hide_leaderboard: false,
        show_leader_ghost: false,
        winner_takes_all: false,
        disallow_wingsuit: false,
        disallow_rewind: true,
    };
    assert_eq!(w.fe.live_calls, [Call::Create(want)]);
    w.values.set_int(0x19B, 3);
    assert_eq!(custom_event::definition(&w.values, SEED), None);
}

#[test]
fn the_create_result_names_the_popup_and_makes_the_drop_current() {
    let mut w = World::new();
    w.fe.globe.drop = SEED;
    let (_, nav) = w.run(|fe, env| custom_event::action(fe, env, "A_LiveEventCreateResult", &number(0.0)));
    assert_eq!(nav, ["globalevent_creation_failure"]);
    assert_eq!((w.fe.equipment.drop, w.fe.current_drop), (0, 0));
    let (_, nav) = w.run(|fe, env| custom_event::action(fe, env, "A_LiveEventCreateResult", &number(1.0)));
    assert_eq!(nav, ["globalevent_creation_success"]);
    assert_eq!((w.fe.equipment.drop, w.fe.current_drop), (SEED, SEED));
    let (_, nav) = w.run(|fe, env| custom_event::data_action(fe, env, "x", "A_GamePreviousScreen", &number(0.0)));
    assert_eq!(nav, ["previous"]);
}

#[test]
fn the_create_screen_s_objects_carry_title_label_and_enabled() {
    let mut w = World::new();
    custom_event::construct(&mut w.fe, &w.values);
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let fields = |cx: &mut Ctx, o: &Value| {
        let get = |cx: &mut Ctx, k: &str| cx.get_member(o, k).unwrap_or_default();
        let (t, l, e) = (get(cx, "title"), get(cx, "label"), get(cx, "bEnabled"));
        let s = |cx: &mut Ctx, v: &Value| cx.to_string(v).map(|s| s.to_string()).unwrap_or_default();
        (s(cx, &t), s(cx, &l), cx.to_bool(&e))
    };
    let o = custom_event::build(&w.fe, &mut cx, &mut w.loc, "dp_custom_event_duration").expect("an object");
    assert_eq!(fields(&mut cx, &o), ("TXT_LIVEEVENT_EVENT_DURATION".into(), "TXT_1_HOUR".into(), true));
    let o = custom_event::build(&w.fe, &mut cx, &mut w.loc, DP_ENTRY_FEE).expect("an object");
    assert_eq!(fields(&mut cx, &o), ("TXT_LIVEEVENT_EVENT_DROP_COST".into(), "TXT_FREE".into(), true));
    if let Some(p) = w.fe.globe.custom_event.as_mut() {
        p.fee = 1200;
    }
    let money = w.loc.currency32(1200, true);
    let o = custom_event::build(&w.fe, &mut cx, &mut w.loc, DP_ENTRY_FEE).expect("an object");
    assert_eq!(fields(&mut cx, &o).1, money);
    assert!(custom_event::build(&w.fe, &mut cx, &mut w.loc, "dp_custom_event_screen_control").is_none());
    custom_event::destroy(&mut w.fe);
    assert!(custom_event::build(&w.fe, &mut cx, &mut w.loc, DP_ENTRY_FEE).is_none(), "no provider");
}

#[test]
fn the_list_takes_and_gives_back_the_globe_s_input_lock() {
    let mut w = World::new();
    w.fe.publish.clear();
    custom_list::set_open(&mut w.fe, &mut w.values, true);
    assert!(w.fe.globe.custom_list_open);
    assert_eq!(w.values.int(0xBA), 1);
    assert_eq!(w.fe.publish, [custom_list::DP_DATA, custom_list::DP_ENABLED]);
    w.fe.publish.clear();
    custom_list::set_open(&mut w.fe, &mut w.values, false);
    custom_list::set_open(&mut w.fe, &mut w.values, false);
    assert_eq!(w.values.int(0xBA), 0, "not below 0");
    assert_eq!(w.fe.publish, [custom_list::DP_ENABLED, custom_list::DP_ENABLED]);
    custom_list::set_open(&mut w.fe, &mut w.values, true);
    w.run(super::destroy);
    assert_eq!((w.values.int(0xBA), w.fe.globe.custom_list_open), (0, false));
}

#[test]
fn the_list_s_rows_are_the_names_then_the_create_row() {
    let mut w = World::new();
    w.values.set(ui::CUSTOM_EVENT_NAMES, UiValue::List(vec!["A".into(), "B".into()]));
    w.fe.globe.custom_list_open = true;
    w.fe.globe.custom_list_index = 1;
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let list = custom_list::build(&w.fe, &mut cx, &w.values, &mut w.loc, custom_list::DP_DATA).expect("rows");
    let n = cx.get_member(&list, "length").unwrap_or_default();
    assert_eq!(cx.to_number(&n) as usize, 3);
    let mut rows = Vec::new();
    for k in 0..3 {
        let o = cx.get_member(&list, &k.to_string()).unwrap_or_default();
        let mut get = |key: &str| cx.get_member(&o, key).unwrap_or_default();
        let (item, hl, param, tint) =
            (get("strItem"), get("eventHighlight"), get("eventHighlightParam"), get("bUseBlueTint"));
        let s = |cx: &mut Ctx, v: &Value| cx.to_string(v).map(|s| s.to_string()).unwrap_or_default();
        rows.push((s(&mut cx, &item), s(&mut cx, &hl), cx.to_number(&param) as i32, cx.to_bool(&tint)));
    }
    let hl = custom_list::HIGHLIGHTED.to_string();
    assert_eq!(rows[0], ("A".into(), hl.clone(), 0, false));
    assert_eq!(rows[1], ("B".into(), hl.clone(), 1, false));
    assert_eq!(rows[2], ("TXT_LIVEEVENT_CREATE_EVENT".into(), hl, -1, true));
    let enabled = custom_list::build(&w.fe, &mut cx, &w.values, &mut w.loc, custom_list::DP_ENABLED).expect("enabled");
    let index = custom_list::build(&w.fe, &mut cx, &w.values, &mut w.loc, custom_list::DP_INDEX).expect("index");
    assert!(cx.to_bool(&enabled));
    assert_eq!(cx.to_number(&index), 1.0);
}

#[test]
fn the_drop_screen_s_custom_branch_opens_the_list_then_the_create_screen() {
    let mut w = World::new();
    w.fe.screen = 0x11;
    let (_, nav) = w.run(|fe, env| custom_list::custom_branch(fe, env, SEED));
    assert!(nav.is_empty());
    assert!(w.fe.globe.custom_list_open);
    assert_eq!((w.fe.globe.custom_list_drop, w.fe.ui_sounds.last().copied()), (SEED, Some(2)));
    let (_, nav) = w.run(|fe, env| custom_list::custom_branch(fe, env, SEED));
    assert_eq!(nav, ["go_to_customglobalevent"]);
    assert_eq!((w.fe.screen, w.fe.ui_sounds.last().copied()), (6, Some(5)));
}

#[test]
fn a_highlighted_row_selects_its_drop() {
    let mut w = World::new();
    w.values.set(ui::CUSTOM_EVENT_KEYS, UiValue::Ints(vec![i64::from(GEN_A), i64::from(GEN_B)]));
    w.fe.globe.custom_list_drop = SEED;
    let hl = custom_list::HIGHLIGHTED;
    w.run(|fe, env| custom_list::action(fe, env, hl, &number(1.0)));
    assert_eq!(w.fe.current_drop, 0, "the list closed: nothing");
    w.fe.globe.custom_list_open = true;
    w.run(|fe, env| custom_list::action(fe, env, hl, &number(1.0)));
    assert_eq!((w.fe.current_drop, w.fe.globe.drop), (GEN_B, GEN_B));
    w.run(|fe, env| custom_list::action(fe, env, hl, &number(-1.0)));
    assert_eq!((w.fe.current_drop, w.fe.globe.drop), (SEED, SEED));
    for past in [2.0, -2.0, f64::NAN] {
        w.run(|fe, env| custom_list::action(fe, env, hl, &number(past)));
        assert_eq!(w.fe.current_drop, SEED, "index {past}: nothing selected");
    }
}

#[test]
fn a_filled_entry_of_the_list_s_seed_rebuilds_the_list() {
    let mut w = World::new();
    w.fe.globe.custom_list_drop = SEED;
    let changed = "A_TrackGlobalEventInfoChanged";
    w.run(|fe, env| custom_list::action(fe, env, changed, &number(f64::from(SEED))));
    assert!(w.values.ints(ui::CUSTOM_EVENT_KEYS).is_empty(), "game mode 0: nothing");
    w.run(super::live::init_liveevents_mode);
    w.fe.globe.custom_list_open = true;
    w.run(|fe, env| custom_list::action(fe, env, changed, &number(f64::from(SEED))));
    assert_eq!(w.values.ints(ui::CUSTOM_EVENT_KEYS), [i64::from(GEN_A), i64::from(GEN_B)]);
    assert_eq!(w.values.list(ui::CUSTOM_EVENT_NAMES), ["A", "B"]);
    assert_eq!(w.fe.publish.last().map(String::as_str), Some(custom_list::DP_DATA));
    assert!(w.fe.live_calls.is_empty(), "not the provider's node: no selection");
    w.fe.globe.provider_node = GEN_A;
    w.run(|fe, env| custom_list::action(fe, env, changed, &number(f64::from(GEN_A))));
    assert!(matches!(w.fe.live_calls.as_slice(), [Call::Select(_)]), "the node: the manager's selection");
    w.run(|fe, env| custom_list::action(fe, env, changed, &number(f64::from(0x0BAD_0000u32))));
    assert_eq!(w.fe.live_calls.len(), 1, "no drop of the game: nothing");
}

#[test]
fn the_builder_opens_the_list_on_a_generated_drop() {
    let mut w = World::new();
    w.run(|fe, env| custom_list::builder_selected(fe, env, GEN_B));
    assert!(!w.fe.globe.custom_list_open, "game mode 0");
    w.run(super::live::init_liveevents_mode);
    for not_generated in [SEED, PLAIN] {
        w.run(|fe, env| custom_list::builder_selected(fe, env, not_generated));
        assert!(!w.fe.globe.custom_list_open);
    }
    w.fe.publish.clear();
    w.run(|fe, env| custom_list::builder_selected(fe, env, GEN_B));
    assert!(w.fe.globe.custom_list_open);
    assert_eq!((w.fe.globe.custom_list_drop, w.fe.globe.custom_list_index), (SEED, 1));
    assert_eq!(w.fe.publish, [custom_list::DP_DATA, custom_list::DP_ENABLED, custom_list::DP_INDEX]);
    assert_eq!(w.values.int(0xBA), 1);
}

#[test]
fn back_closes_an_open_list_before_it_leaves_the_screen() {
    let mut w = World::new();
    w.fe.screen = 0x11;
    w.values.set_int(0xB3, 3);
    custom_list::set_open(&mut w.fe, &mut w.values, true);
    w.fe.globe.custom_list_drop = SEED;
    let (_, nav) = w.run(super::previous);
    assert!(nav.is_empty());
    assert!(!w.fe.globe.custom_list_open);
    assert_eq!((w.fe.ui_sounds.last().copied(), w.fe.current_drop, w.values.int(0xBA)), (Some(4), SEED, 0));
    let (_, nav) = w.run(super::previous);
    assert_eq!(nav, ["previous"]);
    assert_eq!(w.values.int(0x232), 2);
}

#[test]
fn entering_the_global_drop_screen_ends_the_sponsored_transition() {
    let mut w = World::new();
    w.run(|fe, env| fe.busy.add(env, crate::game::fe::busy::LEVEL));
    w.run(|fe, env| custom_list::action(fe, env, "A_LiveEventEnterGlobalDrop", &ActionParam::default()));
    assert_eq!(w.values.int(0x9A), 1, "UI 0xBC clear: the loading icon stays");
    w.values.set_bool(0xBC, true);
    w.run(|fe, env| custom_list::action(fe, env, "A_LiveEventEnterGlobalDrop", &ActionParam::default()));
    assert!(!w.values.bool(0xBC));
    assert_eq!(w.values.int(0x9A), 0, "the loading count back to 0: no icon");
}

fn world_302() -> World {
    let mut w = World::new();
    w.fe.executable = ssx_physics::executable::Executable::TITLE_UPDATE_3_02;
    w.values.set_registry(crate::game::value_names::Registry::Tu302);
    w
}

#[test]
fn the_3_02_create_screen_starts_from_its_constructor_s_choices() {
    let p = CustomEvent::construct_302(Some(3), false);
    assert_eq!(p.controls.len(), 10);
    assert_eq!((p.fee, p.title_update_302, p.head_to_head), (0, true, false));
    let starts: Vec<usize> = p.controls.iter().map(|c| c.index).collect();
    assert_eq!(starts, [0, 3, 0, 0, 0, 1, 0, 0, 0, 0]);
    assert_eq!(p.controls[0].options, [("TXT_RACE", 0), ("TXT_TRICK", 1), ("TXT_SURVIVE", 2)]);
    assert_eq!((p.controls[1].options.len(), p.controls[1].value()), (9, 3_600_000));
    assert_eq!(p.controls[5].options, [("TXT_RELAXED", 0), ("TXT_STANDARD", 1), ("TXT_HYPER", 2)]);
    assert_eq!(p.controls[7].options, [("TXT_YES", 0), ("TXT_NO", 1)], "gear allowed: YES 0, NO 1");
    assert_eq!(CustomEvent::construct_302(Some(2), false).controls[0].options.len(), 2, "event type 2");
    let h = CustomEvent::construct_302(Some(4), true);
    assert_eq!(h.controls[0].options.len(), 2, "a head-to-head event: no survive");
    let durations: Vec<i32> = h.controls[1].options.iter().map(|o| o.1).collect();
    assert_eq!(durations, [600_000, 900_000, 1_200_000, 1_500_000, 1_800_000, 2_700_000, 3_600_000]);
    assert_eq!((h.controls[1].index, h.controls[1].options[2].0), (2, "TXT_20_MIN"));
    let mut w = world_302();
    w.values.set_int(ui::CREATE_H2H_EVENT, 1);
    custom_event::construct(&mut w.fe, &w.values);
    assert!(w.fe.globe.custom_event.as_ref().is_some_and(|p| p.head_to_head && p.controls.len() == 10));
    let mut w = World::new();
    w.values.set_int(ui::CREATE_H2H_EVENT, 1);
    custom_event::construct(&mut w.fe, &w.values);
    assert!(w.fe.globe.custom_event.as_ref().is_some_and(|p| !p.head_to_head && p.controls.len() == 9), "the disc's");
}

#[test]
fn the_3_02_entry_fee_climbs_a_ladder_of_rungs() {
    let mut p = CustomEvent::construct_302(None, false);
    let bank = 2_000_000_000;
    let mut up = Vec::new();
    for _ in 0..12 {
        p.step_fee(true, 7, bank);
        up.push(p.fee);
    }
    let want =
        [25_000, 50_000, 100_000, 200_000, 300_000, 400_000, 500_000, 600_000, 700_000, 800_000, 900_000, 1_000_000];
    assert_eq!(up, want);
    for (from, down) in [(1_000_000, 900_000), (100_000, 50_000), (50_000, 25_000), (10_000_001, 1)] {
        p.fee = from;
        p.step_fee(false, 1, bank);
        assert_eq!(p.fee, down, "down from {from}");
    }
    p.fee = 0;
    p.step_fee(false, 1, bank);
    assert_eq!(p.fee, 100_000_000, "below 0: the largest ceiling");
    for (bank, ceiling) in [(30_000, 25_000), (99_999, 50_000), (120_000, 100_000), (9_999_999, 9_000_000)] {
        p.fee = 0;
        p.step_fee(false, 1, bank);
        assert_eq!(p.fee, ceiling, "the bank {bank}");
    }
    p.fee = 0;
    p.step_fee(true, 1, 20_000);
    assert_eq!(p.fee, 0, "above a ceiling of 0: 0");
    p.fee = i32::MAX;
    p.step_fee(true, 1, bank);
    assert_eq!(p.fee, 100_000_000, "the 32-bit add wraps below 0: the ceiling");
}

#[test]
fn the_3_02_screen_control_publishes_the_screen_type() {
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let mut w = world_302();
    w.fe.globe.drop = SEED;
    for (h2h, screen_type) in [(0, 0.0), (1, 1.0)] {
        w.values.set_int(ui::CREATE_H2H_EVENT, h2h);
        custom_event::construct(&mut w.fe, &w.values);
        let v = custom_event::build(&w.fe, &mut cx, &mut w.loc, DP_SCREEN_CONTROL);
        assert!(matches!(v, Some(Value::Number(n)) if n == screen_type), "LIVEEVENT_CreateH2HEvent {h2h}: {v:?}");
    }
    let mut w = World::new();
    custom_event::construct(&mut w.fe, &w.values);
    assert!(custom_event::build(&w.fe, &mut cx, &mut w.loc, DP_SCREEN_CONTROL).is_none(), "the disc's");
}

#[test]
fn the_3_02_advance_writes_its_ten_values_and_asks_for_the_creation() {
    use crate::game::liveevents::create::HeadToHeadCreate;
    use crate::game::value_names::ui_key;
    let mut w = world_302();
    w.fe.globe.drop = SEED;
    w.values.set_int(ui::BANK, 200_000);
    w.values.set_int(ui::CREATE_H2H_EVENT, 1);
    custom_event::construct(&mut w.fe, &w.values);
    let actions = [
        ("dp_custom_event_duration", "A_TogglePreviousItem"),
        ("dp_custom_event_heat_timer", "A_ToggleNextItem"),
        ("dp_custom_event_gear", "A_ToggleNextItem"),
        ("dp_custom_event_hide_leaderboard", "A_ToggleNextItem"),
        (DP_ENTRY_FEE, "A_ToggleNextItem"),
        (DP_ENTRY_FEE, "A_ToggleNextItem"),
    ];
    for (dp, a) in actions {
        w.run(|fe, env| custom_event::data_action(fe, env, dp, a, &number(1.0)));
    }
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let o = custom_event::build(&w.fe, &mut cx, &mut w.loc, DP_ENTRY_FEE).expect("the fee");
    let title = cx.get_member(&o, "title").unwrap_or_default();
    assert_eq!(cx.to_string(&title).map(|s| s.to_string()).unwrap_or_default(), "TXT_LIVEEVENT_EVENT_HEAT_COST");
    assert!(custom_event::build(&w.fe, &mut cx, &mut w.loc, "dp_custom_event_heat_timer").is_some());
    assert!(custom_event::build(&w.fe, &mut cx, &mut w.loc, "dp_custom_event_hide_leaderboard").is_none());
    w.run(|fe, env| custom_event::data_action(fe, env, "x", "A_GameAdvanceScreen", &number(0.0)));
    let v = &w.values;
    let int = |name: &str| v.int(ui_key(name));
    assert_eq!((int("LIVEEVENT_CreateDuration"), int("LIVEEVENT_CreateCost")), (900_000, 50_000));
    assert_eq!((int("LIVEEVENT_CreateHeatTimer"), int("LIVEEVENT_CreateDisallowGear")), (2, 1));
    assert_eq!((int("LIVEEVENT_CreateShowLeaderGhost"), int("LIVEEVENT_CreateNetworkSize")), (1, 0));
    assert!(v.get(ui_key("LIVEEVENT_CreateHideLeaderboard")).is_none(), "3.02 never writes it");
    let read = HeadToHeadCreate::read(v);
    assert_eq!(read, HeadToHeadCreate { head_to_head: true, heat_timer: 2, disallow_gear: true });
    let want = Definition {
        entry_fee: 50_000,
        duration_ms: 900_000,
        track: DropKey(SEED),
        kind: 0,
        max_gear_level: 0,
        network: Network::Friends,
        hide_leaderboard: false,
        show_leader_ghost: true,
        winner_takes_all: false,
        disallow_wingsuit: false,
        disallow_rewind: false,
    };
    assert_eq!(w.fe.live_calls, [Call::Create(want)]);
}

#[test]
fn the_3_02_list_offers_a_head_to_head_row() {
    let rows = |w: &World| {
        let mut lib = crate::display::tests::empty_lib();
        let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
        let mut cx = vm.ctx(&mut lib, &mut player);
        let mut loc = Localization::empty(Language::English);
        let list = custom_list::build(&w.fe, &mut cx, &w.values, &mut loc, custom_list::DP_DATA).expect("rows");
        let n = cx.get_member(&list, "length").unwrap_or_default();
        let mut rows = Vec::new();
        for k in 0..cx.to_number(&n) as usize {
            let o = cx.get_member(&list, &k.to_string()).unwrap_or_default();
            let item = cx.get_member(&o, "strItem").unwrap_or_default();
            let param = cx.get_member(&o, "eventHighlightParam").unwrap_or_default();
            let tint = cx.get_member(&o, "bUseBlueTint").unwrap_or_default();
            let item = cx.to_string(&item).map(|s| s.to_string()).unwrap_or_default();
            rows.push((item, cx.to_number(&param) as i32, cx.to_bool(&tint)));
        }
        rows
    };
    let mut w = world_302();
    w.values.set(ui::CUSTOM_EVENT_NAMES, UiValue::List(vec!["A".into()]));
    assert_eq!(rows(&w)[1], ("TXT_LIVEEVENT_CREATE_GLOBAL_EVENT".into(), -1, true));
    assert_eq!(rows(&w).len(), 2, "no copy yet (the slot reads 0): no row");
    w.values.set_int(ui::IS_HEAD_TO_HEAD_ENABLED, 0);
    assert_eq!(rows(&w).len(), 2, "h2h_enabled 0: no row");
    for byte in [1, 0xCD] {
        w.values.set_int(ui::IS_HEAD_TO_HEAD_ENABLED, byte);
        let got = rows(&w);
        assert_eq!(got.len(), 3, "byte {byte:#x}");
        assert_eq!(got[1], ("TXT_LIVEEVENT_CREATE_H2H_EVENT".into(), -2, true));
        assert_eq!(got[2], ("TXT_LIVEEVENT_CREATE_GLOBAL_EVENT".into(), -1, true));
    }
    let mut disc = World::new();
    disc.values.set_int(ui::IS_HEAD_TO_HEAD_ENABLED, 1);
    assert_eq!(rows(&disc), [("TXT_LIVEEVENT_CREATE_EVENT".into(), -1, true)], "the disc's list");

    let hl = custom_list::HIGHLIGHTED;
    w.fe.globe.custom_list_open = true;
    w.fe.globe.custom_list_drop = SEED;
    w.run(|fe, env| custom_list::action(fe, env, hl, &number(-2.0)));
    assert_eq!((w.values.int(ui::CREATE_H2H_EVENT), w.fe.current_drop), (1, SEED));
    w.run(|fe, env| custom_list::action(fe, env, hl, &number(-1.0)));
    assert_eq!(w.values.int(ui::CREATE_H2H_EVENT), 0);
    disc.fe.globe.custom_list_open = true;
    disc.fe.globe.custom_list_drop = SEED;
    disc.run(|fe, env| custom_list::action(fe, env, hl, &number(-2.0)));
    assert_eq!((disc.values.get(ui::CREATE_H2H_EVENT).is_some(), disc.fe.current_drop), (false, 0));
}
