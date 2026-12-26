use std::collections::BTreeMap;

use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView};

use super::{GlobeEntry, GlobeFlow, GlobeReads, GlobeScene};
use crate::game::fe::globe::nodes::{Inputs, StoreRange};
use crate::game::liveevents::screen::sums::Sums;

const RANGE_A: u32 = 0xA0;
const RANGE_B: u32 = 0xB0;
const RANGE_STORE: u32 = 0xC0;
const PEAK_A1: u32 = 0xA1;
const PEAK_A2: u32 = 0xA2;
const SEED: u32 = 0x11;
const CUSTOM: u32 = 0x12;
const PLAIN: u32 = 0x13;
const OTHER_PEAKS: u32 = 0x21;

#[derive(Default)]
struct World {
    mode: i64,
    sums: BTreeMap<u32, Sums>,
    statuses: BTreeMap<u32, i64>,
    parents: BTreeMap<u32, u32>,
    texts: BTreeMap<&'static str, &'static str>,
    hidden: std::collections::BTreeSet<u32>,
    invalid: std::collections::BTreeSet<u32>,
    points: BTreeMap<u32, (f32, f32)>,
}

impl GlobeFlow for World {
    fn shown(&self, key: u32) -> bool {
        !self.hidden.contains(&key)
    }
    fn focusable(&self, _key: u32) -> bool {
        true
    }
    fn range_valid(&self, key: u32) -> bool {
        key != RANGE_B || self.mode != 1
    }
    fn mode(&self) -> i64 {
        self.mode
    }
    fn recommended(&self) -> u32 {
        0
    }
    fn is_new(&self, _key: u32) -> bool {
        false
    }
    fn drop_point(&self, drop: u32) -> (f32, f32) {
        self.points.get(&drop).copied().unwrap_or((0.0, 0.0))
    }
}

impl GlobeReads for World {
    fn text(&self, key: &str) -> String {
        self.texts.get(key).map_or_else(|| key.to_string(), |t| t.to_string())
    }
    fn custom_status(&self, drop: u32) -> i64 {
        self.statuses.get(&drop).copied().unwrap_or(0)
    }
    fn parent(&self, drop: u32) -> u32 {
        self.parents.get(&drop).copied().unwrap_or(0)
    }
    fn drop_valid(&self, drop: u32) -> bool {
        !self.invalid.contains(&drop)
    }
    fn range_sums(&self, range: u32) -> Sums {
        self.sums.get(&range).cloned().unwrap_or_default()
    }
    fn peak_sums(&self, peak: u32) -> Sums {
        self.sums.get(&peak).cloned().unwrap_or_default()
    }
}

fn block(events: u32, joined: u32, friends: u32) -> Sums {
    Sums { events, joined, friends_competing: friends, players: 40, pool: 9000, ..Default::default() }
}

fn world(mode: i64) -> World {
    World {
        mode,
        sums: BTreeMap::from([
            (RANGE_A, block(5, 2, 11)),
            (RANGE_B, block(1, 0, 3)),
            (PEAK_A1, block(3, 1, 6)),
            (PEAK_A2, block(2, 1, 5)),
        ]),
        statuses: BTreeMap::from([(SEED, 1), (CUSTOM, 2), (OTHER_PEAKS, 2)]),
        parents: BTreeMap::from([(CUSTOM, SEED), (OTHER_PEAKS, PLAIN)]),
        texts: BTreeMap::from([("TXT_NM_RNG_A", "Alps")]),
        ..Default::default()
    }
}

