use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView};
use ssx_assets::career::{CareerDb, DropType, Peak, Range};
use ssx_ridernet_proto::liveevents::EventId;

use crate::avm1::{Ctx, value::Value};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::liveevents::cache::{Entry, EventCache};
use crate::game::liveevents::drops::{DropHandle, record};
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

const RANGE: u32 = 0x70;
const QUIET: u32 = 0x71;
const PEAK: u32 = 0x60;
const PEAK_2: u32 = 0x61;
const SEED: u32 = 0x0063_0001;
const VAULT_CUSTOM: u32 = 0x0063_0002;
const PLAIN: u32 = 0x0063_0003;
const GENERATED: u32 = 0x0063_1001;
const GENERATED_2: u32 = 0x0063_1002;
const GENERATED_3: u32 = 0x0063_1003;

fn range(key: u32, title: &str) -> Range {
    Range { key, name: String::new(), title: title.into(), movie: String::new(), unk_index: 0, selectable: true }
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

fn event(key: u32, peak: u32, status: i64) -> ssx_assets::career::Event {
    let mut e = record(key, 9, DropType::Custom, 3, status);
    e.peak_ref = peak;
    e
}

fn front_end() -> FrontEnd {
    let mut career = CareerDb {
        ranges: vec![range(RANGE, "TXT_NM_RNG_X"), range(QUIET, "TXT_NM_RNG_Q")],
        peaks: vec![peak(PEAK), peak(PEAK_2)],
        events: vec![event(SEED, PEAK, 1), event(VAULT_CUSTOM, PEAK, 2), event(PLAIN, PEAK, 0)],
        runtime_events: vec![event(GENERATED, PEAK, 2), event(GENERATED_2, PEAK, 2), event(GENERATED_3, PEAK_2, 2)],
        ..Default::default()
    };
    career.drop_parents.insert(VAULT_CUSTOM, SEED);
    let mut fe = FrontEnd::without_data(career);
    let view = |key, peak| DropView { key, peak, drop_type: 3, selectable: true, ..Default::default() };
    let data = GlobeData {
        ranges: vec![
            RangeView { key: RANGE, title: "TXT_NM_RNG_X".into(), ..Default::default() },
            RangeView { key: QUIET, title: "TXT_NM_RNG_Q".into(), ..Default::default() },
        ],
        peaks: vec![
            PeakView { key: PEAK, range: RANGE, title: "TXT_NM_PEA_1".into(), ..Default::default() },
            PeakView { key: PEAK_2, range: RANGE, title: "TXT_NM_PEA_2".into(), ..Default::default() },
        ],
        drops: vec![view(SEED, PEAK), view(VAULT_CUSTOM, PEAK), view(PLAIN, PEAK)],
        range_keys: [RANGE, QUIET].into(),
        ..Default::default()
    };
    fe.globe_scene = Some(super::scene::GlobeScene::new(data));
    fe.scene_made = true;
    fe.profile.range_modes.extend([(RANGE, [RANGE, 1, 1, 1, 1]), (QUIET, [QUIET, 1, 1, 1, 1])]);
    fe
}

fn cache() -> EventCache {
    let mut cache = EventCache::default();
    for (n, drop, friends, joined) in [(1, GENERATED, 4, true), (2, GENERATED_2, 2, false), (3, GENERATED_3, 7, true)] {
        let mut e = Entry::new(EventId::new(n).expect("an id"));
        e.drop = DropHandle { collection: drop, run_time: true, word: 9 };
        (e.friends_competing, e.joined, e.players) = (friends, joined, 10);
        cache.entries.push(e);
    }
    cache.generated.parent.insert(GENERATED_3, PLAIN);
    cache.answered = true;
    cache
}

fn update(fe: &mut FrontEnd, cache: &mut EventCache, loc: &mut Localization, mode: i64, screen: u32, level: u32) {
    (fe.game_mode, fe.screen) = (mode, screen);
    if let Some(s) = fe.globe_scene.as_mut() {
        s.level = Some(level);
    }
    let mut values = UiValues::new();
    let mut nav = Vec::new();
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let geocache = crate::game::geocache::GeoCache::new(0);
    let mut env = FeEnv {
        values: &mut values,
        loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (cache, 0),
        geocache: &geocache,
    };
    super::scene_update(fe, &mut env, 1.0 / 30.0);
}

fn published(fe: &FrontEnd, loc: &mut Localization, names: &[&str]) -> Vec<Vec<String>> {
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let list = super::data::globe_data(fe, &mut cx, &UiValues::new(), loc);
    let n = cx.get_member(&list, "length").unwrap_or_default();
    let mut out = Vec::new();
    for i in 0..cx.to_number(&n) as usize {
        let o = cx.get_member(&list, &i.to_string()).unwrap_or_default();
        let text = |cx: &mut Ctx, k: &str| {
            let v: Value = cx.get_member(&o, k).unwrap_or_default();
            cx.to_string(&v).map(|s| s.to_string()).unwrap_or_default()
        };
        out.push(names.iter().map(|k| text(&mut cx, k)).collect());
    }
    out
}

fn row(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|c| c.to_string()).collect()
}

