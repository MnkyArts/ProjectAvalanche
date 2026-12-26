use super::colour::{self, Editor, Part};
use super::hotkey::{Assigned, Hotkeys};
use super::input::{move_by, move_tile, page_by, tab};
use super::model::{Kind, Value};
use super::{Level, Mods, PageEntry, Place, TILE_COLUMNS, TILE_ROWS, Window, page_entries, sample};

#[test]
fn the_samples_check_and_hold_every_kind_of_row() {
    let (s, p) = (sample::settings(), sample::player());
    s.check().unwrap();
    p.check().unwrap();
    let kinds: Vec<&Kind> = s.pages.iter().chain(&p.pages).flat_map(|pg| pg.rows.iter().map(|r| &r.kind)).collect();
    let has = |f: fn(&Kind) -> bool| kinds.iter().any(|k| f(k));
    assert!(has(|k| matches!(k, Kind::Header)) && has(|k| matches!(k, Kind::Label { .. })));
    assert!(
        has(|k| matches!(k, Kind::Action { confirm: None })) && has(|k| matches!(k, Kind::Action { confirm: Some(_) }))
    );
    assert!(has(|k| matches!(k, Kind::Toggle { .. })) && has(|k| matches!(k, Kind::Choice { .. })));
    assert!(has(|k| matches!(k, Kind::Slider { .. })) && has(|k| matches!(k, Kind::Number { .. })));
    assert!(has(|k| matches!(k, Kind::Text { .. })) && has(|k| matches!(k, Kind::Page { .. })));
    assert!(has(|k| matches!(k, Kind::List { search: true, tiles: false, .. })));
    assert!(has(|k| matches!(k, Kind::List { tiles: true, .. })));
    assert!(has(|k| matches!(k, Kind::Colour { wheel: true, .. })) && has(|k| matches!(k, Kind::Canvas { .. })));
}

#[test]
fn values_are_checked_as_the_rows_own() {
    let mut m = sample::settings();
    m.set("main", "toggle", Value::Bool(true)).unwrap();
    assert!(matches!(m.row("main", "toggle").unwrap().kind, Kind::Toggle { on: true }));
    assert!(m.set("main", "toggle", Value::Index(0)).is_err());
    assert!(m.set("main", "choice", Value::Index(3)).is_err());
    assert!(m.set("main", "slider", Value::Number(1000.0)).is_err());
    assert!(matches!(m.row("main", "slider").unwrap().kind, Kind::Slider { value: 100.0, .. }));
    assert!(m.set("main", "nothing", Value::Bool(true)).is_err());
    m.check().unwrap();
}

fn on(place: Place, menus: Vec<super::model::Menu>) -> Mods {
    let mut m = Mods { menus, ..Default::default() };
    m.stack.push(Level { place, window: Window::default() });
    m.filter();
    m
}

#[test]
fn the_focus_skips_what_takes_none() {
    let place = Place::Page { package: "sample.settings".into(), page: "main".into() };
    let mut m = on(place, vec![sample::settings()]);
    move_by(&mut m, 1);
    assert_eq!(m.window().selected(), 1, "the header skipped");
    move_by(&mut m, -1);
    assert_eq!(m.window().selected(), 11, "round to the last row");
    move_by(&mut m, -1);
    assert_eq!(m.window().selected(), 10);
    page_by(&mut m, -1);
    assert_eq!(m.window().selected(), 1, "a window up: the first row that takes the focus");
    page_by(&mut m, 1);
    assert!(m.window().selected() >= 9 && m.window().first > 0);
}