fn scene(drop_type: i64) -> GlobeScene {
    let range = |key, title: &str| RangeView { key, title: title.into(), ..Default::default() };
    let peak = |key, title: &str| PeakView { key, range: RANGE_A, title: title.into(), ..Default::default() };
    let drop = |key, peak, title: &str| DropView {
        key,
        peak,
        drop_type,
        title: title.into(),
        selectable: true,
        ..Default::default()
    };
    let data = GlobeData {
        ranges: vec![range(RANGE_A, "TXT_NM_RNG_A"), range(RANGE_B, "TXT_NM_RNG_B")],
        peaks: vec![peak(PEAK_A1, "TXT_NM_PEA_A1"), peak(PEAK_A2, "TXT_NM_PEA_A2")],
        drops: vec![
            drop(SEED, PEAK_A1, "TXT_NM_DRP_SEED"),
            drop(CUSTOM, PEAK_A1, "TXT_NM_DRP_CUSTOM"),
            drop(PLAIN, PEAK_A1, "TXT_NM_DRP_PLAIN"),
            drop(OTHER_PEAKS, PEAK_A2, "TXT_NM_DRP_OTHER"),
        ],
        range_keys: [RANGE_A, RANGE_B].into(),
        ..Default::default()
    };
    let mut s = GlobeScene::new(data);
    let store = StoreRange { content: 7, name: "Store Range".into(), key: RANGE_STORE, game_area: [10.0, 20.0] };
    s.rebuild_nodes(Inputs { store: vec![store], ..Default::default() });
    s
}

fn entries_after(s: &mut GlobeScene, w: &World, screen: u32, level: u32) -> Vec<GlobeEntry> {
    s.update(1.0 / 30.0, screen, false, w, w);
    s.level = Some(level);
    let stage = crate::game::fe::globe::STAGE;
    s.entries(stage, stage.0 / stage.1, w)
}

fn counts(list: &[GlobeEntry]) -> Vec<(u32, i32, i32)> {
    list.iter().map(|e| (e.key, e.num_friends, e.num_active_events)).collect()
}

#[test]
fn the_range_screens_count_the_live_events_in_global_events_only() {
    let mut s = scene(0);
    let ge = entries_after(&mut s, &world(3), 0xC, 3);
    assert_eq!(counts(&ge), [(RANGE_A, 11, 2), (RANGE_B, 3, 0), (RANGE_STORE, 0, 0)]);
    for mode in [0, 1, 2, 4] {
        let mut s = scene(0);
        let list = entries_after(&mut s, &world(mode), 0xC, 3);
        assert!(!list.is_empty(), "mode {mode}");
        assert!(list.iter().all(|e| (e.num_friends, e.num_active_events) == (0, 0)), "mode {mode}");
    }
    s.focus = RANGE_A;
    let menu = entries_after(&mut s, &world(3), 2, 2);
    assert_eq!(counts(&menu), [(RANGE_A, 0, 0)]);
    let tour = entries_after(&mut s, &world(1), 0xC, 3);
    assert_eq!(counts(&tour), [(RANGE_A, 0, 0), (RANGE_STORE, 0, 0)]);
}

#[test]
fn the_peak_level_counts_the_live_events_in_global_events_only() {
    let mut s = scene(3);
    s.peak_focus = PEAK_A1;
    let ge = entries_after(&mut s, &world(3), 0xD, 4);
    assert_eq!(counts(&ge), [(PEAK_A1, 6, 1), (PEAK_A2, 5, 1)]);
    for mode in [0, 1, 2] {
        let mut s = scene(mode);
        s.peak_focus = PEAK_A1;
        assert_eq!(counts(&entries_after(&mut s, &world(mode), 0xD, 4)), [(PEAK_A1, 0, 0), (PEAK_A2, 0, 0)]);
    }
    s.drop_focus = SEED;
    let drops = entries_after(&mut s, &world(3), 0xE, 5);
    assert_eq!(counts(&drops), [(SEED, 0, 0), (CUSTOM, 0, 0), (PLAIN, 0, 0)]);
}

#[test]
fn the_drop_level_marks_the_seeds_and_the_parents_in_every_mode() {
    let flags = |list: &[GlobeEntry]| -> Vec<(u32, bool, bool)> {
        list.iter().map(|e| (e.key, e.is_custom_seed, e.has_custom_children)).collect()
    };
    for mode in [0, 1, 3] {
        let mut s = scene(mode);
        s.drop_focus = PLAIN;
        let list = entries_after(&mut s, &world(mode), 0xE, 5);
        assert_eq!(flags(&list), [(SEED, true, true), (CUSTOM, false, false), (PLAIN, false, false)], "mode {mode}");
        s.drop_focus = OTHER_PEAKS;
        let list = entries_after(&mut s, &world(mode), 0xE, 5);
        assert_eq!(flags(&list), [(OTHER_PEAKS, false, false)], "mode {mode}");
    }
    let mut w = world(0);
    w.statuses.insert(CUSTOM, 0);
    let mut s = scene(0);
    s.drop_focus = SEED;
    assert_eq!(flags(&entries_after(&mut s, &w, 0xE, 5))[0], (SEED, true, false));
}

