use std::collections::HashMap;
use std::sync::Arc;

use ssx_formats::gfx::place::PlaceObject;
use ssx_formats::gfx::shape::{DefineShape, FillStyle, Shape, ShapeRecord, Styles};
use ssx_formats::gfx::types::{Matrix, Rect, Rgba};

use super::*;
use crate::geom::RectF;
use crate::library::{FrameDef, MovieDef};

pub(crate) fn po(depth: u16, ch: Option<u16>, mv: bool, tx: i32) -> PlaceObject {
    PlaceObject {
        version: 2,
        flags: u8::from(mv) | if ch.is_some() { 2 } else { 0 } | 4,
        flags3: 0,
        depth,
        class_name: None,
        character_id: ch,
        matrix: Some(Matrix { tx, ..Matrix::IDENTITY }),
        color_transform: None,
        ratio: None,
        name: None,
        clip_depth: None,
        filters: Vec::new(),
        blend_mode: None,
        cache_as_bitmap: None,
        visible: None,
        background: None,
        clip_actions: None,
    }
}

pub(crate) fn rect_shape(id: u16, w: i32, h: i32) -> DefineShape {
    let records = vec![
        ShapeRecord::StyleChange { move_to: Some((0, 0)), fill0: None, fill1: Some(1), line: None, new_styles: None },
        ShapeRecord::Straight { dx: w, dy: 0 },
        ShapeRecord::Straight { dx: 0, dy: h },
        ShapeRecord::Straight { dx: -w, dy: 0 },
        ShapeRecord::Straight { dx: 0, dy: -h },
    ];
    DefineShape {
        version: 3,
        id,
        bounds: Rect { x_min: 0, x_max: w, y_min: 0, y_max: h },
        edge_bounds: None,
        unk_reserved: 0,
        uses_fill_winding_rule: false,
        uses_non_scaling_strokes: false,
        uses_scaling_strokes: false,
        shape: Shape {
            styles: Styles { fills: vec![FillStyle::Solid(Rgba { r: 255, g: 0, b: 0, a: 255 })], lines: Vec::new() },
            records,
        },
    }
}

fn frames(tags: Vec<Vec<FrameTag>>) -> Vec<FrameDef> {
    tags.into_iter().map(|t| FrameDef { tags: t, ..Default::default() }).collect()
}

fn place(p: PlaceObject) -> FrameTag {
    FrameTag::Place(Arc::new(p))
}

pub(crate) fn movie(lib: &mut Library, root: Vec<Vec<FrameTag>>) -> MovieId {
    movie_with(lib, root, HashMap::from([("Clip".to_string(), 10)]), HashMap::new())
}

pub(crate) fn movie_with(
    lib: &mut Library,
    root: Vec<Vec<FrameTag>>,
    exports: HashMap<String, u16>,
    imports: HashMap<u16, crate::library::Import>,
) -> MovieId {
    let id = lib.movies().len();
    let mut chars = HashMap::new();
    chars.insert(1, Character::Shape(Arc::new(rect_shape(1, 200, 200))));
    chars.insert(2, Character::Shape(Arc::new(rect_shape(2, 100, 100))));
    let sprite = frames(vec![
        vec![place(po(1, Some(2), false, 0))],
        vec![place(po(1, None, true, 20))],
        vec![place(po(1, None, true, 40))],
    ]);
    let mut sprite_frames = sprite;
    sprite_frames[0].labels.push("Intro".into());
    sprite_frames[2].labels.push("Out".into());
    chars.insert(10, Character::Sprite(Arc::new(TimelineDef { movie: id, id: 10, frames: sprite_frames })));
    lib.insert_movie(MovieDef {
        path: format!("test{id}.gfx"),
        dir: String::new(),
        version: 8,
        frame_rate: 30.0,
        stage: RectF::new(0.0, 0.0, 25600.0, 14400.0),
        background: None,
        swf_name: "Test".into(),
        root: Arc::new(TimelineDef { movie: id, id: 0, frames: frames(root) }),
        chars,
        exports,
        imports,
        scaling_grids: HashMap::new(),
    })
}

