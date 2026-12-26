use std::collections::BTreeMap;

use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView, Shot};
use ssx_assets::career::{CareerDb, DropType, Peak};

use super::*;
use crate::game::drop_db::{DropDb, DropIn};

const DISC: u32 = 0x10;
const BARE: u32 = 0x11;
const DEFAULT: u32 = 0x2EA8_FB98;
const ROWS: u32 = 0x12;
const STORE: u32 = 0x40;
const OFF: u32 = 0x99;
const PEAK: u32 = 0x20;
const PEAK_OFF: u32 = 0x22;
const PEAK_NONE: u32 = 0x23;
const PEAK_STORE: u32 = 0x24;
const ROW_A: u32 = 0x26;
const ROW_B: u32 = 0x27;
const DROP: u32 = 0x30;
const STORE_DROP: u32 = 0x31;
const ROW_DROPS: [u32; 3] = [0x36, 0x37, 0x38];
const GE: u32 = 0x5000;
const GEN: u32 = 0x0062_0001;

fn shot(offset: [f32; 3], look: [f32; 3], fov: f32) -> Shot {
    Shot { offset, look, target: [0.0; 3], fov }
}

fn disc_range(key: u32) -> RangeView {
    RangeView {
        key,
        lon_lat: [-71.0, -46.0],
        shot: shot([19.85, 1199.61, -76.96], [19.99, 1199.71, -75.97], 1.031_489_5),
        midground_position: [0.0, 1200.0, 0.0],
        midground_scale: [0.001; 3],
        drop_scale: 1.0,
        ..Default::default()
    }
}

fn peak(key: u32, range: u32, position: [f32; 3]) -> PeakView {
    let s = shot([56.84, 1195.99, -56.57], [56.3, 1196.2, -55.76], 0.340_339_15);
    PeakView { key, range, title: String::new(), position, shot_peak: s, shot_peak_wide: s, shot_drop: s, dd: false }
}

fn drop(key: u32, peak: u32, position: [f32; 3]) -> DropView {
    DropView { key, peak, drop_type: 0, position, title: "TXT_NM_DRP_X".into(), selectable: true, ..Default::default() }
}

fn data() -> GlobeData {
    let mut d = GlobeData {
        ranges: vec![disc_range(DISC), RangeView { lon_lat: [35.0, -8.0], ..disc_range(BARE) }, disc_range(ROWS)],
        store_default: RangeView {
            key: DEFAULT,
            shot: shot([-19.724, 1242.865, 70.471], [-19.477, 1242.611, 69.537], 0.872_664_5),
            ..disc_range(DEFAULT)
        },
        peaks: vec![
            peak(PEAK, DISC, [-8159.32, 22882.8, 11322.09]),
            peak(PEAK_OFF, OFF, [5971.91, 18434.37, 28373.06]),
            peak(PEAK_NONE, 0, [0.0; 3]),
            peak(PEAK_STORE, STORE, [36303.54, 17443.3, 29284.66]),
            peak(ROW_A, ROWS, [0.0; 3]),
            peak(ROW_B, ROWS, [0.0; 3]),
        ],
        drops: vec![
            drop(DROP, PEAK, [19108.42, 7005.69, 22144.88]),
            drop(0x32, PEAK_OFF, [1.0, 2.0, 3.0]),
            drop(STORE_DROP, PEAK_STORE, [26453.8, 3879.125, 28093.06]),
        ],
        ..Default::default()
    };
    d.drops.extend(ROW_DROPS.map(|k| drop(k, ROW_A, [0.0; 3])));
    d.range_keys = [DISC, BARE, ROWS, DEFAULT].into();
    d
}

fn store(content: i32, key: u32, game_area: [f32; 2]) -> StoreRange {
    StoreRange { content, key, name: String::new(), game_area }
}

fn bits<const N: usize>(v: [f32; N]) -> [u32; N] {
    v.map(f32::to_bits)
}

fn m_bits(m: &M4) -> [[u32; 4]; 4] {
    m.map(bits)
}

