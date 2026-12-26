use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView};

use super::friends::{DropTrees, MAX_COVERED, Row, rebuild, recount};
use super::{GlobeFlow, GlobeReads, GlobeScene};

const RANGE_A: u32 = 0xA0;
const RANGE_B: u32 = 0xB0;
const RANGE_OFF_GLOBE: u32 = 0xC0;
const PEAK_A1: u32 = 0xA1;
const PEAK_A2: u32 = 0xA2;
const PEAK_B1: u32 = 0xB1;
const PEAK_OFF: u32 = 0xC1;
const PEAK_NO_RANGE: u32 = 0xD1;
const TRACK: u32 = 0x7000;

fn view(key: u32, peak: u32, drop_type: i64) -> DropView {
    DropView { key, peak, drop_type, ..Default::default() }
}

fn data() -> GlobeData {
    let range = |key| RangeView { key, ..Default::default() };
    let peak = |key, range| PeakView { key, range, ..Default::default() };
    GlobeData {
        ranges: vec![range(RANGE_A), range(RANGE_B)],
        peaks: vec![
            peak(PEAK_A1, RANGE_A),
            peak(PEAK_A2, RANGE_A),
            peak(PEAK_B1, RANGE_B),
            peak(PEAK_OFF, RANGE_OFF_GLOBE),
            peak(PEAK_NO_RANGE, 0),
        ],
        drops: vec![
            view(0x13, PEAK_A1, 0),
            view(0x11, PEAK_A1, 0),
            view(0x12, PEAK_A1, 1),
            view(0x21, PEAK_A2, 0),
            view(0x31, PEAK_B1, 0),
            view(0x32, PEAK_B1, 3),
            view(0x41, PEAK_OFF, 0),
            view(0x51, PEAK_NO_RANGE, 0),
            view(0x61, 0, 0),
            view(0x71, 0xEEEE, 0),
        ],
        ..Default::default()
    }
}

fn ids(drop: u32) -> Option<(u32, u32)> {
    (drop != 0x21).then_some((TRACK, drop + 0x100))
}

#[test]
fn the_trees_keep_what_the_node_map_builder_keeps() {
    let t = DropTrees::build(&data());
    assert_eq!((t.peaks(), t.drops()), (4, 7));
    assert_eq!(t.covered(1, RANGE_OFF_GLOBE, |_| true), vec![0x41]);
}

#[test]
fn the_coverage_follows_the_kind() {
    let t = DropTrees::build(&data());
    let valid = |d: u32| ids(d).is_some();
    assert_eq!(t.covered(0, 0, valid), vec![0x11, 0x13, 0x31, 0x41]);
    assert_eq!(t.covered(0, 0, |_| true), vec![0x11, 0x13, 0x21, 0x31, 0x41]);
    assert_eq!(t.covered(1, RANGE_A, valid), vec![0x11, 0x13]);
    assert_eq!(t.covered(1, RANGE_B, valid), vec![0x31]);
    assert_eq!(t.covered(2, PEAK_A1, valid), vec![0x11, 0x13]);
    assert_eq!(t.covered(2, PEAK_A2, valid), Vec::<u32>::new());
    assert_eq!(t.covered(1, PEAK_A1, valid), Vec::<u32>::new());
    for kind in [3, 4, 7, -1] {
        assert_eq!(t.covered(kind, 0x11, valid), Vec::<u32>::new(), "kind {kind}");
    }
}

#[test]
fn the_recount_counts_every_copy() {
    let t = DropTrees::build(&data());
    let records = [(TRACK, 0x111), (TRACK, 0x111), (TRACK, 0x113), (TRACK + 1, 0x111), (TRACK, 0x131), (TRACK, 0x121)];
    let mut rows = vec![
        Row { key: RANGE_A, kind: 1, count: 99 },
        Row { key: RANGE_B, kind: 1, count: 0 },
        Row { key: PEAK_A1, kind: 2, count: 0 },
        Row { key: PEAK_A2, kind: 2, count: 5 },
        Row { key: 0x11, kind: 3, count: 7 },
        Row { key: 0, kind: 0, count: 0 },
    ];
    recount(&mut rows, &t, ids, &records);
    let counts: Vec<i32> = rows.iter().map(|r| r.count).collect();
    assert_eq!(counts, [3, 1, 3, 0, 0, 4]);
    recount(&mut rows, &t, ids, &[]);
    assert!(rows.iter().all(|r| r.count == 0));
}