pub(crate) fn empty_lib() -> Library {
    struct NoFiles;
    impl crate::fs::FileSource for NoFiles {
        fn read(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
        fn exists(&self, _: &str) -> bool {
            false
        }
        fn list(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn image(&self, path: &str) -> anyhow::Result<crate::image::ImageData> {
            anyhow::bail!("{path}: no files")
        }
    }
    Library::new(Box::new(NoFiles))
}

pub(crate) fn depth(d: u16) -> i32 {
    i32::from(d) + TIMELINE_DEPTH_OFFSET
}

#[test]
fn a_rewind_gives_the_kept_instance_its_placement() {
    use ssx_formats::gfx::types::ColorTransform;
    let mut lib = empty_lib();
    let mut tint = po(1, None, true, 300);
    tint.color_transform = Some(ColorTransform { mult: [0, 0, 0, 256], add: [153, 0, 0, 0] });
    let m = movie(&mut lib, vec![vec![place(po(1, Some(1), false, 0))], vec![], vec![place(tint)]]);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let c = p.child_at_depth(root, depth(1)).unwrap();
    p.goto_frame(&lib, root, 3, false);
    assert_ne!(p.get(c).unwrap().cxform, Cxform::IDENTITY);
    assert_eq!(p.get(c).unwrap().matrix.tx, 300.0);
    p.goto_frame(&lib, root, 1, false);
    assert_eq!(p.child_at_depth(root, depth(1)), Some(c), "the instance is kept");
    assert_eq!(p.get(c).unwrap().cxform, Cxform::IDENTITY);
    assert_eq!(p.get(c).unwrap().matrix.tx, 0.0);
    p.goto_frame(&lib, root, 3, false);
    p.set_cxform(c, Cxform { mult: [1.0, 1.0, 1.0, 0.5], add: [0.0; 4] });
    p.goto_frame(&lib, root, 1, false);
    assert_eq!(p.get(c).unwrap().cxform.mult[3], 0.5);
}

#[test]
fn a_rewind_keeps_a_script_hidden_instance_hidden() {
    let mut lib = empty_lib();
    let m = movie(
        &mut lib,
        vec![
            vec![place(po(1, Some(1), false, 0))],
            vec![place(po(1, None, true, 10))],
            vec![place(po(1, None, true, 20))],
        ],
    );
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let c = p.child_at_depth(root, depth(1)).unwrap();
    p.goto_frame(&lib, root, 3, false);
    p.set_visible(c, false);
    p.goto_frame(&lib, root, 2, false);
    assert_eq!(p.child_at_depth(root, depth(1)), Some(c), "the instance is kept");
    assert!(!p.get(c).unwrap().visible, "the script's hide survives the rewind");
    assert_eq!(p.get(c).unwrap().matrix.tx, 10.0, "the timeline still places it");
}

#[test]
fn place_move_remove_and_loop() {
    let mut lib = empty_lib();
    let m = movie(
        &mut lib,
        vec![
            vec![place(po(1, Some(1), false, 0))],
            vec![place(po(1, None, true, 100)), place(po(2, Some(2), false, 0))],
            vec![FrameTag::Remove(2)],
        ],
    );
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let a = p.child_at_depth(root, depth(1)).expect("frame 1 placed depth 1");
    assert_eq!(p.frames(root), Some((1, 3)));
    p.advance_frame(&lib);
    assert_eq!(p.get(a).unwrap().matrix.tx, 100.0, "the move keeps the instance");
    assert!(p.child_at_depth(root, depth(2)).is_some());
    p.advance_frame(&lib);
    assert!(p.child_at_depth(root, depth(2)).is_none(), "removed on frame 3");
    p.advance_frame(&lib);
    assert_eq!(p.frames(root), Some((1, 3)));
    assert_eq!(p.child_at_depth(root, depth(1)), Some(a));
    assert_eq!(p.get(a).unwrap().matrix.tx, 0.0);
}

#[test]
fn forward_goto_skips_transient_objects_and_rewind_drops_later_ones() {
    let mut lib = empty_lib();
    let m = movie(
        &mut lib,
        vec![
            vec![place(po(1, Some(1), false, 0))],
            vec![place(po(5, Some(10), false, 0))],
            vec![FrameTag::Remove(5), place(po(1, None, true, 30))],
            vec![place(po(6, Some(2), false, 7))],
        ],
    );
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let a = p.child_at_depth(root, depth(1)).unwrap();
    let before = p.instance_count();
    p.goto_frame(&lib, root, 4, false);
    assert_eq!(p.instance_count(), before + 1);
    assert_eq!(p.get(a).unwrap().matrix.tx, 30.0);
    let b = p.child_at_depth(root, depth(6)).unwrap();
    assert_eq!(p.get(b).unwrap().placed_frame, Some(4));
    p.goto_frame(&lib, root, 2, false);
    assert!(p.get(b).is_none());
    assert_eq!(p.child_at_depth(root, depth(1)), Some(a));
    assert_eq!(p.get(a).unwrap().matrix.tx, 0.0);
    let s = p.child_at_depth(root, depth(5)).unwrap();
    assert_eq!(p.frames(s), Some((1, 3)), "a placed sprite starts at its frame 1");
    assert_eq!(p.frames(root), Some((2, 4)));
}

#[test]
fn nested_sprites_play_on_their_own_and_labels_resolve() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![], vec![place(po(3, Some(10), false, 0))], vec![]]);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    p.advance_frame(&lib);
    let s = p.child_at_depth(root, depth(3)).unwrap();
    assert_eq!(p.frames(s), Some((1, 3)), "not advanced in the tick that made it");
    p.advance_frame(&lib);
    assert_eq!(p.frames(s), Some((2, 3)));
    let inner = p.child_at_depth(s, depth(1)).unwrap();
    assert_eq!(p.get(inner).unwrap().matrix.tx, 20.0);
    assert!(p.goto_label(&lib, s, "out", false));
    assert_eq!(p.get(inner).unwrap().matrix.tx, 40.0);
    assert!(!p.goto_label(&lib, s, "missing", false));
    p.stop(root);
    p.advance_frame(&lib);
    assert_eq!(p.frames(root), Some((3, 3)), "the root stopped, its child sprite plays on");
    assert_eq!(p.frames(s), Some((3, 3)), "stopped by gotoAndStop");
    p.play(s);
    p.advance_frame(&lib);
    assert_eq!(p.frames(s), Some((1, 3)), "looped");
}