fn shot_bits(s: &Shot) -> ([u32; 3], [u32; 3], [u32; 3], u32) {
    (bits(s.offset), bits(s.look), bits(s.target), s.fov.to_bits())
}

fn range_bits(n: &RangeNode) -> impl PartialEq + std::fmt::Debug {
    (
        bits(n.lon_lat),
        shot_bits(&n.shot),
        n.turn.to_bits(),
        (bits(n.scale), bits(n.rotation), bits(n.position)),
        (m_bits(&n.world), m_bits(&n.old_inverse)),
        n.drop_scale.to_bits(),
    )
}

fn peak_bits(n: &PeakNode) -> impl PartialEq + std::fmt::Debug {
    (bits(n.position), shot_bits(&n.shot_drop), shot_bits(&n.shot_peak), n.has_drops, n.dd)
}

fn drop_bits(n: &DropNode) -> impl PartialEq + std::fmt::Debug {
    (bits(n.position), n.screen_x.to_bits(), n.title.clone(), n.selectable, n.drop_type)
}

#[test]
fn the_turn_points_the_camera_down_minus_z() {
    let r = RangeView {
        shot: Shot { offset: [20.0, 1200.0, -77.0], look: [21.0, 1200.0, -76.0], target: [0.0; 3], fov: 1.0 },
        midground_position: [0.0, 1200.0, 0.0],
        midground_scale: [0.001; 3],
        drop_scale: 1.0,
        ..Default::default()
    };
    let n = range_node(&r);
    let d = sub(n.shot.look, n.shot.offset);
    assert!(d[0].abs() < 1e-5 && (d[2] + 1.0).abs() < 1e-5, "{d:?}");
    let before = sub(r.midground_position, r.shot.offset);
    let after = sub(n.position, n.shot.offset);
    let len = |v: V3| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    assert!((len(before) - len(after)).abs() < 1e-2);
    let p = [12.0, -3.0, 40.0];
    let m = scale_quat_pos([0.5, 2.0, 1.0], quat_roll_pitch_yaw([0.3, 1.1, -0.2]), [5.0, 6.0, 7.0]);
    let i = inverse_scale_quat_pos([0.5, 2.0, 1.0], quat_roll_pitch_yaw([0.3, 1.1, -0.2]), [5.0, 6.0, 7.0]);
    let q = xyz(transform(xyz(transform(p, &m)), &i));
    assert!(sub(p, q).iter().all(|c| c.abs() < 1e-3), "{q:?}");
}

#[test]
fn a_store_range_takes_default_s_geometry_and_its_entry_s_place() {
    let d = data();
    let inputs = Inputs {
        store: vec![store(7, STORE, [-41.0, 172.0]), store(9, DISC, [1.0, 2.0]), store(9, DEFAULT, [3.0, 4.0])],
        ..Default::default()
    };
    let map = NodeMap::build(&d, true, &inputs);
    let s = &map.ranges[&STORE];
    assert_eq!((s.lon_lat, s.selectable, s.content, s.icon.as_str()), ([172.0, -41.0], true, 7, ""));
    let default = range_node(&d.store_default);
    assert_eq!((shot_bits(&s.shot), s.turn.to_bits()), (shot_bits(&default.shot), default.turn.to_bits()));
    assert_eq!((m_bits(&s.world), m_bits(&s.old_inverse)), (m_bits(&default.world), m_bits(&default.old_inverse)));
    assert_eq!(s.drop_scale, 0.0);
    assert_eq!((map.ranges[&DISC].content, map.ranges[&DISC].lon_lat), (-1, [-71.0, -46.0]));
    assert!(!map.ranges.contains_key(&DEFAULT));
    let p = &map.peaks[&PEAK_STORE];
    assert_eq!(bits(p.position), bits(xyz(transform([36303.54, 17443.3, 29284.66], &s.world))));
    assert_eq!(bits(map.drops[&STORE_DROP].position), bits(DROP_STAND_IN.0));
    let bare = NodeMap::build(&d, true, &Inputs::default());
    assert!(!bare.ranges.contains_key(&STORE) && !bare.peaks.contains_key(&PEAK_STORE));
}