#[test]
fn the_builders_name_their_entries() {
    let named = |list: &[GlobeEntry]| -> Vec<(u32, String, i32)> {
        list.iter().map(|e| (e.key, e.name.clone(), e.content)).collect()
    };
    let w = world(0);
    let mut s = scene(0);
    let ranges = entries_after(&mut s, &w, 0xC, 3);
    let want = [(RANGE_A, "TXT_NM_RNG_A", -1), (RANGE_B, "TXT_NM_RNG_B", -1), (RANGE_STORE, "Store Range", 7)];
    assert_eq!(named(&ranges), want.map(|(k, n, c)| (k, n.to_string(), c)));
    s.focus = RANGE_A;
    assert_eq!(named(&entries_after(&mut s, &w, 3, 2)), [(RANGE_A, "Alps".to_string(), -1)]);
    s.focus = RANGE_B;
    assert_eq!(named(&entries_after(&mut s, &w, 3, 2)), [(RANGE_B, "TXT_NM_RNG_B".to_string(), -1)], "a miss: the key");
    s.peak_focus = PEAK_A2;
    let peaks = entries_after(&mut s, &w, 0xD, 4);
    assert_eq!(named(&peaks), [(PEAK_A1, "TXT_NM_PEA_A1".into(), -1), (PEAK_A2, "TXT_NM_PEA_A2".into(), -1)]);
    s.drop_focus = OTHER_PEAKS;
    assert_eq!(named(&entries_after(&mut s, &w, 0xE, 5)), [(OTHER_PEAKS, "TXT_NM_DRP_OTHER".into(), -1)]);
    assert_eq!(GlobeEntry::default().content, -1);
}

#[test]
fn the_drop_level_skips_a_drop_whose_handle_is_not_valid() {
    let keys = |list: &[GlobeEntry]| -> Vec<u32> { list.iter().map(|e| e.key).collect() };
    let mut w = world(0);
    w.points = BTreeMap::from([(SEED, (100.0, 0.0)), (PLAIN, (300.0, 0.0))]);
    let mut s = scene(0);
    s.drop_focus = SEED;
    assert_eq!(keys(&entries_after(&mut s, &w, 0xE, 5)), [SEED, CUSTOM, PLAIN]);
    s.stick = (1.0, 0.0);
    assert_eq!(s.update(1.0 / 30.0, 0xE, true, &w, &w).drop, Some(PLAIN));
    w.invalid.insert(PLAIN);
    let mut s = scene(0);
    s.drop_focus = SEED;
    assert_eq!(keys(&entries_after(&mut s, &w, 0xE, 5)), [SEED, CUSTOM]);
    assert!(s.rows.iter().all(|r| r.key != PLAIN));
    s.stick = (1.0, 0.0);
    assert_eq!(s.update(1.0 / 30.0, 0xE, true, &w, &w).drop, None);
    let mut s = scene(0);
    s.drop_focus = PLAIN;
    assert_eq!(s.update(1.0 / 30.0, 0xE, false, &w, &w).drop_friends, None);
    s.drop_focus = SEED;
    assert_eq!(s.update(1.0 / 30.0, 0xE, false, &w, &w).drop_friends, Some(0));
}

#[test]
fn the_peak_level_lists_every_shown_peak_in_every_mode() {
    let keys = |list: &[GlobeEntry]| -> Vec<u32> { list.iter().map(|e| e.key).collect() };
    for mode in [0, 1, 2, 3, 4] {
        let mut w = world(mode);
        let mut s = scene(0);
        s.peak_focus = PEAK_A1;
        assert_eq!(keys(&entries_after(&mut s, &w, 0xD, 4)), [PEAK_A1, PEAK_A2], "mode {mode}");
        w.hidden.insert(PEAK_A2);
        assert_eq!(keys(&entries_after(&mut s, &w, 0xD, 4)), [PEAK_A1], "mode {mode}");
    }
}