#[test]
fn script_api_attach_duplicate_swap() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![place(po(1, Some(1), false, 0))]]);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    assert_eq!(p.next_highest_depth(root), 0);
    let c = p.attach_movie(&lib, root, "Clip", "mcClip", 5).unwrap();
    assert_eq!(p.child_by_name(root, "mcClip", true), Some(c));
    assert_eq!(p.path(c), "_level0.mcClip");
    assert_eq!(p.next_highest_depth(root), 6);
    let d = p.duplicate_movie_clip(&lib, c, "mcCopy", 7).unwrap();
    assert_eq!(p.get(d).unwrap().character, p.get(c).unwrap().character);
    p.swap_depths(c, 7);
    assert_eq!(p.child_at_depth(root, 7), Some(c));
    assert_eq!(p.child_at_depth(root, 5), Some(d));
    let e = p.create_empty_movie_clip(root, "holder", 20).unwrap();
    assert!(p.children(e).is_empty());
    p.remove(c);
    assert!(p.get(c).is_none() && p.child_at_depth(root, 7).is_none());
    let f = p.attach_movie(&lib, root, "Clip", "again", 8).unwrap();
    assert!(p.get(c).is_none() && p.get(f).is_some());
}

#[test]
fn advance_catches_up_at_most_two_frames() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]]);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    assert_eq!(p.tick(&lib, 0.5 / 30.0), 0);
    assert_eq!(p.tick(&lib, 4.6 / 30.0), 3);
    assert_eq!(p.frames(root), Some((4, 8)));
    assert_eq!(p.tick(&lib, 0.0), 2);
    assert_eq!(p.frames(root), Some((6, 8)));
}

#[test]
fn no_invisible_advance_freezes_the_hidden_clip_but_not_a_child_shown_again() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    let mut p = Player::new();
    p.script_events = true;
    p.no_invisible_advance = true;
    let root = p.load_level(&lib, m, 0);
    let buffer = p.attach_movie(&lib, root, "Clip", "mcBuffer", 1).unwrap();
    let loader = p.attach_movie(&lib, buffer, "Clip", "mcImageLoader", 2).unwrap();
    for id in [buffer, loader] {
        p.get_mut(id).unwrap().scripted = true;
    }
    p.set_visible(buffer, false);
    assert!(!p.get(buffer).unwrap().visible);
    assert!(p.get(buffer).unwrap().advance_hidden);
    assert!(p.get(loader).unwrap().visible, "hiding the buffer leaves the loader's _visible alone");
    assert!(p.get(loader).unwrap().advance_hidden, "hiding the buffer copied its no-advance flag to the loader");
    p.set_visible(loader, true);
    assert!(!p.get(loader).unwrap().advance_hidden, "the loader's own _visible clears its flag again");
    p.advance_frame(&lib);
    p.take_actions();
    p.advance_frame(&lib);
    let entered: Vec<InstanceId> = p
        .take_actions()
        .into_iter()
        .filter_map(|a| match a {
            QueuedAction::EnterFrame { instance } => Some(instance),
            _ => None,
        })
        .collect();
    assert_eq!(entered, vec![loader], "the hidden clip's child still gets onEnterFrame");
    assert_eq!(p.frames(buffer), Some((1, 3)), "the hidden clip's timeline holds");
    assert_eq!(p.frames(loader), Some((3, 3)), "its visible child plays on");
}