#[test]
fn a_peak_of_a_range_only_phase_3_makes_has_a_record_and_no_node() {
    let map = NodeMap::build(&data(), true, &Inputs::default());
    assert!(!map.peaks.contains_key(&PEAK_OFF) && !map.drops.contains_key(&0x32));
    assert_eq!(map.unplaced, BTreeMap::from([(STORE, vec![PEAK_STORE]), (OFF, vec![PEAK_OFF])]));
    let inputs = Inputs { store: vec![store(7, STORE, [0.0, 0.0])], ..Default::default() };
    assert_eq!(NodeMap::build(&data(), true, &inputs).unplaced, BTreeMap::from([(OFF, vec![PEAK_OFF])]));
    assert!(!map.peaks.contains_key(&PEAK_NONE));
    let db = DropDb::build(
        [(PEAK_OFF, OFF), (PEAK_NONE, 0)],
        [DropIn { key: 0x32, peak: PEAK_OFF, drop_type: 0, event_type: 0 }],
    );
    assert_eq!(db.record(0x32).map(|r| r.peak), Some(PEAK_OFF));
    assert!(map.ranges[&DISC].selectable, "a peak names it");
    assert!(!map.ranges[&BARE].selectable, "no peak names it (phase 1's 0)");
}

fn career(generated: Vec<ssx_assets::career::Event>) -> CareerDb {
    let peak = Peak {
        key: PEAK,
        name: String::new(),
        range: DISC,
        title: String::new(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 0,
        unk_flag: false,
        unk_floats: [0.0; 3],
    };
    let ge = ssx_assets::career::data::Drop {
        key: GE,
        track: "alps0101".into(),
        track_key: 0,
        peak: String::new(),
        title: "TXT_NM_DRP_GEN".into(),
        selectable: true,
        difficulty: 0,
    };
    CareerDb { peaks: vec![peak], drops: vec![ge], runtime_events: generated, ..Default::default() }
}

fn generated(key: u32, ge_drop: u32, point: [f32; 3]) -> ssx_assets::career::Event {
    let mut e = crate::game::liveevents::drops::record(key, ge_drop, DropType::Custom, 2, 2);
    e.peak_ref = PEAK;
    e.point = point;
    e
}

#[test]
fn a_generated_drop_gets_its_node_place_and_order_as_a_disc_drop() {
    let mut d = data();
    let ge_point = [19108.42, 7005.69, 22144.88];
    d.ge_points.insert(GE, ge_point);
    let own = [26453.8, 3879.125, 28093.06];
    let c =
        career(vec![generated(GEN, GE, [0.0; 3]), generated(GEN + 1, GE, own), generated(GEN + 2, 0x6000, [0.0; 3])]);
    let quick = BTreeMap::new();
    let views: Vec<DropView> = c.runtime_events.iter().map(|e| runtime_view(&d, &c, &quick, e)).collect();
    let v = &views[0];
    assert_eq!((v.peak, v.drop_type, v.custom_status, v.event_type), (PEAK, 3, 2, 2));
    assert_eq!((v.title.as_str(), v.selectable, bits(v.position)), ("TXT_NM_DRP_GEN", true, bits(ge_point)));
    assert_eq!(bits(views[1].position), bits(own), "the drop's own place first");
    assert_eq!((views[2].selectable, views[2].position, views[2].title.as_str()), (false, [0.0; 3], ""), "no ge_drop");
    let map = NodeMap::build(&d, true, &Inputs { runtime: views, ..Default::default() });
    let disc = &map.drops[&DROP];
    let made = &map.drops[&GEN];
    assert_eq!((bits(made.position), made.screen_x.to_bits()), (bits(disc.position), disc.screen_x.to_bits()));
    let range = &map.ranges[&DISC];
    assert_eq!(bits(map.drops[&(GEN + 1)].position), bits(xyz(transform(own, &range.world))));
    let order: Vec<u32> = map.drops_of(PEAK).map(|n| n.key).collect();
    assert_eq!(order, [DROP, GEN, GEN + 1, GEN + 2]);
    let last = map.drops[&(GEN + 2)].position;
    assert_eq!(bits(last), bits(add(map.drops[&(GEN + 1)].position, DROP_STAND_IN.1)), "after the drop before it");
    assert!(map.peaks[&PEAK].has_drops);
}

#[test]
fn the_nodes_without_a_place_take_the_rows() {
    let map = NodeMap::build(&data(), true, &Inputs::default());
    let (a, b) = (map.peaks[&ROW_A].position, map.peaks[&ROW_B].position);
    assert_eq!(bits(a), bits([-39.751, 1211.109, -17.263]));
    assert_eq!(bits(b), bits([-39.751 + 20.0, 1211.109, -17.263]));
    let drops: Vec<[u32; 3]> = ROW_DROPS.iter().map(|k| bits(map.drops[k].position)).collect();
    let first = [-51.466f32, 1210.353, -16.867];
    let second = [first[0] + 1.5, first[1] - 0.8, first[2]];
    let third = [second[0] + 1.5, second[1] - 0.8, second[2]];
    assert_eq!(drops, [bits(first), bits(second), bits(third)]);
}

#[test]
fn a_disc_range_s_node_is_the_same_before_and_after_a_rebuild_with_live_inputs() {
    let mut d = data();
    d.ge_points.insert(GE, [5.0, 6.0, 7.0]);
    let c = career(vec![generated(GEN, GE, [0.0; 3])]);
    let runtime = vec![runtime_view(&d, &c, &BTreeMap::new(), &c.runtime_events[0])];
    let names = BTreeMap::from([(DISC, "icon.png".to_string()), (PEAK, "peak.png".to_string())]);
    let live = Inputs { store: vec![store(7, STORE, [-41.0, 172.0])], runtime, names };
    for widescreen in [true, false] {
        let before = NodeMap::build(&d, widescreen, &Inputs::default());
        let after = NodeMap::build(&d, widescreen, &live);
        for key in [DISC, BARE, ROWS] {
            assert_eq!(range_bits(&before.ranges[&key]), range_bits(&after.ranges[&key]), "{key:#x}");
            let r = range_node(d.ranges.iter().find(|r| r.key == key).expect("a vault range"));
            assert_eq!(range_bits(&before.ranges[&key]), range_bits(&r), "phase 1's record");
        }
        for (key, p) in &before.peaks {
            assert_eq!(peak_bits(p), peak_bits(&after.peaks[key]), "{key:#x}");
        }
        for (key, n) in &before.drops {
            assert_eq!(drop_bits(n), drop_bits(&after.drops[key]), "{key:#x}");
        }
        assert_eq!((before.ranges[&DISC].icon.as_str(), after.ranges[&DISC].icon.as_str()), ("", "icon.png"));
        assert_eq!(after.peaks[&PEAK].icon, "peak.png");
        assert!(after.drops.contains_key(&GEN) && !before.drops.contains_key(&GEN));
    }
}

struct Flow(i64);

impl crate::game::fe::globe::scene::GlobeFlow for Flow {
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
        self.0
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

impl crate::game::fe::globe::scene::GlobeReads for Flow {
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

#[test]
fn the_drop_level_lists_a_focused_generated_drop() {
    let mut d = data();
    d.ge_points.insert(GE, [19108.42, 7005.69, 22144.88]);
    let c = career(vec![generated(GEN, GE, [0.0; 3])]);
    let runtime = vec![runtime_view(&d, &c, &BTreeMap::new(), &c.runtime_events[0])];
    let mut s = crate::game::fe::globe::scene::GlobeScene::new(d);
    s.drop_focus = GEN;
    s.update(1.0 / 30.0, 0xE, false, &Flow(3), &Flow(3));
    assert!(s.list.is_empty(), "no node: no list");
    s.rebuild_nodes(Inputs { runtime, ..Default::default() });
    s.update(1.0 / 30.0, 0xE, false, &Flow(3), &Flow(3));
    let listed: Vec<(u32, i32, bool, bool)> =
        s.list.iter().map(|e| (e.key, e.kind, e.selected, e.selectable)).collect();
    assert_eq!(listed, [(GEN, 3, true, true)], "the disc drop is of mode 0");
}