#[test]
fn a_canvas_covers_its_rows() {
    let s = sample::settings();
    let entries = page_entries(s.page("advanced").unwrap());
    assert_eq!(entries.len(), 1 + 3 + 14, "the colour row, the canvas's three, the 14 options");
    let parts: Vec<(usize, u8)> = entries[..5].iter().map(|e| (e.row, e.part)).collect();
    assert_eq!(parts, [(0, 0), (1, 0), (1, 1), (1, 2), (2, 0)]);
    assert_eq!(entries[3], PageEntry { row: 1, part: 2 });
    let place = Place::Page { package: "sample.settings".into(), page: "advanced".into() };
    let mut m = on(place, vec![s]);
    m.rows = 4;
    m.stack[0].window.rows = 4;
    assert_eq!(m.focusable()[..5], [true, true, false, false, true]);
    move_by(&mut m, 1);
    assert_eq!((m.window().selected(), m.window().first), (1, 0));
    move_by(&mut m, 1);
    assert_eq!(m.window().selected(), 4, "the canvas's other rows skipped");
    move_by(&mut m, -1);
    move_by(&mut m, -1);
    move_by(&mut m, 1);
    assert_eq!(m.window().selected(), 1);
    assert!(m.window().first <= 1 && m.window().first + 4 >= 4, "the whole canvas shown");
}

#[test]
fn a_list_scrolls_tabs_and_searches() {
    let place = Place::List { package: "sample.player".into(), page: "main".into(), row: "songs".into() };
    let mut m = on(place, vec![sample::player()]);
    assert_eq!(m.len(), 1000);
    move_by(&mut m, -1);
    assert_eq!(m.window().selected(), 0, "no wrap in a list");
    for _ in 0..20 {
        page_by(&mut m, 1);
    }
    assert_eq!((m.window().selected(), m.window().first), (180, 172));
    assert!(tab(&mut m, -1));
    assert_eq!((m.tab, m.len(), m.window().selected()), (2, 80, 0));
    assert!(tab(&mut m, 1));
    m.search = "GLACIER".into();
    m.filter();
    assert_eq!(m.len(), 200);
    m.search = "0999".into();
    m.filter();
    assert_eq!(m.len(), 1);
}