#[test]
fn a_parent_hide_and_show_keeps_a_hidden_childs_visible_flag() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    let mut p = Player::new();
    p.no_invisible_advance = true;
    let root = p.load_level(&lib, m, 0);
    let panel = p.attach_movie(&lib, root, "Clip", "mcPanel", 1).unwrap();
    let icon = p.attach_movie(&lib, panel, "Clip", "mcIcon", 2).unwrap();
    let glow = p.attach_movie(&lib, icon, "Clip", "mcGlow", 3).unwrap();
    p.set_visible(icon, false);
    assert!(p.get(icon).unwrap().advance_hidden);
    assert!(p.get(glow).unwrap().advance_hidden, "the copy reaches the whole sprite subtree");
    p.set_visible(panel, false);
    p.set_visible(panel, true);
    assert!(p.get(panel).unwrap().visible);
    assert!(!p.get(icon).unwrap().visible, "the script's hide of the icon survives the panel's hide and show");
    assert!(!p.get(icon).unwrap().advance_hidden, "the panel's show copied its cleared flag down");
    assert!(!p.get(glow).unwrap().advance_hidden);
    let mut q = Player::new();
    let root = q.load_level(&lib, m, 0);
    let clip = q.attach_movie(&lib, root, "Clip", "mcClip", 1).unwrap();
    q.set_visible(clip, false);
    assert!(!q.get(clip).unwrap().visible && !q.get(clip).unwrap().advance_hidden);
}

pub(crate) fn text_movie(lib: &mut Library) -> MovieId {
    text_movie_from(lib, None)
}

pub(crate) fn text_movie_from(lib: &mut Library, origin: Option<crate::fs::PackageOrigin>) -> MovieId {
    let id = lib.movies().len();
    let field = EditText {
        id: 3,
        bounds: Rect { x_min: -40, x_max: 4000, y_min: -40, y_max: 800 },
        flags1: 0x80 | EditText::READ_ONLY,
        flags2: 0,
        font_id: None,
        font_class: None,
        font_height: Some(400),
        color: None,
        max_length: None,
        layout: None,
        variable_name: String::new(),
        initial_text: Some("Hi".into()),
    };
    let mut chars = HashMap::new();
    chars.insert(3, Character::EditText(Arc::new(field)));
    let mut at = po(1, Some(3), false, 1000);
    at.matrix = Some(Matrix { tx: 1000, ty: 500, ..Matrix::IDENTITY });
    let movie = MovieDef {
        path: format!("test{id}.gfx"),
        dir: String::new(),
        version: 8,
        frame_rate: 30.0,
        stage: RectF::new(0.0, 0.0, 25600.0, 14400.0),
        background: None,
        swf_name: "Test".into(),
        root: Arc::new(TimelineDef { movie: id, id: 0, frames: frames(vec![vec![place(at)]]) }),
        chars,
        exports: HashMap::new(),
        imports: HashMap::new(),
        scaling_grids: HashMap::new(),
    };
    lib.insert_movie_from(movie, origin)
}

#[test]
fn a_text_fields_position_is_its_rectangles_corner() {
    let mut lib = empty_lib();
    let m = text_movie(&mut lib);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let c = p.child_at_depth(root, depth(1)).expect("the field is placed");
    let i = p.get(c).unwrap();
    let g = i.geom.expect("the load made the record");
    assert_eq!((g.x, g.y), (960, 460), "the corner (−40, −40) under the translation (1000, 500)");
    assert!(!i.transformed_by_script, "the load's record does not stop the timeline's moves");
    assert!(!p.text_state(c).unwrap().corner_stale);
    p.set_text(&mut lib, c, "Hello", false);
    assert!(p.text_state(c).unwrap().corner_stale, "the text setter marks the corner (0x826CE350)");
    assert_eq!(p.text_geom(c).map(|g| (g.x, g.y)), Some((960, 460)));
    assert!(!p.text_state(c).unwrap().corner_stale);
    let before = p.get(c).unwrap().matrix;
    assert!(p.set_text_size(&lib, c, false, 50.0));
    let t = p.text_state(c).unwrap();
    assert_eq!((t.bounds.x0, t.bounds.x1), (-40.0, 960.0), "x₁ = x₀ + 50 × 20");
    assert_eq!((t.layout.text_rect.x0, t.layout.text_rect.x1), (0.0, 920.0), "inside the gutters");
    assert!(t.corner_stale);
    assert_eq!(p.get(c).unwrap().matrix, before, "the matrix is not scaled");
    assert!(!p.set_text_size(&lib, root, false, 50.0), "a sprite is not a text field");
}