#[test]
fn the_range_screens_publish_the_live_events_counts_in_mode_3() {
    let (mut fe, mut cache, mut loc) = (front_end(), cache(), Localization::empty(Language::English));
    update(&mut fe, &mut cache, &mut loc, 3, 0xC, 3);
    let scene = fe.globe_scene.as_ref().expect("the scene");
    assert_eq!(scene.range_events, [(RANGE, (13, 2)), (QUIET, (0, 0))].into());
    let fields = ["billboardid", "name", "numFriends", "numActiveEvents"];
    let want = [row(&["112", "TXT_NM_RNG_X", "13", "2"]), row(&["113", "TXT_NM_RNG_Q", "0", "0"])];
    assert_eq!(published(&fe, &mut loc, &fields), want);
    update(&mut fe, &mut cache, &mut loc, 1, 0xC, 3);
    assert!(fe.globe_scene.as_ref().is_some_and(|s| s.range_events.is_empty()));
    let tour = published(&fe, &mut loc, &["billboardid", "numFriends"]);
    assert_eq!(tour, [row(&["112", "undefined"]), row(&["113", "undefined"])]);
}

#[test]
fn the_peak_level_publishes_the_live_events_counts_in_mode_3() {
    let (mut fe, mut cache, mut loc) = (front_end(), cache(), Localization::empty(Language::English));
    if let Some(s) = fe.globe_scene.as_mut() {
        s.peak_focus = PEAK;
    }
    update(&mut fe, &mut cache, &mut loc, 3, 0xD, 4);
    let fields = ["billboardid", "name", "numFriends", "numActiveEvents"];
    let want = [row(&["96", "TXT_NM_PEA_1", "6", "1"]), row(&["97", "TXT_NM_PEA_2", "7", "1"])];
    assert_eq!(published(&fe, &mut loc, &fields), want);
    update(&mut fe, &mut cache, &mut loc, 0, 0xD, 4);
    let list = &fe.globe_scene.as_ref().expect("the scene").list;
    assert_eq!(list.iter().map(|e| (e.num_friends, e.num_active_events)).collect::<Vec<_>>(), [(0, 0), (0, 0)]);
}

#[test]
fn the_drop_level_publishes_the_seed_and_the_parents() {
    let (mut fe, mut cache, mut loc) = (front_end(), cache(), Localization::empty(Language::English));
    cache.generated.parent.insert(GENERATED, PLAIN);
    if let Some(s) = fe.globe_scene.as_mut() {
        let node = super::nodes::DropNode { key: GENERATED, peak: PEAK, drop_type: 3, ..Default::default() };
        s.nodes.drops.insert(GENERATED, node);
        s.drop_focus = SEED;
    }
    update(&mut fe, &mut cache, &mut loc, 3, 0xE, 5);
    let fields = ["billboardid", "isCustomEvent", "isCustomSeed", "hasCustomChildren", "numFriends"];
    let want = [
        row(&[&(SEED as i32).to_string(), "false", "true", "true", "0"]),
        row(&[&(VAULT_CUSTOM as i32).to_string(), "true", "false", "false", "0"]),
        row(&[&(PLAIN as i32).to_string(), "false", "false", "true", "0"]),
        row(&[&(GENERATED as i32).to_string(), "true", "false", "false", "0"]),
    ];
    assert_eq!(published(&fe, &mut loc, &fields), want);
}
