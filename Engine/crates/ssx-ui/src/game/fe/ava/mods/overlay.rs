use super::colour::{Part, SWATCHES_PER_ROW};
use super::model::{Kind, Picture};
use super::{Mods, PageEntry, Place, page_entries};
use crate::avm1::Ctx;
use crate::display::InstanceId;
use crate::display::hit::stage_bounds;
use crate::game::fe::FrontEnd;

pub type Rect = [f32; 4];

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Picture { rect: Rect, picture: Picture },
    Fill { rect: Rect, rgb: u32 },
    Frame { rect: Rect, rgb: u32, width: f32 },
    Wheel { rect: Rect, value: f32 },
    Bar { rect: Rect, rgb: u32 },
    Canvas { package: String, page: String, row: String, rect: Rect, clip: Rect, focused: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputRow {
    pub package: String,
    pub page: String,
    pub row: String,
    pub rect: Rect,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuOverlay {
    pub items: Vec<Item>,
    pub input: Option<InputRow>,
    pub colour: Vec<(Part, Rect)>,
}

const VIEWS: [&str; 2] = ["ava_modmenu", "ava_modmenu_pause"];
const VIEW_DEPTH: usize = 6;
const MAX_VISITS: usize = 4096;

struct Slot {
    name: String,
    rect: Rect,
    cell: Option<(bool, usize)>,
}

const TWIPS_PER_PIXEL: f32 = 20.0;

fn rect_of(cx: &Ctx, id: InstanceId) -> Option<Rect> {
    pixels(stage_bounds(cx.player, cx.lib, id))
}

pub(super) fn pixels(b: crate::draw::geom::RectF) -> Option<Rect> {
    let px = |v: f32| v / TWIPS_PER_PIXEL;
    let finite = [b.x0, b.y0, b.x1, b.y1].iter().all(|v| v.is_finite());
    (!b.is_empty() && finite).then(|| [px(b.x0), px(b.y0), px(b.x1 - b.x0), px(b.y1 - b.y0)])
}

fn find_view(cx: &Ctx) -> Option<InstanceId> {
    let mut level: Vec<InstanceId> = cx.player.levels.values().copied().collect();
    for _ in 0..VIEW_DEPTH {
        let mut next = Vec::new();
        for id in level {
            let Some(i) = cx.player.get(id) else { continue };
            if !i.visible {
                continue;
            }
            if VIEWS.contains(&i.name.as_str()) {
                return Some(id);
            }
            next.extend(cx.player.children(id).into_iter().map(|(_, c)| c));
        }
        level = next;
    }
    None
}

fn find_all(cx: &Ctx, root: InstanceId, want: impl Fn(&str) -> bool) -> Vec<(String, InstanceId)> {
    let mut out = Vec::new();
    let mut queue = std::collections::VecDeque::from([root]);
    let mut visits = 0;
    while let Some(id) = queue.pop_front() {
        visits += 1;
        if visits > MAX_VISITS {
            break;
        }
        let Some(i) = cx.player.get(id) else { continue };
        if !i.visible {
            continue;
        }
        if id != root && want(&i.name) {
            out.push((i.name.clone(), id));
            continue;
        }
        queue.extend(cx.player.children(id).into_iter().map(|(_, c)| c));
    }
    out
}

fn slots(cx: &mut Ctx) -> Vec<Slot> {
    let Some(view) = find_view(cx) else { return Vec::new() };
    let mut out = Vec::new();
    for (name, menu) in find_all(cx, view, |n| matches!(n, "mcRows" | "mcTiles")) {
        let tiles = name == "mcTiles";
        for (item, cell) in crate::game::pointer::menu_cell_clips(cx, menu) {
            let Ok(k) = usize::try_from(item) else { continue };
            let names = |n: &str| matches!(n, "mcPicture" | "mcSwatch" | "mcCell" | "mcTilePicture");
            let label_end = if tiles { None } else { label_end(cx, cell) };
            for (name, slot) in find_all(cx, cell, names) {
                if let Some(mut rect) = rect_of(cx, slot) {
                    // PORT(choice): a row's picture sits just after its label (a row picture is a still of
                    // what the row names), not before it.
                    if let (Some(end), "mcPicture") = (label_end, name.as_str()) {
                        rect[0] = end + PICTURE_GAP * rect[3] / PICTURE_HEIGHT;
                    }
                    out.push(Slot { name, rect, cell: Some((tiles, k)) });
                }
            }
        }
    }
    for (name, slot) in find_all(cx, view, |n| n.starts_with("mcColour") && n != "mcColour") {
        if let Some(rect) = rect_of(cx, slot) {
            out.push(Slot { name, rect, cell: None });
        }
    }
    out
}

const PICTURE_GAP: f32 = 12.0;
const PICTURE_HEIGHT: f32 = 30.0;

/// Where the text of a row's label (`txtLabelPic`, the label of a row with a picture) ends, in stage pixels.
fn label_end(cx: &Ctx, cell: InstanceId) -> Option<f32> {
    let (_, id) = find_all(cx, cell, |n| n == "txtLabelPic").into_iter().next()?;
    let rect = rect_of(cx, id)?;
    let t = cx.player.get(id)?.text()?;
    let local = (t.bounds.x1 - t.bounds.x0) / TWIPS_PER_PIXEL;
    if local <= 0.0 || t.layout.text_width <= 0.0 {
        return None;
    }
    let scale = rect[2] / local;
    let text = (t.layout.text_width / TWIPS_PER_PIXEL + 4.0).min(local);
    Some(rect[0] + text * scale)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a[0].min(b[0]), a[1].min(b[1]));
    let (x1, y1) = ((a[0] + a[2]).max(b[0] + b[2]), (a[1] + a[3]).max(b[1] + b[3]));
    [x0, y0, x1 - x0, y1 - y0]
}

pub fn swatch_rect(area: Rect, k: usize) -> Rect {
    let side = (area[2] / SWATCHES_PER_ROW as f32).min(area[3]);
    let (col, row) = ((k % SWATCHES_PER_ROW) as f32, (k / SWATCHES_PER_ROW) as f32);
    [area[0] + col * side + 2.0, area[1] + row * side + 2.0, side - 4.0, side - 4.0]
}

pub fn collect(fe: &mut FrontEnd, cx: &mut Ctx) {
    let m = &fe.ava.mods;
    let covered = !fe.popups.stack.is_empty() || m.entry.is_some();
    if !m.active || covered {
        fe.ava.mods.overlay = MenuOverlay::default();
        return;
    }
    let found = slots(cx);
    fe.ava.mods.overlay = build(&fe.ava.mods, &found);
}

fn build(m: &Mods, found: &[Slot]) -> MenuOverlay {
    let mut out = MenuOverlay::default();
    let w = m.window();
    match m.place().clone() {
        Place::Page { package, page } => {
            let Some(p) = m.menu(&package).and_then(|x| x.page(&page)) else { return out };
            let entries: Vec<PageEntry> = page_entries(p);
            let selected = entries.get(w.selected()).map(|e| e.row);
            let mut canvases: Vec<(usize, Rect, Rect)> = Vec::new();
            for s in found.iter().filter(|s| s.cell.is_some_and(|(t, _)| !t)) {
                let Some((_, k)) = s.cell else { continue };
                let Some(e) = entries.get(w.first + k) else { continue };
                let r = &p.rows[e.row];
                match (s.name.as_str(), &r.kind) {
                    ("mcPicture", _) if e.part == 0 => {
                        if let Some(pic) = &r.picture {
                            out.items.push(Item::Picture { rect: s.rect, picture: pic.clone() });
                        }
                    }
                    ("mcSwatch", Kind::Colour { value, .. }) => {
                        out.items.push(Item::Fill { rect: s.rect, rgb: *value });
                        out.items.push(Item::Frame { rect: s.rect, rgb: 0xFFFFFF, width: 1.0 });
                    }
                    ("mcCell", Kind::Canvas { .. }) => {
                        let top = [s.rect[0], s.rect[1] - s.rect[3] * f32::from(e.part), s.rect[2], s.rect[3]];
                        let full = [top[0], top[1], top[2], top[3] * r.cells() as f32];
                        match canvases.iter_mut().find(|c| c.0 == e.row) {
                            Some(c) => c.2 = union(c.2, s.rect),
                            None => canvases.push((e.row, full, s.rect)),
                        }
                    }
                    _ => {}
                }
                if s.name == "mcCell" && e.part == 0 && Some(e.row) == selected && r.hears_input() && r.enabled {
                    let (package, page, row) = (package.clone(), page.clone(), r.id.clone());
                    out.input = Some(InputRow { package, page, row, rect: s.rect });
                }
            }
            for (row, rect, clip) in canvases {
                let r = &p.rows[row];
                if let Some(i) = out.input.as_mut().filter(|i| i.row == r.id) {
                    i.rect = clip;
                }
                let focused = Some(row) == selected;
                let (package, page, row) = (package.clone(), page.clone(), r.id.clone());
                out.items.push(Item::Canvas { package, page, row, rect, clip, focused });
            }
        }
        Place::List { .. } => {
            let Some((_, tabs, _)) = m.list() else { return out };
            let Some(tab) = tabs.get(m.tab) else { return out };
            let tiles = m.tiles();
            for s in found.iter().filter(|s| s.cell.is_some_and(|(t, _)| t == tiles)) {
                let Some((_, k)) = s.cell else { continue };
                let item = m.shown.get(w.first + k).and_then(|&i| tab.items.get(i));
                let ok = matches!(s.name.as_str(), "mcPicture" | "mcTilePicture");
                if let (true, Some(pic)) = (ok, item.and_then(|i| i.picture.as_ref())) {
                    out.items.push(Item::Picture { rect: s.rect, picture: pic.clone() });
                }
            }
        }
        Place::Colour { package, page, row } => {
            let Some(r) = m.menu(&package).and_then(|x| x.row(&page, &row)) else { return out };
            let Kind::Colour { swatches, .. } = &r.kind else { return out };
            colour_items(m, swatches, found, &mut out);
        }
        Place::Packages => {}
    }
    out
}

fn colour_items(m: &Mods, swatches: &[u32], found: &[Slot], out: &mut MenuOverlay) {
    let e = &m.colour;
    let rgb = e.rgb();
    let mark = |rgb: u32| if super::colour::rgb_hsv(rgb).2 > 0.6 { 0x000000 } else { 0xFFFFFF };
    for s in found.iter().filter(|s| s.cell.is_none()) {
        let r = s.rect;
        let part = match s.name.as_str() {
            "mcColourWheel" if e.parts.contains(&Part::Wheel) => {
                out.items.push(Item::Wheel { rect: r, value: e.v });
                let (cx, cy) =
                    (r[0] + r[2] / 2.0 + e.cursor.0 * r[2] / 2.0, r[1] + r[3] / 2.0 - e.cursor.1 * r[3] / 2.0);
                let dot = [cx - 6.0, cy - 6.0, 12.0, 12.0];
                out.items.push(Item::Frame { rect: dot, rgb: mark(rgb), width: 2.0 });
                Some(Part::Wheel)
            }
            "mcColourBright" if e.parts.contains(&Part::Bright) => {
                let (x, y) = e.cursor;
                out.items.push(Item::Bar { rect: r, rgb: super::colour::wheel_rgb(x, y) });
                let at = r[1] + (1.0 - e.v) * r[3];
                out.items.push(Item::Frame {
                    rect: [r[0] - 3.0, at - 3.0, r[2] + 6.0, 6.0],
                    rgb: 0xFFFFFF,
                    width: 2.0,
                });
                Some(Part::Bright)
            }
            "mcColourPreview" => {
                out.items.push(Item::Fill { rect: r, rgb });
                out.items.push(Item::Frame { rect: r, rgb: 0xFFFFFF, width: 1.0 });
                None
            }
            "mcColourSwatches" if !swatches.is_empty() => {
                list_items(swatches, e.swatch, e.part == Part::Swatches, r, out);
                Some(Part::Swatches)
            }
            "mcColourRecent" if !m.recent.is_empty() => {
                list_items(&m.recent, e.recent, e.part == Part::Recent, r, out);
                Some(Part::Recent)
            }
            _ => None,
        };
        if let Some(p) = part {
            out.colour.push((p, r));
            if p == e.part {
                let f = [r[0] - 4.0, r[1] - 4.0, r[2] + 8.0, r[3] + 8.0];
                out.items.push(Item::Frame { rect: f, rgb: 0xC3FDF9, width: 2.0 });
            }
        }
    }
}

fn list_items(list: &[u32], selected: usize, focused: bool, area: Rect, out: &mut MenuOverlay) {
    for (k, &c) in list.iter().enumerate() {
        let r = swatch_rect(area, k);
        out.items.push(Item::Fill { rect: r, rgb: c });
        let (rgb, width) = if focused && k == selected { (0xFFFFFF, 3.0) } else { (0x5F8C99, 1.0) };
        out.items.push(Item::Frame { rect: r, rgb, width });
    }
}

pub fn colour_click(fe: &mut FrontEnd, stage: (f32, f32)) -> bool {
    let m = &mut fe.ava.mods;
    let Place::Colour { package, page, row } = m.place().clone() else { return false };
    let swatches = match m.menu(&package).and_then(|x| x.row(&page, &row)).map(|r| &r.kind) {
        Some(Kind::Colour { swatches, .. }) => swatches.clone(),
        _ => return false,
    };
    let inside = |r: &Rect| (r[0]..r[0] + r[2]).contains(&stage.0) && (r[1]..r[1] + r[3]).contains(&stage.1);
    let Some(&(part, r)) = m.overlay.colour.iter().find(|(_, r)| inside(r)) else { return false };
    let e = &mut m.colour;
    e.part = part;
    match part {
        Part::Wheel => {
            let (x, y) = ((stage.0 - r[0]) / r[2] * 2.0 - 1.0, 1.0 - (stage.1 - r[1]) / r[3] * 2.0);
            let d = (x * x + y * y).sqrt();
            e.cursor = if d > 1.0 { (x / d, y / d) } else { (x, y) };
        }
        Part::Bright => e.v = (1.0 - (stage.1 - r[1]) / r[3]).clamp(0.0, 1.0),
        Part::Swatches | Part::Recent => {
            let list = if part == Part::Swatches { swatches } else { m.recent.clone() };
            let hit = (0..list.len()).find(|&k| inside(&swatch_rect(r, k)));
            if let Some(k) = hit {
                if part == Part::Swatches {
                    e.swatch = k
                } else {
                    e.recent = k
                }
                e.take(list[k]);
            }
        }
    }
    fe.publish.push(super::DP_COLOUR.to_string());
    true
}