#[test]
fn a_row_counts_at_most_the_bound() {
    let mut d = data();
    d.drops = (0..MAX_COVERED as u32 + 100).rev().map(|k| view(0x1000 + k, PEAK_A1, 0)).collect();
    let t = DropTrees::build(&d);
    let covered = t.covered(2, PEAK_A1, |_| true);
    assert_eq!(covered.len(), MAX_COVERED);
    assert_eq!((covered[0], covered[MAX_COVERED - 1]), (0x1000, 0x1000 + MAX_COVERED as u32 - 1));
    let records: Vec<(u32, u32)> = (0..MAX_COVERED as u32 + 100).map(|k| (TRACK, 0x1100 + k)).collect();
    let mut rows = vec![Row { key: PEAK_A1, kind: 2, count: 0 }];
    recount(&mut rows, &t, ids, &records);
    assert_eq!(rows[0].count, MAX_COVERED as i32);
}

#[test]
fn the_builders_carry_the_counts_by_key() {
    let old = [Row { key: 1, kind: 1, count: 4 }, Row { key: 2, kind: 2, count: 6 }, Row { key: 1, kind: 2, count: 9 }];
    let new = rebuild(&old, 2, [2, 1, 3], true);
    assert_eq!(
        new,
        [Row { key: 2, kind: 2, count: 6 }, Row { key: 1, kind: 2, count: 4 }, Row { key: 3, kind: 2, count: 0 }]
    );
    assert_eq!(rebuild(&old, 1, [1], false), [Row { key: 1, kind: 1, count: 0 }]);
    assert_eq!(rebuild(&[], 3, [5], true), [Row { key: 5, kind: 3, count: 0 }]);
}

struct Flow {
    mode: i64,
}

impl GlobeFlow for Flow {
    fn shown(&self, _key: u32) -> bool {
        true
    }
    fn focusable(&self, _key: u32) -> bool {
        true
    }
    fn range_valid(&self, _key: u32) -> bool {
        true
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
    fn drop_point(&self, _drop: u32) -> (f32, f32) {
        (0.0, 0.0)
    }
}

impl GlobeReads for Flow {
    fn text(&self, key: &str) -> String {
        key.to_string()
    }
    fn custom_status(&self, _drop: u32) -> i64 {
        0
    }
    fn parent(&self, _drop: u32) -> u32 {
        0
    }
    fn drop_valid(&self, _drop: u32) -> bool {
        true
    }
    fn range_sums(&self, _range: u32) -> crate::game::liveevents::screen::sums::Sums {
        Default::default()
    }
    fn peak_sums(&self, _peak: u32) -> crate::game::liveevents::screen::sums::Sums {
        Default::default()
    }
}

fn counts(s: &GlobeScene) -> Vec<(u32, i32, i32)> {
    s.rows.iter().map(|r| (r.key, r.kind, r.count)).collect()
}

#[test]
fn the_range_and_menu_builders_keep_and_drop_the_counts() {
    let flow = Flow { mode: 1 };
    let mut s = GlobeScene::new(data());
    s.rows = vec![Row { key: RANGE_A, kind: 1, count: 5 }, Row { key: PEAK_A1, kind: 2, count: 2 }];
    s.update(1.0 / 30.0, 0xC, false, &flow, &flow);
    assert_eq!(counts(&s), [(RANGE_A, 1, 5), (RANGE_B, 1, 0)]);
    s.focus = RANGE_A;
    s.update(1.0 / 30.0, 2, false, &flow, &flow);
    assert_eq!(counts(&s), [(RANGE_A, 1, 0)]);
    s.focus = super::MENU_FOCUS;
    s.update(1.0 / 30.0, 2, false, &flow, &flow);
    assert_eq!(counts(&s), []);
}

#[test]
fn the_peak_and_drop_builders_carry_and_the_drop_level_writes_its_count() {
    let flow = Flow { mode: 0 };
    let mut s = GlobeScene::new(data());
    s.peak_focus = PEAK_A1;
    s.rows = vec![Row { key: RANGE_A, kind: 1, count: 9 }, Row { key: PEAK_A1, kind: 1, count: 3 }];
    let ev = s.update(1.0 / 30.0, 0xD, false, &flow, &flow);
    assert_eq!(counts(&s), [(PEAK_A1, 2, 3), (PEAK_A2, 2, 0)]);
    assert_eq!(ev.drop_friends, None);
    s.drop_focus = 0x11;
    s.rows = vec![Row { key: 0x11, kind: 2, count: 4 }];
    let ev = s.update(1.0 / 30.0, 0xE, false, &flow, &flow);
    assert_eq!(counts(&s), [(0x11, 3, 4), (0x13, 3, 0)]);
    assert_eq!(ev.drop_friends, Some(4));
    s.level = Some(5);
    let stage = crate::game::fe::globe::STAGE;
    let shown: Vec<(u32, i32)> =
        s.entries(stage, stage.0 / stage.1, &flow).iter().map(|e| (e.key, e.friends)).collect();
    assert_eq!(shown, [(0x11, 4), (0x13, 0)]);
    let tour = Flow { mode: 1 };
    let ev = s.update(1.0 / 30.0, 0xE, false, &tour, &tour);
    assert_eq!((counts(&s), ev.drop_friends), (vec![(0x12, 3, 0)], None));
}