#[test]
fn the_scroll_bar_shows_only_when_the_rows_do_not_fit() {
    let rows = Window::default().rows;
    let mut m = on(Place::Packages, vec![sample::settings(), sample::player()]);
    assert!(m.rows_shown() && m.len() == 2 && m.len() <= rows);
    assert!(!m.scroll_shown(), "two packages fit the window");
    m.menus = (0..=rows).map(|_| sample::settings()).collect();
    m.filter();
    assert!(m.scroll_shown(), "{} rows past a window of {rows}", m.len());
    m.menus.truncate(rows);
    assert!(!m.scroll_shown(), "exactly a window");
    let place = Place::List { package: "sample.player".into(), page: "main".into(), row: "songs".into() };
    let m = on(place, vec![sample::player()]);
    assert!(m.scroll_shown(), "1000 songs");
    let place = Place::List { package: "sample.player".into(), page: "main".into(), row: "albums".into() };
    let m = on(place, vec![sample::player()]);
    assert!(m.len() > rows && !m.rows_shown() && !m.scroll_shown(), "tiles have no bar");
    let view = include_str!("../../../../../../../assets/fe/views/ava_modmenu.json");
    assert!(view.contains(r#"{"target": "mcScrollBar", "data": "ava_modmenu", "field": "bScroll"}"#));
}

#[test]
fn tiles_move_on_their_grid() {
    let place = Place::List { package: "sample.player".into(), page: "main".into(), row: "albums".into() };
    let mut m = on(place, vec![sample::player()]);
    assert!(m.tiles());
    m.stack[0].window.rows = TILE_COLUMNS * TILE_ROWS;
    assert_eq!(m.len(), 40);
    move_tile(&mut m, -1);
    assert_eq!(m.window().selected(), 0);
    move_tile(&mut m, TILE_COLUMNS as i64 * 4);
    assert_eq!((m.window().selected(), m.window().first), (20, 10));
    move_tile(&mut m, 1000);
    assert_eq!((m.window().selected(), m.window().first), (39, 25), "the last grid row at the bottom");
    move_tile(&mut m, -3);
    assert_eq!(m.window().first % TILE_COLUMNS, 0);
}

#[test]
fn the_colour_editor_keeps_its_colour() {
    for rgb in [0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x3399FF, 0x123456, 0xFDD835, 0x808080] {
        let (h, s, v) = colour::rgb_hsv(rgb);
        assert_eq!(colour::hsv_rgb(h, s, v), rgb, "{rgb:06X}");
    }
    let s = sample::settings();
    let row = s.row("advanced", "tint").unwrap();
    let mut e = Editor::of(row, &[0x112233]).unwrap();
    assert_eq!(e.parts, [Part::Wheel, Part::Bright, Part::Swatches, Part::Recent]);
    assert_eq!((e.rgb(), e.swatch), (0x3399FF, 6), "opens at the row's colour, its swatch selected");
    let Kind::Colour { swatches, .. } = &row.kind else { unreachable!() };
    e.next_part(-1);
    assert_eq!(e.part, Part::Recent, "the parts go round");
    e.next_part(-1);
    e.nudge(1, 0, swatches, &[]);
    assert_eq!((e.swatch, e.rgb()), (7, 0x8E24AA));
    e.nudge(1, 0, swatches, &[]);
    assert_eq!(e.swatch, 7, "a list of swatches stops at its end");
    e.part = Part::Wheel;
    for _ in 0..100 {
        e.nudge(1, 1, swatches, &[]);
    }
    let (x, y) = e.cursor;
    assert!((x * x + y * y).sqrt() <= 1.0 + 1e-4, "the cursor stays on the wheel");
    e.brighter(-100.0);
    assert_eq!(e.rgb(), 0, "no brightness: black");
    let mut recent = vec![1, 2, 3, 4, 5, 6, 7, 8];
    colour::remember(&mut recent, 5);
    assert_eq!(recent, [5, 1, 2, 3, 4, 6, 7, 8]);
    colour::remember(&mut recent, 0x1FF_FFFF);
    assert_eq!((recent.len(), recent[0]), (colour::RECENT, 0xFF_FFFF));
}

#[test]
fn a_key_being_read_holds_the_input() {
    let mut h = Hotkeys { capture: Some("a.pkg".into()), ..Default::default() };
    assert!(h.holds_input());
    h.set("other.pkg", None);
    assert!(h.capture.is_some(), "another package's answer does not end the reading");
    h.set("a.pkg", Some(Assigned { name: "F5".into(), clash: None }));
    assert!(h.capture.is_none() && h.holds_input());
    h.frame();
    h.frame();
    assert!(!h.holds_input());
    assert_eq!(h.keys["a.pkg"].name, "F5");
}

#[test]
fn a_slot_is_measured_in_stage_pixels() {
    use crate::draw::geom::RectF;
    let twips = RectF::new(2000.0, 4000.0, 14_800.0, 11_200.0);
    assert_eq!(super::overlay::pixels(twips), Some([100.0, 200.0, 640.0, 360.0]));
    assert_eq!(super::overlay::pixels(RectF::EMPTY), None);
    assert_eq!(super::overlay::pixels(RectF::new(0.0, 0.0, f32::INFINITY, 10.0)), None);
}

#[test]
fn a_key_on_the_ride_waits_for_the_pause_menu_only_when_it_comes() {
    use crate::game::fe::screens::id;
    for hud in [false, true] {
        let mut ui = crate::game::GameUi::for_tests(crate::game::nav::Nav::default());
        let mut fe = crate::game::fe::FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        let menu = sample::settings();
        let package = menu.package.clone();
        fe.ava.mods.menus = vec![menu];
        fe.screen = id::HUD;
        ui.fe = Some(fe);
        if hud {
            ui.store.load_for_tests("hud", &["hud"]);
        }
        assert_eq!(ui.mod_hotkey(&package), hud);
        let fe = ui.fe.as_ref().expect("the front end");
        assert_eq!((fe.screen == id::PAUSE, fe.ava.mods.pending.is_some()), (hud, hud), "hud {hud}");
    }
}
