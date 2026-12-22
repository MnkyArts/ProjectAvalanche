use serde_json::json;

use super::*;

fn read(v: serde_json::Value) -> (HudLayout, Vec<String>) {
    let mut problems = Vec::new();
    let l = HudLayout::from_json(Some(&v), &mut problems);
    (l, problems)
}

#[test]
fn a_layout_keeps_only_placed_parts_and_reads_back() {
    let mut l = HudLayout::default();
    let rest = Rest::new(RectF::new(0.2, 3.0, 126.6, 100.5));
    l.set("time", Placement { x: 16.0, y: -8.0, opacity: 60, size: 120, rest, pivot: None });
    l.set("score", Placement { rest, ..Placement::default() });
    assert_eq!(l.to_json(), json!({"time": {"x": 16, "y": -8, "opacity": 60, "size": 120, "box": [0, 3, 127, 101]}}));
    let (back, problems) = read(l.to_json());
    assert_eq!((back, problems), (l, Vec::<String>::new()));
}

#[test]
fn no_member_is_the_original_hud() {
    let mut problems = Vec::new();
    assert!(HudLayout::from_json(None, &mut problems).is_default());
    assert!(problems.is_empty());
}

#[test]
fn a_member_that_is_no_object_is_told() {
    for v in [json!([1, 2]), json!(3), json!("time"), json!(null), json!(vec![0u8; 1_000_000])] {
        let (l, problems) = read(v);
        assert!(l.is_default());
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("is not an object"), "{problems:?}");
    }
}

#[test]
fn an_unknown_part_is_left_out_and_the_rest_read() {
    let (l, problems) =
        read(json!({"nope": {"x": 1}, "time": {"x": 8, "y": 0, "opacity": 100, "size": 100, "box": [0, 0, 10, 10]}}));
    assert_eq!(l.get("time"), Placement { x: 8.0, rest: Some(Rest([0.0, 0.0, 10.0, 10.0])), ..Placement::default() });
    assert_eq!(problems, ["settings.json: `hud_layout` names no HUD part `nope`: left out"]);
}

#[test]
fn a_part_that_is_no_object_is_left_out() {
    let (l, problems) =
        read(json!({"time": [8, 0], "score": {"x": -16, "y": 8, "opacity": 50, "size": 100, "box": [1, 2, 3, 4]}}));
    assert_eq!(l.get("time"), Placement::default());
    let rest = Some(Rest([1.0, 2.0, 3.0, 4.0]));
    assert_eq!(l.get("score"), Placement { x: -16.0, y: 8.0, opacity: 50, size: 100, rest, pivot: None });
    assert_eq!(problems, ["settings.json: `hud_layout`.time is not an object: left out"]);
}

#[test]
fn missing_and_extra_fields_are_told() {
    let (l, problems) = read(json!({"time": {"x": 24, "pz": 150.0, "pw": 116.0}}));
    assert_eq!(l.get("time"), Placement { x: 24.0, ..Placement::default() });
    assert_eq!(
        problems,
        [
            "settings.json: `hud_layout`.time: no field pw, pz: left out",
            "settings.json: `hud_layout`.time.y is missing: 0 taken",
            "settings.json: `hud_layout`.time.opacity is missing: 100 taken",
            "settings.json: `hud_layout`.time.size is missing: 100 taken",
            "settings.json: `hud_layout`.time has no box: sized about its clip's origin",
        ]
    );
}

#[test]
fn a_field_that_is_no_number_takes_its_default() {
    let (l, problems) =
        read(json!({"time": {"x": "8", "y": true, "opacity": null, "size": {"v": 120}, "box": [0, 0, 1, 1]},
            "score": {"x": 8, "y": 0, "opacity": 40, "size": 100, "box": [0, 0, 1, 1]}}));
    assert_eq!(l.get("time"), Placement::default());
    assert_eq!(l.get("score").opacity, 40);
    assert_eq!(problems.len(), 4, "{problems:?}");
    assert!(problems.iter().all(|p| p.contains("is not a number")), "{problems:?}");
}