#[test]
fn the_text_corner_arithmetic() {
    let b = RectF::new(-40.0, -40.0, 4000.0, 800.0);
    let id = Mat2d { tx: 1000.0, ty: 500.0, ..Mat2d::IDENTITY };
    assert_eq!(corner_setter_value(&id, &b, 2000.0, false), 102.0);
    assert_eq!(corner_setter_value(&id, &b, 2000.0, true), 102.0);
    let moved = Mat2d { tx: 2040.0, ..id };
    assert_eq!(text_field::corner(&moved, &b).0, 2000);
    let wide = Mat2d { a: 2.0, tx: 100.0, ..Mat2d::IDENTITY };
    assert_eq!(corner_setter_value(&wide, &b, 2000.0, false), 104.0);
    assert_eq!(text_field::corner(&Mat2d { tx: 2080.0, ..wide }, &b).0, 2000);
    let flat = Mat2d { a: 0.0, b: 0.0, c: 0.0, d: 0.0, tx: 100.0, ty: 0.0 };
    assert_eq!(corner_setter_value(&flat, &b, 2000.0, false), f64::from(100.0f32 * 0.05f32));
    let half = Mat2d { a: 2.0, d: 0.5, tx: 100.0, ty: -30.0, ..Mat2d::IDENTITY };
    assert_eq!(text_field::corner(&half, &b), (20, -50));
    assert_eq!((round_half_away(2.5), round_half_away(-2.5), round_half_away(-0.4)), (3, -3, 0));
    assert_eq!(round_half_away(f64::NAN), i32::MIN, "fctiwz of NaN");
}

#[test]
fn a_texts_files_stay_inside_the_front_end() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    for bad in ["http://example.com/a.css", "c:/x.css", "file:///etc/passwd", "../../etc/passwd", "a/../../b.css", ""] {
        let why = lib.css_file(Some(m), bad).expect_err(bad);
        assert!(why.contains("not a path inside"), "{bad}: {why}");
    }
    let why = lib.css_file(Some(m), "mods/other/a.css").expect_err("another package");
    assert!(why.contains("another package"), "{why}");
    assert!(lib.css_file(None, "ok/missing.css").expect_err("missing").contains("no such file"));
    let srcs = ["img://../../x.png", "imgps://c:/x", "img://mods/other/x.png", "img://http://x"];
    lib.load_text_images(m, srcs.iter().copied().chain(["img://fine.png"]));
    for src in srcs.iter().chain(&["img://fine.png"]) {
        assert_eq!(lib.text_image(m, src, &[]), None, "{src}");
    }
    let refused = lib.log.iter().filter(|l| l.starts_with("text image refused")).count();
    assert_eq!(refused, srcs.len(), "{:?}", lib.log);
    assert!(lib.log.iter().any(|l| l.starts_with("text image img://fine.png")), "a failed load is logged");
    assert_eq!(lib.text_image(m, "../x", &[]), None);
}