#[test]
fn numbers_out_of_range_are_clamped() {
    let b = json!([0, 0, 1, 1]);
    let (l, problems) = read(json!({
        "time": {"x": 1e300, "y": -1e300, "opacity": 250, "size": 10, "box": b},
        "score": {"x": 0.4, "y": -7.6, "opacity": -5, "size": 1e9, "box": b},
        "trick": {"x": u64::MAX, "y": i64::MIN, "opacity": 49.5, "size": 150.4, "box": b}
    }));
    let rest = Some(Rest([0.0, 0.0, 1.0, 1.0]));
    assert_eq!(l.get("time"), Placement { x: MAX_OFFSET, y: -MAX_OFFSET, opacity: 100, size: 50, rest, pivot: None });
    assert_eq!(l.get("score"), Placement { x: 0.0, y: -8.0, opacity: 0, size: 200, rest, pivot: None });
    assert_eq!(l.get("trick"), Placement { x: MAX_OFFSET, y: -MAX_OFFSET, opacity: 50, size: 150, rest, pivot: None });
    assert_eq!(problems.len(), 8, "{problems:?}");
    assert!(problems.iter().all(|p| p.contains("is out of")), "{problems:?}");
}

#[test]
fn a_placement_set_with_nan_or_infinity_is_clamped() {
    let mut l = HudLayout::default();
    let bad = Some(Rest([f32::NAN, 0.0, 1.0, 1.0]));
    l.set("time", Placement { x: f32::NAN, y: f32::INFINITY, opacity: 255, size: u16::MAX, rest: bad, pivot: None });
    assert_eq!(l.get("time"), Placement { x: 0.0, y: 0.0, opacity: 100, size: 200, rest: None, pivot: None });
    l.set("score", Placement { x: f32::NEG_INFINITY, y: 1e30, opacity: 0, size: 0, rest: None, pivot: None });
    assert_eq!(l.get("score"), Placement { x: 0.0, y: MAX_OFFSET, opacity: 0, size: 50, rest: None, pivot: None });
}

#[test]
fn many_problems_are_told_bounded() {
    let mut m = serde_json::Map::new();
    for k in 0..1_000_000 {
        m.insert(format!("part{k}"), json!({}));
    }
    m.insert("hint".into(), json!({"x": 0, "y": -40, "opacity": 100, "size": 100, "box": [0, 0, 1, 1]}));
    let member = serde_json::Value::Object(m);
    let (l, problems) = read(member.clone());
    assert_eq!(l.get("hint").y, -40.0);
    assert_eq!(problems.len(), MAX_PROBLEMS + 1);
    assert!(problems[MAX_PROBLEMS].contains("999984 more problems"), "{:?}", problems.last());
    let file = json!({"sfx": false, "music_volume": 0.25, MEMBER: member});
    let (s, problems) = crate::game::fe::ava::port_settings::PortSettings::from_json(&file);
    assert!(!s.sfx && s.music_volume == 0.25 && s.hud_layout.get("hint").y == -40.0);
    assert_eq!(problems.len(), MAX_PROBLEMS + 1);
}

#[test]
fn a_long_name_is_shown_shortened() {
    let name = "é".repeat(10_000);
    let (_, problems) = read(json!({ name: {} }));
    assert_eq!(problems.len(), 1);
    assert!(problems[0].chars().count() < 200, "{}", problems[0]);
}

#[test]
fn every_part_binds_a_name_the_hud_binds() {
    let names = super::super::HudProvider::default().binding_names();
    for e in ELEMENTS {
        assert!(names.contains(&e.binding), "{}", e.binding);
    }
}

#[test]
fn offsets_snap_to_the_grid() {
    assert_eq!(snap(11.0), 8.0);
    assert_eq!(snap(13.0), 16.0);
    assert_eq!(snap(-3.0), 0.0);
}

#[test]
fn a_box_sizes_about_its_pivot_and_moves() {
    let rest = RectF::new(100.0, 50.0, 300.0, 150.0);
    let b = placed_box(rest, [200.0, 100.0], 1.5, [10.0, -20.0]);
    assert_eq!(b, RectF::new(60.0, 5.0, 360.0, 155.0));
}

#[test]
fn a_bad_box_is_told_and_dropped() {
    for b in [json!([0, 0, 1]), json!([5, 0, 1, 1]), json!([0, 0, 1e9, 1]), json!("box"), json!([0, 0, "1", 1])] {
        let (l, problems) = read(json!({"time": {"x": 8, "y": 0, "opacity": 100, "size": 100, "box": b}}));
        assert_eq!(l.get("time"), Placement { x: 8.0, ..Placement::default() }, "{b}");
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains(".time.box is not four numbers"), "{problems:?}");
    }
}

#[test]
fn the_window_shows_its_part_of_the_stage() {
    assert_eq!(visible(16.0 / 9.0), RectF::new(0.0, 0.0, 1280.0, 720.0));
    assert_eq!(visible(32.0 / 9.0), RectF::new(-640.0, 0.0, 1920.0, 720.0));
    assert_eq!(visible(4.0 / 3.0), RectF::new(160.0, 0.0, 1120.0, 720.0));
    assert_eq!(visible(16.0 / 10.0), RectF::new(64.0, 0.0, 1216.0, 720.0));
    let wide = visible(2560.0 / 1080.0);
    assert!((wide.x0 + 213.333).abs() < 1e-3 && (wide.x1 - 1493.333).abs() < 1e-3, "{wide:?}");
    assert_eq!(visible(f64::NAN), visible(16.0 / 9.0));
}

#[test]
fn a_box_is_kept_without_the_side_moves() {
    let wide = SideMoves { left: 640.0, right: 640.0 };
    let kept = Rest::kept(RectF::new(-565.0, 38.0, 1845.5, 685.0), wide).expect("box");
    assert_eq!(kept, Rest([75.0, 38.0, 1206.0, 685.0]));
    let sd = SideMoves { left: -136.0, right: -136.0 };
    assert_eq!(kept.at_window(sd), RectF::new(211.0, 38.0, 1070.0, 685.0));
}

#[test]
fn the_part_stays_on_the_window() {
    let rest = RectF::new(1000.0, 20.0, 1200.0, 80.0);
    let pivot = [1100.0, 50.0];
    assert_eq!(limited(rest, pivot, 1.0, [700.0, 0.0], visible(32.0 / 9.0)), (1.0, [700.0, 0.0]));
    assert_eq!(limited(rest, pivot, 1.0, [700.0, 0.0], visible(16.0 / 9.0)), (1.0, [80.0, 0.0]));
    assert_eq!(limited(rest, pivot, 1.0, [700.0, 0.0], visible(4.0 / 3.0)), (1.0, [-80.0, 0.0]));
    assert_eq!(limited(rest, pivot, 1.0, [0.0, -500.0], visible(16.0 / 9.0)), (1.0, [0.0, -20.0]));
    assert_eq!(limited(rest, pivot, 2.0, [0.0, 0.0], visible(16.0 / 9.0)), (2.0, [-20.0, 10.0]));
    let frame = RectF::new(211.0, 38.0, 1070.0, 685.0);
    let (k, d) = limited(frame, [640.5, 361.5], 2.0, [0.0, 0.0], visible(4.0 / 3.0));
    assert!((k - 720.0 / 647.0).abs() < 1e-4, "{k}");
    let b = placed_box(frame, [640.5, 361.5], k, d);
    assert!(b.x0 >= 160.0 - 1e-3 && b.x1 <= 1120.0 + 1e-3 && b.y0 >= -1e-3 && b.y1 <= 720.0 + 1e-3, "{b:?}");
    let huge = RectF::new(-100.0, 0.0, 1500.0, 700.0);
    assert_eq!(limited(huge, [700.0, 350.0], 1.0, [300.0, 0.0], visible(16.0 / 9.0)), (1.0, [-60.0, 0.0]));
    assert_eq!(limited(rest, pivot, 1.0, [f32::NAN, 0.0], visible(16.0 / 9.0)), (1.0, [0.0, 0.0]));
    assert_eq!(limited(rest, pivot, f32::NAN, [8.0, 0.0], visible(16.0 / 9.0)), (1.0, [8.0, 0.0]));
}

#[test]
fn a_layout_of_enhanced_menus_own_editor_keeps_its_points() {
    let v = json!({"frame": {"x": 0, "y": 0, "opacity": 100, "size": 110, "px": 640.25, "py": 361.5}});
    let mut problems = Vec::new();
    let l = HudLayout::from_json(Some(&v), &mut problems);
    assert!(problems.is_empty(), "{problems:?}");
    let p = l.get("frame");
    assert_eq!((p.size, p.rest, p.pivot), (110, None, Some([640.25, 361.5])));
    assert_eq!(l.to_json(), v);
}