#[test]
fn a_gamer_picture_draws_the_player_icon_in_its_textures_side() {
    use std::sync::Mutex;

    use crate::fs::FileSource;
    use crate::library::{GAMER_PICTURE_ICON, MAX_TEXT_IMAGE_SRC_BYTES, gamer_picture_side, is_gamer_picture};
    const ICON_FILE: &str = "data/common/fe/assets/gamertagicons/player.dds";
    struct Asked(Arc<Mutex<Vec<String>>>);
    impl Asked {
        fn ask(&self, path: &str) -> bool {
            if let Ok(mut a) = self.0.lock() {
                a.push(path.to_string());
            }
            path.eq_ignore_ascii_case(ICON_FILE)
        }
    }
    impl FileSource for Asked {
        fn read(&self, path: &str) -> Option<Vec<u8>> {
            self.ask(path).then(|| b"DDS ".to_vec())
        }
        fn exists(&self, path: &str) -> bool {
            self.ask(path)
        }
        fn list(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn image(&self, path: &str) -> anyhow::Result<crate::image::ImageData> {
            anyhow::ensure!(self.ask(path), "{path}: no such file");
            Ok(crate::image::ImageData { width: 64, height: 64, rgba: vec![255; 64 * 64 * 4], source: path.into() })
        }
    }
    let asked = Arc::new(Mutex::new(Vec::new()));
    let mut lib = Library::new(Box::new(Asked(asked.clone())));
    let m = movie(&mut lib, vec![vec![]]);
    let large = [
        "img://gamerpic://0_me_1@local.dds",
        "img://gamerpic://2_anna_1.dds",
        "imgps://gamerpic://1_x_1@local.dds",
        "img://gamerpic://0_a_b c_1.dds",
        "img://gamerpic://0_a_1",
        "img://gamerpic:// +5_me_\t1.dds",
        "img://gamerpic://0_me_-4294967295.dds",
        "img://gamerpic://0_me_4294967297.dds",
    ];
    let small = [
        "img://gamerpic://3_me_0@local.dds",
        "img://gamerpic://2_anna_0.dds",
        "imgps://gamerpic://0_x_0.dds",
        "img://gamerpic://3__0.dds",
        "img://gamerpic://0_me_2.dds",
        "img://gamerpic://-1_me_-1x.dds",
    ];
    let own = lib.load_movie(GAMER_PICTURE_ICON).expect("the icon loads");
    for (srcs, side) in [(&large[..], 64), (&small[..], 32)] {
        let ids: Vec<_> = srcs.iter().map(|s| lib.load_movie(s).unwrap_or_else(|e| panic!("{s}: {e:#}"))).collect();
        assert!(ids.iter().all(|&id| id == ids[0] && id != own), "one movie per side, not the icon path's: {ids:?}");
        let def = lib.movie(ids[0]);
        let px = side as f32 * 20.0;
        assert_eq!(def.stage, RectF::new(0.0, 0.0, px, px));
        let Some(crate::library::Character::Bitmap(b)) = def.chars.get(&1) else { panic!("no bitmap") };
        assert_eq!((b.rect, b.size), ([0, 0, 64, 64], [side, side]));
        lib.load_text_images(m, srcs.iter().copied());
        for src in srcs {
            assert!(is_gamer_picture(src) && gamer_picture_side(src) == Some(side), "{src}");
            let b = lib.text_image(m, src, &[]).unwrap_or_else(|| panic!("{src}: no image"));
            assert_eq!((b.rect, b.size), ([0, 0, 64, 64], [side, side]), "{src}");
        }
    }
    assert_eq!(lib.text_image_sources(None), 2, "the gamer pictures of one side share one entry");
    let bad = [
        "img://gamerpic://0_me.dds",
        "img://gamerpic://x_me_1.dds",
        "img://gamerpic://1x_me_1.dds",
        "img://gamerpic://0_me_.dds",
        "img://gamerpic://0_me_+.dds",
        "img://gamerpic:0_me_1.dds",
        "img://gamerpic://0_Mr.X_1",
        "imgps://gamerpic://_0_1.dds",
    ];
    let long = format!("img://gamerpic://0_{}_1.dds", "x".repeat(MAX_TEXT_IMAGE_SRC_BYTES));
    let before = asked.lock().map(|a| a.len()).unwrap_or(usize::MAX);
    for src in bad {
        assert!(is_gamer_picture(src) && gamer_picture_side(src).is_none(), "{src}");
        let why = lib.load_movie(src).expect_err(src);
        assert!(format!("{why:#}").contains("does not open"), "{src}: {why:#}");
    }
    lib.load_text_images(m, bad.iter().copied().chain([long.as_str()]));
    for src in bad.iter().copied().chain([long.as_str()]) {
        assert_eq!(lib.text_image(m, src, &[]), None, "{}", crate::avm1::cut(src, 64));
    }
    assert_eq!(asked.lock().map(|a| a.len()).unwrap_or(usize::MAX), before, "no file asked for");
    assert_eq!(lib.log.iter().filter(|l| l.contains("a gamer picture the handler does not open")).count(), bad.len());
    assert!(lib.log.iter().any(|l| l.starts_with("text image refused") && l.contains("bytes (at most")));
    for other in ["img://assets/gamertagIcons/player.dds", "gamerpic://0_me_1.dds", "img://http://gamerpic:x"] {
        assert!(!is_gamer_picture(other) && gamer_picture_side(other).is_none(), "{other}");
    }
}

#[test]
fn text_images_leave_the_log_bounded() {
    use crate::library::{MAX_TEXT_IMAGE_FILES, MAX_TEXT_IMAGE_LOG};
    let mut lib = empty_lib();
    let m = text_movie(&mut lib);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let c = p.child_at_depth(root, depth(1)).expect("the field is placed");
    p.update_text(&lib, c, |t| t.html_flag = true);
    let before = lib.log.len();
    for round in 0..20 {
        for part in 0..4 {
            let html: String = (0..250).map(|i| format!("<img src=\"img://r{round}/p{part}/{i}.png\">")).collect();
            p.set_text(&mut lib, c, &html, true);
        }
    }
    assert_eq!(lib.log.len() - before, MAX_TEXT_IMAGE_LOG + 1, "{:?}", &lib.log[before..]);
    let last = lib.log.last().expect("the closing line");
    assert!(last.contains("the disc's movies") && last.contains("later ones are not"), "{last}");
    assert_eq!(lib.text_image_sources(None), MAX_TEXT_IMAGE_FILES);
}

#[test]
fn one_packages_text_images_leave_anothers_loading() {
    use crate::fs::{FileSource, PackageOrigin};
    use crate::library::{MAX_TEXT_IMAGE_FILES, MAX_TEXT_IMAGE_LOG};
    use ssx_content::ui::write::{Tags, movie};
    struct Files(HashMap<String, Vec<u8>>);
    impl FileSource for Files {
        fn read(&self, path: &str) -> Option<Vec<u8>> {
            self.0.get(path).cloned()
        }
        fn exists(&self, path: &str) -> bool {
            self.0.contains_key(path) || path.ends_with("/ok.dds") || path.contains("/big")
        }
        fn list(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn image(&self, path: &str) -> anyhow::Result<crate::image::ImageData> {
            let side = match path {
                p if p.ends_with("/ok.dds") => 2,
                p if p.contains("/big") => 4096,
                _ => anyhow::bail!("{path}: no such image"),
            };
            Ok(crate::image::ImageData { width: side, height: side, rgba: Vec::new(), source: path.into() })
        }
        fn package_origin(&self, path: &str) -> Option<PackageOrigin> {
            let p = path.strip_prefix("data/common/fe/views/")?.strip_suffix(".gfx")?;
            let id = ssx_content::ui::movie_id(path, false)?;
            (p != "disc").then(|| PackageOrigin { id, source: p.into() })
        }
    }
    let mut t = Tags::new();
    t.show_frame();
    let bytes = movie(8, 640, 480, 30, &t, false);
    let files = ["a", "b", "c", "disc"].map(|p| (format!("data/common/fe/views/{p}.gfx"), bytes.clone()));
    let mut lib = Library::new(Box::new(Files(files.into_iter().collect())));
    let [a, b, c, disc] = ["a", "b", "c", "disc"].map(|p| lib.load_movie(&format!("views/{p}.gfx")).expect(p));
    assert_eq!(lib.origin(a).map(|o| o.source.as_str()), Some("a"));
    assert!(lib.origin(disc).is_none());
    let before = lib.log.len();
    let bad: Vec<String> = (0..100)
        .flat_map(|i| {
            [format!("img://../x{i}.png"), format!("img://mods/a/missing{i}.dds"), format!("img://mods/b/{i}.dds")]
        })
        .collect();
    lib.load_text_images(a, bad.iter().map(String::as_str));
    lib.load_text_images(a, ["img://mods/a/ok.dds"]);
    assert_eq!(lib.text_image_sources(Some("a")), MAX_TEXT_IMAGE_FILES);
    assert_eq!(lib.text_image(a, "img://mods/a/ok.dds", &[]), None, "a's budget is spent");
    assert_eq!(lib.log.len() - before, MAX_TEXT_IMAGE_LOG + 1);
    lib.load_text_images(b, ["img://mods/b/ok.dds"]);
    lib.load_text_images(disc, ["img://components/ok.dds"]);
    assert!(lib.text_image(b, "img://mods/b/ok.dds", &[]).is_some(), "{:?}", lib.log);
    assert!(lib.text_image(disc, "img://components/ok.dds", &[]).is_some());
    let big: Vec<String> = (0..5).map(|i| format!("img://mods/c/big{i}.dds")).collect();
    lib.load_text_images(c, big.iter().map(String::as_str));
    let drawn: Vec<bool> = big.iter().map(|s| lib.text_image(c, s, &[]).is_some()).collect();
    assert_eq!(drawn, [true, true, true, true, false]);
    assert!(lib.log.last().is_some_and(|l| l.contains("past") && l.contains("package c")), "{:?}", lib.log.last());
}

#[test]
fn a_set_texts_images_load_with_it() {
    let mut lib = empty_lib();
    let m = text_movie(&mut lib);
    let mut p = Player::new();
    let root = p.load_level(&lib, m, 0);
    let c = p.child_at_depth(root, depth(1)).expect("the field is placed");
    p.update_text(&lib, c, |t| t.html_flag = true);
    let tries = |lib: &Library| lib.log.iter().filter(|l| l.starts_with("text image img://late.png")).count();
    assert_eq!(tries(&lib), 0);
    p.set_text(&mut lib, c, "a <img src=\"img://late.png\"> b", true);
    assert_eq!(tries(&lib), 1, "{:?}", lib.log);
    assert_eq!(p.text_state(c).map(|t| t.images.len()), Some(1));
    p.set_text(&mut lib, c, "<img src=\"img://late.png\" width=\"9\">", true);
    assert_eq!(tries(&lib), 1, "loaded (here: failed) once");
    p.set_text(&mut lib, c, "<img src=\"img://late.png\">", false);
    assert_eq!(p.text_state(c).map(|t| t.images.len()), Some(0), "plain text has no images");
}

fn importer(lib: &mut Library, from: MovieId, export: Option<&str>) -> MovieId {
    let exports = export.map(|e| HashMap::from([(e.to_string(), 10)])).unwrap_or_default();
    let target = Some(crate::library::CharRef { movie: from, id: 10 });
    let import = crate::library::Import { url: lib.movie(from).path.clone(), name: "Clip".into(), target };
    movie_with(lib, vec![vec![]], exports, HashMap::from([(100, import)]))
}

#[test]
fn an_unloaded_movie_leaves_the_importers_attach_searches() {
    let mut lib = empty_lib();
    let stage = movie(&mut lib, vec![vec![]]);
    let grid = movie(&mut lib, vec![vec![]]);
    let menu = importer(&mut lib, grid, Some("Tile"));
    let keyboard = importer(&mut lib, grid, None);
    let mut p = Player::new();
    let root = p.load_level(&lib, stage, 0);
    let (m, k, g) = (
        p.create_empty_movie_clip(root, "menu", 1).unwrap(),
        p.create_empty_movie_clip(root, "keyboard", 2).unwrap(),
        p.create_empty_movie_clip(root, "grid", 3).unwrap(),
    );
    p.load_into(&lib, m, menu);
    p.load_into(&lib, g, grid);
    p.load_into(&lib, k, keyboard);
    assert!(p.attach_movie(&lib, g, "Tile", "t", 1).is_none(), "the newest importer (the keyboard) ends the walk");
    p.unload_clip(k);
    let kept = p.get(k).expect("the clip keeps its place");
    assert_eq!((kept.movie, kept.name.as_str()), (stage, "keyboard"), "an empty clip of the parent's movie");
    assert!(p.children(k).is_empty());
    assert!(p.attach_movie(&lib, g, "Tile", "t", 1).is_some(), "the menu's export is found again");
}

#[test]
fn the_walk_follows_the_roots_list_not_the_parse_order() {
    let mut lib = empty_lib();
    let stage = movie(&mut lib, vec![vec![]]);
    let column = movie(&mut lib, vec![vec![]]);
    let menu = importer(&mut lib, column, None);
    let first = importer(&mut lib, menu, None);
    let later = importer(&mut lib, menu, Some("Cell"));
    let mut p = Player::new();
    let root = p.load_level(&lib, stage, 0);
    let clip = |p: &mut Player, name: &str, depth: i32| p.create_empty_movie_clip(root, name, depth).unwrap();
    let (a, b, m, c) = (clip(&mut p, "a", 1), clip(&mut p, "b", 2), clip(&mut p, "m", 3), clip(&mut p, "c", 4));
    p.load_into(&lib, a, first);
    p.load_into(&lib, m, menu);
    p.load_into(&lib, c, column);
    assert_eq!(p.root_movies(), [column, menu, first, stage]);
    assert!(p.attach_movie(&lib, c, "Cell", "x", 1).is_none(), "the first view exports no cell");
    p.unload_clip(a);
    p.unload_clip(m);
    p.load_into(&lib, b, later);
    p.load_into(&lib, m, menu);
    assert_eq!(p.root_movies(), [menu, later, column, stage], "the menu's node is new, before the later view");
    assert!(p.attach_movie(&lib, c, "Cell", "x", 1).is_some(), "the menu, then the view that imports it");
    let cell = [later, menu, later, column, stage];
    assert_eq!(p.root_movies(), cell, "the attached cell, of another definition than its parent's, holds a node");
    p.load_into(&lib, m, menu);
    assert_eq!(p.root_movies(), cell, "a movie loaded again over itself keeps its node where it is");
    p.remove(b);
    assert_eq!(p.root_movies(), [later, menu, column, stage], "a node goes with its last sprite");
    p.remove(root);
    assert!(p.root_movies().is_empty());
}

#[test]
fn a_cleared_player_answers_no_old_handle() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![place(po(1, Some(1), false, 0)), place(po(2, Some(2), false, 0))]]);
    let mut p = Player::new();
    p.script_events = true;
    p.hud_extra = 12.0;
    let root = p.load_level(&lib, m, 0);
    let a = p.child_at_depth(root, depth(1)).expect("placed");
    let b = p.child_at_depth(root, depth(2)).expect("placed");
    let peak = p.peak_instances;
    p.clear();
    assert!(p.levels.is_empty() && p.take_actions().is_empty());
    assert!(p.get(root).is_none() && p.get(a).is_none() && p.get(b).is_none());
    assert!(p.script_events && p.hud_extra == 12.0 && p.peak_instances == peak);
    let root2 = p.load_level(&lib, m, 0);
    let a2 = p.child_at_depth(root2, depth(1)).expect("placed again");
    let new = [root2, a2, p.child_at_depth(root2, depth(2)).expect("placed again")];
    for old in [root, a, b] {
        assert!(p.get(old).is_none(), "{old:?}");
        assert!(!new.contains(&old), "{old:?}");
    }
    assert_eq!(root2.index, 0);
    assert_eq!(root2.generation, root.generation + 1);
}
