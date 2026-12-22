use std::collections::HashMap;
use std::sync::Arc;

use ssx_formats::gfx::text::Font;

use crate::display::{BlendMode, Instance, InstanceId, InstanceKind, Player};
use crate::faux::Faux;
use crate::geom::{Cxform, Mat2d, RectF};
use crate::glyph_filter::{GlyphFilter, ShadowParam, TextFieldParam, shadow_size};
use crate::library::{CharRef, Character, Library};

pub mod cover;
pub mod overlay;
mod stage;
use crate::scale9::Slice9;
use crate::shape::{self, Paint, ShapeMesh, Tolerance};
use crate::tess::{Budget, Mesh, OverBudget, Work};
pub use stage::{ScaleMode, stage_grid, stage_scale, stage_transform};

#[derive(Clone, Debug)]
pub struct DrawItem {
    pub mesh: Arc<Mesh>,
    pub paint: Paint,
    pub transform: Mat2d,
    pub cxform: Cxform,
    pub blend: BlendMode,
}

#[derive(Clone, Debug)]
pub enum Command {
    Draw(DrawItem),
    MaskBegin,
    MaskEnd,
    MaskPopBegin,
    MaskPopEnd,
}

#[derive(Clone, Debug, Default)]
pub struct RenderList {
    pub commands: Vec<Command>,
    pub viewport: (u32, u32),
    pub background: Option<[f32; 4]>,
    pub stage: Option<[f32; 4]>,
}

impl RenderList {
    pub fn draw_count(&self) -> usize {
        self.commands.iter().filter(|c| matches!(c, Command::Draw(_))).count()
    }

    pub fn triangle_count(&self) -> usize {
        self.commands
            .iter()
            .map(|c| match c {
                Command::Draw(d) => d.mesh.triangle_count(),
                _ => 0,
            })
            .sum()
    }
}

// TODO(guess): fixed power-of-two buckets instead of Scaleform's history-dependent reuse band; settle: the mesh cache's reuse test.
fn scale_bucket(scale: f32) -> i32 {
    scale.max(1e-6).log2().round() as i32
}

fn bucket_tolerance(bucket: i32) -> Tolerance {
    Tolerance::for_scale(2f32.powf(bucket as f32))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum MeshKey {
    Shape(CharRef, i32),
    Morph(CharRef, u16, i32),
    Glyph(usize, usize, i32, Faux),
    /// (with the picture's size in texels: a picture replaced by a finer one (an equipment icon rendered from its
    /// model) gets a quad of its own)
    Bitmap(CharRef, [u32; 4]),
}

pub const FRAME_TESSELLATION: Work = Work { edges: 1 << 19, steps: 1 << 22, vertices: 1 << 20 };

pub const CACHE_VERTICES: u64 = 1 << 21;

const REFUSED_KEPT: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TessStats {
    pub shape_peak: Work,
    pub frame_peak: Work,
    pub deferred: u64,
    pub refused: u64,
    pub evicted: u64,
    pub cached_vertices_peak: u64,
}

struct Cached {
    mesh: Arc<ShapeMesh>,
    vertices: u64,
    frame: u64,
    owner: Option<std::sync::Weak<Font>>,
}

#[derive(Default)]
pub struct Renderer {
    meshes: HashMap<MeshKey, Cached>,
    cached_vertices: u64,
    frame: u64,
    frame_work: Work,
    pub tess_stats: TessStats,
    refused: Vec<String>,
    pub tessellated: usize,
    pub glyphs: crate::glyph::GlyphCache,
    pub no_filters: bool,
    overlay: overlay::OverlayCache,
    grid: Mat2d,
    /// The Custom Event Menus mod: the shop's perks' drop-down as drawn this frame, drawn after the menus (over them).
    perk_overlay: Vec<Command>,
    on_top: Vec<(InstanceId, Inherited)>,
    top_pass: bool,
}

#[derive(Default)]
struct TextLayers {
    shadow: Vec<Command>,
    raster: Vec<Command>,
    image: Vec<Command>,
    vector: Vec<Command>,
    underline: Vec<Command>,
}

impl TextLayers {
    fn emit(self, out: &mut Vec<Command>) {
        out.extend(self.shadow);
        out.extend(self.raster);
        out.extend(self.image);
        out.extend(self.vector);
        out.extend(self.underline);
    }
}

#[derive(Clone, Copy)]
struct Inherited {
    xf: Mat2d,
    cx: Cxform,
    blend: BlendMode,
    mask: bool,
    slice: Option<(Slice9, Mat2d, Mat2d)>,
}

impl Renderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn new_frame(&mut self) {
        self.glyphs.begin_frame();
        self.tess_stats.frame_peak.peak(self.frame_work);
        self.frame += 1;
        self.frame_work = Work::default();
        self.perk_overlay.clear();
    }

    pub fn frame_work(&self) -> Work {
        self.frame_work
    }

    pub fn take_refused(&mut self) -> Vec<String> {
        std::mem::take(&mut self.refused)
    }

    pub fn build(&mut self, lib: &Library, player: &Player, viewport: (u32, u32), mode: ScaleMode) -> RenderList {
        self.new_frame();
        let mut out = RenderList { commands: Vec::new(), viewport, background: None, stage: None };
        let Some(root) = player.levels.values().next().and_then(|r| player.get(*r)) else { return out };
        let movie = lib.movie(root.movie);
        out.background = movie.background.map(crate::geom::rgba);
        let stage = stage_transform(movie.stage, viewport, mode);
        self.grid = stage_grid(movie.stage, viewport, mode);
        if let Ok(mut d) = POINTER_DRAWN.lock() {
            let now = std::mem::take(&mut d.0);
            d.1 = now;
            d.2 = Some(stage);
        }
        let ((x0, y0), (x1, y1)) =
            (stage.apply(movie.stage.x0, movie.stage.y0), stage.apply(movie.stage.x1, movie.stage.y1));
        out.stage = Some([x0, y0, x1, y1]);
        ssx_core::rider_showcase::begin_frame(viewport.0, viewport.1);
        if let Ok(mut f) = FRAME_SIZE.lock() {
            *f = Some((viewport.0.max(1) as f32, viewport.1.max(1) as f32));
        }
        RENDER_FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // (the Enhanced Menus mod's layouts and overlays: only with it on)
        let emm = ssx_core::rider_showcase::enabled();
        grow_begin_frame();
        if emm {
            gear_layout(lib, player, &stage);
        }
        let frame_start = std::time::Instant::now();
        for &r in player.levels.values() {
            let inh = Inherited { xf: stage, cx: Cxform::IDENTITY, blend: BlendMode::Normal, mask: false, slice: None };
            self.instance(lib, player, r, inh, &mut out.commands);
        }
        self.top_pass = true;
        for (id, inh) in std::mem::take(&mut self.on_top) {
            self.instance(lib, player, id, inh, &mut out.commands);
        }
        self.top_pass = false;
        // (the shop's perks' drop-down: over all the menus)
        out.commands.append(&mut self.perk_overlay);
        FULL_LIST_STARS.store(
            FULL_LIST_STARS_NOW.swap(0, std::sync::atomic::Ordering::Relaxed),
            std::sync::atomic::Ordering::Relaxed,
        );
        dimmer_fade(&mut out.commands, frame_start);
        if LOADING_SCREEN.load(std::sync::atomic::Ordering::Relaxed) {
            if let Ok(mut f) = VIEW_FILL_AT.lock() {
                *f = None;
            }
            // (the loading screen up (a run starting): none of the menus' overlays (the rider's view's frame on its
            // way back to the highlighted card, the cards' glows) drawn over it, and the frame starts afresh after)
            loading_overlays_off();
        } else if emm {
            let menus_end = out.commands.len();
            if let Some((rect, alpha)) = gear_frame(&mut out.commands) {
                self.camera_prompts(lib, rect, alpha, &mut out.commands);
            }
            view_fill(&mut out.commands, menus_end);
            hover_glows(&mut out.commands);
            // (a shop item just bought: its highlight's border pulsing out)
            draw_purchase_pulses(&mut out.commands, player);
            // (the suit window opening or shutting: over all the menus' parts)
            draw_window_grow(&mut out.commands);
        }
        // (the highlighted card as drawn this frame, for the mouse)
        if let Some(r) = CARD_NOW.lock().ok().and_then(|c| *c) {
            ssx_core::rider_showcase::found_card([r.x0, r.y0, r.x1, r.y1], true);
        }
        ssx_core::rider_showcase::end_frame();
        swap_button_icons(&mut out.commands);
        screen_swap_frame(&mut out.commands);
        out
    }

    pub fn build_instance(
        &mut self,
        lib: &Library,
        player: &Player,
        id: InstanceId,
        xf: Mat2d,
        out: &mut Vec<Command>,
    ) {
        let Some(back) = xf.inverse() else { return };
        self.grid = Mat2d::scale(0.05, 0.05).mul(&back);
        let inh = Inherited { xf, cx: Cxform::IDENTITY, blend: BlendMode::Normal, mask: false, slice: None };
        let from = out.len();
        self.instance(lib, player, id, inh, out);
        swap_button_icons(&mut out[from..]);
    }

    fn instance(&mut self, lib: &Library, player: &Player, id: InstanceId, inh: Inherited, out: &mut Vec<Command>) {
        // (everything here the Enhanced Menus mod's: without it, the instance drawn as the game has it)
        if !ssx_core::rider_showcase::enabled() {
            self.instance_drawn(lib, player, id, inh, out);
            return;
        }
        // (the Custom Event Menus mod: a shop cell's item just bought: its cell's own "purchased" play (its picture
        // squashed to a line, a cross over it) not shown: the cell drawn as it last was, and its highlight's border
        // pulsing out once ([`draw_purchase_pulses`]); only with the mod on: else drawn as the game has it)
        if !inh.mask
            && !CELL_TAKING.load(std::sync::atomic::Ordering::Relaxed)
            && ssx_core::rider_showcase::enabled()
            && store_cell(player, id)
        {
            let frame = player.get(id).and_then(Instance::sprite).map_or(0, |s| s.current_frame);
            let bought = timeline_section(player, id).as_deref() == Some("purchased");
            if bought
                && let Some(kept) = CELL_KEPT.lock().ok().and_then(|k| k.as_ref().and_then(|k| k.get(&id).cloned()))
            {
                bought_now(player, id, frame);
                out.extend(kept);
                return;
            }
            let from = out.len();
            CELL_TAKING.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance(lib, player, id, inh, out);
            CELL_TAKING.store(false, std::sync::atomic::Ordering::Relaxed);
            // (kept as it is when it isn't playing "purchased" (one first seen playing it: drawn as the game has it))
            if !bought && let Ok(mut k) = CELL_KEPT.lock() {
                let k = k.get_or_insert_with(HashMap::new);
                if k.len() > 256 {
                    k.clear();
                }
                k.insert(id, out[from..].to_vec());
            }
            if let Ok(mut b) = BOUGHT.lock()
                && let Some(b) = b.as_mut()
            {
                b.remove(&id);
            }
            return;
        }
        // (the highlighted card while the rider's view's frame shrinks back into it, and a moment after: unseen, then
        // fading in round the rider once the frame's there, so the card doesn't show under the moving frame)
        // (a card of the list (a cell in a cell) drawn, then, should it be the one grown as the highlighted card (found
        // while it's drawn), its draws faded)
        if !inh.mask
            && !CARD_FADING.load(std::sync::atomic::Ordering::Relaxed)
            && player.get(id).is_some_and(|i| {
                i.name == "mcCell" && i.parent.and_then(|p| player.get(p)).is_some_and(|o| o.name == "mcCell")
            })
        {
            let f = card_back_fade();
            if f < 1.0 {
                let from = out.len();
                CARD_FADING.store(true, std::sync::atomic::Ordering::Relaxed);
                self.instance(lib, player, id, inh, out);
                CARD_FADING.store(false, std::sync::atomic::Ordering::Relaxed);
                if GROW.lock().ok().and_then(|g| *g).is_some_and(|g| g.cell == id) {
                    for c in &mut out[from..] {
                        if let Command::Draw(d) = c {
                            d.cxform.mult[3] *= f;
                            d.cxform.add[3] *= f;
                        }
                    }
                }
                return;
            }
        }
        // (a cell of a list all shown, drawn: its draws kept (as its item's), to draw again while its item scrolls
        // out of the black panel after the menu has given its cell to another)
        if !inh.mask
            && LIST_MASKING.load(std::sync::atomic::Ordering::Relaxed)
            && !LIST_CAPTURING.load(std::sync::atomic::Ordering::Relaxed)
            && let Some((item, gx, gy)) = list_live_cell(id)
        {
            let from = out.len();
            LIST_CAPTURING.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance(lib, player, id, inh, out);
            LIST_CAPTURING.store(false, std::sync::atomic::Ordering::Relaxed);
            // (its picture another item's (the cell given a new item, its picture still the last one's): not drawn,
            // so no other item's picture flashes in its place; its own, as last drawn, over it)
            let (entry, past_end) = LIST_IDS
                .lock()
                .ok()
                .map_or((None, false), |ids| (ids.get(item).cloned(), !ids.is_empty() && item >= ids.len()));
            // (a cell past the list's end (its last row's empty cells, as it scrolls): drawn empty, not the darkened
            // picture of the item it last showed)
            if past_end {
                out.truncate(from);
                return;
            }
            let shows = entry.as_ref().map_or(Some(true), |(_, icon)| cell_shows(lib, player, id, icon));
            if shows == Some(false) {
                out.truncate(from);
                return;
            }
            // (the suit or board worn: its cell shaded (kept so, drawn again as it scrolls))
            if item == LIST_SHADED.load(std::sync::atomic::Ordering::Relaxed) {
                for c in &mut out[from..] {
                    if let Command::Draw(d) = c {
                        for k in 0..3 {
                            d.cxform.mult[k] *= LIST_SHADE;
                            d.cxform.add[k] *= LIST_SHADE;
                        }
                    }
                }
            }
            // (kept only drawn whole: its own picture in, not fading in; else drawn over as it last was, till it is)
            let min_w = f32::from_bits(LIST_MIN_W.load(std::sync::atomic::Ordering::Relaxed));
            if out.len() > from
                && shows == Some(true)
                && cell_loaded(&out[from..], min_w)
                && let Some((key, _)) = entry
                && let Ok(mut d) = LIST_DRAWN.lock()
            {
                let frame = LIST_FRAME.load(std::sync::atomic::Ordering::Relaxed);
                d.insert(key, (out[from..].to_vec(), gx, gy, std::time::Instant::now(), frame));
            }
            return;
        }
        // (on the gear steps, a part fading in with the options)
        let inh = match gear_faded(id).or_else(|| gear_entry_fade(lib, player, id)).filter(|_| !inh.mask) {
            Some(f) => {
                let mut cx = inh.cx;
                cx.mult[3] *= f;
                cx.add[3] *= f;
                Inherited { cx, ..inh }
            }
            None => inh,
        };
        // (the event tab on the gear steps: its panel a plain option's own box (their edge, inner glow and see-through
        // blue), as the options are laid out, in place of its own)
        if !inh.mask
            && let Some(i) = player.get(id)
            && i.visible
            && event_tab_panel(i) == Some(false)
        {
            self.draw_event_backing(lib, player, inh.cx.mult[3], out);
            return;
        }
        // (the Suit's or the Board's box highlighted: its colours as drawn, for the shop button highlighted)
        if !inh.mask
            && let Some(i) = player.get(id)
            && option_box_lit(player, i, id)
        {
            if let Ok(mut l) = OPTION_LIT_LOOK.lock() {
                *l = Some(inh.cx.concat(&i.cxform));
            }
        }
        // (the highlighted card's level number and XP bar: placed by what's seen of them, once drawn)
        if !inh.mask
            && !ghosting()
            && let Some(i) = player.get(id)
            && matches!(i.name.as_str(), "mcLevel" | "mcLevelProgress")
            && in_grown_cell(i)
            && ssx_core::rider_showcase::enabled()
            && !ssx_core::rider_showcase::gear_view()
        {
            let from = out.len();
            let level = i.name == "mcLevel";
            self.instance_drawn(lib, player, id, inh, out);
            if level {
                level_in_corner(&mut out[from..]);
            } else {
                bar_as_wide_as_view(&mut out[from..]);
            }
            return;
        }
        // (Start Run (the 3D Rider Select mod): its box and glow, and its highlight, drawn red)
        if GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed)
            && !inh.mask
            && player.get(id).is_some_and(|i| start_run_lit_part(player, i))
        {
            let from = out.len();
            let title = player.get(id).is_some_and(|i| i.name == "mcTitle");
            self.instance_drawn(lib, player, id, inh, out);
            for c in &mut out[from..] {
                if let Command::Draw(d) = c {
                    reddened(d, title);
                }
            }
            return;
        }
        // (Start Run's box highlighted: its glowing edge kept, its arrow not: its left half drawn, and that half again
        // turned round for its right half)
        if GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed)
            && !inh.mask
            && player.get(id).is_some_and(|i| start_run_box(player, i))
            && timeline_section(player, id).as_deref() == Some("selected")
        {
            let mut drawn = Vec::new();
            self.instance_drawn(lib, player, id, inh, &mut drawn);
            let mut b = RectF::EMPTY;
            for c in &drawn {
                if let Command::Draw(d) = c {
                    for v in &d.mesh.vertices {
                        let (x, y) = d.transform.apply(v[0], v[1]);
                        b.add_point(x, y);
                    }
                }
            }
            if b.is_empty() || b.width() < 2.0 {
                out.extend(drawn);
                return;
            }
            let mid = (b.x0 + b.x1) * 0.5;
            let half = |x0: f32, x1: f32| {
                let mesh = Mesh {
                    vertices: vec![[x0, b.y0 - 4.0], [x1, b.y0 - 4.0], [x1, b.y1 + 4.0], [x0, b.y1 + 4.0]],
                    indices: vec![0, 1, 2, 0, 2, 3],
                    paint: Vec::new(),
                };
                Command::Draw(DrawItem {
                    mesh: Arc::new(mesh),
                    paint: Paint::Solid([1.0; 4]),
                    transform: Mat2d::IDENTITY,
                    cxform: Cxform::IDENTITY,
                    blend: BlendMode::Normal,
                })
            };
            let left = half(b.x0 - 4.0, mid);
            out.extend([Command::MaskBegin, left.clone(), Command::MaskEnd]);
            out.extend(drawn);
            out.extend([Command::MaskPopBegin, left, Command::MaskPopEnd]);
            let right = half(mid, b.x1 + 4.0);
            let turned = Mat2d { a: -1.0, b: 0.0, c: 0.0, d: 1.0, tx: 2.0 * mid, ty: 0.0 };
            out.extend([Command::MaskBegin, right.clone(), Command::MaskEnd]);
            self.instance_drawn(lib, player, id, Inherited { xf: turned.mul(&inh.xf), ..inh }, out);
            out.extend([Command::MaskPopBegin, right, Command::MaskPopEnd]);
            return;
        }
        let from = out.len();
        self.instance_drawn(lib, player, id, inh, out);
        if !inh.mask
            && let Some(lit) = player.get(id).and_then(|i| suit_title_lit(player, i))
        {
            note_title_look(lit, &out[from..]);
            note_title_size(player, id, &inh.xf);
            note_title_ink(player, id, lit, &out[from..]);
        }
    }

    fn instance_drawn(
        &mut self,
        lib: &Library,
        player: &Player,
        id: InstanceId,
        inh: Inherited,
        out: &mut Vec<Command>,
    ) {
        let Some(inst) = player.get(id) else { return };
        // PORT(choice): an instance the host names to be on top (the HUD layout screen's window) draws after the rest
        // of the stage, over the layers above its own; the console draws in its layers' order.
        if !self.top_pass && !inh.mask && player.on_top.contains(&id) {
            self.on_top.push((id, inh));
            return;
        }
        let placed = player.hud_placements.get(&id);
        if !inst.visible && !inh.mask && !placed.is_some_and(|p| p.example) {
            return;
        }
        if !inh.mask && (hidden_dock_tab(player, inst) || hidden_side_dimmer(lib, player, inst)) {
            return;
        }
        if !inh.mask && gear_hidden(id) {
            return;
        }
        // (the shop window's title: gold, larger and bold, a shine sweeping across it now and then)
        if !inh.mask
            && !SHOP_TITLE_DRAWING.load(std::sync::atomic::Ordering::Relaxed)
            && inst.name == "txtTitle"
            && shop_window().is_some()
            && let Some(t) = inst.parent.and_then(|p| player.get(p)).filter(|t| t.name == "mcTitle")
            && t.parent.and_then(|p| player.get(p)).is_some_and(|o| o.name == "mcOwned")
        {
            let mut drawn = Vec::new();
            SHOP_TITLE_DRAWING.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance_drawn(lib, player, id, inh, &mut drawn);
            SHOP_TITLE_DRAWING.store(false, std::sync::atomic::Ordering::Relaxed);
            gold_title(drawn, out, credit_images(lib));
            return;
        }
        // (the full list's grid (the 3D Rider Select mod): only the cells over the list's own width drawn, not those
        // scrolled off to the left (behind the rider's view))
        if !inh.mask
            && !GRID_MASKING.load(std::sync::atomic::Ordering::Relaxed)
            && let Some([x0, y0, x1, y1]) = full_grid_mask(id)
        {
            let mut mesh = Mesh::default();
            mesh.vertices.extend([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            let clip = DrawItem {
                mesh: Arc::new(mesh),
                paint: Paint::Solid([1.0, 1.0, 1.0, 1.0]),
                transform: Mat2d::IDENTITY,
                cxform: Cxform::IDENTITY,
                blend: BlendMode::Normal,
            };
            out.extend([Command::MaskBegin, Command::Draw(clip.clone()), Command::MaskEnd]);
            GRID_MASKING.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance(lib, player, id, inh, out);
            GRID_MASKING.store(false, std::sync::atomic::Ordering::Relaxed);
            out.extend([Command::MaskPopBegin, Command::Draw(clip), Command::MaskPopEnd]);
            return;
        }
        // (the special gear and character perks box: the rider step's only, gone as soon as a rider is chosen (the menu
        // keeps it up through the way to the gear steps))
        // (and on the gear steps (the full list's too) no button bar: its Y "Attribute Descriptions" on the suits' and
        // boards' lists; Y marks favourites there)
        if !inh.mask
            && (inst.name == "mcBioTop" || inst.name == "mcButtonCalloutBar")
            && ssx_core::rider_showcase::enabled()
            && ssx_core::rider_showcase::gear_view()
        {
            return;
        }
        // (back from the gear steps, the gear and perks box fading in with the list)
        if !inh.mask && inst.name == "mcBioTop" && ssx_core::rider_showcase::enabled() {
            let f = f32::from_bits(BIO_FADE.load(std::sync::atomic::Ordering::Relaxed));
            if f <= 0.001 {
                return;
            }
            if f < 0.999 && !BIO_FADING.swap(true, std::sync::atomic::Ordering::Relaxed) {
                let mut faded = inh;
                faded.cx.mult[3] *= f;
                self.instance(lib, player, id, faded, out);
                BIO_FADING.store(false, std::sync::atomic::Ordering::Relaxed);
                return;
            }
        }
        // (the menus' full-screen dimmer: its draws kept, so when it goes (the equipment screen closing onto the
        // globe) it fades out rather than cutting from dark to light)
        if !inh.mask && !DIMMER_KEEPING.load(std::sync::atomic::Ordering::Relaxed) && full_dimmer(lib, player, inst) {
            let start = out.len();
            DIMMER_KEEPING.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance(lib, player, id, inh, out);
            DIMMER_KEEPING.store(false, std::sync::atomic::Ordering::Relaxed);
            if out.len() > start
                && let Ok(mut d) = DIMMER_LAST.lock()
            {
                *d = Some((out[start..].to_vec(), std::time::Instant::now(), None));
            }
            return;
        }
        // (on the rider step the menu's chosen-rider card, kept behind the list, never shows: on the way back from the
        // gear steps the menu brings it up for a moment)
        if !inh.mask
            && inst.name == "mcSelectedRider"
            && ssx_core::rider_showcase::enabled()
            && !ssx_core::rider_showcase::gear_view()
            && !ssx_core::rider_showcase::list_order().is_empty()
        {
            return;
        }
        // The rider showcase's highlighted card: drawn as a plain card (solid, a straight bottom a little below its
        // XP bar, a glowing green edge) in place of the menu's backing and highlight frames.
        // The rider list's other cards: their backing and highlight frames cut off straight a little below the XP bar
        // (in place of their pointed bottom), edged along the cut as along their sides.
        if !inh.mask
            && !PLAIN_CUT.load(std::sync::atomic::Ordering::Relaxed)
            && (inst.name == "mcBacker" || inst.character.as_ref().is_some_and(|c| c.id == 44))
            && !in_grown_cell(inst)
            && ssx_core::rider_showcase::enabled()
            && !ssx_core::rider_showcase::highlight_portrait().is_empty()
            && in_list_card(player, inst)
            && let Some((b, cut, bar)) = plain_card_cut(lib, player, id, inst)
        {
            let big = (b.x1 - b.x0).max(b.y1 - b.y0);
            let rect = |x0: f32, y0: f32, x1: f32, y1: f32| {
                let mut mesh = Mesh::default();
                mesh.vertices.extend([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
                mesh.indices.extend([0, 1, 2, 0, 2, 3]);
                Arc::new(mesh)
            };
            let clip = DrawItem {
                mesh: rect(b.x0 - big, b.y0 - big, b.x1 + big, cut),
                paint: Paint::Solid([1.0, 1.0, 1.0, 1.0]),
                transform: inh.xf,
                cxform: Cxform::IDENTITY,
                blend: BlendMode::Normal,
            };
            out.extend([Command::MaskBegin, Command::Draw(clip.clone()), Command::MaskEnd]);
            PLAIN_CUT.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance(lib, player, id, inh, out);
            PLAIN_CUT.store(false, std::sync::atomic::Ordering::Relaxed);
            out.extend([Command::MaskPopBegin, Command::Draw(clip), Command::MaskPopEnd]);
            if inst.name == "mcBacker" && inst.visible {
                // (where it is for the mouse: the card's frame, down to the cut)
                // (its frame: as wide as its bottom edge's line (the bar and a little either side), its top the
                // backing's)
                let side = (bar.x1 - bar.x0) * 0.083;
                let w = RectF { x0: bar.x0 - side, y0: b.y0, x1: bar.x1 + side, y1: cut }.transform(&inh.xf);
                if inh.cx.mult[3] * inst.cxform.mult[3] > 0.02 {
                    ssx_core::rider_showcase::found_card([w.x0, w.y0, w.x1, w.y1], false);
                }
                let t = 2.0 / inh.xf.x_scale().max(1e-6);
                let a = (inh.cx.mult[3] * inst.cxform.mult[3]).clamp(0.0, 1.0);
                // (along the card's frame only, not its backing's clear margins: the cards overlap there, and the
                // edges would run on into one line under the whole list)
                let side = (bar.x1 - bar.x0) * 0.083;
                out.push(Command::Draw(DrawItem {
                    mesh: rect(bar.x0 - side, cut - t, bar.x1 + side, cut),
                    paint: Paint::Solid([look().plain_edge[0], look().plain_edge[1], look().plain_edge[2], a]),
                    transform: inh.xf,
                    cxform: Cxform::IDENTITY,
                    blend: BlendMode::Normal,
                }));
            }
            return;
        }
        if !inh.mask && in_grown_cell(inst) {
            if inst.name == "mcBacker" {
                grown_card(&inh, out);
                return;
            }
            if inst.character.as_ref().is_some_and(|c| c.id == 44) {
                return;
            }
        }
        // The list's other cards never show the menu's green highlight frames: the menu highlights a card a moment
        // before the showcase moves it into the highlighted place (and fades the last one's out after), so it would
        // flash green on its way there.
        // (drawn in the plain cards' teal instead: a card the menu has highlighted, or is letting go of, shows its
        // highlight frames in place of its plain edge)
        let plain_edge = !inh.mask
            && inst.character.as_ref().is_some_and(|c| c.id == 44)
            && ssx_core::rider_showcase::enabled()
            && !ssx_core::rider_showcase::highlight_portrait().is_empty()
            && in_list_card(player, inst);
        // TODO(guess): an instance with normal (or layer) blending pushes nothing, so the innermost other mode of its ancestors applies; settle: which render-tree nodes push.
        let blend = if inh.mask {
            BlendMode::Normal
        } else if matches!(inst.blend, BlendMode::Normal | BlendMode::Layer) {
            inh.blend
        } else {
            inst.blend
        };
        let matrix = narrow_popup(player, inst).or_else(|| wide_leaderboard(lib, player, inst)).unwrap_or(inst.matrix);
        let matrix = if inh.mask { matrix } else { centred_event_title(lib, player, id, inst, matrix) };
        let matrix = if inh.mask { matrix } else { gear_moved(lib, player, id, &inh.xf, matrix) };
        let matrix = if inh.mask { matrix } else { grown_card_part(lib, player, id, inst, &inh.xf, matrix) };
        let matrix = COPY_MATRIX.with(|c| c.get()).filter(|c| c.0 == id).map_or(matrix, |c| c.1);
        let matrix = LIT_SWAP.with(|c| c.get()).filter(|c| c.0 == id).map_or(matrix, |c| c.1);
        let matrix = match placed {
            Some(p) => hud_placed(player, inst, matrix, p),
            None => matrix,
        };
        if !inh.mask && inst.name == "mcCell" {
            check_grow_cell(lib, player, id, inst, &inh.xf.mul(&matrix), &inh.cx.concat(&inst.cxform));
        }
        if !inh.mask {
            test_peak_path(player, id, inst, &inh, out);
        }
        let here = Inherited {
            xf: inh.xf.mul(&matrix),
            cx: {
                let mut own = LIT_SWAP
                    .with(|c| c.get())
                    .filter(|c| c.0 == id)
                    .map(|c| c.4)
                    .or_else(|| lit_look(player, inst))
                    .or_else(|| event_tab_look(player, id, inst))
                    .unwrap_or(inst.cxform);
                // (Start Run not highlighted: as solid as the other options (the game fades it))
                if (0.3..0.99).contains(&own.mult[3]) && start_run_faded_part(player, inst) {
                    own.mult[3] = 1.0;
                }
                // (the event tab on the gear steps: no glowing border (its panel drawn as an option's box))
                if event_tab_panel(inst) == Some(true) {
                    own.mult[3] = 0.0;
                }
                let own = match placed {
                    Some(p) => hud_faded(inh.cx, own, p),
                    None => inh.cx.concat(&own),
                };
                let mut cx = own;
                if plain_edge {
                    cx.mult[..3].copy_from_slice(&[0.0; 3]);
                    cx.add[..3].copy_from_slice(&look().plain_edge);
                }
                cx
            },
            blend,
            mask: inh.mask,
            slice: None,
        };
        // (an entry the mouse asks about: where it's drawn, for it)
        if !inh.mask
            && let Ok(watch) = POINTER_WATCH.lock()
            && watch.contains(&id)
        {
            drop(watch);
            // (a box with its backing (Start Run): the backing only, as drawn (made as wide as an option))
            let backer = player.child_by_name(id, "mcBackerContainer", true).and_then(|b| {
                let bi = player.get(b)?;
                let m = gear_moved(lib, player, b, &here.xf, bi.matrix);
                let r = player.local_bounds(lib, b);
                (!r.is_empty()).then(|| r.transform(&here.xf.mul(&m)))
            });
            let r = backer.unwrap_or_else(|| player.local_bounds(lib, id).transform(&here.xf));
            // (Start Run on the gear steps: its box as drawn (its picture's own size, set wide by the menus while it's
            // highlighted, reaches over the event's tab beside it))
            let r = if inst.name == "mcAdvance" && GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed) {
                START_DRAWN.lock().ok().and_then(|d| *d).unwrap_or(r)
            } else {
                r
            };
            if !r.is_empty()
                && let Ok(mut d) = POINTER_DRAWN.lock()
            {
                d.0.insert(id, r);
            }
        }
        // (a grid's highlight (its border): where it's drawn, for its pulses as an item's bought)
        if !inh.mask
            && inst.name == "mcHighlight"
            && here.cx.mult[3] > 0.01
            && let Some(grid) = inst.parent
        {
            let b = player.local_bounds(lib, id);
            if !b.is_empty()
                && let Ok(mut h) = HIGHLIGHTS_DRAWN.lock()
            {
                let h = h.get_or_insert_with(HashMap::new);
                if h.len() > 64 {
                    h.clear();
                }
                h.insert(grid, b.transform(&here.xf));
            }
        }
        if !inh.mask && inst.name == "mcInnerframe" && in_grown_cell(inst) {
            self.square_frame(lib, player, id, inst, &inh, &matrix, &here, out);
            return;
        }
        // (the gear steps' rider's view: its backing (the options' blue) under the card's parts left shown there)
        if !inh.mask
            && inst.name == "mcCell"
            && GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed)
            && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcSelectedRider")
            && let Ok(mut f) = VIEW_FILL_AT.lock()
        {
            *f = Some((out.len(), None, here.cx.mult[3]));
        }
        if !inh.mask
            && !ghosting()
            && !ssx_core::rider_showcase::slot_found()
            && in_list_card(player, inst)
            && (highlighted_rider_portrait(lib, player, id, inst, here.cx.mult[3])
                || (inst.name == "mcPortraitContainer"
                    && ssx_core::rider_showcase::enabled()
                    && inst.parent.is_some_and(|p| pictureless_highlight(player, p))))
        {
            let b = player.local_bounds(lib, id);
            if !b.is_empty() {
                let w = b.transform(&here.xf);
                let slot = grown_slot([w.x0, w.y0, w.x1, w.y1]);
                ssx_core::rider_showcase::found_slot(slot);
                // (the rider and its snow shown within the card's inner frame only (inside its line))
                if ssx_core::rider_showcase::portrait_hidden()
                    && let Some(([i0, j0, i1, j1], _)) = INNER_LAST.lock().ok().and_then(|f| *f)
                {
                    ssx_core::rider_showcase::found_clip([i0 + 3.0, j0 + 3.0, i1 - 3.0, j1 - 3.0]);
                }
                // (the rider's view in the highlighted card: its backing (the options' blue) where its portrait was)
                if ssx_core::rider_showcase::portrait_hidden()
                    && let Ok(mut f) = VIEW_FILL_AT.lock()
                {
                    *f = Some((out.len(), Some(slot), here.cx.mult[3]));
                }
            }
            if ssx_core::rider_showcase::portrait_hidden() {
                return;
            }
        }
        // (the level's X button under the mouse: its glow, its own shape drawn larger and fainter behind it)
        if !inh.mask
            && inst.name == "mcPrompt"
            && ssx_core::rider_showcase::enabled()
            && ssx_core::rider_showcase::level_offer()
            && !BUTTON_GLOWING.load(std::sync::atomic::Ordering::Relaxed)
            && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcBioPrompt")
        {
            let e = button_hover();
            let b = LEVEL_BUTTON.lock().ok().and_then(|b| *b);
            if let Some(b) = b.filter(|b| e > 0.0 && b.x1 - b.x0 > 2.0 && b.y1 - b.y0 > 2.0) {
                let pulse = card_pulse();
                // (its backing only (its largest part), not its icon and words: the glow is the backing's shape)
                let xf = inh.xf.mul(&matrix);
                let backing = match &inst.kind {
                    InstanceKind::Sprite(sp) => sp
                        .children
                        .values()
                        .copied()
                        .filter_map(|k| {
                            let c = player.get(k)?;
                            let bb = player.local_bounds(lib, k).transform(&xf.mul(&c.matrix));
                            (!bb.is_empty() && c.visible).then_some((k, bb, (bb.x1 - bb.x0) * (bb.y1 - bb.y0)))
                        })
                        .max_by(|a, b| a.2.total_cmp(&b.2)),
                    _ => None,
                };
                let (part, bb) = match backing {
                    Some((k, bb, _)) => (Some(k), bb),
                    None => (None, b),
                };
                let (cx, cy) = ((bb.x0 + bb.x1) * 0.5, (bb.y0 + bb.y1) * 0.5);
                let (w, h) = ((bb.x1 - bb.x0).max(1.0), (bb.y1 - bb.y0).max(1.0));
                let layers = 20;
                let reach = 4.0 + 8.0 * e;
                BUTTON_GLOWING.store(true, std::sync::atomic::Ordering::Relaxed);
                for i in (1..=layers).rev() {
                    let d = reach * i as f32 / layers as f32;
                    let f = 1.0 - (i as f32 - 0.5) / layers as f32;
                    let grow = Mat2d::translate(cx, cy)
                        .mul(&Mat2d::scale(1.0 + 2.0 * d / w, 1.0 + 2.0 * d / h))
                        .mul(&Mat2d::translate(-cx, -cy));
                    let a = 0.22 * f * f * e * pulse * inh.cx.mult[3].clamp(0.0, 1.0);
                    let tint =
                        Cxform { mult: [0.0, 0.0, 0.0, a], add: [look().glow[0], look().glow[1], look().glow[2], 0.0] };
                    match part {
                        Some(k) => {
                            let glow = Inherited { xf: grow.mul(&xf), cx: tint, ..inh };
                            self.instance(lib, player, k, glow, out);
                        }
                        None => {
                            let glow = Inherited { xf: grow.mul(&inh.xf), cx: tint, ..inh };
                            self.instance(lib, player, id, glow, out);
                        }
                    }
                }
                BUTTON_GLOWING.store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
        // (a list all shown: drawn inside its black panel, so rows scrolling in or out are cut at its edges, not
        // shown or gone at once; the items whose cells the menu has given to others as it scrolled drawn as they
        // were last drawn, sliding out; its scroll bar right of it)
        // (its lock let go of before the list's drawn: its cells look it up)
        let list = if inh.mask || LIST_MASKING.load(std::sync::atomic::Ordering::Relaxed) {
            None
        } else {
            LIST_DRAW.lock().ok().and_then(|l| {
                l.as_ref().filter(|l| l.grid == id).map(|l| (l.clip, l.ghosts.clone(), l.bar, l.icon_w, l.icon_place))
            })
        };
        if let Some((clip, ghosts, bar, icon_w, icon_place)) = list {
            // (a cell's picture as wide as this, at least, drawn: it's in)
            let min_w = icon_w * 0.6 * (here.xf.a * here.xf.a + here.xf.b * here.xf.b).sqrt();
            LIST_MIN_W.store(min_w.to_bits(), std::sync::atomic::Ordering::Relaxed);
            if let Some((grid, rects)) = SHOP_BUTTONS.lock().ok().and_then(|b| b.clone())
                && grid == id
                && shop_window().is_some()
            {
                draw_shop_buttons(&rects, &here, out);
            }
            let mut mesh = Mesh::default();
            quad(&mut mesh, [clip.x0, clip.y0, clip.x1, clip.y1]);
            let clip_item = DrawItem {
                mesh: Arc::new(mesh),
                paint: Paint::Solid([1.0, 1.0, 1.0, 1.0]),
                transform: here.xf,
                cxform: Cxform::IDENTITY,
                blend: BlendMode::Normal,
            };
            out.extend([Command::MaskBegin, Command::Draw(clip_item.clone()), Command::MaskEnd]);
            LIST_MASKING.store(true, std::sync::atomic::Ordering::Relaxed);
            self.instance_drawn(lib, player, id, inh, out);
            LIST_MASKING.store(false, std::sync::atomic::Ordering::Relaxed);
            let ids = LIST_IDS.lock().map(|i| i.clone()).unwrap_or_default();
            if !ghosts.is_empty()
                && let Ok(d) = LIST_DRAWN.lock()
            {
                let xf = here.xf;
                let frame = LIST_FRAME.load(std::sync::atomic::Ordering::Relaxed);
                for (item, gx, gy) in ghosts {
                    let Some((key, icon)) = ids.get(item) else { continue };
                    let Some((cmds, cx0, cy0, _, drawn)) = d.get(key) else {
                        // (never drawn whole yet (scrolled to fast, its cell still loading): its picture alone, as the
                        // library has it, where its cell's picture goes)
                        if let Some(bitmap) = lib.icon_bitmap(icon)
                            && let Some((rel, ox, oy)) = icon_place
                        {
                            let r = RectF::new(rel.x0 + gx - ox, rel.y0 + gy - oy, rel.x1 + gx - ox, rel.y1 + gy - oy);
                            let w = r.transform(&xf);
                            let (bw, bh) = (bitmap.width().max(1) as f32, bitmap.height().max(1) as f32);
                            let mut mesh = Mesh::default();
                            quad(&mut mesh, [w.x0, w.y0, w.x1, w.y1]);
                            let mut cx = Cxform::IDENTITY;
                            cx.mult[3] = here.cx.mult[3].clamp(0.0, 1.0);
                            out.push(Command::Draw(DrawItem {
                                mesh: Arc::new(mesh),
                                paint: Paint::Bitmap {
                                    bitmap,
                                    matrix: Mat2d::translate(w.x0, w.y0)
                                        .mul(&Mat2d::scale(w.width() / bw, w.height() / bh)),
                                    repeat: false,
                                    smooth: true,
                                },
                                transform: Mat2d::IDENTITY,
                                cxform: cx,
                                blend: BlendMode::Normal,
                            }));
                        }
                        continue;
                    };
                    if *drawn == frame {
                        continue;
                    }
                    let (dx, dy) = (gx - cx0, gy - cy0);
                    let t = Mat2d::translate(xf.a * dx + xf.c * dy, xf.b * dx + xf.d * dy);
                    out.extend(cmds.iter().map(|c| match c {
                        Command::Draw(d) => {
                            let mut d = d.clone();
                            d.transform = t.mul(&d.transform);
                            Command::Draw(d)
                        }
                        other => other.clone(),
                    }));
                }
            }
            out.extend([Command::MaskPopBegin, Command::Draw(clip_item), Command::MaskPopEnd]);
            // (the Custom Event Menus mod: the shop's list's left edge and its panel's top and bottom as drawn (window
            // pixels): the black left of it, round its kinds' buttons, no item's)
            if shop_window().is_some()
                && let Ok(mut d) = SHOP_LIST_EDGE.lock()
            {
                let panel = clip.transform(&here.xf);
                *d = icon_place.map(|(rel, _, _)| (rel.transform(&here.xf).x0, panel.y0, panel.y1));
            }
            // (the Custom Event Menus mod: the scroll bar as drawn (window pixels), for the mouse to drag)
            if let Ok(mut b) = LIST_BAR.lock() {
                let geo = LIST_BAR_GEO.lock().ok().and_then(|g| *g);
                *b = bar.zip(geo).map(|((track, thumb), geo)| {
                    (track.transform(&here.xf), thumb.transform(&here.xf), geo, std::time::Instant::now())
                });
            }
            if let Some((track, thumb)) = bar {
                let a = here.cx.mult[3].clamp(0.0, 1.0);
                for (r, c, alpha) in [(track, [1.0, 1.0, 1.0], 0.12), (thumb, VIEW_MORE_LIT_EDGE, 0.9)] {
                    let w = r.transform(&here.xf);
                    let mut m = Mesh::default();
                    quad(&mut m, [w.x0, w.y0, w.x1, w.y1]);
                    solid(out, m, c, alpha * a);
                }
            }
            // (the Custom Event Menus mod: a suit's or board's perks dropped down over it, over the list)
            if shop_window().is_some() {
                self.draw_perk_menu(lib, id, &here);
            }
            return;
        }
        // (the shop window's kinds' buttons: drawn with its list, over its black panel)
        if !inh.mask
            && !LIST_MASKING.load(std::sync::atomic::Ordering::Relaxed)
            && let Some((grid, rects)) = SHOP_BUTTONS.lock().ok().and_then(|b| b.clone())
            && grid == id
            && shop_window().is_some()
        {
            draw_shop_buttons(&rects, &here, out);
        }
        // (the suit window's View More cell: drawn as the port's own box, not its art)
        if !inh.mask
            && let Some(v) = view_more_cell()
            && v.cell == id
        {
            view_more_button(&v, &here, out);
            return;
        }
        match &inst.kind {
            InstanceKind::Sprite(s) => {
                // TODO(guess): the nine regions' mapping is Flash's model; settle: the consumer of the key data 0x82687D48 fills (kept at the mesh's +0x34, 0x82688BE8 → 0x82687250).
                let slice = match inst.scale9 {
                    Some(grid) => {
                        let (sx, sy, rest) = Slice9::split(&matrix);
                        let scaled = (sx - 1.0).abs() >= 1e-3 || (sy - 1.0).abs() >= 1e-3;
                        let bounds = player.local_bounds(lib, id);
                        let grid = widened_grid(inst, grid, bounds);
                        let grid = copied_grid(id, grid, bounds);
                        (scaled && !bounds.is_empty())
                            .then(|| (Slice9 { grid, bounds, sx, sy }, inh.xf.mul(&rest), Mat2d::IDENTITY))
                    }
                    None => inh.slice.map(|(sl, base, to_grid)| (sl, base, to_grid.mul(&matrix))),
                };
                let here = Inherited { slice, ..here };
                let mut masks: Vec<(i32, InstanceId)> = Vec::new();
                let late = if here.mask || inst.name != "mcEquipmentRoot" { None } else { drawn_late() };
                let shop = !here.mask && inst.name == "mcEquipmentRoot" && shop_button().is_some();
                for (&depth, &child) in &s.children {
                    while masks.last().is_some_and(|m| depth > m.0) {
                        let (_, m) = masks.pop().expect("an open mask");
                        self.pop_mask(lib, player, m, here, out);
                    }
                    let Some(c) = player.get(child) else { continue };
                    // (a part drawn later, over another: the Survival box over the Gear option)
                    if late.is_some_and(|l| l.0 == child) {
                        continue;
                    }
                    if let Some((part, _, to)) = late.filter(|l| l.1 == child) {
                        if shop {
                            self.draw_shop_button(lib, player, false, out);
                        }
                        self.instance(lib, player, child, here, out);
                        self.instance(lib, player, part, Inherited { xf: to.mul(&here.xf), ..here }, out);
                        if shop {
                            self.draw_shop_button(lib, player, true, out);
                        }
                        continue;
                    }
                    // (the shop button, drawn with the options)
                    if shop && c.name == "mcSlots" {
                        self.draw_shop_button(lib, player, false, out);
                        self.instance(lib, player, child, here, out);
                        self.draw_shop_button(lib, player, true, out);
                        continue;
                    }
                    if let Some(clip) = c.clip_depth.filter(|_| !here.mask) {
                        out.push(Command::MaskBegin);
                        self.instance(lib, player, child, Inherited { mask: true, ..here }, out);
                        out.push(Command::MaskEnd);
                        masks.push((clip, child));
                        continue;
                    }
                    // (the rider list's newly highlighted card, as it was, sliding in under itself)
                    let list_card = !here.mask
                        && inst.name == "mcRiderMenu"
                        && c.name.starts_with("clipInstance")
                        && ssx_core::rider_showcase::enabled();
                    if list_card {
                        let top = GHOST_TOP.lock().ok().and_then(|t| *t);
                        if top == Some(child) {
                            draw_card_copies(&here.xf, out);
                            self.instance(lib, player, child, here, out);
                        } else {
                            let start = out.len();
                            let found = ssx_core::rider_showcase::cards_found();
                            // (the card under the mouse: a little larger, edged in a blue glow)
                            let hover = hovered_card_px().filter(|h| {
                                let b = player.local_bounds(lib, child).transform(&here.xf.mul(&c.matrix));
                                let (bx, hx) = ((b.x0 + b.x1) * 0.5, (h.x0 + h.x1) * 0.5);
                                !b.is_empty() && (h.x0..=h.x1).contains(&bx) && (b.x0..=b.x1).contains(&hx)
                            });
                            match hover {
                                Some(h) => {
                                    let (cx, cy) = ((h.x0 + h.x1) * 0.5, (h.y0 + h.y1) * 0.5);
                                    let grow = Mat2d::translate(cx, cy)
                                        .mul(&Mat2d::scale(look().hover_grow, look().hover_grow))
                                        .mul(&Mat2d::translate(-cx, -cy));
                                    let bigger = Inherited { xf: grow.mul(&here.xf), ..here };
                                    let before = ssx_core::rider_showcase::cards_found();
                                    self.instance(lib, player, child, bigger, out);
                                    // (round its frame as just drawn (larger); else as last drawn, made larger)
                                    let frame = (ssx_core::rider_showcase::cards_found() > before)
                                        .then(ssx_core::rider_showcase::last_card_found)
                                        .flatten()
                                        .zip(FRAME_SIZE.lock().ok().and_then(|s| *s))
                                        .map(|(r, (w, hgt))| [r[0] * w, r[1] * hgt, r[2] * w, r[3] * hgt]);
                                    let (hw, hh) = (
                                        (h.x1 - h.x0) * look().hover_grow * 0.5,
                                        (h.y1 - h.y0) * look().hover_grow * 0.5,
                                    );
                                    let alpha = (here.cx.mult[3] * c.cxform.mult[3]).clamp(0.0, 1.0);
                                    hover_glow(out, frame.unwrap_or([cx - hw, cy - hh, cx + hw, cy + hh]), alpha);
                                }
                                None => self.instance(lib, player, child, here, out),
                            }
                            // (whose card it is, for the mouse; and where, for its copies sliding on)
                            if ssx_core::rider_showcase::cards_found() > found
                                && let Some((rider, _)) = CARD_RIDERS
                                    .lock()
                                    .ok()
                                    .and_then(|m| m.as_ref().and_then(|h| h.get(&child).cloned()))
                            {
                                ssx_core::rider_showcase::name_last_card(&rider);
                                if c.visible
                                    && c.cxform.mult[3] >= 0.99
                                    && hover.is_none()
                                    && let (Some(r), Some((w, h))) = (
                                        ssx_core::rider_showcase::last_card_found(),
                                        FRAME_SIZE.lock().ok().and_then(|s| *s),
                                    )
                                    && let Ok(mut m) = CARD_RECTS.lock()
                                {
                                    m.insert(rider, RectF { x0: r[0] * w, y0: r[1] * h, x1: r[2] * w, y1: r[3] * h });
                                }
                            }
                            // (only as it's fully shown: not fading in at the list's end)
                            if c.visible && c.cxform.mult[3] >= 0.99 {
                                remember_card(lib, player, child, c, &here.xf, start, out);
                            }
                        }
                        continue;
                    }
                    // (a portrait of the rider list: drawn as last shown while the menu's loading it into another card)
                    if !here.mask
                        && c.name == "mcPortraitContainer"
                        && ssx_core::rider_showcase::enabled()
                        && !in_grown_cell(c)
                        && in_list_card(player, c)
                    {
                        let start = out.len();
                        let xf = here.xf.mul(&c.matrix);
                        self.instance(lib, player, child, here, out);
                        let alpha = (here.cx.mult[3] * c.cxform.mult[3]).clamp(0.0, 1.0);
                        keep_portrait(lib, player, child, &xf, alpha, start, out);
                        continue;
                    }
                    // (a marker of the globe: moved to where the globe is this frame (fe::globe::markers); only with
                    // the Enhanced Menus mod on)
                    if ssx_core::rider_showcase::enabled()
                        && let Some(index) = c.name.strip_prefix("globe_data_").and_then(|n| n.parse::<usize>().ok())
                        && inst.name == "holder_0"
                        && inst.parent.and_then(|p| player.get(p)).is_some_and(|o| o.name == "mcBillboardContainer")
                        && let Some((dx, dy)) = crate::game::fe::globe::markers::moved(index)
                    {
                        // (the stage's pixels in the holder's units: twips)
                        let xf = here.xf.mul(&Mat2d::translate(dx * 20.0, dy * 20.0));
                        self.instance(lib, player, child, Inherited { xf, ..here }, out);
                        continue;
                    }
                    self.instance(lib, player, child, here, out);
                }
                while let Some((_, m)) = masks.pop() {
                    self.pop_mask(lib, player, m, here, out);
                }
                if !here.mask && player.hud_extra >= 0.5 && is_side_dimmer(lib, player, inst) {
                    self.side_dimmer_edges(lib, player, inst, &matrix, &here, out);
                }
                if !here.mask && inst.name == "mcItem" && ssx_core::rider_showcase::enabled() {
                    favourite_star(lib, player, id, &here, out);
                }
            }
            InstanceKind::Shape | InstanceKind::Morph | InstanceKind::Bitmap => {
                // (the shop button highlighted: its box's highlighted picture in place of its plain one)
                let swapped;
                let shown = match LIT_SWAP.with(|c| c.get()).filter(|c| c.2 == id) {
                    Some(c) => {
                        let mut copy = inst.clone();
                        copy.character = Some(c.3);
                        swapped = copy;
                        &swapped
                    }
                    None => inst,
                };
                let Some(mesh) = self.character_mesh(lib, shown, &here.xf) else { return };
                let mesh =
                    if !inh.mask && in_narrow_popup_band(player, inst) { Arc::new(faded_band(&mesh)) } else { mesh };
                match &inh.slice {
                    Some((sl, base, to_grid)) => {
                        let sliced = Inherited { xf: *base, ..here };
                        let shape = to_grid.mul(&matrix);
                        let opaque = OPAQUE_CARD.with(|c| c.get());
                        for layer in &mesh.layers {
                            let m = Arc::new(sl.slice(&layer.mesh, &shape));
                            let item = DrawItem {
                                mesh: m,
                                paint: if opaque { opaque_paint(&layer.paint) } else { layer.paint.clone() },
                                transform: *base,
                                cxform: if opaque { opaque_cx(sliced.cx, &layer.paint) } else { sliced.cx },
                                blend: sliced.blend,
                            };
                            out.push(Command::Draw(item));
                        }
                    }
                    None if OPAQUE_CARD.with(|c| c.get()) => {
                        for l in &mesh.layers {
                            out.push(Command::Draw(DrawItem {
                                mesh: l.mesh.clone(),
                                paint: opaque_paint(&l.paint),
                                transform: here.xf,
                                cxform: opaque_cx(here.cx, &l.paint),
                                blend: here.blend,
                            }));
                        }
                    }
                    None => emit(out, &mesh, &here),
                }
            }
            InstanceKind::EditText(t) => {
                let param = inst.filter.filter(|_| !here.mask && !self.no_filters).map(|f| TextFieldParam::new(&f));
                let tr = t.layout.text_rect;
                let crate::text::Drawn { lines: visible, glyphs: shown, clip } = t.layout.drawn();
                let clip = clip && !here.mask;
                let b = tr;
                let rect = clip.then(|| {
                    let mesh = Mesh {
                        vertices: vec![[b.x0, b.y0], [b.x1, b.y0], [b.x1, b.y1], [b.x0, b.y1]],
                        indices: vec![0, 1, 2, 0, 2, 3],
                        paint: Vec::new(),
                    };
                    DrawItem {
                        mesh: Arc::new(mesh),
                        paint: Paint::Solid([1.0; 4]),
                        transform: here.xf,
                        cxform: here.cx,
                        blend: BlendMode::Normal,
                    }
                });
                if let Some(r) = &rect {
                    out.extend([Command::MaskBegin, Command::Draw(r.clone()), Command::MaskEnd]);
                }
                // (the Custom Event Menus mod: the menus' own font kept, for the shop's perks' drop-down)
                if !PERK_FONT_SET.load(std::sync::atomic::Ordering::Relaxed) {
                    let mut last: Option<&Arc<Font>> = None;
                    for g in &shown {
                        if !last.is_some_and(|l| Arc::ptr_eq(l, &g.font)) {
                            perk_font_offer(&g.font);
                            last = Some(&g.font);
                        }
                    }
                }
                let mut layers = TextLayers::default();
                // PORT(choice): a text's underlines and its images' pens find their pixels on the console's pixel
                // grid — the stage's pixels, scaled with the stage to the window, so an underline is a console pixel
                // thick and an image starts on a console pixel's column at any window size; the console drew its
                // movies into a 1280 × 720 target, where the stage's pixels were the screen's.
                let device = self.grid.mul(&here.xf);
                let pen = PenSnap::new(&device);
                for g in shown {
                    let size = if g.missing { g.px * 20.0 } else { g.scale * crate::text::em_units(&g.font) };
                    let faux = Faux { bold: g.faux_bold, italic: g.faux_italic };
                    let glyph = TextGlyph { font: &g.font, index: g.index, size, at: (g.x, g.y), color: g.color, faux };
                    if let Some(fit) = &g.image {
                        layers.image.push(text_image(fit, (pen.x(g.x, g.y), g.y), &here));
                    } else if g.missing {
                        missing_glyph(&glyph, &here.xf, &here, param.as_ref(), &mut layers);
                    } else {
                        self.text_glyph(&glyph, &here.xf, &here, param.as_ref(), &mut layers);
                    }
                }
                for u in t.layout.underlines(visible, tr) {
                    layers.underline.extend(underline_draw(&u, &device, &here));
                }
                layers.emit(out);
                if let Some(r) = rect {
                    out.extend([Command::MaskPopBegin, Command::Draw(r), Command::MaskPopEnd]);
                }
            }
            InstanceKind::StaticText => self.static_text(lib, inst, here, out),
        }
    }

    fn pop_mask(&mut self, lib: &Library, player: &Player, mask: InstanceId, here: Inherited, out: &mut Vec<Command>) {
        out.push(Command::MaskPopBegin);
        self.instance(lib, player, mask, Inherited { mask: true, ..here }, out);
        out.push(Command::MaskPopEnd);
    }
}

fn emit(out: &mut Vec<Command>, mesh: &ShapeMesh, here: &Inherited) {
    for layer in &mesh.layers {
        out.push(Command::Draw(DrawItem {
            mesh: layer.mesh.clone(),
            paint: layer.paint.clone(),
            transform: here.xf,
            cxform: here.cx,
            blend: here.blend,
        }));
    }
}

impl Renderer {
    fn tessellated(
        &mut self,
        key: MeshKey,
        what: impl FnOnce() -> String,
        make: impl FnOnce(&mut Budget) -> Result<ShapeMesh, OverBudget>,
    ) -> Option<Arc<ShapeMesh>> {
        if let Some(c) = self.meshes.get_mut(&key) {
            c.frame = self.frame;
            return Some(c.mesh.clone());
        }
        if self.frame_work.reached(&FRAME_TESSELLATION) {
            self.tess_stats.deferred += 1;
            return None;
        }
        let mut budget = Budget::shape();
        let made = make(&mut budget);
        self.frame_work.add(budget.used());
        self.tess_stats.shape_peak.peak(budget.used());
        self.tessellated += 1;
        let mesh = match made {
            Ok(m) => m,
            Err(e) => {
                self.tess_stats.refused += 1;
                if self.refused.len() < REFUSED_KEPT {
                    self.refused.push(format!("{}: {e}", what()));
                }
                ShapeMesh::default()
            }
        };
        let vertices: u64 = mesh.layers.iter().map(|l| l.mesh.vertices.len() as u64).sum();
        if self.cached_vertices + vertices > CACHE_VERTICES {
            let (frame, before) = (self.frame, self.meshes.len());
            self.meshes.retain(|_, c| c.frame == frame);
            self.tess_stats.evicted += (before - self.meshes.len()) as u64;
            self.cached_vertices = self.meshes.values().map(|c| c.vertices).sum();
        }
        let mesh = Arc::new(mesh);
        if self.cached_vertices + vertices <= CACHE_VERTICES {
            self.meshes.insert(key, Cached { mesh: mesh.clone(), vertices, frame: self.frame, owner: None });
            self.cached_vertices += vertices;
            self.tess_stats.cached_vertices_peak = self.tess_stats.cached_vertices_peak.max(self.cached_vertices);
        }
        Some(mesh)
    }

    /// The rider showcase's grown card: its inner frame (a notched outline, the notch for the level number, which
    /// now sits below it) drawn as a plain rectangle, in the frame's own colour.
    #[allow(clippy::too_many_arguments)]
    fn square_frame(
        &mut self,
        lib: &Library,
        player: &Player,
        id: InstanceId,
        inst: &Instance,
        inh: &Inherited,
        matrix: &Mat2d,
        here: &Inherited,
        out: &mut Vec<Command>,
    ) {
        let b = player.local_bounds(lib, id);
        if b.is_empty() {
            return;
        }
        let mut r = b.transform(matrix);
        // (its top lowered: more room for the rider's name over it; centred on the card)
        r.y0 += (r.y1 - r.y0) * look().view_top_drop - look().view_top_raise_px / inh.xf.x_scale().max(1e-6);
        if let Some(g) = GROW.lock().ok().and_then(|g| *g) {
            let dx = inner_shift(g);
            r.x0 += dx;
            r.x1 += dx;
        }
        let t = 3.0 / inh.xf.x_scale().max(1e-6);
        let mut paint = None;
        let mut cx = here.cx;
        if let InstanceKind::Sprite(s) = &inst.kind {
            for &c in s.children.values() {
                let Some(child) = player.get(c) else { continue };
                if let Some(m) = self.character_mesh(lib, child, &here.xf.mul(&child.matrix)) {
                    paint = m.layers.iter().find_map(|l| match &l.paint {
                        Paint::Solid(c) => Some(*c),
                        _ => None,
                    });
                }
                if paint.is_some() {
                    cx = here.cx.concat(&child.cxform);
                    break;
                }
            }
        }
        let colour = paint.unwrap_or([0.25, 0.85, 0.6, 1.0]);
        // How bright the line is drawn now (the menu pulses it): the card's glow pulses with it.
        let shown = cx.apply(colour);
        let bright = shown[3] * shown[0].max(shown[1]).max(shown[2]);
        if let Ok(mut p) = INNER_PULSE.lock() {
            p.1 = p.1.max(bright) * 0.999 + bright * 0.001;
            p.0 = if p.1 > 1e-3 { (bright / p.1).clamp(0.0, 1.0) } else { 1.0 };
        }
        // (the Custom Event Menus mod: the line pulses on a steady beat of its own (the menu's own pulse doesn't run
        // while the card's kept lit), the card's glow with it)
        if ssx_core::rider_showcase::enabled() {
            let pulse = card_pulse();
            if let Ok(mut p) = INNER_PULSE.lock() {
                p.0 = pulse;
            }
            cx = here.cx;
            cx.mult[3] *= pulse;
        }
        // (where it is (window pixels) and its colour: the rider's view's frame on the gear steps grows from it)
        if let Ok(mut last) = INNER_LAST.lock() {
            let w = r.transform(&inh.xf);
            *last = Some(([w.x0, w.y0, w.x1, w.y1], colour));
        }
        // (the rider's view's frame shrinking back into the card: the card's own one shows once it's there)
        if frame_returning() {
            return;
        }
        // (the sides between the top and the bottom: the corners drawn once, not twice over (brighter, the line being
        // see-through as it pulses))
        let mut mesh = Mesh::default();
        for [x0, y0, x1, y1] in [
            [r.x0, r.y0, r.x1, r.y0 + t],
            [r.x0, r.y1 - t, r.x1, r.y1],
            [r.x0, r.y0 + t, r.x0 + t, r.y1 - t],
            [r.x1 - t, r.y0 + t, r.x1, r.y1 - t],
        ] {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
            mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid(colour),
            transform: inh.xf,
            cxform: cx,
            blend: here.blend,
        }));
    }

    fn character_mesh(&mut self, lib: &Library, inst: &Instance, xf: &Mat2d) -> Option<Arc<ShapeMesh>> {
        let r = inst.character?;
        let bucket = scale_bucket(xf.max_scale());
        let key = match inst.kind {
            InstanceKind::Morph => MeshKey::Morph(r, (inst.ratio * 65535.0).round() as u16, bucket),
            InstanceKind::Bitmap => match lib.resolve(r)?.1 {
                Character::Bitmap(b) => MeshKey::Bitmap(r, b.rect),
                _ => MeshKey::Bitmap(r, [0; 4]),
            },
            _ => MeshKey::Shape(r, bucket),
        };
        let tol = bucket_tolerance(bucket);
        let what = || format!("{}: character {} at scale 2^{bucket}", lib.movie(r.movie).path, r.id);
        match lib.resolve(r)?.1 {
            Character::Shape(s) => self.tessellated(key, what, |b| {
                shape::build(lib, r.movie, &s.shape.styles, &s.shape.records, s.uses_fill_winding_rule, &tol, b)
            }),
            Character::Morph(ms) => self.tessellated(key, what, |b| {
                let (styles, records) = shape::morph_at(ms, inst.ratio);
                shape::build(lib, r.movie, &styles, &records, false, &tol, b)
            }),
            Character::Bitmap(b) => self.tessellated(key, what, |_| Ok(bitmap_quad(*b))),
            _ => None,
        }
    }

    fn glyph(&mut self, font: &Arc<Font>, index: usize, scale: f32, faux: Faux) -> Arc<ShapeMesh> {
        let bucket = scale_bucket(scale);
        let key = MeshKey::Glyph(Arc::as_ptr(font) as usize, index, bucket, faux);
        let tol = bucket_tolerance(bucket);
        let what = || format!("font {:?}: glyph {index} at scale 2^{bucket}", font.name);
        let mesh = self.tessellated(key, what, |b| {
            let mesh = match font.glyphs.get(index) {
                Some(g) => match crate::faux::faux_records(&g.records, font, faux) {
                    Some(r) => shape::glyph_mesh(&r, tol.curve, b)?,
                    None => shape::glyph_mesh(&g.records, tol.curve, b)?,
                },
                None => Mesh::default(),
            };
            let layers = if mesh.is_empty() {
                Vec::new()
            } else {
                vec![shape::ShapeLayer { paint: Paint::Solid([1.0; 4]), mesh: Arc::new(mesh) }]
            };
            Ok(ShapeMesh { layers })
        });
        if let Some(c) = self.meshes.get_mut(&key) {
            c.owner.get_or_insert_with(|| Arc::downgrade(font));
        }
        mesh.unwrap_or_default()
    }

    fn static_text(&mut self, lib: &Library, inst: &Instance, here: Inherited, out: &mut Vec<Command>) {
        let Some(r) = inst.character else { return };
        let Some((owner, Character::Text(t))) = lib.resolve(r) else { return };
        let param = inst.filter.filter(|_| !here.mask && !self.no_filters).map(|f| TextFieldParam::new(&f));
        let mut layers = TextLayers::default();
        let base = here.xf.mul(&Mat2d::from_swf(&t.matrix));
        let (mut font, mut color, mut height) = (None, [0.0, 0.0, 0.0, 1.0], 240.0);
        let (mut x, mut y) = (0.0f32, 0.0f32);
        for rec in &t.records {
            if let Some(fid) = rec.font_id {
                font = match lib.resolve(CharRef { movie: owner.movie, id: fid }) {
                    Some((_, Character::Font(f))) => Some(f.clone()),
                    _ => None,
                };
            }
            if let Some(c) = rec.color {
                color = crate::geom::rgba(c);
            }
            if let Some(h) = rec.height {
                height = f32::from(h);
            }
            if let Some(dx) = rec.x_offset {
                x = f32::from(dx);
            }
            if let Some(dy) = rec.y_offset {
                y = f32::from(dy);
            }
            let Some(f) = font.clone() else { break };
            for &(g, adv) in &rec.glyphs {
                let glyph =
                    TextGlyph { font: &f, index: g as usize, size: height, at: (x, y), color, faux: Faux::default() };
                if glyph.index < f.glyphs.len() {
                    self.text_glyph(&glyph, &base, &here, param.as_ref(), &mut layers);
                } else {
                    missing_glyph(&glyph, &base, &here, param.as_ref(), &mut layers);
                }
                x += adv as f32;
            }
        }
        layers.emit(out);
    }

    fn text_glyph(
        &mut self,
        g: &TextGlyph,
        node: &Mat2d,
        here: &Inherited,
        param: Option<&TextFieldParam>,
        layers: &mut TextLayers,
    ) {
        use crate::glyph::{CachedGlyph, height_ratio, snapped_size};
        let ratio = height_ratio(node);
        let screen = g.size * ratio;
        let shadow = param.and_then(|p| p.shadow);
        if let Some(sh) = shadow.filter(ShadowParam::drawn) {
            let ss = shadow_size(screen);
            let f = sh.filter.with_faux(g.faux);
            if let CachedGlyph::Raster(r) = self.glyphs.filtered(g.font, g.index, ss, f, ratio, screen) {
                let pen = node.mul(&Mat2d::translate(g.at.0 + sh.offset.0, g.at.1 + sh.offset.1));
                layers.shadow.push(raster_draw(&r, ss, g.size, &pen, sh.color, here));
            }
        }
        if shadow.is_some_and(|s| s.filter.flags & GlyphFilter::KNOCKOUT != 0) {
            return;
        }
        let fs = snapped_size(screen);
        let pen = node.mul(&Mat2d::translate(g.at.0, g.at.1));
        let cached = match param.map(|p| p.text).filter(GlyphFilter::blurred) {
            Some(f) => self.glyphs.filtered(g.font, g.index, fs, f.with_faux(g.faux), ratio, screen),
            None => self.glyphs.glyph(g.font, g.index, fs, g.faux),
        };
        match cached {
            CachedGlyph::Raster(r) => layers.raster.push(raster_draw(&r, fs, g.size, &pen, g.color, here)),
            CachedGlyph::Empty => {}
            CachedGlyph::Vector => {
                let k = g.size / crate::text::em_units(g.font);
                let xf = pen.mul(&Mat2d::scale(k, k));
                let mesh = self.glyph(g.font, g.index, xf.max_scale(), g.faux);
                for layer in &mesh.layers {
                    layers.vector.push(Command::Draw(DrawItem {
                        mesh: layer.mesh.clone(),
                        paint: Paint::Solid(g.color),
                        transform: xf,
                        cxform: here.cx,
                        blend: here.blend,
                    }));
                }
            }
        }
    }

    pub fn cached(&self) -> usize {
        self.meshes.len()
    }

    pub fn cached_vertices(&self) -> u64 {
        self.cached_vertices
    }

    pub fn tessellate_all(&mut self, lib: &Library, movie: crate::library::MovieId, scale: f32) -> (usize, usize) {
        let tol = Tolerance::for_scale(scale);
        let (mut n, mut tris) = (0, 0);
        let m = lib.movie(movie);
        let mut ids: Vec<u16> = m.chars.keys().copied().collect();
        ids.sort();
        for id in ids {
            let mut budget;
            let mesh = match &m.chars[&id] {
                Character::Shape(s) => {
                    budget = Budget::shape();
                    shape::build(
                        lib,
                        movie,
                        &s.shape.styles,
                        &s.shape.records,
                        s.uses_fill_winding_rule,
                        &tol,
                        &mut budget,
                    )
                }
                Character::Morph(ms) => {
                    let (a, ra) = shape::morph_at(ms, 0.0);
                    let (b, rb) = shape::morph_at(ms, 1.0);
                    budget = Budget::shape();
                    shape::build(lib, movie, &a, &ra, false, &tol, &mut budget).and_then(|mut mesh| {
                        budget = Budget::shape();
                        mesh.layers.extend(shape::build(lib, movie, &b, &rb, false, &tol, &mut budget)?.layers);
                        Ok(mesh)
                    })
                }
                _ => continue,
            };
            self.tess_stats.shape_peak.peak(budget.used());
            let Ok(mesh) = mesh else {
                self.tess_stats.refused += 1;
                continue;
            };
            n += 1;
            tris += mesh.triangle_count();
        }
        (n, tris)
    }
}

fn missing_glyph(
    g: &TextGlyph,
    node: &Mat2d,
    here: &Inherited,
    param: Option<&TextFieldParam>,
    layers: &mut TextLayers,
) {
    if param.and_then(|p| p.shadow).is_some_and(|s| s.filter.flags & GlyphFilter::KNOCKOUT != 0) {
        return;
    }
    let [x0, y0, x1, y1] = crate::text::missing_box(g.size);
    let (px, py) = g.at;
    let mesh = Mesh {
        vertices: vec![[px + x0, py + y0], [px + x1, py + y0], [px + x1, py + y1], [px + x0, py + y1]],
        indices: vec![0, 1, 2, 0, 2, 3],
        paint: Vec::new(),
    };
    layers.raster.push(Command::Draw(DrawItem {
        mesh: Arc::new(mesh),
        paint: Paint::Solid(g.color),
        transform: *node,
        cxform: here.cx,
        blend: here.blend,
    }));
}

struct PenSnap {
    device: Mat2d,
    inverse: Mat2d,
    on: bool,
}

impl PenSnap {
    fn new(device: &Mat2d) -> Self {
        let on = device.c.mul_add(0.0, device.a).abs() <= 1e-6 || device.d.mul_add(0.0, device.b).abs() <= 1e-6;
        PenSnap { device: *device, inverse: device.scaleform_inverse(), on }
    }

    fn x(&self, x: f32, y: f32) -> f32 {
        if !self.on {
            return x;
        }
        let (m, i) = (&self.device, &self.inverse);
        let sx = m.c.mul_add(y, m.a * x) + m.tx;
        let sy = m.d.mul_add(y, m.b * x) + m.ty;
        let rx = (f64::from(sx + 0.5)).floor() as f32;
        i.c.mul_add(sy, i.a * rx) + i.tx
    }
}

fn text_image(fit: &crate::text::ImageFit, (px, py): (f32, f32), here: &Inherited) -> Command {
    let [w, h] = fit.bitmap.size;
    let x0 = px;
    let y0 = -((f64::from(fit.fy) * f64::from(fit.base_line_y) - f64::from(py)) as f32);
    let x1 = (f64::from(w) * f64::from(fit.fx) + f64::from(x0)) as f32;
    let y1 = (f64::from(h) * f64::from(fit.fy) + f64::from(y0)) as f32;
    let mesh = Mesh {
        vertices: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
        indices: vec![0, 1, 2, 0, 2, 3],
        paint: Vec::new(),
    };
    let matrix = Mat2d::translate(x0, y0).mul(&Mat2d::scale(fit.fx, fit.fy)).mul(&fit.bitmap.texel_to_pixel());
    Command::Draw(DrawItem {
        mesh: Arc::new(mesh),
        paint: Paint::Bitmap { bitmap: fit.bitmap, matrix, repeat: false, smooth: true },
        transform: here.xf,
        cxform: here.cx,
        blend: here.blend,
    })
}

fn underline_draw(u: &crate::text::Underline, device: &Mat2d, here: &Inherited) -> Option<Command> {
    let m = u.mesh(device)?;
    let mesh = Mesh { vertices: m.vertices.to_vec(), indices: vec![0, 1, 3, 0, 3, 2], paint: Vec::new() };
    Some(Command::Draw(DrawItem {
        mesh: Arc::new(mesh),
        paint: Paint::Solid(u.color),
        transform: here.xf.mul(&m.matrix),
        cxform: here.cx,
        blend: here.blend,
    }))
}

struct TextGlyph<'a> {
    font: &'a Arc<Font>,
    index: usize,
    size: f32,
    at: (f32, f32),
    color: [f32; 4],
    faux: Faux,
}

fn raster_draw(
    r: &crate::glyph::RasterGlyph,
    class: u16,
    size: f32,
    pen: &Mat2d,
    color: [f32; 4],
    here: &Inherited,
) -> Command {
    let k = size / (f32::from(class) * 0.0625).max(1e-5) * r.scale;
    Command::Draw(DrawItem {
        mesh: r.quad.clone(),
        paint: Paint::Glyph { raster: r.raster.clone(), rect: r.rect, color },
        transform: pen.mul(&Mat2d::scale(k, k)),
        cxform: here.cx,
        blend: here.blend,
    })
}

fn bitmap_quad(b: crate::library::BitmapDef) -> ShapeMesh {
    let (w, h) = (b.size[0] as f32 * 20.0, b.size[1] as f32 * 20.0);
    let mesh = Mesh {
        vertices: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
        indices: vec![0, 1, 2, 0, 2, 3],
        paint: Vec::new(),
    };
    let paint = Paint::Bitmap {
        bitmap: b,
        matrix: Mat2d::scale(20.0, 20.0).mul(&b.texel_to_pixel()),
        repeat: false,
        smooth: true,
    };
    ShapeMesh { layers: vec![shape::ShapeLayer { paint, mesh: Arc::new(mesh) }] }
}

const LEADERBOARD_MOVIES: [&str; 2] = ["components/hud/leaderboard.gfx", "components/hud/dynamicleaderboard.gfx"];

// PORT(choice): for windows wider than 16:9 — the standings components place themselves outside `RepositionIfSD`, so
// their topmost clip is shifted right by the window's extra stage width when drawn, as the HUD's `RepositionIfSD` side
// panels are moved out; the console's displays are 16:9 or 4:3.
fn is_leaderboard_movie(lib: &Library, inst: &Instance) -> bool {
    LEADERBOARD_MOVIES.contains(&lib.movie(inst.movie).path.as_str())
}

fn parent_to_root(player: &Player, inst: &Instance) -> Option<Mat2d> {
    let mut up = Mat2d::IDENTITY;
    let mut cur = inst.parent;
    let mut steps = 0;
    while let Some(c) = cur {
        let i = player.get(c)?;
        up = i.matrix.mul(&up);
        cur = i.parent;
        steps += 1;
        if steps > 64 {
            return None;
        }
    }
    Some(up)
}

fn hud_placed(player: &Player, inst: &Instance, m: Mat2d, p: &crate::display::HudPlaced) -> Mat2d {
    let Some(up) = parent_to_root(player, inst) else { return m };
    let Some(down) = up.inverse() else { return m };
    down.mul(&p.matrix()).mul(&up).mul(&m)
}

fn hud_faded(parents: Cxform, own: Cxform, p: &crate::display::HudPlaced) -> Cxform {
    let mut own = own;
    // PORT(choice): the HUD layout screen draws a part the HUD hides or has faded out (its own alpha under 5 %) at its
    // full alpha, as an example of where it goes; the console's HUD has no layout screen.
    if p.example && own.mult[3] < 0.05 {
        own.mult[3] = 1.0;
    }
    let alpha = if p.alpha.is_finite() { p.alpha.clamp(0.0, 1.0) } else { 1.0 };
    Cxform { mult: [1.0, 1.0, 1.0, alpha], add: [0.0; 4] }.concat(&parents.concat(&own))
}

pub fn wide_shift(lib: &Library, player: &Player, id: InstanceId) -> f32 {
    let mut cur = Some(id);
    let mut steps = 0;
    while let Some(c) = cur {
        let Some(i) = player.get(c) else { return 0.0 };
        if wide_leaderboard(lib, player, i).is_some() {
            return player.hud_extra as f32;
        }
        cur = i.parent;
        steps += 1;
        if steps > 64 {
            return 0.0;
        }
    }
    0.0
}

fn wide_leaderboard(lib: &Library, player: &Player, inst: &Instance) -> Option<Mat2d> {
    let extra = player.hud_extra as f32;
    if extra < 0.5 {
        return None;
    }
    if inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.movie == inst.movie) {
        return None;
    }
    if !is_leaderboard_movie(lib, inst) {
        return None;
    }
    let mut cur = inst.parent;
    while let Some(c) = cur {
        let i = player.get(c)?;
        if is_leaderboard_movie(lib, i) {
            return None;
        }
        cur = i.parent;
    }
    let up = parent_to_root(player, inst)?;
    let det = up.determinant();
    if det.abs() < 1e-9 {
        return None;
    }
    let dx = extra * 20.0;
    let m = inst.matrix;
    Some(Mat2d { tx: m.tx + up.d * dx / det, ty: m.ty - up.b * dx / det, ..m })
}

fn is_side_dimmer(lib: &Library, player: &Player, inst: &Instance) -> bool {
    inst.character.as_ref().is_some_and(|c| c.id == 2)
        && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcDimmer")
        && lib.movie(inst.movie).path.to_ascii_lowercase().rsplit(['/', '\\']).next() == Some("dimmer.gfx")
}

impl Renderer {
    // PORT(choice): for windows wider than 16:9 — where the side dimmer's gradient reaches the stage's left or right
    // edge, its padded end colour is drawn on out to the window's edge (the same gradient paint over a quad beyond the
    // shape's bounds), so the dimming does not stop in a hard edge beside the 16:9 stage; the stage's own pixels are
    // unchanged; the console's displays are 16:9 or 4:3.
    fn side_dimmer_edges(
        &mut self,
        lib: &Library,
        player: &Player,
        inst: &Instance,
        matrix: &Mat2d,
        here: &Inherited,
        out: &mut Vec<Command>,
    ) {
        const STAGE_WIDTH_TWIPS: f32 = 1280.0 * 20.0;
        let Some(up) = parent_to_root(player, inst) else { return };
        let to_root = up.mul(matrix);
        let window = (-player.hud_extra as f32 * 20.0, STAGE_WIDTH_TWIPS + player.hud_extra as f32 * 20.0);
        let InstanceKind::Sprite(s) = &inst.kind else { return };
        for &child in s.children.values() {
            let Some(c) = player.get(child) else { continue };
            if !c.visible || !matches!(c.kind, InstanceKind::Shape) {
                continue;
            }
            let full = to_root.mul(&c.matrix);
            if full.b.abs() > 1e-6 || full.c.abs() > 1e-6 || full.a.abs() <= 1e-6 {
                continue;
            }
            let b = player.local_bounds(lib, child);
            if b.is_empty() {
                continue;
            }
            let xf = here.xf.mul(&c.matrix);
            let Some(mesh) = self.character_mesh(lib, c, &xf) else { continue };
            let (sx0, sx1) = (full.a * b.x0 + full.tx, full.a * b.x1 + full.tx);
            let (left, right) = (sx0.min(sx1), sx0.max(sx1));
            let to_local = |x: f32| (x - full.tx) / full.a;
            let span = |a: f32, b: f32| (to_local(a).min(to_local(b)), to_local(a).max(to_local(b)));
            let mut spans = Vec::new();
            if left <= 0.5 && right > 0.5 && window.0 < left {
                spans.push(span(window.0, left));
            }
            if right >= STAGE_WIDTH_TWIPS - 0.5 && left < STAGE_WIDTH_TWIPS - 0.5 && window.1 > right {
                spans.push(span(right, window.1));
            }
            let blend = if matches!(c.blend, BlendMode::Normal | BlendMode::Layer) { here.blend } else { c.blend };
            for layer in &mesh.layers {
                let shape::Paint::Gradient(g) = &layer.paint else { continue };
                if g.spread != 0 {
                    continue;
                }
                for &(x0, x1) in &spans {
                    let quad = Mesh {
                        vertices: vec![[x0, b.y0], [x1, b.y0], [x1, b.y1], [x0, b.y1]],
                        indices: vec![0, 1, 2, 0, 2, 3],
                        paint: Vec::new(),
                    };
                    out.push(Command::Draw(DrawItem {
                        mesh: Arc::new(quad),
                        paint: layer.paint.clone(),
                        transform: xf,
                        cxform: here.cx.concat(&c.cxform),
                        blend,
                    }));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::tests::{empty_lib, movie, po};
    use crate::library::FrameTag;

    #[test]
    fn a_text_images_pen_snaps_to_a_pixel_column() {
        let device = Mat2d { a: 0.05, b: 0.0, c: 0.0, d: 0.05, tx: 10.3, ty: 7.0 };
        let x = PenSnap::new(&device).x(100.0, 40.0);
        assert!((x - 94.0).abs() < 1e-3, "{x}");
        let half = PenSnap::new(&Mat2d { tx: 10.5, ..device }).x(100.0, 40.0);
        assert!((half - 110.0).abs() < 1e-3, "15.5 px goes to 16 px (floor of x + 0.5): {half}");
        let rotated = Mat2d { a: 0.035, b: 0.035, c: -0.035, d: 0.035, tx: 10.3, ty: 7.0 };
        assert!(!PenSnap::new(&rotated).on);
        assert_eq!(PenSnap::new(&rotated).x(100.0, 40.0), 100.0);
        assert!(PenSnap::new(&Mat2d { a: 0.0, b: 0.05, c: -0.05, d: 0.0, tx: 10.3, ty: 7.0 }).on);
    }

    #[test]
    fn a_padded_image_maps_the_whole_file_onto_its_target() {
        let b = crate::library::BitmapDef { image: 0, rect: [0, 0, 248, 464], size: [248, 461] };
        let mesh = bitmap_quad(b);
        let l = &mesh.layers[0];
        assert_eq!(l.mesh.vertices[2], [248.0 * 20.0, 461.0 * 20.0]);
        let Paint::Bitmap { matrix, .. } = &l.paint else { panic!("a bitmap paint") };
        let (u, v) = matrix.inverse().expect("invertible").apply(248.0 * 20.0, 461.0 * 20.0);
        assert!((u - 248.0).abs() < 1e-3 && (v - 464.0).abs() < 1e-3, "{u} {v}");
        assert_eq!(crate::library::BitmapDef::of_rect(0, [2, 3, 12, 23]).size, [10, 20]);
    }

    #[test]
    fn the_popup_bands_ends_fade_out() {
        let g = shape::GradientPaint {
            kind: shape::GradientKind::Linear,
            matrix: Mat2d::IDENTITY,
            spread: 0,
            interpolation: 0,
            stops: vec![(0.0, [0.0, 0.1, 0.1, 1.0]), (0.5, [0.0, 0.0, 0.0, 1.0]), (1.0, [0.0, 0.1, 0.1, 0.65])],
        };
        let f = fade_ends(&g);
        assert_eq!((f.sample(0.0)[3], f.sample(1.0)[3]), (0.0, 0.0), "nothing at the ends");
        assert_eq!(f.sample(0.5), g.sample(0.5), "the middle as it was");
        assert!(f.sample(0.05)[3] < f.sample(0.15)[3] && f.sample(0.15)[3] < 1.0, "easing in");
    }

    #[test]
    fn clip_layers_bracket_their_depth_range() {
        let mut lib = empty_lib();
        let mut mask = po(1, Some(1), false, 0);
        mask.clip_depth = Some(3);
        mask.flags |= 0x40;
        let m = movie(
            &mut lib,
            vec![vec![
                FrameTag::Place(Arc::new(mask)),
                FrameTag::Place(Arc::new(po(2, Some(2), false, 0))),
                FrameTag::Place(Arc::new(po(5, Some(2), false, 0))),
            ]],
        );
        let mut player = Player::new();
        player.load_level(&lib, m, 0);
        let list = Renderer::new().build(&lib, &player, (1280, 720), ScaleMode::NoBorder);
        let kinds: Vec<&str> = list
            .commands
            .iter()
            .map(|c| match c {
                Command::Draw(_) => "draw",
                Command::MaskBegin => "begin",
                Command::MaskEnd => "end",
                Command::MaskPopBegin => "pop",
                Command::MaskPopEnd => "popend",
            })
            .collect();
        assert_eq!(kinds, ["begin", "draw", "end", "draw", "pop", "draw", "popend", "draw"]);
    }

    #[test]
    fn the_side_dimmer_reaches_the_window_edge_only_in_a_wider_window() {
        use crate::library::{FrameDef, MovieDef, TimelineDef};
        use ssx_formats::gfx::shape::{DefineShape, FillStyle, Gradient, Shape, ShapeRecord, Styles};
        use ssx_formats::gfx::types::{Matrix, Rect, Rgba};
        let (w, h) = (436 * 20, 728 * 20);
        let gradient = FillStyle::Gradient {
            kind: 0x10,
            matrix: Matrix { a: -0.2661, d: -0.4443, tx: 218 * 20, ..Matrix::IDENTITY },
            gradient: Gradient {
                spread: 0,
                interpolation: 0,
                records: vec![(29, Rgba { r: 0x4E, g: 0x9F, b: 0xB1, a: 0 }), (214, Rgba { r: 0, g: 0, b: 0, a: 255 })],
                focal: None,
            },
        };
        let records = vec![
            ShapeRecord::StyleChange {
                move_to: Some((0, 0)),
                fill0: None,
                fill1: Some(1),
                line: None,
                new_styles: None,
            },
            ShapeRecord::Straight { dx: w, dy: 0 },
            ShapeRecord::Straight { dx: 0, dy: h },
            ShapeRecord::Straight { dx: -w, dy: 0 },
            ShapeRecord::Straight { dx: 0, dy: -h },
        ];
        let shape = DefineShape {
            version: 3,
            id: 1,
            bounds: Rect { x_min: 0, x_max: w, y_min: 0, y_max: h },
            edge_bounds: None,
            unk_reserved: 0,
            uses_fill_winding_rule: false,
            uses_non_scaling_strokes: false,
            uses_scaling_strokes: false,
            shape: Shape { styles: Styles { fills: vec![gradient], lines: Vec::new() }, records },
        };
        let build = |tx: i32, extra: f64| {
            let mut lib = empty_lib();
            let id = lib.movies().len();
            let frame = |tags: Vec<FrameTag>| vec![FrameDef { tags, ..Default::default() }];
            let sprite =
                |sid: u16, tags| Character::Sprite(Arc::new(TimelineDef { movie: id, id: sid, frames: frame(tags) }));
            let mut chars = HashMap::new();
            chars.insert(1, Character::Shape(Arc::new(shape.clone())));
            chars.insert(2, sprite(2, vec![FrameTag::Place(Arc::new(po(1, Some(1), false, 0)))]));
            chars.insert(7, sprite(7, vec![FrameTag::Place(Arc::new(po(1, Some(2), false, tx)))]));
            let named =
                ssx_formats::gfx::place::PlaceObject { name: Some("mcDimmer".into()), ..po(1, Some(7), false, 0) };
            let m = lib.insert_movie(MovieDef {
                path: "views/dimmer.gfx".into(),
                dir: String::new(),
                version: 8,
                frame_rate: 30.0,
                stage: RectF::new(0.0, 0.0, 25600.0, 14400.0),
                background: None,
                swf_name: "Dimmer".into(),
                root: Arc::new(TimelineDef { movie: id, id: 0, frames: frame(vec![FrameTag::Place(Arc::new(named))]) }),
                chars,
                exports: HashMap::new(),
                imports: HashMap::new(),
                scaling_grids: HashMap::new(),
            });
            let mut player = Player::new();
            player.load_level(&lib, m, 0);
            player.hud_extra = extra;
            let list = Renderer::new().build(&lib, &player, (1280, 720), ScaleMode::NoBorder);
            list.commands
                .iter()
                .filter_map(|c| match c {
                    Command::Draw(d) => Some(
                        d.mesh
                            .vertices
                            .iter()
                            .map(|v| v[0])
                            .fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x))),
                    ),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // (the Enhanced Menus mod off, as in the tests: the side dimmer drawn as the game has it (with the mod on,
        // `hidden_side_dimmer` leaves it out); the switch is global, so it isn't set here)
        assert_eq!(build(0, 0.0).len(), 1, "16:9: the shape alone");
        let wide = build(0, 100.0);
        assert_eq!(wide.len(), 2, "wider: the shape and its left end colour");
        assert_eq!(wide[1], (-2000.0, 0.0), "from the window's edge (100 px beside the stage) to the shape");
        assert_eq!(
            build(-50 * 20, 100.0)[1],
            (-1000.0, 0.0),
            "slid 50 px out: from the window's edge to its left side"
        );
        assert_eq!(build(-300 * 20, 100.0).len(), 1, "slid past the window's edge: it covers the extra width itself");
        assert_eq!(build(-500 * 20, 100.0).len(), 1, "wholly beside the stage: unchanged");
    }
}

/// The test peak's path (the Hidden Maps mod): its drop screen's markers, top to bottom, then on down the mountain, in
/// the drop screen's places; set by the menus each frame, `None` off that screen.
static TEST_PEAK_PATH: std::sync::Mutex<Option<Vec<(f32, f32)>>> = std::sync::Mutex::new(None);
/// The frames built (the test peak's path is drawn once in each).
static RENDER_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// The frame the path was last drawn in (once a frame).
static TEST_PEAK_PATH_DRAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// The test peak's markers as the screen draws them: each one's place in the drop screen's places, where it's drawn on
/// the stage, its clip, and whether it's the chosen one (drawn bigger, with its pin).
#[allow(clippy::type_complexity)]
static TEST_PEAK_MARKERS: std::sync::Mutex<Vec<((f32, f32), (f32, f32), InstanceId, bool)>> =
    std::sync::Mutex::new(Vec::new());

#[allow(clippy::type_complexity)]
pub fn set_test_peak_markers(markers: Vec<((f32, f32), (f32, f32), InstanceId, bool)>) {
    if let Ok(mut m) = TEST_PEAK_MARKERS.lock() {
        *m = markers;
    }
}

pub fn set_test_peak_path(path: Option<Vec<(f32, f32)>>) {
    if let Ok(mut p) = TEST_PEAK_PATH.lock() {
        *p = path;
    }
}

/// A port mod (Hidden Maps): the test peak's drop screen's path, a swerving glowing line through its markers on down the
/// mountain to where the snow ends, pulsing as the game's peaks' drop lines do. It's drawn once a frame, as the first of
/// the markers is (under them all).
fn test_peak_path(player: &Player, id: InstanceId, inst: &Instance, inh: &Inherited, out: &mut Vec<Command>) {
    let Ok(guard) = TEST_PEAK_PATH.lock() else { return };
    let Some(points) = guard.as_ref() else { return };
    let Ok(markers) = TEST_PEAK_MARKERS.lock() else { return };
    if !markers.iter().any(|&(_, _, m, _)| m == id) {
        return;
    }
    let frame = RENDER_FRAME.load(std::sync::atomic::Ordering::Relaxed);
    if TEST_PEAK_PATH_DRAWN.swap(frame, std::sync::atomic::Ordering::Relaxed) == frame {
        return;
    }
    // (the screen puts its markers in a space of its own, scaled and moved from the drop screen's places: that's worked
    // out from the markers beside this one (each axis a scale and a shift, fitted), so the line, made in the drop
    // screen's places, is drawn through them)
    let pairs: Vec<((f32, f32), (f32, f32))> =
        markers.iter().filter(|m| !m.3 || markers.len() < 3).map(|&(p, at, _, _)| (p, at)).collect();
    #[allow(clippy::type_complexity)]
    let fit = |f: fn(&((f32, f32), (f32, f32))) -> (f32, f32)| {
        let n = pairs.len().max(1) as f32;
        let (sx, sy) = pairs.iter().map(f).fold((0.0, 0.0), |a, (x, y)| (a.0 + x, a.1 + y));
        let (mx, my) = (sx / n, sy / n);
        let (sxy, sxx) =
            pairs.iter().map(f).fold((0.0, 0.0), |a, (x, y)| (a.0 + (x - mx) * (y - my), a.1 + (x - mx).powi(2)));
        if pairs.len() < 2 || sxx < 1e-3 {
            return (1.0, my - mx);
        }
        let a = sxy / sxx;
        (a, my - a * mx)
    };
    let (ax, bx) = fit(|&((x, _), (u, _))| (x, u));
    let (ay, by) = fit(|&((_, y), (_, v))| (y, v));
    // (the line's shape is made in a space of its own, stretched from the stage's (wider than tall), the one its look
    // was settled in; its swerves, widths and lengths are in that space's units)
    const LOOK: (f32, f32) = (2.086, 1.417);
    let points: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x * LOOK.0, y * LOOK.1)).collect();
    // (a Catmull-Rom curve through the points, a dozen steps a span: it swerves through each)
    let mut line: Vec<(f32, f32)> = Vec::new();
    let n = points.len();
    for i in 0..n - 1 {
        let p0 = points[i.saturating_sub(1)];
        let (p1, p2) = (points[i], points[i + 1]);
        let p3 = points[(i + 2).min(n - 1)];
        for s in 0..12 {
            let t = s as f32 / 12.0;
            let (t2, t3) = (t * t, t * t * t);
            let c = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * (2.0 * b
                    + (c - a) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            line.push((c(p0.0, p1.0, p2.0, p3.0), c(p0.1, p1.1, p2.1, p3.1)));
        }
    }
    line.push(points[n - 1]);
    // (the game's drop lines swerve: here, walked a stage pixel at a time, the curve bows out to one side between each
    // pair of points and to the other side on the next (a half wave a span, so it flows smoothly through each marker),
    // by more on some spans than others; the same each frame)
    let mut walked: Vec<(f32, f32)> = vec![line[0]];
    let mut along = vec![0.0f32];
    // (how far along each of the path's points is: the line's points start a span of 12 at each)
    let mut marks = vec![0.0f32];
    for (j, w) in line.windows(2).enumerate() {
        if j % 12 == 0 && j > 0 {
            marks.push(along.last().copied().unwrap_or(0.0));
        }
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        let l = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        let steps = (l / 1.0).ceil().max(1.0) as usize;
        for k in 1..=steps {
            let f = k as f32 / steps as f32;
            walked.push((x0 + (x1 - x0) * f, y0 + (y1 - y0) * f));
            along.push(along.last().copied().unwrap_or(0.0) + l / steps as f32);
        }
    }
    marks.push(along.last().copied().unwrap_or(0.0));
    let bow = |s: f32| {
        let k = marks.iter().rposition(|&m| m <= s).unwrap_or(0).min(marks.len().saturating_sub(2));
        let (m0, m1) = (marks[k], marks.get(k + 1).copied().unwrap_or(marks[k] + 1.0));
        let u = ((s - m0) / (m1 - m0).max(1e-3)).clamp(0.0, 1.0);
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        let size = 4.0 * (1.0 + 0.4 * (k as f32 * 1.7 + 0.5).sin());
        side * size * (std::f32::consts::PI * u).sin()
    };
    // (and on top, the game's lines' irregular jogs: a few waves of unlike lengths, so it never repeats; easing off right
    // at each marker, so the line still goes through it)
    let jog = |s: f32| 5.0 * ((s * 0.085 + 0.3).sin() + 0.65 * (s * 0.14 + 2.1).sin() + 0.35 * (s * 0.23 + 1.0).sin());
    let markers_end = marks.len().saturating_sub(4);
    // (smoothed a little, so no turn is a corner)
    let mut shaped: Vec<(f32, f32)> = Vec::with_capacity(walked.len());
    for i in 0..walked.len() {
        let (a, b) = (walked[i.saturating_sub(3)], walked[(i + 3).min(walked.len() - 1)]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let near =
            marks[..=markers_end.min(marks.len() - 1)].iter().map(|m| (along[i] - m).abs()).fold(f32::MAX, f32::min);
        let k = (near / 7.0).min(1.0);
        let k = k * k * (3.0 - 2.0 * k);
        let w = (-2..=2).map(|d| bow(along[i] + d as f32) + k * jog(along[i] + d as f32)).sum::<f32>() / 5.0;
        shaped.push((walked[i].0 - dy / l * w, walked[i].1 + dx / l * w));
    }
    // (the fit gives stage places; drawn here in this clip's parent's space)
    let into = inst.parent.map_or(Some(Mat2d::IDENTITY), |p| player.world_matrix(p).inverse());
    let Some(into) = into else { return };
    let screen = |x: f32, y: f32| {
        let (x, y) = (x / LOOK.0, y / LOOK.1);
        let (u, v) = into.apply((ax * x + bx) * 20.0, (ay * y + by) * 20.0);
        inh.xf.apply(u, v)
    };
    let world: Vec<(f32, f32)> = shaped.iter().map(|&(x, y)| screen(x, y)).collect();
    // (a brush stroke: its width swells and thins along the way, and it narrows to a point at the bottom (and a little
    // at the top, where the brush goes down))
    let total = along.last().copied().unwrap_or(1.0).max(1.0);
    let width: Vec<f32> = along
        .iter()
        .map(|&s| {
            let swell = 1.0 + 0.35 * (s * 0.031 + 1.3).sin() + 0.15 * (s * 0.093 + 0.2).sin();
            let end = ((total - s) / 70.0).clamp(0.0, 1.0);
            let start = (s / 14.0).clamp(0.0, 1.0);
            let ease = |x: f32| x * x * (3.0 - 2.0 * x);
            swell * (0.08 + 0.92 * ease(end)) * (0.55 + 0.45 * ease(start))
        })
        .collect();
    let scale = {
        let (a, b) = (screen(0.0, 0.0), screen(1.0, 1.0));
        (((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)) * 0.5).sqrt().max(1e-3)
    };
    // (the seconds cut to the last thousand before they're made an f32: the whole count since 1970 is too big for one to
    // hold its fractions, so it would stand still for minutes at a time)
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| (d.as_secs() % 1000) as f32 + d.subsec_nanos() as f32 * 1e-9);
    // (and, as the game's do, it pulses: it swells to white and eases back to its colour)
    // (timed off Mount Robson's: every 1.35 s it swells for about half a second, eases back over another half, then
    // rests in its colour for the rest)
    let p = (t % 1.35) / 0.97;
    let pulse = if p < 1.0 { (std::f32::consts::PI * p).sin().powi(2) } else { 0.0 };
    // (one strip down the line, its sides `core` (times the brush's width there) and `extra` (the glow, the same all
    // along but where the brush is thinnest) out either side: no part of it laid over another, so a faint stroke is
    // evenly faint. On the inside of a bend a side goes no further out than the bend's radius, so a wide strip never
    // folds back over itself at a tight turn)
    let stroke = |core: f32, extra: f32| {
        let mut mesh = Mesh::default();
        let last = world.len().saturating_sub(1);
        let unit = |v: (f32, f32)| {
            let l = (v.0 * v.0 + v.1 * v.1).sqrt().max(1e-6);
            (v.0 / l, v.1 / l, l)
        };
        for (i, &(x, y)) in world.iter().enumerate() {
            let (a, b) = (world[i.saturating_sub(2)], world[(i + 2).min(last)]);
            let (tx, ty, _) = unit((b.0 - a.0, b.1 - a.1));
            let (nx, ny) = (-ty, tx);
            let h = core * width[i] + extra * (0.4 + width[i]).min(1.0);
            let (p, q) = (world[i.saturating_sub(4)], world[(i + 4).min(last)]);
            let (ax, ay, la) = unit((x - p.0, y - p.1));
            let (bx, by, lb) = unit((q.0 - x, q.1 - y));
            let turn = (ax * by - ay * bx).atan2(ax * bx + ay * by);
            let radius = if turn.abs() > 1e-4 { 0.5 * (la + lb) / turn.abs() } else { f32::MAX };
            let inner = (0.9 * radius).max(0.5);
            let (left, right) = if turn > 0.0 { (h.min(inner), h) } else { (h, h.min(inner)) };
            mesh.vertices.extend([[x + nx * left, y + ny * left], [x - nx * right, y - ny * right]]);
            if i > 0 {
                let v = 2 * i as u32;
                mesh.indices.extend([v - 2, v - 1, v + 1, v - 2, v + 1, v]);
            }
        }
        Arc::new(mesh)
    };
    // (the colours of the game's lines, read off a recording: Race It blue, Trick It yellow; each a glow, a body and a
    // pale core)
    let race = ssx_assets::content::data::dev_peak::race_mode();
    // (Mount Robson's line, read off screenshots at 3440 x 1440: a neon tube. A solid pale core (cyan-white for Race
    // It), as wide as the brush is there, its edge sharp; around it a glow in its colour, strongest at the core's edge
    // and gone about 7 px out. As it pulses the core goes white and the glow paler (cyan), stronger and wider)
    let (core_lo, glow_lo, core_hi, glow_hi) = if race {
        ([0.82, 0.98, 1.0], [0.3, 0.5, 0.95], [1.0, 1.0, 1.0], [0.6, 0.9, 0.95])
    } else {
        ([1.0, 0.97, 0.75], [1.0, 0.62, 0.15], [1.0, 1.0, 1.0], [1.0, 0.88, 0.55])
    };
    let lerp = |a: [f32; 3], b: [f32; 3], k: f32| {
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
    };
    let (core, glow) = (lerp(core_lo, core_hi, pulse), lerp(glow_lo, glow_hi, pulse));
    // (the core's half width, in this space's units (about 1.2 px each at 1440 high), times the brush's width)
    let core_half = 2.6;
    // (the glow: nested strips from its outer edge in, each faint enough that together its strength a distance `g`
    // past the core's edge is a bell, exp(-(g/σ)²/2); fitted to the screenshot's within a few shades)
    const LAYERS: usize = 14;
    let sigma = 4.0 + 1.5 * pulse;
    let reach = 3.0 * sigma;
    let strength = |g: f32| (-(g / sigma).powi(2) * 0.5).exp();
    let mut below = 0.0f32;
    for k in 0..LAYERS {
        let g = reach * (1.0 - k as f32 / LAYERS as f32);
        let mid = reach * (1.0 - (k as f32 + 0.5) / LAYERS as f32);
        let want = strength(mid);
        let a = (1.0 - (1.0 - want) / (1.0 - below).max(1e-4)).clamp(0.0, 1.0);
        below = want.max(below);
        // (paler near the core)
        let near = 1.0 - mid / reach;
        let c = lerp(glow, core, 0.9 * near * near);
        out.push(Command::Draw(DrawItem {
            mesh: stroke(core_half * scale, g * scale),
            paint: Paint::Solid([c[0], c[1], c[2], a]),
            transform: Mat2d::IDENTITY,
            cxform: inh.cx,
            blend: BlendMode::Normal,
        }));
    }
    // (the core, solid and sharp-edged)
    out.push(Command::Draw(DrawItem {
        mesh: stroke(core_half * scale, 0.0),
        paint: Paint::Solid([core[0], core[1], core[2], 1.0]),
        transform: Mat2d::IDENTITY,
        cxform: inh.cx,
        blend: BlendMode::Normal,
    }));
}

/// A highlight's part round its frame (its glow) moved so it reaches as far past the frame each side (its picture's
/// glow reaches further on the right than the left): the move (window pixels).
fn even_overhang(frame: RectF, part: RectF) -> (f32, f32) {
    if part.width() <= frame.width() + 0.5 && part.height() <= frame.height() + 0.5 {
        return (0.0, 0.0);
    }
    let (left, right) = (frame.x0 - part.x0, part.x1 - frame.x1);
    let (top, bottom) = (frame.y0 - part.y0, part.y1 - frame.y1);
    (left - (left + right) * 0.5, top - (top + bottom) * 0.5)
}

/// Start Run's box (`mcAdvance.mcBackerContainer.mcBacker`, drawn in nine pieces).
fn start_run_box(player: &Player, inst: &Instance) -> bool {
    let parent = |i: &Instance| i.parent.and_then(|p| player.get(p));
    inst.name == "mcBacker"
        && inst.scale9.is_some()
        && parent(inst)
            .filter(|c| c.name == "mcBackerContainer")
            .and_then(parent)
            .is_some_and(|a| a.name == "mcAdvance")
}

/// Start Run's highlight on the gear steps: the selection highlight (`mcHighlight` among the options) and Start Run's
/// own backing and title glow.
fn start_run_lit_part(player: &Player, inst: &Instance) -> bool {
    let parent = inst.parent.and_then(|p| player.get(p));
    match inst.name.as_str() {
        "mcHighlight" => {
            HIGHLIGHT_ON_START.load(std::sync::atomic::Ordering::Relaxed)
                && parent.is_some_and(|p| {
                    p.name == "mcSlots"
                        && p.parent.and_then(|g| player.get(g)).is_some_and(|g| g.name == "mcEquipmentRoot")
                })
        }
        "mcBackerContainer" | "mcGlow" | "mcTitle" => parent.is_some_and(|p| p.name == "mcAdvance"),
        _ => false,
    }
}

/// Start Run (or its box or title) while the gear steps are up and it isn't highlighted.
fn start_run_faded_part(player: &Player, inst: &Instance) -> bool {
    if !GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed)
        || START_RUN_LIT.load(std::sync::atomic::Ordering::Relaxed)
    {
        return false;
    }
    let parent = inst.parent.and_then(|p| player.get(p));
    match inst.name.as_str() {
        "mcAdvance" => parent.is_some_and(|p| p.name == "mcSlots"),
        "mcBackerContainer" | "mcBacker" | "mcTitle" => parent.is_some_and(|p| p.name == "mcAdvance"),
        _ => false,
    }
}

/// A colour as red: its brightest channel (a little brighter) as its red, its dimmest as its green and blue, so a
/// light blue comes out a light red and a dark one a dark red (greys and white stay).
fn red_of(c: [f32; 4]) -> [f32; 4] {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if hi - lo < 0.03 {
        return c;
    }
    [(hi * 1.15 + 0.05).min(1.0), lo * 0.85, lo * 0.85, c[3]]
}

/// Text's colour as red, as washed out as it was (a pale blue comes out a pale red).
fn text_red_of(c: [f32; 4]) -> [f32; 4] {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    if hi - lo < 0.03 {
        return c;
    }
    [hi, lo, lo, c[3]]
}

/// A drawing turned red: its colours (with its colour transform, which is then left plain) as red.
fn reddened(d: &mut DrawItem, text: bool) {
    let cx = d.cxform;
    let red = if text { text_red_of } else { red_of };
    match &mut d.paint {
        Paint::Solid(c) => {
            *c = red(cx.apply(*c));
            d.cxform = Cxform::IDENTITY;
        }
        Paint::Gradient(g) => {
            let mut n = (**g).clone();
            for s in &mut n.stops {
                s.1 = red(cx.apply(s.1));
            }
            *g = Arc::new(n);
            d.cxform = Cxform::IDENTITY;
        }
        Paint::Glyph { color, .. } => {
            *color = text_red_of(cx.apply(*color));
            d.cxform = Cxform::IDENTITY;
        }
        Paint::Bitmap { .. } => {
            let (m, a) = (cx.mult, cx.add);
            let (hi, lo) = (m[0].max(m[1]).max(m[2]), m[0].min(m[1]).min(m[2]));
            if hi - lo < 0.1 {
                // (a picture in its own colours (the boxes' teal): its green and blue mostly taken out, red added)
                d.cxform.mult = [m[0] * 1.6, m[1] * 0.25, m[2] * 0.25, m[3]];
                d.cxform.add = [a[0] + 0.2, a[1] * 0.25, a[2] * 0.25, a[3]];
            } else {
                // (a picture coloured by its colour transform: the colour turned red)
                d.cxform.mult = [hi * 1.15, lo * 0.85, lo * 0.85, m[3]];
                d.cxform.add = red_of(a);
            }
        }
    }
}

/// Whether the loading screen is up (set by the menus each frame).
pub static LOADING_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Port mod: the menus' side dimmer (dimmer.gfx: `mcDimmer`'s dark sheet down the left of the stage, under the World
// Tour and Explore panels, character 2) is not drawn: on a wide screen it shows as a strip of another shade down the
// left (v0.4.0 draws it on out to the window's edge). The full-screen dimmer beside it (character 4) is kept.
fn hidden_side_dimmer(lib: &Library, player: &Player, inst: &Instance) -> bool {
    // (not on the loading screen: there the sheet, drawn on out to the window's edges, is the black beside the picture)
    // (only with the Enhanced Menus mod on: else drawn as the game has it)
    ssx_core::rider_showcase::enabled()
        && !LOADING_SCREEN.load(std::sync::atomic::Ordering::Relaxed)
        && inst.character.as_ref().is_some_and(|c| c.id == 2)
        && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcDimmer")
        && lib.movie(inst.movie).path.to_ascii_lowercase().rsplit(['/', '\\']).next() == Some("dimmer.gfx")
}

// Port mod: the front-end dock's three empty tab boxes (left of the menu options) are not drawn.
fn hidden_dock_tab(player: &Player, inst: &Instance) -> bool {
    // (only with the Enhanced Menus mod on)
    ssx_core::rider_showcase::enabled()
        && matches!(inst.name.as_str(), "mcTabTop" | "mcTabMiddle" | "mcTabBottom")
        && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcDockFE")
}

// Port mod: the standard popup's band (`mcPanel`, as wide as the screen) and its title glow
// (`mcTitleVapor`) are drawn narrower, so prompts such as quitting sit in a centred box.
// Popups showing a loaded picture keep the full band.
const POPUP_BOX: f32 = 0.36;

fn narrow_popup(player: &Player, inst: &Instance) -> Option<Mat2d> {
    // (only with the Enhanced Menus mod on: else the band as wide as the game has it)
    if !ssx_core::rider_showcase::enabled() {
        return None;
    }
    let parent = player.get(inst.parent?)?;
    let (popup, about) = match inst.name.as_str() {
        "mcPanel" if parent.name == "mcPanelContainer" => (inst.parent.and_then(|p| player.get(p)?.parent)?, 0.0),
        "mcTitleVapor" if parent.name == "mcPopup" => (inst.parent?, 640.0 * 20.0),
        _ => return None,
    };
    let popup_inst = player.get(popup)?;
    if popup_inst.name != "mcPopup" || popup_shows_picture(player, popup) {
        return None;
    }
    // The band is widened so its solid middle keeps the box's width, its fading ends outside it (`BAND_FADE`).
    let k = if inst.name == "mcPanel" { POPUP_BOX / (1.0 - 2.0 * BAND_FADE) } else { POPUP_BOX };
    let m = inst.matrix;
    Some(Mat2d { a: m.a * k, c: m.c * k, tx: about + (m.tx - about) * k, ..m })
}

// Port mod: the narrowed band's ends fade out to nothing instead of stopping in a hard edge (its gradient runs left to
// right across it, opaque at both ends: drawn screen-wide in the game, its ends were off the screen). Each fading end
// is BAND_FADE of the band's width, added outside the box so the fade stays clear of the text.
const BAND_FADE: f32 = 0.2;

fn in_narrow_popup_band(player: &Player, inst: &Instance) -> bool {
    let Some(panel) = inst.parent.and_then(|p| player.get(p)) else { return false };
    panel.name == "mcPanel" && narrow_popup(player, panel).is_some()
}

fn faded_band(mesh: &ShapeMesh) -> ShapeMesh {
    let layers = mesh
        .layers
        .iter()
        .map(|l| match &l.paint {
            Paint::Gradient(g) if g.kind == shape::GradientKind::Linear => {
                shape::ShapeLayer { paint: Paint::Gradient(Arc::new(fade_ends(g))), mesh: l.mesh.clone() }
            }
            _ => l.clone(),
        })
        .collect();
    ShapeMesh { layers }
}

/// The gradient with its alpha eased to nothing over its first and last `BAND_FADE`.
fn fade_ends(g: &shape::GradientPaint) -> shape::GradientPaint {
    // Smootherstep: flat at both ends, so neither the band's edge nor the fade's start shows as a line.
    let envelope = |t: f32| {
        let e = (t.min(1.0 - t) / BAND_FADE).clamp(0.0, 1.0);
        e * e * e * (e * (e * 6.0 - 15.0) + 10.0)
    };
    const STEPS: usize = 24;
    let mut at: Vec<f32> = (0..=STEPS).map(|i| i as f32 / STEPS as f32 * BAND_FADE).collect();
    at.extend((0..=STEPS).map(|i| 1.0 - BAND_FADE + i as f32 / STEPS as f32 * BAND_FADE));
    at.extend(g.stops.iter().map(|s| s.0));
    at.sort_by(f32::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let flat = shape::GradientPaint { spread: 0, ..g.clone() };
    let stops = at
        .into_iter()
        .map(|t| {
            let mut c = flat.sample(t);
            c[3] *= envelope(t);
            (t, c)
        })
        .collect();
    shape::GradientPaint { stops, spread: 0, ..g.clone() }
}

fn popup_shows_picture(player: &Player, popup: InstanceId) -> bool {
    let Some(image) = player.child_by_name(popup, "mcPopupImage", true) else { return false };
    let mut stack = vec![image];
    while let Some(id) = stack.pop() {
        let Some(i) = player.get(id) else { continue };
        if !i.visible {
            continue;
        }
        match &i.kind {
            InstanceKind::Bitmap => return true,
            InstanceKind::Sprite(s) => stack.extend(s.children.values().copied()),
            _ => {}
        }
    }
    false
}

// Port mod (the menus' 3-D rider showcase): the highlighted rider's card in the list (a portrait holder showing its
// pictures, `mac_top5.dds` for `mac`, not one of the faded copies at the row's ends) has its portrait's place on the
// screen noted (the 3-D rider stands there), and its portrait isn't drawn while the rider shows.
// The 3-D rider showcase: the highlighted card grows sideways so the model (and the board it shows) has the card to
// itself, its level number at the model's top left (as the gear steps' rider view has it), its XP bar and bottom in
// line with the other cards', and the cards either side moved apart.
// `GROW` names the card (its inner `mcCell`) and how far, in the card's own units and in window pixels; `PREV` keeps
// last frame's (the cards to its left draw before it), and the panel under the cards moves down with it.
#[derive(Clone, Copy)]
struct Grow {
    cell: InstanceId,
    by: f32,
    wide: f32,
    /// The portrait's width (the card's own units); every part widens to the right of the card's left edge
    /// (`pivot`, and in window pixels `pivot_px`), by one ratio, so the card's left side stays put.
    width: f32,
    pivot: f32,
    by_px: f32,
    wide_px: f32,
    pivot_px: f32,
    /// The card's parts as the menu has them (the card's own units): its backing's left, right and top, the inner
    /// square's bottom, the XP bar's top and bottom.
    backer: [f32; 3],
    inner_bottom: f32,
    bar: [f32; 2],
    /// The inner square's left and right (as the menu has them).
    inner_x: [f32; 2],
    /// The inner square's top (as the menu has it).
    inner_top: f32,
}
static GROW: std::sync::Mutex<Option<Grow>> = std::sync::Mutex::new(None);
static PREV: std::sync::Mutex<Option<Grow>> = std::sync::Mutex::new(None);
/// The drop selector's event tab's title (the drop and event names): lowered this much of its own height, to sit
/// in the middle of its tab (it sat at the tab's top).
const EVENT_TITLE_DROP: f32 = 0.36;

// The grown card's window rectangle (its highlight frame), this frame and last: the bio drawn before the cards
// goes under it.
static CARD_NOW: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);
static CARD_PREV: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);

const CARD_GLOW: [f32; 3] = [0.13, 0.95, 0.62];

/// The rider select's look: a package's (`screen.setLook`), or the built-in.
fn look() -> ssx_core::screen_look::RiderSelect {
    ssx_core::screen_look::rider_select()
}
/// The highlighted card's inner line's brightness last drawn, as a fraction of its brightest lately (and that).
static INNER_PULSE: std::sync::Mutex<(f32, f32)> = std::sync::Mutex::new((1.0, 0.0));

/// The grown card (`inh`: its cell's): its rectangle (in the cell's units: the backing's widened left to right, its
/// top down to a little below the XP bar), filled solid, edged with a bright line with a glow inside and out (sizes
/// in window pixels). Also where the rider's bio goes under it.
/// How much wider the grown card is than the others (the card seen, the card's own units): the cards after it move
/// over by this, so the gap after it is the others'.
/// How far the grown card's inner square (and the model in it) moves over to sit centred on the card (the card's
/// own units).
fn inner_shift(g: Grow) -> f32 {
    let k = (g.width + g.wide) / g.width.max(1e-3);
    let seen_right = g.backer[1] - (g.backer[1] - g.backer[0]) * look().margin;
    let right = g.pivot + (seen_right - g.pivot) * k;
    let [ix0, ix1] = g.inner_x.map(|x| g.pivot + (x - g.pivot) * k);
    (g.pivot + right) / 2.0 - (ix0 + ix1) / 2.0
}

fn grown_extra(g: Grow) -> f32 {
    let k = (g.width + g.wide) / g.width.max(1e-3);
    let seen = (g.backer[1] - g.backer[0]) * (1.0 - 2.0 * look().margin);
    seen * (k - 1.0)
}

fn grown_card(inh: &Inherited, out: &mut Vec<Command>) {
    let Some(g) = GROW.lock().ok().and_then(|g| *g) else { return };
    let k = (g.width + g.wide) / g.width.max(1e-3);
    let seen_right = g.backer[1] - (g.backer[1] - g.backer[0]) * look().margin;
    let right = g.pivot + (seen_right - g.pivot) * k;
    let bar_bottom = g.bar[1] + g.by;
    // (just below the XP bar, where the other cards are cut, and its edge's line's width more: the bar clear of it)
    let px = if g.wide_px > 1e-3 { g.wide / g.wide_px } else { 0.0 };
    let gap = (g.bar[1] - g.bar[0]).max(1.0) * 0.15 + 2.0 * px;
    let (ax, ay) = inh.xf.apply(g.pivot, g.backer[2]);
    let (bx, by) = inh.xf.apply(right, bar_bottom + gap);
    let r = RectF { x0: ax.min(bx), y0: ay.min(by), x1: ax.max(bx), y1: ay.max(by) };
    if let Ok(mut now) = CARD_NOW.lock() {
        *now = Some(r);
    }
    // (on whole pixels, so its edges are crisp)
    let r = RectF { x0: r.x0.round(), y0: r.y0.round(), x1: r.x1.round(), y1: r.y1.round() };
    let alpha = inh.cx.mult[3].clamp(0.0, 1.0);
    // (the rider's view inside its inner frame: the card not filled there, so the view's see-through backing shows the
    // screen behind, as the gear steps' view does)
    let hole = (ssx_core::rider_showcase::enabled() && !ssx_core::rider_showcase::highlight_portrait().is_empty())
        .then(|| INNER_LAST.lock().ok().and_then(|f| *f))
        .flatten()
        .map(|([i0, j0, i1, j1], _)| [(i0 + 3.0).round(), (j0 + 3.0).round(), (i1 - 3.0).round(), (j1 - 3.0).round()])
        .filter(|[a, b, c, d]| c - a > 4.0 && d - b > 4.0 && *a >= r.x0 && *c <= r.x1 && *b >= r.y0 && *d <= r.y1);
    let quads = |q: [f32; 4]| -> Vec<[f32; 4]> { cut_out(q, hole) };
    // A ring one pixel wide, `d` pixels outside the card's edge (inside it when negative): its four sides meeting
    // without overlapping.
    let ring = |out: &mut Vec<Command>, d: f32, colour: [f32; 3], a: f32| {
        let (x0, y0, x1, y1) = (r.x0 - d - 1.0, r.y0 - d - 1.0, r.x1 + d + 1.0, r.y1 + d + 1.0);
        if x1 - x0 < 2.0 || y1 - y0 < 2.0 {
            return;
        }
        let mut mesh = Mesh::default();
        for [qx0, qy0, qx1, qy1] in [
            [x0, y0, x1, y0 + 1.0],
            [x0, y1 - 1.0, x1, y1],
            [x0, y0 + 1.0, x0 + 1.0, y1 - 1.0],
            [x1 - 1.0, y0 + 1.0, x1, y1 - 1.0],
        ]
        .into_iter()
        .flat_map(quads)
        {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend([[qx0, qy0], [qx1, qy0], [qx1, qy1], [qx0, qy1]]);
            mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid([colour[0], colour[1], colour[2], a]),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        }));
    };
    // The glow pulses (inside and out) with the card's inner line, as the menu pulses that (its brightness last
    // frame: the line's drawn after this).
    let pulse = INNER_PULSE.lock().map_or(1.0, |p| p.0);
    // the glow outside the edge: fading out smoothly
    let scale = ((r.y1 - r.y0).abs() / 760.0).max(0.5);
    // (spreading wider and a little brighter under the mouse; square at the corners, as the edge is)
    let hover = card_hover();
    let reach = look().glow_reach * scale * (1.0 + look().glow_hover_reach * hover);
    let layers = 24;
    for i in (0..layers).rev() {
        let (d0, d1) = (reach * i as f32 / layers as f32, reach * (i + 1) as f32 / layers as f32);
        let t = 1.0 - (i as f32 + 0.5) / layers as f32;
        let a = (look().glow_strength + look().glow_hover_strength * hover) * t * t * alpha * pulse;
        soft_ring(out, [r.x0, r.y0, r.x1, r.y1], d0, d1, [look().glow[0], look().glow[1], look().glow[2], a]);
    }
    // the card: solid
    {
        let mut mesh = Mesh::default();
        for [qx0, qy0, qx1, qy1] in quads([r.x0, r.y0, r.x1, r.y1]) {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend([[qx0, qy0], [qx1, qy0], [qx1, qy1], [qx0, qy1]]);
            mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid([look().fill[0], look().fill[1], look().fill[2], 1.0]),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        }));
    }
    // the glow inside the edge: brightening smoothly towards it
    let inner = (look().inner_glow_reach * scale).round().max(4.0) as i32;
    for i in (0..inner).rev() {
        let t = 1.0 - (i as f32 + 0.5) / inner as f32;
        let k = look().inner_glow_strength * t * t * pulse;
        let mix: [f32; 3] = std::array::from_fn(|c| look().fill[c] + (look().glow[c] - look().fill[c]) * k);
        ring(out, -(i as f32) - 2.0, mix, 1.0);
    }
    // the edge's line: bright, softened either side
    let line = (look().edge_width * scale).round().max(2.0) as i32;
    for i in 0..line {
        ring(out, -(i as f32) - 1.0, look().edge, alpha);
    }
    ring(out, -(line as f32) - 1.0, look().edge, 0.45 * alpha);
    ring(out, 0.0, look().edge, 0.6 * alpha);
    scroll_arrows(r, alpha, scale, out);
}

/// A rectangle less `hole` (where they overlap): the parts of it left, as up to four rectangles.
fn cut_out(q: [f32; 4], hole: Option<[f32; 4]>) -> Vec<[f32; 4]> {
    let [x0, y0, x1, y1] = q;
    let Some([h0, k0, h1, k1]) = hole.filter(|h| h[0] < x1 && h[2] > x0 && h[1] < y1 && h[3] > y0) else {
        return vec![q];
    };
    let (h0, k0, h1, k1) = (h0.max(x0), k0.max(y0), h1.min(x1), k1.min(y1));
    [[x0, y0, x1, k0], [x0, k1, x1, y1], [x0, k0, h0, k1], [h1, k0, x1, k1]]
        .into_iter()
        .filter(|[a, b, c, d]| c - a > 1e-3 && d - b > 1e-3)
        .collect()
}

/// The scroll arrows' width and height, and the room kept clear either side of one (window pixels), for a highlighted
/// card this tall.
fn arrow_size(card_h: f32) -> (f32, f32, f32) {
    let scale = (card_h / 760.0).max(0.5);
    let h = card_h * look().arrow_height;
    let w = h * 0.62;
    let m = (14.0 * scale).round().max(5.0);
    (w, h, m)
}

/// The rider list's last scroll: which way (-1 left, 1 right) and when (the arrow that way glows, fading).
static LIST_SCROLL: std::sync::Mutex<Option<(i8, std::time::Instant)>> = std::sync::Mutex::new(None);

/// The arrows either side of the highlighted card's bottom (`r`, its window rectangle), just outside its edges, under
/// the cards beside it: the one the list last scrolled towards glowing, fading back.
fn scroll_arrows(r: RectF, alpha: f32, scale: f32, out: &mut Vec<Command>) {
    if alpha <= 0.001 {
        return;
    }
    let glow = LIST_SCROLL.lock().ok().and_then(|s| *s).map(|(dir, at)| {
        // (lit at once, fading out gently: eased out)
        let t = (at.elapsed().as_secs_f32() / look().arrow_glow_secs).clamp(0.0, 1.0);
        (dir, (1.0 - t).powi(3))
    });
    let _ = scale;
    let (w, h, m) = arrow_size((r.y1 - r.y0).abs());
    // (level with the middle of the cards either side)
    let mid = f32::from_bits(ARROW_MID_Y.load(std::sync::atomic::Ordering::Relaxed));
    let cy = if mid > r.y0 && mid < r.y1 { mid } else { (r.y0 + r.y1) * 0.5 };
    // (in the middle of the room between the card's edge and the cards beside it)
    let card_gap = f32::from_bits(ARROW_CARD_GAP.load(std::sync::atomic::Ordering::Relaxed));
    let gap = m + w * 0.5 + if card_gap.is_finite() { card_gap.min(4.0 * m) * 0.5 } else { 0.0 };
    let tri = |out: &mut Vec<Command>, dir: f32, cx: f32, grow: f32, colour: [f32; 3], a: f32| {
        let (hw, hh) = (w * 0.5 * grow, h * 0.5 * grow);
        let mut mesh = Mesh::default();
        // (the tip pointing out, away from the card)
        mesh.vertices.extend([[cx + dir * hw, cy], [cx - dir * hw, cy - hh], [cx - dir * hw, cy + hh]]);
        mesh.indices.extend([0, 1, 2]);
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid([colour[0], colour[1], colour[2], a.clamp(0.0, 1.0)]),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        }));
    };
    for (dir, cx) in [(-1.0f32, r.x0 - gap), (1.0, r.x1 + gap)] {
        // (the list moving one way, the arrow on the other side lights: the side the cards come in from)
        let lit = glow.filter(|g| f32::from(g.0) == -dir).map_or(0.0, |g| g.1);
        // (nudged out a little the way the list moves, easing back)
        let cx = cx + dir * w * 0.3 * lit;
        // (its glow: the arrow's own shape blurred, a soft light hugging its edges and fading out close round it,
        // clear of the card beside it)
        if lit > 0.001 {
            let grow = 1.0 + 0.12 * lit;
            let (hw, hh) = (w * 0.5 * grow, h * 0.5 * grow);
            let corners = [[cx + dir * hw, cy], [cx - dir * hw, cy - hh], [cx - dir * hw, cy + hh]];
            soft_polygon(out, &corners, h * 0.42, look().glow, 0.85 * lit * alpha);
        }
        let k = look().arrow_rest + (1.0 - look().arrow_rest) * lit;
        let colour: [f32; 3] =
            std::array::from_fn(|c| look().plain_edge[c] + (look().edge[c] - look().plain_edge[c]) * lit);
        tri(out, dir, cx, 1.0 + 0.12 * lit, colour, k * alpha);
    }
}

/// A convex polygon's glow (`corners` in either turn): filled, and a soft edge `reach` wide out round it that fades
/// smoothly to nothing (each side one gradient across it, each corner one round it: no steps, seams or overlaps).
fn soft_polygon(out: &mut Vec<Command>, corners: &[[f32; 2]], reach: f32, colour: [f32; 3], a: f32) {
    let n = corners.len();
    if n < 3 || reach <= 0.0 || a <= 0.001 {
        return;
    }
    let g = |f: f32| [colour[0], colour[1], colour[2], a * f];
    // (its fall-off: eased, as a blur's is)
    let stops = vec![(0.0, g(1.0)), (0.2, g(0.66)), (0.45, g(0.32)), (0.7, g(0.1)), (1.0, g(0.0))];
    // (which way round its corners go: its sides' outward normals from that)
    let area: f32 =
        (0..n).map(|i| corners[i][0] * corners[(i + 1) % n][1] - corners[(i + 1) % n][0] * corners[i][1]).sum();
    let turn = if area >= 0.0 { 1.0 } else { -1.0 };
    let normal = |i: usize| {
        let (p, q) = (corners[i], corners[(i + 1) % n]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-6);
        [turn * dy / len, -turn * dx / len]
    };
    // the inside: solid
    let mut fill = Mesh::default();
    fill.vertices.extend(corners.iter().copied());
    for i in 1..n as u32 - 1 {
        fill.indices.extend([0, i, i + 1]);
    }
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(fill),
        paint: Paint::Solid(g(1.0)),
        transform: Mat2d::IDENTITY,
        cxform: Cxform::IDENTITY,
        blend: BlendMode::Normal,
    }));
    let k = reach / 32768.0;
    for i in 0..n {
        let (p, q) = (corners[i], corners[(i + 1) % n]);
        let u = normal(i);
        // the side: a strip out from it, its gradient across it
        let mut m = Mesh::default();
        m.vertices.extend([
            p,
            q,
            [q[0] + u[0] * reach, q[1] + u[1] * reach],
            [p[0] + u[0] * reach, p[1] + u[1] * reach],
        ]);
        m.indices.extend([0, 1, 2, 0, 2, 3]);
        let mid = [(p[0] + q[0]) * 0.5 + u[0] * reach * 0.5, (p[1] + q[1]) * 0.5 + u[1] * reach * 0.5];
        let matrix = Mat2d { a: u[0] * k, b: u[1] * k, c: -u[1] * k, d: u[0] * k, tx: mid[0], ty: mid[1] };
        gradient_mesh(out, m, shape::GradientKind::Linear, matrix, stops.clone());
        // the corner at its end: round, from this side's normal to the next's
        let v = normal((i + 1) % n);
        let (a0, mut a1) = (u[1].atan2(u[0]), v[1].atan2(v[0]));
        let sweep = {
            let tau = std::f32::consts::TAU;
            while (a1 - a0) * turn < 0.0 {
                a1 += turn * tau;
            }
            a1 - a0
        };
        const STEPS: u32 = 16;
        let mut c = Mesh::default();
        c.vertices.push(q);
        for s in 0..=STEPS {
            let t = a0 + sweep * s as f32 / STEPS as f32;
            c.vertices.push([q[0] + t.cos() * reach, q[1] + t.sin() * reach]);
        }
        for s in 0..STEPS {
            c.indices.extend([0, s + 1, s + 2]);
        }
        let matrix = Mat2d::translate(q[0], q[1]).mul(&Mat2d::scale(reach / 16384.0, reach / 16384.0));
        gradient_mesh(out, c, shape::GradientKind::Radial, matrix, stops.clone());
    }
}

thread_local! {
    static OPAQUE_CARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The menu's backdrop behind the rider cards (dark), that a see-through fill is put over to draw it solid.
const CARD_BACKDROP: [f32; 3] = [0.03, 0.08, 0.09];

fn opaque_paint(p: &Paint) -> Paint {
    let solid = |c: [f32; 4]| {
        let a = c[3];
        [
            c[0] * a + CARD_BACKDROP[0] * (1.0 - a),
            c[1] * a + CARD_BACKDROP[1] * (1.0 - a),
            c[2] * a + CARD_BACKDROP[2] * (1.0 - a),
            1.0,
        ]
    };
    match p {
        Paint::Solid(c) => Paint::Solid(solid(*c)),
        Paint::Gradient(g) => {
            let mut g = (**g).clone();
            for stop in &mut g.stops {
                stop.1 = solid(stop.1);
            }
            Paint::Gradient(Arc::new(g))
        }
        other => other.clone(),
    }
}

/// A colour transform drawing a layer solid: its own fade off; a picture's partly see-through pixels made solid, its
/// clear ones (outside the card's shape) left clear.
fn opaque_cx(cx: Cxform, paint: &Paint) -> Cxform {
    let mut cx = cx;
    cx.mult[3] = if matches!(paint, Paint::Bitmap { .. }) { 64.0 } else { 1.0 };
    cx.add[3] = 0.0;
    cx
}

/// The rider list's highlighted card's parts as the menu colours them once its card is fully highlighted (its inner
/// cell on its last highlight frame): its name and level green. The menu tweens them there from the plain card's blue
/// over a few frames as a card's highlighted; the highlighted card shows them so from the start.
static LIT_LOOK: std::sync::Mutex<Vec<(String, Cxform)>> = std::sync::Mutex::new(Vec::new());
/// The highlighted card's inner cell's frame once it's fully highlighted.
const LIT_FRAME: u16 = 37;

/// A part of the highlighted card (or a part of a part): its colours as the fully highlighted card has them, while the
/// card's still on its way there.
fn lit_look(player: &Player, inst: &Instance) -> Option<Cxform> {
    if ghosting() {
        return None;
    }
    let g = GROW.lock().ok().and_then(|g| *g)?;
    // (its names from the card's inner cell down: the key the look's kept by)
    let mut key = Vec::new();
    let mut i = inst;
    for _ in 0..4 {
        key.push(if i.name.is_empty() { format!("#{}", i.depth) } else { i.name.clone() });
        let parent = i.parent?;
        if parent == g.cell {
            break;
        }
        i = player.get(parent)?;
    }
    if i.parent != Some(g.cell) {
        return None;
    }
    let InstanceKind::Sprite(s) = &player.get(g.cell)?.kind else { return None };
    let key = key.join("/");
    let mut look = LIT_LOOK.lock().ok()?;
    if s.current_frame == LIT_FRAME {
        match look.iter_mut().find(|e| e.0 == key) {
            Some(e) => e.1 = inst.cxform,
            None => look.push((key, inst.cxform)),
        }
        None
    } else {
        look.iter().find(|e| e.0 == key).map(|e| e.1)
    }
}

/// The drop selector's event tab's title (`mcIndicatorRoot.mcTitle` of dropselector.gfx, on the globe and over the
/// equipment screen): lowered to the middle of its tab.
fn centred_event_title(lib: &Library, player: &Player, id: InstanceId, inst: &Instance, matrix: Mat2d) -> Mat2d {
    // (only with the Enhanced Menus mod on: else where the game has it)
    if !ssx_core::rider_showcase::enabled()
        || inst.name != "mcTitle"
        || !inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcIndicatorRoot")
        || !lib.movie(inst.movie).path.to_ascii_lowercase().ends_with("dropselector.gfx")
    {
        return matrix;
    }
    // (not when the tab shows another line under the title: its red "<gear> Required", which the title's own place
    // leaves room for)
    let second_line = inst.parent.and_then(|p| player.get(p)).is_some_and(|root| {
        let InstanceKind::Sprite(s) = &root.kind else { return false };
        let mut stack: Vec<(InstanceId, usize)> = s.children.values().filter(|&&c| c != id).map(|&c| (c, 0)).collect();
        while let Some((k, depth)) = stack.pop() {
            let Some(i) = player.get(k) else { continue };
            if !i.visible || i.cxform.mult[3] <= 0.0 {
                continue;
            }
            match &i.kind {
                InstanceKind::EditText(t) if !t.layout.glyphs.is_empty() => return true,
                InstanceKind::Sprite(s) if depth < 3 => stack.extend(s.children.values().map(|&c| (c, depth + 1))),
                _ => {}
            }
        }
        false
    });
    if second_line {
        return matrix;
    }
    let b = player.local_bounds(lib, id);
    if b.is_empty() {
        return matrix;
    }
    let h = b.transform(&matrix);
    Mat2d::translate(0.0, (h.y1 - h.y0) * EVENT_TITLE_DROP).mul(&matrix)
}

/// The equipment screen's gear steps, the chosen rider in 3-D (the 3D Rider Select mod): its card gone but for its level
/// and XP bar (under the rider's view), the screen's options in a column right of the view. Worked out each frame from
/// where the menu has them: the parts moved (window pixels, and the XP bar's widening) and the parts not drawn.
struct GearLayout {
    moved: Vec<(InstanceId, f32, f32, f32, f32)>,
    hidden: Vec<InstanceId>,
    /// Parts shown no more than the options are (fading in with them): each one's alpha made this much less.
    faded: Vec<(InstanceId, f32)>,
}
static GEAR: std::sync::Mutex<Option<GearLayout>> = std::sync::Mutex::new(None);
/// A part of the gear steps drawn later than its place, over another part (the Survival box, over the Gear option):
/// it, the part it's drawn just after, and the move (the drawing's pixels) that puts it where it's drawn.
static DRAWN_LATE: std::sync::Mutex<Option<(InstanceId, InstanceId, Mat2d)>> = std::sync::Mutex::new(None);

/// The gear steps' options' ends as worked out (for the log, when they change).
static GEAR_OPTIONS_NOTE: std::sync::Mutex<(String, bool)> = std::sync::Mutex::new((String::new(), false));

/// The shop button's word's sizing (for the log, when it changes).
static SHOP_LABEL_NOTE: std::sync::Mutex<(String, bool)> = std::sync::Mutex::new((String::new(), false));

pub fn take_gear_options_note() -> Option<String> {
    let gear = GEAR_OPTIONS_NOTE.lock().ok().and_then(|mut n| std::mem::take(&mut n.1).then(|| n.0.clone()));
    let shop = SHOP_LABEL_NOTE.lock().ok().and_then(|mut n| std::mem::take(&mut n.1).then(|| n.0.clone()));
    match (gear, shop) {
        (Some(g), Some(s)) => Some(format!("{g}\n{s}")),
        (g, s) => g.or(s),
    }
}

fn drawn_late() -> Option<(InstanceId, InstanceId, Mat2d)> {
    DRAWN_LATE.lock().ok().and_then(|l| *l)
}
/// The rider's view: this wide (a fraction of the card's height), a gap (the same) between it and the column right of
/// it.
const GEAR_VIEW_WIDTH: f32 = 0.82;
const GEAR_GAP: f32 = 0.035;
/// The rider's view (and its frame), level and XP bar: this many pixels lower than worked out.
const GEAR_DROP_PX: f32 = 10.0;
/// The Survival box: this many pixels right of the options' column, and up from just under them.
const SURVIVAL_RIGHT_PX: f32 = 3.0;
/// How much longer the Suit and the Board options are drawn highlighted (their arrow): a fraction of their length.
/// (the disc's: 305 long at least, 15 longer highlighted; `EquipmentCategoryCell.SELECTED_WIDTH_PADDING`)
const SUIT_LIT_EXTRA: f32 = 15.0 / 305.0;
/// The level and the XP bar: this far in from the view's frame (a fraction of the gap beside the view).
const VIEW_INSET: f32 = 0.6;
const SURVIVAL_UP_PX: f32 = 5.0;

/// The rider's view's thin blue frame (the 3D Rider Select mod), as laid out this frame: where (window pixels) and how
/// shown (the screen's fading).
static GEAR_FRAME: std::sync::Mutex<Option<([f32; 4], f32)>> = std::sync::Mutex::new(None);

/// The gear steps just come up (with no rider step before them): still settling, so not shown yet. They've settled
/// a moment after coming up, once the rider's view's place has stayed put a moment.
fn gear_steps_settling(view: [f32; 4]) -> bool {
    /// When the steps were last laid out, when they came up, the view's place last time, since when it's been there,
    /// and whether they've been shown since they came up (then shown till they next come up).
    type Settling = (std::time::Instant, std::time::Instant, [f32; 4], std::time::Instant, bool);
    static SETTLING: std::sync::Mutex<Option<Settling>> = std::sync::Mutex::new(None);
    /// How long after coming up, and how long the view stays put, before they're shown (seconds).
    const UP_FOR: f32 = 0.1;
    const STILL_FOR: f32 = 0.05;
    let now = std::time::Instant::now();
    let Ok(mut s) = SETTLING.lock() else { return false };
    let mut e = match *s {
        Some(e) if e.0.elapsed().as_secs_f32() < 0.5 => e,
        _ => (now, now, view, now, false),
    };
    if e.2.iter().zip(view).any(|(a, b)| (a - b).abs() > 0.5) {
        e.3 = now;
    }
    e.0 = now;
    e.2 = view;
    let settling = !e.4 && (e.1.elapsed().as_secs_f32() < UP_FOR || e.3.elapsed().as_secs_f32() < STILL_FOR);
    e.4 = !settling;
    *s = Some(e);
    settling
}

fn set_gear_frame(rect: [f32; 4], alpha: f32) {
    if let Ok(mut f) = GEAR_FRAME.lock() {
        *f = Some((rect, alpha));
    }
}

/// How shown an instance is: its own and its ancestors' alpha.
fn shown_alpha(player: &Player, id: InstanceId) -> f32 {
    let mut a = 1.0;
    let mut at = Some(id);
    while let Some(i) = at.and_then(|k| player.get(k)) {
        if !i.visible {
            return 0.0;
        }
        a *= i.cxform.mult[3];
        at = i.parent;
    }
    a.clamp(0.0, 1.0)
}

/// The highlighted card's inner frame as last drawn on the rider step: where (window pixels) and its colour.
static INNER_LAST: std::sync::Mutex<Option<([f32; 4], [f32; 4])>> = std::sync::Mutex::new(None);
/// The rider's view's frame as drawn: where (window pixels), and when.
static FRAME_NOW: std::sync::Mutex<Option<([f32; 4], std::time::Instant)>> = std::sync::Mutex::new(None);

/// The rider's view's frame on the gear steps (the 3D Rider Select mod): the highlighted card's inner frame, pulsing and
/// glowing as it does there, grown with the rider from the card to the view (and back to the card on the way back to
/// the rider step), as the showcase moves the rider's view.
/// The loading screen up: the rider's view's frame let go (not carried on from where it was afterwards).
fn loading_overlays_off() {
    if let Ok(mut f) = FRAME_NOW.lock() {
        *f = None;
    }
    if let Ok(mut m) = FRAME_MOVE.lock() {
        *m = None;
    }
    if let Ok(mut a) = FRAME_ALPHA.lock() {
        *a = 0.0;
    }
    if let Ok(mut k) = KEPT_SINCE.lock() {
        *k = None;
    }
}

/// When the gear steps were last up (cleared once the highlighted card's shown again after them).
static GEAR_LEFT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn gear_frame(out: &mut Vec<Command>) -> Option<([f32; 4], f32)> {
    if GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed)
        && let Ok(mut g) = GEAR_LEFT.lock()
    {
        *g = Some(std::time::Instant::now());
    }
    let target = GEAR_FRAME.lock().ok().and_then(|f| *f);
    let inner = INNER_LAST.lock().ok().and_then(|f| *f);
    let Ok(mut state) = FRAME_NOW.lock() else { return None };
    let now = std::time::Instant::now();
    let dt = (*state).map_or(0.0, |(_, at)| now.duration_since(at).as_secs_f32()).min(0.1);
    // (the showcase's own moving of the view: a long way in one eased move)
    let mut mv = FRAME_MOVE.lock().ok().and_then(|m| *m);
    let mut ease = |from: [f32; 4], to: [f32; 4]| -> [f32; 4] {
        ssx_core::rider_showcase::view_step(from, to, dt, 40.0, 9.0, &mut mv)
    };
    let back = ssx_core::rider_showcase::enabled() && !ssx_core::rider_showcase::highlight_portrait().is_empty();
    // (no rider step (a World Tour event's equipment screen): the view not grown out of a card as the screen opens, and
    // gone at once as it closes (no card to go back into))
    let no_card = ssx_core::rider_showcase::no_rider_step();
    let inner = if no_card { None } else { inner };
    if no_card && target.is_none() && !ssx_core::rider_showcase::gear_view() {
        *state = None;
        if let Ok(mut m) = FRAME_MOVE.lock() {
            *m = None;
        }
        if let Ok(mut a) = FRAME_ALPHA.lock() {
            *a = 0.0;
        }
        if let Ok(mut kept) = KEPT_SINCE.lock() {
            *kept = None;
        }
        return None;
    }
    if let Ok(mut l) = FRAME_LINGER.lock() {
        match *l {
            Some((r, since)) if target.is_none() && state.is_none() => {
                // (kept while the card waits to show (`card_back_fade`) and a moment after, as the card's own frame
                // comes up under it: no frame with neither, and no fade)
                let wait = GEAR_LEFT.lock().is_ok_and(|g| g.is_some()) || CARD_BACK.lock().is_ok_and(|b| b.0);
                if wait {
                    *l = Some((r, now));
                }
                if now.duration_since(since).as_secs_f32() > FRAME_LINGER_SECS {
                    *l = None;
                } else {
                    draw_frame(out, r, 1.0, inner, now);
                }
                return None;
            }
            Some(_) => *l = None,
            None => {}
        }
    }
    let (rect, alpha) = match (target, (*state).map(|s| s.0), inner) {
        (Some((to, a)), Some(cur), _) => (ease(cur, to), a),
        (Some((_, a)), None, Some((from, _))) => (from, a),
        (Some((to, a)), None, None) => (to, a),
        (None, Some(cur), Some((to, _))) if back => {
            let r = ease(cur, to);
            if mv.is_none() && r.iter().zip(to).all(|(a, b)| (a - b).abs() < 2.0) {
                *state = None;
                if let Ok(mut m) = FRAME_MOVE.lock() {
                    *m = None;
                }
                // (in the card: the frame stays there till the card shows, so neither blinks)
                if let Ok(mut l) = FRAME_LINGER.lock() {
                    *l = Some((to, now));
                }
                return None;
            }
            (r, 1.0)
        }
        // (none for a moment (the screen changing: the full list opening or closing): kept where it was, and still
        // drawn (no blink), so the frame carries on from there)
        (None, Some(cur), _) => {
            let mut kept = KEPT_SINCE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let since = *kept.get_or_insert(now);
            if now.duration_since(since).as_secs_f32() > 1.0 {
                *kept = None;
                *state = None;
                if let Ok(mut a) = FRAME_ALPHA.lock() {
                    *a = 0.0;
                }
                return None;
            }
            drop(kept);
            *state = Some((cur, now));
            // (fading as it would (the screen may be going away))
            let a = FRAME_ALPHA.lock().map_or(0.0, |mut held| {
                *held = (*held - dt * FRAME_FADE_RATE).max(0.0);
                *held
            });
            ssx_core::rider_showcase::found_clip(cur);
            draw_frame(out, cur, a, inner, now);
            return None;
        }
        _ => {
            *state = None;
            mv = None;
            if let Ok(mut m) = FRAME_MOVE.lock() {
                *m = mv;
            }
            return None;
        }
    };
    if let Ok(mut m) = FRAME_MOVE.lock() {
        *m = mv;
    }
    if let Ok(mut kept) = KEPT_SINCE.lock() {
        *kept = None;
    }
    *state = Some((rect, now));
    // (the screens' fading (the full list's opening or closing) doesn't blink it: it fades out no quicker than this)
    let alpha = match FRAME_ALPHA.lock() {
        Ok(mut held) => {
            let a = alpha.max(*held - dt * FRAME_FADE_RATE).clamp(0.0, 1.0);
            *held = a;
            a
        }
        Err(_) => alpha,
    };
    // (the rider's view shown within the frame as drawn, wherever it's on its way: its rider and snow never past it)
    ssx_core::rider_showcase::found_clip(rect);
    draw_frame(out, rect, alpha, inner, now);
    target.map(|_| (rect, alpha))
}

/// The rider's view's backing to draw this frame: where among the draws (under the card's parts drawn after it), where
/// (window pixels: the highlighted card's view; None, the gear steps' view, where its frame is drawn) and how shown.
#[allow(clippy::type_complexity)]
static VIEW_FILL_AT: std::sync::Mutex<Option<(usize, Option<[f32; 4]>, f32)>> = std::sync::Mutex::new(None);

/// The rider's view's backing (the 3D Rider Select mod): the options' see-through blue (as the event tab's box) behind
/// the 3D rider, put in among the draws where its card's drawn.
fn view_fill(out: &mut Vec<Command>, menus_end: usize) {
    // (no card drawn this frame but the view's frame there (the gear steps' menu gone at once on the way back to the
    // rider step): filling the frame all the same, over the menus, under the frame, so it isn't black for a moment)
    let fill = VIEW_FILL_AT.lock().ok().and_then(|mut f| f.take()).or_else(|| {
        FRAME_NOW.lock().ok().and_then(|f| f.map(|_| (menus_end, None, FRAME_ALPHA.lock().map_or(1.0, |a| *a))))
    });
    let Some((at, rect, shown)) = fill else { return };
    // (the view's frame drawn (on the gear steps, or on its way between them and the card): filling it as it moves)
    let rect = if FRAME_NOW.lock().is_ok_and(|f| f.is_some()) { None } else { rect };
    let (rect, alpha) = match rect {
        // (inside the highlighted card's inner frame: within its line (3 pixels), never past it)
        Some(r) => match INNER_LAST.lock().ok().and_then(|f| *f) {
            Some(([i0, j0, i1, j1], _)) => {
                ([r[0].max(i0 + 3.0), r[1].max(j0 + 3.0), r[2].min(i1 - 3.0), r[3].min(j1 - 3.0)], shown)
            }
            None => (r, shown),
        },
        None => {
            let Some(r) = FRAME_NOW.lock().ok().and_then(|f| f.map(|s| s.0)) else { return };
            (r, FRAME_ALPHA.lock().map_or(shown, |a| *a))
        }
    };
    let [x0, y0, x1, y1] = rect;
    if alpha <= 0.001 || x1 - x0 < 4.0 || y1 - y0 < 4.0 || at > out.len() {
        return;
    }
    let alpha = alpha.clamp(0.0, 1.0);
    let draw = |mesh: Mesh, c: [f32; 4]| {
        Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid(c),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        })
    };
    let [r, g, b, a] = EVENT_BOX_FILL;
    let draws = vec![draw(
        Mesh {
            vertices: vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
            indices: vec![0, 1, 2, 0, 2, 3],
            paint: Vec::new(),
        },
        [r, g, b, a * alpha],
    )];
    out.splice(at..at, draws);
}

/// The rider's view's frame back in the highlighted card, till the card shows: where, and since when it's waited.
static FRAME_LINGER: std::sync::Mutex<Option<([f32; 4], std::time::Instant)>> = std::sync::Mutex::new(None);
/// …kept this long once the card shows (seconds).
const FRAME_LINGER_SECS: f32 = 0.15;

/// How quickly the rider's view's frame may fade out (per second).
const FRAME_FADE_RATE: f32 = 1.25;
/// The rider's view's frame's alpha as last drawn.
static FRAME_ALPHA: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);

/// The rider list's card under the mouse, in the drawing's pixels (as last drawn).
fn hovered_card_px() -> Option<RectF> {
    if !ssx_core::rider_showcase::enabled() || ssx_core::rider_showcase::gear_view() {
        return None;
    }
    let [x0, y0, x1, y1] = ssx_core::rider_showcase::hovered_card()?;
    let (w, h) = FRAME_SIZE.lock().ok().and_then(|s| *s)?;
    Some(RectF { x0: x0 * w, y0: y0 * h, x1: x1 * w, y1: y1 * h })
}

/// The drawing's size this frame (pixels).
static FRAME_SIZE: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);

/// The blue glow round the rider list's card under the mouse (`rect`, the drawing's pixels): a bright line and a
/// soft glow outside it.
fn hover_glow(out: &mut Vec<Command>, rect: [f32; 4], alpha: f32) {
    let [x0, y0, x1, y1] = rect;
    if alpha <= 0.0 || x1 - x0 < 4.0 || y1 - y0 < 4.0 {
        return;
    }
    let ring = |out: &mut Vec<Command>, d: f32, w: f32, c: [f32; 4]| {
        let (a0, b0, a1, b1) = (x0 - d - w, y0 - d - w, x1 + d + w, y1 + d + w);
        let (i0, j0, i1, j1) = (x0 - d, y0 - d, x1 + d, y1 + d);
        let mut mesh = Mesh::default();
        for [qx0, qy0, qx1, qy1] in [[a0, b0, a1, j0], [a0, j1, a1, b1], [a0, j0, i0, j1], [i1, j0, a1, j1]] {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend([[qx0, qy0], [qx1, qy0], [qx1, qy1], [qx0, qy1]]);
            mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid(c),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        }));
    };
    let glow = 12;
    for i in (0..glow).rev() {
        let f = 1.0 - (i as f32 + 0.5) / glow as f32;
        ring(out, 1.0 + i as f32, 1.0, [0.2, 0.55, 1.0, 0.55 * f * f * alpha]);
    }
    // (the line over the frame's own edge)
    ring(out, -1.5, 3.0, [0.6, 0.85, 1.0, alpha]);
}

fn draw_frame(
    out: &mut Vec<Command>,
    rect: [f32; 4],
    alpha: f32,
    inner: Option<([f32; 4], [f32; 4])>,
    now: std::time::Instant,
) {
    let [x0, y0, x1, y1] = rect;
    if alpha <= 0.0 || x1 - x0 < 4.0 || y1 - y0 < 4.0 {
        return;
    }
    // (its pulse: the card's inner line's, which the menu pulses; on the gear steps (no card) the same slow beat)
    let t = now.duration_since(*PULSE_START.get_or_init(std::time::Instant::now)).as_secs_f32();
    let pulse = 0.7 + 0.3 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 1.6).sin());
    let colour = inner.map_or([0.25, 0.85, 0.6, 1.0], |i| i.1);
    let ring = |out: &mut Vec<Command>, d: f32, w: f32, c: [f32; 4]| {
        let (a0, b0, a1, b1) = (x0 - d - w, y0 - d - w, x1 + d + w, y1 + d + w);
        let (i0, j0, i1, j1) = (x0 - d, y0 - d, x1 + d, y1 + d);
        let mut mesh = Mesh::default();
        for [qx0, qy0, qx1, qy1] in [[a0, b0, a1, j0], [a0, j1, a1, b1], [a0, j0, i0, j1], [i1, j0, a1, j1]] {
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend([[qx0, qy0], [qx1, qy0], [qx1, qy1], [qx0, qy1]]);
            mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid(c),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        }));
    };
    // the glow outside it: fading out smoothly, pulsing
    let glow = 14;
    for i in (0..glow).rev() {
        let f = 1.0 - (i as f32 + 0.5) / glow as f32;
        let a = 0.5 * f * f * alpha * pulse;
        soft_ring(out, rect, 3.0 + i as f32, 4.0 + i as f32, [CARD_GLOW[0], CARD_GLOW[1], CARD_GLOW[2], a]);
    }
    // the line: the card's inner frame's (three pixels), its brightness pulsing
    ring(out, 0.0, 3.0, [colour[0], colour[1], colour[2], colour[3] * alpha * pulse]);
}

static PULSE_START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
/// The frame's long move under way (where from, how long it's been going).
static FRAME_MOVE: std::sync::Mutex<Option<([f32; 4], f32)>> = std::sync::Mutex::new(None);
/// Since when the frame has been kept, not drawn (the screen changing).
static KEPT_SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The full list's grids: the window rect each one's cells are drawn within (none but over the list's width).
static GRID_MASKS: std::sync::Mutex<Vec<(InstanceId, [f32; 4])>> = std::sync::Mutex::new(Vec::new());
/// The full list's grids as last laid out: their cells' places (window x, as the list has them) and how far behind
/// they're drawn (a scroll easing in), and when.
#[allow(clippy::type_complexity)]
static GRID_SCROLL: std::sync::Mutex<Vec<(InstanceId, Vec<(InstanceId, f32)>, f32, std::time::Instant)>> =
    std::sync::Mutex::new(Vec::new());
/// How quickly a scroll of the full list eases in (per second: about a fifth of a second).
const GRID_SCROLL_RATE: f32 = 14.0;
/// Drawing a grid inside its mask (so it isn't masked again).
static GRID_MASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn full_grid_mask(id: InstanceId) -> Option<[f32; 4]> {
    if !ssx_core::rider_showcase::enabled() || !ssx_core::rider_showcase::full_list_view() {
        return None;
    }
    GRID_MASKS.lock().ok()?.iter().find(|g| g.0 == id).map(|g| g.1)
}

/// The gear and perks box's fade (back from the gear steps, with the list's other cards): its alpha's bits.
static BIO_FADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);
static BIO_FADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The menus going between the drop's screen and the rider step: the game cuts from one to the other (the drop's
/// panel gone at once, the rider step's dimmer on at once, its cards empty frames for a moment while their riders
/// load; back on the drop, a dark moment and then the drop's screen at once), so the last screen is held as it was
/// till the new one has come in (its draws steady for a moment: `SWAP_STEADY_SECS`, at most `SWAP_HOLD_MOST_SECS`)
/// and then cut to it in one frame (no fade). (A port addition.)
#[derive(Default)]
struct ScreenSwap {
    /// The last frame's draws, all of them.
    last: Vec<Command>,
    /// The screen held: its draws, and since when.
    held: Option<(Arc<Vec<Command>>, std::time::Instant)>,
    /// The new screen's count of draws and since when it's held near it.
    count: (usize, Option<std::time::Instant>),
    /// The screen held is the rider step (its rider's view kept with it).
    from_rider: bool,
    /// Coming onto the rider step: since when its rider's been ready to be shown.
    rider_ready: Option<std::time::Instant>,
    /// The new screen's in: cut to it next frame (the rider's view let go now, so it's in, or gone, by then: it's
    /// placed before the menus are drawn).
    cut_next: bool,
}
static SCREEN_SWAP: std::sync::Mutex<ScreenSwap> = std::sync::Mutex::new(ScreenSwap {
    last: Vec::new(),
    held: None,
    count: (0, None),
    from_rider: false,
    rider_ready: None,
    cut_next: false,
});
/// The new screen's draws steady this long (seconds) and it's come in…
const SWAP_STEADY_SECS: f32 = 0.08;
/// …or after this long (seconds), whatever it shows.
const SWAP_HOLD_MOST_SECS: f32 = 0.5;
/// Coming onto the rider step: its highlighted rider loaded and ready to be shown this long (seconds: its pictures on
/// the graphics card)…
const SWAP_RIDER_READY_SECS: f32 = 0.1;
/// …or after this long (seconds), whatever it shows.
const SWAP_RIDER_MOST_SECS: f32 = 2.0;

/// The menus going from screen `from` to `to` (the game's screen numbers): between the drop's screen (0xe) and the
/// rider step (0x30), the last screen is held till the new one's in, then cut to it.
pub fn screen_swap(from: u32, to: u32) {
    if !matches!((from, to), (0xe, 0x30) | (0x30, 0xe)) || !ssx_core::rider_showcase::enabled() {
        return;
    }
    let Ok(mut s) = SCREEN_SWAP.lock() else { return };
    let s = &mut *s;
    if s.last.is_empty() {
        return;
    }
    // (a swap under way: what's seen now is held, not the frame under it)
    let last = std::mem::take(&mut s.last);
    s.held = Some((Arc::new(last), std::time::Instant::now()));
    s.count = (0, None);
    s.from_rider = from == 0x30;
    s.rider_ready = None;
    s.cut_next = false;
}

/// Whether the rider's view (drawn over all the menus) waits: a screen held over the new one (the view comes in with
/// the new screen, not over the old one).
pub fn screen_swap_hides_view() -> bool {
    screen_swap_early().is_some_and(|from_rider| !from_rider)
}

/// Whether the rider's view stays as it was: the rider step held over the drop's screen (the view goes with the rider
/// step, not before it).
pub fn screen_swap_keeps_view() -> bool {
    screen_swap_early().is_some_and(|from_rider| from_rider)
}

/// A screen held: whether it's the rider step.
fn screen_swap_early() -> Option<bool> {
    let s = SCREEN_SWAP.lock().ok()?;
    // (let go a frame before the cut: the rider's view is placed before the menus are drawn, so it's in or gone on the
    // frame the screen cuts)
    s.held.as_ref().filter(|_| !s.cut_next).map(|_| s.from_rider)
}

fn screen_swap_frame(out: &mut Vec<Command>) {
    // (the Enhanced Menus mod off: no screen ever held (`screen_swap`), so the frame's draws aren't kept either)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    let Ok(mut s) = SCREEN_SWAP.lock() else { return };
    let s = &mut *s;
    if LOADING_SCREEN.load(std::sync::atomic::Ordering::Relaxed) {
        s.held = None;
        s.last.clear();
        return;
    }
    let now = std::time::Instant::now();
    let Some((held, since)) = s.held.clone() else {
        s.last.clone_from(out);
        return;
    };
    let n = out.iter().filter(|c| matches!(c, Command::Draw(_))).count();
    let near = n.max(s.count.0) as f32 <= n.min(s.count.0) as f32 * 1.1 + 6.0;
    if !near || s.count.1.is_none() {
        s.count = (n, Some(now));
    }
    let steady = s.count.1.is_some_and(|t| now.duration_since(t).as_secs_f32() >= SWAP_STEADY_SECS);
    let held_for = now.duration_since(since).as_secs_f32();
    // (coming onto the rider step: its rider loaded and ready a moment too, so it's there as the screen comes in, not
    // filling in piece by piece after)
    let rider = if s.from_rider {
        true
    } else if ssx_core::rider_showcase::card_ready() {
        s.rider_ready.get_or_insert(now).elapsed().as_secs_f32() >= SWAP_RIDER_READY_SECS
    } else {
        s.rider_ready = None;
        false
    };
    let most = if s.from_rider { SWAP_HOLD_MOST_SECS } else { SWAP_RIDER_MOST_SECS };
    if s.cut_next {
        // (the new screen in: cut to it)
        s.held = None;
        s.cut_next = false;
        s.last.clone_from(out);
    } else {
        s.cut_next = (steady && n > 20 && rider) || held_for >= most;
        // (held: the new screen not seen yet)
        s.last.clone_from(&held);
        out.clone_from(&held);
    }
}

/// The menus' full-screen dimmer (dimmer.gfx's sheet under `mcDimmer`, not the side one).
fn full_dimmer(lib: &Library, player: &Player, inst: &Instance) -> bool {
    // (only with the Enhanced Menus mod on: else it cuts out as the game has it, never kept to fade)
    ssx_core::rider_showcase::enabled()
        && inst.character.as_ref().is_some_and(|c| c.id != 2)
        && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcDimmer")
        && lib.movie(inst.movie).path.to_ascii_lowercase().rsplit(['/', '\\']).next() == Some("dimmer.gfx")
}
static DIMMER_KEEPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The dimmer's draws as last drawn, when, and (once it's gone) since when it's fading out.
#[allow(clippy::type_complexity)]
static DIMMER_LAST: std::sync::Mutex<Option<(Vec<Command>, std::time::Instant, Option<std::time::Instant>)>> =
    std::sync::Mutex::new(None);
/// How long the dimmer takes to fade out once gone (seconds).
const DIMMER_FADE_SECS: f32 = 0.6;

/// The dimmer gone this frame (drawn last frame, not this one): its last draws again, fading out.
fn dimmer_fade(out: &mut Vec<Command>, frame_start: std::time::Instant) {
    let Ok(mut d) = DIMMER_LAST.lock() else { return };
    let Some((draws, seen, gone)) = d.as_mut() else { return };
    if *seen >= frame_start {
        return;
    }
    let since = *gone.get_or_insert_with(std::time::Instant::now);
    let p = since.elapsed().as_secs_f32() / DIMMER_FADE_SECS;
    if p >= 1.0 {
        *d = None;
        return;
    }
    let f = 1.0 - p * p * (3.0 - 2.0 * p);
    for c in draws.iter() {
        match c {
            Command::Draw(item) => {
                let mut item = item.clone();
                item.cxform.mult[3] *= f;
                out.push(Command::Draw(item));
            }
            other => out.push(other.clone()),
        }
    }
}

/// When the full list (View More) was last up (the gear steps' menu comes on again after it).
static LEFT_FULL_LIST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The rider's view's frame is shrinking back into the highlighted card (the card's own inner frame waits).
/// Drawing the highlighted card faded (see `card_back_fade`).
static CARD_FADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The rider's view's frame was shrinking back into the card last time asked.
static CARD_BACK: std::sync::Mutex<(bool, Option<std::time::Instant>)> = std::sync::Mutex::new((false, None));

/// How shown the highlighted card is: not at all while the rider's view's frame shrinks back into it, then all at once.
fn card_back_fade() -> f32 {
    // (back from the gear steps: unseen till the rider's view (the 3-D model's window) has reached the card too, not
    // seen through its see-through backing on its way (its word that it's there taken a moment after the steps
    // closed, when it's on its way to the card); given up after a while, should it not say so)
    let awaiting = match GEAR_LEFT.lock() {
        Ok(mut a) => {
            let since = a.map(|t| t.elapsed().as_secs_f32());
            if since.is_some_and(|t| (t > 0.15 && ssx_core::rider_showcase::view_arrived()) || t > 3.0) {
                *a = None;
            }
            a.is_some()
        }
        Err(_) => false,
    };
    let returning = frame_returning() || awaiting;
    let Ok(mut back) = CARD_BACK.lock() else { return 1.0 };
    if returning {
        *back = (true, None);
        return 0.0;
    }
    *back = (false, None);
    1.0
}

fn frame_returning() -> bool {
    FRAME_NOW.lock().is_ok_and(|f| f.is_some()) && GEAR_FRAME.lock().is_ok_and(|g| g.is_none())
}

/// The mouse moving the equipment options' highlight across to a slot (a port addition): when it last said so. The
/// highlight isn't drawn meanwhile (it would show on the option's first slot, then slide across).
static SLOT_STEPPING: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The mouse is (or isn't) moving the equipment options' highlight across to a slot.
pub fn set_slot_stepping(on: bool) {
    if let Ok(mut s) = SLOT_STEPPING.lock() {
        *s = on.then(std::time::Instant::now);
    }
}

fn slot_stepping() -> bool {
    SLOT_STEPPING.lock().ok().and_then(|s| *s).is_some_and(|t| t.elapsed().as_secs_f32() < 0.5)
}

/// Start Run highlighted on the gear steps (drawn red there).
static START_RUN_LIT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether Start Run is highlighted on the gear steps (as last drawn).
pub fn start_run_lit() -> bool {
    START_RUN_LIT.load(std::sync::atomic::Ordering::Relaxed)
}

// The shop button (the Custom Event Menus mod): a square orange box left of the Suit and the Board options, with a coin
// stack on it, highlighted (left from the Suit or the Board, or the mouse on it) as the options are.

/// The equipment screen's root (`mcEquipmentRoot`), as last found.
static GEAR_ROOT: std::sync::Mutex<Option<InstanceId>> = std::sync::Mutex::new(None);
static SHOP_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The shop button as laid out this frame: where (the drawing's pixels), how shown (the screen's fading), and the
/// options' backing it's drawn with (a plain option's, and the drawing's scale where it is).
#[derive(Clone, Copy)]
struct ShopButton {
    rect: RectF,
    alpha: f32,
    backing: Option<(InstanceId, f32)>,
}
static SHOP_BUTTON: std::sync::Mutex<Option<ShopButton>> = std::sync::Mutex::new(None);

/// The Suit's or the Board's box as last drawn highlighted: its colours (all it's in, and its own).
static OPTION_LIT_LOOK: std::sync::Mutex<Option<Cxform>> = std::sync::Mutex::new(None);

/// Whether this is the Suit's or the Board's box, highlighted.
fn option_box_lit(player: &Player, inst: &Instance, id: InstanceId) -> bool {
    if inst.name != "mcBacker" || inst.scale9.is_none() {
        return false;
    }
    let up = |i: &Instance| i.parent.and_then(|p| player.get(p));
    let clip = up(inst)
        .filter(|c| c.name == "mcBackerContainer")
        .and_then(up)
        .filter(|c| c.name == "mcCell")
        .and_then(up)
        .filter(|c| c.name == "mcCell")
        .and_then(up);
    clip.is_some_and(|c| matches!(c.name.as_str(), "clipInstance_0" | "clipInstance_1"))
        && timeline_section(player, id).as_deref() == Some("selected")
}

/// The Survival box's chance's height, of its title's.
const SURVIVAL_CHANCE_SIZE: f32 = 2.3;

/// A locked slot: the shade over it, and its lock's colour.
const LOCKED_SHADE: [f32; 3] = [0.07, 0.09, 0.11];
const LOCKED_ICON: [f32; 3] = [0.62, 0.66, 0.7];

/// The shop button highlighted: its edge's thickness and its strength, of the options' highlighted edge's.
const SHOP_LIT_THIN: f32 = 1.0;
const SHOP_LIT_FAINT: f32 = 1.0;

/// The options' box's plain picture's size (art pixels).
const OPTION_ART: (f32, f32) = (60.0, 60.0);

/// The highlighted box's picture (60 by 64 art pixels: its glowing edge 2 in from its top and bottom, an arrow at its
/// right end) in nine pieces round `r` (window pixels), `px` window pixels an art pixel: its corners and edges as
/// they are, its middle stretched; its right half its left half turned round (no arrow).
fn lit_box_mesh(r: RectF, px: f32, bitmap: crate::library::BitmapDef) -> Mesh {
    let (aw, ah) = (bitmap.size[0] as f32, bitmap.size[1] as f32);
    let (tw, th) = ((bitmap.rect[2] - bitmap.rect[0]) as f32, (bitmap.rect[3] - bitmap.rect[1]) as f32);
    let (ku, kv) = (tw / aw.max(1.0), th / ah.max(1.0));
    let cap = 21.5f32.min(r.width() / (2.0 * px)).min(r.height() / (2.0 * px));
    let mid_u = 25.5f32;
    let (top, bottom) = (r.y0 - 2.0 * px, r.y1 + (ah - 62.0) * px);
    let xs = [r.x0, r.x0 + cap * px, (r.x0 + r.x1) * 0.5, r.x1 - cap * px, r.x1];
    let us = [0.0, cap, mid_u, cap, 0.0];
    let ys = [top, top + cap * px, bottom - cap * px, bottom];
    let vs = [0.0, cap, ah - cap, ah];
    let mut m = Mesh::default();
    for (j, (&y, &v)) in ys.iter().zip(&vs).enumerate() {
        for (&x, &u) in xs.iter().zip(&us) {
            m.vertices.push([x, y]);
            m.paint.push([u * ku, v * kv]);
        }
        if j > 0 {
            let row = (j as u32 - 1) * 5;
            for i in 0..4u32 {
                let (a, b) = (row + i, row + i + 1);
                let (c, d) = (a + 5, b + 5);
                m.indices.extend([a, b, d, a, d, c]);
            }
        }
    }
    m
}

/// A plain option's box's highlighted picture: the part showing its plain picture and the matrix the highlighted one's
/// placed with, the shape in it and the highlighted picture's shape (from the box's own "selected" frames).
fn selected_art(
    lib: &Library,
    player: &Player,
    backer: InstanceId,
) -> Option<(InstanceId, Mat2d, InstanceId, CharRef, Cxform)> {
    use crate::library::FrameTag;
    let b = player.get(backer)?;
    let first_place = |tl: &crate::library::TimelineDef, frame: usize| {
        tl.frames.get(frame)?.tags.iter().find_map(|t| match t {
            FrameTag::Place(p) if p.character_id.is_some() => Some(p.clone()),
            _ => None,
        })
    };
    let (r, Character::Sprite(tl)) = lib.resolve(b.character?)? else { return None };
    let at = usize::from(tl.label_frame("selected")?.checked_sub(1)?);
    let place = first_place(tl, at)?;
    let sprite = CharRef { movie: r.movie, id: place.character_id? };
    let m = place.matrix.as_ref().map_or(Mat2d::IDENTITY, Mat2d::from_swf);
    // (its colours too: the highlighted picture's placed more solid than the plain one)
    let cx = place.color_transform.as_ref().map_or(Cxform::IDENTITY, Cxform::from_swf);
    let (sr, Character::Sprite(inner)) = lib.resolve(sprite)? else { return None };
    let shape = CharRef { movie: sr.movie, id: first_place(inner, 0)?.character_id? };
    let InstanceKind::Sprite(s) = &b.kind else { return None };
    let child = s.children.values().copied().next()?;
    let InstanceKind::Sprite(cs) = &player.get(child)?.kind else { return None };
    let grandchild = cs.children.values().copied().next()?;
    Some((child, m, grandchild, shape, cx))
}

thread_local! {
    /// The shop button highlighted: its box's highlighted picture in place of its plain one (see `selected_art`).
    #[allow(clippy::type_complexity)]
    static LIT_SWAP: std::cell::Cell<Option<(InstanceId, Mat2d, InstanceId, CharRef, Cxform)>> = const { std::cell::Cell::new(None) };
    /// A part drawn as a copy, with this matrix of its own (the shop button: a plain option's backing).
    static COPY_MATRIX: std::cell::Cell<Option<(InstanceId, Mat2d)>> = const { std::cell::Cell::new(None) };
}

pub fn set_shop_focus(on: bool) {
    SHOP_FOCUS.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn shop_focus() -> bool {
    SHOP_FOCUS.load(std::sync::atomic::Ordering::Relaxed)
}

fn shop_button() -> Option<ShopButton> {
    SHOP_BUTTON.lock().ok().and_then(|b| *b)
}

/// Whether the mouse (a point of the stage, twips) is on the shop button. While it has the highlight (`held`), a little
/// way past its edges too, so the mouse resting on its edge doesn't pass the highlight back and forth between it and
/// the option beside it.
pub fn shop_button_at(at: (f32, f32), held: bool) -> bool {
    let Some(ShopButton { rect: r, alpha, .. }) = shop_button() else { return false };
    let Some(stage) = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage)) else { return false };
    let (x, y) = stage.apply(at.0, at.1);
    let m = if held { (r.x1 - r.x0).min(r.y1 - r.y0) * 0.08 } else { 0.0 };
    alpha > 0.5 && RectF::new(r.x0 - m, r.y0 - m, r.x1 + m, r.y1 + m).contains(x, y)
}

/// The shop's window's item information to be drawn again (the options' menu's chosen option put right for it).
static INFO_REFRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_info_refresh() -> bool {
    INFO_REFRESH.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// The shop button left up (1) or down (2), for the menus to go on from (see `shop_menu_sync`).
static SHOP_LEAVE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// The shop button left by up (`true`) or down: the menus go on from there (Start Run above it, Gear under it).
pub fn leave_shop(up: bool) {
    SHOP_LEAVE.store(if up { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
}

/// Straight to an option (its index in the options' menu): from Start Run (`from_start`), or from another option or
/// the shop button.
pub fn go_to_option(index: i32, from_start: bool) {
    SHOP_LEAVE.store(if from_start { 20 } else { 10 } + index.clamp(0, 9), std::sync::atomic::Ordering::Relaxed);
}

/// The options' own highlight let go while the shop button has it (and while Start Run has it: none of the options
/// lit then), and taken back after; and, the shop button taken from Start Run (the mouse onto it), Start Run let go
/// first. Kept each frame, as the menus change it.
pub fn shop_menu_sync(cx: &mut crate::avm1::Ctx) {
    // (the Enhanced Menus mod off: nothing done)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    use crate::avm1::value::Value;
    static WAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let on = shop_focus();
    let was = WAS.swap(on, std::sync::atomic::Ordering::Relaxed);
    if !GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(root) = GEAR_ROOT.lock().ok().and_then(|r| *r) else { return };
    // (the highlighted option's item information (`mcSelectionPanelContainer`, beside it) not shown while the shop
    // button has the highlight: shown again as it was, after)
    {
        static HID: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
        if let Some(panel) = cx.player.child_by_name(root, "mcSelectionPanelContainer", true)
            && let Some(i) = cx.player.get_mut(panel)
        {
            if on {
                if HID.load(std::sync::atomic::Ordering::Relaxed) == 0 {
                    HID.store(if i.visible { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
                }
                i.visible = false;
            } else {
                if HID.swap(0, std::sync::atomic::Ordering::Relaxed) == 2 {
                    i.visible = true;
                }
            }
        }
    }
    let Some(view) = cx.player.get(root).and_then(|i| i.parent) else { return };
    let Some(menu) =
        cx.player.child_by_name(root, "mcSlots", true).and_then(|s| cx.player.child_by_name(s, "mcCategoryMenu", true))
    else {
        return;
    };
    let call = |cx: &mut crate::avm1::Ctx, on: &Value, name: &str, args: &[Value]| -> Value {
        match cx.get_method(on, name) {
            Ok((f, _)) if cx.is_function(&f) => cx.call_top(&f, on.clone(), args),
            _ => Value::Undefined,
        }
    };
    // (the shop's window up: the options' menu's chosen option one there is (the window's item information is drawn
    // as that option's, its "online required" note if it's none or the geotags'), its kind's; the information drawn
    // again then)
    if let Some((kind, _, _)) = shop_window() {
        let menu_obj = Value::Object(cx.object_for(menu));
        let index = call(cx, &menu_obj, "GetSelectedIndex", &[]);
        let data = call(cx, &menu_obj, "GetMenuDataAtIndex", &[index]);
        let available =
            matches!(data, Value::Object(_)) && cx.get_member(&data, "isAvailable").is_ok_and(|v| cx.to_bool(&v));
        if !available {
            let first = cx.get_member(&menu_obj, "mFirstVisibleItemIndex").map(|v| cx.to_number(&v)).unwrap_or(0.0);
            let first = if first.is_finite() { first.max(0.0) } else { 0.0 };
            let _ = cx.set_member(&menu_obj, "mSelectedCellIndex", Value::Number((kind as f64 - first).max(0.0)));
            INFO_REFRESH.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let view_obj = Value::Object(cx.object_for(view));
    // (off the shop button up or down: on from the Suit (up: Start Run) or the Board (down: Gear), as the screen's own
    // up and down go)
    let leave = SHOP_LEAVE.swap(0, std::sync::atomic::Ordering::Relaxed);
    if leave != 0 && !on {
        let menu_obj = Value::Object(cx.object_for(menu));
        match leave {
            1 | 2 => {
                let (index, step) = if leave == 1 { (0.0, "OnReadyUp") } else { (1.0, "OnReadyDown") };
                call(cx, &menu_obj, "SetSelectedIndex", &[Value::Number(index)]);
                call(cx, &view_obj, step, &[]);
            }
            // (straight to an option: from Start Run (down onto the options first), or from beside it)
            _ => {
                if leave >= 20 {
                    call(cx, &view_obj, "OnReadyDown", &[]);
                }
                call(cx, &menu_obj, "SetSelectedIndex", &[Value::Number(f64::from(leave % 10))]);
            }
        }
        // (back from the shop button onto an option: its highlight back, below, if choosing it didn't)
        if !(10..20).contains(&leave) {
            return;
        }
    }
    let start_chosen =
        |cx: &mut crate::avm1::Ctx| cx.get_member(&view_obj, "mAdvanceSelected").ok().is_some_and(|v| cx.to_bool(&v));
    // (onto the shop button from Start Run: Start Run let go, the options' menu back (its highlight shown); or Start
    // Run chosen by the screen as it finished coming up, the shop button highlighted already)
    if on && start_chosen(cx) {
        call(cx, &view_obj, "AdvanceSelected", &[Value::Bool(false)]);
    }
    let obj = Value::Object(cx.object_for(menu));
    let index = call(cx, &obj, "GetSelectedIndex", &[]);
    let cell = call(cx, &obj, "GetCellByIndex", &[index]);
    if !matches!(cell, Value::Object(_)) {
        return;
    }
    // (whether the chosen option is drawn highlighted: its box on its highlighted frames)
    let lit = cx.display_of(&cell).is_some_and(|c| {
        let mut stack = vec![(c, 0)];
        while let Some((at, depth)) = stack.pop() {
            let Some(i) = cx.player.get(at) else { continue };
            if i.name == "mcBacker" && i.scale9.is_some() {
                return timeline_section(cx.player, at).as_deref() == Some("selected");
            }
            if depth < 4
                && let InstanceKind::Sprite(s) = &i.kind
            {
                stack.extend(s.children.values().map(|&k| (k, depth + 1)));
            }
        }
        false
    });
    if lit && (on || start_chosen(cx)) {
        call(cx, &cell, "Unhighlight", &[]);
    } else if !on && was && !lit && !start_chosen(cx) {
        // (off the shop button back onto the options: the chosen one's highlight back; onto Start Run, not)
        call(cx, &cell, "Highlight", &[]);
    }
}

/// The event's tab (`mcIndicatorRoot` of dropselector.gfx, over the equipment screen) moved and sized so its box fills
/// `target` (window pixels): the whole tab moved and scaled together, by its box (its largest part that isn't its
/// title or a glow).
/// Start Run's box as drawn on the gear steps (window pixels): where the mouse finds it.
static START_DRAWN: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);

/// The event's tab's box as drawn (window pixels).
static EVENT_TAB_DRAWN: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);

/// The event's tab as last found (`mcIndicatorRoot` of dropselector.gfx).
static TAB: std::sync::Mutex<Option<InstanceId>> = std::sync::Mutex::new(None);
/// The tab's parts' colours as last drawn while Start Run wasn't highlighted.
static TAB_LOOK: std::sync::Mutex<Vec<(InstanceId, Cxform)>> = std::sync::Mutex::new(Vec::new());

/// A part of the event's tab: its colours as they are while Start Run isn't highlighted, kept while it is (the tab
/// lights with Start Run: beside it now, it reads as the tab chosen).
fn event_tab_look(player: &Player, id: InstanceId, inst: &Instance) -> Option<Cxform> {
    if !GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let tab = TAB.lock().ok().and_then(|t| *t)?;
    let mut at = Some(id);
    let mut n = 0;
    loop {
        let a = at?;
        if a == tab {
            break;
        }
        n += 1;
        if n > 8 {
            return None;
        }
        at = player.get(a).and_then(|i| i.parent);
    }
    let mut look = TAB_LOOK.lock().ok()?;
    if START_RUN_LIT.load(std::sync::atomic::Ordering::Relaxed) {
        return look.iter().find(|e| e.0 == id).map(|e| e.1);
    }
    match look.iter_mut().find(|e| e.0 == id) {
        Some(e) => e.1 = inst.cxform,
        None => {
            if look.len() > 256 {
                look.clear();
            }
            look.push((id, inst.cxform));
        }
    }
    None
}

/// The event tab's box on the gear steps, as laid out this frame: where its picture goes (the drawing's pixels: as an
/// option's picture, room and all, as tall as Start Run's, from a gap right of it to the options' right end), and a
/// plain option's backing to draw there (and the drawing's scale where it is).
#[allow(clippy::type_complexity)]
static EVENT_BACKING: std::sync::Mutex<Option<(RectF, Option<(InstanceId, f32)>)>> = std::sync::Mutex::new(None);
/// How much taller Start Run's box is laid out highlighted than plain (128 pixels to 121, read off the screen).
const START_LIT_TALLER: f32 = 1.058;
/// The event tab's box on the gear steps: its fill (the options' boxes' see-through blue inside their edge) and its edge
/// (their border's colour), as read off the screen.
const EVENT_BOX_FILL: [f32; 4] = [24.0 / 255.0, 60.0 / 255.0, 78.0 / 255.0, 0.65];
const EVENT_BOX_EDGE: [f32; 4] = [42.0 / 255.0, 84.0 / 255.0, 92.0 / 255.0, 1.0];

/// A port addition: a part of the event tab's panel on the gear steps (directly in it): its glowing border (true: any
/// of its `mcPanelGlow…`) or its fill (false: its `mcPanelFill…`).
fn event_tab_panel(inst: &Instance) -> Option<bool> {
    if !GEAR_STEPS_UP.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let glow = inst.name.starts_with("mcPanelGlow");
    if !glow && !inst.name.starts_with("mcPanelFill") {
        return None;
    }
    let tab = TAB.lock().ok().and_then(|t| *t)?;
    (inst.parent == Some(tab)).then_some(glow)
}

/// The room round an option's box seen, each side, within its picture (its height's: half the gap between them).
const OPTION_ROOM: f32 = 0.036;

/// How much of the event tab's panel each side is room round the box seen (its width's, its height's).
const EVENT_TAB_INSET: (f32, f32) = (0.0736, 0.18);

fn event_tab_beside(
    lib: &Library,
    player: &Player,
    win: &dyn Fn(InstanceId) -> Option<RectF>,
    kids: &dyn Fn(InstanceId) -> Vec<InstanceId>,
    target: RectF,
    moved: &mut Vec<(InstanceId, f32, f32, f32, f32)>,
) {
    let is_tab = |id: InstanceId| {
        player.get(id).is_some_and(|i| {
            i.name == "mcIndicatorRoot" && lib.movie(i.movie).path.to_ascii_lowercase().ends_with("dropselector.gfx")
        })
    };
    let Ok(mut kept) = TAB.lock() else { return };
    if kept.is_none_or(|t| !is_tab(t)) {
        *kept = None;
        let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
        while let Some((id, depth)) = stack.pop() {
            if is_tab(id) {
                *kept = Some(id);
                break;
            }
            if depth < 16
                && let Some(InstanceKind::Sprite(s)) = player.get(id).map(|i| &i.kind)
            {
                stack.extend(s.children.values().map(|&c| (c, depth + 1)));
            }
        }
    }
    let Some(tab) = *kept else { return };
    // (shown: it and all it's in)
    let mut at = Some(tab);
    while let Some(i) = at.and_then(|a| player.get(a)) {
        if !i.visible || i.cxform.mult[3] <= 0.01 {
            return;
        }
        at = i.parent;
    }
    let Some(whole) = win(tab) else { return };
    let glowy = |n: &str| {
        let n = n.to_ascii_lowercase();
        n.contains("glow") || n.contains("vapor") || n.contains("shadow") || n.contains("title") || n.contains("txt")
    };
    let area = |b: &RectF| (b.x1 - b.x0) * (b.y1 - b.y0);
    let panel =
        kids(tab).into_iter().find(|&k| player.get(k).is_some_and(|i| i.visible && i.name.starts_with("mcPanelFill")));
    let tab_box = panel
        .into_iter()
        .chain(kids(tab))
        .filter(|&k| player.get(k).is_some_and(|i| i.visible && !glowy(&i.name)))
        .filter_map(win)
        .enumerate()
        .max_by(|(i, a), (j, b)| {
            // (the panel's own box first, if it's there; else the largest part)
            let first = |k: &usize| panel.is_some() && *k == 0;
            first(i).cmp(&first(j)).then(area(a).total_cmp(&area(b)))
        })
        .map_or(whole, |(_, b)| b);
    let (bw, bh) = (tab_box.x1 - tab_box.x0, tab_box.y1 - tab_box.y0);
    if bw < 2.0 || bh < 2.0 || target.width() < 2.0 {
        return;
    }
    // (its panel's picture has room round the box it shows, for its glow: the box seen is that much smaller (read off
    // the screen), so the panel's made that much larger than the target, the box seen just filling it)
    if let Ok(mut d) = EVENT_TAB_DRAWN.lock() {
        *d = Some(target);
    }
    let (ix, iy) = (EVENT_TAB_INSET.0, EVENT_TAB_INSET.1);
    let grow_x = target.width() * ix / (1.0 - 2.0 * ix);
    let grow_y = target.height() * iy / (1.0 - 2.0 * iy);
    let target = RectF::new(target.x0 - grow_x, target.y0 - grow_y, target.x1 + grow_x, target.y1 + grow_y);
    let (kx, ky) = (target.width() / bw, target.height() / bh);
    // (scaled about its own top left corner and moved: its box's corner onto the target's)
    let dx = target.x0 - kx * tab_box.x0 - whole.x0 * (1.0 - kx);
    let dy = target.y0 - ky * tab_box.y0 - whole.y0 * (1.0 - ky);
    moved.push((tab, dx, dy, kx, ky));
    // (its words and pictures not stretched with it: each scaled as much both ways (the less of the two, so they fit),
    // its words kept at their left, its pictures where they were in the box; each kept at its height's middle)
    let k = kx.min(ky);
    for kid in kids(tab) {
        let Some(i) = player.get(kid) else { continue };
        if i.name.starts_with("mcPanel") || !i.visible {
            continue;
        }
        let Some(b) = win(kid) else { continue };
        let (w, h) = (b.width() * kx, b.height() * ky);
        let words = matches!(i.name.as_str(), "mcTitle" | "mcDetails" | "mcGearRestriction" | "mcRecommendation");
        let dx = if words { 0.0 } else { (w - b.width() * k) * 0.5 };
        let dy = (h - b.height() * k) * 0.5;
        moved.push((kid, dx, dy, k / kx, k / ky));
    }
    // (noted once a size, to see what's there)
    static NOTED: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
    let key = (whole.x0.round() as i32, whole.width().round() as i32);
    if let Ok(mut n) = NOTED.lock()
        && *n != Some(key)
    {
        *n = Some(key);
        let parts: Vec<String> = kids(tab)
            .into_iter()
            .filter_map(|k| {
                let i = player.get(k)?;
                let b = win(k)?;
                Some(format!("{} {:.0},{:.0}..{:.0},{:.0} vis {}", i.name, b.x0, b.y0, b.x1, b.y1, i.visible))
            })
            .collect();
        let line = format!(
            "event tab: whole {:.0},{:.0}..{:.0},{:.0}, box {:.0},{:.0}..{:.0},{:.0}, to {:.0},{:.0}..{:.0},{:.0}; parts: {}",
            whole.x0,
            whole.y0,
            whole.x1,
            whole.y1,
            tab_box.x0,
            tab_box.y0,
            tab_box.x1,
            tab_box.y1,
            target.x0,
            target.y0,
            target.x1,
            target.y1,
            parts.join("; ")
        );
        if let Ok(mut l) = EVENT_TAB_NOTE.lock() {
            *l = Some(line);
        }
    }
}

/// The event tab's parts as found (for the log).
static EVENT_TAB_NOTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn take_event_tab_note() -> Option<String> {
    EVENT_TAB_NOTE.lock().ok()?.take()
}

/// The shop button's colours: its coins, plain and highlighted.
/// The options' backing turned orange: its blues to oranges (its light edges to a light orange).
/// (the box's picture is in its own teal: its red, low, made the most of; its green kept partly; its blue taken out)
// (now the options' own blue: drawn as they are)
const SHOP_TINT_MULT: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const SHOP_TINT_ADD: [f32; 4] = [0.0, 0.0, 0.0, 0.0];

/// The Suit or Board option's title as last drawn, plain and highlighted: its colour, and its glow's (if it has one).
#[allow(clippy::type_complexity)]
static TITLE_LOOK: std::sync::Mutex<[Option<([f32; 4], Option<[f32; 4]>)>; 2]> = std::sync::Mutex::new([None, None]);

/// Whether this is the Suit or Board option's title, and if so whether that option is highlighted.
fn suit_title_lit(player: &Player, inst: &Instance) -> Option<bool> {
    if inst.name != "mcTitle" {
        return None;
    }
    let cell = player.get(inst.parent?)?;
    let outer = player.get(cell.parent?)?;
    let clip = player.get(outer.parent?)?;
    if cell.name != "mcCell"
        || outer.name != "mcCell"
        || !matches!(clip.name.as_str(), "clipInstance_0" | "clipInstance_1")
    {
        return None;
    }
    let InstanceKind::Sprite(c) = &cell.kind else { return None };
    let container =
        c.children.values().copied().find(|&k| player.get(k).is_some_and(|i| i.name == "mcBackerContainer"))?;
    let InstanceKind::Sprite(bc) = &player.get(container)?.kind else { return None };
    let backer = bc.children.values().copied().find(|&k| player.get(k).is_some_and(|i| i.name == "mcBacker"))?;
    Some(timeline_section(player, backer).is_some_and(|s| s == "selected"))
}

/// The title's colours as drawn: its letters' (the last drawn), and a glow's (drawn under them, in another colour).
fn note_title_look(lit: bool, drawn: &[Command]) {
    let colours: Vec<[f32; 4]> = drawn
        .iter()
        .filter_map(|c| match c {
            Command::Draw(DrawItem { paint: Paint::Glyph { color, .. } | Paint::Solid(color), cxform, .. }) => {
                Some(cxform.apply(*color))
            }
            _ => None,
        })
        .collect();
    let Some(&text) = colours.last() else { return };
    let glow = colours
        .first()
        .copied()
        .filter(|g| (0..3).any(|k| (g[k] - text[k]).abs() > 0.04) || (g[3] - text[3]).abs() > 0.04);
    if let Ok(mut t) = TITLE_LOOK.lock() {
        t[usize::from(lit)] = Some((text, glow));
    }
}

/// The Suit or Board option's title's letters' size as last drawn (window pixels), and their font: the shop button's
/// word in it, as big.
static TITLE_SIZE: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
static TITLE_FONT: std::sync::Mutex<Option<Arc<Font>>> = std::sync::Mutex::new(None);

/// The title's (`title`, drawn under `xf`) text field (searched for a few levels down) and its matrix to the window.
fn title_field(player: &Player, id: InstanceId, m: Mat2d, depth: u32) -> Option<(&crate::display::TextState, Mat2d)> {
    let i = player.get(id)?;
    let m = m.mul(&i.matrix);
    match &i.kind {
        InstanceKind::EditText(e) if !e.layout.glyphs.is_empty() => Some((e, m)),
        InstanceKind::Sprite(s) if depth > 0 => s.children.values().find_map(|&k| title_field(player, k, m, depth - 1)),
        _ => None,
    }
}

/// The title's (`title`, drawn under `xf`) letters' size: its text field's first glyph's, as drawn.
fn note_title_size(player: &Player, title: InstanceId, xf: &Mat2d) {
    let Some((e, m)) = title_field(player, title, *xf, 4) else { return };
    let Some(g) = e.layout.glyphs.first() else { return };
    let size = g.scale * crate::text::em_units(&g.font) * m.y_scale();
    if size.is_finite()
        && size > 1.0
        && let Ok(mut z) = TITLE_SIZE.lock()
    {
        *z = Some(size);
    }
    if let Ok(mut f) = TITLE_FONT.lock()
        && f.as_ref().is_none_or(|f| !Arc::ptr_eq(f, &g.font))
    {
        *f = Some(g.font.clone());
    }
}

/// The Board option's title's letters' height as drawn (window pixels, its top to its foot: "Board" has an ascender and
/// no descender), and the shop button's word's size made larger or smaller by this to match it.
static TITLE_INK_H: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
static SHOP_LABEL_K: std::sync::Mutex<f32> = std::sync::Mutex::new(1.0);

/// The draws' bounds' top and bottom (window pixels).
fn drawn_span(drawn: &[Command]) -> Option<(f32, f32)> {
    let mut span: Option<(f32, f32)> = None;
    for c in drawn {
        if let Command::Draw(d) = c {
            for v in &d.mesh.vertices {
                let (_, y) = d.transform.apply(v[0], v[1]);
                span = Some(span.map_or((y, y), |(a, b)| (a.min(y), b.max(y))));
            }
        }
    }
    span
}

/// A plain title with an ascender and no descender ("Board"): its letters' height as drawn.
fn note_title_ink(player: &Player, title: InstanceId, lit: bool, drawn: &[Command]) {
    if lit {
        return;
    }
    let Some((e, _)) = title_field(player, title, Mat2d::IDENTITY, 4) else { return };
    let text = e.source.clone();
    let plain: String = text.chars().filter(|c| c.is_alphabetic()).collect();
    if plain.is_empty()
        || !plain.chars().any(|c| matches!(c, 'b' | 'd' | 'h' | 'k' | 'l'))
        || plain.chars().any(|c| matches!(c, 'g' | 'j' | 'p' | 'q' | 'y'))
    {
        return;
    }
    if let Some((top, bottom)) = drawn_span(drawn)
        && bottom - top > 2.0
        && let Ok(mut h) = TITLE_INK_H.lock()
    {
        *h = Some(bottom - top);
    }
}

/// The shop button's colours from the options' (the same: it's in their blue).
fn shop_orange_of(c: [f32; 4]) -> [f32; 4] {
    // (the shop button now in the options' own blue: their titles' colours as they are)
    c
}

/// The box's nine pieces for the shop button: its picture's grid runs below it (the options are never drawn taller), so
/// for the button its top and bottom corners are kept as its sides' are.
fn copied_grid(id: InstanceId, grid: RectF, bounds: RectF) -> RectF {
    let copied = COPY_MATRIX.with(|c| c.get()).is_some_and(|c| c.0 == id);
    if !copied || bounds.is_empty() || (grid.y0 > bounds.y0 && grid.y1 < bounds.y1 && grid.y1 > grid.y0) {
        return grid;
    }
    let cap = (grid.x0 - bounds.x0).clamp(1.0, (bounds.y1 - bounds.y0) * 0.45);
    RectF { y0: bounds.y0 + cap, y1: bounds.y1 - cap, ..grid }
}

/// A filled ellipse.
fn ellipse_fill(cx: f32, cy: f32, rx: f32, ry: f32) -> Mesh {
    const N: u32 = 72;
    let mut m = Mesh::default();
    m.vertices.push([cx, cy]);
    for k in 0..N {
        let t = k as f32 / N as f32 * std::f32::consts::TAU;
        m.vertices.push([cx + rx * t.cos(), cy + ry * t.sin()]);
    }
    for k in 0..N {
        m.indices.extend([0, 1 + k, 1 + (k + 1) % N]);
    }
    m
}

/// A coin's edge seen from above: the band between its front's curve (an ellipse's lower half, its middle at `top`)
/// and the same curve `h` lower.
fn coin_band(m: &mut Mesh, cx: f32, top: f32, rx: f32, ry: f32, h: f32) {
    const N: u32 = 48;
    let base = m.vertices.len() as u32;
    for k in 0..=N {
        let t = k as f32 / N as f32 * std::f32::consts::PI;
        let (x, y) = (cx + rx * t.cos(), top + ry * t.sin());
        m.vertices.push([x, y]);
        m.vertices.push([x, y + h]);
    }
    for k in 0..N {
        let (a, b) = (base + 2 * k, base + 2 * k + 2);
        m.indices.extend([a, b, a + 1, b, b + 1, a + 1]);
    }
}

impl Renderer {
    /// The event tab's box on the gear steps: the options' see-through blue, edged as their boxes are (their thin
    /// border, not their inner glow), where its box is seen (an option's picture's room in from where it's laid out),
    /// as shown as the tab (`alpha`).
    fn draw_event_backing(&mut self, _lib: &Library, _player: &Player, alpha: f32, out: &mut Vec<Command>) {
        let Some((pic, _)) = EVENT_BACKING.lock().ok().and_then(|b| *b) else { return };
        if alpha <= 0.001 || pic.width() < 8.0 || pic.height() < 8.0 {
            return;
        }
        // (as Start Run's box is seen plain, and the options': an option's picture's room in from where it's laid out)
        let room = pic.height() * OPTION_ROOM;
        let r = RectF::new(pic.x0 + room, pic.y0 + room, pic.x1 - room, pic.y1 - room);
        // (its edge as thick as the options' (2 pixels on a box 118 tall))
        let t = (r.height() * 2.0 / 118.0).max(1.0);
        let quad = |m: &mut Mesh, x0: f32, y0: f32, x1: f32, y1: f32| {
            let n = m.vertices.len() as u32;
            m.vertices.extend([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
            m.indices.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
        };
        let mut fill = Mesh::default();
        quad(&mut fill, r.x0 + t, r.y0 + t, r.x1 - t, r.y1 - t);
        let mut edge = Mesh::default();
        quad(&mut edge, r.x0, r.y0, r.x1, r.y0 + t);
        quad(&mut edge, r.x0, r.y1 - t, r.x1, r.y1);
        quad(&mut edge, r.x0, r.y0 + t, r.x0 + t, r.y1 - t);
        quad(&mut edge, r.x1 - t, r.y0 + t, r.x1, r.y1 - t);
        for (mesh, [cr, cg, cb, ca]) in [(fill, EVENT_BOX_FILL), (edge, EVENT_BOX_EDGE)] {
            out.push(Command::Draw(DrawItem {
                mesh: Arc::new(mesh),
                paint: Paint::Solid([cr, cg, cb, ca * alpha]),
                transform: Mat2d::IDENTITY,
                cxform: Cxform::IDENTITY,
                blend: BlendMode::Normal,
            }));
        }
    }

    /// The shop button: a plain option's own backing drawn there, in orange (under the options, so the options'
    /// highlight is over it as over them); or its coins on it (over them).
    fn draw_shop_button(&mut self, lib: &Library, player: &Player, coins_only: bool, out: &mut Vec<Command>) {
        let Some(ShopButton { rect: r, alpha, backing }) = shop_button() else { return };
        if alpha <= 0.001 || r.width() < 4.0 || r.height() < 4.0 {
            return;
        }
        let lit = shop_focus();
        if let Some((part, scale)) = backing.filter(|_| !coins_only)
            && scale > 0.0
        {
            let lb = player.local_bounds(lib, part);
            if !lb.is_empty() && lb.width() > 0.0 && lb.height() > 0.0 {
                // (its own matrix the size of the button, in the drawing's scale where it is: drawn in nine pieces,
                // its edges as thin as the options')
                let m = Mat2d::translate(r.x0 / scale, r.y0 / scale)
                    .mul(&Mat2d::scale(r.width() / (scale * lb.width()), r.height() / (scale * lb.height())))
                    .mul(&Mat2d::translate(-lb.x0, -lb.y0));
                COPY_MATRIX.with(|c| c.set(Some((part, m))));
                let [mr, mg, mb, _] = SHOP_TINT_MULT;
                let mut tint = Cxform { mult: [mr, mg, mb, alpha], add: SHOP_TINT_ADD };
                // (highlighted: as bright as the options are highlighted)
                if lit && let Some(seen) = OPTION_LIT_LOOK.lock().ok().and_then(|l| *l) {
                    tint = Cxform {
                        mult: [seen.mult[0], seen.mult[1], seen.mult[2], seen.mult[3].min(1.0) * alpha],
                        add: seen.add,
                    };
                }
                let inh = Inherited {
                    xf: Mat2d::scale(scale, scale),
                    cx: tint,
                    blend: BlendMode::Normal,
                    mask: false,
                    slice: None,
                };
                // (highlighted: its box's highlighted picture (its glowing edge), as the options have it; that picture's
                // right end an arrow, so its left half drawn, and that half turned round for its right half)
                let swap = if lit { selected_art(lib, player, part) } else { None };
                // (drawn as nine pieces of its picture here: its edges as thin as the options', at their scale)
                let art = swap.and_then(|sw| {
                    let bitmap = match lib.resolve(CharRef { movie: sw.3.movie, id: sw.3.id.checked_sub(1)? })? {
                        (_, Character::Bitmap(b)) => *b,
                        _ => return None,
                    };
                    Some((bitmap, sw.4))
                });
                if let Some((bitmap, place_cx)) = art {
                    // (art pixels to window pixels: the plain box's picture is 60 art pixels tall)
                    // (square (no arrow), so it's made softer than the options' to read as theirs, not a slot's: its
                    // edge and glow thinner, fainter)
                    let px = scale * lb.height() / OPTION_ART.1 * SHOP_LIT_THIN;
                    let mut cx = tint.concat(&place_cx);
                    cx.mult[3] *= SHOP_LIT_FAINT;
                    out.push(Command::Draw(DrawItem {
                        mesh: Arc::new(lit_box_mesh(r, px, bitmap)),
                        paint: Paint::Bitmap { bitmap, matrix: Mat2d::IDENTITY, repeat: false, smooth: true },
                        transform: Mat2d::IDENTITY,
                        cxform: cx,
                        blend: BlendMode::Normal,
                    }));
                }
                match swap.filter(|_| art.is_none()) {
                    Some(swap) => {
                        LIT_SWAP.with(|c| c.set(Some(swap)));
                        let mid = (r.x0 + r.x1) * 0.5;
                        let half = |x0: f32, x1: f32| {
                            Command::Draw(DrawItem {
                                mesh: Arc::new(Mesh {
                                    vertices: vec![
                                        [x0, r.y0 - 8.0],
                                        [x1, r.y0 - 8.0],
                                        [x1, r.y1 + 8.0],
                                        [x0, r.y1 + 8.0],
                                    ],
                                    indices: vec![0, 1, 2, 0, 2, 3],
                                    paint: Vec::new(),
                                }),
                                paint: Paint::Solid([1.0; 4]),
                                transform: Mat2d::IDENTITY,
                                cxform: Cxform::IDENTITY,
                                blend: BlendMode::Normal,
                            })
                        };
                        let left = half(r.x0 - 8.0, mid);
                        out.extend([Command::MaskBegin, left.clone(), Command::MaskEnd]);
                        self.instance(lib, player, part, inh, out);
                        out.extend([Command::MaskPopBegin, left, Command::MaskPopEnd]);
                        let right = half(mid, r.x1 + 8.0);
                        let turned = Mat2d { a: -1.0, b: 0.0, c: 0.0, d: 1.0, tx: 2.0 * mid, ty: 0.0 };
                        out.extend([Command::MaskBegin, right.clone(), Command::MaskEnd]);
                        self.instance(lib, player, part, Inherited { xf: turned.mul(&inh.xf), ..inh }, out);
                        out.extend([Command::MaskPopBegin, right, Command::MaskPopEnd]);
                        LIT_SWAP.with(|c| c.set(None));
                    }
                    None if art.is_none() => self.instance(lib, player, part, inh, out),
                    None => {}
                }
                COPY_MATRIX.with(|c| c.set(None));
            }
        }
        if !coins_only {
            return;
        }
        // (the options' locked slots: greyed, a lock on each)
        let locked = LOCKED_RECTS.lock().map(|l| l.clone()).unwrap_or_default();
        let lock = lock_image(lib);
        for b in locked {
            let inset = b.height() * 0.04;
            let g = RectF::new(b.x0 + inset, b.y0 + inset, b.x1 - inset, b.y1 - inset);
            let quad = |r: RectF| Mesh {
                vertices: vec![[r.x0, r.y0], [r.x1, r.y0], [r.x1, r.y1], [r.x0, r.y1]],
                indices: vec![0, 1, 2, 0, 2, 3],
                paint: Vec::new(),
            };
            solid(out, quad(g), LOCKED_SHADE, alpha * 0.72);
            if let Some(image) = lock {
                let size = b.height().min(b.width()) * 0.5;
                let (cx, cy) = ((b.x0 + b.x1) * 0.5, (b.y0 + b.y1) * 0.5);
                let r = RectF::new(cx - size * 0.5, cy - size * 0.5, cx + size * 0.5, cy + size * 0.5);
                out.push(Command::Draw(DrawItem {
                    mesh: Arc::new(quad(r)),
                    paint: Paint::Bitmap {
                        bitmap: crate::library::BitmapDef::of_rect(image, [0, 0, LOCK_PX, LOCK_PX]),
                        matrix: Mat2d::translate(r.x0, r.y0)
                            .mul(&Mat2d::scale(size / LOCK_PX as f32, size / LOCK_PX as f32)),
                        repeat: false,
                        smooth: true,
                    },
                    transform: Mat2d::IDENTITY,
                    cxform: Cxform {
                        mult: [LOCKED_ICON[0], LOCKED_ICON[1], LOCKED_ICON[2], alpha * 0.9],
                        add: [0.0; 4],
                    },
                    blend: BlendMode::Normal,
                }));
            }
        }
        // (the coins: a flat stack of three, filled like the options' titles' letters, coloured as the Suit and Board
        // options' titles are, plain or highlighted, turned yellow orange; highlighted, a soft light behind them as
        // their titles' glow)
        let seen = TITLE_LOOK.lock().ok().and_then(|t| t[usize::from(lit)]);
        let (text, glow) = seen.unwrap_or(if lit {
            ([0.86, 0.96, 1.0, 1.0], Some([0.25, 0.7, 1.0, 0.9]))
        } else {
            ([0.62, 0.8, 0.9, 0.9], None)
        });
        // (the coins and "Shop" under them, the two in the box's middle together; its word as big as the Suit and Board
        // options' titles, if seen (else a fifth of the box), the coins as big as leaves room for it)
        let label_size = TITLE_SIZE
            .lock()
            .ok()
            .and_then(|z| *z)
            .map_or(r.height().min(r.width()) * SHOP_LABEL_SIZE, |z| z * SHOP_LABEL_K.lock().map_or(1.0, |k| *k))
            .min(r.height() * 0.6);
        let size = r.width().min(r.height()) * 0.36;
        let size = size.min(((r.height() * 0.84 - label_size) / SHOP_ICON_H).max(size * 0.5));
        let (rx, ry, band, gap) = (size * 0.46, size * 0.15, size * 0.19, size * 0.065);
        let tall = 2.0 * ry + 3.0 * (band + gap);
        let label_gap = label_size * 0.2;
        let icon_h = SHOP_ICON_H * size;
        let group = icon_h + label_gap + label_size * 0.78;
        let cx = (r.x0 + r.x1) * 0.5;
        let cy = (r.y0 + r.y1) * 0.5 - group * 0.5 + icon_h * 0.5;
        let face = cy - tall * 0.5 + ry;
        let images = shop_icon_images(lib);
        {
            let t = shop_orange_of(text);
            let halo = glow.filter(|_| lit).map(shop_orange_of);
            let baseline = cy + icon_h * 0.5 + label_gap + label_size * 0.78;
            self.shop_label(
                lib,
                cx,
                baseline,
                label_size,
                [t[0], t[1], t[2], alpha * t[3]],
                halo.map(|g| [g[0], g[1], g[2], alpha * g[3]]),
                out,
            );
        }
        if lit
            && let Some(g) = glow
            && let Some((_, glow_image)) = images
        {
            // (a soft light round the coins' own shape, as the titles glow round their letters)
            let g = shop_orange_of(g);
            let pad = SHOP_GLOW_PAD * size;
            let (w, h) = (SHOP_ICON_W * size + 2.0 * pad, SHOP_ICON_H * size + 2.0 * pad);
            let (x0, y0) = (cx - w * 0.5, cy - h * 0.5);
            let (iw, ih) = (SHOP_GLOW_PX.0 as f32, SHOP_GLOW_PX.1 as f32);
            out.push(Command::Draw(DrawItem {
                mesh: Arc::new(Mesh {
                    vertices: vec![[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]],
                    indices: vec![0, 1, 2, 0, 2, 3],
                    paint: Vec::new(),
                }),
                paint: Paint::Bitmap {
                    bitmap: crate::library::BitmapDef::of_rect(glow_image, [0, 0, SHOP_GLOW_PX.0, SHOP_GLOW_PX.1]),
                    matrix: Mat2d::translate(x0, y0).mul(&Mat2d::scale(w / iw, h / ih)),
                    repeat: false,
                    smooth: true,
                },
                transform: Mat2d::IDENTITY,
                cxform: Cxform { mult: [g[0], g[1], g[2], alpha * g[3] * SHOP_GLOW_STRENGTH], add: [0.0; 4] },
                blend: BlendMode::Normal,
            }));
        } else if lit && let Some(g) = glow {
            let g = shop_orange_of(g);
            let (gx, gy) = (rx * 1.85, tall * 0.85);
            let paint = shape::GradientPaint {
                kind: shape::GradientKind::Radial,
                matrix: Mat2d::translate(cx, cy).mul(&Mat2d::scale(gx / 16384.0, gy / 16384.0)),
                spread: 0,
                interpolation: 0,
                stops: vec![
                    (0.0, [g[0], g[1], g[2], alpha * g[3] * 0.42]),
                    (0.45, [g[0], g[1], g[2], alpha * g[3] * 0.22]),
                    (1.0, [g[0], g[1], g[2], 0.0]),
                ],
            };
            out.push(Command::Draw(DrawItem {
                mesh: Arc::new(ellipse_fill(cx, cy, gx, gy)),
                paint: Paint::Gradient(Arc::new(paint)),
                transform: Mat2d::IDENTITY,
                cxform: Cxform::IDENTITY,
                blend: BlendMode::Normal,
            }));
        }
        let t = shop_orange_of(text);
        // (the coins as a picture, drawn smooth: its letters' colour on it)
        if let Some((image, _)) = images {
            let (w, h) = (SHOP_ICON_W * size, SHOP_ICON_H * size);
            let (x0, y0) = (cx - w * 0.5, cy - h * 0.5);
            let (iw, ih) = (SHOP_ICON_PX.0 as f32, SHOP_ICON_PX.1 as f32);
            let mesh = Mesh {
                vertices: vec![[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]],
                indices: vec![0, 1, 2, 0, 2, 3],
                paint: Vec::new(),
            };
            out.push(Command::Draw(DrawItem {
                mesh: Arc::new(mesh),
                paint: Paint::Bitmap {
                    bitmap: crate::library::BitmapDef::of_rect(image, [0, 0, SHOP_ICON_PX.0, SHOP_ICON_PX.1]),
                    matrix: Mat2d::translate(x0, y0).mul(&Mat2d::scale(w / iw, h / ih)),
                    repeat: false,
                    smooth: true,
                },
                transform: Mat2d::IDENTITY,
                cxform: Cxform { mult: [t[0], t[1], t[2], alpha * t[3]], add: [0.0; 4] },
                blend: BlendMode::Normal,
            }));
            return;
        }
        let mut coins = ellipse_fill(cx, face, rx, ry);
        for k in 0..3 {
            let top = face + gap + k as f32 * (band + gap);
            coin_band(&mut coins, cx, top, rx, ry, band);
        }
        solid(out, coins, [t[0], t[1], t[2]], alpha * t[3]);
    }
}

/// The shop button's word ("Shop", under its coins): its size (of the button's height).
const SHOP_LABEL_SIZE: f32 = 0.22;

/// A port addition: the controller's camera prompts under the 3-D rider (the gear steps, a controller in use): what
/// the right stick, the left bumper held and the triggers do to the view, in the controller's own buttons' pictures.
/// Those pictures in the library (the Xbox's, then the PlayStation's, as `CAMERA_ICON_NAMES` has them).
static CAMERA_ICONS: std::sync::Mutex<Vec<(crate::library::ImageId, usize)>> = std::sync::Mutex::new(Vec::new());
const CAMERA_ICON_NAMES: [&str; 8] = [
    "button_xbox_rs",
    "button_xbox_lb",
    "button_xbox_lt",
    "button_xbox_rt",
    "button_ps3_r",
    "button_ps3_l1",
    "button_ps3_l2",
    "button_ps3_r2",
];

/// The camera prompts' rows: pictures (which of a controller's four) and words.
enum CameraPrompt {
    Icon(usize),
    Word(&'static str),
    Gap,
}
const CAMERA_PROMPTS: [&[CameraPrompt]; 2] = [
    &[
        CameraPrompt::Icon(0),
        CameraPrompt::Word("Move Camera"),
        CameraPrompt::Gap,
        CameraPrompt::Icon(2),
        CameraPrompt::Icon(3),
        CameraPrompt::Word("Zoom"),
    ],
    &[CameraPrompt::Icon(1), CameraPrompt::Word("(Hold) +"), CameraPrompt::Icon(0), CameraPrompt::Word("Pan")],
];

fn ensure_camera_icons(lib: &mut Library) {
    let Ok(mut kept) = CAMERA_ICONS.lock() else { return };
    if kept.len() == CAMERA_ICON_NAMES.len()
        && kept.iter().all(|&(id, key)| lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key))
    {
        return;
    }
    kept.clear();
    for name in CAMERA_ICON_NAMES {
        let Some(img) = zacksly_icon(name) else { return };
        // (about twice as big as it's drawn: smooth, not jagged)
        let img = resized(&img, (img.width / 2).max(1), (img.height / 2).max(1));
        let id = lib.insert_image(img);
        kept.push((id, Arc::as_ptr(&lib.images()[id]) as usize));
    }
}

impl Renderer {
    /// The camera prompts, under the rider's view's frame (`rect`, window pixels).
    fn camera_prompts(&mut self, lib: &Library, rect: [f32; 4], alpha: f32, out: &mut Vec<Command>) {
        if !ssx_core::pad_style::in_use() || alpha <= 0.01 {
            return;
        }
        let Some(icons) = CAMERA_ICONS.lock().ok().filter(|k| k.len() == CAMERA_ICON_NAMES.len()).map(|k| {
            let from = if playstation_prompts() { 4 } else { 0 };
            [0, 1, 2, 3].map(|i| k[from + i])
        }) else {
            return;
        };
        let size_of = |i: usize| {
            lib.images().get(icons[i].0).filter(|p| Arc::as_ptr(p) as usize == icons[i].1).map(|p| (p.width, p.height))
        };
        let Some(sizes) = (0..4).map(size_of).collect::<Option<Vec<_>>>() else { return };
        let mut kept: Vec<Arc<Font>> = TITLE_FONT.lock().ok().and_then(|f| f.clone()).into_iter().collect();
        kept.extend(PERK_FONT.lock().map(|f| f.clone()).unwrap_or_default());
        kept.extend(lib.fallback_fonts().iter().cloned());
        if kept.is_empty() {
            return;
        }
        let fonts = PerkFonts(kept);
        let height = FRAME_SIZE.lock().ok().and_then(|f| *f).map_or(720.0, |f| f.1);
        let [x0, _, x1, y1] = rect;
        // (as tall as a stick's picture is drawn; a bumper and a trigger keep their own shapes)
        let icon_of = |i: usize, tall: f32| {
            let h = if i == 1 { tall * 0.74 } else { tall };
            (h * sizes[i].0 as f32 / sizes[i].1.max(1) as f32, h)
        };
        let width_of = |row: &[CameraPrompt], tall: f32| -> f32 {
            let text = tall * 0.92;
            let gap = tall * 0.28;
            let w: f32 = row
                .iter()
                .map(|p| match p {
                    CameraPrompt::Icon(i) => icon_of(*i, tall).0 + gap,
                    CameraPrompt::Word(w) => perk_text_width(&fonts, w, text) + gap,
                    CameraPrompt::Gap => tall * 0.5,
                })
                .sum();
            w - gap
        };
        // (no wider than the frame; all the rows the one size)
        let mut tall = height * 0.027;
        let widest = CAMERA_PROMPTS.iter().map(|r| width_of(r, tall)).fold(1.0f32, f32::max);
        tall *= ((x1 - x0) / widest).min(1.0);
        let (text, gap, step) = (tall * 0.92, tall * 0.28, tall * 1.28);
        let plain =
            Inherited { xf: Mat2d::IDENTITY, cx: Cxform::IDENTITY, blend: BlendMode::Normal, mask: false, slice: None };
        for (n, row) in CAMERA_PROMPTS.iter().enumerate() {
            let mid = y1 + height * 0.014 + tall * 0.5 + step * n as f32;
            let mut x = (x0 + x1 - width_of(row, tall)) * 0.5;
            let mut layers = TextLayers::default();
            for p in *row {
                match p {
                    CameraPrompt::Gap => x += tall * 0.5,
                    CameraPrompt::Icon(i) => {
                        let (w, h) = icon_of(*i, tall);
                        let (iw, ih) = sizes[*i];
                        let top = mid - h * 0.5;
                        let mut mesh = Mesh::default();
                        quad(&mut mesh, [x, top, x + w, top + h]);
                        out.push(Command::Draw(DrawItem {
                            mesh: Arc::new(mesh),
                            paint: Paint::Bitmap {
                                bitmap: crate::library::BitmapDef::of_rect(icons[*i].0, [0, 0, iw, ih]),
                                matrix: Mat2d::translate(x, top).mul(&Mat2d::scale(w / iw as f32, h / ih as f32)),
                                repeat: false,
                                smooth: true,
                            },
                            transform: Mat2d::IDENTITY,
                            cxform: Cxform { mult: [1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0)], ..Cxform::IDENTITY },
                            blend: BlendMode::Normal,
                        }));
                        x += w + gap;
                    }
                    CameraPrompt::Word(word) => {
                        let baseline = mid + text * 0.36;
                        for ch in word.chars() {
                            if let Some((f, g)) = fonts.glyph(ch) {
                                let glyph = TextGlyph {
                                    font: f,
                                    index: g,
                                    size: text,
                                    at: (x, baseline),
                                    color: [CAMERA_WORDS[0], CAMERA_WORDS[1], CAMERA_WORDS[2], alpha.clamp(0.0, 1.0)],
                                    faux: Faux::default(),
                                };
                                self.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, &mut layers);
                            }
                            x += fonts.advance(ch, text);
                        }
                        x += gap;
                    }
                }
            }
            layers.emit(out);
        }
    }
}

/// The camera prompts' words' colour (the menus' pale blue).
const CAMERA_WORDS: [f32; 3] = [0.72, 0.92, 0.97];

impl Renderer {
    /// The shop button's word, "Shop", in the menus' own font, its middle at `cx`, on `baseline`: coloured as the coins,
    /// and (highlighted) a soft light round it as round them.
    #[allow(clippy::too_many_arguments)]
    fn shop_label(
        &mut self,
        lib: &Library,
        cx: f32,
        baseline: f32,
        size: f32,
        color: [f32; 4],
        halo: Option<[f32; 4]>,
        out: &mut Vec<Command>,
    ) {
        const WORD: &str = "Shop";
        // (the Suit and Board titles' own font first: the word looks as theirs do)
        let mut kept: Vec<Arc<Font>> = TITLE_FONT.lock().ok().and_then(|f| f.clone()).into_iter().collect();
        kept.extend(PERK_FONT.lock().map(|f| f.clone()).unwrap_or_default());
        kept.extend(lib.fallback_fonts().iter().cloned());
        if kept.is_empty() {
            return;
        }
        let fonts = PerkFonts(kept);
        let x0 = cx - perk_text_width(&fonts, WORD, size) * 0.5;
        let plain =
            Inherited { xf: Mat2d::IDENTITY, cx: Cxform::IDENTITY, blend: BlendMode::Normal, mask: false, slice: None };
        let word = |this: &mut Self, dx: f32, dy: f32, c: [f32; 4], layers: &mut TextLayers| {
            let mut x = x0 + dx;
            for ch in WORD.chars() {
                if let Some((f, g)) = fonts.glyph(ch) {
                    let glyph =
                        TextGlyph { font: f, index: g, size, at: (x, baseline + dy), color: c, faux: Faux::default() };
                    this.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, layers);
                }
                x += fonts.advance(ch, size);
            }
        };
        // (highlighted: a soft light round its letters, as the coins' (the word drawn faintly all round it, twice out))
        if let Some(g) = halo {
            let mut glow = TextLayers::default();
            // (as the titles' glow: soft, fading out over about a tenth of its size (a Gaussian's worth of faint copies
            // of the word, rings of them further and fainter out))
            let sigma = size * 0.06;
            for ring in 1..=5 {
                let d = size * 0.032 * ring as f32;
                let weight = (-(d * d) / (2.0 * sigma * sigma)).exp();
                for k in 0..12 {
                    let a = k as f32 * std::f32::consts::TAU / 12.0 + ring as f32 * 0.26;
                    word(self, a.cos() * d, a.sin() * d, [g[0], g[1], g[2], g[3] * 0.06 * weight], &mut glow);
                }
            }
            glow.emit(out);
        }
        let mut layers = TextLayers::default();
        word(self, 0.0, 0.0, color, &mut layers);
        layers.emit(out);
        // (its letters without a descender ("Sh") measured as the Board title is: their draws' top to bottom)
        let ink = {
            let mut scratch = TextLayers::default();
            let mut x = x0;
            for ch in "Sh".chars() {
                if let Some((f, g)) = fonts.glyph(ch) {
                    let glyph = TextGlyph { font: f, index: g, size, at: (x, baseline), color, faux: Faux::default() };
                    self.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, &mut scratch);
                }
                x += fonts.advance(ch, size);
            }
            let mut drawn = Vec::new();
            scratch.emit(&mut drawn);
            drawn_span(&drawn).map(|(top, bottom)| bottom - top)
        };
        // (its letters' height ("Shop": its h's top to its foot) against the Board title's: its size put right for the
        // next frame, so the two look the same size whatever their sizes are said to be)
        // (logged as it changes: what it's sized from, and how big it came out)
        {
            let measured = ink;
            let note = format!(
                "shop label: size {size:.1}, title size {:?}, title font {}, Board ink {:?}, k {:.3}, Shop ink {:?}",
                TITLE_SIZE.lock().ok().and_then(|z| *z).map(|z| (z * 10.0).round() / 10.0),
                TITLE_FONT.lock().ok().is_some_and(|f| f.is_some()),
                TITLE_INK_H.lock().ok().and_then(|h| *h).map(|h| (h * 10.0).round() / 10.0),
                SHOP_LABEL_K.lock().map_or(0.0, |k| *k),
                measured.map(|h| (h * 10.0).round() / 10.0),
            );
            static NOTED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
            if let Ok(mut n) = SHOP_LABEL_NOTE.lock()
                && n.0 != note
                && let Ok(mut at) = NOTED.lock()
                && at.is_none_or(|t| t.elapsed().as_secs_f32() > 1.0)
            {
                *at = Some(std::time::Instant::now());
                *n = (note, true);
            }
        }
        // (not used: the Board title's draws are taller than its letters (its glow's room), so it measured larger than
        // it is; its text field's own size, now found, is right as it is)
        if false
            && let Some(h) = ink
            && let Some(title_h) = TITLE_INK_H.lock().ok().and_then(|h| *h)
            && h > 2.0
        {
            let ratio = title_h / h;
            if (ratio - 1.0).abs() > 0.02
                && let Ok(mut k) = SHOP_LABEL_K.lock()
            {
                *k = (*k * ratio).clamp(0.4, 3.0);
            }
        }
    }
}

// The shop button's icon as a picture: a stack of three coins, the top one's face the credits' symbol (a crescent cut in it),
// drawn once at a high resolution and smoothed (the port draws its own shapes without smoothing their edges). Its
// sizes are the icon's own (1 the icon's size): its coins' half width and their faces' half height, each coin's edge
// and the gap between them; the picture a little larger all round.
const SHOP_COIN_RX: f32 = 0.46;
const SHOP_COIN_RY: f32 = 0.15;
const SHOP_COIN_BAND: f32 = 0.19;
const SHOP_COIN_GAP: f32 = 0.065;
const SHOP_ICON_PAD: f32 = 0.03;
const SHOP_ICON_W: f32 = 2.0 * (SHOP_COIN_RX + SHOP_ICON_PAD);
const SHOP_ICON_H: f32 = 2.0 * SHOP_COIN_RY + 3.0 * (SHOP_COIN_BAND + SHOP_COIN_GAP) + 2.0 * SHOP_ICON_PAD;
/// The picture's size in pixels (about as large as it's drawn on a large screen, so it's never shrunk much).
const SHOP_ICON_PX: (u32, u32) = (200, 230);

/// The glow round the icon: how far it reaches past the icon (the icon's sizes), its picture's size in pixels (the
/// icon's pixels, and the reach each side), how soft (its blur, in those pixels) and how strong.
const SHOP_GLOW_PAD: f32 = SHOP_GLOW_REACH as f32 / SHOP_ICON_PX.0 as f32 * SHOP_ICON_W;
const SHOP_GLOW_REACH: u32 = 48;
const SHOP_GLOW_PX: (u32, u32) = (SHOP_ICON_PX.0 + 2 * SHOP_GLOW_REACH, SHOP_ICON_PX.1 + 2 * SHOP_GLOW_REACH);
const SHOP_GLOW_BLUR: f32 = 10.0;
const SHOP_GLOW_STRENGTH: f32 = 0.8;

/// A port addition: a PlayStation controller the one last pressed: the controller's button pictures the game shows
/// (the Xbox 360's) drawn as the PlayStation 3's the disc has too (`button_icons/button_ps3_*`), each in its place.
pub fn set_playstation_prompts(on: bool) {
    ssx_core::pad_style::set_playstation(on);
}

pub fn playstation_prompts() -> bool {
    ssx_core::pad_style::playstation()
}

/// The library's Xbox button pictures' stand-ins (their ids): the port's Xbox ones and the PlayStation ones; how many of
/// its pictures have been looked at, and its first (to know it's the same library).
#[derive(Default)]
struct ButtonIcons {
    xbox: std::collections::BTreeMap<crate::library::ImageId, crate::library::ImageId>,
    ps: std::collections::BTreeMap<crate::library::ImageId, crate::library::ImageId>,
    // (PlayStation pictures drawn bigger than the one they stand in for, and the height (of the picture's, from its
    // top) they grow about: Select's, about its pill's middle)
    grown: std::collections::BTreeMap<crate::library::ImageId, (f32, f32)>,
    seen: usize,
    first: usize,
}

static BUTTON_ICONS: std::sync::Mutex<ButtonIcons> = std::sync::Mutex::new(ButtonIcons {
    xbox: std::collections::BTreeMap::new(),
    ps: std::collections::BTreeMap::new(),
    grown: std::collections::BTreeMap::new(),
    seen: 0,
    first: 0,
});

/// An Xbox 360 button picture's name's PlayStation 3 one (`button_xbox_a` → `button_ps3_x`, the bumpers L1 and R1,
/// the triggers L2 and R2, the sticks L and R, Back Select).
fn playstation_icon_name(xbox: &str) -> Option<String> {
    let rest = xbox.strip_prefix("button_xbox_")?;
    let (head, tail) = rest.split_once('_').map_or((rest, ""), |(h, t)| (h, t));
    let ps = match head {
        "a" => "x",
        "b" => "circle",
        "x" => "square",
        "y" => "triangle",
        "back" => "select",
        "start" => "start",
        "lb" => "l1",
        "rb" => "r1",
        "lt" => "l2",
        "rt" => "r2",
        "ls" => "l",
        "rs" => "r",
        "dpad" => "dpad",
        _ => return None,
    };
    Some(if tail.is_empty() { format!("button_ps3_{ps}") } else { format!("button_ps3_{ps}_{tail}") })
}

/// A port addition: the controller button pictures the port draws (Zacksly's "Xbox Series" and "PS5 Button Icons and
/// Controls", CC BY 3.0, zacksly.itch.io; cut from their sheets, the D-pad's both-ways ones made of its one-way
/// ones): the PNG for a picture of the game's (`button_xbox_<name>`, `button_ps3_<name>`), if there's one.
fn zacksly_png(set: &str, name: &str) -> Option<&'static [u8]> {
    Some(match (set, name) {
        ("xbox", "a") => include_bytes!("buttons/xbox/a.png"),
        ("xbox", "b") => include_bytes!("buttons/xbox/b.png"),
        ("xbox", "back") => include_bytes!("buttons/xbox/back.png"),
        ("xbox", "dpad") => include_bytes!("buttons/xbox/dpad.png"),
        ("xbox", "dpad_down") => include_bytes!("buttons/xbox/dpad_down.png"),
        ("xbox", "dpad_horizontal") => include_bytes!("buttons/xbox/dpad_horizontal.png"),
        ("xbox", "dpad_left") => include_bytes!("buttons/xbox/dpad_left.png"),
        ("xbox", "dpad_right") => include_bytes!("buttons/xbox/dpad_right.png"),
        ("xbox", "dpad_up") => include_bytes!("buttons/xbox/dpad_up.png"),
        ("xbox", "dpad_vertical") => include_bytes!("buttons/xbox/dpad_vertical.png"),
        ("xbox", "lb") => include_bytes!("buttons/xbox/lb.png"),
        ("xbox", "ls") => include_bytes!("buttons/xbox/ls.png"),
        ("xbox", "ls_down") => include_bytes!("buttons/xbox/ls_down.png"),
        ("xbox", "ls_horizontal") => include_bytes!("buttons/xbox/ls_horizontal.png"),
        ("xbox", "ls_left") => include_bytes!("buttons/xbox/ls_left.png"),
        ("xbox", "ls_right") => include_bytes!("buttons/xbox/ls_right.png"),
        ("xbox", "ls_up") => include_bytes!("buttons/xbox/ls_up.png"),
        ("xbox", "ls_vertical") => include_bytes!("buttons/xbox/ls_vertical.png"),
        ("xbox", "lt") => include_bytes!("buttons/xbox/lt.png"),
        ("xbox", "rb") => include_bytes!("buttons/xbox/rb.png"),
        ("xbox", "rs") => include_bytes!("buttons/xbox/rs.png"),
        ("xbox", "rs_down") => include_bytes!("buttons/xbox/rs_down.png"),
        ("xbox", "rs_horizontal") => include_bytes!("buttons/xbox/rs_horizontal.png"),
        ("xbox", "rs_left") => include_bytes!("buttons/xbox/rs_left.png"),
        ("xbox", "rs_right") => include_bytes!("buttons/xbox/rs_right.png"),
        ("xbox", "rs_up") => include_bytes!("buttons/xbox/rs_up.png"),
        ("xbox", "rs_vertical") => include_bytes!("buttons/xbox/rs_vertical.png"),
        ("xbox", "rt") => include_bytes!("buttons/xbox/rt.png"),
        ("xbox", "start") => include_bytes!("buttons/xbox/start.png"),
        ("xbox", "x") => include_bytes!("buttons/xbox/x.png"),
        ("xbox", "y") => include_bytes!("buttons/xbox/y.png"),
        ("ps", "circle") => include_bytes!("buttons/ps/circle.png"),
        ("ps", "dpad") => include_bytes!("buttons/ps/dpad.png"),
        ("ps", "dpad_down") => include_bytes!("buttons/ps/dpad_down.png"),
        ("ps", "dpad_horizontal") => include_bytes!("buttons/ps/dpad_horizontal.png"),
        ("ps", "dpad_left") => include_bytes!("buttons/ps/dpad_left.png"),
        ("ps", "dpad_right") => include_bytes!("buttons/ps/dpad_right.png"),
        ("ps", "dpad_up") => include_bytes!("buttons/ps/dpad_up.png"),
        ("ps", "dpad_vertical") => include_bytes!("buttons/ps/dpad_vertical.png"),
        ("ps", "l") => include_bytes!("buttons/ps/l.png"),
        ("ps", "l1") => include_bytes!("buttons/ps/l1.png"),
        ("ps", "l2") => include_bytes!("buttons/ps/l2.png"),
        ("ps", "l3") => include_bytes!("buttons/ps/l3.png"),
        ("ps", "l_down") => include_bytes!("buttons/ps/l_down.png"),
        ("ps", "l_horizontal") => include_bytes!("buttons/ps/l_horizontal.png"),
        ("ps", "l_left") => include_bytes!("buttons/ps/l_left.png"),
        ("ps", "l_right") => include_bytes!("buttons/ps/l_right.png"),
        ("ps", "l_up") => include_bytes!("buttons/ps/l_up.png"),
        ("ps", "l_vertical") => include_bytes!("buttons/ps/l_vertical.png"),
        ("ps", "r") => include_bytes!("buttons/ps/r.png"),
        ("ps", "r1") => include_bytes!("buttons/ps/r1.png"),
        ("ps", "r2") => include_bytes!("buttons/ps/r2.png"),
        ("ps", "r3") => include_bytes!("buttons/ps/r3.png"),
        ("ps", "r_down") => include_bytes!("buttons/ps/r_down.png"),
        ("ps", "r_horizontal") => include_bytes!("buttons/ps/r_horizontal.png"),
        ("ps", "r_left") => include_bytes!("buttons/ps/r_left.png"),
        ("ps", "r_right") => include_bytes!("buttons/ps/r_right.png"),
        ("ps", "r_up") => include_bytes!("buttons/ps/r_up.png"),
        ("ps", "r_vertical") => include_bytes!("buttons/ps/r_vertical.png"),
        ("ps", "select") => include_bytes!("buttons/ps/select.png"),
        ("ps", "square") => include_bytes!("buttons/ps/square.png"),
        ("ps", "start") => include_bytes!("buttons/ps/start.png"),
        ("ps", "triangle") => include_bytes!("buttons/ps/triangle.png"),
        ("ps", "x") => include_bytes!("buttons/ps/x.png"),
        _ => return None,
    })
}

/// The port's picture for a game's button picture's name (`button_xbox_a`, `button_ps3_circle`), decoded.
fn zacksly_icon(stem: &str) -> Option<crate::image::ImageData> {
    let (set, name) = match stem.strip_prefix("button_xbox_") {
        Some(name) => ("xbox", name),
        None => ("ps", stem.strip_prefix("button_ps3_")?),
    };
    let bytes = zacksly_png(set, name)?;
    use ssx_content::texture::{Limits, TextureSettings, decode_file};
    let file = format!("{set}/{name}.png");
    let texture = decode_file(&file, bytes, &TextureSettings::default(), &Limits::default())
        .map_err(|e| eprintln!("button pictures: {file}: {}", e.message))
        .ok()?;
    let level = texture.levels.into_iter().next()?;
    let rgba = level.images.into_iter().next()?;
    Some(crate::image::ImageData { width: level.width, height: level.height, rgba, source: format!("port: {file}") })
}

/// The port's button pictures for the library's (the game's Xbox ones): the Xbox one each is drawn as, and the
/// PlayStation one while a PlayStation controller's in use (the port's, else the disc's PlayStation 3 one), each
/// fitted to the picture it stands in for: its button as big as that one's, in the same place.
fn ensure_button_icons(lib: &mut Library) {
    let Ok(mut kept) = BUTTON_ICONS.lock() else { return };
    let n = lib.images().len();
    // (a library rebuilt: its pictures looked at afresh)
    let first = lib.images().first().map_or(0, |i| Arc::as_ptr(i) as usize);
    if kept.first != first || kept.seen > n {
        *kept = ButtonIcons { first, ..Default::default() };
    }
    if kept.seen >= n {
        return;
    }
    let mut found = Vec::new();
    for id in kept.seen..n {
        let source = lib.images()[id].source.to_ascii_lowercase();
        let Some(at) = source.find("button_icons/button_xbox_") else { continue };
        let file = &source[at + "button_icons/".len()..];
        let (stem, ext) = file.rsplit_once('.').unwrap_or((file, "dds"));
        let ps = playstation_icon_name(stem).map(|ps| (format!("{}button_icons/{ps}.{ext}", &source[..at]), ps));
        found.push((id, stem.to_string(), ps));
    }
    for (id, stem, ps) in found {
        if let Some(img) = zacksly_icon(&stem) {
            let img = fitted(&img, &lib.images()[id]);
            let xbox = lib.insert_image(img);
            kept.xbox.insert(id, xbox);
        }
        let Some((path, ps)) = ps else { continue };
        let img = match zacksly_icon(&ps) {
            Some(img) => Ok(img),
            None => crate::image::load(lib.files(), &path).map(crate::library::sharpen_button_icon),
        };
        match img {
            Ok(img) => {
                // (Select (PS5's Create): its pill, not its rays above it, on the Xbox Back's button's middle, so it
                // lines up with its word (RiderNet's) beside it; the rays over it need more room than the picture
                // has, so it's drawn bigger than the picture it stands in for, about its middle)
                let (img, grow, about) = if ps == "button_ps3_select" {
                    centred_body(&img, &lib.images()[id], SELECT_PILL)
                } else {
                    (fitted(&img, &lib.images()[id]), 1.0, 0.5)
                };
                let ps = lib.insert_image(img);
                kept.ps.insert(id, ps);
                if grow > 1.001 {
                    kept.grown.insert(ps, (grow, about));
                }
            }
            Err(e) => eprintln!("playstation prompts: {path}: {e:#}"),
        }
    }
    // (the ones just put in looked at too: not the game's pictures)
    kept.seen = lib.images().len();
}

/// Where a picture isn't see-through (its texels' x0, y0, x1, y1, ends excluded): all of it if it's all see-through.
fn solid_bounds(img: &crate::image::ImageData) -> [u32; 4] {
    let (w, h) = (img.width, img.height);
    let mut b = [w, h, 0, 0];
    for y in 0..h {
        for x in 0..w {
            if img.rgba[((y * w + x) * 4 + 3) as usize] > 24 {
                b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)];
            }
        }
    }
    if b[2] <= b[0] || b[3] <= b[1] { [0, 0, w, h] } else { b }
}

/// A button picture fitted to another's: the same size, its button (where it isn't see-through) resized onto where
/// the other's is.
fn fitted(img: &crate::image::ImageData, to: &crate::image::ImageData) -> crate::image::ImageData {
    fitted_body(img, to, None)
}

/// How tall PlayStation Select's pill is drawn, of the Xbox Back button's height.
const SELECT_PILL: f64 = 1.17;

/// A picture with a body under a top part (Select's pill under its rays) fitted to another's: the body's middle on the
/// middle of the other's button, the whole as big as fits in the picture so (the top part's room above the middle
/// kept below it too); and how much bigger to draw it, about the picture's middle, for its body to be `body` as tall
/// as the other's button.
fn centred_body(
    img: &crate::image::ImageData,
    to: &crate::image::ImageData,
    body: f64,
) -> (crate::image::ImageData, f32, f32) {
    let (w, h) = (to.width.max(1), to.height.max(1));
    if img.width == 0 || img.height == 0 || img.rgba.len() != (img.width * img.height * 4) as usize {
        return (resized(img, w, h), 1.0, 0.5);
    }
    let [sx0, sy0, sx1, sy1] = solid_bounds(img);
    let [tx0, ty0, tx1, ty1] = if to.rgba.len() == (w * h * 4) as usize { solid_bounds(to) } else { [0, 0, w, h] };
    let (cw, ch) = (sx1 - sx0, sy1 - sy0);
    let mut crop = Vec::with_capacity((cw * ch * 4) as usize);
    for y in sy0..sy1 {
        let i = ((y * img.width + sx0) * 4) as usize;
        crop.extend_from_slice(&img.rgba[i..i + (cw * 4) as usize]);
    }
    let crop = crate::image::ImageData { width: cw, height: ch, rgba: crop, source: img.source.clone() };
    // (the body's rows in the crop: from the row after its last see-through one)
    let clear = |y: u32| (0..cw).all(|x| crop.rgba[((y * cw + x) * 4 + 3) as usize] <= 24);
    let b0 = f64::from((0..ch).rev().find(|&y| clear(y)).map_or(0, |y| y + 1));
    let b1 = f64::from(ch);
    let mid_c = (b0 + b1) / 2.0;
    // (the body's middle on the picture's middle: the room above it or below it, whichever's more, fits in half the
    // picture's height)
    let mid = f64::from(ty0 + ty1) / 2.0;
    let half = mid.min(f64::from(h) - mid);
    let scale = (half / mid_c.max(f64::from(ch) - mid_c)).min(f64::from(w) / f64::from(cw));
    let (pw, ph) =
        (((f64::from(cw) * scale).round() as u32).clamp(1, w), ((f64::from(ch) * scale).round() as u32).clamp(1, h));
    let px0 = ((tx0 + tx1) / 2).saturating_sub(pw / 2).min(w - pw);
    let py0 = ((mid - mid_c * scale).round().max(0.0) as u32).min(h - ph);
    let part = resized(&crop, pw, ph);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..part.height {
        let o = (((py0 + y) * w + px0) * 4) as usize;
        let i = (y * part.width * 4) as usize;
        rgba[o..o + (part.width * 4) as usize].copy_from_slice(&part.rgba[i..i + (part.width * 4) as usize]);
    }
    let drawn = (b1 - b0) * scale;
    let grow = (f64::from(ty1 - ty0) * body / drawn.max(1.0)).clamp(1.0, 2.5) as f32;
    // (grown about the pill's middle, so it stays on the Xbox button's middle, in line with its word)
    let about = ((f64::from(py0) + mid_c * scale) / f64::from(h)) as f32;
    (crate::image::ImageData { width: w, height: h, rgba, source: img.source.clone() }, grow, about)
}

/// As `fitted`; with `body`, the picture's lower part (under its last see-through row: Select's pill under its rays)
/// that high of the other's button, and on its middle (the whole made smaller if it would run out of the picture).
fn fitted_body(
    img: &crate::image::ImageData,
    to: &crate::image::ImageData,
    body: Option<f64>,
) -> crate::image::ImageData {
    let (w, h) = (to.width.max(1), to.height.max(1));
    if img.width == 0 || img.height == 0 || img.rgba.len() != (img.width * img.height * 4) as usize {
        return resized(img, w, h);
    }
    let [sx0, sy0, sx1, sy1] = solid_bounds(img);
    let [tx0, ty0, tx1, ty1] = if to.rgba.len() == (w * h * 4) as usize { solid_bounds(to) } else { [0, 0, w, h] };
    let mut crop = Vec::with_capacity(((sx1 - sx0) * (sy1 - sy0) * 4) as usize);
    for y in sy0..sy1 {
        let i = ((y * img.width + sx0) * 4) as usize;
        crop.extend_from_slice(&img.rgba[i..i + ((sx1 - sx0) * 4) as usize]);
    }
    let crop = crate::image::ImageData { width: sx1 - sx0, height: sy1 - sy0, rgba: crop, source: img.source.clone() };
    // (its shape kept: as tall as the Xbox one's button (narrower if the picture's width runs out), centred on it)
    let (cw, ch) = (f64::from(sx1 - sx0), f64::from(sy1 - sy0));
    // (the body's rows in the crop: from the row after its last see-through one)
    let body_rows = body.map(|_| {
        let clear = |y: u32| (0..crop.width).all(|x| crop.rgba[((y * crop.width + x) * 4 + 3) as usize] <= 24);
        let top = (0..crop.height).rev().find(|&y| clear(y)).map_or(0, |y| y + 1);
        (f64::from(top), ch)
    });
    let scale = match (body, body_rows) {
        (Some(k), Some((b0, b1))) if b1 - b0 > 1.0 => f64::from(ty1 - ty0) * k / (b1 - b0),
        _ => f64::from(ty1 - ty0) / ch,
    }
    .min(f64::from(w) / cw)
    .min(f64::from(h) / ch);
    let (pw, ph) = (((cw * scale).round() as u32).clamp(1, w), ((ch * scale).round() as u32).clamp(1, h));
    let px0 = ((tx0 + tx1) / 2).saturating_sub(pw / 2).min(w - pw);
    // (centred on the other's button: the whole, or its body)
    let mid = f64::from(ty0 + ty1) / 2.0;
    let top = match body_rows {
        Some((b0, b1)) => mid - (b0 + b1) / 2.0 * scale,
        None => mid - f64::from(ph) / 2.0,
    };
    let py0 = (top.round().max(0.0) as u32).min(h - ph);
    let part = resized(&crop, pw, ph);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..part.height {
        let o = (((py0 + y) * w + px0) * 4) as usize;
        let i = (y * part.width * 4) as usize;
        rgba[o..o + (part.width * 4) as usize].copy_from_slice(&part.rgba[i..i + (part.width * 4) as usize]);
    }
    crate::image::ImageData { width: w, height: h, rgba, source: img.source.clone() }
}

/// A picture resized to `w` × `h` (each new texel the old ones under it, averaged; colours weighed by their alpha).
fn resized(img: &crate::image::ImageData, w: u32, h: u32) -> crate::image::ImageData {
    let (ow, oh) = (img.width.max(1), img.height.max(1));
    let (w, h) = (w.max(1), h.max(1));
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let (y0, y1) = (y * oh / h, ((y + 1) * oh).div_ceil(h).max(y * oh / h + 1).min(oh));
        for x in 0..w {
            let (x0, x1) = (x * ow / w, ((x + 1) * ow).div_ceil(w).max(x * ow / w + 1).min(ow));
            let mut sum = [0f32; 4];
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let i = ((sy * ow + sx) * 4) as usize;
                    let a = f32::from(img.rgba[i + 3]);
                    for c in 0..3 {
                        sum[c] += f32::from(img.rgba[i + c]) * a;
                    }
                    sum[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32;
            let o = ((y * w + x) * 4) as usize;
            for c in 0..3 {
                rgba[o + c] = if sum[3] > 0.0 { (sum[c] / sum[3]).round().clamp(0.0, 255.0) as u8 } else { 0 };
            }
            rgba[o + 3] = (sum[3] / n).round().clamp(0.0, 255.0) as u8;
        }
    }
    crate::image::ImageData { width: w, height: h, rgba, source: img.source.clone() }
}

/// The frame's Xbox button pictures drawn as the port's (the PlayStation ones while a PlayStation controller's in use).
fn swap_button_icons(commands: &mut [Command]) {
    let Ok(kept) = BUTTON_ICONS.lock() else { return };
    let map = if playstation_prompts() { &kept.ps } else { &kept.xbox };
    if map.is_empty() {
        return;
    }
    for c in commands {
        if let Command::Draw(d) = c
            && let Paint::Bitmap { bitmap, matrix, .. } = &mut d.paint
            && let Some(&to) = map.get(&bitmap.image)
        {
            bitmap.image = to;
            // (one drawn bigger: about its picture's middle across, and the height it says down)
            if let Some(&(k, about)) = kept.grown.get(&to) {
                let [x0, y0, x1, y1] = bitmap.rect.map(|v| v as f32);
                let (cx, cy) = matrix.apply((x0 + x1) * 0.5, y0 + (y1 - y0) * about);
                d.transform = d
                    .transform
                    .mul(&Mat2d::translate(cx, cy))
                    .mul(&Mat2d::scale(k, k))
                    .mul(&Mat2d::translate(-cx, -cy));
            }
        }
    }
}

/// The icon's picture and its glow's in the library (and the pictures they were, to know they're still there).
static SHOP_ICON: std::sync::Mutex<Option<[(crate::library::ImageId, usize); 2]>> = std::sync::Mutex::new(None);

fn shop_icon_images(lib: &Library) -> Option<(crate::library::ImageId, crate::library::ImageId)> {
    let kept = SHOP_ICON.lock().ok().and_then(|s| *s)?;
    let here = |(id, key): (crate::library::ImageId, usize)| {
        lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key)
    };
    (here(kept[0]) && here(kept[1])).then_some((kept[0].0, kept[1].0))
}

/// The shop button's icon and its glow put in the library, if they aren't there (each frame: once, and again if the
/// library's rebuilt).
pub fn ensure_shop_icon(lib: &mut Library) {
    // (all of these pictures the Enhanced Menus mod's: none made without it, so the game's own button pictures are
    // drawn as they are (`swap_button_icons` finds nothing to swap))
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    ensure_button_icons(lib);
    if lock_image(lib).is_none() {
        let id = lib.insert_image(lock_picture());
        let key = Arc::as_ptr(&lib.images()[id]) as usize;
        if let Ok(mut s) = LOCK_ICON.lock() {
            *s = Some((id, key));
        }
    }
    ensure_camera_icons(lib);
    ensure_hint_icons(lib);
    ensure_wheel_picture(lib);
    if credit_images(lib).is_none() {
        let ids = [credit_coin_picture(false), credit_coin_picture(true), glint_picture()].map(|p| lib.insert_image(p));
        let kept = ids.map(|id| (id, Arc::as_ptr(&lib.images()[id]) as usize));
        if let Ok(mut s) = CREDIT_ICONS.lock() {
            *s = Some(kept);
        }
    }
    if switch_glow_image(lib).is_none() {
        let id = lib.insert_image(switch_glow_picture());
        let key = Arc::as_ptr(&lib.images()[id]) as usize;
        if let Ok(mut s) = SWITCH_GLOW.lock() {
            *s = Some((id, key));
        }
    }
    if shop_icon_images(lib).is_some() {
        return;
    }
    let icon = lib.insert_image(shop_icon_picture());
    let glow = lib.insert_image(shop_glow_picture());
    let key = |id: crate::library::ImageId| Arc::as_ptr(&lib.images()[id]) as usize;
    let kept = [(icon, key(icon)), (glow, key(glow))];
    if let Ok(mut s) = SHOP_ICON.lock() {
        *s = Some(kept);
    }
}

/// The options' slots locked (the Custom Event Menus mod: slots past the rider's own, shown as a top-level rider's):
/// for each option shown, in order, the rider's own slots and all it shows.
static LOCKED_SLOTS: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(Vec::new());
/// The locked slots as drawn this frame (window pixels).
static LOCKED_RECTS: std::sync::Mutex<Vec<RectF>> = std::sync::Mutex::new(Vec::new());
/// The lock's picture in the library (and the picture it was).
static LOCK_ICON: std::sync::Mutex<Option<(crate::library::ImageId, usize)>> = std::sync::Mutex::new(None);
const LOCK_PX: u32 = 128;

/// The options' slots locked (see `LOCKED_SLOTS`), from the menus' data.
pub fn set_locked_slots(slots: Vec<(usize, usize)>) {
    if let Ok(mut l) = LOCKED_SLOTS.lock() {
        *l = slots;
    }
}

fn lock_image(lib: &Library) -> Option<crate::library::ImageId> {
    let (id, key) = LOCK_ICON.lock().ok().and_then(|s| *s)?;
    lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key).then_some(id)
}

/// A closed padlock (white, its edges smoothed; x and y 0 to 1 across the picture): its body a rounded box, its
/// shackle a ring's top half over it, a keyhole cut in the body.
fn lock_picture() -> crate::image::ImageData {
    let n = LOCK_PX;
    const SS: u32 = 4;
    let inside = |x: f32, y: f32| -> bool {
        // (the body)
        let (bx0, bx1, by0, by1, rad) = (0.16f32, 0.84f32, 0.44f32, 0.94f32, 0.08f32);
        let in_body = {
            let cx = x.clamp(bx0 + rad, bx1 - rad);
            let cy = y.clamp(by0 + rad, by1 - rad);
            x >= bx0 && x <= bx1 && y >= by0 && y <= by1 && (x - cx).hypot(y - cy) <= rad
        };
        let keyhole = (x - 0.5).hypot(y - 0.64) <= 0.065 || ((x - 0.5).abs() <= 0.028 && (0.64..=0.8).contains(&y));
        if in_body {
            return !keyhole;
        }
        // (the shackle: a ring's top half, its legs down into the body)
        let (cx, cy, ro, ri) = (0.5f32, 0.42f32, 0.27f32, 0.17f32);
        let d = (x - cx).hypot(y - cy);
        (y <= cy && d <= ro && d >= ri)
            || (y > cy && y < by0 + 0.02 && ((x - cx).abs() - (ro + ri) * 0.5).abs() <= (ro - ri) * 0.5)
    };
    let mut rgba = vec![255u8; (n * n * 4) as usize];
    for py in 0..n {
        for px in 0..n {
            let mut c = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / n as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / n as f32;
                    c += u32::from(inside(x, y));
                }
            }
            rgba[((py * n + px) * 4 + 3) as usize] = (c * 255 / (SS * SS)) as u8;
        }
    }
    crate::image::ImageData { width: n, height: n, rgba, source: "port: slot lock".into() }
}

/// The icon's glow: its shape, a little fuller, blurred (white, its alpha the light).
fn shop_glow_picture() -> crate::image::ImageData {
    let (w, h) = SHOP_GLOW_PX;
    let (iw, ih) = SHOP_ICON_PX;
    const SS: u32 = 3;
    let mut cover = vec![0.0f32; (w * h) as usize];
    for py in 0..ih {
        for px in 0..iw {
            let mut n = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = (px as f32 + (sx as f32 + 0.5) / SS as f32) / iw as f32;
                    let fy = (py as f32 + (sy as f32 + 0.5) / SS as f32) / ih as f32;
                    let (x, y) = (fx * SHOP_ICON_W - SHOP_ICON_W * 0.5, fy * SHOP_ICON_H - SHOP_ICON_PAD);
                    n += u32::from(in_shop_coins(x, y));
                }
            }
            let at = ((py + SHOP_GLOW_REACH) * w + px + SHOP_GLOW_REACH) as usize;
            cover[at] = n as f32 / (SS * SS) as f32;
        }
    }
    // (blurred across, then down: a Gaussian)
    let radius = (SHOP_GLOW_BLUR * 3.0).ceil() as i32;
    let kernel: Vec<f32> = {
        let k: Vec<f32> =
            (-radius..=radius).map(|i| (-(i * i) as f32 / (2.0 * SHOP_GLOW_BLUR * SHOP_GLOW_BLUR)).exp()).collect();
        let sum: f32 = k.iter().sum();
        k.into_iter().map(|v| v / sum).collect()
    };
    let blur = |src: &[f32], step: (i32, i32)| -> Vec<f32> {
        let mut dst = vec![0.0f32; src.len()];
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let mut acc = 0.0;
                for (k, wgt) in kernel.iter().enumerate() {
                    let o = k as i32 - radius;
                    let (sx, sy) = (x + o * step.0, y + o * step.1);
                    if sx >= 0 && sy >= 0 && sx < w as i32 && sy < h as i32 {
                        acc += wgt * src[(sy * w as i32 + sx) as usize];
                    }
                }
                dst[(y * w as i32 + x) as usize] = acc;
            }
        }
        dst
    };
    let soft = blur(&blur(&cover, (1, 0)), (0, 1));
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    for (i, v) in soft.iter().enumerate() {
        // (strongest at the coins' edge, easing out; brightened so the edge is lit, not just tinted. The gaps between
        // its coins and its symbol lit as round it: cut out of the light, they showed dark against it)
        // (as the titles' glow: its light falling off as the blur has it (a Gaussian), not cut short)
        let a = (v * 1.3).clamp(0.0, 1.0);
        rgba[i * 4 + 3] = (a * 255.0).round() as u8;
    }
    crate::image::ImageData { width: w, height: h, rgba, source: "port: shop icon glow".into() }
}

/// Whether a point (the icon's sizes; x from its middle, y from its top) is in the coins.
fn in_shop_coins(x: f32, y: f32) -> bool {
    let (rx, ry) = (SHOP_COIN_RX, SHOP_COIN_RY);
    let u = x / rx;
    if u.abs() > 1.0 {
        return false;
    }
    let face = ry;
    let v = (y - face) / ry;
    let rho = u.hypot(v);
    if rho <= 1.0 {
        // (the face, the credits' symbol cut in it: a bold band round its left side, a little in from its edge,
        // its ends straight just left of the middle)
        let cut = (0.533..=0.757).contains(&rho) && u <= -0.043;
        return !cut;
    }
    let curve = ry * (1.0 - u * u).max(0.0).sqrt();
    (0..3).any(|k| {
        let top = face + SHOP_COIN_GAP + k as f32 * (SHOP_COIN_BAND + SHOP_COIN_GAP) + curve;
        y >= top && y <= top + SHOP_COIN_BAND
    })
}

/// The icon drawn white, its edges smoothed (each pixel 8 by 8 points).
fn shop_icon_picture() -> crate::image::ImageData {
    let (w, h) = SHOP_ICON_PX;
    const SS: u32 = 8;
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    for py in 0..h {
        for px in 0..w {
            let mut n = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = (px as f32 + (sx as f32 + 0.5) / SS as f32) / w as f32;
                    let fy = (py as f32 + (sy as f32 + 0.5) / SS as f32) / h as f32;
                    let x = fx * SHOP_ICON_W - SHOP_ICON_W * 0.5;
                    let y = fy * SHOP_ICON_H - SHOP_ICON_PAD;
                    n += u32::from(in_shop_coins(x, y));
                }
            }
            rgba[((py * w + px) * 4 + 3) as usize] = (n * 255 / (SS * SS)) as u8;
        }
    }
    crate::image::ImageData { width: w, height: h, rgba, source: "port: shop icon".into() }
}

/// The highlighted option of the gear steps as drawn (window pixels): where the suit window opens from.
static WINDOW_FROM: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);
/// The shop button as last laid out (window pixels): where the shop's window opens from.
static SHOP_FROM: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);
/// How long the suit window takes to open from its option, or go back into it.
const WINDOW_GROW_SECS: f32 = 0.28;

/// The suit window's opening (0 shut, 1 open), where it opens from and to, and the box drawn meanwhile.
struct WindowGrow {
    at: f32,
    /// The shop's window (from and back to the shop button).
    shop: bool,
    last: Option<std::time::Instant>,
    from: Option<RectF>,
    to: Option<RectF>,
    shown: Option<(RectF, f32)>,
}
static WINDOW_GROW: std::sync::Mutex<WindowGrow> =
    std::sync::Mutex::new(WindowGrow { at: 0.0, shop: false, last: None, from: None, to: None, shown: None });

/// The suit window's opening moved on a frame (its window's place given while it's laid out open): whether the window
/// itself is to be hidden (the box drawn in its place, growing or shrinking).
fn window_growing(to: Option<RectF>) -> bool {
    let open = GEAR_EXPANDED.load(std::sync::atomic::Ordering::Relaxed);
    let Ok(mut g) = WINDOW_GROW.lock() else { return false };
    let now = std::time::Instant::now();
    let dt = g.last.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.05));
    // (where it opens to: as laid out open; not as it goes (the menus slide it away))
    if open && let Some(t) = to.filter(|t| t.width() > 4.0 && t.height() > 4.0) {
        g.to = Some(t);
    }
    // (from the option highlighted as it opened; back to the one highlighted as it shuts: the shop's from and back
    // to the shop button)
    if open && shop_window().is_some() {
        g.shop = true;
    } else if !open && g.at <= 0.0 {
        g.shop = false;
    }
    let option = if g.shop { SHOP_FROM.lock().ok().and_then(|o| *o) } else { WINDOW_FROM.lock().ok().and_then(|o| *o) };
    if g.at <= 0.0 || !open {
        if let Some(o) = option {
            g.from = Some(o);
        }
    }
    // (opening: once the window's laid out, so the box ends where it is)
    let step = dt / WINDOW_GROW_SECS;
    g.at = if open { if to.is_some() { (g.at + step).min(1.0) } else { g.at } } else { (g.at - step).max(0.0) };
    let moving = g.at > 0.0 && g.at < 1.0 || (open && g.at < 1.0);
    g.shown = match (moving, g.from, g.to) {
        (true, Some(f), Some(t)) => {
            // (eased in and out)
            let x = g.at;
            let e = if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 };
            let l = |a: f32, b: f32| a + (b - a) * e;
            // (shutting, gone as it reaches the option: faded out over its last part)
            let fade = if open { 1.0 } else { (g.at / 0.3).clamp(0.0, 1.0) };
            Some((RectF::new(l(f.x0, t.x0), l(f.y0, t.y0), l(f.x1, t.x1), l(f.y1, t.y1)), e * fade))
        }
        _ => None,
    };
    moving
}

/// The box drawn as the suit window opens or shuts (its frame's look: a dark teal box, a light edge).
fn draw_window_grow(out: &mut Vec<Command>) {
    let Some((r, e)) = WINDOW_GROW.lock().ok().and_then(|g| g.shown) else { return };
    if r.width() < 2.0 || r.height() < 2.0 {
        return;
    }
    let mut fill = Mesh::default();
    quad(&mut fill, [r.x0, r.y0, r.x1, r.y1]);
    // (fainter as it's smaller; none at all at its end, shutting)
    let a = (0.55 + 0.4 * e) * (e / 0.25).clamp(0.0, 1.0);
    if a <= 0.01 {
        return;
    }
    solid(out, fill, [0.03, 0.15, 0.19], a);
    let edge = (r.height().min(r.width()) * 0.012).clamp(1.5, 4.0);
    solid(out, inner_ring(r, 0.0, edge), [0.22, 0.66, 0.76], a);
}

/// The gear steps' layout up this frame (Start Run drawn red, highlighted or not).
static GEAR_STEPS_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The selection highlight on Start Run (and not still on an option) as laid out this frame.
static HIGHLIGHT_ON_START: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn gear_layout(lib: &Library, player: &Player, stage: &Mat2d) {
    static ROOT: std::sync::Mutex<Option<InstanceId>> = std::sync::Mutex::new(None);
    START_RUN_LIT.store(false, std::sync::atomic::Ordering::Relaxed);
    GEAR_STEPS_UP.store(false, std::sync::atomic::Ordering::Relaxed);
    // (the suit window's opening box: only drawn as worked out this frame)
    if let Ok(mut g) = WINDOW_GROW.lock() {
        g.shown = None;
    }
    HIGHLIGHT_ON_START.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut l) = DRAWN_LATE.lock() {
        *l = None;
    }
    if let Ok(mut b) = SHOP_BUTTON.lock() {
        *b = None;
    }
    if let Ok(mut l) = LOCKED_RECTS.lock() {
        l.clear();
    }
    // (the options not shown till the layout's found them: what fades in with them not shown either)
    if let Ok(mut a) = OPTIONS_ALPHA.lock() {
        a.0 = None;
    }
    if let Ok(mut f) = GEAR_FRAME.lock() {
        *f = None;
    }
    let layout = (|| {
        if !ssx_core::rider_showcase::enabled() {
            return None;
        }
        // (off the gear steps (on the way back to the character select, say), the gear steps' menu (Start Run and
        // the options) and Survival box not shown: the menu slides it out from its own place, off to the left of where it's seen)
        if !ssx_core::rider_showcase::gear_view() {
            let root = ROOT.lock().ok().and_then(|r| *r)?;
            let i = player.get(root).filter(|i| i.name == "mcEquipmentRoot")?;
            let InstanceKind::Sprite(s) = &i.kind else { return None };
            // (and the Survival box, the same)
            let hidden: Vec<InstanceId> = s
                .children
                .values()
                .copied()
                .filter(|&k| player.get(k).is_some_and(|k| k.name == "mcSlots" || k.name == "mcSurvival"))
                .collect();
            return (!hidden.is_empty()).then_some(GearLayout { moved: Vec::new(), hidden, faded: Vec::new() });
        }
        if ssx_core::rider_showcase::full_list_view() {
            if let Ok(mut t) = LEFT_FULL_LIST.lock() {
                *t = Some(std::time::Instant::now());
            }
            return full_list_layout(lib, player, stage);
        }
        let mut root = ROOT.lock().ok()?;
        if root.is_none_or(|r| player.get(r).is_none_or(|i| i.name != "mcEquipmentRoot")) {
            *root = None;
            let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
            while let Some((id, depth)) = stack.pop() {
                let Some(i) = player.get(id) else { continue };
                if i.name == "mcEquipmentRoot" {
                    *root = Some(id);
                    break;
                }
                if depth < 12
                    && let InstanceKind::Sprite(s) = &i.kind
                {
                    stack.extend(s.children.values().map(|&c| (c, depth + 1)));
                }
            }
        }
        let root = (*root)?;
        if let Ok(mut r) = GEAR_ROOT.lock() {
            *r = Some(root);
        }
        let child = |of: InstanceId, name: &str| match player.get(of).map(|i| &i.kind) {
            Some(InstanceKind::Sprite(s)) => {
                s.children.values().copied().find(|&k| player.get(k).is_some_and(|k| k.name == name))
            }
            _ => None,
        };
        let to_window = |id: InstanceId| {
            let mut m = Mat2d::IDENTITY;
            let mut at = Some(id);
            while let Some(i) = at.and_then(|a| player.get(a)) {
                m = i.matrix.mul(&m);
                at = i.parent;
            }
            stage.mul(&m)
        };
        let win = |id: InstanceId| {
            let b = player.local_bounds(lib, id);
            (!b.is_empty()).then(|| b.transform(&to_window(id)))
        };
        let slots = child(root, "mcSlots")?;
        let advance = child(slots, "mcAdvance")?;
        let menu = child(slots, "mcCategoryMenu")?;
        let survival = child(root, "mcSurvival")?;
        let survival_backer = child(survival, "mcBacker").unwrap_or(survival);
        let cell = child(child(root, "mcSelectedRider")?, "mcCell")?;
        let level = child(cell, "mcLevel")?;
        let bar = child(cell, "mcLevelProgress")?;
        // (the level and its XP bar, in the rider's view: they fade in with the options)
        if let Ok(mut f) = FADE_WITH_OPTIONS.lock() {
            *f = vec![level, bar];
        }
        let (card, adv, men, surv, lv, xp) =
            (win(cell)?, win(advance)?, win(menu)?, win(survival_backer)?, win(level)?, win(bar)?);
        let u = card.y1 - card.y0;
        let gap = u * GEAR_GAP;
        // (the view's top level with Start Run's box (not its glow))
        let start_top = child(advance, "mcBackerContainer").and_then(&win).map_or(adv.y0, |b| b.y0);
        // (Start Run's and the options' boxes grow a little while highlighted: the places worked out from them (the
        // view's top, the Survival box's) are kept as first found for this size of screen, so nothing moves as the
        // highlight does)
        #[allow(clippy::type_complexity)]
        static ANCHORS: std::sync::Mutex<Option<((i32, i32), f32, Option<f32>)>> = std::sync::Mutex::new(None);
        let key = (card.x0.round() as i32, (card.y1 - card.y0).round() as i32);
        let kept = ANCHORS.lock().ok().and_then(|a| *a).filter(|a| a.0 == key);
        let start_top = kept.map_or(start_top, |a| a.1);
        // (the view's left edge under the header's first breadcrumb's box (EXPLORE)'s, as the rider step's highlighted
        // card's is: everything here placed from it (the options, Start Run, the Survival box, the highlights) goes
        // with it; with no breadcrumb, the menu's card's)
        let crumb = gear_crumb(player).and_then(|c| {
            player
                .children(c)
                .into_iter()
                .map(|(_, k)| k)
                .filter(|&k| {
                    player.get(k).is_some_and(|i| i.name != "mcVapor" && i.visible && i.cxform.mult[3] >= 0.05)
                })
                .filter_map(&win)
                .map(|b| b.x0)
                .reduce(f32::min)
        });
        let (x0, y0) = (crumb.unwrap_or(card.x0), start_top + GEAR_DROP_PX);
        let x1 = x0 + u * GEAR_VIEW_WIDTH;
        let column = x1 + gap;
        let bottom = surv.y1;
        let xp_h = xp.y1 - xp.y0;
        let kids = |of: InstanceId| match player.get(of).map(|i| &i.kind) {
            Some(InstanceKind::Sprite(s)) => s.children.values().copied().collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let menu_dx = column - men.x0;
        let mut moved = vec![(advance, column - adv.x0, 0.0, 1.0, 1.0), (menu, menu_dx, 0.0, 1.0, 1.0)];
        let mut hidden: Vec<InstanceId> = Vec::new();
        // The options: each one's own cell (its backing, its button).
        let option_part = |clip: InstanceId, name: &str| child(child(child(clip, "mcCell")?, "mcCell")?, name);
        let mut widths: Vec<f32> = Vec::new();
        // (each option's box (its backing) as drawn, by its clip's name: the Suit and the Board are clipInstance_0
        // and _1)
        let mut rows: Vec<(String, RectF)> = Vec::new();
        let mut option_icons: Vec<(f32, InstanceId)> = Vec::new();
        let mut options_bottom = f32::MIN;
        for clip in kids(menu) {
            let shown = player.get(clip).is_some_and(|i| i.visible);
            if let Some(b) = option_part(clip, "mcBackerContainer").and_then(&win)
                && b.x1 - b.x0 > 1.0
            {
                widths.push(b.x1 - b.x0);
                if let Some(i) = player.get(clip) {
                    rows.push((i.name.clone(), b));
                }
                if let Some(icons) = option_part(clip, "mcSlots") {
                    option_icons.push((b.x1 - b.x0, icons));
                }
                if shown {
                    options_bottom = options_bottom.max(b.y1);
                }
            }
            // (no A button at the options' right ends)
            if let Some(btn) = option_part(clip, "mcButton") {
                hidden.push(btn);
            }
        }
        // (the Survival box just under the options (the last, Mods), not down by the view's bottom)
        let options_bottom = match kept.and_then(|a| a.2) {
            Some(b) => Some(b),
            None => (options_bottom > f32::MIN).then_some(options_bottom),
        };
        if let Ok(mut a) = ANCHORS.lock()
            && kept.is_none_or(|k| k.2.is_none())
        {
            *a = Some((key, start_top, options_bottom));
        }
        let surv_dy = options_bottom.map_or(0.0, |b| (b + gap * 0.6 - surv.y0).min(0.0)) - SURVIVAL_UP_PX;
        let surv_dx = column - surv.x0 + SURVIVAL_RIGHT_PX;
        moved.push((survival, surv_dx, surv_dy, 1.0, 1.0));
        // The selection highlight goes with the options. (While the menu comes on (back from the full list, say) it waits
        // off to the left, where the options used to be, till the menu puts it on its option: not shown till then.)
        let mut highlight_waiting = false;
        // Which box is highlighted (a highlighted box is drawn a little longer): the Suit or the Board, by the two
        // side by side (one of them plain); the Gear and Mods options (longer, with their slots) and Start Run, each
        // by the shortest it's been seen.
        // (worked out afresh for another size of screen)
        #[allow(clippy::type_complexity)]
        static SHORTEST: std::sync::Mutex<(Option<(i32, i32)>, Vec<(String, f32)>)> =
            std::sync::Mutex::new((None, Vec::new()));
        let plain_rows: Vec<f32> = rows
            .iter()
            .filter(|(n, _)| n == "clipInstance_0" || n == "clipInstance_1")
            .map(|(_, b)| b.x1 - b.x0)
            .collect();
        let plain_w = plain_rows.iter().copied().fold(f32::MAX, f32::min);
        let plain_lit_w = plain_rows.iter().copied().filter(|&w| w > plain_w * 1.02).fold(0.0f32, f32::max);
        let plain_lit = plain_rows.len() == 2 && plain_lit_w > 0.0;
        let start_box = child(advance, "mcBackerContainer").and_then(|b| Some((b, win(b)?)));
        let mut other_lit = false;
        let mut start_grown = false;
        if let Ok(mut kept) = SHORTEST.lock() {
            if kept.0 != Some(key) {
                *kept = (Some(key), Vec::new());
            }
            let shortest = &mut kept.1;
            let mut grown = |name: &str, w: f32| -> bool {
                match shortest.iter_mut().find(|(n, _)| n == name) {
                    Some((_, s)) => {
                        *s = s.min(w);
                        w > *s * 1.02
                    }
                    None => {
                        shortest.push((name.to_string(), w));
                        false
                    }
                }
            };
            for (n, b) in &rows {
                if n != "clipInstance_0" && n != "clipInstance_1" && grown(n, b.x1 - b.x0) {
                    other_lit = true;
                }
            }
            if let Some((_, b)) = start_box {
                start_grown = grown("start run", b.x1 - b.x0);
            }
        }
        // (not while the shop button has the highlight: then none of the options has it)
        let start_lit = !rows.is_empty() && !shop_focus() && (start_grown || (!plain_lit && !other_lit));
        START_RUN_LIT.store(start_lit, std::sync::atomic::Ordering::Relaxed);
        GEAR_STEPS_UP.store(true, std::sync::atomic::Ordering::Relaxed);
        // (the Suit's or the Board's box as long as it's drawn highlighted, for Start Run's)
        static PLAIN_LIT_W: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
        if plain_lit && let Ok(mut w) = PLAIN_LIT_W.lock() {
            *w = Some(plain_lit_w);
        }
        // The Gear option as long as the Mods option (one slot longer), its title as far along; the Survival box,
        // made smaller, in the slot's space that leaves between its last slot and its title.
        let option = |name: &str| kids(menu).into_iter().find(|&k| player.get(k).is_some_and(|i| i.name == name));
        // (an option highlighted: its backing on its highlighted frames)
        let lit_option = |opt: InstanceId| {
            option_part(opt, "mcBackerContainer")
                .and_then(|c| child(c, "mcBacker"))
                .and_then(|b| timeline_section(player, b))
                .is_some_and(|s| s == "selected")
        };
        // (each option's box as long as it was last drawn plain)
        static PLAIN_SEEN: std::sync::Mutex<Vec<(String, f32)>> = std::sync::Mutex::new(Vec::new());
        for name in ["clipInstance_0", "clipInstance_1", "clipInstance_2", "clipInstance_3", "clipInstance_4"] {
            if let Some(opt) = option(name)
                && !lit_option(opt)
                && let Some(b) = option_part(opt, "mcBackerContainer").and_then(&win)
                && b.x1 - b.x0 > 1.0
                && let Ok(mut seen) = PLAIN_SEEN.lock()
            {
                match seen.iter_mut().find(|(n, _)| n == name) {
                    Some((_, w)) => *w = b.x1 - b.x0,
                    None => seen.push((name.to_string(), b.x1 - b.x0)),
                }
            }
        }
        let plain_width = |name: &str| {
            let seen = PLAIN_SEEN.lock().ok().and_then(|s| s.iter().find(|(n, _)| n == name).map(|(_, w)| *w));
            seen.or_else(|| {
                if (name == "clipInstance_0" || name == "clipInstance_1") && plain_w < f32::MAX {
                    return Some(plain_w);
                }
                SHORTEST.lock().ok().and_then(|s| s.1.iter().find(|(n, _)| n == name).map(|(_, w)| *w))
            })
        };
        // (each option's left end as last seen plain: highlighted, an option's box can be drawn further left)
        static PLAIN_X0: std::sync::Mutex<Vec<(String, f32)>> = std::sync::Mutex::new(Vec::new());
        let plain_x0 = |name: &str, lit: bool, b: RectF| -> f32 {
            let Ok(mut kept) = PLAIN_X0.lock() else { return b.x0 };
            match kept.iter_mut().find(|(n, _)| n == name) {
                Some((_, x)) => {
                    if !lit {
                        *x = b.x0;
                    }
                    *x
                }
                None => {
                    kept.push((name.to_string(), b.x0));
                    b.x0
                }
            }
        };
        // (each option's right end as last seen plain)
        let plain_right = |name: &str, opt: InstanceId, b: RectF| {
            plain_x0(name, lit_option(opt), b) + plain_width(name).unwrap_or(b.x1 - b.x0)
        };
        // (the options drawn longer: their rows and by how much, for the highlight on them and what's beside them)
        let mut longer_rows: Vec<(f32, f32, f32, f32)> = Vec::new();
        // (a highlighted option's right end further right than plain by as much as the Suit's or the Board's is,
        // highlighted: as last seen; till then the disc's, a fraction of their length)
        static SUIT_RIGHT_EXTRA: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
        for name in ["clipInstance_0", "clipInstance_1"] {
            if let Some(opt) = option(name)
                && lit_option(opt)
                && let Some(b) = option_part(opt, "mcBackerContainer").and_then(&win)
            {
                let extra = b.x1 - plain_right(name, opt, b);
                if extra > 0.5
                    && let Ok(mut e) = SUIT_RIGHT_EXTRA.lock()
                {
                    *e = Some(extra);
                }
            }
        }
        let suit_extra = SUIT_RIGHT_EXTRA
            .lock()
            .ok()
            .and_then(|e| *e)
            .or((plain_w < f32::MAX).then_some(plain_w * SUIT_LIT_EXTRA))
            .unwrap_or(0.0);
        // (a box made longer by its backing's own size: it's drawn in nine pieces, its ends (its arrow) kept as they
        // are, not stretched with it)
        let backing = |c: InstanceId| {
            child(c, "mcBacker").filter(|&b| player.get(b).is_some_and(|i| i.scale9.is_some())).unwrap_or(c)
        };
        let mut late = None;
        let mut panel_open = false;
        let mut mods_right_plain = None;
        let mut note = String::new();
        // The Geotags option (the fifth) as long as the Mods option, its title as far along, and highlighted further
        // right by as much as the Suit or the Board, as the Gear option is.
        if let (Some(tag_opt), Some(mods_opt)) = (option("clipInstance_4"), option("clipInstance_3"))
            && let (Some(tag_box), Some(mods_box)) =
                (option_part(tag_opt, "mcBackerContainer"), option_part(mods_opt, "mcBackerContainer"))
            && let (Some(tb), Some(mb)) = (win(tag_box), win(mods_box))
            && let (Some(tag_title), Some(mods_title)) =
                (option_part(tag_opt, "mcTitle"), option_part(mods_opt, "mcTitle"))
            && let (Some(tt), Some(mt)) = (win(tag_title), win(mods_title))
        {
            let right = plain_right("clipInstance_3", mods_opt, mb);
            let now_w = (tb.x1 - tb.x0).max(1.0);
            let target = right + (if lit_option(tag_opt) { suit_extra } else { 0.0 }) - tb.x0;
            if target > 1.0 {
                moved.push((backing(tag_box), 0.0, 0.0, target / now_w, 1.0));
                moved.push((tag_title, (mt.x0 - mb.x0) - (tt.x0 - tb.x0), 0.0, 1.0, 1.0));
                longer_rows.push((tb.y0, tb.y1, target - now_w, now_w));
            }
        }
        // (the Mods option: its box, where it ends plain, and its title's place in its box; with none shown (a World
        // Tour event's equipment screen has no Mods), as it would be: the Gear option one of its slots longer)
        let mods_opt_shown = option("clipInstance_3").filter(|&o| player.get(o).is_some_and(|i| i.visible));
        let gear_step = option("clipInstance_2").and_then(|g| option_part(g, "mcSlots")).and_then(|sl| {
            let a = child(sl, "mcSlot0").and_then(&win)?;
            let b = child(sl, "mcSlot1").and_then(&win)?;
            (b.x0 - a.x0 > 1.0).then_some(b.x0 - a.x0)
        });
        let mods_plain_w = match mods_opt_shown {
            Some(_) => plain_width("clipInstance_3"),
            None => plain_width("clipInstance_2").zip(gear_step).map(|(w, s)| w + s),
        };
        if let Some(gear_opt) = option("clipInstance_2")
            && let Some(gear_box) = option_part(gear_opt, "mcBackerContainer")
            && let Some(gb) = win(gear_box)
            && let Some(gear_title) = option_part(gear_opt, "mcTitle")
            && let Some(gt) = win(gear_title)
            && let Some((mods, right, mods_title_at)) = match mods_opt_shown {
                Some(mods_opt) => (|| {
                    let mods_box = option_part(mods_opt, "mcBackerContainer")?;
                    let mb = win(mods_box)?;
                    let mt = win(option_part(mods_opt, "mcTitle")?)?;
                    Some((Some((mods_opt, mods_box, mb)), plain_right("clipInstance_3", mods_opt, mb), mt.x0 - mb.x0))
                })(),
                None => gear_step
                    .map(|step| (None, plain_right("clipInstance_2", gear_opt, gb) + step, (gt.x0 - gb.x0) + step)),
            }
        {
            // (both ending where the Mods option does plain, and highlighted further right by as much as the Suit or
            // the Board)
            mods_right_plain = Some(right);
            let gear_lit = lit_option(gear_opt);
            let now_w = (gb.x1 - gb.x0).max(1.0);
            let gear_target = right + (if gear_lit { suit_extra } else { 0.0 }) - gb.x0;
            let mut mods_note = String::from("none shown");
            if let Some((mods_opt, mods_box, mb)) = mods {
                let mods_lit = lit_option(mods_opt);
                let mods_now = (mb.x1 - mb.x0).max(1.0);
                if mods_lit {
                    let mods_target = right + suit_extra - mb.x0;
                    moved.push((backing(mods_box), 0.0, 0.0, mods_target / mods_now, 1.0));
                    longer_rows.push((mb.y0, mb.y1, mods_target - mods_now, mods_now));
                }
                mods_note = format!("now {:.1}..{:.1}{}", mb.x0, mb.x1, if mods_lit { " highlighted" } else { "" });
            }
            note = format!(
                "options: Mods plain ends {right:.1}, {mods_note}; Gear now {:.1}..{:.1}{} drawn to {:.1}; \
                 highlighted further by {suit_extra:.1} (px)",
                gb.x0,
                gb.x1,
                if gear_lit { " highlighted" } else { "" },
                gb.x0 + gear_target,
            );
            if gear_target > 1.0 {
                moved.push((backing(gear_box), 0.0, 0.0, gear_target / now_w, 1.0));
                let title_dx = mods_title_at - (gt.x0 - gb.x0);
                moved.push((gear_title, title_dx, 0.0, 1.0, 1.0));
                longer_rows.push((gb.y0, gb.y1, gear_target - now_w, now_w));
                // (the Survival box in the space: as large as fits, in its middle, drawn over the option)
                let last_slot = option_part(gear_opt, "mcSlots").and_then(|sl| child(sl, "mcSlot2")).and_then(&win);
                if let Some(slot) = last_slot {
                    let pad = gap * 0.3;
                    // (where the option's drawn: the menu moved)
                    let (tx0, tx1) = (slot.x1 + menu_dx + pad, gt.x0 + title_dx + menu_dx - pad);
                    let (ty0, ty1) = (slot.y0, slot.y1);
                    // (no box behind it: its title over its chance and its Optimize button, side by side, as large as
                    // fits, in the space's middle)
                    let text_ink_in = |parent: InstanceId, name: &str| -> Option<(InstanceId, RectF)> {
                        let clip = child(parent, name)?;
                        let InstanceKind::Sprite(s) = &player.get(clip)?.kind else { return None };
                        let field =
                            s.children.values().copied().find(|&k| {
                                player.get(k).is_some_and(|i| matches!(i.kind, InstanceKind::EditText(_)))
                            })?;
                        let InstanceKind::EditText(t) = &player.get(field)?.kind else { return None };
                        let mut b = RectF::EMPTY;
                        for g in &t.layout.glyphs {
                            let size = g.scale * crate::text::em_units(&g.font);
                            b.add_point(g.x, g.y - size * 0.74);
                            b.add_point(g.x + g.ink_right.max(g.advance * 0.5), g.y + size * 0.04);
                        }
                        (!b.is_empty()).then(|| (clip, b.transform(&to_window(field))))
                    };
                    let text_ink = |name: &str| text_ink_in(survival, name);
                    // (the Optimize button as seen: its button and its word, not its backings' full size)
                    let action = child(survival, "mcSurvivalAction").and_then(|a| {
                        let icon = child(a, "mcCallout").and_then(&win);
                        let word = text_ink_in(a, "mcActionTitle").map(|w| w.1);
                        let b = match (icon, word) {
                            (Some(i), Some(w)) => i.union(&w),
                            (i, w) => i.or(w).or_else(|| win(a))?,
                        };
                        Some((a, b))
                    });
                    let parts = text_ink("mcSurvivalTitle").zip(text_ink("mcSurvivalProbability"));
                    let _ = action;
                    if let Some(((tc, tb), (pc, pb))) = parts
                        && tx1 - tx0 > 4.0
                        && ty1 - ty0 > 4.0
                    {
                        // (no box, and no Optimize button (X does nothing here))
                        // (and no low-survival warning under it)
                        for part in ["mcBacker", "mcSurvivalFrame", "mcSurvivalAction", "mcWarning"] {
                            if let Some(b) = child(survival, part) {
                                hidden.push(b);
                            }
                        }
                        // (the chance larger than the title, under its middle)
                        let m = (tb.height() * SURVIVAL_CHANCE_SIZE / pb.height().max(1e-3)).clamp(1.0, 3.0);
                        let (pb_w, pb_h) = (pb.width() * m, pb.height() * m);
                        let gap_y = tb.height() * 0.15;
                        let (w, h) = (tb.width().max(pb_w), tb.height() + gap_y + pb_h);
                        if w > 1.0 && h > 1.0 {
                            let k = ((tx1 - tx0) / w).min((ty1 - ty0) / h) * 0.9;
                            let cx = (tx0 + tx1) * 0.5;
                            let to = Mat2d::translate(tx0, ty0)
                                .mul(&Mat2d::scale(k, k))
                                .mul(&Mat2d::translate(-surv.x0, -surv.y0));
                            // (each part moved from where the whole's scaling puts it to its place)
                            let at = |b: RectF| (tx0 + (b.x0 - surv.x0) * k, ty0 + (b.y0 - surv.y0) * k);
                            // (the title near the top: any room left over mostly under the chance)
                            let top = ty0 + ((ty1 - ty0) - h * k).max(0.0) * 0.25;
                            let place = |b: RectF, x: f32, y: f32| {
                                let (ax, ay) = at(b);
                                (x - ax, y - ay)
                            };
                            let (dx, dy) = place(tb, cx - tb.width() * k * 0.5, top);
                            moved.push((tc, dx, dy, 1.0, 1.0));
                            // (scaled about its own clip's corner: where its seen part goes, worked from that)
                            let c = win(pc).unwrap_or(pb);
                            let (bx, by) = (pb.x0 - c.x0, pb.y0 - c.y0);
                            // (in the middle between the title's bottom and the slots' beside it)
                            let below = top + tb.height() * k;
                            let (x, y) = (cx - pb_w * k * 0.5, below + ((ty1 - below) - pb_h * k).max(0.0) * 0.5);
                            let (dx, dy) = place(c, x - bx * m * k, y - by * m * k);
                            moved.push((pc, dx, dy, m, m));
                            moved.retain(|m| m.0 != survival);
                            late = Some((survival, slots, to));
                        }
                    }
                }
            }
        }
        // The Suit and the Board options moved right, their right ends level with the Gear and Mods options' (as they
        // are plain: the same move highlighted).
        let mut shifted: Vec<(f32, f32, f32)> = Vec::new();
        if let Some(mods_right) = mods_right_plain {
            for name in ["clipInstance_0", "clipInstance_1"] {
                if let Some(opt) = option(name)
                    && let Some(b) = option_part(opt, "mcBackerContainer").and_then(&win)
                {
                    let dx = mods_right - plain_right(name, opt, b);
                    if dx > 0.5 {
                        moved.push((opt, dx, 0.0, 1.0, 1.0));
                        shifted.push((b.y0, b.y1, dx));
                    }
                }
            }
        } else if let (Some(suit), Some(board)) = (option("clipInstance_0"), option("clipInstance_1"))
            && let (Some(sb), Some(bb)) = (
                option_part(suit, "mcBackerContainer").and_then(&win),
                option_part(board, "mcBackerContainer").and_then(&win),
            )
        {
            // (no Gear option yet (a World Tour's first events): the Suit and the Board moved right by the shop
            // button's width, a square as tall as the two of them, so it has its place beside them)
            let spacing = (bb.y0 - sb.y1).max(0.0);
            let dx = (bb.y1 - sb.y0) + spacing;
            for (opt, b) in [(suit, sb), (board, bb)] {
                moved.push((opt, dx, 0.0, 1.0, 1.0));
                shifted.push((b.y0, b.y1, dx));
            }
        }
        // (Start Run: from its left end as last seen plain, half the Mods option's length)
        static START_X0: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
        let start_target = start_box.zip(mods_plain_w).map(|((_, b), mods_w)| {
            let x0 = match START_X0.lock() {
                Ok(mut kept) => {
                    if !start_lit || kept.is_none() {
                        *kept = Some(b.x0);
                    }
                    kept.unwrap_or(b.x0)
                }
                Err(_) => b.x0,
            };
            // (highlighted as long as plain: Start Run keeps its shape, the highlight's frame and glow round it)
            x0 + mods_w * 0.5 - b.x0
        });
        // (Start Run's box as drawn: its left edge the options', half the Mods option's length)
        let options_x0 = rows.iter().find(|(n, _)| n == "clipInstance_2").map_or(column, |(_, g)| g.x0 + menu_dx);
        // (its top and bottom as plain: highlighted, its box's picture is a little taller; what's placed by it (the
        // event's tab) stays put)
        // (a highlighted box, taller, is never taken for its plain one (coming onto the steps, Start Run highlighted before
        // it's ever been seen plain, the shop button under it would start lower, then jump up): its plain one is the
        // shortest seen (for this size of screen); none seen yet, its plain height worked out from its highlighted one)
        #[allow(clippy::type_complexity)]
        static START_Y: std::sync::Mutex<Option<((i32, i32), f32, f32)>> = std::sync::Mutex::new(None);
        let start_y = start_box.map(|(_, b)| match START_Y.lock() {
            Ok(mut kept) => {
                let lit_now = START_RUN_LIT.load(std::sync::atomic::Ordering::Relaxed) || start_lit;
                let h = b.y1 - b.y0;
                let mine = kept.filter(|k| k.0 == key);
                let take = match mine {
                    // (within half the highlighted one's extra height: plain)
                    Some(k) => h <= (k.2 - k.1) * (1.0 + (START_LIT_TALLER - 1.0) * 0.5),
                    None => true,
                };
                if take {
                    let (y0, y1) = if mine.is_none() && lit_now {
                        let (mid, half) = ((b.y0 + b.y1) * 0.5, h * 0.5 / START_LIT_TALLER);
                        (mid - half, mid + half)
                    } else {
                        (b.y0, b.y1)
                    };
                    *kept = Some((key, y0, y1));
                }
                kept.map_or((b.y0, b.y1), |k| (k.1, k.2))
            }
            Err(_) => (b.y0, b.y1),
        });
        let start_rect = start_y
            .zip(mods_plain_w)
            .map(|((y0, y1), mods_w)| RectF::new(options_x0, y0, options_x0 + mods_w * 0.5, y1));
        if let Ok(mut d) = START_DRAWN.lock() {
            *d = start_rect;
        }
        if let (Some(w), Some((_, b))) = (start_target, start_box) {
            longer_rows.push((adv.y0, adv.y1, w - (b.x1 - b.x0), b.x1 - b.x0));
        }
        // (logged as it changes, not more than twice a second)
        static NOTED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        if let Ok(mut n) = GEAR_OPTIONS_NOTE.lock()
            && n.0 != note
            && let Ok(mut at) = NOTED.lock()
            && at.is_none_or(|t| t.elapsed().as_secs_f32() > 0.5)
        {
            *at = Some(std::time::Instant::now());
            *n = (note, true);
        }
        // The shop button: left of the Suit and the Board options, its left edge the Start Run, Gear and Mods options',
        // with the space the options have between them above it (under Start Run), right of it (before the Suit and
        // the Board) and under it (over Gear).
        let row_of = |name: &str| rows.iter().find(|(n, _)| n == name).map(|(_, b)| *b);
        // (from the options' boxes as plain (a highlighted one's picture is a little larger), so the button doesn't
        // move as the highlight goes by)
        static PLAIN_ROWS: std::sync::Mutex<Vec<(String, RectF)>> = std::sync::Mutex::new(Vec::new());
        let plain_row = |name: &str| -> Option<RectF> {
            let now = row_of(name)?;
            let lit = option(name).is_some_and(&lit_option);
            let mut kept = PLAIN_ROWS.lock().ok()?;
            match kept.iter_mut().find(|(n, _)| n == name) {
                Some(e) if lit => Some(e.1),
                Some(e) => {
                    e.1 = now;
                    Some(now)
                }
                None => {
                    kept.push((name.to_string(), now));
                    Some(now)
                }
            }
        };
        let shop_rect = plain_row("clipInstance_0").zip(plain_row("clipInstance_1")).and_then(|(suit, board)| {
            let mid = (suit.y0 + suit.y1) * 0.5;
            let shift = shifted.iter().find(|r| mid > r.0 && mid < r.1).map_or(0.0, |r| r.2);
            let spacing = (board.y0 - suit.y1).max(0.0);
            let gear = plain_row("clipInstance_2");
            let x0 = gear.map_or(column, |g| g.x0 + menu_dx);
            let x1 = suit.x0 + menu_dx + shift - spacing;
            let y0 = start_y.map_or(suit.y0, |(_, y1)| y1 + spacing);
            let y1 = gear.map_or(board.y1, |g| g.y0 - spacing);
            (x1 - x0 > 8.0 && y1 - y0 > 8.0).then(|| RectF::new(x0, y0, x1, y1))
        });
        // (a plain option's backing, its own nine pieces, for the shop button; and the drawing's scale where it is)
        let shop_backing = ["clipInstance_1", "clipInstance_0", "clipInstance_3", "clipInstance_2"]
            .into_iter()
            .filter_map(&option)
            .find(|&o| !lit_option(o))
            .and_then(|o| option_part(o, "mcBackerContainer"))
            .and_then(|c| child(c, "mcBacker"))
            .filter(|&b| player.get(b).is_some_and(|i| i.scale9.is_some()))
            .and_then(|b| Some((b, to_window(player.get(b)?.parent?).x_scale())));
        // (the options' highlight on the shop button while it has it: its nine-piece parts made its size)
        let mut highlight_on_shop = false;
        if shop_focus()
            && let Some(h) = child(slots, "mcHighlight")
        {
            let parts: Vec<(InstanceId, RectF)> = kids(h)
                .into_iter()
                .filter(|&c| player.get(c).is_some_and(|i| i.scale9.is_some() && i.visible))
                .filter_map(|c| Some((c, win(c)?)))
                .collect();
            // (its box the smallest of them: its glow around it)
            let frame = parts
                .iter()
                .map(|p| p.1)
                .min_by(|a, b| ((a.x1 - a.x0) * (a.y1 - a.y0)).total_cmp(&((b.x1 - b.x0) * (b.y1 - b.y0))));
            // (not the slots' highlight (it pulses, square): the button's own box drawn highlighted, as the options' are)
            let seen: Option<RectF> = None;
            match (seen, frame) {
                (Some(rect), Some(frame)) if frame.x1 - frame.x0 > 1.0 && frame.y1 - frame.y0 > 1.0 => {
                    let (more_x, more_y) =
                        (rect.width() - (frame.x1 - frame.x0), rect.height() - (frame.y1 - frame.y0));
                    for (part, pb) in &parts {
                        let (pw, ph) = (pb.x1 - pb.x0, pb.y1 - pb.y0);
                        if pw > 1.0 && ph > 1.0 {
                            let (dx, dy) = even_overhang(frame, *pb);
                            moved.push((*part, dx, dy, ((pw + more_x) / pw).max(0.05), ((ph + more_y) / ph).max(0.05)));
                        }
                    }
                    moved.push((h, rect.x0 - frame.x0, rect.y0 - frame.y0, 1.0, 1.0));
                    highlight_on_shop = true;
                }
                _ => hidden.push(h),
            }
        }
        // (the options' highlight on Start Run: its frame and glow round Start Run's box as drawn, no longer)
        let mut highlight_fitted = false;
        if start_lit
            && !highlight_on_shop
            && let Some(rect) = start_rect
            && let Some(h) = child(slots, "mcHighlight")
            && win(h).is_some_and(|b| {
                let mid = (b.y0 + b.y1) * 0.5;
                mid > adv.y0 && mid < adv.y1
            })
        {
            let parts: Vec<(InstanceId, RectF)> = kids(h)
                .into_iter()
                .filter(|&c| player.get(c).is_some_and(|i| i.scale9.is_some() && i.visible))
                .filter_map(|c| Some((c, win(c)?)))
                .collect();
            let frame = parts
                .iter()
                .map(|p| p.1)
                .min_by(|a, b| ((a.x1 - a.x0) * (a.y1 - a.y0)).total_cmp(&((b.x1 - b.x0) * (b.y1 - b.y0))));
            if let Some(frame) = frame.filter(|f| f.x1 - f.x0 > 1.0 && f.y1 - f.y0 > 1.0) {
                let (more_x, more_y) = (rect.width() - (frame.x1 - frame.x0), rect.height() - (frame.y1 - frame.y0));
                for (part, pb) in &parts {
                    let (pw, ph) = (pb.x1 - pb.x0, pb.y1 - pb.y0);
                    if pw > 1.0 && ph > 1.0 {
                        let (dx, dy) = even_overhang(frame, *pb);
                        moved.push((*part, dx, dy, ((pw + more_x) / pw).max(0.05), ((ph + more_y) / ph).max(0.05)));
                    }
                }
                moved.push((h, rect.x0 - frame.x0, rect.y0 - frame.y0, 1.0, 1.0));
                HIGHLIGHT_ON_START.store(true, std::sync::atomic::Ordering::Relaxed);
                highlight_fitted = true;
            }
        }
        // (the event's tab (the drop selector's) right of Start Run, as tall as it, out to the options' right end: its
        // box as seen with the options' own room round theirs, so the gap to Start Run is theirs between them)
        let mut event_backing = None;
        // (as tall as Start Run's box is drawn plain (highlighted, it's laid out a little taller): taken while it's
        // plain, kept while it's highlighted, so the tab doesn't change size as the highlight comes and goes)
        static EVENT_ROW: std::sync::Mutex<Option<(f32, f32, f32)>> = std::sync::Mutex::new(None);
        let start_rect = start_rect.map(|r| {
            let Ok(mut kept) = EVENT_ROW.lock() else { return r };
            let lit = START_RUN_LIT.load(std::sync::atomic::Ordering::Relaxed) || start_lit;
            // (kept for where Start Run is (its left end): another layout, taken again)
            if !lit {
                *kept = Some((r.x0, r.y0, r.y1));
            } else if kept.is_none_or(|k| (k.0 - r.x0).abs() > 1.0) {
                // (not seen plain yet (Start Run highlighted as the steps open): its plain height from its highlighted
                // one (that much shorter, about its middle), till it's seen)
                let (mid, half) = ((r.y0 + r.y1) * 0.5, r.height() * 0.5 / START_LIT_TALLER);
                *kept = Some((r.x0, mid - half, mid + half));
            }
            kept.map_or(r, |k| RectF::new(r.x0, k.1, r.x1, k.2))
        });
        if let Some(rect) = start_rect {
            let m = rect.height() * OPTION_ROOM;
            let right = mods_right_plain.map_or(rect.x1 + rect.width(), |r| r + menu_dx);
            // (its box: an option's picture, the options' gap (between their pictures) right of Start Run's)
            let gap = plain_row("clipInstance_0")
                .zip(plain_row("clipInstance_1"))
                .map_or(0.0, |(suit, board)| (board.y0 - suit.y1).max(0.0));
            let pic = RectF::new(rect.x1 + gap, rect.y0, right, rect.y1);
            if pic.width() > 8.0 {
                event_backing = Some((pic, shop_backing));
            }
            let target = RectF::new(rect.x1 + m, rect.y0 + m, right - m, rect.y1 - m);
            if target.width() > 8.0 && target.height() > 8.0 {
                event_tab_beside(lib, player, &win, &kids, target, &mut moved);
            }
        }
        // (the highlighted option's right end and top, as drawn: the item's information shown beside it)
        let info_at = child(slots, "mcHighlight").and_then(&win).and_then(|hb| {
            let mid_y = (hb.y0 + hb.y1) * 0.5;
            let (name, b) = rows.iter().find(|(_, b)| mid_y > b.y0 && mid_y < b.y1)?;
            let shift = shifted.iter().find(|r| mid_y > r.0 && mid_y < r.1).map_or(0.0, |r| r.2);
            let longer = longer_rows.iter().find(|r| mid_y > r.0 && mid_y < r.1).map_or(0.0, |r| r.2);
            let _ = name;
            Some((b.x1 + menu_dx + shift + longer, b.y0))
        });
        if let Some(h) =
            child(slots, "mcHighlight").filter(|_| !highlight_on_shop && !shop_focus() && !highlight_fitted)
        {
            // (on any of an option's slots: the Gear and Mods options' last slots are well right of the menu's left)
            let on_options = win(h).is_none_or(|b| {
                let mid = (b.x0 + b.x1) * 0.5;
                mid > men.x0 - u * 0.25 && mid < men.x1.max(men.x0 + u * 0.6) + u * 0.5
            });
            if on_options {
                // (on Start Run: as long as on the Suit or the Board, so Start Run highlighted is as long as they are)
                static PLAIN_HIGHLIGHT: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
                let mut kx = 1.0;
                if let Some(b) = win(h)
                    && b.x1 - b.x0 > 1.0
                {
                    let mid_y = (b.y0 + b.y1) * 0.5;
                    if plain_lit && let Ok(mut w) = PLAIN_HIGHLIGHT.lock() {
                        *w = Some(b.x1 - b.x0);
                    } else if start_lit && mid_y > adv.y0 && mid_y < adv.y1 {
                        HIGHLIGHT_ON_START.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
                // (on an option drawn longer (Start Run, Gear, Mods), as long as it's drawn; on the Suit or the Board, as
                // far right as they are)
                let mut dx = menu_dx;
                if let Some(b) = win(h) {
                    let mid_y = (b.y0 + b.y1) * 0.5;
                    let hw = (b.x1 - b.x0).max(1.0);
                    // (only a highlight round the whole option, not one on one of its slots)
                    if let Some(&(_, _, longer, box_w)) = longer_rows.iter().find(|r| mid_y > r.0 && mid_y < r.1)
                        && hw > box_w * 0.6
                        && hw + longer > 1.0
                    {
                        // (its parts drawn in nine pieces made longer each, their ends (its arrow) kept as they are;
                        // any other part stretched)
                        let parts: Vec<InstanceId> = kids(h)
                            .into_iter()
                            .filter(|&c| player.get(c).is_some_and(|i| i.scale9.is_some()))
                            .collect();
                        if parts.is_empty() {
                            kx *= (hw + longer) / hw;
                        }
                        for part in parts {
                            if let Some(pb) = win(part)
                                && pb.x1 - pb.x0 > 1.0
                            {
                                let pw = pb.x1 - pb.x0;
                                moved.push((part, 0.0, 0.0, ((pw + longer) / pw).max(0.05), 1.0));
                            }
                        }
                    }
                    if let Some(&(_, _, more)) = shifted.iter().find(|r| mid_y > r.0 && mid_y < r.1) {
                        dx += more;
                    }
                }
                // (the highlighted option, as drawn: where the suit window opens from, and goes back to)
                if let Some(b) = win(h)
                    && let Ok(mut o) = WINDOW_FROM.lock()
                {
                    *o = Some(RectF::new(b.x0 + dx, b.y0, b.x0 + dx + (b.x1 - b.x0) * kx, b.y1));
                }
                moved.push((h, dx, 0.0, kx, 1.0));
                if slot_stepping() {
                    hidden.push(h);
                }
            } else {
                highlight_waiting = true;
                hidden.push(h);
            }
        }
        // (and meanwhile, just back from the full list, the options' pictures come on bright before the menu dims those
        // not chosen: those not chosen not shown till it has)
        let from_full_list =
            LEFT_FULL_LIST.lock().ok().and_then(|t| *t).is_some_and(|t| t.elapsed().as_secs_f32() < 1.5);
        if highlight_waiting && from_full_list {
            let wide = option_icons.iter().map(|o| o.0).fold(0.0f32, f32::max);
            let narrow = option_icons.iter().map(|o| o.0).fold(f32::MAX, f32::min);
            for &(w, icons) in &option_icons {
                if !(wide > narrow * 1.02 && w >= wide - 0.5) {
                    hidden.push(icons);
                }
            }
        }
        // Start Run half as long as the Gear and Mods options, highlighted longer by as much as the Suit or the Board.
        if let Some((bk, b)) = start_box
            && let Some(w) = start_target
            && b.x1 - b.x0 > 1.0
        {
            moved.push((backing(bk), 0.0, 0.0, w / (b.x1 - b.x0), 1.0));
        }
        if let Some(btn) = child(advance, "mcButton") {
            hidden.push(btn);
        }
        // The pop-ups (equipment panel, item info) and the hovered item's description beside the options.
        // (the suit window over the options, its left edge on theirs: its frame's left edge, not its pointer's)
        // (only while it's open with its lists: the item's name and perk shown alone stay right of the options)
        if let Some(p) = child(root, "mcSelectionPanelContainer") {
            let selection = child(p, "mcSelectionPanel");
            panel_open = selection.is_some_and(|s| {
                timeline_section(player, s).as_deref() != Some("info_only")
                    && child(s, "mcOwned").and_then(|o| player.get(o)).is_some_and(|o| o.visible)
            });
            let open = selection.is_some_and(|s| {
                timeline_section(player, s).as_deref() != Some("info_only")
                    && child(s, "mcOwned").and_then(|o| player.get(o)).is_some_and(|o| o.visible)
            });
            let backer = selection.and_then(|s| child(s, "mcBacker")).filter(|_| open);
            let frame = backer.and_then(|b| child(b, "mcPanel")).and_then(&win);
            let frame_left = frame.map(|f| f.x0);
            // (the item's name and perk shown alone: beside the highlighted option, its name bar level with its top)
            let name_bar = selection
                .filter(|_| !open)
                .and_then(|s| child(s, "mcInfoPanel"))
                .and_then(|i| child(i, "mcGearItemInfo"))
                .and_then(|g| child(g, "mcLevel"))
                .and_then(&win);
            let (dx, dy) = match (frame_left, name_bar.zip(info_at)) {
                // (its top level with the rider's view's frame, left of it: its frame's line, not its bounds' top, a
                // little above it)
                (Some(x), _) => (
                    column - x + WINDOW_RIGHT * 20.0 * stage.x_scale(),
                    frame.map_or(0.0, |f| y0 - f.y0) - WINDOW_LIFT * 20.0 * stage.y_scale(),
                ),
                (None, Some((bar, (right, top)))) => (right + gap * 0.4 - bar.x0, top - bar.y0),
                _ => (menu_dx, 0.0),
            };
            // (the suit window opening from its option, and going back into it: not shown meanwhile, a box drawn
            // growing from the option to the window, or shrinking back)
            let to = frame.map(|f| RectF::new(f.x0 + dx, f.y0 + dy, f.x1 + dx, f.y1 + dy));
            if window_growing(to) {
                hidden.push(p);
            }
            moved.push((p, dx, dy, 1.0, 1.0));
            // (and no pointer from it to the option: its left side a straight edge)
            if let Some(pointer) = backer.and_then(|b| child(b, "mcCategoryPointer")) {
                hidden.push(pointer);
            }
            // (nor the Survival box and the options under it, seen through it or under it, it being shorter)
            // (shutting: shown at once, the box shrinking into them)
            if open && GEAR_EXPANDED.load(std::sync::atomic::Ordering::Relaxed) {
                hidden.extend([survival, menu, advance]);
            }
        }
        if let Some(p) = child(root, "mcBioPrompt") {
            moved.push((p, surv_dx, surv_dy, 1.0, 1.0));
            // (no Y "Attribute Descriptions" prompt)
            if let Some(prompt) = child(p, "mcPrompt") {
                hidden.push(prompt);
            }
        }
        // (nor the button bar under the XP bar: its Y "Attribute Descriptions" on the suits' and boards' lists; Y marks
        // favourites there)
        if let Some(bar) = child(root, "mcButtonCalloutBar") {
            hidden.push(bar);
        }
        // The blue box left of the options (where the model is now): an unnamed tall narrow sprite there.
        for k in kids(root) {
            if player.get(k).is_some_and(|i| i.name.starts_with("instance"))
                && let Some(b) = win(k)
                && b.x0 < card.x1
                && b.x1 - b.x0 < u * 0.5
                && b.y1 - b.y0 > u * 0.8
            {
                hidden.push(k);
            }
        }
        // The view down to where the level's row was; the level in its top left corner and the XP bar along its bottom,
        // edge to edge, both inside its frame.
        let view_bottom = bottom + GEAR_DROP_PX;
        let inset = gap * VIEW_INSET;
        let bar_w = (x1 - x0) - 2.0 * inset;
        moved.push((
            bar,
            x0 + inset - xp.x0,
            view_bottom - inset - xp_h - xp.y0,
            bar_w / (xp.x1 - xp.x0).max(1.0),
            1.0,
        ));
        moved.push((level, x0 + inset * 1.5 - lv.x0, y0 + inset - lv.y0, 1.0, 1.0));
        hidden.extend(kids(cell).into_iter().filter(|&k| k != level && k != bar));
        // (just back from the full list the menu's parts slide back on: the view stays where it was meanwhile)
        let mut view = [x0, y0, x1, view_bottom];
        if from_full_list && let Some(kept) = GEAR_VIEW_RECT.lock().ok().and_then(|v| *v) {
            view = kept;
        }
        // (an equipment screen with no rider step (a World Tour event's) just opened: nothing of the steps shown till
        // the menus have come on and settled (the rider's view not growing with them as they do, its options' slots
        // not showing their pictures' "new" marks before the items are in))
        let held = ssx_core::rider_showcase::no_rider_step() && gear_steps_settling(view);
        if held {
            hidden.extend([slots, survival, cell]);
        } else {
            ssx_core::rider_showcase::found_slot(view);
            set_gear_frame(view, shown_alpha(player, root));
        }
        if let Ok(mut v) = GEAR_VIEW_RECT.lock() {
            *v = Some(view);
        }
        if let Ok(mut l) = DRAWN_LATE.lock() {
            *l = late;
        }
        // (the shop button, the event's tab and the Survival box shown no more than the options are: they fade in
        // with them)
        // (the most shown of them: the highlighted one's box can be on its fading frames, the shop button not faded
        // (nor out of the mouse's reach) as the highlight comes onto the Suit)
        let options_alpha = ["clipInstance_0", "clipInstance_1", "clipInstance_2", "clipInstance_3"]
            .into_iter()
            .filter_map(|n| option(n).and_then(|o| option_part(o, "mcBackerContainer")))
            .map(|b| shown_alpha(player, b))
            .fold(0.0f32, f32::max);
        let faded = Vec::new();
        let tab = TAB.lock().ok().and_then(|t| *t);
        if let Ok(mut a) = OPTIONS_ALPHA.lock() {
            *a = (Some(options_alpha), Some(survival));
        }
        // (the event's tab not over the suit window and its lists; nor while the steps settle, as they come up)
        if (panel_open || held)
            && let Some(t) = tab
        {
            hidden.push(t);
        }
        // (the locked slots where they're drawn: each option's slots past the rider's own)
        let mut locked_rects = Vec::new();
        if !panel_open {
            let locked = LOCKED_SLOTS.lock().map(|l| l.clone()).unwrap_or_default();
            for (i, &(own, all)) in locked.iter().enumerate() {
                let Some(opt) = option(&format!("clipInstance_{i}")) else { continue };
                let Some(slots) = option_part(opt, "mcSlots") else { continue };
                for j in own..all {
                    if let Some(b) = child(slots, &format!("mcSlot{j}")).and_then(&win) {
                        let mid = (b.y0 + b.y1) * 0.5;
                        let shift = shifted.iter().find(|r| mid > r.0 && mid < r.1).map_or(0.0, |r| r.2);
                        let dx = menu_dx + shift;
                        locked_rects.push(RectF::new(b.x0 + dx, b.y0, b.x1 + dx, b.y1));
                    }
                }
            }
        }
        if let Ok(mut l) = LOCKED_RECTS.lock() {
            *l = locked_rects;
        }
        // (where the shop's window opens from, and goes back into)
        if let Some(r) = shop_rect
            && let Ok(mut l) = SHOP_FROM.lock()
        {
            *l = Some(r);
        }
        if let Ok(mut b) = EVENT_BACKING.lock() {
            *b = event_backing;
        }
        SHOP_WINDOW_DRAWN.store(panel_open, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut b) = SHOP_BUTTON.lock() {
            *b = shop_rect.filter(|_| !panel_open && !held).map(|rect| ShopButton {
                rect,
                alpha: shown_alpha(player, root).min(options_alpha),
                backing: shop_backing,
            });
        }
        Some(GearLayout { moved, hidden, faded })
    })();
    // (where the mouse finds the parts moved: each moved part's drawn rectangle and how far it was moved, in the
    // drawing's pixels; the parts hidden)
    let map = layout.as_ref().map(|l| {
        let moved: Vec<(InstanceId, RectF, f32, f32, f32, f32)> = l
            .moved
            .iter()
            .filter_map(|&(id, dx, dy, kx, _)| {
                let b = player.local_bounds(lib, id);
                if b.is_empty() {
                    return None;
                }
                let b = b.transform(&stage.mul(&player.world_matrix(id)));
                let x1 = b.x0 + (b.x1 - b.x0) * kx;
                Some((id, RectF { x0: b.x0 + dx, y0: b.y0 + dy, x1: x1 + dx, y1: b.y1 + dy }, dx, dy, kx, b.x0))
            })
            .collect();
        // (the event's tab and its parts: not the mouse's (the tab lights with Start Run only))
        let tab = TAB.lock().ok().and_then(|t| *t);
        let in_tab = |id: InstanceId| tab.is_some_and(|t| id == t || player.get(id).and_then(|i| i.parent) == Some(t));
        let dead: Vec<RectF> = moved
            .iter()
            .filter(|e: &&(InstanceId, RectF, f32, f32, f32, f32)| tab == Some(e.0))
            .filter_map(|_| EVENT_TAB_DRAWN.lock().ok().and_then(|d| *d))
            .collect();
        let moved = moved.into_iter().filter(|e| !in_tab(e.0)).collect();
        PointerMap { stage: *stage, dead, moved, hidden: l.hidden.clone() }
    });
    if let Ok(mut m) = POINTER_MAP.lock() {
        *m = map;
    }
    if let Ok(mut g) = GEAR.lock() {
        *g = layout;
    }
}

/// The gear steps' parts as the mouse finds them (the 3D Rider Select mod moves and hides some as they're drawn).
struct PointerMap {
    stage: Mat2d,
    /// Where the mouse finds nothing (the event's tab, drawn moved: not the mouse's).
    dead: Vec<RectF>,
    /// Each moved part: where it's drawn (the drawing's pixels), how far it was moved, how much wider, and its left
    /// edge before.
    moved: Vec<(InstanceId, RectF, f32, f32, f32, f32)>,
    hidden: Vec<InstanceId>,
}
static POINTER_MAP: std::sync::Mutex<Option<PointerMap>> = std::sync::Mutex::new(None);

/// A point of the stage (twips) where the mouse is, as the menus have it: on a part the gear steps draw moved, the
/// point the part has there before it's moved.
pub fn pointer_place(at: (f32, f32)) -> (f32, f32) {
    let Ok(m) = POINTER_MAP.lock() else { return at };
    let Some(m) = m.as_ref() else { return at };
    let (x, y) = m.stage.apply(at.0, at.1);
    if m.dead.iter().any(|r| r.contains(x, y)) {
        return (-1.0e7, -1.0e7);
    }
    let hit = m
        .moved
        .iter()
        .filter(|(_, r, ..)| (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y))
        .min_by(|a, b| ((a.1.x1 - a.1.x0) * (a.1.y1 - a.1.y0)).total_cmp(&((b.1.x1 - b.1.x0) * (b.1.y1 - b.1.y0))));
    let Some(&(_, _, dx, dy, kx, left)) = hit else { return at };
    let ux = left + (x - dx - left) / kx.max(1e-3);
    let uy = y - dy;
    match m.stage.inverse() {
        Some(inv) => inv.apply(ux, uy),
        None => at,
    }
}

/// A point of the stage (twips) where the mouse is, as the menus have it for one part (`id`): moved back by however
/// far the part (or the part it's in) is drawn moved on the gear steps.
pub fn pointer_place_for(player: &Player, id: InstanceId, at: (f32, f32)) -> (f32, f32) {
    let Ok(m) = POINTER_MAP.lock() else { return at };
    let Some(m) = m.as_ref() else { return at };
    let mut cur = Some(id);
    let mut n = 0;
    while let Some(i) = cur {
        if let Some(&(_, _, dx, dy, kx, left)) = m.moved.iter().find(|e| e.0 == i) {
            let (x, y) = m.stage.apply(at.0, at.1);
            let ux = left + (x - dx - left) / kx.max(1e-3);
            return match m.stage.inverse() {
                Some(inv) => inv.apply(ux, y - dy),
                None => at,
            };
        }
        cur = player.get(i).and_then(|x| x.parent);
        n += 1;
        if n > 64 {
            break;
        }
    }
    at
}

/// The entries the mouse asks about (the menus' cells), and where each was drawn: this frame's, last frame's (the
/// drawing's pixels), and the stage's place in the drawing.
static POINTER_WATCH: std::sync::Mutex<std::collections::BTreeSet<InstanceId>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());
#[allow(clippy::type_complexity)]
static POINTER_DRAWN: std::sync::Mutex<(
    std::collections::BTreeMap<InstanceId, RectF>,
    std::collections::BTreeMap<InstanceId, RectF>,
    Option<Mat2d>,
)> = std::sync::Mutex::new((std::collections::BTreeMap::new(), std::collections::BTreeMap::new(), None));

/// The entries the mouse asks about from now on.
pub fn pointer_watch(ids: impl IntoIterator<Item = InstanceId>) {
    if let Ok(mut w) = POINTER_WATCH.lock() {
        *w = ids.into_iter().collect();
    }
}

/// More entries the mouse asks about (after [`pointer_watch`], till its next call): the equipment options' slots.
pub fn pointer_watch_more(ids: impl IntoIterator<Item = InstanceId>) {
    if let Ok(mut w) = POINTER_WATCH.lock() {
        w.extend(ids);
    }
}

/// Where an entry the mouse asks about was last drawn, and where the mouse (a point of the stage, twips) is in the
/// same drawing: `None` when it wasn't seen drawn.
pub fn pointer_drawn(id: InstanceId, at: (f32, f32)) -> Option<(RectF, (f32, f32))> {
    let d = POINTER_DRAWN.lock().ok()?;
    let r = *d.1.get(&id)?;
    Some((r, d.2?.apply(at.0, at.1)))
}

/// Whether the gear steps' layout is up (parts drawn moved: the mouse goes by where they're drawn).
pub fn pointer_map_on() -> bool {
    POINTER_MAP.lock().is_ok_and(|m| m.is_some())
}

/// Whether the mouse (a point of the stage, twips) is on an entry where it was last drawn; `None` when it wasn't
/// seen drawn.
pub fn pointer_on_drawn(id: InstanceId, at: (f32, f32)) -> Option<bool> {
    let d = POINTER_DRAWN.lock().ok()?;
    let r = d.1.get(&id)?;
    let (x, y) = d.2?.apply(at.0, at.1);
    Some((r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y))
}

/// How much wider a part is drawn on the gear steps (1 when it isn't).
pub fn pointer_stretch(id: InstanceId) -> f32 {
    POINTER_MAP
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.moved.iter().find(|e| e.0 == id).map(|e| e.4)))
        .unwrap_or(1.0)
}

/// Whether a part (or one it's in) is hidden on the gear steps (not for the mouse).
pub fn pointer_hidden(player: &Player, id: InstanceId) -> bool {
    let Ok(m) = POINTER_MAP.lock() else { return false };
    let Some(m) = m.as_ref() else { return false };
    let mut at = Some(id);
    let mut n = 0;
    while let Some(i) = at {
        if m.hidden.contains(&i) {
            return true;
        }
        at = player.get(i).and_then(|x| x.parent);
        n += 1;
        if n > 64 {
            break;
        }
    }
    false
}

/// Clips with a picture loaded into them, and its address (`img://…`): a full list's item is known by its picture.
/// (With the loaded movie's timeline, so a clip since emptied, or another made in its place, isn't taken for it.)
static LOADED_URLS: std::sync::Mutex<Vec<(InstanceId, String, usize)>> = std::sync::Mutex::new(Vec::new());

/// The timeline a clip shows now (to tell a loaded picture still there).
fn timeline_of(player: &Player, id: InstanceId) -> Option<usize> {
    match player.get(id).map(|i| &i.kind) {
        Some(InstanceKind::Sprite(s)) => Some(Arc::as_ptr(&s.timeline) as usize),
        _ => None,
    }
}

/// A picture (or none: an empty address) loaded into a clip.
pub fn note_loaded(player: &Player, id: InstanceId, url: &str) {
    let timeline = timeline_of(player, id);
    if let Ok(mut l) = LOADED_URLS.lock() {
        l.retain(|x| x.0 != id);
        if !url.is_empty()
            && let Some(t) = timeline
        {
            l.push((id, url.to_string(), t));
            if l.len() > 4096 {
                l.drain(..1024);
            }
        }
    }
}

/// The favourite items' pictures (of the gear lists shown), for the full list's stars.
static FAVOURITE_PICTURES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn set_favourite_pictures(p: Vec<String>) {
    if let Ok(mut f) = FAVOURITE_PICTURES.lock()
        && *f != p
    {
        *f = p;
    }
}

/// The picture loaded into `id` or a clip inside it (a few levels down).
fn picture_in(player: &Player, id: InstanceId) -> Option<String> {
    let loaded = LOADED_URLS.lock().ok()?;
    let mut todo = vec![(id, 0)];
    while let Some((at, depth)) = todo.pop() {
        if let Some(x) = loaded.iter().find(|x| x.0 == at)
            && timeline_of(player, at) == Some(x.2)
        {
            return Some(x.1.clone());
        }
        if depth < 5
            && let Some(InstanceKind::Sprite(s)) = player.get(at).map(|i| &i.kind)
        {
            todo.extend(s.children.values().map(|&k| (k, depth + 1)));
        }
    }
    None
}

/// The full list's (View More's) cells and the items they show (from the list itself, each frame).
static FULL_LIST_CELLS: std::sync::Mutex<Vec<(InstanceId, usize, bool, String)>> = std::sync::Mutex::new(Vec::new());

/// The full list's items' pictures, in its order (from the menus).
static FULL_LIST_PICTURES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn set_full_list_pictures(p: Vec<String>) {
    if let Ok(mut f) = FULL_LIST_PICTURES.lock()
        && *f != p
    {
        *f = p;
    }
}

pub fn full_list_pictures() -> Vec<String> {
    FULL_LIST_PICTURES.lock().map(|f| f.clone()).unwrap_or_default()
}

/// The full list's grids (as the stars found them: the grids their cells are in), for the menus to read.
static FULL_LIST_GRIDS: std::sync::Mutex<Vec<InstanceId>> = std::sync::Mutex::new(Vec::new());

/// A full list's item no read cell was found for (for the log).
static STAR_MISS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The full list's first items as the stars saw them this frame (for the log).
static STAR_SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The stars' calls (any item) since last taken (for the log).
static STAR_CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn take_star_calls() -> usize {
    STAR_CALLS.swap(0, std::sync::atomic::Ordering::Relaxed)
}

pub fn take_star_seen() -> Vec<String> {
    STAR_SEEN.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default()
}

pub fn take_star_miss() -> Option<String> {
    STAR_MISS.lock().ok().and_then(|mut m| m.take())
}

/// Stars drawn on the full list's items in the latest frame (for the log).
static FULL_LIST_STARS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static FULL_LIST_STARS_NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn full_list_stars() -> usize {
    FULL_LIST_STARS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn full_list_grids() -> Vec<InstanceId> {
    FULL_LIST_GRIDS.lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn set_full_list_cells(cells: Vec<(InstanceId, usize, bool, String)>) {
    if let Ok(mut c) = FULL_LIST_CELLS.lock() {
        *c = cells;
    }
}

/// A favourite suit's item (the 3D Rider Select mod): a yellow-orange star at its picture's top-left corner. The item
/// is known by its place: its cell of the gear list (`mcGearMenu`) or of the full list (any other grid but the
/// store's).
fn favourite_star(lib: &Library, player: &Player, id: InstanceId, here: &Inherited, out: &mut Vec<Command>) {
    let (gear, full, _highlighted) = ssx_core::rider_showcase::favourite_cells();
    let full_read = FULL_LIST_CELLS.lock().is_ok_and(|c| c.iter().any(|x| x.2));
    STAR_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if !gear.iter().chain(&full).any(|&f| f) && !full_read {
        return;
    }
    // (the item's cell: `clipInstance_<n>` a few levels up, in its grid)
    let mut at = player.get(id).and_then(|i| i.parent);
    let mut cell = None;
    for _ in 0..6 {
        let Some(a) = at else { break };
        let Some(i) = player.get(a) else { break };
        if let Some(n) = i.name.strip_prefix("clipInstance_").and_then(|n| n.parse::<usize>().ok()) {
            cell = i.parent.map(|g| (n, a, g));
            break;
        }
        at = i.parent;
    }
    let Some((n, clip, grid)) = cell else { return };
    let grid_name = player.get(grid).map(|g| g.name.as_str()).unwrap_or("");
    let favourite = match grid_name {
        "mcStoreMenu" => false,
        // (its items all shown, scrolled: a cell's item so far on)
        // (the cell's item as the list draws it (its cells aren't in their numbers' order as it scrolls), else by its
        // number)
        "mcGearMenu" => {
            let item = LIST_DRAW.lock().ok().and_then(|l| {
                l.as_ref().filter(|l| l.grid == grid).and_then(|l| l.live.iter().find(|c| c.0 == clip).map(|c| c.1))
            });
            gear.get(item.unwrap_or(n + gear_first())).copied().unwrap_or(false)
        }
        // (the full list's grid scrolls, its cells used again for other items: a cell's item is known by where it is
        // from the highlight (on the highlighted item), its cells in columns, the items down each column in turn)
        // (the item the list says the cell shows; else (not known yet) by where the cell is from the highlight)
        _ => {
            if let Ok(mut g) = FULL_LIST_GRIDS.lock()
                && !g.contains(&grid)
            {
                g.retain(|&x| player.get(x).is_some());
                g.push(grid);
            }
            // (a cell not read yet (the list just up): no star till it is)
            // (the list's cell: the item's clip or one of its parents, below the grid)
            let known = FULL_LIST_CELLS.lock().ok().and_then(|c| {
                let mut at = Some(id);
                while let Some(a) = at
                    && a != grid
                {
                    if let Some(x) = c.iter().find(|x| x.0 == a) {
                        return Some((x.2, x.3.clone()));
                    }
                    at = player.get(a).and_then(|i| i.parent);
                }
                // (or a part inside the item's cell)
                c.iter()
                    .find(|x| {
                        let mut at = Some(x.0);
                        for _ in 0..8 {
                            match at {
                                Some(a) if a == clip => return true,
                                Some(a) if a == grid => return false,
                                Some(a) => at = player.get(a).and_then(|i| i.parent),
                                None => return false,
                            }
                        }
                        false
                    })
                    .map(|x| (x.2, x.3.clone()))
            });
            if known.is_none()
                && let Ok(mut m) = STAR_MISS.lock()
            {
                let first = FULL_LIST_CELLS.lock().ok().and_then(|c| c.first().map(|x| player.path(x.0)));
                *m = Some(format!("{} (a cell read: {})", player.path(id), first.unwrap_or_default()));
            }
            // (the item the list says the cell shows, when it's a favourite: if the cell's picture is known, only when
            // it's that item's (the cell not yet showing it otherwise))
            let picture = picture_in(player, id);
            // (the pictures' addresses aren't the items' (`img://…` against the file loaded): not compared)
            let star = known.as_ref().is_some_and(|k| k.0);
            let known = known.map(|k| k.0);
            if star
                && let Ok(mut seen) = STAR_SEEN.lock()
                && seen.len() < 6
            {
                let name = player.get(clip).map_or(String::new(), |i| i.name.clone());
                seen.push(format!("{name}:{known:?}:{}:{star}", picture.as_deref().unwrap_or("-")));
            }
            if star {
                FULL_LIST_STARS_NOW.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            star
        }
    };
    if !favourite {
        return;
    }
    let b = player.local_bounds(lib, id);
    if b.is_empty() {
        return;
    }
    let w = b.transform(&here.xf);
    let r = (w.y1 - w.y0).abs().min((w.x1 - w.x0).abs()) * 0.14;
    if r < 2.0 {
        return;
    }
    let (cx, cy) = (w.x0 + r * 1.25, w.y0 + r * 1.25);
    let star = |radius: f32| {
        let mut mesh = Mesh::default();
        mesh.vertices.push([cx, cy]);
        for i in 0..10 {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let d = if i % 2 == 0 { radius } else { radius * 0.45 };
            mesh.vertices.push([cx + a.cos() * d, cy + a.sin() * d]);
        }
        for i in 0..10u32 {
            mesh.indices.extend([0, 1 + i, 1 + (i + 1) % 10]);
        }
        Arc::new(mesh)
    };
    for (radius, colour) in
        [(r * 1.18, [0.55, 0.22, 0.0, 0.9]), (r, [1.0, 0.62, 0.05, 1.0]), (r * 0.6, [1.0, 0.86, 0.25, 1.0])]
    {
        out.push(Command::Draw(DrawItem {
            mesh: star(radius),
            paint: Paint::Solid(colour),
            transform: Mat2d::IDENTITY,
            cxform: here.cx,
            blend: BlendMode::Normal,
        }));
    }
}

/// The gear view's place as last laid out on the equipment screen (window pixels): the full list's view takes it too.
static GEAR_VIEW_RECT: std::sync::Mutex<Option<[f32; 4]>> = std::sync::Mutex::new(None);

/// The equipment's full list (View More), on the gear steps: the chosen rider's view where the equipment screen has it
/// (left), the screen's contents moved right of it when they'd be under it.
fn full_list_layout(lib: &Library, player: &Player, stage: &Mat2d) -> Option<GearLayout> {
    let file = |i: &Instance| lib.movie(i.movie).path.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
    let mut screen = None;
    let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        let Some(i) = player.get(id) else { continue };
        if i.name == "ssx_screen" {
            screen = Some(id);
            break;
        }
        if depth < 10
            && let InstanceKind::Sprite(s) = &i.kind
        {
            stack.extend(s.children.values().map(|&c| (c, depth + 1)));
        }
    }
    let screen = screen?;
    let to_window = |id: InstanceId| {
        let mut m = Mat2d::IDENTITY;
        let mut at = Some(id);
        while let Some(i) = at.and_then(|a| player.get(a)) {
            m = i.matrix.mul(&m);
            at = i.parent;
        }
        stage.mul(&m)
    };
    // (the screen's own movies shown under it: the full list's)
    let InstanceKind::Sprite(s) = &player.get(screen)?.kind else { return None };
    let mut parts: Vec<(InstanceId, RectF)> = Vec::new();
    for &c in s.children.values() {
        let Some(i) = player.get(c) else { continue };
        if !i.visible || file(i) == "application.gfx" {
            continue;
        }
        let b = player.local_bounds(lib, c);
        if !b.is_empty() {
            parts.push((c, b.transform(&to_window(c))));
        }
    }
    if parts.is_empty() {
        return None;
    }
    // (in the list's screen: its header (the list's left edge as seen: the grid's own bounds take in its cells
    // scrolled out of sight) and its button bar (Y's "Attribute Descriptions": Y marks favourites here))
    let find = |name: &str| {
        let mut stack: Vec<(InstanceId, usize)> = parts.iter().map(|p| (p.0, 0)).collect();
        while let Some((id, depth)) = stack.pop() {
            let Some(i) = player.get(id) else { continue };
            if i.name == name {
                return Some(id);
            }
            if depth < 6
                && let InstanceKind::Sprite(s) = &i.kind
            {
                stack.extend(s.children.values().map(|&c| (c, depth + 1)));
            }
        }
        None
    };
    let header = find("mcHeaderContainer").and_then(|h| {
        let b = player.local_bounds(lib, h);
        (!b.is_empty()).then(|| b.transform(&to_window(h)).x0)
    });
    let left = header.unwrap_or_else(|| parts.iter().map(|p| p.1.x0).fold(f32::MAX, f32::min));
    let hidden: Vec<InstanceId> = find("mcButtonCalloutBar").into_iter().collect();
    let (top, bottom) =
        (parts.iter().map(|p| p.1.y0).fold(f32::MAX, f32::min), parts.iter().map(|p| p.1.y1).fold(f32::MIN, f32::max));
    let view = GEAR_VIEW_RECT.lock().ok().and_then(|v| *v).unwrap_or_else(|| {
        let h = (bottom - top) * 0.75;
        let w = h * 0.56;
        let y0 = top + (bottom - top - h) * 0.5;
        [left, y0, left + w, y0 + h]
    });
    let gap = (view[2] - view[0]) * 0.04;
    let dx = view[2] + gap - left;
    let mut moved: Vec<(InstanceId, f32, f32, f32, f32)> =
        parts.iter().map(|&(id, _)| (id, dx, 0.0, 1.0, 1.0)).collect();
    // The list's grids (the 3D Rider Select mod): their cells scrolled off the left not drawn (only those over the
    // list's width: the header's), and a scroll slid smoothly (the cells drawn where they were, easing to where the
    // list has them now).
    let header_right = find("mcHeaderContainer").and_then(|h| {
        let b = player.local_bounds(lib, h);
        (!b.is_empty()).then(|| b.transform(&to_window(h)).x1)
    });
    #[allow(clippy::type_complexity)]
    let mut grids: Vec<(InstanceId, Vec<(InstanceId, f32)>, [f32; 4])> = Vec::new();
    let mut stack: Vec<(InstanceId, usize)> = parts.iter().map(|p| (p.0, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        let Some(InstanceKind::Sprite(s)) = player.get(id).map(|i| &i.kind) else { continue };
        let cells: Vec<InstanceId> = s
            .children
            .values()
            .copied()
            .filter(|&k| player.get(k).is_some_and(|i| i.name.starts_with("clipInstance_")))
            .collect();
        if cells.is_empty() {
            if depth < 8 {
                stack.extend(s.children.values().map(|&c| (c, depth + 1)));
            }
            continue;
        }
        let xs: Vec<(InstanceId, f32)> = cells.iter().map(|&c| (c, to_window(c).tx)).collect();
        let b = player.local_bounds(lib, id);
        let (gy0, gy1) = if b.is_empty() {
            (top, bottom)
        } else {
            let w = b.transform(&to_window(id));
            (w.y0, w.y1)
        };
        let pad = (view[2] - view[0]) * 0.02;
        let mask =
            [left + dx - pad, gy0 - pad * 4.0, header_right.map_or(f32::MAX / 4.0, |r| r + dx + pad), gy1 + pad * 4.0];
        grids.push((id, xs, mask));
    }
    if let (Ok(mut scroll), Ok(mut masks)) = (GRID_SCROLL.lock(), GRID_MASKS.lock()) {
        let now = std::time::Instant::now();
        masks.clear();
        let mut next = Vec::new();
        for (grid, xs, mask) in grids {
            if header.is_some() {
                masks.push((grid, mask));
            }
            let (mut lag, dt) = match scroll.iter().find(|g| g.0 == grid) {
                Some((_, last, lag, at)) => {
                    // (a scroll: most of the cells moved by the same step)
                    let steps: Vec<f32> =
                        xs.iter().filter_map(|(c, x)| last.iter().find(|l| l.0 == *c).map(|l| x - l.1)).collect();
                    let mut lag = *lag;
                    if let Some(&step) = steps
                        .iter()
                        .filter(|d| d.abs() > 1.0)
                        .max_by_key(|&&d| steps.iter().filter(|&&e| (e - d).abs() < 1.0).count())
                        && steps.iter().filter(|&&e| (e - step).abs() < 1.0).count() * 2 >= steps.len()
                    {
                        lag -= step;
                    }
                    (lag, now.duration_since(*at).as_secs_f32().min(0.1))
                }
                None => (0.0, 0.0),
            };
            lag *= (-dt * GRID_SCROLL_RATE).exp();
            if lag.abs() < 0.5 {
                lag = 0.0;
            }
            if lag != 0.0 {
                moved.extend(xs.iter().map(|&(c, _)| (c, lag, 0.0, 1.0, 1.0)));
            }
            next.push((grid, xs, lag, now));
        }
        *scroll = next;
    }
    ssx_core::rider_showcase::found_slot(view);
    set_gear_frame(view, parts.first().map_or(1.0, |p| shown_alpha(player, p.0)));
    Some(GearLayout { moved, hidden, faded: Vec::new() })
}

/// Parts on the gear steps shown no more than the options are (the level and its XP bar), as last found.
static FADE_WITH_OPTIONS: std::sync::Mutex<Vec<InstanceId>> = std::sync::Mutex::new(Vec::new());

/// How much the options are shown on the gear steps this frame (none till they're found), and the Survival box.
static OPTIONS_ALPHA: std::sync::Mutex<(Option<f32>, Option<InstanceId>)> = std::sync::Mutex::new((None, None));

/// On the gear steps (coming onto them too), the event's tab and the Survival box shown no more than the options are:
/// how much less.
fn gear_entry_fade(lib: &Library, player: &Player, id: InstanceId) -> Option<f32> {
    if !ssx_core::rider_showcase::enabled()
        || !ssx_core::rider_showcase::gear_view()
        || ssx_core::rider_showcase::full_list_view()
    {
        return None;
    }
    let inst = player.get(id)?;
    let is_tab =
        inst.name == "mcIndicatorRoot" && lib.movie(inst.movie).path.to_ascii_lowercase().ends_with("dropselector.gfx");
    let is_survival = inst.name == "mcSurvival"
        && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcEquipmentRoot");
    let with_options = FADE_WITH_OPTIONS.lock().is_ok_and(|f| f.contains(&id));
    if !is_tab && !is_survival && !with_options {
        return None;
    }
    let (options, _) = OPTIONS_ALPHA.lock().ok().map(|a| *a)?;
    let options = options.unwrap_or(0.0);
    let own = shown_alpha(player, id);
    (own > options + 1e-3).then(|| (options / own.max(1e-6)).clamp(0.0, 1.0))
}

fn gear_faded(id: InstanceId) -> Option<f32> {
    GEAR.lock().ok()?.as_ref()?.faded.iter().find(|f| f.0 == id).map(|f| f.1)
}

fn gear_hidden(id: InstanceId) -> bool {
    GEAR.lock().is_ok_and(|g| g.as_ref().is_some_and(|g| g.hidden.contains(&id)))
}

fn gear_moved(lib: &Library, player: &Player, id: InstanceId, parent: &Mat2d, matrix: Mat2d) -> Mat2d {
    let Some((_, dx, dy, kx, ky)) =
        GEAR.lock().ok().and_then(|g| g.as_ref()?.moved.iter().find(|m| m.0 == id).copied())
    else {
        return matrix;
    };
    let (sx, sy) = (parent.a.abs().max(1e-6), parent.d.abs().max(1e-6));
    let m = if (kx - 1.0).abs() > 1e-4 || (ky - 1.0).abs() > 1e-4 {
        let b = player.local_bounds(lib, id);
        if b.is_empty() {
            matrix
        } else {
            let at = b.transform(&matrix);
            stretched(matrix, at.x0, at.y0, kx, ky)
        }
    } else {
        matrix
    };
    Mat2d::translate(dx / sx, dy / sy).mul(&m)
}

/// Drawing a plain card's part inside its straight cut (so it isn't cut again).
static PLAIN_CUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A plain card of the rider list: its backing's bounds, where its straight bottom goes (a little below its XP bar)
/// and its XP bar's bounds, in its cell's space.
fn plain_card_cut(lib: &Library, player: &Player, id: InstanceId, inst: &Instance) -> Option<(RectF, f32, RectF)> {
    let cell = player.get(inst.parent?)?;
    let InstanceKind::Sprite(s) = &cell.kind else { return None };
    let part = |name: &str| {
        s.children.values().find_map(|&k| {
            let i = player.get(k).filter(|i| i.name == name)?;
            let b = player.local_bounds(lib, k);
            (!b.is_empty()).then(|| b.transform(&i.matrix))
        })
    };
    let bar = part("mcLevelProgress")?;
    let b = match part("mcBacker") {
        Some(b) => b,
        None => {
            let b = player.local_bounds(lib, id);
            if b.is_empty() {
                return None;
            }
            b.transform(&inst.matrix)
        }
    };
    // (just under the bar, above where the frame's sides start to bend in to the pointed bottom)
    let cut = bar.y1 + (bar.y1 - bar.y0).max(1.0) * 0.15;
    (cut < b.y1).then_some((b, cut, bar))
}

fn in_grown_cell(inst: &Instance) -> bool {
    !ghosting() && GROW.lock().ok().and_then(|g| *g).is_some_and(|g| inst.parent == Some(g.cell))
}

/// The rider list's cards also drawn as they were (plain cards) sliding on from their last places: the newly
/// highlighted one under the highlighted card, or off the list's end: their clips, how far from their places (menu
/// units), and how faded.
static GHOST: std::sync::Mutex<Vec<(String, f32, f32)>> = std::sync::Mutex::new(Vec::new());
/// The rider list's highlighted card's clip: the copies are drawn just under it.
static GHOST_TOP: std::sync::Mutex<Option<InstanceId>> = std::sync::Mutex::new(None);
/// Each rider's card as last drawn as a plain card of the list: the menu's place (its transform), the card's own,
/// and its draws. A copy of a card is these, moved and faded.
#[allow(clippy::type_complexity)]
static PLAIN_CARDS: std::sync::Mutex<Vec<(String, Mat2d, Mat2d, Vec<Command>)>> = std::sync::Mutex::new(Vec::new());

/// The copies of plain cards sliding on (under the highlighted card, or off the list's end): each rider's card as last
/// drawn plain, at its copy's place in the menu (`x`), faded.
fn draw_card_copies(menu_xf: &Mat2d, out: &mut Vec<Command>) {
    // (the blank cards: the riders not seen yet, in their places till their cards are)
    for [x0, y0, x1, y1, a] in BLANKS.lock().map(|b| b.clone()).unwrap_or_default() {
        let corners = [menu_xf.apply(x0, y0), menu_xf.apply(x1, y0), menu_xf.apply(x1, y1), menu_xf.apply(x0, y1)];
        let xs = corners.map(|c| c.0);
        let ys = corners.map(|c| c.1);
        let r = RectF {
            x0: xs.iter().copied().fold(f32::MAX, f32::min).round(),
            y0: ys.iter().copied().fold(f32::MAX, f32::min).round(),
            x1: xs.iter().copied().fold(f32::MIN, f32::max).round(),
            y1: ys.iter().copied().fold(f32::MIN, f32::max).round(),
        };
        let quad = |out: &mut Vec<Command>, q: [f32; 4], colour: [f32; 3], alpha: f32| {
            let mut mesh = Mesh::default();
            mesh.vertices.extend([[q[0], q[1]], [q[2], q[1]], [q[2], q[3]], [q[0], q[3]]]);
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            out.push(Command::Draw(DrawItem {
                mesh: Arc::new(mesh),
                paint: Paint::Solid([colour[0], colour[1], colour[2], alpha]),
                transform: Mat2d::IDENTITY,
                cxform: Cxform::IDENTITY,
                blend: BlendMode::Normal,
            }));
        };
        quad(out, [r.x0, r.y0, r.x1, r.y1], look().blank_fill, 0.85 * a);
        for q in [
            [r.x0, r.y0, r.x1, r.y0 + 1.0],
            [r.x0, r.y1 - 1.0, r.x1, r.y1],
            [r.x0, r.y0 + 1.0, r.x0 + 1.0, r.y1 - 1.0],
            [r.x1 - 1.0, r.y0 + 1.0, r.x1, r.y1 - 1.0],
        ] {
            quad(out, q, look().plain_edge, 0.8 * a);
        }
    }
    let ghosts = GHOST.lock().map(|g| g.clone()).unwrap_or_default();
    let Ok(cards) = PLAIN_CARDS.lock() else { return };
    let rects = CARD_RECTS.lock().map(|m| m.clone()).unwrap_or_default();
    for (rider, x, alpha) in ghosts {
        let Some((_, was_menu, was_card, draws)) = cards.iter().find(|c| c.0 == rider) else { continue };
        let Some(back) = was_menu.mul(was_card).inverse() else { continue };
        let to = menu_xf.mul(&Mat2d { tx: x, ..*was_card }).mul(&back);
        // (the copy's card where the mouse finds it, as the card itself would be; under the mouse, its glow)
        let mut glow = None;
        if alpha > 0.02
            && let Some(r) = rects.get(&rider)
        {
            let w = r.transform(&to);
            ssx_core::rider_showcase::found_card([w.x0, w.y0, w.x1, w.y1], false);
            ssx_core::rider_showcase::name_last_card(&rider);
            let mid = (w.x0 + w.x1) * 0.5;
            if hovered_card_px().is_some_and(|h| (h.x0..=h.x1).contains(&mid)) {
                glow = Some([w.x0, w.y0, w.x1, w.y1]);
            }
        }
        for c in draws {
            let mut c = c.clone();
            if let Command::Draw(d) = &mut c {
                d.transform = to.mul(&d.transform);
                d.cxform.mult[3] *= alpha;
                d.cxform.add[3] *= alpha;
            }
            out.push(c);
        }
        if let Some(g) = glow {
            hover_glow(out, g, alpha.clamp(0.0, 1.0));
        }
    }
}

/// A plain card of the rider list just drawn (`out[start..]`): kept as its rider's.
fn remember_card(
    lib: &Library,
    player: &Player,
    id: InstanceId,
    card: &Instance,
    menu_xf: &Mat2d,
    start: usize,
    out: &[Command],
) {
    // (the card's rider as the list's layout knows it (the menu's own item, its pictures maybe not in yet), else by its
    // pictures)
    let known = CARD_RIDERS.lock().ok().and_then(|m| m.as_ref().and_then(|h| h.get(&id).cloned()));
    let rider = match known {
        Some((r, true)) => r,
        // (a card with no pictures of its rider ("NA") never kept)
        Some((_, false)) => return,
        None => match card_portrait_name(lib, player, id) {
            Some(r) => r,
            None => return,
        },
    };
    if out.len() <= start {
        return;
    }
    let draws = out[start..].to_vec();
    let Ok(mut cards) = PLAIN_CARDS.lock() else { return };
    match cards.iter_mut().find(|c| c.0 == rider) {
        Some(c) => {
            c.1 = *menu_xf;
            c.2 = card.matrix;
            c.3 = draws;
        }
        None => cards.push((rider, *menu_xf, card.matrix, draws)),
    }
}
/// Each rider's card's frame as last drawn (the drawing's pixels), with the card kept for its copies (`PLAIN_CARDS`).
static CARD_RECTS: std::sync::Mutex<std::collections::BTreeMap<String, RectF>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());
/// The rider list's cards as last laid out: each card's rider, and whether its pictures are in.
static CARD_RIDERS: std::sync::Mutex<Option<HashMap<InstanceId, (String, bool)>>> = std::sync::Mutex::new(None);

/// The rider list's blank cards (riders not seen yet): their rectangles in the menu's units, and how faded.
static BLANKS: std::sync::Mutex<Vec<[f32; 5]>> = std::sync::Mutex::new(Vec::new());
/// The rider list's plain cards' middle, top to bottom (window pixels): the scroll arrows are level with it.
static ARROW_MID_Y: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// The gap between two of the rider list's cards (window pixels): the scroll arrows sit in the middle of the room
/// between the highlighted card and the cards beside it (their own room plus that gap).
static ARROW_CARD_GAP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// That plain copy is being drawn now (none of the highlighted card's changes apply to it).
static GHOSTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ghosting() -> bool {
    GHOSTING.load(std::sync::atomic::Ordering::Relaxed)
}

fn grow_begin_frame() {
    if let (Ok(mut now), Ok(mut prev)) = (CARD_NOW.lock(), CARD_PREV.lock()) {
        *prev = now.take();
    }
    let now = GROW.lock().ok().and_then(|mut g| g.take());
    if let Ok(mut p) = PREV.lock() {
        *p = now;
    }
}

fn grow_now_or_prev() -> Option<Grow> {
    GROW.lock().ok().and_then(|g| *g).or_else(|| PREV.lock().ok().and_then(|p| *p))
}

/// The portrait's window rectangle widened as its card is (the model's viewport).
fn grown_slot(rect: [f32; 4]) -> [f32; 4] {
    match GROW.lock().ok().and_then(|g| *g) {
        Some(g) => {
            let k = (g.width + g.wide) / g.width.max(1e-3);
            let p = g.pivot_px;
            let dx = if g.wide.abs() > 1e-6 { inner_shift(g) * g.wide_px / g.wide } else { 0.0 };
            [p + (rect[0] - p) * k + dx, rect[1], p + (rect[2] - p) * k + dx, rect[3] + g.by_px * 0.25]
        }
        None => rect,
    }
}

fn check_grow_cell(lib: &Library, player: &Player, id: InstanceId, inst: &Instance, xf: &Mat2d, cx: &Cxform) {
    // (the highlighted card's drawn so whether its 3-D rider is up yet or not: never a plain card for a frame)
    // (none of it without the Enhanced Menus mod)
    if !ssx_core::rider_showcase::enabled() || ghosting() || GROW.lock().is_ok_and(|g| g.is_some()) {
        return;
    }
    let InstanceKind::Sprite(s) = &inst.kind else { return };
    // (the highlighted card with no pictures of its rider (an "NA" card): grown all the same, as a regular rider's)
    let pictureless = pictureless_highlight(player, id);
    for &c in s.children.values() {
        let Some(child) = player.get(c) else { continue };
        if child.name != "mcPortraitContainer" || !child.visible {
            continue;
        }
        let pictured = highlighted_rider_portrait(lib, player, c, child, cx.concat(&child.cxform).mult[3]);
        if !pictured && !pictureless {
            continue;
        }
        let inner_box = s.children.values().find_map(|&k| {
            let i = player.get(k).filter(|i| i.name == "mcInnerframe")?;
            let kb = player.local_bounds(lib, k);
            (!kb.is_empty()).then(|| kb.transform(&i.matrix))
        });
        let b = player.local_bounds(lib, c);
        let b = if b.is_empty() { inner_box.unwrap_or(b) } else { b.transform(&child.matrix) };
        if b.is_empty() {
            return;
        }
        // (the card grown by its portrait's place in it as a regular rider's portrait has it: the retro riders'
        // pictures (the classic riders' package) are of other sizes, which would grow the card out of shape)
        let rider = ssx_core::rider_showcase::highlight_portrait();
        let b = portrait_fit(b, inner_box, pictured && !rider.starts_with("dlc"));
        let by = (b.y1 - b.y0) * look().grow;
        let wide = (b.x1 - b.x0) * look().widen;
        let (x0, y0) = xf.apply(b.x0, b.y0);
        let (_, y1) = xf.apply(b.x1, b.y0 + by);
        let (x2, _) = xf.apply(b.x0 + wide, b.y0);
        // The card's left edge: its backing's.
        let part = |name: &str| {
            s.children.values().find_map(|&k| {
                let i = player.get(k).filter(|i| i.name == name)?;
                let kb = player.local_bounds(lib, k);
                (!kb.is_empty()).then(|| kb.transform(&i.matrix))
            })
        };
        let backer = part("mcBacker");
        let pivot = backer.map_or(b.x0, |r| r.x0 + (r.x1 - r.x0) * look().margin);
        let backer = backer.map_or([b.x0, b.x1, b.y0], |r| [r.x0, r.x1, r.y0]);
        let inner = part("mcInnerframe");
        let inner_bottom = inner.map_or(b.y1, |r| r.y1);
        let inner_x = inner.map_or([b.x0, b.x1], |r| [r.x0, r.x1]);
        let inner_top = inner.map_or(b.y0, |r| r.y0);
        let bar = part("mcLevelProgress").map_or([b.y1, b.y1], |r| [r.y0, r.y1]);
        let (pivot_px, _) = xf.apply(pivot, b.y0);
        // Only a card of the moving list (not the fixed `mcSelectedRider` card the menu keeps behind it).
        if !inst.parent.is_some_and(|p| player.get(p).is_some_and(|o| o.name == "mcCell")) {
            return;
        }
        if let Ok(mut g) = GROW.lock() {
            *g = Some(Grow {
                cell: id,
                by,
                wide,
                width: b.x1 - b.x0,
                pivot,
                by_px: (y1 - y0).abs(),
                wide_px: (x2 - x0).abs(),
                pivot_px,
                backer,
                inner_bottom,
                bar,
                inner_x,
                inner_top,
            });
        }
        return;
    }
}

/// This card's cell (`cell`, an inner `mcCell`) is the rider list's highlighted card's, and that card has no pictures
/// of its rider (an "NA" card: its rider known only from the menu).
fn pictureless_highlight(player: &Player, cell: InstanceId) -> bool {
    let Some(top) = GHOST_TOP.lock().ok().and_then(|t| *t) else { return false };
    let clip = player.get(cell).and_then(|c| c.parent).and_then(|o| player.get(o)).and_then(|o| o.parent);
    clip == Some(top)
        && CARD_RIDERS
            .lock()
            .ok()
            .and_then(|m| m.as_ref().and_then(|h| h.get(&top).cloned()))
            .is_some_and(|(r, pictured)| !pictured && r == ssx_core::rider_showcase::highlight_portrait())
}

/// A regular rider's portrait's place on its card, from the card's inner square's (its left, top, right and bottom
/// edges' distances from the square's), as last measured: the retro riders' cards grow by it.
static PORTRAIT_FIT: std::sync::Mutex<Option<[f32; 4]>> = std::sync::Mutex::new(None);

/// The highlighted card's portrait's place (`b`, in the card's units) for growing the card: a regular rider's as
/// measured (and kept), a retro rider's (`dlc…`) as a regular rider's would be on its card.
fn portrait_fit(b: RectF, inner: Option<RectF>, regular: bool) -> RectF {
    let Some(f) = inner.filter(|f| !f.is_empty()) else { return b };
    let Ok(mut fit) = PORTRAIT_FIT.lock() else { return b };
    if regular {
        *fit = Some([b.x0 - f.x0, b.y0 - f.y0, b.x1 - f.x1, b.y1 - f.y1]);
        return b;
    }
    match *fit {
        Some([l, t, r, bo]) => RectF { x0: f.x0 + l, y0: f.y0 + t, x1: f.x1 + r, y1: f.y1 + bo },
        None => b,
    }
}

/// `matrix` (in the parent's space) stretched about `(cx, cy)`.
fn stretched(matrix: Mat2d, cx: f32, cy: f32, kx: f32, ky: f32) -> Mat2d {
    Mat2d::translate(cx, cy).mul(&Mat2d::scale(kx, ky)).mul(&Mat2d::translate(-cx, -cy)).mul(&matrix)
}

/// The see-through margin at the left and top of the prompt's box's picture, in its height.
const LEVEL_PROMPT_MARGIN: (f32, f32) = (0.115, 0.28);
/// The level for sale's X button as drawn this frame (the drawing's pixels), for its glow under the mouse.
static LEVEL_BUTTON: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);

/// The mouse on the rider step's highlighted card and on the level's X button: how far each one's glow has grown (0
/// to 1, easing in and out), and when they were last eased.
static HOVER_GLOWS: std::sync::Mutex<([f32; 2], Option<std::time::Instant>)> = std::sync::Mutex::new(([0.0; 2], None));

/// The mouse pointer on the rider step in the drawing's pixels.
fn pointer_px() -> Option<(f32, f32)> {
    let (x, y) = ssx_core::rider_showcase::pointer()?;
    let (w, h) = FRAME_SIZE.lock().ok().and_then(|s| *s)?;
    Some((x * w, y * h))
}

/// The glows under the mouse eased toward where the pointer is, and the X button's drawn (after everything).
fn hover_glows(out: &mut Vec<Command>) {
    let at = pointer_px();
    let inside = |r: Option<RectF>| {
        r.zip(at).is_some_and(|(r, (x, y))| (r.x0..=r.x1).contains(&x) && (r.y0..=r.y1).contains(&y))
    };
    let card = CARD_NOW.lock().ok().and_then(|c| *c).or_else(|| CARD_PREV.lock().ok().and_then(|c| *c));
    let button = LEVEL_BUTTON.lock().ok().and_then(|b| *b).filter(|_| ssx_core::rider_showcase::level_offer());
    let mut want = [inside(card) as u8 as f32, inside(button) as u8 as f32];
    // (a frame or two without the pointer seen there (the window not focused, say) doesn't let the glow go: only a
    // few in a row)
    static MISSED: std::sync::Mutex<[u8; 2]> = std::sync::Mutex::new([4; 2]);
    if let Ok(mut m) = MISSED.lock() {
        for i in 0..2 {
            if want[i] > 0.0 {
                m[i] = 0;
            } else if m[i] < 4 {
                m[i] += 1;
                want[i] = 1.0;
            }
        }
    }
    let Ok(mut g) = HOVER_GLOWS.lock() else { return };
    let now = std::time::Instant::now();
    let dt = g.1.map_or(0.0, |t| now.duration_since(t).as_secs_f32()).min(0.1);
    g.1 = Some(now);
    for i in 0..2 {
        let step = dt / look().hover_secs;
        g.0[i] = if want[i] > g.0[i] { (g.0[i] + step).min(1.0) } else { (g.0[i] - step).max(0.0) };
    }
    let _ = out;
}

/// How far the level's X button's glow has grown under the mouse (0 to 1, eased).
fn button_hover() -> f32 {
    let k = HOVER_GLOWS.lock().map_or(0.0, |g| g.0[1]);
    k * k * (3.0 - 2.0 * k)
}

/// The level's X button's glow under the mouse: the button's own shape drawn again behind it, a little larger each
/// time and fainter, in the card's glow green (so the glow follows its edge).
static BUTTON_GLOWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The highlighted card's pulse (the Custom Event Menus mod): its inner line's and glow's brightness, 0.7 to 1, on a
/// steady slow beat.
fn card_pulse() -> f32 {
    // (a test's still picture: at its brightest)
    if ssx_core::rider_showcase::still().is_some() {
        return 1.0;
    }
    let t = PULSE_START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
    let look = look();
    look.pulse_low + (1.0 - look.pulse_low) * (0.5 + 0.5 * (t * std::f32::consts::TAU / look.pulse_secs).sin())
}

/// A band round `rect` (the drawing's pixels) from `d0` to `d1` pixels outside its edge, its corners rounded (as an
/// edge's glow spreads round a corner).
fn soft_ring(out: &mut Vec<Command>, rect: [f32; 4], d0: f32, d1: f32, c: [f32; 4]) {
    if c[3] <= 0.0 || d1 <= d0 {
        return;
    }
    let [x0, y0, x1, y1] = rect;
    // (the rectangle `d` out, its corners square: the band between two of them, its sides meeting on the diagonals, so
    // the glow follows the edge's square corners with no seam and no rounding)
    let outline = |d: f32| [[x0 - d, y0 - d], [x1 + d, y0 - d], [x1 + d, y1 + d], [x0 - d, y1 + d]];
    let mut mesh = Mesh::default();
    mesh.vertices.extend(outline(d0));
    mesh.vertices.extend(outline(d1));
    for i in 0..4u32 {
        let j = (i + 1) % 4;
        mesh.indices.extend([i, j, 4 + j, i, 4 + j, 4 + i]);
    }
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(mesh),
        paint: Paint::Solid(c),
        transform: Mat2d::IDENTITY,
        cxform: Cxform::IDENTITY,
        blend: BlendMode::Normal,
    }));
}

/// How far the highlighted card's glow has grown under the mouse (0 to 1, eased).
fn card_hover() -> f32 {
    let k = HOVER_GLOWS.lock().map_or(0.0, |g| g.0[0]);
    k * k * (3.0 - 2.0 * k)
}

static LEVEL_PROMPT_SHIFT: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);

/// The line the last words in a clip stand on (its text as laid out, not its fields' boxes), by `m` (the clip's own place).
fn text_foot(player: &Player, id: InstanceId, m: &Mat2d) -> Option<f32> {
    match &player.get(id)?.kind {
        InstanceKind::Sprite(s) => s
            .children
            .values()
            .filter_map(|&k| player.get(k).filter(|c| c.visible).and_then(|c| text_foot(player, k, &m.mul(&c.matrix))))
            .reduce(f32::max),
        InstanceKind::EditText(t) => t.layout.glyphs.iter().map(|g| m.apply(g.x, g.y).1).reduce(f32::max),
        _ => None,
    }
}

fn grown_card_part(
    lib: &Library,
    player: &Player,
    id: InstanceId,
    inst: &Instance,
    parent: &Mat2d,
    matrix: Mat2d,
) -> Mat2d {
    if ghosting() {
        return matrix;
    }
    if matches!(inst.name.as_str(), "mcPrompt" | "mcPrice")
        && ssx_core::rider_showcase::enabled()
        && inst.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcBioPrompt")
    {
        return match LEVEL_PROMPT_SHIFT.lock().ok().and_then(|p| *p) {
            Some((x, y)) => Mat2d::translate(x, y).mul(&matrix),
            None => matrix,
        };
    }
    if inst.name == "mcSurvival" {
        let px = grow_now_or_prev().map_or(0.0, |g| g.by_px);
        if px <= 0.0 || !ssx_core::rider_showcase::enabled() || parent.d.abs() < 1e-6 {
            return matrix;
        }
        return Mat2d::translate(0.0, px / parent.d).mul(&matrix);
    }
    if inst.name == "mcBioPrompt" {
        // The rider's bio: under the grown card, its text's left edge at the card's.
        let card = CARD_NOW.lock().ok().and_then(|c| *c).or_else(|| CARD_PREV.lock().ok().and_then(|c| *c));
        let (Some(card), InstanceKind::Sprite(s)) = (card, &inst.kind) else { return matrix };
        if !ssx_core::rider_showcase::enabled() || parent.a.abs() < 1e-6 || parent.d.abs() < 1e-6 {
            return matrix;
        }
        let Some((c, child)) =
            s.children.values().find_map(|&c| player.get(c).filter(|ch| ch.name == "mcDescription").map(|ch| (c, ch)))
        else {
            return matrix;
        };
        let d = player.local_bounds(lib, c);
        if d.is_empty() {
            return matrix;
        }
        let d = d.transform(&parent.mul(&matrix).mul(&child.matrix));
        let (dx, dy) = (card.x0 - d.x0, card.y1 + 8.0 - d.y0);
        // (a level for sale: its X prompt and price under the description under the card (the offer's own short text,
        // in place of the bio), under its last line, its left edge the card's)
        let mut shift = None;
        if ssx_core::rider_showcase::level_offer() && !ssx_core::rider_showcase::gear_view() {
            let world = parent.mul(&Mat2d::translate(dx / parent.a, dy / parent.d).mul(&matrix));
            let mut u: Option<RectF> = None;
            let mut button: Option<RectF> = None;
            for name in ["mcPrompt", "mcPrice"] {
                let Some((c, ch)) =
                    s.children.values().find_map(|&c| player.get(c).filter(|ch| ch.name == name).map(|ch| (c, ch)))
                else {
                    continue;
                };
                let b = player.local_bounds(lib, c);
                if b.is_empty() || !ch.visible {
                    continue;
                }
                let b = b.transform(&world.mul(&ch.matrix));
                if name == "mcPrompt" {
                    button = Some(b);
                }
                u = Some(match u {
                    Some(a) => RectF { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) },
                    None => b,
                });
            }
            if let Some(u) = u
                && world.a.abs() > 1e-6
                && world.d.abs() > 1e-6
            {
                let foot = text_foot(player, c, &world.mul(&child.matrix)).unwrap_or(d.y1 + dy);
                let edge = button.map_or(u.x0, |b| b.x0);
                // (by the box as it's seen, not its picture's see-through margin)
                let h = u.y1 - u.y0;
                let x = card.x0 - edge - h * LEVEL_PROMPT_MARGIN.0;
                let y = foot + h * (look().prompt_gap - LEVEL_PROMPT_MARGIN.1) - u.y0;
                shift = Some((x / world.a, y / world.d));
                // (where it is for the mouse: a click on it is X)
                ssx_core::rider_showcase::found_prompt([
                    u.x0 + x - 6.0,
                    u.y0 + y - 6.0,
                    u.x1 + x + 6.0,
                    u.y1 + y + 6.0,
                ]);
                if let (Some(b), Ok(mut lb)) = (button, LEVEL_BUTTON.lock()) {
                    *lb = Some(RectF { x0: b.x0 + x, y0: b.y0 + y, x1: b.x1 + x, y1: b.y1 + y });
                }
            }
        }
        if let Ok(mut p) = LEVEL_PROMPT_SHIFT.lock() {
            *p = shift;
        }

        return Mat2d::translate(dx / parent.a, dy / parent.d).mul(&matrix);
    }
    let Some(g) = GROW.lock().ok().and_then(|g| *g) else { return matrix };
    if inst.parent != Some(g.cell) {
        return matrix;
    }
    let bounds = || {
        let b = player.local_bounds(lib, id);
        (!b.is_empty()).then(|| b.transform(&matrix)).filter(|b| b.x1 - b.x0 > 1e-3 && b.y1 - b.y0 > 1e-3)
    };
    let kx = (g.width + g.wide) / g.width.max(1e-3);
    let out = grown_part(inst, matrix, g, kx, &bounds);
    if inst.character.as_ref().is_some_and(|c| c.id == 44) {
        let b = player.local_bounds(lib, id);
        if !b.is_empty()
            && let Ok(mut now) = CARD_NOW.lock()
        {
            let r = b.transform(&parent.mul(&out));
            *now = Some(r);
            // (where it is for the mouse)
            ssx_core::rider_showcase::found_card([r.x0, r.y0, r.x1, r.y1], true);
        }
    }
    out
}

/// A drawing's bounds (window pixels).
fn drawn_bounds(d: &DrawItem) -> RectF {
    let mut b = RectF::EMPTY;
    for v in &d.mesh.vertices {
        let (x, y) = d.transform.apply(v[0], v[1]);
        b.add_point(x, y);
    }
    b
}

/// The highlighted card's level number as drawn: its digits (not the room round them) close in the view's top left
/// corner, in the plain cards' colour.
fn level_in_corner(drawn: &mut [Command]) {
    let Some(([vx, vy, _, _], _)) = INNER_LAST.lock().ok().and_then(|f| *f) else { return };
    // (its digits are drawn over their glow's, whose boxes are taller)
    let boxes: Vec<RectF> = drawn
        .iter()
        .filter_map(|c| if let Command::Draw(d) = c { Some(drawn_bounds(d)) } else { None })
        .filter(|b| !b.is_empty())
        .collect();
    let low = boxes.iter().map(RectF::height).fold(f32::INFINITY, f32::min);
    let digits = boxes.iter().filter(|b| b.height() <= low * 1.1);
    let (x, y) = digits.fold((f32::INFINITY, f32::INFINITY), |a, b| (a.0.min(b.x0), a.1.min(b.y0)));
    if !x.is_finite() || !y.is_finite() {
        return;
    }
    let room = 3.0 + low * look().level_room;
    let to = Mat2d::translate((vx + room - x).round(), (vy + room - y).round());
    for c in drawn {
        if let Command::Draw(d) = c {
            d.transform = to.mul(&d.transform);
            let alpha = d.cxform.mult[3];
            d.cxform = Cxform {
                mult: [0.0, 0.0, 0.0, alpha],
                add: [look().level_colour[0], look().level_colour[1], look().level_colour[2], 0.0],
            };
        }
    }
}

/// The highlighted card's XP bar as drawn: from the view's line's left edge to its right edge.
fn bar_as_wide_as_view(drawn: &mut [Command]) {
    let Some(([x0, _, x1, _], _)) = INNER_LAST.lock().ok().and_then(|f| *f) else { return };
    // (its frame: the widest of its drawings)
    let Some(b) = drawn
        .iter()
        .filter_map(|c| if let Command::Draw(d) = c { Some(drawn_bounds(d)) } else { None })
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .filter(|b| b.width() > 1.0)
    else {
        return;
    };
    let k = (x1 - x0) / b.width();
    let to = Mat2d { a: k, b: 0.0, c: 0.0, d: 1.0, tx: x0 - b.x0 * k, ty: 0.0 };
    for c in drawn {
        if let Command::Draw(d) = c {
            d.transform = to.mul(&d.transform);
        }
    }
}

fn grown_part(inst: &Instance, matrix: Mat2d, g: Grow, kx: f32, bounds: &dyn Fn() -> Option<RectF>) -> Mat2d {
    // A part kept near the card's left edge keeps its place along it (its distance from the edge widened too).
    let along = |m: Mat2d| match bounds() {
        Some(b) => Mat2d::translate((kx - 1.0) * (b.x0 - g.pivot), 0.0).mul(&m),
        None => m,
    };
    match inst.name.as_str() {
        // The level number: at the top left of the model's box (its top as `square_frame` draws it), as the gear
        // steps' rider view has it.
        "mcLevel" => match bounds() {
            Some(b) => {
                let px = if g.wide_px > 1e-3 { g.wide / g.wide_px } else { 0.0 };
                let left = g.pivot + (g.inner_x[0] - g.pivot) * kx + inner_shift(g) + look().level_x_px * px;
                let top = g.inner_top + (g.inner_bottom - g.inner_top) * look().view_top_drop
                    - look().view_top_raise_px * px
                    + look().level_y_px * px;
                Mat2d::translate(left - b.x0, top - b.y0).mul(&matrix)
            }
            None => along(matrix),
        },
        "mcTitle" => along(matrix),
        // The XP bar: as wide as the model's box above it, edge to edge.
        "mcLevelProgress" => match bounds() {
            Some(b) => {
                let [l, r] = g.inner_x.map(|x| g.pivot + (x - g.pivot) * kx + inner_shift(g));
                let sx = (r - l) / (b.x1 - b.x0).max(1e-3);
                Mat2d::translate(l - b.x0, g.by).mul(&stretched(matrix, b.x0, 0.0, sx, 1.0))
            }
            None => Mat2d::translate(0.0, g.by).mul(&stretched(matrix, g.pivot, 0.0, kx, 1.0)),
        },
        "mcInnerframe" | "mcCompareGlint" => {
            Mat2d::translate(inner_shift(g), 0.0).mul(&stretched(matrix, g.pivot, 0.0, kx, 1.0))
        }
        name if name == "mcBacker" || inst.character.as_ref().is_some_and(|c| c.id == 44) => match bounds() {
            Some(b) => {
                let h = b.y1 - b.y0;
                stretched(matrix, g.pivot, b.y0, kx, (h + g.by) / h)
            }
            None => stretched(matrix, g.pivot, 0.0, kx, 1.0),
        },
        _ => matrix,
    }
}

/// The rider showcase's widened card: its frames' nine-slice grids keep their whole width as fixed edges (they were
/// made only to stretch downwards), so for the grown card all but a thin band at each side (the border's own
/// thickness) stretches: the angled bottom's lines then stretch straight, with no bend where a fixed band meets the
/// stretching middle.
fn widened_grid(inst: &Instance, grid: RectF, bounds: RectF) -> RectF {
    let grown = !ghosting() && GROW.lock().ok().and_then(|g| *g).is_some_and(|g| inst.parent == Some(g.cell));
    if !grown || bounds.is_empty() {
        return grid;
    }
    let edge = (bounds.x1 - bounds.x0) * 0.05;
    RectF { x0: bounds.x0 + edge, x1: bounds.x1 - edge, ..grid }
}

/// A portrait in a card of the moving list: its card (an inner `mcCell`) sits in an outer `mcCell`.
fn in_list_card(player: &Player, inst: &Instance) -> bool {
    let parent = |i: &Instance| i.parent.and_then(|p| player.get(p));
    parent(inst).filter(|c| c.name == "mcCell").and_then(parent).is_some_and(|o| o.name == "mcCell")
}

fn highlighted_rider_portrait(lib: &Library, player: &Player, id: InstanceId, inst: &Instance, alpha: f32) -> bool {
    if inst.name != "mcPortraitContainer" || alpha < 0.6 || !ssx_core::rider_showcase::enabled() {
        return false;
    }
    let name = ssx_core::rider_showcase::highlight_portrait();
    if name.is_empty() {
        return false;
    }
    let prefix = format!("{name}_");
    let mut stack = vec![(id, 0usize)];
    while let Some((at, depth)) = stack.pop() {
        let Some(i) = player.get(at) else { continue };
        let path = lib.movie(i.movie).path.replace('\\', "/").to_ascii_lowercase();
        let file = path.rsplit('/').next().unwrap_or("");
        if file.starts_with(&prefix) && file.ends_with(".dds") {
            return true;
        }
        // (a rider not owned yet: the locked picture, `locked/psymon.dds`)
        if path.contains("riderportraitslarge/locked/") && file.strip_suffix(".dds") == Some(name.as_str()) {
            return true;
        }
        if depth < 4
            && let InstanceKind::Sprite(s) = &i.kind
        {
            stack.extend(s.children.values().map(|&c| (c, depth + 1)));
        }
    }
    false
}

/// The rider showcase's list: the highlighted rider's card held still, its left edge under the header's EXPLORE
/// breadcrumb's; the other riders before and after it in the list's own order (the game's, not the menu's cards':
/// the menu hands riders from card to card as it scrolls), evenly spaced, sliding a slot at a time as the highlight
/// moves, the list going round. Each rider shows on one card (the menu's least faded one), unfaded; the menu's other
/// copies are hidden. The cards' own places are moved (so the mouse finds them where they're seen); when the
/// showcase is off they go back as the menu had them.
/// The rider the list's menu has just highlighted, before the game (and so the showcase) has heard of it (the menu
/// moves its highlight as the button's pressed; the game hears of it at its next 30 Hz step): its portrait name, and
/// when.
static EARLY: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);

/// The rider the list's menu has highlighted ahead of the game, if any (for a second at most): the showcase shows
/// it till the game catches up.
pub fn rider_list_early() -> Option<String> {
    EARLY.lock().ok().and_then(|e| e.as_ref().filter(|(_, t)| t.elapsed().as_secs_f32() < 1.0).map(|(r, _)| r.clone()))
}

/// The game has caught up with the list's menu (its highlighted rider is the one the menu highlighted).
pub fn clear_rider_list_early() {
    if let Ok(mut e) = EARLY.lock() {
        *e = None;
    }
}

/// The rider list's menu (`mcRiderMenu`, a `components.RiderMenu`) as last laid out: kept for `read_rider_menu`.
static RIDER_MENU: std::sync::Mutex<Option<InstanceId>> = std::sync::Mutex::new(None);
/// The rider list's menu's cells as the menu itself has them: each card (the menu's own child, a `clipInstance`) and
/// the list item (the rider's index in the list) the menu has put in it. The menu hands riders from card to card as it
/// scrolls and loads a rider's pictures into a card a moment later (the card meanwhile shows nothing, or "NA"): by its
/// item, a card is known as its rider's before its pictures are in.
/// (and how many items the menu has: its items are the list's riders only when it has as many)
static RIDER_CELLS: std::sync::Mutex<(Vec<(InstanceId, usize)>, usize)> = std::sync::Mutex::new((Vec::new(), 0));

/// Reads the rider list's menu's cells (`read_rider_menu`'s note): before `relayout_rider_list`, each frame.
/// A port mod (the test peak): its drop screen's button bar (the one with Freeride on X) also shows Y "Switch Event"
/// (Y turns its events between Trick It and Race It), added with the bar's own `AddButton` in the style of Freeride's
/// button; taken off again when the screen isn't the test peak's.
pub fn test_peak_callout(cx: &mut crate::avm1::Ctx, show: bool) {
    use crate::avm1::value::Value;
    const LABEL: &str = TEST_PEAK_LABEL;
    static ADDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !show && !ADDED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let mut callout = Value::Object(cx.vm.global);
    for p in ["components", "ButtonCallout"] {
        callout = cx.get_member(&callout, p).unwrap_or_default();
    }
    let number = |cx: &mut crate::avm1::Ctx, obj: &Value, name: &str| {
        let v = cx.get_member(obj, name).ok()?;
        let n = cx.to_number(&v);
        n.is_finite().then_some(n)
    };
    let (Some(x), Some(y)) =
        (number(cx, &callout, "CALLOUT_FACE_BUTTON_TERTIARY"), number(cx, &callout, "CALLOUT_FACE_BUTTON_QUATERNARY"))
    else {
        return;
    };
    let objects: Vec<_> = cx
        .vm
        .display_objs
        .iter()
        .filter(|(id, _)| cx.player.get(**id).is_some_and(|i| matches!(i.kind, InstanceKind::Sprite(_))))
        .map(|(_, &o)| o)
        .collect();
    let mut added = false;
    for o in objects {
        let bar = Value::Object(o);
        let Ok(infos) = cx.get_member(&bar, "mButtonInfoArray") else { continue };
        if !matches!(infos, Value::Object(_)) || !cx.get_member(&bar, "AddButton").is_ok_and(|f| cx.is_function(&f)) {
            continue;
        }
        let n = number(cx, &infos, "length").unwrap_or(0.0).clamp(0.0, 16.0) as usize;
        let (mut style, mut ours, mut freeride) = (None, false, false);
        for i in 0..n {
            let info = cx.get_member(&infos, &i.to_string()).unwrap_or_default();
            let icon = number(cx, &info, "iconId");
            let label = cx.get_member(&info, "label").unwrap_or_default();
            let label = cx.to_string(&label).map(|s| s.to_string()).unwrap_or_default();
            if icon == Some(x) {
                freeride = true;
                style = cx.get_member(&info, "style").ok();
            }
            if icon == Some(y) && label == LABEL {
                ours = true;
            }
        }
        if show && freeride {
            wrap_callout_bar(cx, &bar, x, y);
            if ours {
                callout_order(cx, &bar, x, y);
            }
        }
        if show && freeride && !ours {
            if let Ok((f, _)) = cx.get_method(&bar, "AddButton") {
                let args = [
                    Value::Number(y),
                    Value::str(LABEL),
                    style.unwrap_or_default(),
                    Value::Undefined,
                    Value::Undefined,
                ];
                cx.call_top(&f, bar.clone(), &args);
            }
            added = true;
        } else if !show && ours {
            if let Ok((f, _)) = cx.get_method(&bar, "RemoveButtonById") {
                cx.call_top(&f, bar.clone(), &[Value::Number(y)]);
            }
        } else if show && ours {
            added = true;
        }
    }
    ADDED.store(added, std::sync::atomic::Ordering::Relaxed);
}

/// The test peak's Y button kept steady on its drop screen: the screen takes its bar's Y button off and puts its
/// buttons back as the chosen drop changes, and a button put back shows a frame or two late (it loads first), so the Y
/// blinked as the drops were scrolled. The bar's own `AddButton` and `RemoveButtonById` are wrapped (once a bar): on the
/// test peak's drop screen, the Y isn't taken off (nor another Y put in its place), and when X (Freeride) is put back,
/// the Y goes in just after it, in the same moment.
fn wrap_callout_bar(cx: &mut crate::avm1::Ctx, bar: &crate::avm1::value::Value, x: f64, y: f64) {
    use crate::avm1::object::{Func, FuncCode};
    use crate::avm1::value::Value;
    if cx.get_member(bar, "__pa_wrapped").is_ok_and(|v| matches!(v, Value::Bool(true))) {
        return;
    }
    let (Ok((add, _)), Ok((remove, _))) = (cx.get_method(bar, "AddButton"), cx.get_method(bar, "RemoveButtonById"))
    else {
        return;
    };
    if !cx.is_function(&add) || !cx.is_function(&remove) {
        return;
    }
    let wrapped_add = cx.new_function_object(Func { code: FuncCode::Native(callout_add), scope: None, base: None });
    let wrapped_remove =
        cx.new_function_object(Func { code: FuncCode::Native(callout_remove), scope: None, base: None });
    for (k, v) in [
        ("__pa_add", add),
        ("__pa_remove", remove),
        ("__pa_x", Value::Number(x)),
        ("__pa_y", Value::Number(y)),
        ("AddButton", Value::Object(wrapped_add)),
        ("RemoveButtonById", Value::Object(wrapped_remove)),
        ("__pa_wrapped", Value::Bool(true)),
    ] {
        let _ = cx.set_member(bar, k, v);
    }
}

const TEST_PEAK_LABEL: &str = "Switch Event";

fn callout_number(cx: &mut crate::avm1::Ctx, v: &crate::avm1::value::Value) -> f64 {
    cx.to_number(v)
}

fn callout_add(
    cx: &mut crate::avm1::Ctx,
    this: crate::avm1::value::Value,
    args: &[crate::avm1::value::Value],
) -> Result<crate::avm1::value::Value, crate::avm1::Fault> {
    use crate::avm1::value::Value;
    let orig = cx.get_member(&this, "__pa_add").unwrap_or_default();
    let on = ssx_assets::content::data::dev_peak::drop_screen();
    let x = cx.get_member(&this, "__pa_x").map(|v| callout_number(cx, &v)).unwrap_or(f64::NAN);
    let y = cx.get_member(&this, "__pa_y").map(|v| callout_number(cx, &v)).unwrap_or(f64::NAN);
    let icon = args.first().map_or(f64::NAN, |v| callout_number(cx, v));
    let label = args.get(1).and_then(|v| cx.to_string(v).ok()).map(|s| s.to_string()).unwrap_or_default();
    // (another Y, not ours, on the test peak's drop screen: left out, ours stays)
    if on && icon == y && label != TEST_PEAK_LABEL {
        return Ok(Value::Undefined);
    }
    let out = cx.call(&orig, this.clone(), args, Value::Undefined)?;
    // (X put back: ours just after it, unless it's there)
    if on && icon == x && !callout_has(cx, &this, y) {
        let style = args.get(2).cloned().unwrap_or_default();
        let ours = [Value::Number(y), Value::str(TEST_PEAK_LABEL), style, Value::Undefined, Value::Undefined];
        cx.call(&orig, this, &ours, Value::Undefined)?;
    } else if on && icon == x {
        // (X put back after ours (it goes in at the end): swapped back, so Freeride stays first)
        callout_order(cx, &this, x, y);
    }
    Ok(out)
}

/// Freeride (X) kept before ours (Y) on the bar: if the screen put X back after it (it does as Y switches the event),
/// the two swapped in the bar's lists (its buttons' info and their clips) and the bar laid out again, without loading
/// either button again (no blink).
fn callout_order(cx: &mut crate::avm1::Ctx, bar: &crate::avm1::value::Value, x: f64, y: f64) {
    use crate::avm1::value::Value;
    let Ok(infos) = cx.get_member(bar, "mButtonInfoArray") else { return };
    let n = cx.get_member(&infos, "length").map(|v| cx.to_number(&v)).unwrap_or(0.0);
    let n = if n.is_finite() { n.clamp(0.0, 16.0) as usize } else { 0 };
    let at = |cx: &mut crate::avm1::Ctx, icon: f64| {
        (0..n).find(|i| {
            let info = cx.get_member(&infos, &i.to_string()).unwrap_or_default();
            cx.get_member(&info, "iconId").is_ok_and(|v| cx.to_number(&v) == icon)
        })
    };
    let (Some(xi), Some(yi)) = (at(cx, x), at(cx, y)) else { return };
    if xi < yi {
        return;
    }
    for list in ["mButtonInfoArray", "mButtonArray"] {
        let Ok(arr) = cx.get_member(bar, list) else { continue };
        if !matches!(arr, Value::Object(_)) {
            continue;
        }
        let (a, b) = (xi.to_string(), yi.to_string());
        let va = cx.get_member(&arr, &a).unwrap_or_default();
        let vb = cx.get_member(&arr, &b).unwrap_or_default();
        let _ = cx.set_member(&arr, &a, vb);
        let _ = cx.set_member(&arr, &b, va);
    }
    if let Ok((f, _)) = cx.get_method(bar, "AdjustPosition") {
        let _ = cx.call(&f, bar.clone(), &[], Value::Undefined);
    }
}

fn callout_remove(
    cx: &mut crate::avm1::Ctx,
    this: crate::avm1::value::Value,
    args: &[crate::avm1::value::Value],
) -> Result<crate::avm1::value::Value, crate::avm1::Fault> {
    use crate::avm1::value::Value;
    let orig = cx.get_member(&this, "__pa_remove").unwrap_or_default();
    let y = cx.get_member(&this, "__pa_y").map(|v| callout_number(cx, &v)).unwrap_or(f64::NAN);
    let icon = args.first().map_or(f64::NAN, |v| callout_number(cx, v));
    if ssx_assets::content::data::dev_peak::drop_screen() && icon == y {
        return Ok(Value::Undefined);
    }
    cx.call(&orig, this, args, Value::Undefined)
}

/// Whether the bar has a button of this icon.
fn callout_has(cx: &mut crate::avm1::Ctx, bar: &crate::avm1::value::Value, icon: f64) -> bool {
    let Ok(infos) = cx.get_member(bar, "mButtonInfoArray") else { return false };
    let n = cx.get_member(&infos, "length").map(|v| cx.to_number(&v)).unwrap_or(0.0);
    let n = if n.is_finite() { n.clamp(0.0, 16.0) as usize } else { 0 };
    (0..n).any(|i| {
        let info = cx.get_member(&infos, &i.to_string()).unwrap_or_default();
        cx.get_member(&info, "iconId").is_ok_and(|v| cx.to_number(&v) == icon)
    })
}

/// The rider list's slides at the game's length, or quicker (`quick`): `components.RiderMenu`'s tween length.
fn quick_slides(cx: &mut crate::avm1::Ctx, quick: bool) {
    use crate::avm1::value::Value;
    /// The game's own length, kept from before it was first changed.
    static GAME_LENGTH: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);
    let mut class = Value::Object(cx.vm.global);
    for p in ["components", "RiderMenu"] {
        class = cx.get_member(&class, p).unwrap_or_default();
    }
    if !matches!(class, Value::Object(_)) {
        return;
    }
    let name = "ANIMATE_SELECTION_TWEEN_LENGTH";
    let now = cx.get_member(&class, name).map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
    if !now.is_finite() || now <= 0.0 {
        return;
    }
    let Ok(mut game) = GAME_LENGTH.lock() else { return };
    let game = *game.get_or_insert(now);
    let want = if quick { game * f64::from(look().quick_slide) } else { game };
    if (now - want).abs() > 1e-6 {
        let _ = cx.set_member(&class, name, Value::Number(want));
    }
}

pub fn read_rider_menu(cx: &mut crate::avm1::Ctx) {
    use crate::avm1::value::Value;
    let mut cells = Vec::new();
    let mut items = 0;
    let menu = RIDER_MENU.lock().ok().and_then(|m| *m);
    if let Some(menu) = menu.filter(|&m| cx.player.get(m).is_some_and(|i| i.name == "mcRiderMenu")) {
        let obj = Value::Object(cx.object_for(menu));
        let number = |cx: &mut crate::avm1::Ctx, name: &str| {
            let v = cx.get_member(&obj, name).ok()?;
            let n = cx.to_number(&v);
            n.is_finite().then_some(n)
        };
        // (the Custom Event Menus mod: the menu given a card for every rider. It makes `mMaxVisibleItems` cards (14,
        // fewer than the riders now there are more of them), so riders far from the highlighted one had no card till
        // it scrolled near them. Once per menu, while it's active and still: its most cards raised to its riders' count
        // and its cards made again as it does when its riders are published (`RefreshMenuItems`, no argument:
        // `AdjustItems(mMenuData.length)` makes that many cards on a list going round, `UpdateCellsWithData` fills
        // them). Should the menu not come out whole, it's put back as it was.)
        static RAISED: std::sync::Mutex<Option<InstanceId>> = std::sync::Mutex::new(None);
        let flag =
            |cx: &mut crate::avm1::Ctx, name: &str| cx.get_member(&obj, name).map(|v| cx.to_bool(&v)).unwrap_or(false);
        // (the Custom Event Menus mod: while the mouse moves the list several cards, each card's slide is quicker
        // (`components.RiderMenu.ANIMATE_SELECTION_TWEEN_LENGTH`), and the next move goes as soon as one's done)
        ssx_core::rider_showcase::set_menu_animating(flag(cx, "mIsAnimating"));
        quick_slides(cx, ssx_core::rider_showcase::quick_scroll());
        let tried = RAISED.lock().ok().and_then(|r| *r) == Some(menu);
        if !tried
            && let (Some(max), Some(total)) = (number(cx, "mMaxVisibleItems"), number(cx, "mNumTotalItems"))
            && total >= 1.0
            && flag(cx, "mIsActive")
            && !flag(cx, "mIsAnimating")
            && flag(cx, "mIsCircular")
        {
            if let Ok(mut r) = RAISED.lock() {
                *r = Some(menu);
            }
            if max < total
                && total <= 64.0
                && let Ok((refresh, _)) = cx.get_method(&obj, "RefreshMenuItems")
                && cx.is_function(&refresh)
                && cx.set_member(&obj, "mMaxVisibleItems", Value::Number(total)).is_ok()
            {
                cx.call_top(&refresh, obj.clone(), &[]);
                let whole = number(cx, "mFirstVisibleItemIndex").is_some()
                    && number(cx, "mNumVisibleItems").is_some_and(|v| v >= 1.0)
                    && number(cx, "mNumTotalItems") == Some(total);
                if !whole && cx.set_member(&obj, "mMaxVisibleItems", Value::Number(max)).is_ok() {
                    cx.call_top(&refresh, obj.clone(), &[]);
                }
            }
        }
        let first = number(cx, "mFirstVisibleItemIndex");
        let total = number(cx, "mNumTotalItems");
        let visible = number(cx, "mNumVisibleItems");
        let circular = cx.get_member(&obj, "mIsCircular").map(|v| cx.to_bool(&v)).unwrap_or(false);
        if let (Some(first), Some(total), Some(visible)) = (first, total, visible)
            && total >= 1.0
            && let Ok((get, _)) = cx.get_method(&obj, "GetCellByIndex")
            && cx.is_function(&get)
        {
            let (first, total, visible) = (first as i64, total.min(1024.0) as i64, visible.clamp(0.0, 128.0) as i64);
            items = total as usize;
            for i in 0..visible {
                let item = if circular { (first + i).rem_euclid(total) } else { first + i };
                if item < 0 || item >= total {
                    continue;
                }
                let cell = cx.call_top(&get, obj.clone(), &[Value::Number(i as f64)]);
                let Some(mut c) = cx.display_of(&cell) else { continue };
                // (the menu's own child: the card)
                let mut steps = 0;
                while let Some(parent) = cx.player.get(c).and_then(|k| k.parent)
                    && parent != menu
                    && steps < 8
                {
                    c = parent;
                    steps += 1;
                }
                if cx.player.get(c).is_some_and(|k| k.parent == Some(menu)) {
                    cells.push((c, item as usize));
                }
            }
        }
    }
    if let Ok(mut c) = RIDER_CELLS.lock() {
        *c = (cells, items);
    }
}

/// The rider list's menu's cells as last read: how many cards it has, and how many items (for the log).
pub fn rider_menu_counts() -> (usize, usize) {
    RIDER_CELLS.lock().map(|c| (c.0.len(), c.1)).unwrap_or((0, 0))
}

pub fn relayout_rider_list(lib: &Library, player: &mut Player, viewport: (u32, u32), mode: ScaleMode) {
    // (the Enhanced Menus mod off: nothing done)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    use std::collections::HashMap;
    use std::sync::Mutex;
    /// A card as the menu had it: its place, whether it showed, its fade (and its outer cell's).
    #[derive(Clone, Copy)]
    struct Own {
        x: f32,
        y: f32,
        /// Its scale (the cards either side of the highlighted one are drawn smaller when they would not all fit).
        abcd: [f32; 4],
        visible: bool,
        alpha: f32,
        cell: Option<(InstanceId, f32)>,
    }
    struct State {
        menu: Option<InstanceId>,
        bio: Option<InstanceId>,
        /// The header's first breadcrumb (EXPLORE): the highlighted card's left edge lines up under its box's.
        crumb: Option<InstanceId>,
        own: HashMap<InstanceId, Own>,
        /// Each rider's place as drawn now (sliding), and its slot (from the highlighted card's) last frame.
        now: HashMap<String, f32>,
        slot: HashMap<String, i64>,
        at: Option<std::time::Instant>,
        /// The riders whose cards the menu showed highlighted last frame, and the rider the menu has just highlighted
        /// before the showcase knows (with the showcase's highlighted rider then, and when).
        lit: std::collections::HashSet<String>,
        /// The gear and perks box (`mcBioTop`) moved to line up with the highlighted card: its own place.
        bio_own: Option<(InstanceId, f32, f32)>,
        /// Plain copies of cards sliding on from their last places (the newly highlighted card's): its rider, where
        /// it's drawn now, where from, where to, and whether it fades as it goes (off the list's end).
        ghosts: Vec<(String, f32, f32, f32, bool)>,
        /// Last frame was past the rider step (the gear steps); and when the rider step came back from there (its
        /// other cards fading in as the rider's view moves back into the highlighted card).
        was_gear: Option<std::time::Instant>,
        back_at: Option<std::time::Instant>,
        /// How far the whole list (but the highlighted card) is drawn from its places, easing to none: a step along
        /// the list moves every card by one place together (none lagging the others).
        shift: f32,
    }
    static STATE: Mutex<Option<State>> = Mutex::new(None);
    let Ok(mut guard) = STATE.lock() else { return };
    let st = guard.get_or_insert_with(|| State {
        menu: None,
        bio: None,
        crumb: None,
        own: HashMap::new(),
        now: HashMap::new(),
        slot: HashMap::new(),
        at: None,
        lit: std::collections::HashSet::new(),
        bio_own: None,
        ghosts: Vec::new(),
        was_gear: None,
        back_at: None,
        shift: 0.0,
    });
    if let Ok(mut g) = GHOST.lock() {
        g.clear();
    }
    if let Ok(mut t) = GHOST_TOP.lock() {
        *t = None;
    }
    let dt = st.at.replace(std::time::Instant::now()).map_or(0.0, |t| t.elapsed().as_secs_f32().min(0.1));
    let mut highlighted = ssx_core::rider_showcase::highlight_portrait();
    let order = ssx_core::rider_showcase::list_order();
    let on = ssx_core::rider_showcase::enabled() && !highlighted.is_empty() && order.len() >= 2;
    let gear = ssx_core::rider_showcase::enabled() && ssx_core::rider_showcase::gear_view();
    // (the gear steps seen last: kept through the menu's handing round of its instances on the way back)
    if gear {
        st.was_gear = Some(std::time::Instant::now());
    }
    if st.was_gear.is_some_and(|t| t.elapsed().as_secs_f32() > 3.0) {
        st.was_gear = None;
    }
    let from_gear = st.was_gear.is_some();
    if !from_gear && st.back_at.is_none() {
        BIO_FADE.store(1.0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }

    let restore = |st: &mut State, player: &mut Player| {
        for (&c, own) in &st.own {
            if let Some(i) = player.get_mut(c) {
                i.matrix.tx = own.x;
                i.matrix.ty = own.y;
                [i.matrix.a, i.matrix.b, i.matrix.c, i.matrix.d] = own.abcd;
                i.visible = own.visible;
                i.cxform.mult[3] = own.alpha;
            }
            if let Some((cell, alpha)) = own.cell
                && let Some(i) = player.get_mut(cell)
            {
                i.cxform.mult[3] = alpha;
            }
        }
        st.own.clear();
        st.now.clear();
        st.slot.clear();
        st.ghosts.clear();
        if let Some((b, x, y)) = st.bio_own.take()
            && let Some(i) = player.get_mut(b)
        {
            i.matrix.tx = x;
            i.matrix.ty = y;
        }
    };

    // The menu (`mcRiderMenu`) and the box over it: kept from the last frame while they're there.
    if st.menu.is_none_or(|m| player.get(m).is_none_or(|i| i.name != "mcRiderMenu")) {
        st.menu = None;
        st.bio = None;
        st.crumb = None;
        st.own.clear();
        st.now.clear();
        st.slot.clear();
        st.lit.clear();
        st.bio_own = None;
        clear_rider_list_early();
        if !on && !gear {
            return;
        }
        let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
        while let Some((id, depth)) = stack.pop() {
            let Some(i) = player.get(id) else { continue };
            if i.name == "mcRiderMenu" {
                st.menu = Some(id);
            }
            if i.name == "mcBioTop" {
                st.bio = Some(id);
            }
            if i.name == "mcCrumb0" && player.get(i.parent.unwrap_or(id)).is_some_and(|p| p.name == "mcBreadcrumb") {
                st.crumb = Some(id);
            }
            if st.menu.is_some() && st.bio.is_some() && st.crumb.is_some() {
                break;
            }
            if depth < 14
                && let InstanceKind::Sprite(s) = &i.kind
            {
                stack.extend(s.children.values().map(|&c| (c, depth + 1)));
            }
        }
    }
    if let Ok(mut m) = RIDER_MENU.lock() {
        *m = st.menu;
    }
    let Some(menu) = st.menu else { return };
    if on && !gear && st.was_gear.take().is_some() {
        st.back_at = Some(std::time::Instant::now());
    }
    // (back from the gear steps: the other cards fading in as the rider's view moves back, and on a little after)
    let fade_in = st.back_at.map_or(1.0, |t| {
        let p = t.elapsed().as_secs_f32() / look().fade_in_secs;
        let e = p.clamp(0.0, 1.0);
        e * e * (3.0 - 2.0 * e)
    });
    if fade_in >= 1.0 {
        st.back_at = None;
    }
    // (the gear and perks box fades in with the list)
    let bio = if st.was_gear.is_some() { 0.0 } else { fade_in };
    BIO_FADE.store(bio.to_bits(), std::sync::atomic::Ordering::Relaxed);
    if !on {
        restore(st, player);
        if let Ok(mut m) = CARD_RIDERS.lock() {
            *m = None;
        }
        // (on the way back from the gear steps, before the showcase has the list again: its cards not shown yet (no
        // blink of the whole list before it fades in))
        if st.was_gear.is_some()
            && !gear
            && let Some(InstanceKind::Sprite(s)) = player.get(menu).map(|m| &m.kind)
        {
            let clips: Vec<InstanceId> = s.children.values().copied().collect();
            for c in clips {
                if let Some(i) = player.get_mut(c)
                    && i.name.starts_with("clipInstance")
                {
                    i.visible = false;
                }
            }
        }
        // (past the rider step, and on the way there and back: the list's cards gone at once, the chosen rider's 3-D
        // view moving between its card's place and its own)
        if gear && let Some(InstanceKind::Sprite(s)) = player.get(menu).map(|m| &m.kind) {
            let clips: Vec<InstanceId> = s.children.values().copied().collect();
            for c in clips {
                if let Some(i) = player.get_mut(c)
                    && i.name.starts_with("clipInstance")
                {
                    i.visible = false;
                }
            }
        }
        return;
    }
    let clips: Vec<InstanceId> = match player.get(menu).map(|m| &m.kind) {
        Some(InstanceKind::Sprite(s)) => s
            .children
            .values()
            .copied()
            .filter(|&c| player.get(c).is_some_and(|i| i.name.starts_with("clipInstance")))
            .collect(),
        _ => return,
    };

    // Each card: its rider, how faded the menu has it, and its left edge (its backing's, in the menu's units, from
    // the card's own place).
    struct Card {
        clip: InstanceId,
        rider: Option<String>,
        alpha: f32,
        /// The card's backing's left and right edges and its top (menu units, from the card's own place, at the
        /// menu's own scale).
        edges: Option<(f32, f32, f32, f32)>,
        /// Its rider known from the menu's own cells (its pictures maybe not in yet), not from its pictures.
        by_item: bool,
        /// Its highlight frames are up; and where its clip, outer and inner cells are in their timelines.
        lit44: bool,
        frames: [u16; 3],
        inner: Option<InstanceId>,
    }
    let child = |player: &Player, of: InstanceId, name: &str| match player.get(of).map(|i| &i.kind) {
        Some(InstanceKind::Sprite(s)) => {
            s.children.values().copied().find(|&k| player.get(k).is_some_and(|k| k.name == name))
        }
        _ => None,
    };
    let cells = RIDER_CELLS.lock().ok().filter(|c| c.1 == order.len()).map(|c| c.0.clone()).unwrap_or_default();
    // (the menu's items trusted as the list's riders when, of its cards showing pictures, most show the rider its item
    // says)
    let trust_items = {
        let (mut agree, mut differ) = (0, 0);
        for &(clip, item) in &cells {
            let portrait = child(player, clip, "mcCell")
                .and_then(|o| child(player, o, "mcCell"))
                .and_then(|n| child(player, n, "mcPortraitContainer"));
            let Some(name) = portrait.and_then(|p| card_portrait_name(lib, player, p)) else { continue };
            if order.get(item) == Some(&name) {
                agree += 1;
            } else {
                differ += 1;
            }
        }
        agree > 0 && agree >= differ * 2
    };
    let mut cards = Vec::new();
    for &c in &clips {
        let Some(i) = player.get(c) else { continue };
        let outer = child(player, c, "mcCell");
        let inner = outer.and_then(|o| child(player, o, "mcCell"));
        let portrait = inner.and_then(|n| child(player, n, "mcPortraitContainer"));
        st.own.entry(c).or_insert_with(|| Own {
            x: i.matrix.tx,
            y: i.matrix.ty,
            abcd: [i.matrix.a, i.matrix.b, i.matrix.c, i.matrix.d],
            visible: i.visible,
            alpha: i.cxform.mult[3],
            cell: outer.and_then(|o| player.get(o).map(|oi| (o, oi.cxform.mult[3]))),
        });
        let alpha = [Some(c), outer, inner, portrait]
            .into_iter()
            .flatten()
            .map(|k| player.get(k).map_or(1.0, |k| k.cxform.mult[3]))
            .product::<f32>();
        let edges = inner.and_then(|n| {
            let bk = child(player, n, "mcBacker")?;
            let kb = player.local_bounds(lib, bk);
            if kb.is_empty() {
                return None;
            }
            let mut m = player.get(bk)?.matrix;
            for k in [inner, outer].into_iter().flatten() {
                m = player.get(k)?.matrix.mul(&m);
            }
            let [a, b, cc, d] = st.own.get(&c).map(|o| o.abcd)?;
            let m = Mat2d { a, b, c: cc, d, tx: 0.0, ty: 0.0 }.mul(&m);
            let b = kb.transform(&m);
            Some((b.x0, b.x1, b.y0, b.y1))
        });
        let pictured = portrait.and_then(|p| card_portrait_name(lib, player, p)).filter(|r| order.contains(r));
        // (a regular rider's card: its portrait's place on it kept for the retro riders' cards, should one of theirs
        // be the first highlighted)
        if let (Some(r), Some(p), Some(n)) = (pictured.as_deref(), portrait, inner)
            && !r.starts_with("dlc")
            && PORTRAIT_FIT.lock().is_ok_and(|f| f.is_none())
            && let Some(f) = child(player, n, "mcInnerframe")
        {
            let pb = player.local_bounds(lib, p);
            let fb = player.local_bounds(lib, f);
            if let (Some(pi), Some(fi)) = (player.get(p), player.get(f))
                && !pb.is_empty()
                && !fb.is_empty()
            {
                let _ = portrait_fit(pb.transform(&pi.matrix), Some(fb.transform(&fi.matrix)), true);
            }
        }
        // (the card's rider: as the menu has put it there (its item), when the menu's items are known to be the list's
        // riders; else by its pictures. Its pictures may be another rider's still (the menu loads a card's pictures
        // only as it comes into its own view): such a card, or one with none yet, counts as having no pictures)
        let item_rider = cells.iter().find(|(k, _)| *k == c).and_then(|e| order.get(e.1).cloned());
        let (rider, by_item) = match (trust_items, item_rider) {
            (true, Some(r)) => {
                let ok = pictured.as_deref() == Some(r.as_str());
                (Some(r), !ok)
            }
            (_, item) => match pictured {
                Some(p) => (Some(p), false),
                None => (item, true),
            },
        };
        let lit44 = inner.is_some_and(|n| match player.get(n).map(|i| &i.kind) {
            Some(InstanceKind::Sprite(s)) => s.children.values().any(|&k| {
                player.get(k).is_some_and(|k| {
                    k.visible && k.cxform.mult[3] > 0.5 && k.character.as_ref().is_some_and(|ch| ch.id == 44)
                }) && !player.local_bounds(lib, k).is_empty()
            }),
            _ => false,
        });
        let frame = |k: Option<InstanceId>| match k.and_then(|k| player.get(k)).map(|i| &i.kind) {
            Some(InstanceKind::Sprite(s)) => s.current_frame,
            _ => 0,
        };
        let frames = [frame(Some(c)), frame(outer), frame(inner)];
        cards.push(Card { clip: c, rider, alpha, edges, by_item, lit44, frames, inner });
    }

    // Each rider of the list on one card: the least faded the menu has for it.
    let mut shown: HashMap<&str, usize> = HashMap::new();
    for (k, card) in cards.iter().enumerate() {
        let Some(r) = card.rider.as_deref() else { continue };
        // (a card showing the rider's pictures before one only waiting for them; then the least faded)
        let better = shown.get(r).is_none_or(|&o| (!card.by_item, card.alpha) > (!cards[o].by_item, cards[o].alpha));
        if better && order.iter().any(|o| o == r) {
            shown.insert(r, k);
        }
    }
    // The menu highlights a card (on its own, as the button's pressed) a frame or so before the showcase learns of it
    // (from the game's side): the card it has just lit is the highlighted one from now, so it's never seen lit (green)
    // anywhere but in the highlighted place.
    // (a card is lit when its cells stand elsewhere in their timelines than most cards' do, or when its highlight
    // frames are up while most cards' aren't)
    let ks: Vec<usize> = shown.values().copied().collect();
    let with44 = ks.iter().filter(|&&k| cards[k].lit44).count();
    let use44 = with44 > 0 && with44 * 2 < ks.len();
    let lit_now: std::collections::HashSet<String> =
        shown.iter().filter(|&(_, &k)| use44 && cards[k].lit44).map(|(r, _)| (*r).to_string()).collect();
    let newly: Vec<String> = lit_now.difference(&st.lit).cloned().collect();
    let first_look = st.lit.is_empty() && st.slot.is_empty();
    // (only the card next to the highlighted one, either side: one step of the list)
    let at = |r: &str| order.iter().position(|o| o == r);
    let next_to = |a: &str, b: &str| match (at(a), at(b)) {
        (Some(i), Some(j)) => {
            let n = order.len();
            (i + 1) % n == j || (j + 1) % n == i
        }
        _ => false,
    };
    if newly.len() == 1
        && newly[0] != highlighted
        && next_to(&newly[0], &highlighted)
        && !first_look
        && lit_now.len() * 2 < ks.len().max(2)
    {
        if let Ok(mut e) = EARLY.lock() {
            *e = Some((newly[0].clone(), std::time::Instant::now()));
        }
    }
    st.lit = lit_now;
    if let Ok(mut m) = CARD_RIDERS.lock() {
        *m = Some(shown.iter().map(|(r, &k)| (cards[k].clip, ((*r).to_string(), !cards[k].by_item))).collect());
    }
    if let Some(r) = rider_list_early().filter(|r| shown.contains_key(r.as_str())) {
        highlighted = r;
        ssx_core::rider_showcase::set_highlight_portrait(&highlighted);
    }
    let list: Vec<(&String, usize)> = order.iter().filter_map(|r| shown.get(r.as_str()).map(|&k| (r, k))).collect();
    let n = list.len();
    let Some(h) = list.iter().position(|(r, _)| **r == highlighted) else { return };
    if n < 2 {
        return;
    }

    // The slots: the menu's own spacing (between its cards' places); the highlighted card's left edge under the
    // EXPLORE breadcrumb's box's (else the box over the list, else where the menu's first card was); as many riders
    // before it (in the list's order) as fit back to the window's left edge, the rest after it, round the list.
    let mut xs: Vec<f32> = st.own.values().map(|o| o.x).collect();
    xs.sort_by(f32::total_cmp);
    let mut gaps: Vec<f32> = xs.windows(2).map(|w| w[1] - w[0]).filter(|g| *g > 1e-3).collect();
    gaps.sort_by(f32::total_cmp);
    let Some(&spacing) = gaps.get(gaps.len() / 2) else { return };
    let root = |player: &Player, id: InstanceId| {
        let mut m = Mat2d::IDENTITY;
        let mut at = Some(id);
        while let Some(i) = at.and_then(|a| player.get(a)) {
            m = i.matrix.mul(&m);
            at = i.parent;
        }
        m
    };
    let Some(top) = player.levels.values().next().and_then(|r| player.get(*r)) else { return };
    let stage = stage_transform(lib.movie(top.movie).stage, viewport, mode);
    let Some(to_menu) = stage.mul(&root(player, menu)).inverse() else { return };
    let Some(menu_from_root) = root(player, menu).inverse() else { return };
    let (window_left, _) = to_menu.apply(0.0, viewport.1 as f32 / 2.0);
    // the breadcrumb's box: its parts but its glow (`mcVapor`, wider than the box), shown ones only
    let crumb_left = st.crumb.and_then(|crumb| {
        let InstanceKind::Sprite(s) = &player.get(crumb)?.kind else { return None };
        let crumb_root = root(player, crumb);
        s.children
            .values()
            .filter_map(|&k| {
                let i = player.get(k)?;
                if i.name == "mcVapor" || !i.visible || i.cxform.mult[3] < 0.05 {
                    return None;
                }
                let b = player.local_bounds(lib, k);
                (!b.is_empty()).then(|| b.transform(&crumb_root.mul(&i.matrix)))
            })
            .map(|b| menu_from_root.apply(b.x0, b.y0).0)
            .reduce(f32::min)
    });
    let bio_left = st.bio.and_then(|bio| {
        let b = player.local_bounds(lib, bio);
        (!b.is_empty()).then(|| {
            let w = b.transform(&root(player, bio));
            menu_from_root.apply(w.x0, w.y0).0
        })
    });
    let left = cards[list[h].1].edges.map_or(0.0, |e| e.0);
    // (a little left of the breadcrumb's box: a fifth of a card's spacing)
    let first = match crumb_left.or(bio_left) {
        Some(x) => x - left - spacing * look().pin_nudge + look().pin_shift_px * to_menu.a.abs(),
        None => xs.first().copied().unwrap_or(0.0),
    };
    // The gear and perks box over the list: its left edge lined up with the highlighted card's.
    // (to the highlighted card's edge as drawn: its glowing border, in window pixels, as last drawn)
    let drawn = CARD_NOW.lock().ok().and_then(|c| *c).or_else(|| CARD_PREV.lock().ok().and_then(|c| *c));
    if let Some(bio) = st.bio
        && let Some(card) = drawn
    {
        let card_x = card.x0 - look().perks_shift_px;
        let bb = player.local_bounds(lib, bio);
        let parent = player.get(bio).and_then(|i| i.parent).map(|p| stage.mul(&root(player, p)));
        let (parent_a, parent_d) = parent.map_or((1.0, 1.0), |m| (m.a, m.d));
        if !bb.is_empty() && parent_a.abs() > 1e-6 && parent_d.abs() > 1e-6 {
            let w = bb.transform(&stage.mul(&root(player, bio)));
            let d = (card_x - w.x0) / parent_a;
            if let Some(i) = player.get_mut(bio) {
                let (_, _, own_y) = *st.bio_own.get_or_insert((bio, i.matrix.tx, i.matrix.ty));
                i.matrix.tx += d;
                i.matrix.ty = own_y + look().perks_drop_px / parent_d.abs();
            }
        }
    }
    // The other riders either side of the highlighted card, at the menu's own size and spacing: as many before it (in
    // the list's order) as reach back past the window's left edge, the rest after it, on past the right edge, round the
    // list. Every gap the same, the highlighted card's either side too (as it's drawn, grown).
    let growth = grow_now_or_prev().map_or(0.0, grown_extra);
    let all = order.len();
    let (hl_left, hl_w, hl_top, hl_bottom) =
        cards[list[h].1].edges.map_or((0.0, spacing, 0.0, 0.0), |e| (e.0, e.1 - e.0, e.2, e.3));
    // (the cards seen: inside their backings' clear margins; the gap between two of them)
    let seen_l = hl_left + look().margin * hl_w;
    let seen_r = hl_left + (1.0 - look().margin) * hl_w;
    let gap = spacing - (seen_r - seen_l);
    // (the highlighted card's edges as drawn (its grown frame, last frame), in the menu's units)
    // (and room either side of it for the scroll arrows)
    let (hx0, hx1, room) = match drawn {
        Some(r) if r.x1 > r.x0 => {
            let (a, _) = to_menu.apply(r.x0, r.y0);
            let (b, _) = to_menu.apply(r.x1, r.y0);
            let (w, _, m) = arrow_size((r.y1 - r.y0).abs());
            (a.min(b), a.max(b), (w + 2.0 * m) * to_menu.a.abs())
        }
        _ => (first + seen_l, first + seen_r + growth, 0.0),
    };
    let (hx0, hx1) = (hx0 - room, hx1 + room);
    // (a card beside the highlighted one shows only once it's clear of the arrows: none seen behind them as it slides
    // out from under the highlighted card, or in under it)
    let zone_alpha = |x: f32| {
        let dist = (hx0 - (x + seen_r)).max((x + seen_l) - hx1);
        (dist / gap.max(1e-3)).clamp(0.0, 1.0)
    };

    let pitch = spacing;
    let others = all.saturating_sub(1);
    let before = (((hx0 - gap - window_left) / pitch).ceil().max(0.0) as usize).min(others);
    let after = others - before;
    // (a card's place (its own, as `first` is the highlighted one's) by its slot)
    let place = |slot: i64| -> f32 {
        if slot >= 1 {
            hx1 + gap + (slot - 1) as f32 * pitch - seen_l
        } else if slot <= -1 {
            hx0 - gap + (slot + 1) as f32 * pitch - seen_r
        } else {
            first
        }
    };

    let ease = (dt * 14.0).min(1.0);
    let mut row: Vec<(i64, String, Option<InstanceId>, f32, f32)> = Vec::with_capacity(all);
    // (places by the whole list's order: a rider the menu has no card for this frame (the menu has fewer cards than
    // the list has riders, and hands them round as it scrolls) is drawn as its card was last seen)
    let order_at = |r: &str| order.iter().position(|o| o == r).unwrap_or(0);
    let h_at = order_at(&highlighted);
    // (a step along the list: the arrow that way glows)
    let mut step = 0i8;
    {
        static LAST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
        if let Ok(mut last) = LAST.lock() {
            if let Some(prev) = last.as_deref().filter(|p| **p != *highlighted) {
                let p = order_at(prev);
                let dir = if (p + 1) % all == h_at {
                    1
                } else if (h_at + 1) % all == p {
                    -1
                } else {
                    0
                };
                step = dir;
                if dir != 0
                    && let Ok(mut s) = LIST_SCROLL.lock()
                {
                    *s = Some((dir, std::time::Instant::now()));
                }
            }
            *last = Some(highlighted.clone());
        }
    }
    // (the whole list stepped one place: every card's place moves a place, drawn where it was and easing there
    // together)
    if step != 0 {
        let by = f32::from(step) * pitch;
        for v in st.now.values_mut() {
            *v -= by;
        }
        st.shift = (st.shift + by).clamp(-3.0 * pitch, 3.0 * pitch);
    }
    st.shift *= 1.0 - ease;
    if st.shift.abs() < pitch * 0.002 {
        st.shift = 0.0;
    }
    let slot_of = |rider: &str| {
        let r = (order_at(rider) + all - h_at) % all;
        if r > after { r as i64 - all as i64 } else { r as i64 }
    };
    // (the cards drawn close up, no gaps: a rider with neither a card of the menu's nor a card last seen (one not seen
    // yet) takes no place; the others close up after it, each side)
    let plain: std::collections::HashSet<String> =
        PLAIN_CARDS.lock().map(|c| c.iter().map(|e| e.0.clone()).collect()).unwrap_or_default();
    // (a card with no pictures of its rider (an "NA" card) is never shown but as the highlighted one: its rider shows
    // as its card was last seen with them, else takes no place)
    let pictured_card = |rider: &str| shown.get(rider).is_some_and(|&k| !cards[k].by_item);
    let drawable = |rider: &str| rider == highlighted || pictured_card(rider) || plain.contains(rider);
    // (every rider keeps its place, in the list's order: one with nothing to show yet is drawn as a blank card)
    let (right_n, left_n) = (after as i64, before as i64);
    let mut blanks: Vec<(f32, f32)> = Vec::new();
    for rider in order.iter() {
        let slot = slot_of(rider);
        let card = shown.get(rider.as_str()).copied().filter(|&k| slot == 0 || !cards[k].by_item);
        let target = place(slot);
        let was = st.slot.insert(rider.clone(), slot);
        let now = st.now.entry(rider.clone()).or_insert(target);
        // The highlighted card stands still (put in its place at once). The others slide to theirs; one going round
        // the end of the list starts a slot beyond its new place (off that end) and slides in.
        // (the card coming in from the next place either side: a plain copy of it slides on from there, under the
        // highlighted one)
        if slot == 0 && (was == Some(1) || was == Some(-1)) {
            let from = *now + st.shift;
            st.ghosts.push((rider.clone(), from, from, first, false));
        }
        match was {
            _ if slot == 0 => *now = target,
            None => *now = target,
            // (one going round the end of the list: at its new place at once, sliding on with the rest)
            Some(w) if (w - slot).abs() > 1 => *now = target,
            Some(_) => *now += (target - *now) * ease,
        }
        let x = if slot == 0 { *now } else { *now + st.shift };
        // (a card coming round either end of the list fades in as it slides on: anything past the list's last place
        // on the right, or its first on the left)
        let last = place(right_n.max(1));
        let first_left = place(-left_n.max(1));
        let alpha = if slot >= 1 {
            (1.0 - (x - last).max(0.0) / pitch.max(1e-3)).clamp(0.0, 1.0)
        } else if slot <= -1 {
            (1.0 - (first_left - x).max(0.0) / pitch.max(1e-3)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let alpha = if slot != 0 { alpha * fade_in } else { alpha };
        let alpha = if slot != 0 { alpha * zone_alpha(x) } else { alpha };
        if !drawable(rider) {
            blanks.push((x, alpha));
        }
        let alpha = if drawable(rider) { alpha } else { 0.0 };
        row.push((slot, rider.clone(), card.map(|c| cards[c].clip), x, alpha));
    }
    st.ghosts.retain_mut(|(_, x, _, to, _)| {
        *x += (*to - *x) * ease;
        (*to - *x).abs() > spacing * 0.01
    });
    if let Ok(mut g) = GHOST.lock() {
        for (rider, x, from, to, fade) in &st.ghosts {
            // (both kinds fade as they go: off the list's end, gone halfway (clear of the card sliding into the end
            // place behind it); under the highlighted card as it goes)
            let gone = (*x - *from).abs() / (*to - *from).abs().max(1e-3);
            let alpha = (1.0 - gone * if *fade { 2.0 } else { 1.0 }).clamp(0.0, 1.0) * zone_alpha(*x);
            g.push(((*rider).clone(), *x, alpha));
        }
        // (the riders the menu has no card for this frame: their cards as last seen, in their places)
        for (slot, rider, clip, x, alpha) in &row {
            if clip.is_none() && *slot != 0 && *alpha > 0.001 {
                g.push((rider.clone(), *x, *alpha));
            }
        }
    }
    // (the blank cards, and the plain cards' height for the scroll arrows: a card's top and bottom in the menu's units)
    {
        let own_y = st.own.get(&cards[list[h].1].clip).map_or(0.0, |o| o.y);
        let y0 = own_y + look().list_drop_px * to_menu.d.abs() + hl_top;
        let y1 = own_y + look().list_drop_px * to_menu.d.abs() + hl_bottom;
        if let Ok(mut b) = BLANKS.lock() {
            b.clear();
            b.extend(blanks.iter().filter(|e| e.1 > 0.001).map(|&(x, a)| [x + seen_l, y0, x + seen_r, y1, a]));
        }
        if let Some(from_menu) = to_menu.inverse() {
            let (_, mid) = from_menu.apply(first, (y0 + y1) * 0.5);
            ARROW_MID_Y.store(mid.to_bits(), std::sync::atomic::Ordering::Relaxed);
            let gap_px = gap / to_menu.a.abs().max(1e-6);
            ARROW_CARD_GAP.store(gap_px.max(0.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
        }
    }
    // The highlighted card drawn over the others (a card leaving it slides out from behind it, never seen over it):
    // it takes the topmost of the cards' depths (swapped with the card there).
    // The highlighted card fully highlighted at once (the menu tweens a newly highlighted card's name, level and XP bar
    // from the plain card's blue to green over a few frames): its inner cell put on its last highlight frame.
    {
        let c = &cards[list[h].1];
        if let Some(inner) = c.inner
            && c.lit44
            && c.frames[2] < LIT_FRAME
        {
            player.goto_frame(lib, inner, LIT_FRAME, false);
        }
    }
    let top_card = cards[list[h].1].clip;
    if let Ok(mut t) = GHOST_TOP.lock() {
        *t = Some(top_card);
    }
    if let Some(InstanceKind::Sprite(sp)) = player.get_mut(menu).map(|m| &mut m.kind) {
        let depths: Vec<(i32, InstanceId)> =
            sp.children.iter().filter(|(_, c)| clips.contains(*c)).map(|(&d, &c)| (d, c)).collect();
        if let (Some(&(top, holder)), Some(&(mine, _))) =
            (depths.iter().max_by_key(|e| e.0), depths.iter().find(|e| e.1 == top_card))
            && holder != top_card
        {
            sp.children.insert(top, top_card);
            sp.children.insert(mine, holder);
            if let Some(i) = player.get_mut(top_card) {
                i.depth = top;
            }
            if let Some(i) = player.get_mut(holder) {
                i.depth = mine;
            }
        }
    }
    let placed: Vec<(InstanceId, f32, f32)> = row.iter().filter_map(|c| c.2.map(|clip| (clip, c.3, c.4))).collect();
    let chosen: Vec<InstanceId> = placed.iter().map(|p| p.0).collect();
    let drop = look().list_drop_px * to_menu.d.abs();
    for (clip, x, alpha) in placed {
        let own = st.own.get(&clip).map(|o| (o.y, o.abcd));
        if let Some(i) = player.get_mut(clip) {
            i.matrix.tx = x;
            if let Some((y, abcd)) = own {
                i.matrix.ty = y + drop;
                [i.matrix.a, i.matrix.b, i.matrix.c, i.matrix.d] = abcd;
            }
            i.visible = true;
            i.cxform.mult[3] = alpha;
            i.transformed_by_script = true;
        }
        if let Some(cell) = st.own.get(&clip).and_then(|o| o.cell)
            && let Some(i) = player.get_mut(cell.0)
        {
            i.cxform.mult[3] = 1.0;
        }
    }
    for card in &cards {
        if !chosen.contains(&card.clip)
            && let Some(i) = player.get_mut(card.clip)
        {
            i.visible = false;
        }
    }
}

/// Each rider's portrait as last drawn in the rider list (its draws, and where): as the menu moves a rider to another of
/// its cards it loads the rider's pictures into that card, which shows nothing until they're in (a blink); meanwhile
/// the card shows them as they were.
/// (each with the alpha it was drawn at: the card's fading as it was)
#[allow(clippy::type_complexity)]
static PORTRAITS: std::sync::Mutex<Vec<(String, Mat2d, Vec<Command>, f32)>> = std::sync::Mutex::new(Vec::new());

/// `alpha`: how faded the card has the portrait now (the list fading in, say): a portrait drawn as last shown is drawn
/// as faded, and a faded one counts as shown (not as still loading).
fn keep_portrait(
    lib: &Library,
    player: &Player,
    id: InstanceId,
    xf: &Mat2d,
    alpha: f32,
    start: usize,
    out: &mut Vec<Command>,
) {
    let Some(rider) = card_portrait_name(lib, player, id) else { return };
    if alpha <= 0.001 {
        return;
    }
    let shown = out[start..].iter().any(
        |c| matches!(c, Command::Draw(d) if matches!(d.paint, Paint::Bitmap { .. }) && d.cxform.mult[3] > 0.5 * alpha),
    );
    let Ok(mut cache) = PORTRAITS.lock() else { return };
    if shown {
        let draws = out[start..].to_vec();
        match cache.iter_mut().find(|e| e.0 == rider) {
            Some(e) => {
                e.1 = *xf;
                e.2 = draws;
                e.3 = alpha;
            }
            None => cache.push((rider, *xf, draws, alpha)),
        }
    } else if let Some((_, was, draws, was_alpha)) = cache.iter().find(|e| e.0 == rider)
        && let Some(back) = was.inverse()
    {
        let to = xf.mul(&back);
        let fade = (alpha / was_alpha.max(1e-3)).clamp(0.0, 1.0);
        out.truncate(start);
        for c in draws {
            let mut c = c.clone();
            if let Command::Draw(d) = &mut c {
                d.transform = to.mul(&d.transform);
                d.cxform.mult[3] *= fade;
            }
            out.push(c);
        }
    }
}

/// The rider a card's portrait shows: its pictures' name (`mac` of `mac_top5.dds`).
fn card_portrait_name(lib: &Library, player: &Player, id: InstanceId) -> Option<String> {
    let mut stack = vec![(id, 0usize)];
    while let Some((at, depth)) = stack.pop() {
        let Some(i) = player.get(at) else { continue };
        let path = lib.movie(i.movie).path.replace('\\', "/").to_ascii_lowercase();
        let file = path.rsplit('/').next().unwrap_or("");
        if file.ends_with(".dds")
            && (file.contains("_top") || file.contains("_bottom"))
            && let Some((name, _)) = file.split_once('_')
        {
            return Some(name.to_string());
        }
        // (a rider not owned yet: the locked picture, `locked/mac.dds`)
        if path.contains("riderportraitslarge/locked/")
            && let Some(name) = file.strip_suffix(".dds").filter(|n| !n.is_empty())
        {
            return Some(name.to_string());
        }
        if depth < 4
            && let InstanceKind::Sprite(s) = &i.kind
        {
            stack.extend(s.children.values().map(|&c| (c, depth + 1)));
        }
    }
    None
}

// The suit window's View More button (the Custom Event Menus mod): the gear list's grid is five wide (the View More
// entry in its fifth column, beside the first four items, eight items in all); the View More cell is drawn as a narrow
// box in the owned panel's space right of the fourth column, as tall as the rows in use, with a plus in it, and the
// grid's highlight drawn there with it while it's on it. The menus keep their own places for these clips: each frame
// they're put back before the menus run (`view_more_restore`) and moved again after (`relayout_view_more`).

/// The gear list's columns (the disc's are 4; `Equipment.EQUIPMENT_GRID_COLS`), and its columns and rows with all
/// its items shown (View More chosen).
pub const GEAR_GRID_COLUMNS: f64 = 5.0;
const GEAR_GRID_ROWS: f64 = 2.0;
const EXPANDED_COLUMNS: f64 = 6.0;
const EXPANDED_ROWS: f64 = 4.0;
/// How long the suit window takes to grow to its items all shown, or back (seconds).
const EXPAND_SECS: f32 = 0.3;

static GEAR_EXPANDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static GEAR_ITEMS_SHOWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The gear grid's first item shown (scrolled, its items all shown): its cells' items are this far on.
static GEAR_FIRST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The suit window's items all shown, six wide (View More chosen), or eight with View More beside them.
pub fn set_gear_expanded(on: bool) {
    GEAR_EXPANDED.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// What the suit window's prompts and cells were found as (for the log, as it changes).
static GEAR_DEBUG: std::sync::Mutex<(String, String, bool)> =
    std::sync::Mutex::new((String::new(), String::new(), false));

fn gear_debug(prompts: Option<String>, cells: Option<String>) {
    let Ok(mut d) = GEAR_DEBUG.lock() else { return };
    if let Some(p) = prompts
        && d.0 != p
    {
        d.0 = p;
        d.2 = true;
    }
    if let Some(c) = cells
        && d.1 != c
    {
        d.1 = c;
        d.2 = true;
    }
}

/// The suit window's prompts and cells as found, when that changes (for the log).
pub fn take_gear_debug_note() -> Option<String> {
    let repairs = GEAR_REPAIRS.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default();
    let mut d = GEAR_DEBUG.lock().ok()?;
    let note = std::mem::take(&mut d.2).then(|| format!("suit window prompts: {}; cells: {}", d.0, d.1));
    match (repairs.is_empty(), note) {
        (true, n) => n,
        (false, Some(n)) => Some(format!("suit window cells repaired: {}; {n}", repairs.join("; "))),
        (false, None) => Some(format!("suit window cells repaired: {}", repairs.join("; "))),
    }
}

/// The suit window's extra prompts beside its "(A) Equip" (the Custom Event Menus mod, its items all shown): X's label
/// (Sell, or Confirm Sell) and Y's (Favorite, or Unfavorite), each None when it doesn't apply to the hovered item.
static GEAR_PROMPTS: std::sync::Mutex<[Option<String>; 3]> = std::sync::Mutex::new([None, None, None]);

/// The prompts after "(A) Equip" / "(A) Purchase": X's, Y's and (the shop's own boards) RB's.
pub fn set_gear_prompts(sell: Option<String>, favourite: Option<String>, delete: Option<String>) {
    if let Ok(mut p) = GEAR_PROMPTS.lock() {
        *p = [sell, favourite, delete];
    }
}

/// What A's prompt ("Equip" / "Purchase") says instead, if anything ("Import").
static GEAR_ADVANCE: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

pub fn set_gear_advance(label: Option<&'static str>) {
    if let Ok(mut a) = GEAR_ADVANCE.lock() {
        *a = label;
    }
}

/// A's prompt with its words swapped ([`set_gear_advance`]), or its own put back, its green box sized to them as the
/// screen sizes it (`Equipment.SetCalloutToState`: each part's middle and end `margin` wider than the title).
fn gear_advance_title(cx: &mut crate::avm1::Ctx, prompt: &crate::avm1::value::Value, margin: f64) {
    use crate::avm1::value::Value;
    /// The words as the screen had them, while they're swapped, and the ones shown instead.
    static OWN: std::sync::Mutex<Option<(String, &'static str)>> = std::sync::Mutex::new(None);
    let get = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str| cx.get_member(o, k).ok().filter(|v| !v.is_nullish());
    let Some(title) = get(cx, prompt, "mcActionTitle").and_then(|t| get(cx, &t, "txtActionTitle")) else { return };
    let now = get(cx, &title, "text").and_then(|v| cx.to_string(&v).ok()).map(|s| s.to_string()).unwrap_or_default();
    let want = GEAR_ADVANCE.lock().ok().and_then(|a| *a);
    let Ok(mut own) = OWN.lock() else { return };
    let text = match (want, own.clone()) {
        (Some(w), _) if now == w => return,
        (Some(w), _) => {
            *own = Some((now, w));
            w.to_string()
        }
        (None, Some((was, shown))) => {
            *own = None;
            // (the screen's written its own since)
            if now != shown {
                return;
            }
            was
        }
        (None, None) => return,
    };
    let _ = cx.set_member(&title, "text", Value::str(&text));
    let width = get(cx, &title, "textWidth").map_or(0.0, |v| cx.to_number(&v));
    let Some(backer) = get(cx, prompt, "mcBacker_green") else { return };
    for part in ["mcStroke", "mcStroke2", "mcFill", "mcFill2"] {
        let Some(part) = get(cx, &backer, part) else { continue };
        for (piece, k) in [("mcCore", "_width"), ("mcEnd", "_x")] {
            if let Some(piece) = get(cx, &part, piece) {
                let _ = cx.set_member(&piece, k, Value::Number(width + margin));
            }
        }
    }
}

/// The suit and shop windows' bottom prompts as last laid out (the Custom Event Menus mod): each one's clip and its
/// button (0 A (Equip / Purchase), 1 X, 2 Y, 3 RB), for the mouse: a click on one where it's drawn is its button.
static GEAR_PROMPT_CLIPS: std::sync::Mutex<Vec<(InstanceId, u8)>> = std::sync::Mutex::new(Vec::new());

/// The bottom prompts' clips and buttons (see [`GEAR_PROMPT_CLIPS`]).
pub fn gear_prompt_clips() -> Vec<(InstanceId, u8)> {
    GEAR_PROMPT_CLIPS.lock().map(|c| c.clone()).unwrap_or_default()
}

fn gear_prompt_clip(id: Option<InstanceId>, button: u8) {
    if let (Some(id), Ok(mut c)) = (id, GEAR_PROMPT_CLIPS.lock()) {
        c.push((id, button));
    }
}

/// The prompts beside "(A) Equip" in the suit window's item information (`mcGearItemInfo.mcPrompt`): copies of it
/// (`duplicateMovieClip`), put in its Equip look (as `Equipment.SetCalloutToState` does: its green box played in, its
/// title set) with their own title and button (X, Y), each just right of the one before. Their buttons are the menus'
/// own button callouts, so a click on one is its button, as on "(A) Equip".
fn gear_prompts(cx: &mut crate::avm1::Ctx, grid: &crate::avm1::value::Value) {
    use crate::avm1::value::Value;
    const NAMES: [&str; 3] = ["__paSellPrompt", "__paFavouritePrompt", "__paDeletePrompt"];
    const ICONS: [&str; 3] = ["CALLOUT_FACE_BUTTON_TERTIARY", "CALLOUT_FACE_BUTTON_QUATERNARY", "CALLOUT_R"];
    /// The space between two prompts (the prompts' own units), and after a boxless one's words.
    const GAP: f64 = 6.0;
    const WORDS_GAP: f64 = 10.0;
    /// The item information's box's right edge, in the prompts' holder's units (as drawn: its box ends about there),
    /// and the room kept between the last prompt and it.
    const INFO_EDGE: f64 = 615.0;
    const EDGE_ROOM: f64 = 18.0;
    /// Purchase's room after the credits' amount (as found: its last digit's end), and half a prompt's height (its
    /// middle kept as it's made smaller).
    const PRICE_ROOM: f64 = 10.0;
    const PROMPT_HALF_H: f64 = 17.0;
    if let Ok(mut c) = GEAR_PROMPT_CLIPS.lock() {
        c.clear();
    }
    let want = GEAR_PROMPTS.lock().map(|p| p.clone()).unwrap_or_default();
    let member = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str| cx.get_member(o, k).ok().filter(|v| !v.is_nullish());
    let path = |cx: &mut crate::avm1::Ctx, o: &Value, ks: &[&str]| {
        ks.iter().try_fold(o.clone(), |o, k| cx.get_member(&o, k).ok().filter(|v| !v.is_nullish()))
    };
    let number = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str| {
        let v = cx.get_member(o, k).map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
        v.is_finite().then_some(v)
    };
    let call = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str, args: &[Value]| -> Value {
        match cx.get_method(o, k) {
            Ok((f, _)) if cx.is_function(&f) => cx.call_top(&f, o.clone(), args),
            _ => Value::Undefined,
        }
    };
    let note = |s: String| gear_debug(Some(s), None);
    let Some(info) = path(cx, grid, &["_parent", "_parent", "mcInfoPanel", "mcGearItemInfo"]) else {
        note(format!("want {want:?}, no item information"));
        return;
    };
    // (the prompts' holder (`mcPrompt`) and its Equip prompt (`mcPrompt0`, `Equipment.PROMPT_NORMAL_INDEX`; the
    // disc's Sell prompt is `mcPrompt1`, used only on the full list's screen))
    let Some(holder) = member(cx, &info, "mcPrompt") else {
        note(format!("want {want:?}, no mcPrompt"));
        return;
    };
    let Some(prompt) = member(cx, &holder, "mcPrompt0") else {
        note(format!("want {want:?}, no mcPrompt0"));
        return;
    };
    let mut price_x: Option<f64> = None;
    // (Purchase's place as the screen put it (not as moved here): where it goes back to if the credits' amount isn't
    // found, never moved left over it then)
    static PURCHASE_AT: std::sync::Mutex<Option<(f64, f64)>> = std::sync::Mutex::new(None);
    let now_x = number(cx, &prompt, "_x").unwrap_or(0.0);
    let own_x = match PURCHASE_AT.lock().ok().and_then(|p| *p) {
        Some((set, own)) if (set - now_x).abs() < 0.5 => own,
        _ => now_x,
    };
    // (the shop's window: Purchase moved in, a little right of the credits' amount left of it (its text's end, as many
    // digits as it has), not where the screen has it)
    if shop_window().is_some()
        && let (Some(info_id), Some(holder_id)) = (cx.display_of(&info), cx.display_of(&holder))
        && let Some(title_id) = path(cx, &prompt, &["mcActionTitle", "txtActionTitle"]).and_then(|t| cx.display_of(&t))
    {
        // (looked for a few times a second, not every frame: it walks the whole menu)
        type Found = (std::time::Instant, InstanceId, (Option<f32>, String));
        static FOUND: std::sync::Mutex<Option<Found>> = std::sync::Mutex::new(None);
        let kept = FOUND.lock().ok().and_then(|f| {
            f.as_ref().filter(|f| f.1 == title_id && f.0.elapsed().as_secs_f32() < 0.25).map(|f| f.2.clone())
        });
        let found = kept.unwrap_or_else(|| {
            let found = price_end(cx.player, info_id, holder_id, title_id);
            if let Ok(mut f) = FOUND.lock() {
                *f = Some((std::time::Instant::now(), title_id, found.clone()));
            }
            found
        });
        PRICE_NOTE.with(|n| *n.borrow_mut() = found.1.clone());
        price_x = found.0.map(f64::from);
        if found.0.is_none() && (now_x - own_x).abs() > 0.5 {
            let _ = cx.set_member(&prompt, "_x", Value::Number(own_x));
        }
        if let Some(end) = found.0 {
            /// The room between the amount's end and Purchase (pixels, the prompts' holder's).
            const PRICE_GAP: f64 = 12.0;
            let want_x = f64::from(end) + PRICE_GAP;
            if number(cx, &prompt, "_x").is_none_or(|x| (x - want_x).abs() > 0.5) {
                let _ = cx.set_member(&prompt, "_x", Value::Number(want_x));
            }
        }
    }
    let info = holder;
    let callout = crate::game::port::view::global_path(cx, "components.ButtonCallout");
    let (Some(px), Some(py)) = (number(cx, &prompt, "_x"), number(cx, &prompt, "_y")) else { return };
    // (each one's title, as the prompt lays it out: its left edge and its text's width, in the prompt's units)
    let title = |cx: &mut crate::avm1::Ctx, p: &Value| -> Option<(Value, f64, f64)> {
        let t = path(cx, p, &["mcActionTitle", "txtActionTitle"])?;
        let holder = member(cx, p, "mcActionTitle")?;
        let left = number(cx, &holder, "_x").unwrap_or(0.0) + number(cx, &t, "_x").unwrap_or(0.0);
        let w = number(cx, &t, "textWidth").unwrap_or(0.0);
        Some((t, left, w))
    };
    /// How much wider each part of a prompt's box is than its title (`Equipment.CALLOUT_BUTTON_MARGIN`).
    const MARGIN: f64 = 22.0;
    let sx = number(cx, &prompt, "_xscale").unwrap_or(100.0) / 100.0;
    gear_advance_title(cx, &prompt, MARGIN);
    let Some((_, left, equip_w)) = title(cx, &prompt) else {
        let has = |cx: &mut crate::avm1::Ctx, k: &str| member(cx, &prompt, k).is_some();
        let (a, b, c) = (has(cx, "mcActionTitle"), has(cx, "mcBacker_green"), has(cx, "mcCallout"));
        let f = number(cx, &prompt, "_currentframe");
        note(format!("want {want:?}, no title (mcActionTitle {a}, mcBacker_green {b}, mcCallout {c}, frame {f:?})"));
        return;
    };
    let backer = member(cx, &prompt, "mcBacker_green");
    let backer_frame = backer.as_ref().and_then(|b| number(cx, b, "_currentframe"));
    let frame = number(cx, &prompt, "_currentframe");
    // (a box's right edge, in its prompt's units: its green box's end piece past the title, as
    // `Equipment.SetCalloutToState` sizes it (each part's middle `CALLOUT_BUTTON_MARGIN` wider than the title))
    let right_edge = |cx: &mut crate::avm1::Ctx, p: &Value, w: f64| -> f64 {
        let b = member(cx, p, "mcBacker_green");
        let bx = b.as_ref().and_then(|b| number(cx, b, "_x")).unwrap_or(0.0);
        let end = b.as_ref().and_then(|b| path(cx, b, &["mcFill", "mcEnd"]));
        let ex = end.as_ref().and_then(|e| number(cx, e, "_x")).unwrap_or(w + MARGIN);
        let ew = end.as_ref().and_then(|e| number(cx, e, "_width")).unwrap_or(0.0);
        bx + ex.max(w + MARGIN) + ew
    };
    let equip_shown = cx.get_member(&prompt, "_visible").map(|v| cx.to_bool(&v)).unwrap_or(true);
    if equip_shown {
        gear_prompt_clip(cx.display_of(&prompt), 0);
    }
    let mut x = if equip_shown { px + right_edge(cx, &prompt, equip_w) * sx + GAP } else { px };
    let mut placed: Vec<(Value, f64)> = Vec::new();
    // (the room kept past the last prompt for its longer words ("Confirm Delete" for "Delete"): the prompts the same
    // size either way)
    let mut as_longer = 0.0;
    let _ = left;
    for (i, name) in NAMES.iter().enumerate() {
        let existing = member(cx, &info, name);
        let Some(label) = want[i].clone() else {
            if let Some(p) = existing {
                let _ = cx.set_member(&p, "_visible", Value::Bool(false));
            }
            continue;
        };
        let p = match existing {
            Some(p) => p,
            None => {
                let d = call(cx, &prompt, "getDepth", &[]);
                let d = cx.to_number(&d);
                let d = if d.is_finite() { d } else { 0.0 } + 200.0 + i as f64;
                call(cx, &prompt, "duplicateMovieClip", &[Value::str(name), Value::Number(d)]);
                let Some(p) = member(cx, &info, name) else { continue };
                p
            }
        };
        // (Equip's look: the prompt's own frame, and its green box's (a copy starts at its first: another look))
        if let Some(f) = frame
            && number(cx, &p, "_currentframe") != Some(f)
        {
            call(cx, &p, "gotoAndStop", &[Value::Number(f)]);
        }
        let copy_backer = member(cx, &p, "mcBacker_green");
        if let (Some(b), Some(f)) = (&copy_backer, backer_frame)
            && number(cx, b, "_currentframe") != Some(f)
        {
            call(cx, b, "gotoAndStop", &[Value::Number(f)]);
        }
        // (its title, and its button)
        let mut w = equip_w;
        if let Some((t, _, _)) = title(cx, &p) {
            let now = cx.get_member(&t, "text").ok().and_then(|v| cx.to_string(&v).ok()).map(|s| s.to_string());
            if now.as_deref() != Some(label.as_str()) {
                let _ = cx.set_member(&t, "text", Value::str(&label));
            }
            w = number(cx, &t, "textWidth").unwrap_or(equip_w);
        }
        if let (Some(c), Some(icon)) = (member(cx, &p, "mcCallout"), number(cx, &callout, ICONS[i]))
            && number(cx, &c, "mIconId") != Some(icon)
        {
            call(cx, &c, "SetButtonIcon", &[Value::Number(icon)]);
        }
        // (its box sized to its title as the screen sizes Equip's: each part's middle and end piece moved out)
        if let Some(b) = &copy_backer {
            if number(cx, b, "_xscale").is_some_and(|s| (s - 100.0).abs() > 0.01) {
                let _ = cx.set_member(b, "_xscale", Value::Number(100.0));
            }
            for part in ["mcStroke", "mcStroke2", "mcFill", "mcFill2"] {
                let Some(part) = member(cx, b, part) else { continue };
                if let Some(core) = member(cx, &part, "mcCore")
                    && number(cx, &core, "_width").is_none_or(|v| (v - (w + MARGIN)).abs() > 0.25)
                {
                    let _ = cx.set_member(&core, "_width", Value::Number(w + MARGIN));
                }
                if let Some(end) = member(cx, &part, "mcEnd")
                    && number(cx, &end, "_x").is_none_or(|v| (v - (w + MARGIN)).abs() > 0.25)
                {
                    let _ = cx.set_member(&end, "_x", Value::Number(w + MARGIN));
                }
            }
            // (no box or highlight: just the button and its title)
            if let Some(id) = cx.display_of(b)
                && let Some(inst) = cx.player.get_mut(id)
            {
                inst.visible = false;
            }
        }
        if let Some(blue) = member(cx, &p, "mcBacker_blue")
            && let Some(id) = cx.display_of(&blue)
            && let Some(inst) = cx.player.get_mut(id)
        {
            inst.visible = false;
        }
        for (k, v) in [("_x", Value::Number(x)), ("_y", Value::Number(py)), ("_visible", Value::Bool(true))] {
            let _ = cx.set_member(&p, k, v);
        }
        gear_prompt_clip(cx.display_of(&p), i as u8 + 1);
        // (the next just past this one's title: it has no box, so none of a box's room past its words (they ran off the
        // window's right edge so))
        let end = title(cx, &p).map_or_else(|| right_edge(cx, &p, w), |(_, l, tw)| l + tw + WORDS_GAP);
        placed.push((p.clone(), x));
        x += end * sx + GAP;
        // (Y's "Favorite" laid out as long as "Unfavorite": the prompts the same size and in the same places either
        // way (its words' width with "Un" before them: as much again as a quarter of "Favorite"))
        if i == 1 && label == "Favorite" {
            x += w * 0.25 * sx;
        }
        // (RB's "Delete" as long as "Confirm Delete", after it: "Confirm " about as wide again and a quarter)
        if i == 2 && label == "Delete" {
            as_longer = w * 1.25 * sx;
        }
    }
    let x = x + as_longer;
    // (the shop's window: past the item information's right edge (in the prompts' holder's units: its box ends
    // there), Purchase and the X and Y prompts all moved left (as they are, their size kept), as far as the credits'
    // amount allows)
    let end = x - GAP - WORDS_GAP * sx;
    let mut shift = 0.0;
    if shop_window().is_some() && end > INFO_EDGE - EDGE_ROOM {
        let over = end - (INFO_EDGE - EDGE_ROOM);
        let lowest = price_x.map_or(own_x, |p| p + PRICE_ROOM);
        shift = over.min((px - lowest).max(0.0));
    }
    if shift > 0.0 {
        let _ = cx.set_member(&prompt, "_x", Value::Number(px - shift));
    }
    if let Ok(mut at) = PURCHASE_AT.lock() {
        *at = Some((number(cx, &prompt, "_x").unwrap_or(px), own_x));
    }
    // (still past it: the X and Y prompts a little smaller (not much: they're to be read), their middles at the same
    // height)
    let start = placed.first().map_or(x, |p| p.1) - shift;
    let last = end - shift;
    let fit = if shop_window().is_some() && last > INFO_EDGE - EDGE_ROOM && last > start + 1.0 {
        // (three of them (the shop's own boards' Delete too): as small as they must be to fit)
        let least = if want[2].is_some() { 0.6 } else { 0.85 };
        ((INFO_EDGE - EDGE_ROOM - start) / (last - start)).clamp(least, 1.0)
    } else {
        1.0
    };
    let scale =
        (number(cx, &prompt, "_xscale").unwrap_or(100.0) * fit, number(cx, &prompt, "_yscale").unwrap_or(100.0) * fit);
    for (p, at) in &placed {
        let want = start + (at - shift - start) * fit;
        let want_y = py + PROMPT_HALF_H * (1.0 - fit);
        if number(cx, p, "_y").is_none_or(|v| (v - want_y).abs() > 0.25) {
            let _ = cx.set_member(p, "_y", Value::Number(want_y));
        }
        if number(cx, p, "_x").is_none_or(|v| (v - want).abs() > 0.25) {
            let _ = cx.set_member(p, "_x", Value::Number(want));
        }
        if number(cx, p, "_xscale").is_none_or(|v| (v - scale.0).abs() > 0.01) {
            let _ = cx.set_member(p, "_xscale", Value::Number(scale.0));
        }
        if number(cx, p, "_yscale").is_none_or(|v| (v - scale.1).abs() > 0.01) {
            let _ = cx.set_member(p, "_yscale", Value::Number(scale.1));
        }
    }
    let fit_note =
        format!("moved left {shift:.0}, fit {fit:.2} (end {end:.0}, edge {INFO_EDGE}, its own place {own_x:.0})");
    let shown: Vec<String> = NAMES
        .iter()
        .map(|n| {
            let p = member(cx, &info, n);
            let t = p.as_ref().and_then(|p| path(cx, p, &["mcActionTitle", "txtActionTitle"]));
            let text = t
                .and_then(|t| cx.get_member(&t, "text").ok())
                .and_then(|v| cx.to_string(&v).ok())
                .map(|s| s.to_string());
            let at = p.as_ref().map(|p| (number(cx, p, "_x"), number(cx, p, "_currentframe")));
            format!("{n}: {text:?} at {at:?}")
        })
        .collect();
    let price = PRICE_NOTE.with(|n| n.borrow().clone());
    note(format!(
        "want {want:?}, Equip at {px}/{py} title {left}+{equip_w}; {}; price: {price}; {fit_note}",
        shown.join(", ")
    ));
}

thread_local! {
    /// What the price's search found (for the prompts' log line).
    static PRICE_NOTE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The credits' amount left of Purchase: the right end of its text (in the prompts' holder's pixels). Of the text
/// fields that read as a number (digits and commas) near the item information (under its parent's parent), not the
/// prompts', on Purchase's line and left of its title: the nearest. With what was looked at, for the log.
fn price_end(player: &Player, info: InstanceId, holder: InstanceId, title: InstanceId) -> (Option<f32>, String) {
    let line = |id: InstanceId| -> Option<(f32, f32, f32)> {
        let InstanceKind::EditText(t) = &player.get(id)?.kind else { return None };
        let m = player.world_matrix(id);
        let left = t.layout.glyphs.iter().map(|g| g.x).fold(f32::MAX, f32::min);
        let right = t.layout.glyphs.iter().map(|g| g.x + g.advance).fold(f32::MIN, f32::max);
        let base = t.layout.glyphs.first()?.y;
        let (l, y) = m.apply(left, base);
        let (r, _) = m.apply(right, base);
        Some((l, r, y))
    };
    let Some((title_left, _, title_y)) = line(title) else { return (None, "no title line".into()) };
    // (its line: 30 pixels either way, in the drawing's units as the title's drawn (they may be scaled))
    let reach = 600.0 * player.world_matrix(title).y_scale().abs().max(0.001);
    let mut root = info;
    for _ in 0..12 {
        match player.get(root).and_then(|i| i.parent) {
            Some(p) => root = p,
            None => break,
        }
    }
    let mut seen = Vec::new();
    let mut best: Option<(f32, f32, f32)> = None;
    let mut todo = vec![(root, 0)];
    while let Some((at, depth)) = todo.pop() {
        if at == holder {
            continue;
        }
        let Some(i) = player.get(at) else { continue };
        match &i.kind {
            InstanceKind::Sprite(s) if depth < 9 && i.visible => {
                todo.extend(s.children.values().map(|&k| (k, depth + 1)))
            }
            InstanceKind::EditText(t) if i.visible && !t.layout.glyphs.is_empty() => {
                let mut plain = String::new();
                let mut tag = false;
                for c in t.source.chars() {
                    match c {
                        '<' => tag = true,
                        '>' => tag = false,
                        _ if !tag => plain.push(c),
                        _ => {}
                    }
                }
                let Some((left, right, y)) = line(at) else { continue };
                let digits = plain.chars().filter(char::is_ascii_digit).count();
                let letters = plain.chars().filter(|c| c.is_alphabetic()).count();
                if digits < 3 || letters > 3 {
                    continue;
                }
                // (an amount: one number, its digits grouped with commas (or points), no spaces in it; not a pair of
                // numbers (the tutorial's hidden mouse position, "288.5, 356.5", on Purchase's line once the shop's
                // information sat lower after a purchase: Purchase was moved over the rider then))
                let amount = plain.trim();
                if amount.chars().any(char::is_whitespace) {
                    continue;
                }
                // (a number (a few digits, hardly a letter), starting left of Purchase's title: logged; the one
                // nearest its line taken (Purchase may be over its end, moved there before))
                seen.push(format!(
                    "{} {:?} right {:.0} y {:.0}",
                    player.path(at),
                    plain.trim(),
                    right / 20.0,
                    y / 20.0
                ));
                let off = (y - title_y).abs();
                if left < title_left && off < reach * 4.0 && best.is_none_or(|b| off < b.2) {
                    best = Some((right, y, off));
                }
            }
            _ => {}
        }
    }
    let note = format!("title at {:.0}/{:.0}; numbers: {}", title_left / 20.0, title_y / 20.0, seen.join(", "));
    let Some((right, y, _)) = best else { return (None, note) };
    let Some(inv) = player.world_matrix(holder).inverse() else { return (None, note) };
    (Some(inv.apply(right, y).0 / 20.0), note)
}

/// The gear list's items as published: each one's own key (its draws kept under it, wherever it is in the list).
/// The list's item drawn shaded (the suit or board worn, first in its window), if one is.
static LIST_SHADED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
/// How dark the worn suit's or board's cell is drawn (its colours times this).
const LIST_SHADE: f32 = 0.4;

pub fn set_gear_list_shaded(item: Option<usize>) {
    LIST_SHADED.store(item.unwrap_or(usize::MAX), std::sync::atomic::Ordering::Relaxed);
}

pub fn set_gear_list_items(ids: Vec<(u64, String)>) {
    if let Ok(mut l) = LIST_IDS.lock() {
        *l = ids;
    }
}

/// How many items the gear list has (View More not counted), and whether that's all of them shown.
pub fn set_gear_items(n: usize, expanded: bool) {
    GEAR_ITEMS_SHOWN.store(n, std::sync::atomic::Ordering::Relaxed);
    GEAR_LONG.store(expanded, std::sync::atomic::Ordering::Relaxed);
    if expanded {
        GEAR_ITEMS_EXPANDED.store(n, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The gear list as published: all its items (six wide), or eight and View More. All of them while the window grows
/// (View More chosen) and as it shrinks back (back from there: the eight then).
static GEAR_LONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The suit window shrunk back to eight items (or never grown).
static GEAR_SHRUNK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The Custom Event Menus mod: the options all back (the shop button drawn, as solid as it gets) and no window opening
/// or shutting: the shop can open (opened as the menus still bring the options back, their screen is left half way).
/// The suit window (the shop's, open) shown by the menus, as the options were last laid out.
static SHOP_WINDOW_DRAWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn shop_window_drawn() -> bool {
    SHOP_WINDOW_DRAWN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn shop_settled() -> bool {
    shop_button().is_some_and(|b| b.alpha >= 0.98) && window_still()
}

/// No window opening or shutting (its box not drawn growing or shrinking this frame).
pub fn window_still() -> bool {
    WINDOW_GROW.lock().ok().is_some_and(|g| g.shown.is_none())
}

/// Whether the suit window has shrunk back from its items all shown (for the list to go back to eight then).
pub fn gear_shrunk() -> bool {
    GEAR_SHRUNK.load(std::sync::atomic::Ordering::Relaxed)
}

/// How many items the gear list had last with all of them shown (its rows kept as the window shrinks back).
static GEAR_ITEMS_EXPANDED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn gear_first() -> usize {
    GEAR_FIRST.load(std::sync::atomic::Ordering::Relaxed)
}

/// The gear list's grid made five wide (before its menu is set up, once the equipment screen's class is there), and
/// once it's up, six wide and four high while its items are all shown (and back).
pub fn wide_gear_grid(cx: &mut crate::avm1::Ctx) {
    // (the Enhanced Menus mod off: nothing done)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    use crate::avm1::value::Value;
    let expanded = GEAR_EXPANDED.load(std::sync::atomic::Ordering::Relaxed);
    // (six wide while the list has all its items: as the window shrinks back too)
    let long = GEAR_LONG.load(std::sync::atomic::Ordering::Relaxed);
    let (cols, rows) = if long { (EXPANDED_COLUMNS, EXPANDED_ROWS) } else { (GEAR_GRID_COLUMNS, GEAR_GRID_ROWS) };
    let class = crate::game::port::view::global_path(cx, "Equipment");
    if !matches!(class, Value::Object(_)) {
        return;
    }
    let now = cx.get_member(&class, "EQUIPMENT_GRID_COLS").map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
    if now.is_finite() && now != cols {
        let _ = cx.set_member(&class, "EQUIPMENT_GRID_COLS", Value::Number(cols));
    }
    let grid = VIEW_MORE.lock().ok().and_then(|s| s.as_ref().and_then(|s| s.grid));
    let Some(grid) = grid.filter(|&g| cx.player.get(g).is_some_and(|i| i.name == "mcGearMenu")) else { return };
    let obj = Value::Object(cx.object_for(grid));
    let number = |cx: &mut crate::avm1::Ctx, name: &str| {
        let v = cx.get_member(&obj, name).map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
        v.is_finite().then_some(v)
    };
    let call = |cx: &mut crate::avm1::Ctx, name: &str, args: &[Value]| -> Value {
        match cx.get_method(&obj, name) {
            Ok((f, _)) if cx.is_function(&f) => cx.call_top(&f, obj.clone(), args),
            _ => Value::Undefined,
        }
    };
    let active = cx.get_member(&obj, "mIsActive").map(|v| cx.to_bool(&v)).unwrap_or(false);
    // (eight shown: the list from its start. The menu keeps its scroll (`mFirstVisibleItemIndex`) when its list is
    // published again or made shorter, so a list scrolled while all its items were shown (the geotags, many rows of
    // them) left the next list shown (eight, or another kind's) starting past its first items, or past its end)
    if !expanded && number(cx, "mFirstVisibleItemIndex").is_some_and(|f| f > 0.0) {
        let _ = cx.set_member(&obj, "mFirstVisibleItemIndex", Value::Number(0.0));
        if active {
            call(cx, "RefreshMenuItems", &[Value::Number(0.0)]);
        }
    }
    // (back from all the items shown, the window shrinking to eight: no highlight on the item last on (the menu
    // puts it back, on View More, once the eight are there))
    if long
        && !expanded
        && let Ok(h) = cx.get_member(&obj, "mcHighlight")
        && let Some(id) = cx.display_of(&h)
        && let Some(i) = cx.player.get_mut(id)
    {
        i.visible = false;
    }
    inventory_title(cx, &obj);
    inventory_count(cx, &obj);
    // (the shop window: its list moved right, room for its kinds' buttons left of it; back where it was after)
    {
        static BASE: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);
        let x = number(cx, "_x");
        if let (Ok(mut base), Some(x)) = (BASE.lock(), x) {
            if shop_window().is_some() {
                let b = *base.get_or_insert(x);
                let shift = f64::from_bits(SHOP_SHIFT.load(std::sync::atomic::Ordering::Relaxed));
                if (x - (b + shift)).abs() > 0.01 {
                    let _ = cx.set_member(&obj, "_x", Value::Number(b + shift));
                }
            } else if let Some(b) = base.take() {
                let _ = cx.set_member(&obj, "_x", Value::Number(b));
            }
        }
    }
    // (up from the list's top row to its bottom, or down from its bottom to its top: the item asked for highlighted)
    if let Some(to) = GEAR_GOTO.lock().ok().and_then(|mut g| g.take())
        && active
    {
        call(cx, "SetSelectedIndex", &[Value::Number(to as f64), Value::Bool(false)]);
    }
    // (an item to stay highlighted a moment (a board just added to the shop's list: the list filled again meanwhile
    // would put its highlight back on its first item), whether the list has the input or its drop-down does)
    let held = GEAR_HOLD.lock().ok().and_then(|mut g| {
        if g.is_some_and(|h| h.1.elapsed().as_secs_f32() > GEAR_HOLD_SECS) {
            *g = None;
        }
        g.map(|h| h.0)
    });
    if let Some(to) = held {
        let at = call(cx, "GetSelectedIndex", &[]);
        if cx.to_number(&at) != to as f64 {
            call(cx, "SetSelectedIndex", &[Value::Number(to as f64), Value::Bool(false)]);
        }
    }
    repair_cells(cx, &obj);
    // (the list just back to eight from all the items: for a moment after)
    static SWAPPED: std::sync::Mutex<(bool, Option<std::time::Instant>)> = std::sync::Mutex::new((false, None));
    let instant = SWAPPED.lock().is_ok_and(|mut w| {
        if w.0 && !long {
            w.1 = Some(std::time::Instant::now());
        }
        w.0 = long;
        w.1.is_some_and(|t| t.elapsed().as_secs_f32() < 0.6)
    }) || shop_window().is_some();
    fresh_cell_frames(cx, &obj, instant);
    gear_prompts(cx, &obj);
    stray_cells(cx, grid, &obj);
    gear_relayout_on_count(cx, &obj);
    gear_view(cx, &obj, long && expanded && active);
    let first = number(cx, "mFirstVisibleItemIndex").unwrap_or(0.0).max(0.0);
    GEAR_FIRST.store(first as usize, std::sync::atomic::Ordering::Relaxed);
    let Some(shown_cols) = number(cx, "mMaxVisibleColumns") else { return };
    // (as many rows as columns asked for too: a list published to a menu set up anew (the shop's) kept its two rows)
    let shown_rows = number(cx, "mMaxVisibleRows").unwrap_or(rows);
    let shown_items = number(cx, "mMaxVisibleItems").unwrap_or(cols * rows);
    if shown_cols == cols && shown_rows == rows && shown_items == cols * rows {
        return;
    }
    // (the list from its start, as the window grows to all its items or back to eight)
    let _ = cx.set_member(&obj, "mFirstVisibleItemIndex", Value::Number(0.0));
    let _ = cx.set_member(&obj, "mMaxVisibleColumns", Value::Number(cols));
    let _ = cx.set_member(&obj, "mMaxVisibleRows", Value::Number(rows));
    if active {
        call(cx, "SetMaxVisibleItems", &[Value::Number(cols * rows)]);
    } else {
        let _ = cx.set_member(&obj, "mMaxVisibleItems", Value::Number(cols * rows));
        call(cx, "RefreshMenuItems", &[Value::Number(0.0)]);
    }
    // (the highlight: on the first item, all shown; back on View More, back to eight)
    let total = cx.get_method(&obj, "GetNumMenuItems").ok().map_or(0.0, |(f, _)| {
        let n = cx.call_top(&f, obj.clone(), &[]);
        cx.to_number(&n)
    });
    let at = if long { 0.0 } else { (total - 1.0).clamp(0.0, 4.0) };
    if total >= 1.0 {
        call(cx, "SetSelectedIndex", &[Value::Number(at), Value::Bool(true)]);
    }
}

/// The suit window's title while its gear window is up: the kind of item it lists ("Suits", "Boards" and so on),
/// in place of its own ("Inventory").
static INVENTORY_TITLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn set_inventory_title(title: Option<String>) {
    if let Ok(mut c) = INVENTORY_TITLE.lock() {
        *c = title;
    }
}

/// The list's scroll as drawn: its first item shown (as last seen), how far its rows are drawn from where they are
/// (rows; down positive) and how fast that's changing (rows a second), and when last worked out.
#[allow(clippy::type_complexity)]
static SHOP_SCROLL: std::sync::Mutex<(usize, f32, f32, Option<std::time::Instant>)> =
    std::sync::Mutex::new((0, 0.0, 0.0, None));
/// How stiff the scroll's spring is (radians a second): about a sixth of a second to settle, never past.
const LIST_SCROLL_SPRING: f32 = 16.0;

/// How far the list's rows are drawn from where they are (rows), its first item shown now `first`: scrolled a few
/// rows, its rows drawn from where they were, sliding (a critically damped spring: one scroll after another keeps
/// its speed, smooth, rather than starting again each time); further (a new list), at once. `usize::MAX`: not
/// scrolled smoothly (forgotten).
fn list_scroll(first: usize, columns: usize) -> f32 {
    let Ok(mut s) = SHOP_SCROLL.lock() else { return 0.0 };
    let now = std::time::Instant::now();
    let dt = s.3.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
    if first == usize::MAX {
        *s = (usize::MAX, 0.0, 0.0, None);
        return 0.0;
    }
    if s.0 != first {
        let d = (first as f32 - s.0 as f32) / columns.max(1) as f32;
        if s.0 == usize::MAX || d.abs() > 4.0 {
            (s.1, s.2) = (0.0, 0.0);
        } else {
            s.1 = (s.1 + d).clamp(-4.0, 4.0);
        }
        s.0 = first;
    }
    // (the spring's own motion over the frame, worked out exactly: x(t) = (x0 + (v0 + w x0) t) e^-wt)
    let w = LIST_SCROLL_SPRING;
    let (x0, v0) = (s.1, s.2);
    let e = (-w * dt).exp();
    let b = v0 + w * x0;
    s.1 = (x0 + b * dt) * e;
    s.2 = (v0 - w * b * dt) * e;
    if s.1.abs() < 0.002 && s.2.abs() < 0.05 {
        (s.1, s.2) = (0.0, 0.0);
    }
    s.1
}

/// The right stick's scroll of a list all shown: rows asked for since last time (down positive).
static GEAR_VIEW_ROWS: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// The list scrolled so (the highlighted item left where it is): the item highlighted (its index) and the first
/// item shown (and the menu's highlighted cell then); and the next direction pressed (or A), to highlight the first item shown.
static GEAR_VIEW: std::sync::Mutex<Option<(usize, usize, usize)>> = std::sync::Mutex::new(None);
static GEAR_VIEW_PICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The highlight's place as the list's scrolled so, from the menu's (its cell's): (columns, rows) over, or not shown.
static GEAR_VIEW_SHIFT: std::sync::Mutex<Option<Option<(i64, i64)>>> = std::sync::Mutex::new(None);

/// The right stick: a list all shown scrolled `rows` rows (down positive), its highlighted item kept.
pub fn gear_view_scroll(rows: i32) {
    GEAR_VIEW_ROWS.fetch_add(rows, std::sync::atomic::Ordering::Relaxed);
}

/// A direction (or A) pressed with the list scrolled by the right stick: taken, to highlight the first item shown
/// (the top left), not to move from the item highlighted (out of sight).
pub fn take_gear_view_nav(b: crate::game::input::Button) -> bool {
    use crate::game::input::Button;
    if !matches!(b, Button::DpadUp | Button::DpadDown | Button::DpadLeft | Button::DpadRight | Button::DigitalOne) {
        return false;
    }
    // (only while the list is up and looked after: a scroll left over never takes the buttons elsewhere)
    let fresh = GEAR_VIEW_AT.lock().ok().and_then(|t| *t).is_some_and(|t| t.elapsed().as_secs_f32() < 0.3);
    if fresh && GEAR_VIEW.lock().ok().is_some_and(|v| v.is_some()) {
        GEAR_VIEW_PICK.store(true, std::sync::atomic::Ordering::Relaxed);
        return true;
    }
    if !fresh && let Ok(mut v) = GEAR_VIEW.lock() {
        *v = None;
    }
    false
}

/// When the list scrolled by the right stick was last looked after (a list all shown up).
static GEAR_VIEW_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The list all shown scrolled by the right stick (its first item shown moved, its cells filled again, the menu's
/// highlighted cell left as it is), and the first item shown highlighted after.
fn gear_view(cx: &mut crate::avm1::Ctx, obj: &crate::avm1::value::Value, on: bool) {
    let rows = GEAR_VIEW_ROWS.swap(0, std::sync::atomic::Ordering::Relaxed);
    let pick = GEAR_VIEW_PICK.swap(false, std::sync::atomic::Ordering::Relaxed);
    // (not locked while the menu's methods run: they may come back here)
    let mut view = GEAR_VIEW.lock().ok().and_then(|g| *g);
    if let Ok(mut t) = GEAR_VIEW_AT.lock() {
        *t = on.then(std::time::Instant::now);
    }
    gear_view_step(cx, obj, on, rows, pick, &mut view);
    if let Ok(mut g) = GEAR_VIEW.lock() {
        *g = view;
    }
}

fn gear_view_step(
    cx: &mut crate::avm1::Ctx,
    obj: &crate::avm1::value::Value,
    on: bool,
    rows: i32,
    pick: bool,
    view: &mut Option<(usize, usize, usize)>,
) {
    use crate::avm1::value::Value;
    let set_shift = |s: Option<Option<(i64, i64)>>| {
        if let Ok(mut v) = GEAR_VIEW_SHIFT.lock() {
            *v = s;
        }
    };
    let number = |cx: &mut crate::avm1::Ctx, k: &str| {
        let v = cx.get_member(obj, k).map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
        v.is_finite().then_some(v.max(0.0) as usize)
    };
    let call = |cx: &mut crate::avm1::Ctx, o: &Value, name: &str, args: &[Value]| -> Value {
        match cx.get_method(o, name) {
            Ok((f, _)) if cx.is_function(&f) => cx.call_top(&f, o.clone(), args),
            _ => Value::Undefined,
        }
    };
    let cell_call = |cx: &mut crate::avm1::Ctx, cell: usize, name: &str| {
        let c = call(cx, obj, "GetCellByIndex", &[Value::Number(cell as f64)]);
        if matches!(c, Value::Object(_)) {
            call(cx, &c, name, &[]);
        }
    };
    let (Some(first), Some(cell)) = (number(cx, "mFirstVisibleItemIndex"), number(cx, "mSelectedCellIndex")) else {
        *view = None;
        set_shift(None);
        return;
    };
    // (scrolled past the end of a list shorter now (another rider's, another kind in the shop): nothing shown or a
    // row short, nothing to highlight; back to its start)
    let rows_shown = if on { EXPANDED_ROWS as usize } else { 1 };
    let cols_shown = if on { EXPANDED_COLUMNS as usize } else { 1 };
    if first > 0
        && let Some(total) = number(cx, "mNumTotalItems")
        && first > total.div_ceil(cols_shown).saturating_sub(rows_shown) * cols_shown
    {
        let _ = cx.set_member(obj, "mFirstVisibleItemIndex", Value::Number(0.0));
        call(cx, obj, "RefreshMenuItems", &[Value::Number(0.0)]);
        *view = None;
        set_shift(None);
        return;
    }
    // (not a list all shown, or the menu scrolled it or moved its highlight itself (the mouse): as the menu has it)
    if !on || view.is_some_and(|v| v.1 != first || v.2 != cell) {
        *view = None;
    }
    if !on {
        set_shift(None);
        return;
    }
    let columns = EXPANDED_COLUMNS as usize;
    let shown = columns * EXPANDED_ROWS as usize;
    // (the next direction: the first item shown highlighted (the menu's cell highlighted again first, so it moves
    // from it))
    if pick && let Some((_, at, _)) = *view {
        *view = None;
        cell_call(cx, cell, "Highlight");
        call(cx, obj, "SetSelectedIndex", &[Value::Number(at as f64), Value::Bool(false)]);
        set_shift(None);
        return;
    }
    if rows != 0 {
        let total =
            number(cx, "mNumTotalItems").unwrap_or_else(|| GEAR_ITEMS_SHOWN.load(std::sync::atomic::Ordering::Relaxed));
        let last = total.div_ceil(columns).saturating_sub(EXPANDED_ROWS as usize) * columns;
        let to = (first as i64 + i64::from(rows) * columns as i64).clamp(0, last as i64) as usize;
        if to != first {
            if view.is_none() {
                // (the menu's highlighted cell's look off: another item shows in it now)
                cell_call(cx, cell, "Unhighlight");
            }
            let selected = view.map_or(first + cell, |v| v.0);
            *view = Some((selected, to, cell));
            let _ = cx.set_member(obj, "mFirstVisibleItemIndex", Value::Number(to as f64));
            call(cx, obj, "UpdateCellsWithData", &[]);
        }
    }
    // (the highlight: on its item if it's shown, else not shown)
    match *view {
        Some((selected, at, _)) => {
            let shift = (selected >= at && selected < at + shown).then(|| {
                let (t, c) = ((selected - at) as i64, cell as i64);
                let cols = columns as i64;
                (t % cols - c % cols, t / cols - c / cols)
            });
            set_shift(Some(shift));
        }
        None => set_shift(None),
    }
}

/// An item of the suit window's list to highlight (up from its top row to its bottom, or down from its bottom to its
/// top), for the next frame.
static GEAR_GOTO: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

pub fn gear_goto(index: usize) {
    if let Ok(mut g) = GEAR_GOTO.lock() {
        *g = Some(index);
    }
}

/// An item kept highlighted for a moment (`gear_hold`), and since when.
static GEAR_HOLD: std::sync::Mutex<Option<(usize, std::time::Instant)>> = std::sync::Mutex::new(None);
const GEAR_HOLD_SECS: f32 = 0.75;

/// The list's item highlighted and kept so a moment (through the list being filled again).
pub fn gear_hold(index: usize) {
    if let Ok(mut g) = GEAR_HOLD.lock() {
        *g = Some((index, std::time::Instant::now()));
    }
}

/// How many items of the suit window's kind there are, and how many there can be (shown at its top right).
static INVENTORY_COUNT: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);

pub fn set_inventory_count(count: Option<(usize, usize)>) {
    if let Ok(mut c) = INVENTORY_COUNT.lock() {
        *c = count;
    }
}

/// The suit window's count of its kind's items ("23/96") at its top right: a copy of its title (`__paCount`), its
/// right edge in from the owned panel's (as the window's drawn wider, moved with its right edge: `relayout_view_more`).
fn inventory_count(cx: &mut crate::avm1::Ctx, grid: &crate::avm1::value::Value) {
    use crate::avm1::value::Value;
    const NAME: &str = "__paCount";
    /// The count's right edge in from the owned panel's.
    const PAD: f64 = 14.0;
    let mut owned = grid.clone();
    for name in ["_parent", "_parent", "mcOwned"] {
        owned = cx.get_member(&owned, name).unwrap_or(Value::Undefined);
        if owned.is_nullish() {
            return;
        }
    }
    let number = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str| {
        let v = cx.get_member(o, k).map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
        v.is_finite().then_some(v)
    };
    let call = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str, args: &[Value]| {
        if let Ok((f, _)) = cx.get_method(o, k)
            && cx.is_function(&f)
        {
            cx.call_top(&f, o.clone(), args);
        }
    };
    let existing = cx.get_member(&owned, NAME).ok().filter(|v| !v.is_nullish());
    let Some((n, most)) = INVENTORY_COUNT.lock().ok().and_then(|c| *c) else {
        if let Some(c) = existing {
            let _ = cx.set_member(&c, "_visible", Value::Bool(false));
        }
        return;
    };
    let Some(title) = cx.get_member(&owned, "mcTitle").ok().filter(|v| !v.is_nullish()) else { return };
    let label = match existing {
        Some(c) => c,
        None => {
            let depth = cx.get_method(&title, "getDepth").ok().map(|(f, _)| {
                let v = cx.call_top(&f, title.clone(), &[]);
                cx.to_number(&v)
            });
            let depth = depth.filter(|d| d.is_finite()).unwrap_or(0.0) + 300.0;
            call(cx, &title, "duplicateMovieClip", &[Value::str(NAME), Value::Number(depth)]);
            let Some(c) = cx.get_member(&owned, NAME).ok().filter(|v| !v.is_nullish()) else { return };
            c
        }
    };
    let Some(txt) = cx.get_member(&label, "txtTitle").ok().filter(|v| !v.is_nullish()) else { return };
    let want = format!("{n}/{most}");
    let now = cx.get_member(&txt, "text").ok().and_then(|v| cx.to_string(&v).ok()).map(|s| s.to_string());
    if now.as_deref() != Some(want.as_str()) {
        let _ = cx.set_member(&txt, "textAutoSize", Value::str("none"));
        let _ = cx.set_member(&txt, "autoSize", Value::str("left"));
        let _ = cx.set_member(&txt, "text", Value::str(&want));
    }
    // (its right edge the owned panel's, less a little; level with the title)
    let Some(panel) = cx.get_member(&owned, "mcPanel").ok().filter(|v| !v.is_nullish()) else { return };
    let right = number(cx, &panel, "_x").unwrap_or(0.0) + number(cx, &panel, "_width").unwrap_or(0.0);
    let tw = number(cx, &txt, "textWidth").unwrap_or(0.0);
    let tx = number(cx, &txt, "_x").unwrap_or(0.0);
    let x = right - PAD - tx - tw - 4.0;
    // (a little above the title: clear of the black area's top edge)
    let y = number(cx, &title, "_y").unwrap_or(0.0) - 4.0;
    for (k, v) in [("_x", Value::Number(x)), ("_y", Value::Number(y)), ("_visible", Value::Bool(true))] {
        let _ = cx.set_member(&label, k, v);
    }
}

/// The suit window's title (the owned panel's) as the kind of item it lists, its gear window up.
fn inventory_title(cx: &mut crate::avm1::Ctx, grid: &crate::avm1::value::Value) {
    use crate::avm1::value::Value;
    let Some(want) = INVENTORY_TITLE.lock().ok().and_then(|t| t.clone()) else { return };
    if want.trim().is_empty() {
        return;
    }
    let mut field = grid.clone();
    for name in ["_parent", "_parent", "mcOwned", "mcTitle", "txtTitle"] {
        field = cx.get_member(&field, name).unwrap_or(Value::Undefined);
        if field.is_nullish() {
            return;
        }
    }
    let now = cx.get_member(&field, "text").ok().and_then(|v| cx.to_string(&v).ok()).map(|s| s.to_string());
    if now.as_deref() != Some(want.as_str()) {
        let _ = cx.set_member(&field, "textAutoSize", Value::str("none"));
        let _ = cx.set_member(&field, "autoSize", Value::str("left"));
        let _ = cx.set_member(&field, "text", Value::str(&want));
    }
}

/// The gear list's cells made again when the menu has lost some: a cell it gives by index (`GetCellByIndex`) that's
/// gone (its clip taken away while still in the menu's list of clips, `mClipInstancer.mClipArray`, or its cell inside
/// it gone) left an empty place, its icon never shown (View More's list scrolled, an item chosen, View More opened
/// again). The lost clips are dropped from the list, the rest taken away as the menu does (`SetNumberOfClips(0)`), and
/// the menu's items refreshed (`RefreshMenuItems`: as many clips made again, placed, given their items). At most once
/// a second.
fn repair_cells(cx: &mut crate::avm1::Ctx, grid: &crate::avm1::value::Value) {
    use crate::avm1::value::Value;
    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    let n = cx.get_member(grid, "mNumVisibleItems").map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
    if !n.is_finite() || n < 1.0 {
        return;
    }
    // (only while the menu is in use: it gives its cells their items only then (`UpdateCellsWithData`))
    if cx.get_member(grid, "mIsAnimating").is_ok_and(|v| cx.to_bool(&v))
        || !cx.get_member(grid, "mIsActive").is_ok_and(|v| cx.to_bool(&v))
    {
        return;
    }
    let get = match cx.get_method(grid, "GetCellByIndex") {
        Ok((f, _)) if cx.is_function(&f) => f,
        _ => return,
    };
    let lost = (0..(n.clamp(0.0, 512.0) as usize))
        .filter(|&i| cx.call_top(&get, grid.clone(), &[Value::Number(i as f64)]).is_nullish())
        .collect::<Vec<_>>();
    if lost.is_empty() {
        return;
    }
    if let Ok(mut l) = LAST.lock() {
        if l.is_some_and(|t| t.elapsed().as_secs_f64() < 1.0) {
            return;
        }
        *l = Some(std::time::Instant::now());
    }
    let Some(inst) = cx.get_member(grid, "mClipInstancer").ok().filter(|v| !v.is_nullish()) else { return };
    let Some(arr) = cx.get_member(&inst, "mClipArray").ok().filter(|v| !v.is_nullish()) else { return };
    let len = cx.get_member(&arr, "length").map(|v| cx.to_number(&v)).unwrap_or(0.0);
    let len = if len.is_finite() { len.clamp(0.0, 1024.0) as usize } else { 0 };
    // (the clips gone from the screen dropped from its list (the menu can't take them away: it stops at one))
    let mut dropped = Vec::new();
    for i in (0..len).rev() {
        let clip = cx.get_member(&arr, &i.to_string()).unwrap_or(Value::Undefined);
        if clip.is_nullish() || cx.display_of(&clip).is_none() {
            if let Ok((f, _)) = cx.get_method(&arr, "splice")
                && cx.is_function(&f)
            {
                cx.call_top(&f, arr.clone(), &[Value::Number(i as f64), Value::Number(1.0)]);
            }
            dropped.push(i);
        }
    }
    let left = cx.get_member(&arr, "length").map(|v| cx.to_number(&v)).unwrap_or(0.0);
    let _ = cx.set_member(&inst, "mNumClips", Value::Number(left));
    let call = |cx: &mut crate::avm1::Ctx, o: &Value, k: &str, args: &[Value]| {
        if let Ok((f, _)) = cx.get_method(o, k)
            && cx.is_function(&f)
        {
            cx.call_top(&f, o.clone(), args);
        }
    };
    call(cx, &inst, "SetNumberOfClips", &[Value::Number(0.0)]);
    call(cx, grid, "RefreshMenuItems", &[]);
    let still = (0..(n.clamp(0.0, 512.0) as usize))
        .filter(|&i| cx.call_top(&get, grid.clone(), &[Value::Number(i as f64)]).is_nullish())
        .count();
    if let Ok(mut r) = GEAR_REPAIRS.lock() {
        r.push(format!("cells {lost:?} lost of {n}; clips {dropped:?} of {len} gone; made again, {still} still lost"));
    }
}

/// What `repair_cells` did (for the log).
static GEAR_REPAIRS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The gear list's cells the menu no longer has (none of those it gives by index, `GetCellByIndex`) not shown. A cell
/// the menu let go of while its list scrolled, all its items shown, stayed in the grid, drawn over the cells it has (a
/// View More box twice). (Only hidden: one taken away that the menu still had left an empty place.) Nothing is hidden
/// unless every one of the menu's cells is found.
fn stray_cells(cx: &mut crate::avm1::Ctx, grid: InstanceId, obj: &crate::avm1::value::Value) {
    use crate::avm1::value::Value;
    let n = cx.get_member(obj, "mNumVisibleItems").map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
    if !n.is_finite() {
        return;
    }
    let get = match cx.get_method(obj, "GetCellByIndex") {
        Ok((f, _)) if cx.is_function(&f) => f,
        _ => return,
    };
    // (the cells the menu has: each one it gives by its index, as the grid's own child)
    let mut live = std::collections::HashSet::new();
    for i in 0..(n.clamp(0.0, 512.0) as usize) {
        let v = cx.call_top(&get, obj.clone(), &[Value::Number(i as f64)]);
        let Some(mut id) = cx.display_of(&v) else { return };
        for _ in 0..8 {
            match cx.player.get(id).and_then(|c| c.parent) {
                Some(p) if p == grid => break,
                Some(p) => id = p,
                None => return,
            }
        }
        live.insert(id);
    }
    for c in cx.player.children(grid).into_iter().map(|(_, c)| c).collect::<Vec<_>>() {
        if live.contains(&c) {
            continue;
        }
        if let Some(i) = cx.player.get_mut(c)
            && i.name.starts_with("clipInstance_")
        {
            i.visible = false;
        }
    }
}

/// The window laid out again for the gear list's items as they are now (`Equipment.GearUpdateComplete`: the owned
/// panel as high as its rows, the item information and the frame under it). The screen lays it out as the list's
/// cells finish loading, from the menu's count of items then: a list made again just after its items were all shown
/// (one chosen, the window closed, another kind opened) was laid out for the many items still in the menu, and stayed
/// that high (the frame reaching the screen's bottom). So whenever the menu's count of items changes, the screen's own
/// layout runs again.
fn gear_relayout_on_count(cx: &mut crate::avm1::Ctx, grid: &crate::avm1::value::Value) {
    use crate::avm1::value::Value;
    static LAID_FOR: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);
    let n = match cx.get_method(grid, "GetNumMenuItems") {
        Ok((f, _)) if cx.is_function(&f) => {
            let v = cx.call_top(&f, grid.clone(), &[]);
            cx.to_number(&v)
        }
        _ => return,
    };
    if !n.is_finite() || LAID_FOR.lock().ok().and_then(|l| *l) == Some(n) {
        return;
    }
    // (the screen: the first of the menu's parents with the layout)
    let mut at = grid.clone();
    for _ in 0..16 {
        let Ok(up) = cx.get_member(&at, "_parent") else { return };
        if up.is_nullish() {
            return;
        }
        if let Ok((f, _)) = cx.get_method(&up, "GearUpdateComplete")
            && cx.is_function(&f)
            && cx.get_member(&up, "mVerticalPositionOffset").is_ok_and(|v| !v.is_undefined())
        {
            cx.call_top(&f, up.clone(), &[]);
            if let Ok(mut l) = LAID_FOR.lock() {
                *l = Some(n);
            }
            return;
        }
        at = up;
    }
    let _ = Value::Undefined;
}

/// The gear list's cells each at its item's part of its timeline: a cell with an item (`CELL_STATE_NORMAL`) still at
/// the View More part or the empty slot's is put at the item's picture. A cell given an item after View More or the
/// empty slot (the window grown to all its items, the list made again) is sent to a part (`stats`) the cell's
/// timeline doesn't have (`components.EquipmentMenuCell.Refresh`), so it stayed where it was: View More's box, or the
/// empty slot's, drawn behind the item's picture (and the box taken for the View More button). The disc never
/// reuses a View More cell for an item (its View More opens another screen).
fn fresh_cell_frames(cx: &mut crate::avm1::Ctx, grid: &crate::avm1::value::Value, instant: bool) {
    use crate::avm1::value::Value;
    /// The cell's item clip's first frame past its item parts (`none`, then `viewmore`; 1-based).
    const PAST_ITEM: f64 = 26.0;
    let number = |cx: &mut crate::avm1::Ctx, o: &Value, name: &str| {
        let v = cx.get_member(o, name).map(|v| cx.to_number(&v)).unwrap_or(f64::NAN);
        v.is_finite().then_some(v)
    };
    let Some(n) = number(cx, grid, "mNumVisibleItems") else {
        gear_debug(None, Some("no mNumVisibleItems".into()));
        return;
    };
    let get = match cx.get_method(grid, "GetCellByIndex") {
        Ok((f, _)) if cx.is_function(&f) => f,
        _ => {
            gear_debug(None, Some("no GetCellByIndex".into()));
            return;
        }
    };
    let mut seen = Vec::new();
    for i in 0..(n.clamp(0.0, 64.0) as usize) {
        let cell = cx.call_top(&get, grid.clone(), &[Value::Number(i as f64)]);
        if cell.is_nullish() {
            seen.push(format!("{i}: none"));
            continue;
        }
        {
            let st = match cx.get_method(&cell, "GetCellState") {
                Ok((f, _)) if cx.is_function(&f) => {
                    let v = cx.call_top(&f, cell.clone(), &[]);
                    cx.to_number(&v)
                }
                _ => f64::NAN,
            };
            let item = ["mcCell", "mcItemContainer", "mcItem"]
                .iter()
                .try_fold(cell.clone(), |o, k| cx.get_member(&o, k).ok().filter(|v| !v.is_nullish()));
            let fr = item.as_ref().and_then(|m| number(cx, m, "_currentframe"));
            let icon = item.as_ref().and_then(|m| cx.get_member(m, "mcIcon").ok()).filter(|v| !v.is_nullish());
            let vis = icon.as_ref().and_then(|ic| cx.get_member(ic, "_visible").ok()).map(|v| cx.to_bool(&v));
            let url = cx
                .get_member(&cell, "mCurrentAssetUrl")
                .ok()
                .and_then(|v| cx.to_string(&v).ok())
                .map(|s| s.to_string());
            let url = url.map(|u| u.rsplit('/').next().unwrap_or("").to_string());
            let name =
                cx.display_of(&cell).and_then(|id| cx.player.get(id).map(|i| i.name.clone())).unwrap_or_default();
            seen.push(format!("{i}={name} s{st} f{fr:?} icon {vis:?} {url:?}"));
        }
        let Ok((state, _)) = cx.get_method(&cell, "GetCellState") else { continue };
        if !cx.is_function(&state) {
            continue;
        }
        let s = cx.call_top(&state, cell.clone(), &[]);
        if cx.to_number(&s) != 0.0 {
            continue;
        }
        let item = ["mcCell", "mcItemContainer", "mcItem"]
            .iter()
            .try_fold(cell.clone(), |o, k| cx.get_member(&o, k).ok().filter(|v| !v.is_nullish()));
        let Some(item) = item else { continue };
        // (its picture shown: View More and the empty slot hide it, and only loading a new picture shows it again, so
        // a cell given an item whose picture it had loaded before (the list scrolled back and forth, all its items
        // shown) kept it hidden: an empty place)
        if let Ok(icon) = cx.get_member(&item, "mcIcon")
            && !icon.is_nullish()
            && cx.get_member(&icon, "_visible").is_ok_and(|v| !cx.to_bool(&v))
        {
            let _ = cx.set_member(&icon, "_visible", Value::Bool(true));
        }
        // (just back to eight from all the items shown: the cells given other items show them at once, not loading
        // and fading in (their pictures loaded already, all shown))
        let frame = number(cx, &item, "_currentframe");
        let settling = instant && frame.is_some_and(|f| f < 24.0);
        if !settling && frame.is_none_or(|f| f < PAST_ITEM) {
            continue;
        }
        if let Ok((goto, _)) = cx.get_method(&item, "gotoAndStop")
            && cx.is_function(&goto)
        {
            cx.call_top(&goto, item.clone(), &[Value::str("imageinstant")]);
        }
    }
    gear_debug(None, Some(seen.join(" | ")));
}

/// A clip moved for the View More button: its matrix and showing as the menus have them, and as moved.
#[derive(Clone, Copy)]
struct ViewMoreMoved {
    id: InstanceId,
    own: (Mat2d, bool),
    applied: (Mat2d, bool),
}

#[derive(Default)]
struct ViewMoreState {
    grid: Option<InstanceId>,
    moved: Vec<ViewMoreMoved>,
    /// The View More cell as moved this frame.
    cell: Option<ViewMoreCell>,
    /// Frames since the grid was last looked for.
    since_search: u32,
    /// How far the window has grown to its items all shown (0 to 1), and when last.
    grown: f32,
    at: Option<std::time::Instant>,
    note: String,
    note_new: bool,
}

static VIEW_MORE: std::sync::Mutex<Option<ViewMoreState>> = std::sync::Mutex::new(None);

/// The View More clips put back where the menus have them (before the menus run).
pub fn view_more_restore(player: &mut Player) {
    // (the Enhanced Menus mod off: nothing done)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    let Ok(mut st) = VIEW_MORE.lock() else { return };
    let Some(st) = st.as_mut() else { return };
    for m in st.moved.drain(..) {
        if let Some(i) = player.get_mut(m.id) {
            // (each part of its matrix as the menus had it, unless they've set that part since: a cell they've put in
            // another place keeps its new place and gets its own size back, a panel they've made taller its width)
            let (own, applied) = (m.own.0, m.applied.0);
            for (now, own, applied) in [
                (&mut i.matrix.a, own.a, applied.a),
                (&mut i.matrix.b, own.b, applied.b),
                (&mut i.matrix.c, own.c, applied.c),
                (&mut i.matrix.d, own.d, applied.d),
                (&mut i.matrix.tx, own.tx, applied.tx),
                (&mut i.matrix.ty, own.ty, applied.ty),
            ] {
                if *now == applied {
                    *now = own;
                }
            }
            if i.visible == m.applied.1 {
                i.visible = m.own.1;
            }
        }
    }
    st.cell = None;
}

/// What the View More layout found, when it changes (for the log).
pub fn take_view_more_note() -> Option<String> {
    let mut st = VIEW_MORE.lock().ok()?;
    let st = st.as_mut()?;
    std::mem::take(&mut st.note_new).then(|| st.note.clone())
}

/// The View More cell as laid out: it, its box (the grid's space), its matrix there, and whether it's highlighted.
#[derive(Clone, Copy)]
struct ViewMoreCell {
    cell: InstanceId,
    target: RectF,
    applied: Mat2d,
    lit: bool,
}

fn view_more_cell() -> Option<ViewMoreCell> {
    VIEW_MORE.lock().ok().and_then(|s| s.as_ref().and_then(|s| s.cell))
}

/// The shop's cells (their `mcCell`) as last drawn before an item's bought: drawn so while it plays "purchased".
static CELL_KEPT: std::sync::Mutex<Option<HashMap<InstanceId, Vec<Command>>>> = std::sync::Mutex::new(None);
/// A shop cell being drawn to be kept.
static CELL_TAKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The shop's cells playing "purchased": when each began, and the frame of its timeline it was on last (back to an
/// earlier one: bought again, begun again).
#[allow(clippy::type_complexity)]
static BOUGHT: std::sync::Mutex<Option<HashMap<InstanceId, (Option<std::time::Instant>, u16, std::time::Instant)>>> =
    std::sync::Mutex::new(None);
/// Each grid's highlight (its border) where it was last drawn (window pixels), by the grid.
static HIGHLIGHTS_DRAWN: std::sync::Mutex<Option<HashMap<InstanceId, RectF>>> = std::sync::Mutex::new(None);

/// An equipment list's cell's `mcCell` (an `EquipmentMenuCell`'s: its timeline has a "purchased" part).
fn store_cell(player: &Player, id: InstanceId) -> bool {
    player.get(id).is_some_and(|i| {
        i.name == "mcCell"
            && i.sprite().is_some_and(|s| s.timeline.frames.iter().any(|f| f.labels.iter().any(|l| l == "purchased")))
    })
}

/// When an item was last really bought, not yet shown (its pulses not begun).
static PURCHASE_MADE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// An item really bought (the shop's, the equipment's): the next cell seen beginning its "purchased" play pulses.
pub fn purchase_made() {
    if let Ok(mut p) = PURCHASE_MADE.lock() {
        *p = Some(std::time::Instant::now());
    }
}

/// A purchase just made, not yet shown: taken (shown now).
fn take_purchase() -> bool {
    PURCHASE_MADE.lock().is_ok_and(|mut p| p.take().is_some_and(|t| t.elapsed().as_secs_f32() < 2.0))
}

/// A cell playing "purchased" seen: begun now if it wasn't (or if its timeline went back: bought again), pulsing
/// only for an item really bought (a cell's "purchased" play is seen otherwise too: the lists made again as a rider's
/// level changes)
fn bought_now(player: &Player, id: InstanceId, frame: u16) {
    let _ = player;
    let Ok(mut b) = BOUGHT.lock() else { return };
    let b = b.get_or_insert_with(HashMap::new);
    let now = std::time::Instant::now();
    let (start, seen) = match b.get(&id) {
        // (begun again: its timeline back to an earlier frame)
        Some(e) if frame >= e.1 => (e.0, e.2),
        _ => (None, now),
    };
    // (its pulses begun once the purchase is known (it may be told a moment after the cell begins its play))
    let start = match start {
        None if seen.elapsed().as_secs_f32() < 1.0 && take_purchase() => Some(now),
        s => s,
    };
    b.insert(id, (start, frame, seen));
}

/// How long the border's pulse takes (seconds), and how far out it goes (pixels of a 1080-line window).
const PULSE_TIME: f32 = 0.32;
const PULSE_REACH: f32 = 16.0;

/// The highlight's border of each grid with an item just bought pulsing out once, quickly: a copy of its border's line
/// growing out from it and fading, with a soft glow; the border itself left as it is.
fn draw_purchase_pulses(out: &mut Vec<Command>, player: &Player) {
    // (the mod off: none)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    let begun: Vec<(InstanceId, f32)> = BOUGHT
        .lock()
        .ok()
        .and_then(|b| {
            b.as_ref().map(|b| b.iter().filter_map(|(id, e)| e.0.map(|t| (*id, t.elapsed().as_secs_f32()))).collect())
        })
        .unwrap_or_default();
    let last = PULSE_TIME;
    let scale = FRAME_SIZE.lock().ok().and_then(|f| *f).map_or(1.0, |f| (f.1 / 1080.0).max(0.5));
    let mut done = std::collections::HashSet::new();
    for (cell, t) in begun {
        if t >= last {
            continue;
        }
        // (its grid's highlight: the nearest of the parts it's in with one)
        let mut at = player.get(cell).and_then(|c| c.parent);
        let mut grid = None;
        for _ in 0..8 {
            let Some(a) = at else { break };
            if player.child_by_name(a, "mcHighlight", false).is_some() {
                grid = Some(a);
                break;
            }
            at = player.get(a).and_then(|i| i.parent);
        }
        let Some(grid) = grid else { continue };
        if !done.insert(grid) {
            continue;
        }
        let Some(r) = HIGHLIGHTS_DRAWN.lock().ok().and_then(|h| h.as_ref().and_then(|h| h.get(&grid).copied())) else {
            continue;
        };
        // (its green edge: its box reaches out past it for its glow (as measured: about a seventh of its width each
        // side, a little more on the left, and a sixth of its height above and below))
        let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
        let r = RectF::new(r.x0 + w * 0.145, r.y0 + h * 0.172, r.x1 - w * 0.125, r.y1 - h * 0.168);
        {
            let k = t / PULSE_TIME;
            if !(0.0..1.0).contains(&k) {
                continue;
            }
            // (out fast, slowing; fading as it goes)
            let grow = 1.0 - (1.0 - k) * (1.0 - k);
            let d = PULSE_REACH * scale * grow;
            let a = (1.0 - k).powf(1.4);
            let ring = RectF::new(r.x0 - d, r.y0 - d, r.x1 + d, r.y1 + d);
            let line = (2.5 - 1.2 * k) * scale;
            let stops = highlight_stops([0.65, 1.0, 0.8], a, HIGHLIGHT_INK, a * 0.55, line, 8.0 * scale);
            let from = out.len();
            gradient_ring(out, ring, line + 8.0 * scale, &stops);
            for c in &mut out[from..] {
                if let Command::Draw(d) = c {
                    d.blend = BlendMode::Add;
                }
            }
        }
    }
}

/// The label of the part of its timeline a clip is in.
fn timeline_section(player: &Player, id: InstanceId) -> Option<String> {
    let s = player.get(id)?.sprite()?;
    let cur = usize::from(s.current_frame).min(s.timeline.frames.len());
    s.timeline.frames[..cur].iter().rev().find_map(|f| f.labels.first().cloned())
}

/// A clip by name under another (breadth first, so many levels down).
fn find_below(player: &Player, root: InstanceId, name: &str, levels: usize) -> Option<InstanceId> {
    let mut now = vec![root];
    for _ in 0..levels {
        let mut next = Vec::new();
        for id in now {
            for (_, c) in player.children(id) {
                if player.get(c).is_some_and(|i| i.name == name) {
                    return Some(c);
                }
                next.push(c);
            }
        }
        now = next;
    }
    None
}

pub fn relayout_view_more(lib: &Library, player: &mut Player) {
    // (the Enhanced Menus mod off: nothing done)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    view_more_restore(player);
    if let Ok(mut l) = LIST_DRAW.lock() {
        *l = None;
    }
    LIST_FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let Ok(mut guard) = VIEW_MORE.lock() else { return };
    let st = guard.get_or_insert_with(ViewMoreState::default);
    let grid_ok = |player: &Player, g: InstanceId| {
        player.get(g).is_some_and(|i| i.name == "mcGearMenu")
            && player.get(g).and_then(|i| i.parent).and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcGearMenus")
    };
    if st.grid.is_none_or(|g| !grid_ok(player, g)) {
        st.grid = None;
        st.since_search += 1;
        if st.since_search < 30 {
            return;
        }
        st.since_search = 0;
        let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
        while let Some((id, depth)) = stack.pop() {
            if grid_ok(player, id) {
                st.grid = Some(id);
                break;
            }
            if depth < 14 {
                stack.extend(player.children(id).into_iter().map(|(_, c)| (c, depth + 1)));
            }
        }
    }
    let Some(grid) = st.grid else { return };
    // (the window growing to its items all shown, or back: eased)
    let expanded = GEAR_EXPANDED.load(std::sync::atomic::Ordering::Relaxed);
    let now = std::time::Instant::now();
    let dt = st.at.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
    let step = dt / EXPAND_SECS;
    // (no growing or shrinking: the window at its size at once)
    let _ = step;
    st.grown = if expanded { 1.0 } else { 0.0 };
    GEAR_SHRUNK.store(st.grown <= 0.0, std::sync::atomic::Ordering::Relaxed);
    // (the list as the menus have it: all the items (six wide) till the window has shrunk back, so they go as it does)
    let long = GEAR_LONG.load(std::sync::atomic::Ordering::Relaxed);
    let e = st.grown * st.grown * (3.0 - 2.0 * st.grown);
    let items = GEAR_ITEMS_SHOWN.load(std::sync::atomic::Ordering::Relaxed);
    let all = GEAR_ITEMS_EXPANDED.load(std::sync::atomic::Ordering::Relaxed);
    // (all shown, the window as tall as its most rows whatever the kind: the boards' and gear's as the suits' and mods')
    let _ = all;
    let rows_expanded = EXPANDED_ROWS as f32;
    let laid = (|| {
        let shown = |player: &Player, mut id: InstanceId| {
            for _ in 0..32 {
                let Some(i) = player.get(id) else { return false };
                if !i.visible {
                    return false;
                }
                match i.parent {
                    Some(p) => id = p,
                    None => return true,
                }
            }
            true
        };
        if !shown(player, grid) {
            return None;
        }
        const TW: f32 = 20.0;
        let lerp = |a: f32, b: f32| a + (b - a) * e;
        let grid_world = player.world_matrix(grid);
        let to_grid = grid_world.inverse()?;
        let in_grid = |id: InstanceId| {
            let b = player.local_bounds(lib, id);
            (!b.is_empty()).then(|| b.transform(&to_grid.mul(&player.world_matrix(id))))
        };
        // (each cell's place in the grid by where the menu has put it: its column and row from the cells' spacing.
        // Not by its name (the menu numbers its cells with a count that only goes up, a cell made again after the
        // grid shrank getting a new number) nor by its order (the menu reorders its cells as the list scrolls, all
        // its items shown): either put the grid's first cell elsewhere after the list was scrolled and the window
        // shrank back, and the window was laid out from it, too wide)
        let mut cells: Vec<(InstanceId, f32, f32)> = player
            .children(grid)
            .into_iter()
            .filter_map(|(_, c)| {
                // (not a cell the menu no longer has, hidden (`stray_cells`): it'd take a shown cell's place)
                let i = player.get(c).filter(|i| i.visible)?;
                i.name.strip_prefix("clipInstance_")?.parse::<usize>().ok()?;
                Some((c, i.matrix.tx, i.matrix.ty))
            })
            .collect();
        let columns: usize = if long { EXPANDED_COLUMNS as usize } else { GEAR_GRID_COLUMNS as usize };
        let first = GEAR_FIRST.load(std::sync::atomic::Ordering::Relaxed);
        let kept_geo = LIST_GEO.lock().ok().and_then(|g| *g).filter(|g| g.0 == grid && long).map(|g| g.1);
        // (no cells shown (an empty list, or the menu filling them again a moment): the layout from its hidden cells'
        // places, else as last seen; the window laid out all the same)
        let hidden: Vec<(f32, f32)> = if cells.is_empty() {
            player
                .children(grid)
                .into_iter()
                .filter_map(|(_, c)| {
                    let i = player.get(c)?;
                    i.name.strip_prefix("clipInstance_")?.parse::<usize>().ok()?;
                    Some((i.matrix.tx, i.matrix.ty))
                })
                .collect()
        } else {
            Vec::new()
        };
        let places: Vec<(f32, f32)> =
            if cells.is_empty() { hidden } else { cells.iter().map(|c| (c.1, c.2)).collect() };
        let least = |gaps: Vec<f32>, none: f32| {
            let g = gaps.into_iter().filter(|d| *d > 10.0 * TW).fold(f32::MAX, f32::min);
            if g < f32::MAX { g } else { none }
        };
        let seen = LIST_SEEN.lock().ok().and_then(|g| *g).filter(|g| g.0 == grid).map(|g| g.1);
        // (nothing to go by for this grid (an empty window, its grid made with no cells, the first opened): another
        // window's grid as last seen (the windows' grids alike), else the cells' usual places)
        let any_seen = LIST_SEEN_ANY.lock().ok().and_then(|g| *g);
        let [x0, y0, col, row] = if places.is_empty() {
            kept_geo.or(seen).or(any_seen).unwrap_or([0.0, 0.0, 92.0 * TW, 60.0 * TW])
        } else {
            let x0 = places.iter().map(|c| c.0).fold(f32::MAX, f32::min);
            let y0 = places.iter().map(|c| c.1).fold(f32::MAX, f32::min);
            let col = least(places.iter().map(|c| c.0 - x0).collect(), 92.0 * TW);
            let row = least(places.iter().map(|c| c.1 - y0).collect(), 60.0 * TW);
            [x0, y0, col, row]
        };
        if !cells.is_empty()
            && cells.len() >= items.saturating_sub(first).min(columns)
            && let Ok(mut g) = LIST_SEEN.lock()
        {
            *g = Some((grid, [x0, y0, col, row]));
            if let Ok(mut a) = LIST_SEEN_ANY.lock() {
                *a = Some([x0, y0, col, row]);
            }
        }
        // (all shown: the layout kept from when its cells were all there)
        let [x0, y0, col, row] = match (kept_geo, long) {
            (Some(g), true) => g,
            (None, true) => {
                let all = !cells.is_empty()
                    && cells.len() >= items.saturating_sub(first).min(columns * EXPANDED_ROWS as usize);
                if all && let Ok(mut g) = LIST_GEO.lock() {
                    *g = Some((grid, [x0, y0, col, row]));
                }
                [x0, y0, col, row]
            }
            (_, false) => {
                if let Ok(mut g) = LIST_GEO.lock() {
                    *g = None;
                }
                [x0, y0, col, row]
            }
        };
        cells.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.1.total_cmp(&b.1)));
        let mut pos: HashMap<usize, (InstanceId, f32, f32)> = HashMap::new();
        let mut more: Option<(usize, InstanceId)> = None;
        for (c, tx, ty) in cells {
            let (cx, cy) = (((tx - x0) / col).round().max(0.0) as usize, ((ty - y0) / row).round().max(0.0) as usize);
            let n = cy * columns + cx.min(columns - 1);
            if pos.contains_key(&n) {
                continue;
            }
            pos.insert(n, (c, tx, ty));
            // (View More: its part of the timeline, its item's picture not shown; none with all the items shown)
            let item = find_below(player, c, "mcItem", 6);
            let section = item.and_then(|m| timeline_section(player, m));
            let picture_shown = item
                .and_then(|m| find_below(player, m, "mcIcon", 2))
                .and_then(|p| player.get(p))
                .is_some_and(|p| p.visible);
            if !long && section.as_deref() == Some("viewmore") && !picture_shown {
                more = Some((n, c));
            }
        }
        let vn = more.map_or(usize::MAX, |m| m.0);
        let gap_x = 6.0 * TW;
        let (w, h) = (col - gap_x, row - 8.0 * TW);
        let box0 = RectF::new(x0 - TW, y0 - TW, x0 - TW + w, y0 - TW + h);
        // (the items' pictures: the first one's, in the grid's space; else the cell's box as worked out)
        let picture = |n: usize| {
            let (c, ..) = *pos.get(&n)?;
            let p = find_below(player, c, "mcIcon", 8)?;
            let b = player.local_bounds(lib, p);
            (!b.is_empty() && b.width() > 20.0 * TW && b.height() > 20.0 * TW)
                .then(|| b.transform(&to_grid.mul(&player.world_matrix(p))))
        };
        let icon = (0..4).filter(|&n| n != vn).find_map(|n| {
            let r = picture(n)?;
            let p = pos.get(&n)?;
            Some(RectF::new(r.x0 - (p.1 - x0), r.y0 - (p.2 - y0), r.x1 - (p.1 - x0), r.y1 - (p.2 - y0)))
        });
        // (all shown: the first box found kept while the list is, so the window and the shop's buttons stay put as
        // its cells scroll (their pictures loading, or gone a moment))
        let icon = match LIST_ICON.lock() {
            Ok(mut kept) if long => match (*kept, icon) {
                (Some((g, r)), _) if g == grid => r,
                (_, Some(r)) => {
                    *kept = Some((grid, r));
                    r
                }
                _ => box0,
            },
            Ok(mut kept) => {
                *kept = None;
                icon.unwrap_or(box0)
            }
            Err(_) => icon.unwrap_or(box0),
        };
        let side = if icon.width() > 20.0 * TW && col > icon.width() { col - icon.width() } else { gap_x };
        // (the rows in use: eight items in two, all of them in up to four (eight of them as it shrinks back))
        let rows_c: f32 = if items.min(8) > 4 { 2.0 } else { 1.0 };
        let rows_e = rows_expanded.max(1.0);
        let rows = lerp(rows_c, rows_e);
        // The window's parts: the owned panel, the store (not shown), the item's information under them, the frame.
        let selection = player.get(grid).and_then(|g| g.parent).and_then(|m| player.get(m)).and_then(|m| m.parent)?;
        let at = |path: &[&str]| path.iter().try_fold(selection, |c, name| find_below(player, c, name, 1));
        let owned_panel = at(&["mcOwned", "mcPanel"])?;
        let ob = in_grid(owned_panel)?;
        let store_panel = at(&["mcStore", "mcPanel"]).and_then(&in_grid);
        let black_right = ob.x1 - VIEW_MORE_BORDER * TW;
        // (the shop window: its kinds' buttons in a column left of its list (moved right for them: `wide_gear_grid`),
        // one a row, as big as the pictures)
        // (their left edges in line with the window's title's ("Shop", over them); the list as far right of them as
        // its columns are apart, a little more: the list moved so (`SHOP_SHIFT`), the window's width with it)
        if shop_window().is_some()
            && let Ok(mut b) = SHOP_BUTTONS.lock()
        {
            let s = icon.height().max(TW);
            let gap = (col - icon.width()).max(4.0 * TW) * 1.6;
            let title_left = at(&["mcOwned", "mcTitle", "txtTitle"])
                .and_then(&in_grid)
                .map_or(ob.x0 + VIEW_MORE_BORDER * TW + 2.0 * TW, |t| t.x0 + 2.0 * TW);
            let rects = (0..4)
                .map(|i| {
                    let y = icon.y0 + i as f32 * row;
                    RectF::new(title_left, y, title_left + s, y + s)
                })
                .collect();
            *b = Some((grid, rects));
            let a = player.get(grid).map_or(1.0, |g| g.matrix.a).abs().max(1e-3);
            let want_left = icon.x0 - s - gap;
            let now = f64::from_bits(SHOP_SHIFT.load(std::sync::atomic::Ordering::Relaxed));
            let d = f64::from((title_left - want_left) * a / TW);
            if d.abs() > 0.05 {
                let next = (now + d).clamp(0.0, 400.0);
                SHOP_SHIFT.store(next.to_bits(), std::sync::atomic::Ordering::Relaxed);
            }
        }
        // (as wide as the four columns and the View More box, or the six columns, with the space either side)
        let icons_right4 = icon.x1 + 3.0 * col;
        let icons_right6 = icon.x1 + 5.0 * col;
        let wider_c = (icons_right4 + 2.0 * side + VIEW_MORE_WIDTH * TW - black_right).max(0.0);
        // (all shown: room right of the last column for the scroll bar, a gap either side of it)
        let bar_gap = (side * 0.6).max(3.0 * TW);
        let wider_e = (icons_right6 + (2.0 * bar_gap + LIST_BAR_WIDTH * TW).max(side) - black_right).max(0.0);
        let wider = lerp(wider_c, wider_e);
        // (as high as its rows: the panel's own height for two, a row more or less for each)
        // (all shown, as much more again as the window's raised (`WINDOW_LIFT`): its bottom still the rider's view's)
        let raised = WINDOW_LIFT * TW / grid_world.y_scale().max(1e-6) * e;
        let owned_h = OWNED_PANEL_HEIGHT * TW + (rows - 2.0) * row + raised;
        let taller = owned_h - ob.height();
        // (the store's space gone: the item's information just under the owned panel, the frame's bottom as far under
        // it as the menus have it)
        let no_store = store_panel.map_or(0.0, |s| -(s.y1 - ob.y1).max(0.0));
        let info_top = at(&["mcInfoPanel", "mcGearItemInfo", "mcBacker"]).and_then(&in_grid).map(|b| b.y0);
        let down = info_top.map_or(taller + no_store, |top| ob.y0 + owned_h - top);
        let mut moves: Vec<(InstanceId, Mat2d, bool)> = Vec::new();
        let grid_sy = grid_world.y_scale();
        // (a part made wider and taller from its top left corner, by so much of the grid's space: its size there)
        let mut stretch = |part: InstanceId, more_x: f32, more_y: f32| {
            let Some(i) = player.get(part) else { return };
            let (Some(g), lb) = (in_grid(part), player.local_bounds(lib, part)) else { return };
            if lb.is_empty() || g.width() <= TW || g.height() <= TW {
                return;
            }
            let b = lb.transform(&i.matrix);
            let kx = (g.width() + more_x) / g.width();
            let ky = ((g.height() + more_y) / g.height()).max(0.01);
            let m = Mat2d::translate(b.x0, b.y0).mul(&Mat2d::scale(kx, ky)).mul(&Mat2d::translate(-b.x0, -b.y0));
            moves.push((part, m.mul(&i.matrix), i.visible));
        };
        stretch(owned_panel, wider, taller);
        if let Some(frame) = at(&["mcBacker", "mcPanel"]) {
            stretch(frame, wider, down);
        }
        let info = at(&["mcInfoPanel", "mcGearItemInfo"]);
        let info_backer = info.and_then(|i| find_below(player, i, "mcBacker", 1));
        // (the item's information as wide as the window's list panel, its right edge on the panel's, whatever the
        // menus have made its backing for this item (an item without stats, a suit's, has a shorter one))
        let info_right = black_right + wider;
        let backer_right = Some(info_right);
        for part in [info_backer, info.and_then(|i| find_below(player, i, "mcStatsDimmer", 1))].into_iter().flatten() {
            let more = in_grid(part).map_or(wider, |g| info_right - g.x1);
            stretch(part, more, 0.0);
        }
        // (the name bar: the level's long backing, not its badge or text)
        if let Some(level) = info.and_then(|i| find_below(player, i, "mcLevel", 1)) {
            let bars: Vec<InstanceId> = player
                .children(level)
                .into_iter()
                .map(|(_, c)| c)
                .filter(|&c| {
                    player.get(c).is_some_and(|i| {
                        !matches!(i.kind, InstanceKind::EditText(_))
                            && player.local_bounds(lib, c).transform(&i.matrix).width() > 100.0 * TW
                    })
                })
                .collect();
            // (its right edge just in from the backing's, as the disc has it: worked out afresh each time, as the menus
            // swap the bar for another quality's keeping its place, as moved, and it isn't made wider twice)
            for bar in bars {
                let more = match (backer_right, in_grid(bar)) {
                    (Some(r), Some(g)) => r - NAME_BAR_INSET * TW - g.x1,
                    _ => wider,
                };
                stretch(bar, more, 0.0);
            }
        }
        // (the count at the window's top right: moved right as far as the window's made wider)
        if let Some(count) = at(&["mcOwned", "__paCount"])
            && let Some(ci) = player.get(count)
            && let Some(pi) = player.get(owned_panel)
        {
            let pb = player.local_bounds(lib, owned_panel).transform(&pi.matrix);
            let k = if ob.width() > 1.0 { pb.width() / ob.width() } else { 1.0 };
            moves.push((count, Mat2d::translate(wider * k, 0.0).mul(&ci.matrix), ci.visible));
        }
        // (the item's information under the owned panel)
        if let Some(panel) = at(&["mcInfoPanel"])
            && let Some(i) = player.get(panel)
        {
            let psy = i.parent.map_or(1.0, |p| player.world_matrix(p).y_scale()).max(1e-6);
            let dy = down * grid_sy / psy;
            // (no items in the window: no item's information (not the equipped one's, the menus' last))
            moves.push((panel, Mat2d::translate(0.0, dy).mul(&i.matrix), i.visible && items > 0));
        }
        // (no store: its panel, its items and its offer's timer)
        for part in
            [at(&["mcStore"]), at(&["mcGearMenus", "mcStoreMenu"]), at(&["mcLimitedTimeOffer"])].into_iter().flatten()
        {
            if let Some(i) = player.get(part) {
                moves.push((part, i.matrix, false));
            }
        }
        // (the cells outside the panel as it grows, or shrinks, not shown till it reaches them: and any other cell
        // in the fifth column, eight shown (empty, outside the panel))
        let panel_bottom = ob.y0 + owned_h;
        let panel_right = black_right + wider;
        // (a list all shown (the window grown) scrolled smoothly: its rows slid from where they were, drawn inside
        // its black panel)
        let smooth = long && e >= 1.0;
        let off = if smooth {
            list_scroll(first, columns) * row
        } else {
            list_scroll(usize::MAX, columns);
            0.0
        };
        let mut live: Vec<(InstanceId, usize, f32, f32)> = Vec::new();
        for (&n, &(c, px, py)) in &pos {
            if more.is_some_and(|m| m.1 == c) {
                continue;
            }
            let Some(i) = player.get(c) else { continue };
            if smooth {
                live.push((c, first + n, px, py + off));
                if off != 0.0 {
                    moves.push((c, Mat2d::translate(0.0, off).mul(&i.matrix), i.visible));
                }
                continue;
            }
            let (dx, dy) = (px - x0, py - y0 + off);
            let outside =
                icon.y1 + dy > panel_bottom + TW || icon.y0 + dy < icon.y0 - TW || icon.x1 + dx > panel_right + TW;
            let fifth = !long && n % 5 == 4;
            if off != 0.0 {
                moves.push((c, Mat2d::translate(0.0, off).mul(&i.matrix), i.visible && !outside && !fifth));
            } else if (outside || fifth) && i.visible {
                moves.push((c, i.matrix, false));
            }
        }
        // (the list's black panel: its rows inside it, a little room over and under them)
        let gap = (row - icon.height()).max(0.0);
        let clip = RectF::new(
            ob.x0 + VIEW_MORE_BORDER * TW,
            (icon.y0 - gap * 0.5).max(ob.y0 + VIEW_MORE_BORDER * TW),
            panel_right,
            (icon.y1 + (rows_e - 1.0) * row + gap * 0.5).min(panel_bottom - TW),
        );
        // (the highlight with its item: cut at the panel's edges with it, not shown once out of it)
        // (the list scrolled by the right stick: the highlight on its item, where that is now, or not shown)
        let view_shift = GEAR_VIEW_SHIFT.lock().ok().and_then(|v| *v);
        if smooth
            && let Some(hl) = find_below(player, grid, "mcHighlight", 1)
            && let Some(i) = player.get(hl)
            && let Some(hb) = in_grid(hl)
        {
            let (sx, sy, seen) = match view_shift {
                Some(Some((dc, dr))) => (dc as f32 * col, dr as f32 * row, true),
                Some(None) => (0.0, 0.0, false),
                None => (0.0, 0.0, true),
            };
            let (top, bottom) = (hb.y0 + off + sy, hb.y1 + off + sy);
            let inside = seen && bottom > clip.y0 + row * 0.25 && top < clip.y1 - row * 0.25;
            if off != 0.0 || !inside || view_shift.is_some() {
                moves.push((hl, Mat2d::translate(sx, off + sy).mul(&i.matrix), i.visible && inside));
            }
        }
        if smooth {
            let total = items;
            let shown_rows = EXPANDED_ROWS as usize;
            // (the items no cell has drawn (a row or two over or under them as they slide, or hidden a moment as
            // the menu fills its cells again): where they'd be)
            let ghosts = list_ghosts(first, columns, total, [x0, y0, col, row], off, clip);
            // (the scroll bar: in the space right of the last column, as tall as the rows; its thumb as much of it
            // as the rows shown are of them all, where they are)
            let all_rows = total.div_ceil(columns.max(1));
            let bar = (all_rows > shown_rows).then(|| {
                // (a gap between it and the last column)
                let x0 = icon.x1 + (columns as f32 - 1.0) * col + bar_gap;
                let track =
                    RectF::new(x0, icon.y0, x0 + LIST_BAR_WIDTH * TW, icon.y1 + (shown_rows as f32 - 1.0) * row);
                let at = (first as f32 / columns as f32 - off / row) / (all_rows - shown_rows) as f32;
                let th = (track.height() * shown_rows as f32 / all_rows as f32).max(10.0 * TW).min(track.height());
                let ty = track.y0 + (track.height() - th) * at.clamp(0.0, 1.0);
                (track, RectF::new(track.x0, ty, track.x1, ty + th))
            });
            if let Ok(mut g) = LIST_BAR_GEO.lock() {
                *g = bar.map(|_| (all_rows, shown_rows, columns.max(1)));
            }
            // (the items as drawn kept a minute (a list's few hundred at most))
            if let Ok(mut d) = LIST_DRAWN.lock()
                && d.len() > 64
            {
                d.retain(|_, v| v.3.elapsed().as_secs_f32() < 60.0);
            }
            let icon_w = icon.width();
            if let Ok(mut l) = LIST_LAST.lock() {
                *l = Some((grid, clip, bar, icon_w, std::time::Instant::now(), total));
            }
            if let Ok(mut l) = LIST_DRAW.lock() {
                *l = Some(ListDraw { grid, clip, live, ghosts, bar, icon_w, icon_place: Some((icon, x0, y0)) });
            }
        }
        // (the shop window's kinds' buttons highlighted: no highlight on its list)
        if shop_window().is_some_and(|s| s.1)
            && let Some(hl) = find_below(player, grid, "mcHighlight", 1)
            && let Some(i) = player.get(hl)
        {
            moves.push((hl, i.matrix, false));
        }
        // The View More box (eight shown): right of the fourth column, as tall as the rows.
        let mut cell = None;
        if let Some((_, vm)) = more {
            let left = icons_right4 + side;
            let target = RectF::new(left, icon.y0, left + VIEW_MORE_WIDTH * TW, icon.y1 + (rows_c - 1.0) * row);
            let (vm_own, vm_shown) = player.get(vm).map(|i| (i.matrix, i.visible))?;
            let item = find_below(player, vm, "mcItem", 6)?;
            let ib = player.local_bounds(lib, item);
            let b = if ib.is_empty() || ib.width() < 4.0 * TW || ib.height() < 4.0 * TW {
                RectF::new(vm_own.tx - TW, vm_own.ty - TW, vm_own.tx - TW + w, vm_own.ty - TW + h)
            } else {
                ib.transform(&to_grid.mul(&player.world_matrix(item)))
            };
            let m = Mat2d::translate(target.x0, target.y0)
                .mul(&Mat2d::scale(target.width() / b.width(), target.height() / b.height()))
                .mul(&Mat2d::translate(-b.x0, -b.y0));
            moves.push((vm, m.mul(&vm_own), vm_shown));
            // (the grid's highlight, while it's on View More: not drawn, the box drawn lit instead)
            let mut lit = false;
            if let Some(hl) = find_below(player, grid, "mcHighlight", 1)
                && timeline_section(player, hl).as_deref() == Some("viewmore")
                && let Some(i) = player.get(hl)
            {
                lit = i.visible;
                moves.push((hl, i.matrix, false));
            }
            cell = Some(ViewMoreCell { cell: vm, target, applied: m.mul(&vm_own), lit });
        }
        let note = format!(
            "suit window: {items} items, {} cells{}, {rows_c}/{rows_e} rows, grown {e:.2}; wider by {:.0}, taller by {:.0}, \
             no store {:.0} (px); panel {:.0}..{:.0}, icons to {:.0} ({:.0} apart, room {:.0}), shop shift {:.1}",
            pos.len(),
            if more.is_some() { " and View More" } else { "" },
            wider / TW,
            taller / TW,
            no_store / TW,
            ob.x0 / TW,
            ob.x1 / TW,
            icons_right6 / TW,
            col / TW,
            side / TW,
            f64::from_bits(SHOP_SHIFT.load(std::sync::atomic::Ordering::Relaxed)),
        );
        Some((moves, cell, note))
    })();
    let Some((moves, cell, note)) = laid else { return };
    for (id, matrix, visible) in moves {
        let Some(i) = player.get_mut(id) else { continue };
        let own = (i.matrix, i.visible);
        i.matrix = matrix;
        i.visible = visible;
        st.moved.push(ViewMoreMoved { id, own, applied: (matrix, visible) });
    }
    st.cell = cell;
    // (logged when the window settles)
    let settled = e == 0.0 || e == 1.0;
    if settled && st.note != note {
        st.note = note;
        st.note_new = true;
    }
}

/// How far the suit window is moved up from where the gear steps' layout puts it (a pixel at 1280 wide): its frame's
/// line in line with the 3D rider's view's (its bounds reach a little above its line).
const WINDOW_LIFT: f32 = 2.5;
/// And to the right (the same units).
const WINDOW_RIGHT: f32 = 0.5;

/// The item name bar's right edge in from the item information's backing's (the disc's 396 wide in 399).
const NAME_BAR_INSET: f32 = 2.0;

/// The owned panel's height for two rows (`Equipment.OWNED_BACKGROUND_DEFAULT_HEIGHT`).
const OWNED_PANEL_HEIGHT: f32 = 139.0;

/// The View More box's border from the owned panel's right edge (the grid's units, a pixel at 1280 wide).
const VIEW_MORE_BORDER: f32 = 3.5;
/// The box's width.
const VIEW_MORE_WIDTH: f32 = 18.0;
/// Its colours: as the disc's View More box, and as its highlight.
const VIEW_MORE_FILL: [f32; 3] = [0.086, 0.369, 0.4];
/// The shop window's kinds' buttons, coloured as the equipment screen's options (Suit, Board): their box, its inside
/// edge's lighter band and its thin edge; highlighted, their box and its glowing edge; their pictures coloured as the
/// options' titles (plain, the kind shown, highlighted).
const OPTION_FILL: [f32; 3] = [18.0 / 255.0, 46.0 / 255.0, 63.0 / 255.0];
const OPTION_INNER: [f32; 3] = [21.0 / 255.0, 55.0 / 255.0, 72.0 / 255.0];
const OPTION_EDGE: [f32; 3] = [36.0 / 255.0, 82.0 / 255.0, 99.0 / 255.0];
const OPTION_SHOWN_EDGE: [f32; 3] = [60.0 / 255.0, 130.0 / 255.0, 145.0 / 255.0];
const OPTION_LIT_FILL: [f32; 3] = [29.0 / 255.0, 61.0 / 255.0, 70.0 / 255.0];
const OPTION_LIT_EDGE: [f32; 3] = [98.0 / 255.0, 181.0 / 255.0, 149.0 / 255.0];
const OPTION_INK: [f32; 3] = [59.0 / 255.0, 122.0 / 255.0, 138.0 / 255.0];
const OPTION_SHOWN_INK: [f32; 3] = [110.0 / 255.0, 180.0 / 255.0, 195.0 / 255.0];
const OPTION_LIT_INK: [f32; 3] = [217.0 / 255.0, 1.0, 228.0 / 255.0];
const VIEW_MORE_LIT_FILL: [f32; 3] = [0.086, 0.663, 0.498];
const VIEW_MORE_LIT_EDGE: [f32; 3] = [0.455, 0.847, 0.573];
const VIEW_MORE_LIT_GLOW: [f32; 3] = [0.612, 1.0, 0.847];

fn quad(mesh: &mut Mesh, [x0, y0, x1, y1]: [f32; 4]) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend([[x0, y0], [x1, y0], [x1, y1], [x0, y1]]);
    mesh.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn solid(out: &mut Vec<Command>, mesh: Mesh, c: [f32; 3], a: f32) {
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(mesh),
        paint: Paint::Solid([c[0], c[1], c[2], a.clamp(0.0, 1.0)]),
        transform: Mat2d::IDENTITY,
        cxform: Cxform::IDENTITY,
        blend: BlendMode::Normal,
    }));
}

/// The slots' highlight's pulse now (0.7 to 1, a slow beat).
fn highlight_pulse() -> f32 {
    let t = PULSE_START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
    0.7 + 0.3 * (0.5 + 0.5 * (t * std::f32::consts::TAU / 1.6).sin())
}

/// The band between two closed outlines of the same number of points.
fn band(inner: &[[f32; 2]], outer: &[[f32; 2]]) -> Mesh {
    let n = inner.len() as u32;
    let mut m = Mesh::default();
    m.vertices.extend_from_slice(inner);
    m.vertices.extend_from_slice(outer);
    for k in 0..n {
        let j = (k + 1) % n;
        m.indices.extend([k, j, n + k, j, n + j, n + k]);
    }
    m
}

/// A glow's strength across it (0 at its inner edge, 1 at its outer): a bell's fall (strong near the line, a long soft
/// tail), reaching nothing exactly at its end, with no kink anywhere.
fn glow_falloff(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let e = (-4.0 * x * x).exp();
    let end = (-4.0f32).exp();
    ((e - end) / (1.0 - end)).max(0.0)
}

/// A highlight's stops from its shape's edge out (`x` 0 to 1 across `line + reach`): its line (`line_colour`), soft
/// at both its sides, then its glow (`glow`) fading out from it.
fn highlight_stops(
    line_colour: [f32; 3],
    line_a: f32,
    glow: [f32; 3],
    glow_a: f32,
    line: f32,
    reach: f32,
) -> Vec<(f32, [f32; 4])> {
    let outer = line + reach;
    let at = |d: f32| (d / outer).clamp(0.0, 1.0);
    let mut stops = vec![
        // (its inner side: a pixel's soft edge against the shape)
        (0.0, [line_colour[0], line_colour[1], line_colour[2], line_a * 0.55]),
        (at(0.8), [line_colour[0], line_colour[1], line_colour[2], line_a]),
        (at(line - 0.6), [line_colour[0], line_colour[1], line_colour[2], line_a]),
    ];
    // (then out into the glow over a pixel, and the glow's fall)
    for i in 0..=16 {
        let x = i as f32 / 16.0;
        let d = line + 0.4 + x * (reach - 0.4);
        stops.push((at(d), [glow[0], glow[1], glow[2], glow_a * glow_falloff(x)]));
    }
    stops
}

/// A mesh painted with a gradient (its matrix taking the gradient's square to where it's drawn).
fn gradient_mesh(
    out: &mut Vec<Command>,
    m: Mesh,
    kind: shape::GradientKind,
    matrix: Mat2d,
    stops: Vec<(f32, [f32; 4])>,
) {
    let paint = shape::GradientPaint { kind, matrix, spread: 0, interpolation: 0, stops };
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(m),
        paint: Paint::Gradient(Arc::new(paint)),
        transform: Mat2d::IDENTITY,
        cxform: Cxform::IDENTITY,
        blend: BlendMode::Normal,
    }));
}

/// How far the highlights' glow reaches out from their line (pixels).
const HIGHLIGHT_REACH: f32 = 16.0;
/// The highlights' line's colour (the equipment slots' green) and its glow's.
const HIGHLIGHT_INK: [f32; 3] = [0.30, 0.90, 0.66];

/// A rectangle's soft ring out from its edge: each side one gradient across it, each corner one round it (so its
/// corners are round and there are no steps or seams), its stops from the edge (0) out to `outer` (1).
fn gradient_ring(out: &mut Vec<Command>, r: RectF, outer: f32, stops: &[(f32, [f32; 4])]) {
    let sides = [
        // (its strip, the way out, the middle of its inner edge)
        ([r.x0, r.y0 - outer, r.x1, r.y0], [0.0f32, -1.0f32], [(r.x0 + r.x1) * 0.5, r.y0]),
        ([r.x0, r.y1, r.x1, r.y1 + outer], [0.0, 1.0], [(r.x0 + r.x1) * 0.5, r.y1]),
        ([r.x0 - outer, r.y0, r.x0, r.y1], [-1.0, 0.0], [r.x0, (r.y0 + r.y1) * 0.5]),
        ([r.x1, r.y0, r.x1 + outer, r.y1], [1.0, 0.0], [r.x1, (r.y0 + r.y1) * 0.5]),
    ];
    for (q, u, at) in sides {
        let mut m = Mesh::default();
        quad(&mut m, q);
        // (the gradient's square: its x along the way out, from the edge (-16384) to the ring's end (16384))
        let k = outer / 32768.0;
        let (mx, my) = (at[0] + u[0] * outer * 0.5, at[1] + u[1] * outer * 0.5);
        let matrix = Mat2d { a: u[0] * k, b: u[1] * k, c: -u[1] * k, d: u[0] * k, tx: mx, ty: my };
        gradient_mesh(out, m, shape::GradientKind::Linear, matrix, stops.to_vec());
    }
    let corners = [(r.x1, r.y1, 0.0f32), (r.x0, r.y1, 0.25), (r.x0, r.y0, 0.5), (r.x1, r.y0, 0.75)];
    for (cx, cy, start) in corners {
        const N: u32 = 24;
        let mut m = Mesh::default();
        m.vertices.push([cx, cy]);
        for k in 0..=N {
            let t = (start + 0.25 * k as f32 / N as f32) * std::f32::consts::TAU;
            m.vertices.push([cx + t.cos() * outer, cy + t.sin() * outer]);
        }
        for k in 0..N {
            m.indices.extend([0, k + 1, k + 2]);
        }
        let matrix = Mat2d::translate(cx, cy).mul(&Mat2d::scale(outer / 16384.0, outer / 16384.0));
        gradient_mesh(out, m, shape::GradientKind::Radial, matrix, stops.to_vec());
    }
}

/// A glowing swatch's glow: one smooth fade out from its edge, in the glow's colour (at its brightest: a dark one's
/// seen too).
fn swatch_glow(out: &mut Vec<Command>, sw: RectF, colour: [f32; 3], a: f32) {
    let top = colour.iter().copied().fold(0.0f32, f32::max);
    let c = if top > 0.02 { colour.map(|v| v / top) } else { [1.0; 3] };
    let stops: Vec<(f32, [f32; 4])> = (0..=16)
        .map(|i| {
            let x = i as f32 / 16.0;
            (x, [c[0], c[1], c[2], (0.8 * a * glow_falloff(x)).clamp(0.0, 1.0)])
        })
        .collect();
    gradient_ring(out, sw, (sw.height() * 0.5).round().max(4.0), &stops);
}

/// How wide the drop-downs' solid highlight's line is (pixels), and how far its tight glow reaches out past it.
const SOLID_LINE: f32 = 3.0;
const SOLID_GLOW: f32 = 6.0;

/// The drop-downs' highlight round a rectangle (a swatch, a slider): a solid green line, square at its corners, with a
/// tight glow round it, both breathing (brighter and dimmer on the slots' slow beat), as the item grids' highlight.
fn highlight_rect(out: &mut Vec<Command>, r: RectF, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let pulse = highlight_pulse();
    let ring = |out: &mut Vec<Command>, d: f32, w: f32, c: [f32; 3], a: f32| {
        let (a0, b0, a1, b1) = (r.x0 - d - w, r.y0 - d - w, r.x1 + d + w, r.y1 + d + w);
        let (i0, j0, i1, j1) = (r.x0 - d, r.y0 - d, r.x1 + d, r.y1 + d);
        let mut m = Mesh::default();
        for q in [[a0, b0, a1, j0], [a0, j1, a1, b1], [a0, j0, i0, j1], [i1, j0, a1, j1]] {
            quad(&mut m, q);
        }
        solid(out, m, c, a);
    };
    let steps = SOLID_GLOW as usize;
    for i in (0..steps).rev() {
        let f = 1.0 - (i as f32 + 0.5) / steps as f32;
        ring(out, SOLID_LINE + i as f32, 1.0, CARD_GLOW, 0.45 * f * f * alpha * pulse);
    }
    ring(out, 0.0, SOLID_LINE, HIGHLIGHT_INK, alpha * pulse);
}

/// How wide the dark gap between the colour wheel's edge and its ring is, the ring when nothing's on the wheel, and
/// its highlight's (shares of the drop-down's fine line).
const WHEEL_GAP: f32 = 1.5;
const WHEEL_LINE: f32 = 1.0;
const WHEEL_LIT_LINE: f32 = 2.0;

/// A circle's outline from `r0` out to `r1`, its edges smooth (each fading over a pixel in fine steps, every step its
/// own thin band).
fn smooth_ring(out: &mut Vec<Command>, cx: f32, cy: f32, r0: f32, r1: f32, c: [f32; 3], a: f32) {
    const STEPS: u32 = 8;
    let circle = |r: f32| -> Vec<[f32; 2]> {
        (0..360)
            .map(|k| {
                let t = k as f32 / 360.0 * std::f32::consts::TAU;
                [cx + t.cos() * r.max(0.0), cy + t.sin() * r.max(0.0)]
            })
            .collect()
    };
    let mut bands = Vec::new();
    for i in 0..STEPS {
        let (f, g) = (i as f32 / STEPS as f32, (i + 1) as f32 / STEPS as f32);
        let share = (f + g) * 0.5;
        if r0 > 0.0 {
            bands.push((r0 - 0.5 + f, r0 - 0.5 + g, share));
        }
        bands.push((r1 + 0.5 - g, r1 + 0.5 - f, share));
    }
    let inner = if r0 > 0.0 { r0 + 0.5 } else { 0.0 };
    if r1 - 0.5 > inner {
        bands.push((inner, r1 - 0.5, 1.0));
    }
    for (i, o, share) in bands {
        solid(out, band(&circle(i), &circle(o)), c, a * share);
    }
}

/// A swatch with no colour picked yet: its box's fill, and the red of the cross over it.
const NO_COLOUR_FILL: [f32; 3] = [0.05, 0.07, 0.09];
const NO_COLOUR_CROSS: [f32; 3] = [0.93, 0.16, 0.16];

/// A drop-down's row's value for the choice picked: a tick.
pub const PICKED: &str = "\u{3}";

/// A tick in a box, its edges smooth (as `cross_out`'s).
fn tick(out: &mut Vec<Command>, at: RectF, px: f32, colour: [f32; 3], alpha: f32) {
    let p = |x: f32, y: f32| [at.x0 + at.width() * x, at.y0 + at.height() * y];
    let (a, b, c) = (p(0.06, 0.52), p(0.38, 0.88), p(0.94, 0.12));
    let half = (at.height() * 0.09).max(px * 0.75);
    let normal = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-3);
        [-dy / l, dx / l]
    };
    let (n, m) = (normal(a, b), normal(b, c));
    // (the corner's: both strokes' sides meet on it)
    let k = 1.0 + n[0] * m[0] + n[1] * m[1];
    let corner = [(n[0] + m[0]) / k, (n[1] + m[1]) / k];
    const STEPS: u32 = 4;
    for s in 0..=STEPS {
        let d = half + 0.5 - s as f32 / STEPS as f32;
        let share = if s == STEPS { 1.0 } else { 1.0 / (STEPS + 1 - s) as f32 };
        let mut mesh = Mesh::default();
        for (v, n) in [(a, n), (b, corner), (c, m)] {
            mesh.vertices.extend([[v[0] + n[0] * d, v[1] + n[1] * d], [v[0] - n[0] * d, v[1] - n[1] * d]]);
        }
        mesh.indices.extend([0, 1, 3, 0, 3, 2, 2, 3, 5, 2, 5, 4]);
        solid(out, mesh, colour, share * alpha);
    }
}

/// A red cross corner to corner in a swatch's box, its lines' edges smooth (each fading over a pixel in fine steps).
fn cross_out(out: &mut Vec<Command>, sw: RectF, px: f32, alpha: f32) {
    let (w, h) = (sw.width(), sw.height());
    let long = (w * w + h * h).sqrt().max(1.0);
    let half = (h * 0.075).max(px);
    const STEPS: u32 = 4;
    for s in 0..=STEPS {
        // (a line this much to each side of the diagonal, cut to the box: its share so those over each other fade
        // evenly)
        let d = half + 0.5 - s as f32 / STEPS as f32;
        let (tx, ty) = ((d * long / h).min(w), (d * long / w).min(h));
        let a = if s == STEPS { 1.0 } else { 1.0 / (STEPS + 1 - s) as f32 };
        for flip in [false, true] {
            let x = |v: f32| if flip { sw.x1 - v } else { sw.x0 + v };
            let mut m = Mesh::default();
            m.vertices.extend([
                [x(0.0), sw.y0],
                [x(tx), sw.y0],
                [x(w), sw.y1 - ty],
                [x(w), sw.y1],
                [x(w - tx), sw.y1],
                [x(0.0), sw.y0 + ty],
            ]);
            m.indices.extend([0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5]);
            solid(out, m, NO_COLOUR_CROSS, a * alpha);
        }
    }
}

/// The colour wheel's ring: a dark gap round its edge, then a fine line; the keys on it (`lit`), the line the
/// drop-downs' highlight's green with a soft glow out from it, breathing; the wheel chosen too (`active`), white and
/// steady.
#[allow(clippy::too_many_arguments)]
fn wheel_ring(out: &mut Vec<Command>, cx: f32, cy: f32, rad: f32, px: f32, alpha: f32, lit: bool, active: bool) {
    let gap = (WHEEL_GAP * px).round().max(1.0);
    // (over the wheel's own edge: a smooth one)
    smooth_ring(out, cx, cy, rad - 1.0, rad + gap, [0.03, 0.06, 0.08], alpha);
    if !lit {
        smooth_ring(out, cx, cy, rad + gap, rad + gap + (WHEEL_LINE * px).max(1.0), OPTION_SHOWN_EDGE, alpha);
        return;
    }
    let pulse = if active { 1.0 } else { highlight_pulse() };
    let r1 = rad + gap + (WHEEL_LIT_LINE * px).max(2.0);
    const GLOW_STEPS: u32 = 16;
    let reach = SOLID_GLOW * px.max(1.0);
    let circle = |r: f32| -> Vec<[f32; 2]> {
        (0..360)
            .map(|k| {
                let t = k as f32 / 360.0 * std::f32::consts::TAU;
                [cx + t.cos() * r, cy + t.sin() * r]
            })
            .collect()
    };
    for i in 0..GLOW_STEPS {
        let (f, g) = (i as f32 / GLOW_STEPS as f32, (i + 1) as f32 / GLOW_STEPS as f32);
        let m = band(&circle(r1 + reach * f), &circle(r1 + reach * g));
        solid(out, m, CARD_GLOW, 0.4 * glow_falloff((f + g) * 0.5) * alpha * pulse);
    }
    let colour = if active { [1.0, 1.0, 1.0] } else { HIGHLIGHT_INK };
    smooth_ring(out, cx, cy, rad + gap, r1, colour, alpha * pulse);
}

/// A drop-down's highlighted row: lit, a soft glow inside along its edges and its line round it, its glow out past it
/// (as the slots' highlight, softer), pulsing.
fn highlight_row(out: &mut Vec<Command>, row: RectF, alpha: f32) {
    if alpha <= 0.0 {
        return;
    }
    let pulse = highlight_pulse();
    let mut m = Mesh::default();
    quad(&mut m, [row.x0, row.y0, row.x1, row.y1]);
    solid(out, m, OPTION_LIT_FILL, alpha);
    // (inside: a light from its edges in, fading smoothly towards its middle (one gradient each way))
    let reach = (row.height() * 0.45).min(row.width() * 0.45);
    let inner = [
        ([row.x0, row.y0, row.x1, row.y0 + reach], [0.0f32, 1.0f32], [(row.x0 + row.x1) * 0.5, row.y0]),
        ([row.x0, row.y1 - reach, row.x1, row.y1], [0.0, -1.0], [(row.x0 + row.x1) * 0.5, row.y1]),
    ];
    let stops: Vec<(f32, [f32; 4])> = (0..=12)
        .map(|i| {
            let x = i as f32 / 12.0;
            (x, [OPTION_LIT_EDGE[0], OPTION_LIT_EDGE[1], OPTION_LIT_EDGE[2], 0.35 * alpha * pulse * glow_falloff(x)])
        })
        .collect();
    for (q, u, at) in inner {
        let mut m = Mesh::default();
        quad(&mut m, q);
        let k = reach / 32768.0;
        let (mx, my) = (at[0] + u[0] * reach * 0.5, at[1] + u[1] * reach * 0.5);
        let matrix = Mat2d { a: u[0] * k, b: u[1] * k, c: -u[1] * k, d: u[0] * k, tx: mx, ty: my };
        gradient_mesh(out, m, shape::GradientKind::Linear, matrix, stops.clone());
    }
    let line = 2.0;
    let glow = (HIGHLIGHT_REACH * 0.75).round();
    let ring = highlight_stops(
        OPTION_LIT_EDGE,
        alpha * (0.75 + 0.25 * pulse),
        OPTION_LIT_EDGE,
        0.45 * alpha * pulse,
        line,
        glow,
    );
    gradient_ring(out, row, line + glow, &ring);
}

/// The drawings from `from` on cut off at `to`'s edges (theirs in window pixels already, as `quad`'s are).
fn trim_to(out: &mut [Command], from: usize, to: RectF) {
    let cut = |poly: Vec<[f32; 2]>, axis: usize, at: f32, keep_over: bool| -> Vec<[f32; 2]> {
        let inside = |p: &[f32; 2]| if keep_over { p[axis] >= at } else { p[axis] <= at };
        let mut kept = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = &poly[(i + 1) % poly.len()];
            if inside(p) {
                kept.push(*p);
            }
            if inside(p) != inside(q) {
                let t = (at - p[axis]) / (q[axis] - p[axis]);
                kept.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        kept
    };
    for c in &mut out[from..] {
        let Command::Draw(d) = c else { continue };
        let mut m = Mesh::default();
        for t in d.mesh.indices.as_chunks::<3>().0 {
            let mut poly: Vec<[f32; 2]> = t.iter().map(|&i| d.mesh.vertices[i as usize]).collect();
            for (axis, at, over) in [(0, to.x0, true), (0, to.x1, false), (1, to.y0, true), (1, to.y1, false)] {
                if !poly.is_empty() {
                    poly = cut(poly, axis, at, over);
                }
            }
            let base = m.vertices.len() as u32;
            for k in 2..poly.len() as u32 {
                m.indices.extend([base, base + k - 1, base + k]);
            }
            m.vertices.extend(poly);
        }
        d.mesh = Arc::new(m);
    }
}

/// A colour wheel chosen (its keys moving its mark), as its drop-down's `focus` says (0: only highlighted).
pub const WHEEL_ACTIVE: u8 = 30;

/// A rectangle on whole pixels (its edges sharp, not smeared across two).
fn crisp(r: RectF) -> RectF {
    RectF::new(r.x0.round(), r.y0.round(), r.x1.round(), r.y1.round())
}

/// A bar filled smoothly from one colour at its left to another at its right (one gradient, no steps).
fn gradient_bar(out: &mut Vec<Command>, bar: RectF, left: [f32; 3], right: [f32; 3], a: f32) {
    let paint = shape::GradientPaint {
        kind: shape::GradientKind::Linear,
        matrix: Mat2d::translate((bar.x0 + bar.x1) * 0.5, (bar.y0 + bar.y1) * 0.5)
            .mul(&Mat2d::scale(bar.width() / 32768.0, 1.0)),
        spread: 0,
        interpolation: 0,
        stops: vec![(0.0, [left[0], left[1], left[2], a]), (1.0, [right[0], right[1], right[2], a])],
    };
    let mut m = Mesh::default();
    quad(&mut m, [bar.x0, bar.y0, bar.x1, bar.y1]);
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(m),
        paint: Paint::Gradient(Arc::new(paint)),
        transform: Mat2d::IDENTITY,
        cxform: Cxform::IDENTITY,
        blend: BlendMode::Normal,
    }));
}

/// The colour wheel's picture in the library (its id, and what it's known by there).
static WHEEL_PICTURE: std::sync::Mutex<Option<(crate::library::ImageId, usize)>> = std::sync::Mutex::new(None);
/// Its width and height, and the wheel's radius in it (a little room round it, so its edge's colours are whole).
const WHEEL_PICTURE_SIZE: u32 = 768;
const WHEEL_PICTURE_RADIUS: f32 = 376.0;

/// The colour wheel's picture's colours: each hue round it, white at its middle to its full colour at its edge, each
/// pixel its own (no slices to be seen).
fn wheel_pixels() -> Vec<u8> {
    let mid = WHEEL_PICTURE_SIZE as f32 * 0.5;
    let mut rgba = Vec::with_capacity((WHEEL_PICTURE_SIZE * WHEEL_PICTURE_SIZE * 4) as usize);
    for y in 0..WHEEL_PICTURE_SIZE {
        for x in 0..WHEEL_PICTURE_SIZE {
            let (dx, dy) = (x as f32 + 0.5 - mid, y as f32 + 0.5 - mid);
            let hue = (dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0);
            let c = ssx_core::board_glow::from_hsv(hue, (dx.hypot(dy) / WHEEL_PICTURE_RADIUS).min(1.0), 1.0);
            rgba.extend([c[0], c[1], c[2], 255]);
        }
    }
    rgba
}

/// The colour wheel's picture put in the library, if it isn't there.
fn ensure_wheel_picture(lib: &mut Library) {
    let Ok(mut kept) = WHEEL_PICTURE.lock() else { return };
    if kept.is_some_and(|(id, key)| lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key)) {
        return;
    }
    let (width, height) = (WHEEL_PICTURE_SIZE, WHEEL_PICTURE_SIZE);
    let id = lib.insert_image(crate::image::ImageData {
        width,
        height,
        rgba: wheel_pixels(),
        source: "port: the colour wheel".to_string(),
    });
    *kept = Some((id, Arc::as_ptr(&lib.images()[id]) as usize));
}

/// A colour wheel (its picture): its hues round it, white at its middle to each hue's full colour at its edge. Its own
/// edge under its ring's dark gap (`wheel_ring`).
fn hue_wheel(out: &mut Vec<Command>, cx: f32, cy: f32, rad: f32, a: f32) {
    let Some((image, _)) = WHEEL_PICTURE.lock().ok().and_then(|w| *w) else { return };
    let k = rad / WHEEL_PICTURE_RADIUS;
    let half = WHEEL_PICTURE_SIZE as f32 * 0.5 * k;
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(ellipse_fill(cx, cy, rad, rad)),
        paint: Paint::Bitmap {
            bitmap: crate::library::BitmapDef::of_rect(image, [0, 0, WHEEL_PICTURE_SIZE, WHEEL_PICTURE_SIZE]),
            matrix: Mat2d::translate(cx - half, cy - half).mul(&Mat2d::scale(k, k)),
            repeat: false,
            smooth: true,
        },
        transform: Mat2d::IDENTITY,
        cxform: Cxform { mult: [1.0, 1.0, 1.0, a], ..Cxform::IDENTITY },
        blend: BlendMode::Normal,
    }));
}

/// A frame `w` wide just inside a rectangle, `d` in from its edge.
fn inner_ring(r: RectF, d: f32, w: f32) -> Mesh {
    let (a0, b0, a1, b1) = (r.x0 + d, r.y0 + d, r.x1 - d, r.y1 - d);
    let (i0, j0, i1, j1) = (a0 + w, b0 + w, a1 - w, b1 - w);
    let mut mesh = Mesh::default();
    if i1 > i0 && j1 > j0 {
        for q in [[a0, b0, a1, j0], [a0, j1, a1, b1], [a0, j0, i0, j1], [i1, j0, a1, j1]] {
            quad(&mut mesh, q);
        }
    }
    mesh
}

/// The View More box: a plain rectangle in the disc's colour with a plus in it; highlighted, the highlight's green
/// with a light edge and a glow pulsing inside it (`here` is the cell's).
/// The Custom Event Menus mod's shop window: the kind its list shows (0 suits, 1 boards, 2 gear, 3 mods), whether its
/// kinds' buttons have the highlight, and which.
static SHOP_WINDOW: std::sync::Mutex<Option<(i64, bool, i64)>> = std::sync::Mutex::new(None);
/// A list all shown (six by four: the equipment windows' and the shop's) as laid out this frame, in its grid's
/// space: the black panel it's drawn inside, its cells shown (each with its item and where it's drawn), the items
/// gone from the menu's cells drawn where they'd be as they scroll out, and its scroll bar (its track and thumb).
struct ListDraw {
    grid: InstanceId,
    clip: RectF,
    live: Vec<(InstanceId, usize, f32, f32)>,
    ghosts: Vec<(usize, f32, f32)>,
    bar: Option<(RectF, RectF)>,
    /// A picture's width (the grid's).
    icon_w: f32,
    /// The first cell's picture's box, and that cell's place (the grid's): another cell's picture's box from it.
    icon_place: Option<(RectF, f32, f32)>,
}
static LIST_DRAW: std::sync::Mutex<Option<ListDraw>> = std::sync::Mutex::new(None);
/// Its items as last drawn whole (by each one's own key: the window's draws, where they were drawn in the grid's
/// space, when, and the frame), and each of the list's items' key in its order.
#[allow(clippy::type_complexity)]
static LIST_DRAWN: std::sync::LazyLock<
    std::sync::Mutex<HashMap<u64, (Vec<Command>, f32, f32, std::time::Instant, u64)>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));
static LIST_IDS: std::sync::Mutex<Vec<(u64, String)>> = std::sync::Mutex::new(Vec::new());

/// Whether a list's cell shows its item's picture (`icon`: the picture's name): Some(true) if a picture of that name
/// is in it, Some(false) if another's is (and not that one), None if none is yet (loading).
fn cell_shows(lib: &Library, player: &Player, cell: InstanceId, icon: &str) -> Option<bool> {
    if icon.is_empty() {
        return Some(true);
    }
    let mut other = false;
    let mut stack = vec![(cell, 0)];
    while let Some((id, depth)) = stack.pop() {
        let Some(i) = player.get(id) else { continue };
        let path = &lib.movie(i.movie).path;
        if path.to_ascii_lowercase().contains("equipmenticons") || path.contains('~') {
            if ssx_core::icon_studio::icon_name(path) == icon {
                return Some(true);
            }
            other = true;
        }
        if depth < 10 {
            stack.extend(player.children(id).into_iter().map(|(_, c)| (c, depth + 1)));
        }
    }
    if other { Some(false) } else { None }
}
/// A cell's picture's least width drawn whole (window pixels; its bits).
static LIST_MIN_W: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A cell's draws with its item's picture in (a picture as wide as `min_w`, solid): not still loading or fading in.
fn cell_loaded(cmds: &[Command], min_w: f32) -> bool {
    cmds.iter().any(|c| {
        let Command::Draw(d) = c else { return false };
        if !matches!(d.paint, Paint::Bitmap { .. }) || d.cxform.mult[3] < 0.95 {
            return false;
        }
        let mut b = RectF::EMPTY;
        for v in &d.mesh.vertices {
            let (x, y) = d.transform.apply(v[0], v[1]);
            b.add_point(x, y);
        }
        !b.is_empty() && b.width() >= min_w
    })
}
/// Drawing the list inside its panel; drawing one of its cells (kept).
static LIST_MASKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIST_CAPTURING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The first item's picture's box as the list all shown was first laid out (the grid's): kept while it's shown, so
/// what's laid out from it (the shop's buttons, the window's width) stays put as its cells scroll and load.
static LIST_ICON: std::sync::Mutex<Option<(InstanceId, RectF)>> = std::sync::Mutex::new(None);

/// The list's layout as last worked out (its first row's place, its columns' and rows' spacing: the grid's), kept
/// while it's shown: a moment with some of its cells hidden (the menu filling them again as it scrolls) doesn't
/// move it; and its panel and scroll bar, for a moment with none of them shown.
static LIST_GEO: std::sync::Mutex<Option<(InstanceId, [f32; 4])>> = std::sync::Mutex::new(None);
/// The same as last seen with cells shown, whatever the list (for one with none).
static LIST_SEEN: std::sync::Mutex<Option<(InstanceId, [f32; 4])>> = std::sync::Mutex::new(None);
/// Any window's grid as last seen (its first cell's place, its columns' and rows' spacing).
static LIST_SEEN_ANY: std::sync::Mutex<Option<[f32; 4]>> = std::sync::Mutex::new(None);
#[allow(clippy::type_complexity)]
static LIST_LAST: std::sync::Mutex<
    Option<(InstanceId, RectF, Option<(RectF, RectF)>, f32, std::time::Instant, usize)>,
> = std::sync::Mutex::new(None);
/// The frames laid out (an item drawn this frame isn't drawn again as it was).
static LIST_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The items of a list all shown to draw as they were last drawn, where they'd be (the grid's space): those in its
/// rows (and a few rows over and under them as it slides) no cell has drawn this frame.
#[allow(clippy::too_many_arguments)]
fn list_ghosts(
    first: usize,
    columns: usize,
    total: usize,
    [x0, y0, col, row]: [f32; 4],
    off: f32,
    clip: RectF,
) -> Vec<(usize, f32, f32)> {
    let shown_rows = EXPANDED_ROWS as usize;
    let extra = if off != 0.0 { 5 } else { 0 };
    let lo = first.saturating_sub(columns * extra);
    let hi = (first + columns * (shown_rows + extra)).min(total);
    let mut ghosts = Vec::new();
    for item in lo..hi {
        let k = item as i64 - first as i64;
        let (r, cn) = (k.div_euclid(columns as i64), k.rem_euclid(columns as i64));
        let (gx, gy) = (x0 + cn as f32 * col, y0 + r as f32 * row + off);
        if gy + row < clip.y0 || gy > clip.y1 {
            continue;
        }
        ghosts.push((item, gx, gy));
    }
    ghosts
}

/// The list's item a cell shows, and where it's drawn (the grid's space), if it's a cell of the list all shown.
fn list_live_cell(id: InstanceId) -> Option<(usize, f32, f32)> {
    let l = LIST_DRAW.lock().ok()?;
    l.as_ref()?.live.iter().find(|c| c.0 == id).map(|c| (c.1, c.2, c.3))
}

/// The shop window's kinds' buttons as laid out (the gear grid's space; the grid's), and as drawn (window pixels).
static SHOP_BUTTONS: std::sync::Mutex<Option<(InstanceId, Vec<RectF>)>> = std::sync::Mutex::new(None);
static SHOP_BUTTONS_DRAWN: std::sync::Mutex<Vec<RectF>> = std::sync::Mutex::new(Vec::new());
/// How far the shop's list is moved right, room for its kinds' buttons left of it (pixels, the list's parent's): 74 at
/// first, then as its kinds' buttons need (in line with the title, the list a gap right of them). Its bits.
static SHOP_SHIFT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0x4052_8000_0000_0000);

pub fn set_shop_window(shop: Option<(i64, bool, i64)>) {
    if let Ok(mut s) = SHOP_WINDOW.lock() {
        *s = shop;
    }
    if shop.is_none() {
        if let Ok(mut b) = SHOP_BUTTONS.lock() {
            *b = None;
        }
        if let Ok(mut d) = SHOP_BUTTONS_DRAWN.lock() {
            d.clear();
        }
    }
}

fn shop_window() -> Option<(i64, bool, i64)> {
    // (the Enhanced Menus mod's shop window: none without it)
    if !ssx_core::rider_showcase::enabled() {
        return None;
    }
    SHOP_WINDOW.lock().ok().and_then(|s| *s)
}

/// The shop window's kind button under the mouse (its kind), if any.
/// The shop's list's first column's left edge, and its panel's top and bottom (window pixels), as last drawn.
static SHOP_LIST_EDGE: std::sync::Mutex<Option<(f32, f32, f32)>> = std::sync::Mutex::new(None);

/// The Custom Event Menus mod: the mouse on the shop window's black round its kinds' buttons (left of its list's
/// first column, between its top and bottom): no item's (not the list's nearest).
pub fn shop_window_blank_at(at: (f32, f32)) -> bool {
    if shop_window().is_none() {
        return false;
    }
    let Some(stage) = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage)) else { return false };
    let (x, y) = stage.apply(at.0, at.1);
    let Some((left, top, bottom)) = SHOP_LIST_EDGE.lock().ok().and_then(|e| *e) else { return false };
    let Ok(buttons) = SHOP_BUTTONS_DRAWN.lock() else { return false };
    if buttons.is_empty() {
        return false;
    }
    let x0 = buttons.iter().map(|r| r.x0).fold(f32::MAX, f32::min);
    let w = buttons.iter().map(|r| r.width()).fold(0.0, f32::max);
    let y0 = buttons.iter().map(|r| r.y0).fold(top, f32::min);
    let y1 = buttons.iter().map(|r| r.y1).fold(bottom, f32::max);
    x >= x0 - w * 0.5 && x < left - 1.0 && y >= y0 - w * 0.25 && y <= y1 + w * 0.25
}

pub fn shop_window_button_at(at: (f32, f32)) -> Option<usize> {
    shop_window()?;
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    let (x, y) = stage.apply(at.0, at.1);
    SHOP_BUTTONS_DRAWN.lock().ok()?.iter().position(|r| r.contains(x, y))
}

/// The Custom Event Menus mod: a list all shown's scroll bar as drawn (its track and thumb, window pixels), its rows
/// (all, shown) and columns, and when; and the thumb held by the mouse (where on it it was taken: pixels down it).
#[allow(clippy::type_complexity)]
static LIST_BAR: std::sync::Mutex<Option<(RectF, RectF, (usize, usize, usize), std::time::Instant)>> =
    std::sync::Mutex::new(None);
static LIST_BAR_GEO: std::sync::Mutex<Option<(usize, usize, usize)>> = std::sync::Mutex::new(None);
static LIST_BAR_HELD: std::sync::Mutex<Option<f32>> = std::sync::Mutex::new(None);
/// A list all shown's scroll bar's width (the stage's pixels).
const LIST_BAR_WIDTH: f32 = 4.5;
/// How far either side of the bar a press takes it (pixels).
const LIST_BAR_REACH: f32 = 8.0;

fn list_bar_now() -> Option<(RectF, RectF, (usize, usize, usize))> {
    LIST_BAR.lock().ok().and_then(|b| *b).filter(|b| b.3.elapsed().as_secs_f32() < 0.3).map(|b| (b.0, b.1, b.2))
}

fn list_bar_point(at: (f32, f32)) -> Option<(f32, f32)> {
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    Some(stage.apply(at.0, at.1))
}

/// The left button pressed on a list's scroll bar: its thumb taken (pressed on its track off the thumb, the thumb
/// moved there first, taken by its middle). False if not on the bar.
pub fn list_bar_grab(at: (f32, f32)) -> bool {
    let (Some((track, thumb, _)), Some((x, y))) = (list_bar_now(), list_bar_point(at)) else { return false };
    let reach = RectF::new(
        track.x0 - LIST_BAR_REACH,
        track.y0 - LIST_BAR_REACH,
        track.x1 + LIST_BAR_REACH,
        track.y1 + LIST_BAR_REACH,
    );
    if !reach.contains(x, y) {
        return false;
    }
    let grab = if y >= thumb.y0 && y <= thumb.y1 { y - thumb.y0 } else { thumb.height() * 0.5 };
    if let Ok(mut h) = LIST_BAR_HELD.lock() {
        *h = Some(grab);
    }
    list_bar_drag(at);
    true
}

/// Whether a list's scroll bar is held by the mouse.
pub fn list_bar_held() -> bool {
    LIST_BAR_HELD.lock().ok().is_some_and(|h| h.is_some())
}

/// The scroll bar's thumb let go.
pub fn list_bar_release() {
    if let Ok(mut h) = LIST_BAR_HELD.lock() {
        *h = None;
    }
}

/// The scroll bar's thumb dragged to the mouse: the list scrolled to the rows it stands for (the highlighted item left
/// where it is, as the right stick scrolls it).
pub fn list_bar_drag(at: (f32, f32)) {
    let Some(grab) = LIST_BAR_HELD.lock().ok().and_then(|h| *h) else { return };
    let (Some((track, thumb, (all, shown, columns))), Some((_, y))) = (list_bar_now(), list_bar_point(at)) else {
        return;
    };
    let room = (track.height() - thumb.height()).max(1.0);
    let frac = ((y - grab - track.y0) / room).clamp(0.0, 1.0);
    let last = all.saturating_sub(shown) as f32;
    let want = (frac * last).round() as i32;
    let now = (GEAR_FIRST.load(std::sync::atomic::Ordering::Relaxed) / columns) as i32
        + GEAR_VIEW_ROWS.load(std::sync::atomic::Ordering::Relaxed);
    if want != now {
        gear_view_scroll(want - now);
    }
}

/// The Custom Event Menus mod: a drop-down over an item in the shop (a suit's or board's perks, its rows, a colour
/// window): its item (the list's), its title and what's at the title's right each row's name
/// and value, and the one highlighted.
#[derive(Clone)]
pub struct PerkBox {
    pub item: usize,
    pub title: String,
    pub step: String,
    pub rows: Vec<(String, String)>,
    pub cursor: usize,
    /// Its button hints where the keys are, and the widest it has wherever they are: the guide's laid out for those.
    pub hints: Vec<PerkHint>,
    pub hints_most: Vec<PerkHint>,
    /// The keys in it (one of two side by side they aren't in: its guide dimmed).
    pub front: bool,
    /// A custom suit's (its rows, its colour windows, its perks): all sized so that the tallest has its top at the item's.
    pub suit: bool,
    /// What the lists its rows open at its right have in them (a board's types and perks): room for them, and for its
    /// colour window, kept there.
    pub opens: Vec<String>,
}
/// The drop-downs shown: the rows', then the colour window's, at its right (`PERK_WINDOW_FRONT`, the keys in that).
static PERK_MENU: std::sync::Mutex<[Option<PerkBox>; 2]> = std::sync::Mutex::new([None, None]);
static PERK_WINDOW_FRONT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What's kept of each drop-down as it was last drawn.
struct PerkDrawn {
    /// Its rows (window pixels), and the whole of it.
    rows: Vec<RectF>,
    whole: Option<RectF>,
    /// Its rows' swatches (a row of them: a custom suit's piece's parts): each one's row, its place in the row, and
    /// where (window pixels).
    swatches: Vec<(usize, usize, RectF)>,
    /// Its guide's buttons, each with its word (window pixels), while the keys are in it.
    hints: Vec<(HintIcon, RectF)>,
    /// When it opened (it opens growing out of the item).
    opened: Option<std::time::Instant>,
    /// Its highlighted row's place (its top, window pixels), the drop-down it's in (its title, its rows), and when:
    /// the highlight slides to the row the keys move to, not jumping.
    lit_at: Option<(f32, String, usize, std::time::Instant)>,
    /// A long one (more rows than fit in the window): its first row shown (it scrolls with its highlight).
    first: usize,
}

impl PerkDrawn {
    const NONE: Self = Self {
        rows: Vec::new(),
        whole: None,
        swatches: Vec::new(),
        hints: Vec::new(),
        opened: None,
        lit_at: None,
        first: 0,
    };
}

static PERK_DRAWN: std::sync::Mutex<[PerkDrawn; 2]> = std::sync::Mutex::new([PerkDrawn::NONE, PerkDrawn::NONE]);
/// The menus' own fonts (those text fields drew with, the first few): the drop-down's text in the first, a letter it
/// hasn't (the credits' symbol, say) in the next that has it.
static PERK_FONT: std::sync::Mutex<Vec<Arc<Font>>> = std::sync::Mutex::new(Vec::new());
/// How many of them kept, at most.
const PERK_FONTS: usize = 12;
static PERK_FONT_SET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The colour window's Glow switch: how far across its knob is (0 off, 1 on) and when it was last drawn. It slides
/// across in GLOW_SWITCH_SECS as it's switched (the mods' switches' time); drawn again after a while (the window
/// opened again), it's straight where it belongs.
static GLOW_SWITCH_SLIDE: std::sync::Mutex<Option<(f32, std::time::Instant)>> = std::sync::Mutex::new(None);
const GLOW_SWITCH_SECS: f32 = 0.12;

/// A row of the drop-down that's the Glow switch (its value On or Off): whether it's on.
fn glow_toggle(name: &str, value: &str) -> Option<bool> {
    match (name, value) {
        ("Glow", "On") => Some(true),
        ("Glow", "Off") => Some(false),
        _ => None,
    }
}

/// The Glow switch's width in a row `row_h` tall (twice its height).
fn glow_switch_w(row_h: f32) -> f32 {
    (row_h * 0.56).round() * 2.0
}

/// The Glow switch's on green (the mods' menus' switches': brighter than the highlight's lit edge) and its glow's.
const SWITCH_ON: [f32; 3] = [0x74 as f32 / 255.0, 0xE6 as f32 / 255.0, 0xB4 as f32 / 255.0];
const SWITCH_GLOW_RGB: [f32; 3] = [0x80 as f32 / 255.0, 1.0, 0xC8 as f32 / 255.0];
/// The glow's picture: the track (2 by 1) blurred, `SWITCH_GLOW_REACH` of its height round it each way; its pixels.
const SWITCH_GLOW_REACH: f32 = 0.75;
const SWITCH_GLOW_PX: (u32, u32) = (224, 160);
/// The glow's picture in the library (and the picture it was).
static SWITCH_GLOW: std::sync::Mutex<Option<(crate::library::ImageId, usize)>> = std::sync::Mutex::new(None);

fn switch_glow_image(lib: &Library) -> Option<crate::library::ImageId> {
    let (id, key) = SWITCH_GLOW.lock().ok().and_then(|s| *s)?;
    lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key).then_some(id)
}

/// The switch's glow (white, its alpha the light): the track (64 by 128 of its pixels, in its middle) blurred (a
/// Gaussian), as the mods' menus' `switch_glow.png`.
fn switch_glow_picture() -> crate::image::ImageData {
    let (w, h) = SWITCH_GLOW_PX;
    let (tw, th) = (128i32, 64i32);
    let (x0, y0) = ((w as i32 - tw) / 2, (h as i32 - th) / 2);
    let sigma = th as f32 * 0.26;
    let radius = (sigma * 3.0).ceil() as i32;
    let kernel: Vec<f32> = {
        let k: Vec<f32> = (-radius..=radius).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f32 = k.iter().sum();
        k.into_iter().map(|v| v / sum).collect()
    };
    // (the box's blur is its two sides' blurs multiplied: across, then down)
    let along = |n: u32, from: i32, len: i32| -> Vec<f32> {
        (0..n as i32)
            .map(|p| {
                kernel
                    .iter()
                    .enumerate()
                    .filter(|&(k, _)| (from..from + len).contains(&(p + k as i32 - radius)))
                    .map(|(_, v)| v)
                    .sum()
            })
            .collect()
    };
    let (gx, gy) = (along(w, x0, tw), along(h, y0, th));
    let mut rgba = vec![255u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let a = (gx[x] * gy[y] * 1.9).clamp(0.0, 1.0).powf(1.15);
            rgba[(y * w as usize + x) * 4 + 3] = (a * 255.0).round() as u8;
        }
    }
    crate::image::ImageData { width: w, height: h, rgba, source: "port: switch glow".into() }
}

/// The Glow switch at the right of its row (`pad` in), as the mods' menus' switches look: on, a bright green with a
/// black knob at its right and a soft green glow round it; off, dark, its knob at its left; edged light blue either
/// way; its knob the same size either way. It slides across as it's switched, the glow fading in and out with it.
fn draw_glow_switch(out: &mut Vec<Command>, row: RectF, pad: f32, on: bool, alpha: f32) {
    let h = (row.height() * 0.56).round();
    let (x1, y0) = (row.x1 - pad, (row.y0 + (row.height() - h) * 0.5).round());
    let track = RectF::new(x1 - glow_switch_w(row.height()), y0, x1, y0 + h);
    let t = glow_switch_slide(on);
    if t > 0.0
        && let Some(glow) = SWITCH_GLOW.lock().ok().and_then(|g| *g).map(|g| g.0)
    {
        let r = h * SWITCH_GLOW_REACH;
        let (pw, ph) = SWITCH_GLOW_PX;
        let to = [track.x0 - r, track.y0 - r, track.x1 + r, track.y1 + r];
        let matrix =
            Mat2d::translate(to[0], to[1]).mul(&Mat2d::scale((to[2] - to[0]) / pw as f32, (to[3] - to[1]) / ph as f32));
        let mesh = Mesh {
            vertices: vec![[to[0], to[1]], [to[2], to[1]], [to[2], to[3]], [to[0], to[3]]],
            indices: vec![0, 1, 2, 0, 2, 3],
            paint: Vec::new(),
        };
        let c = SWITCH_GLOW_RGB;
        out.push(Command::Draw(DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Bitmap {
                bitmap: crate::library::BitmapDef::of_rect(glow, [0, 0, pw, ph]),
                matrix,
                repeat: false,
                smooth: true,
            },
            transform: Mat2d::IDENTITY,
            cxform: Cxform { mult: [c[0], c[1], c[2], t * alpha], add: [0.0; 4] },
            blend: BlendMode::Normal,
        }));
    }
    let mut m = Mesh::default();
    quad(&mut m, [track.x0, track.y0, track.x1, track.y1]);
    solid(out, m, if on { SWITCH_ON } else { OPTION_FILL }, alpha);
    let edge = (h * 0.08).round().max(1.0);
    solid(out, inner_ring(track, 0.0, edge), OPTION_SHOWN_INK, alpha);
    // (the knob the same size on and off)
    let inset = (h * 0.15).round().max(2.0);
    let d = h - inset * 2.0;
    // (its middle from h/2 in from the left end to h/2 in from the right)
    let kx = track.x0 + h * 0.5 + (track.width() - h) * t - d * 0.5;
    let mut k = Mesh::default();
    quad(&mut k, [kx, y0 + inset, kx + d, y0 + inset + d]);
    solid(out, k, if on { [0.05, 0.08, 0.1] } else { OPTION_SHOWN_INK }, alpha);
}

fn glow_switch_slide(on: bool) -> f32 {
    let target = if on { 1.0 } else { 0.0 };
    let now = std::time::Instant::now();
    let Ok(mut s) = GLOW_SWITCH_SLIDE.lock() else { return target };
    let t = match *s {
        Some((t, at)) if now.duration_since(at).as_secs_f32() < 0.25 => {
            let step = now.duration_since(at).as_secs_f32() / GLOW_SWITCH_SECS;
            if t < target { (t + step).min(target) } else { (t - step).max(target) }
        }
        _ => target,
    };
    *s = Some((t, now));
    t
}
/// A controller's button in a drop-down's hints (its place in `HINT_ICON_NAMES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintIcon {
    A,
    B,
    X,
    Y,
    Dpad,
    DpadAcross,
    Lb,
    Rb,
}

/// The hints' buttons' pictures: the Xbox's, then the PlayStation's, as `HintIcon` has them.
const HINT_ICON_NAMES: [&str; 16] = [
    "button_xbox_a",
    "button_xbox_b",
    "button_xbox_x",
    "button_xbox_y",
    "button_xbox_dpad",
    "button_xbox_dpad_horizontal",
    "button_xbox_lb",
    "button_xbox_rb",
    "button_ps3_x",
    "button_ps3_circle",
    "button_ps3_square",
    "button_ps3_triangle",
    "button_ps3_dpad",
    "button_ps3_dpad_horizontal",
    "button_ps3_l1",
    "button_ps3_r1",
];
static HINT_ICONS: std::sync::Mutex<Vec<(crate::library::ImageId, usize)>> = std::sync::Mutex::new(Vec::new());

/// The hints' buttons' pictures put in the library, if they aren't there.
fn ensure_hint_icons(lib: &mut Library) {
    let Ok(mut kept) = HINT_ICONS.lock() else { return };
    if kept.len() == HINT_ICON_NAMES.len()
        && kept.iter().all(|&(id, key)| lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key))
    {
        return;
    }
    kept.clear();
    for name in HINT_ICON_NAMES {
        let Some(img) = zacksly_icon(name) else { return };
        // (about twice as big as it's drawn: smooth, not jagged)
        let img = resized(&img, (img.width / 2).max(1), (img.height / 2).max(1));
        let id = lib.insert_image(img);
        kept.push((id, Arc::as_ptr(&lib.images()[id]) as usize));
    }
}

/// One of a drop-down's hints: the buttons' pictures, and what they do.
pub type PerkHint = (&'static [HintIcon], &'static str);

/// The drop-downs' coloured rows: their box, their words, highlighted and not, and their highlight's box and edge.
struct RowLook {
    fill: [f32; 3],
    ink: [f32; 3],
    lit_ink: [f32; 3],
    lit_fill: [f32; 3],
    lit_edge: [f32; 3],
}
/// Purchase: green, as the screen's own "(A) Purchase".
const BUY_ROW: RowLook = RowLook {
    fill: [0.03, 0.22, 0.13],
    ink: [0.42, 0.86, 0.60],
    lit_ink: [0.90, 1.0, 0.94],
    lit_fill: [0.05, 0.43, 0.24],
    lit_edge: [0.22, 1.0, 0.55],
};
/// A part of a row's highlight in its own colours: its box's fill, else its edge's and glow's.
fn row_tint(d: &mut DrawItem, look: &RowLook) {
    match &mut d.paint {
        Paint::Solid(c) => *c = [look.lit_fill[0], look.lit_fill[1], look.lit_fill[2], c[3]],
        Paint::Gradient(g) => {
            let mut n = (**g).clone();
            for s in &mut n.stops {
                s.1 = [look.lit_edge[0], look.lit_edge[1], look.lit_edge[2], s.1[3]];
            }
            *g = Arc::new(n);
        }
        _ => {}
    }
}

/// The drop-down's glow colour wheel, when it's that: its colour's hue and saturation (0 to 1); and where it was drawn
/// (its middle and radius, window pixels).
static COLOUR_WHEEL: std::sync::Mutex<Option<(f32, f32, f32, u8)>> = std::sync::Mutex::new(None);
static WHEEL_DRAWN: std::sync::Mutex<Option<(f32, f32, f32)>> = std::sync::Mutex::new(None);
/// Its brightness slider (under the wheel) as drawn (window pixels).
static SLIDER_DRAWN: std::sync::Mutex<Option<RectF>> = std::sync::Mutex::new(None);
/// A piece's colour's finish (its gloss, -1 glossy to 1 matte; its metal, 0 to 1): its sliders shown under the
/// brightness's while it's set.
static FINISH_SLIDERS: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);
/// Those sliders as drawn (the gloss's, the metal's; window pixels).
static FINISH_DRAWN: std::sync::Mutex<[Option<RectF>; 2]> = std::sync::Mutex::new([None, None]);

pub fn set_finish_sliders(finish: Option<(f32, f32)>) {
    if let Ok(mut f) = FINISH_SLIDERS.lock() {
        *f = finish;
    }
}

/// The finish's slider under the mouse (20 the gloss's, 21 the metal's) and its place on it (0 its left end, 1 its
/// right); `held` (the one pressed on, the left button held since): it, wherever the mouse is across.
pub fn finish_slider_at(at: (f32, f32), held: Option<u8>) -> Option<(u8, f32)> {
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    let (x, y) = stage.apply(at.0, at.1);
    let drawn = *FINISH_DRAWN.lock().ok()?;
    for (k, r) in drawn.iter().enumerate() {
        let Some(r) = *r else { continue };
        let which = 20 + k as u8;
        let reach = r.height() * 0.6;
        let near = x >= r.x0 - reach && x <= r.x1 + reach && y >= r.y0 - reach && y <= r.y1 + reach;
        if r.width() > 1.0 && (held == Some(which) || (held.is_none() && near)) {
            return Some((which, ((x - r.x0) / r.width()).clamp(0.0, 1.0)));
        }
    }
    None
}
/// The recent colours' swatches (under the wheel) as drawn (window pixels).
static RECENT_DRAWN: std::sync::Mutex<Vec<RectF>> = std::sync::Mutex::new(Vec::new());

/// A piece's colour as it was when its wheel opened, if it's been changed since: shown beside the one picked.
static COLOUR_WAS: std::sync::Mutex<Option<[u8; 3]>> = std::sync::Mutex::new(None);

pub fn set_colour_was(c: Option<[u8; 3]>) {
    if let Ok(mut w) = COLOUR_WAS.lock() {
        *w = c;
    }
}

/// The recent colour under the mouse (which), if any.
pub fn colour_recent_at(at: (f32, f32)) -> Option<usize> {
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    let (x, y) = stage.apply(at.0, at.1);
    RECENT_DRAWN.lock().ok()?.iter().position(|r| r.contains(x, y))
}

/// The wheel's hue, saturation and strength, and the part the keys and pad are on (0 the wheel, 1 the slider, 2 the
/// rows: that one edged).
pub fn set_colour_wheel(wheel: Option<(f32, f32, f32, u8)>) {
    if wheel.is_none() {
        if let Ok(mut d) = WHEEL_DRAWN.lock() {
            *d = None;
        }
        if let Ok(mut d) = SLIDER_DRAWN.lock() {
            *d = None;
        }
        if let Ok(mut d) = RECENT_DRAWN.lock() {
            d.clear();
        }
        if let Ok(mut d) = FINISH_DRAWN.lock() {
            *d = [None, None];
        }
    }
    if let Ok(mut w) = COLOUR_WHEEL.lock() {
        *w = wheel;
    }
}

/// The colour on the wheel under the mouse (its hue and saturation), if it's on it (or just off its edge: its edge's).
pub fn colour_wheel_at(at: (f32, f32)) -> Option<(f32, f32)> {
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    let (x, y) = stage.apply(at.0, at.1);
    let (cx, cy, radius) = WHEEL_DRAWN.lock().ok().and_then(|d| *d)?;
    let (dx, dy) = (x - cx, y - cy);
    let dist = (dx * dx + dy * dy).sqrt();
    if radius <= 1.0 || dist > radius * 1.12 {
        return None;
    }
    let hue = (dy.atan2(dx) / std::f32::consts::TAU).rem_euclid(1.0);
    Some((hue, (dist / radius).min(1.0)))
}

/// The brightness slider's place under the mouse (0 its left end, 1 its right), if it's on it (or by it: `held`, the
/// left button held since it was pressed on it, anywhere across).
pub fn colour_slider_at(at: (f32, f32), held: bool) -> Option<f32> {
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    let (x, y) = stage.apply(at.0, at.1);
    let r = SLIDER_DRAWN.lock().ok().and_then(|d| *d)?;
    let reach = r.height() * 0.6;
    let near = x >= r.x0 - reach && x <= r.x1 + reach && y >= r.y0 - reach && y <= r.y1 + reach;
    if r.width() <= 1.0 || !(near || held) {
        return None;
    }
    Some(((x - r.x0) / r.width()).clamp(0.0, 1.0))
}

/// A colour wheel's colour (its hue and saturation, full brightness) as drawn (0 to 1).
fn wheel_rgb(hue: f32, sat: f32) -> [f32; 3] {
    let c = ssx_core::board_glow::from_hsv(hue, sat, 1.0);
    [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0]
}

/// The drop-downs shown (the rows', the colour window beside them); `window`: the keys in the second.
pub fn set_perk_menu(menus: [Option<PerkBox>; 2], window: bool) {
    let (Ok(mut now), Ok(mut drawn)) = (PERK_MENU.lock(), PERK_DRAWN.lock()) else { return };
    for ((m, d), menu) in now.iter_mut().zip(drawn.iter_mut()).zip(menus) {
        match (m.as_ref(), menu.as_ref()) {
            (_, None) => *d = PerkDrawn::NONE,
            (Some(a), Some(b)) if a.title == b.title && a.rows.len() == b.rows.len() => {}
            // (another drop-down (another title, or other rows): from its top)
            _ => d.first = 0,
        }
        *m = menu;
    }
    PERK_WINDOW_FRONT.store(window, std::sync::atomic::Ordering::Relaxed);
}

/// The highlight moved by the mouse: straight on its row, not slid there (as the keys' is).
pub fn perk_highlight_snap() {
    if let Ok(mut d) = PERK_DRAWN.lock() {
        for d in d.iter_mut() {
            d.lit_at = None;
        }
    }
}

pub fn clear_perk_menu() {
    ssx_core::rider_showcase::set_big_preview(None);
    set_perk_menu([None, None], false);
}

/// The menus' own fonts' text fields' fonts offered for the drop-downs.
fn perk_font_offer(font: &Arc<Font>) {
    if font.layout.is_none() || font.glyphs.is_empty() {
        return;
    }
    if let Ok(mut f) = PERK_FONT.lock() {
        if f.iter().any(|k| Arc::ptr_eq(k, font)) {
            return;
        }
        // (the first kept has the letters and numbers the drop-down's rows need; others, kept after it)
        let full = "Nopekr0123456789,".chars().all(|c| crate::text::glyph_index(font, c).is_some());
        if full
            && !f.first().is_some_and(|k| "Nopekr0123456789,".chars().all(|c| crate::text::glyph_index(k, c).is_some()))
        {
            f.insert(0, font.clone());
        } else {
            f.push(font.clone());
        }
        if f.len() >= PERK_FONTS {
            PERK_FONT_SET.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// The drop-down's fonts: each letter drawn in the first that has it.
struct PerkFonts(Vec<Arc<Font>>);

impl PerkFonts {
    fn glyph(&self, c: char) -> Option<(&Arc<Font>, usize)> {
        self.0.iter().find_map(|f| crate::text::glyph_index(f, c).map(|g| (f, g)))
    }

    /// A letter's advance at a size (pixels): a space's if none has it.
    fn advance(&self, c: char, size: f32) -> f32 {
        match self.glyph(c).or_else(|| self.glyph(' ')) {
            Some((f, g)) => {
                let k = size / crate::text::em_units(f);
                f.layout.as_ref().and_then(|l| l.advances.get(g)).map_or(size * 0.5, |&a| f32::from(a) * k)
            }
            None => size * 0.5,
        }
    }
}

/// What's under the mouse in the drop-down the keys are in (`beside`: in the other one, at its side).
fn perk_drawn_at<T>(at: (f32, f32), beside: bool, find: impl Fn(&PerkDrawn, f32, f32) -> Option<T>) -> Option<T> {
    let stage = POINTER_MAP.lock().ok().and_then(|m| m.as_ref().map(|m| m.stage))?;
    let (x, y) = stage.apply(at.0, at.1);
    let which = PERK_WINDOW_FRONT.load(std::sync::atomic::Ordering::Relaxed) != beside;
    find(&PERK_DRAWN.lock().ok()?[usize::from(which)], x, y)
}

/// The drop-down's row under the mouse (which), if any.
pub fn perk_menu_row_at(at: (f32, f32), beside: bool) -> Option<usize> {
    perk_drawn_at(at, beside, |d, x, y| d.rows.iter().position(|r| r.contains(x, y)))
}

/// The drop-down's swatch under the mouse (its row, its place in the row), if any.
pub fn perk_menu_swatch_at(at: (f32, f32), beside: bool) -> Option<(usize, usize)> {
    perk_drawn_at(at, beside, |d, x, y| d.swatches.iter().find(|s| s.2.contains(x, y)).map(|s| (s.0, s.1)))
}

/// The button of the drop-down's guide under the mouse (its picture or its word), if any.
pub fn perk_menu_hint_at(at: (f32, f32)) -> Option<HintIcon> {
    perk_drawn_at(at, false, |d, x, y| d.hints.iter().find(|h| h.1.contains(x, y)).map(|h| h.0))
}

/// Whether the mouse is over the drop-down (a row of it or not).
pub fn perk_menu_over(at: (f32, f32), beside: bool) -> bool {
    perk_drawn_at(at, beside, |d, x, y| d.whole.filter(|r| r.contains(x, y))).is_some()
}

/// A line of text's width in the font at a size (pixels).
fn perk_text_width(fonts: &PerkFonts, text: &str, size: f32) -> f32 {
    text.chars().map(|c| fonts.advance(c, size)).sum()
}

/// The drop-down's text: its name shortened (an ellipsis) to fit a width.
fn perk_fit(font: &PerkFonts, text: &str, size: f32, room: f32) -> String {
    if perk_text_width(font, text, size) <= room {
        return text.to_string();
    }
    let mut t: Vec<char> = text.chars().collect();
    while !t.is_empty() {
        t.pop();
        let s: String = t.iter().collect::<String>().trim_end().to_string() + "...";
        if perk_text_width(font, &s, size) <= room {
            return s;
        }
    }
    String::new()
}

/// What the drop-down's rows' text is laid out with: how big, given the item's picture's height (pixels).
const PERK_TEXT: f32 = 0.34;
/// A row's height (the text's size).
const PERK_ROW: f32 = 1.9;
/// A custom suit's colour window's height (the text's size), a little room under it too.
const SUIT_WINDOW_TALL: f32 = 31.0;
/// The middle of the menus' font's numbers over their baseline (the text's size).
const PLUS_MIDDLE: f32 = 0.37;

impl Renderer {
    /// The shop's perks' drop-down, over its list (`grid`, its grid; `here`, the grid's): under the item it's for (over
    /// it if there isn't room under it in the list's panel), as wide as its rows need; each row a perk's name and its
    /// price, the highlighted one lit as the equipment screen's options are.
    /// The colour window beside a custom suit's (or board's) rows, at their right.
    fn draw_perk_menu(&mut self, lib: &Library, grid: InstanceId, here: &Inherited) {
        let menus = PERK_MENU.lock().map(|m| m.clone()).unwrap_or_default();
        self.perk_overlay.clear();
        let mut beside = None;
        for (which, menu) in menus.into_iter().enumerate() {
            if let Some(menu) = menu {
                beside = self.draw_perk_box(lib, grid, here, which, menu, beside);
            }
        }
    }

    /// One of them (`which`), beside the item or beside the one before it (`beside`, where that is); where it is.
    fn draw_perk_box(
        &mut self,
        lib: &Library,
        grid: InstanceId,
        here: &Inherited,
        which: usize,
        menu: PerkBox,
        beside: Option<RectF>,
    ) -> Option<RectF> {
        let PerkBox { item, title, step, rows, cursor, hints, hints_most, front, suit, opens } = menu;
        if rows.is_empty() {
            return None;
        }
        let (clip, place, icon) = LIST_DRAW.lock().ok().and_then(|l| {
            let l = l.as_ref().filter(|l| l.grid == grid)?;
            let at = l
                .live
                .iter()
                .find(|c| c.1 == item)
                .map(|c| (c.2, c.3))
                .or_else(|| l.ghosts.iter().find(|g| g.0 == item).map(|g| (g.1, g.2)))?;
            Some((l.clip, at, l.icon_place?))
        })?;
        let mut kept = PERK_FONT.lock().map(|f| f.clone()).unwrap_or_default();
        kept.extend(lib.fallback_fonts().iter().cloned());
        let font = kept.first().cloned()?;
        let fonts = PerkFonts(kept);
        let (rel, ox, oy) = icon;
        let cell =
            RectF::new(rel.x0 + place.0 - ox, rel.y0 + place.1 - oy, rel.x1 + place.0 - ox, rel.y1 + place.1 - oy)
                .transform(&here.xf);
        let panel = clip.transform(&here.xf);
        // (all of it in the window, not just the list's panel: wide enough for its whole text (drawn over everything,
        // after the menus))
        let (vw, vh) = FRAME_SIZE.lock().ok().and_then(|f| *f).unwrap_or((panel.x1 + 4.0, panel.y1 + 4.0));
        let panel = RectF::new(3.0, 3.0, (vw - 3.0).max(4.0), (vh - 3.0).max(4.0));
        if cell.is_empty() || panel.is_empty() {
            return None;
        }
        let alpha = here.cx.mult[3].clamp(0.0, 1.0);
        // (opening: grown out of the item, quickly)
        let now = std::time::Instant::now();
        let opened = match PERK_DRAWN.lock() {
            Ok(mut d) => *d[which].opened.get_or_insert(now),
            Err(_) => now,
        };
        let t = (now.duration_since(opened).as_secs_f32() / 0.12).clamp(0.0, 1.0);
        let grow = 1.0 - (1.0 - t) * (1.0 - t);
        let size = (cell.height() * PERK_TEXT).clamp(17.0, 38.0);
        // (a custom suit's drop-downs: smaller if its colour window, the tallest, wouldn't fit from the item's top down)
        let size = if suit { size.min((panel.y1 - cell.y0) / SUIT_WINDOW_TALL).max(10.0) } else { size };
        let row_h = (size * PERK_ROW).round();
        let pad = (size * 0.75).round();
        let gap = (size * 1.4).round();
        let name_w = rows.iter().map(|r| perk_text_width(&fonts, &r.0, size)).fold(0.0f32, f32::max);
        // (a value that's a glow's swatch (a board's Glow row): a swatch's width, not its text's)
        // (or a row of them (a custom suit's piece: each part of its design's colour), the one marked `\u{2}` the
        // one the keys are on)
        // (each `rrggbbll`, and its glow's colour (`rrggbb`) after it when that's another than its own)
        // (`none` instead: no colour picked yet, its swatch crossed out)
        #[allow(clippy::type_complexity)]
        let swatches_of = |v: &str| -> Option<(Vec<(Option<ssx_core::board_glow::Glow>, [u8; 3])>, Option<usize>)> {
            if !v.starts_with(['\u{1}', '\u{2}']) {
                return None;
            }
            let mut out = Vec::new();
            let mut marked = None;
            let mut rest = v;
            while let Some(c) = rest.chars().next() {
                if c != '\u{1}' && c != '\u{2}' {
                    return None;
                }
                if c == '\u{2}' {
                    marked = Some(out.len());
                }
                let body = &rest[c.len_utf8()..];
                let end = body.find(['\u{1}', '\u{2}']).unwrap_or(body.len());
                rest = &body[end..];
                if &body[..end] == "none" {
                    out.push((None, [0; 3]));
                    continue;
                }
                let (own, glow) = body[..end].split_at_checked(8).unwrap_or((&body[..end], ""));
                let own = ssx_core::board_glow::parse_hex(own)?;
                let glow = ssx_core::board_glow::parse_hex(glow).unwrap_or(own);
                out.push((Some(own), [glow[0], glow[1], glow[2]]));
            }
            (!out.is_empty()).then_some((out, marked))
        };
        let side_of = (size * PERK_ROW) * 0.62;
        let swatch_room = side_of * 1.6;
        // (each the size of one: side by side, a little room between)
        let swatches_room = |n: usize| n.max(1) as f32 * swatch_room + n.saturating_sub(1) as f32 * side_of * 0.35;
        let tick_w = (size * 0.85).round();
        let price_w = rows
            .iter()
            .map(|r| match swatches_of(&r.1) {
                Some((g, _)) => swatches_room(g.len()),
                // (a Glow row's On / Off: its switch)
                None if glow_toggle(&r.0, &r.1).is_some() => glow_switch_w((size * PERK_ROW).round()),
                None if r.1 == PICKED => tick_w,
                None => perk_text_width(&fonts, &r.1, size),
            })
            .fold(0.0f32, f32::max);
        // (a row of several swatches anywhere (a custom suit's pieces): every row's swatches from the values' column's
        // left; else (a board's Glow) a swatch at the right, as the other rows' values are)
        let swatch_rows = rows.iter().any(|r| swatches_of(&r.1).is_some_and(|(g, _)| g.len() > 1));
        let most = panel.width() - 2.0;
        let head_size = (size * 0.8).round().max(10.0);
        // (its title larger than its rows' text)
        let title_size = (size * 1.3).round().max(14.0);
        let head_h = if title.is_empty() { 0.0 } else { (title_size * 1.55).round() };
        let step_w = perk_text_width(&fonts, &step, title_size);
        let head_w = perk_text_width(&fonts, &title, title_size) + if step.is_empty() { 0.0 } else { gap + step_w };
        // (its button hints along its foot, smaller, on a darker strip)
        // (each its buttons' pictures (the controller's in use), a bumper's less tall, then its word)
        let hint_icons = HINT_ICONS.lock().ok().filter(|k| k.len() == HINT_ICON_NAMES.len()).map(|k| k.clone());
        let hint_icon = |i: HintIcon, text: f32| -> Option<(crate::library::ImageId, [u32; 2], f32, f32)> {
            let at = i as usize + if playstation_prompts() { HINT_ICON_NAMES.len() / 2 } else { 0 };
            let (id, key) = *hint_icons.as_ref()?.get(at)?;
            let p = lib.images().get(id).filter(|p| Arc::as_ptr(p) as usize == key)?;
            let h = text * if matches!(i, HintIcon::Lb | HintIcon::Rb) { 1.0 } else { 1.35 };
            Some((id, [p.width, p.height], h * p.width as f32 / p.height.max(1) as f32, h))
        };
        const HINT_NEAR: f32 = 0.3;
        const HINT_GAP: f32 = 0.85;
        let hint_width = |h: &PerkHint, text: f32| -> f32 {
            h.0.iter().filter_map(|&i| hint_icon(i, text)).map(|i| i.2 + text * HINT_NEAR).sum::<f32>()
                + perk_text_width(&fonts, h.1, text)
        };
        // (the glow's colour wheel, when it's that: the wheel over its row, the colour taken shown in that row)
        let wheel_now = COLOUR_WHEEL.lock().ok().and_then(|w| *w).filter(|_| which == 1);
        let wheel = wheel_now.map(|w| (w.0, w.1, w.2));
        // (a glow's wheel (its slider the glow's strength), or a colour's (a custom suit's piece: its slider the
        // colour's brightness, no glow))
        let glow_wheel = title.contains("Glow");
        let picked_rgb = |hue: f32, sat: f32, bright: f32| {
            if glow_wheel {
                wheel_rgb(hue, sat)
            } else {
                let c = ssx_core::board_glow::from_hsv(hue, sat, bright);
                [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0]
            }
        };
        let focus = wheel_now.map_or(2, |w| w.3);
        let wheel_d = if wheel.is_some() { (size * 8.0).round() } else { 0.0 };
        // (and its strength's slider under it, named over it)
        let slider_h = (size * 0.8).round();
        let label_h = (head_size * 1.5).round();
        // (the recent colours under the wheel, then a colour's brightness slider (a glow's none: always at full
        // strength) under them)
        let finish = if wheel.is_some() { FINISH_SLIDERS.lock().ok().and_then(|f| *f) } else { None };
        let one_slider = label_h + slider_h + pad * 0.8;
        let slider_room =
            if glow_wheel { 0.0 } else { one_slider } + if finish.is_some() { one_slider * 2.0 } else { 0.0 };
        let recents = if wheel.is_some() { ssx_core::board_glow::recent() } else { Vec::new() };
        let chip = (row_h * 0.62).round();
        let recent_room = if recents.is_empty() { 0.0 } else { label_h + chip + pad * 0.8 };
        let wheel_h = if wheel.is_some() { wheel_d + pad * 2.0 + slider_room + recent_room } else { 0.0 };
        let swatch_w = if wheel.is_some() { row_h * 1.2 } else { 0.0 };
        // (wide enough for the most recent colours kept side by side, a gap between each (as `swatch_row` lays them))
        let recents_w = if recents.is_empty() {
            0.0
        } else {
            let n = ssx_core::board_glow::RECENT_KEPT as f32;
            n * chip + (n - 1.0) * (chip * 0.3).round()
        };
        // (room for each row's whole name: its row is inside the box's edge (a few pixels each side), and the name's
        // fitted to the row less its padding and the gap before its value)
        let edge_room = (size / 14.0).clamp(1.0, 3.0) * 2.0 + (size * 0.25).ceil();
        // (choices with Purchase under them (a numbered suit's perks): each row as wide as its own, room for a choice's
        // tick always kept; else the values in a column past the longest name)
        let rows_w = if (title == "Perk" || title == "Type") && rows.last().is_some_and(|r| r.0 == "Purchase") {
            rows.iter()
                .map(|r| {
                    let value = if r.0 == "Purchase" { perk_text_width(&fonts, &r.1, size) } else { tick_w };
                    perk_text_width(&fonts, &r.0, size) + gap + value
                })
                .fold(0.0f32, f32::max)
        } else {
            name_w + gap + price_w.max(swatch_w)
        };
        let w = (pad * 2.0 + rows_w + edge_room)
            .max(pad * 2.0 + head_w)
            .max(pad * 2.0 + wheel_d)
            .max(pad * 2.0 + recents_w)
            .max(cell.width());
        // (never less than a short guide's width (a drop-down of a few short words), the same for all of them)
        let w = w.max(pad * 2.0 + size * 7.0).min(most);
        // (the guide fitted to the box, not the box to it: in one row if it fits, else in two, in columns; smaller if
        // it's still too wide. Laid out for the most it says in this drop-down, so it's the same wherever the keys are)
        let hint_room = w - pad * 2.0;
        let layout = |hints: &[PerkHint], lines: usize, text: f32| -> Vec<f32> {
            let n = hints_most.len().div_ceil(lines).max(1);
            let mut cols = vec![0.0f32; n.min(hints.len())];
            for (k, h) in hints.iter().enumerate() {
                cols[k % n] = cols[k % n].max(hint_width(h, text));
            }
            cols
        };
        let cols_w = |c: &[f32], text: f32| c.iter().sum::<f32>() + text * HINT_GAP * c.len().saturating_sub(1) as f32;
        let full_size = (size * 0.78).round().max(12.0);
        let hint_lines = if hints_most.len() > 3 && cols_w(&layout(&hints_most, 1, full_size), full_size) > hint_room {
            2
        } else {
            1
        };
        let hint_wide = cols_w(&layout(&hints_most, hint_lines, full_size), full_size);
        let hint_size = full_size * (hint_room / hint_wide.max(1.0)).min(1.0);
        let same = hints.len() == hints_most.len();
        let hint_cols = layout(if same { &hints_most } else { &hints }, hint_lines, hint_size);
        let hint_line = (full_size * 1.75).round();
        let hint_h = if hints.is_empty() { 0.0 } else { hint_line * hint_lines as f32 + (full_size * 0.4).round() };
        // (rows past what fits in the window: as many shown as fit, scrolled to keep the highlighted one shown)
        let room = panel.height() - 2.0 - head_h - wheel_h - pad * 0.5 - hint_h;
        let fit = ((room / row_h).floor().max(3.0) as usize).min(rows.len());
        let first = {
            let mut f = PERK_DRAWN.lock().map(|d| d[which].first).unwrap_or(0);
            if cursor < rows.len() {
                if cursor < f {
                    f = cursor;
                } else if cursor >= f + fit {
                    f = cursor + 1 - fit;
                }
            }
            let f = f.min(rows.len() - fit);
            if let Ok(mut d) = PERK_DRAWN.lock() {
                d[which].first = f;
            }
            f
        };
        let h = head_h + wheel_h + row_h * fit as f32 + pad * 0.5 + hint_h;
        // (beside the item: right of it, or left of it if there isn't room right of it in the window; its top in line
        // with the item's, moved up as far as it must to stay in the window)
        // (the colour window: beside the rows' drop-down in the same way)
        let side = (size * 0.4).round();
        let cell = beside.map_or(cell, |b| RectF::new(b.x0, cell.y0, b.x1, cell.y1));
        // (a board's rows: left of the item, too, if the windows its rows open wouldn't fit at their right)
        let opened_w = if opens.is_empty() {
            0.0
        } else {
            let list = opens.iter().map(|n| perk_text_width(&fonts, n, size)).fold(0.0f32, f32::max) + gap + edge_room;
            let n = ssx_core::board_glow::RECENT_KEPT as f32;
            let colours = (n * chip + (n - 1.0) * (chip * 0.3).round()).max((size * 8.0).round());
            side + pad * 2.0 + list.max(colours).max(size * 7.0)
        };
        let x0 = if cell.x1 + side + w + opened_w <= panel.x1 - 1.0 || cell.x0 - side - w < panel.x0 + 1.0 {
            cell.x1 + side
        } else {
            cell.x0 - side - w
        };
        let x0 = x0.clamp(panel.x0 + 1.0, (panel.x1 - 1.0 - w).max(panel.x0 + 1.0));
        let y0 = cell.y0.min(panel.y1 - 1.0 - h).max(panel.y0 + 1.0);
        // (on whole pixels: its edge as fine along its top as along its other sides)
        let (x0, y0, w, h) = (x0.round(), y0.round(), w.round(), h.round());
        let full = RectF::new(x0, y0, x0 + w, y0 + h);
        let shown_h = (h * grow).round();
        let r = RectF::new(full.x0, full.y0, full.x1, full.y0 + shown_h);
        // (a shadow under it, then its box: the options' dark teal, a light edge)
        let px = (size / 14.0).clamp(1.0, 3.0).round();
        let mut local = Vec::new();
        let out = &mut local;
        for l in 1..=6 {
            let d = l as f32 * px * 1.5;
            let mut m = Mesh::default();
            quad(&mut m, [r.x0 - d + px * 2.0, r.y0 - d + px * 3.0, r.x1 + d + px * 2.0, r.y1 + d + px * 3.0]);
            solid(out, m, [0.0, 0.0, 0.0], 0.08 * alpha);
        }
        let mut fill = Mesh::default();
        quad(&mut fill, [r.x0, r.y0, r.x1, r.y1]);
        solid(out, fill, OPTION_FILL, 0.97 * alpha);
        // (its title's row black)
        if head_h > 0.0 {
            let mut m = Mesh::default();
            quad(&mut m, [r.x0, r.y0, r.x1, (r.y0 + head_h).min(r.y1)]);
            solid(out, m, [0.0, 0.0, 0.0], alpha);
        }
        let mut drawn = Vec::with_capacity(rows.len());
        let mut swatch_rects: Vec<(usize, usize, RectF)> = Vec::new();
        let mut hint_rects: Vec<(HintIcon, RectF)> = Vec::new();
        let mut layers = TextLayers::default();
        // (its text drawn in window pixels, its alpha its colour's)
        let plain =
            Inherited { xf: Mat2d::IDENTITY, cx: Cxform::IDENTITY, blend: BlendMode::Normal, mask: false, slice: None };
        let ascent =
            font.layout.as_ref().map_or(size * 0.8, |l| f32::from(l.ascent) * size / crate::text::em_units(&font));
        let descent =
            font.layout.as_ref().map_or(size * 0.2, |l| f32::from(l.descent) * size / crate::text::em_units(&font));
        // (what it picks, over its rows)
        if head_h > 0.0 && r.y1 >= full.y0 + head_h {
            let baseline = full.y0
                + (head_h - (ascent + descent) * title_size / size) * 0.5
                + ascent * title_size / size
                + pad * 0.1;
            let color = [OPTION_INK[0] * 1.6, OPTION_INK[1] * 1.4, OPTION_INK[2] * 1.3, alpha];
            // (its name left; which drop-down it is, of how many, right)
            let ink = OPTION_LIT_INK;
            let lit = [ink[0], ink[1], ink[2], alpha];
            for (text, x0, color) in
                [(title.as_str(), full.x0 + pad, color), (step.as_str(), full.x1 - pad - step_w, lit)]
            {
                let mut x = x0;
                for c in text.chars() {
                    // (a plus: drawn, level with the middle of the numbers after it and as heavy as they are (the
                    // fonts' sits low and thin))
                    if c == '+' {
                        let thick = (title_size * 0.14).round().max(2.0);
                        let arm = (title_size * 0.15).round().max(2.0);
                        let left = (x + (fonts.advance(c, title_size) - thick) * 0.5 - arm).round();
                        let top = (baseline - title_size * PLUS_MIDDLE - thick * 0.5 - arm).round();
                        let side = thick + arm * 2.0;
                        // (its bar across, then its upright over and under that: nothing drawn twice)
                        for q in [
                            [left, top + arm, left + side, top + arm + thick],
                            [left + arm, top, left + arm + thick, top + arm],
                            [left + arm, top + arm + thick, left + arm + thick, top + side],
                        ] {
                            let mut m = Mesh::default();
                            quad(&mut m, q);
                            solid(out, m, [color[0], color[1], color[2]], color[3]);
                        }
                        x += fonts.advance(c, title_size);
                        continue;
                    }
                    if let Some((f, g)) = fonts.glyph(c) {
                        let glyph = TextGlyph {
                            font: f,
                            index: g,
                            size: title_size,
                            at: (x, baseline),
                            color,
                            faux: Faux::default(),
                        };
                        self.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, &mut layers);
                    }
                    x += fonts.advance(c, title_size);
                }
            }
        }
        // (the wheel: its colours round it (its hue) and from white in its middle out to its edge (its saturation), a mark
        // on the colour taken)
        if let Some((hue, sat, bright)) = wheel {
            let (cx, cy, rad) = (full.x0 + w * 0.5, full.y0 + head_h + pad + wheel_d * 0.5, wheel_d * 0.5);
            if r.y1 >= cy + rad {
                hue_wheel(out, cx, cy, rad, alpha);
                // (its ring: lit with the keys on it, pulsing as the slots' highlight does; chosen (the keys moving its
                // mark), steady and white)
                let active = focus == WHEEL_ACTIVE;
                wheel_ring(out, cx, cy, rad, px, alpha, active || focus == 0, active);
                let t = hue * std::f32::consts::TAU;
                let (mx, my) = (cx + t.cos() * rad * sat, cy + t.sin() * rad * sat);
                let mark = (size * 0.45).max(5.0);
                // (a thin dark edge round its white ring: seen on the wheel's pale middle too)
                smooth_ring(out, mx, my, 0.0, mark + px * 0.75, [0.05, 0.08, 0.1], 0.75 * alpha);
                smooth_ring(out, mx, my, 0.0, mark, [1.0, 1.0, 1.0], alpha);
                smooth_ring(out, mx, my, 0.0, mark - (px * 1.5).max(2.0), wheel_rgb(hue, sat), alpha);
                if let Ok(mut d) = WHEEL_DRAWN.lock() {
                    *d = Some((cx, cy, rad));
                }
            }
            if let Ok(mut d) = SLIDER_DRAWN.lock() {
                *d = None;
            }
            // (a label over a part under the wheel, its middle at the wheel's)
            let label = |this: &mut Self, layers: &mut TextLayers, text: &str, base: f32| {
                if r.y1 < base {
                    return;
                }
                let ink = [OPTION_INK[0] * 1.6, OPTION_INK[1] * 1.4, OPTION_INK[2] * 1.3, alpha];
                let mut x = cx - perk_text_width(&fonts, text, head_size) * 0.5;
                for c in text.chars() {
                    if let Some((f, g)) = fonts.glyph(c) {
                        let glyph = TextGlyph {
                            font: f,
                            index: g,
                            size: head_size,
                            at: (x, base),
                            color: ink,
                            faux: Faux::default(),
                        };
                        this.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, layers);
                    }
                    x += fonts.advance(c, head_size);
                }
            };
            let below = cy + rad + pad * 0.9;
            // (the recent colours right under the wheel, the sliders under them)
            let sliders_at = below + recent_room;
            // (the sliders as wide as the box less its padding (the recent colours' row), else as the wheel)
            let sl = (w * 0.5 - pad).max(rad);
            // (a colour's brightness: "Brightness" over a slider from black at its left to the colour at its right, a
            // handle where it's set)
            if !glow_wheel {
                let percent = (bright * 100.0).round() as i32;
                label(self, &mut layers, &format!("Brightness  {percent}%"), sliders_at + head_size);
                let sy0 = sliders_at + label_h;
                let bar = crisp(RectF::new(cx - sl, sy0, cx + sl, sy0 + slider_h * 0.55));
                if r.y1 >= bar.y1 + slider_h * 0.3 {
                    gradient_bar(out, bar, [0.0, 0.0, 0.0], picked_rgb(hue, sat, 1.0), alpha);
                    solid(out, inner_ring(bar, 0.0, px.max(1.0)), OPTION_SHOWN_EDGE, alpha);
                    // (the keys and pad on it: a lit edge round it)
                    if focus == 1 {
                        highlight_rect(out, bar, alpha);
                    }
                    let hx = bar.x0 + bar.width() * bright;
                    let (hw, hy0, hy1) = (slider_h * 0.22, bar.y0 - slider_h * 0.22, bar.y1 + slider_h * 0.22);
                    let handle = crisp(RectF::new(hx - hw, hy0, hx + hw, hy1));
                    let mut m = Mesh::default();
                    quad(&mut m, [handle.x0, handle.y0, handle.x1, handle.y1]);
                    solid(out, m, [0.05, 0.08, 0.1], alpha);
                    solid(out, inner_ring(handle, 0.0, px.max(1.0)), [1.0, 1.0, 1.0], alpha);
                    if let Ok(mut d) = SLIDER_DRAWN.lock() {
                        *d = Some(bar);
                    }
                }
            }
            // (its finish: "Gloss  Normal  Matte" over a slider (normal at its middle), then "Metallic" over one from
            // none to all; each a handle where it's set)
            let mut finish_drawn = [None, None];
            if let Some((gloss, metal)) = finish {
                let text_at = |this: &mut Self, layers: &mut TextLayers, text: &str, x: f32, base: f32| {
                    if r.y1 < base {
                        return;
                    }
                    let ink = [OPTION_INK[0] * 1.6, OPTION_INK[1] * 1.4, OPTION_INK[2] * 1.3, alpha];
                    let mut x = x;
                    for c in text.chars() {
                        if let Some((f, g)) = fonts.glyph(c) {
                            let glyph = TextGlyph {
                                font: f,
                                index: g,
                                size: head_size,
                                at: (x, base),
                                color: ink,
                                faux: Faux::default(),
                            };
                            this.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, layers);
                        }
                        x += fonts.advance(c, head_size);
                    }
                };
                // (the gloss: normal at its left to glossy at its right (its value 0 down to -1))
                for (k, value) in [(-gloss).clamp(0.0, 1.0), metal].into_iter().enumerate() {
                    let top = sliders_at + one_slider * (1 + k) as f32;
                    let base = top + head_size;
                    if k == 0 {
                        text_at(self, &mut layers, "Normal", cx - sl, base);
                        let w_g = perk_text_width(&fonts, "Gloss", head_size);
                        text_at(self, &mut layers, "Gloss", cx + sl - w_g, base);
                        label(self, &mut layers, &format!("{}%", (value * 100.0).round() as i32), base);
                    } else {
                        label(self, &mut layers, &format!("Metallic  {}%", (value * 100.0).round() as i32), base);
                    }
                    let sy0 = top + label_h;
                    let bar = crisp(RectF::new(cx - sl, sy0, cx + sl, sy0 + slider_h * 0.55));
                    if r.y1 < bar.y1 + slider_h * 0.3 {
                        continue;
                    }
                    // (gloss: flat at its left to bright and shiny at its right; metal: dull grey to silver)
                    let (a, b) = if k == 0 { (0.25, 0.75) } else { (0.22, 0.82) };
                    gradient_bar(out, bar, [a, a * 1.02, a * 1.06], [b, b * 1.02, b * 1.06], alpha);
                    solid(out, inner_ring(bar, 0.0, px.max(1.0)), OPTION_SHOWN_EDGE, alpha);
                    if focus == 20 + k as u8 {
                        highlight_rect(out, bar, alpha);
                    }
                    let hx = bar.x0 + bar.width() * value.clamp(0.0, 1.0);
                    let (hw, hy0, hy1) = (slider_h * 0.22, bar.y0 - slider_h * 0.22, bar.y1 + slider_h * 0.22);
                    let handle = crisp(RectF::new(hx - hw, hy0, hx + hw, hy1));
                    let mut m = Mesh::default();
                    quad(&mut m, [handle.x0, handle.y0, handle.x1, handle.y1]);
                    solid(out, m, [0.05, 0.08, 0.1], alpha);
                    solid(out, inner_ring(handle, 0.0, px.max(1.0)), [1.0, 1.0, 1.0], alpha);
                    finish_drawn[k] = Some(bar);
                }
            }
            if let Ok(mut d) = FINISH_DRAWN.lock() {
                *d = finish_drawn;
            }
            // (the recent colours: "Recent" over a row of swatches, the latest first. The one the keys (or the mouse)
            // are on edged)
            let mut swatch_row = |this: &mut Self,
                                  layers: &mut TextLayers,
                                  name: &str,
                                  list: &[[u8; 3]],
                                  kept: usize,
                                  top: f32,
                                  base_focus: usize| {
                let mut chips = Vec::with_capacity(list.len());
                if list.is_empty() {
                    return chips;
                }
                label(this, layers, name, top + head_size);
                let gap = (chip * 0.3).round();
                // (laid out for as many as are kept: the ones not picked yet empty slots, only edged)
                let slots = list.len().max(kept);
                let n = slots as f32;
                let span = (n * chip + (n - 1.0) * gap).min(w - pad * 2.0);
                let step = if n > 1.0 { (span - chip) / (n - 1.0) } else { 0.0 };
                let x0 = cx - span * 0.5;
                let y0 = top + label_h;
                for (i, c) in list.iter().enumerate() {
                    let at = crisp(RectF::new(x0 + step * i as f32, y0, x0 + step * i as f32 + chip, y0 + chip));
                    if r.y1 < at.y1 {
                        chips.push(RectF::EMPTY);
                        continue;
                    }
                    let rgb = [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0];
                    let mut m = Mesh::default();
                    quad(&mut m, [at.x0, at.y0, at.x1, at.y1]);
                    solid(out, m, rgb, alpha);
                    if usize::from(focus) == i + base_focus {
                        // (the equipment slots' highlight: its pulsing line and glow round it)
                        highlight_rect(out, at, alpha);
                    } else {
                        solid(out, inner_ring(at, 0.0, px.max(1.0)), OPTION_SHOWN_EDGE, alpha);
                    }
                    chips.push(at);
                }
                for i in list.len()..slots {
                    let at = crisp(RectF::new(x0 + step * i as f32, y0, x0 + step * i as f32 + chip, y0 + chip));
                    if r.y1 >= at.y1 {
                        solid(out, inner_ring(at, 0.0, px.max(1.0)), OPTION_SHOWN_EDGE, alpha * 0.45);
                    }
                }
                chips
            };
            let top = below;
            let kept = ssx_core::board_glow::RECENT_KEPT;
            let chips = swatch_row(self, &mut layers, "Recent", &recents, kept, top, 3);
            if let Ok(mut d) = RECENT_DRAWN.lock() {
                *d = chips;
            }
        }
        // (scrolled: a mark at the top (rows above) or the bottom (rows below), at its right)
        let more = |out: &mut Vec<Command>, up: bool| {
            let s = (size * 0.32).max(4.0);
            let x = full.x1 - pad * 0.6;
            let y = if up {
                full.y0 + head_h + wheel_h + pad * 0.25 + s * 0.4
            } else {
                full.y0 + h - hint_h - pad * 0.25 - s * 0.4
            };
            let (tip, base) = if up { (y - s * 0.5, y + s * 0.5) } else { (y + s * 0.5, y - s * 0.5) };
            let mut m = Mesh::default();
            m.vertices.extend([[x, tip], [x + s * 0.7, base], [x - s * 0.7, base]]);
            m.indices.extend([0, 1, 2]);
            solid(out, m, OPTION_LIT_EDGE, alpha);
        };
        let confirm_row = rows.iter().position(|(name, _)| name == "Confirm").unwrap_or(0);
        // (the highlight: slid from where it was drawn last toward the highlighted row (eased, quickly); a new
        // drop-down's (or one just opened) straight on its row)
        let rows_top = full.y0 + head_h + wheel_h + pad * 0.25;
        let lit_y = (cursor >= first && cursor < first + fit).then(|| {
            let target = rows_top + row_h * (cursor - first) as f32;
            let mut y = target;
            if let Ok(mut d) = PERK_DRAWN.lock() {
                let k = &mut d[which].lit_at;
                if let Some((was, t, n, when)) = k.as_ref()
                    && *t == title
                    && *n == rows.len()
                    && grow >= 1.0
                {
                    let dt = now.duration_since(*when).as_secs_f32().min(0.1);
                    let ease = 1.0 - (-dt * 28.0).exp();
                    y = was + (target - was) * ease;
                    if (target - y).abs() < 0.5 {
                        y = target;
                    }
                }
                *k = Some((y, title.clone(), rows.len(), now));
            }
            y
        });
        // (the faint lines between the rows (none over the first, as none is under the last) first: the highlight's own edges over them, not cut through by them)
        for i in first..first + fit {
            let y = rows_top + row_h * (i - first) as f32;
            if i == first || y + row_h > r.y1 + 0.5 {
                continue;
            }
            let mut m = Mesh::default();
            quad(&mut m, [r.x0 + px + pad * 0.5, y, r.x1 - px - pad * 0.5, y + px.max(1.0) * 0.75]);
            solid(out, m, OPTION_EDGE, 0.6 * alpha);
        }
        // (the row that buys it: green)
        let own_look = |i: usize| match rows.get(i).map(|r| r.0.as_str()) {
            Some("Purchase") => Some(&BUY_ROW),
            _ => None,
        };
        for (i, look) in (first..first + fit).filter_map(|i| own_look(i).map(|l| (i, l))) {
            let y = rows_top + row_h * (i - first) as f32;
            if y + row_h > r.y1 + 0.5 {
                continue;
            }
            let mut m = Mesh::default();
            quad(&mut m, [r.x0 + px, y, r.x1 - px, y + row_h]);
            solid(out, m, look.fill, alpha);
            // (the line over it, as every row's: on whole pixels and solid, to be seen as well against its colour)
            if i > first {
                let (at, thick) = (y.round(), px.round().max(1.0));
                let mut m = Mesh::default();
                quad(&mut m, [r.x0 + px + pad * 0.5, at, r.x1 - px - pad * 0.5, at + thick]);
                solid(out, m, OPTION_EDGE, alpha);
            }
        }
        if let Some(y) = lit_y {
            let lit = RectF::new(r.x0 + px, y, r.x1 - px, y + row_h);
            if lit.y1 <= r.y1 + 0.5 {
                let from = out.len();
                // (its side lines inside the box's, and none of its glow out past the box; fainter with the keys in
                // the box beside this one)
                let a = if front { alpha } else { alpha * 0.5 };
                highlight_row(out, RectF::new(lit.x0 + 2.0, lit.y0, lit.x1 - 2.0, lit.y1), a);
                trim_to(out, from, RectF::new(r.x0 + px, r.y0 + px, r.x1 - px, r.y1 - px));
                if let Some(look) = own_look(cursor) {
                    for c in &mut out[from..] {
                        if let Command::Draw(d) = c {
                            row_tint(d, look);
                        }
                    }
                }
            }
        }
        for (i, (name, price)) in rows.iter().enumerate() {
            // (scrolled out of the window: not drawn)
            if i < first || i >= first + fit {
                drawn.push(RectF::EMPTY);
                continue;
            }
            let ry0 = full.y0 + head_h + wheel_h + pad * 0.25 + row_h * (i - first) as f32;
            let row = RectF::new(r.x0 + px, ry0, r.x1 - px, ry0 + row_h);
            // (rows not yet shown as it opens: not drawn)
            if row.y1 > r.y1 + 0.5 || row.y0 < r.y0 - 0.5 {
                drawn.push(RectF::EMPTY);
                continue;
            }
            let lit = i == cursor;
            // (the wheel's Confirm row (under a part's Glow toggle, if it has one): the colour taken, a swatch at its
            // right)
            if let Some((hue, sat, bright)) = wheel.filter(|_| i == confirm_row) {
                let side = row_h * 0.62;
                let (sx1, sy0) = (row.x1 - pad, row.y0 + (row_h - side) * 0.5);
                let sw = RectF::new(sx1 - side * 1.6, sy0, sx1, sy0 + side);
                let mut m = Mesh::default();
                quad(&mut m, [sw.x0, sw.y0, sw.x1, sw.y1]);
                // (its colour, a glow round it as strong as it's set (a colour's: no glow))
                let c = picked_rgb(hue, sat, bright);
                if glow_wheel {
                    swatch_glow(out, sw, c, bright * alpha);
                }
                solid(out, m, c, alpha);
                if lit {
                    // (highlighted: the gear list's swatches' highlight, its pulsing line and glow round it)
                    solid(out, inner_ring(sw, 0.0, px.max(1.0)), [0.05, 0.08, 0.1], alpha);
                    highlight_rect(out, sw, alpha);
                } else {
                    solid(out, inner_ring(sw, 0.0, px.max(1.0)), OPTION_LIT_INK, alpha);
                }
                // (changed: the colour as it was at its left, an arrow from it to the new one)
                if let Some(was) = COLOUR_WAS.lock().ok().and_then(|w| *w).filter(|_| !glow_wheel) {
                    let room = side * 0.75;
                    let old = RectF::new(sw.x0 - room - side * 1.6, sw.y0, sw.x0 - room, sw.y1);
                    let mut m = Mesh::default();
                    quad(&mut m, [old.x0, old.y0, old.x1, old.y1]);
                    solid(out, m, was.map(|v| f32::from(v) / 255.0), alpha);
                    solid(out, inner_ring(old, 0.0, px.max(1.0)), OPTION_SHOWN_EDGE, alpha);
                    let (ax, ay, a) = ((old.x1 + sw.x0) * 0.5, (sw.y0 + sw.y1) * 0.5, side * 0.2);
                    let mut m = Mesh::default();
                    m.vertices.extend([[ax + a, ay], [ax - a * 0.7, ay - a], [ax - a * 0.7, ay + a]]);
                    m.indices.extend([0, 1, 2]);
                    solid(out, m, OPTION_LIT_INK, alpha);
                }
            }
            let ink = match (own_look(i), lit) {
                (Some(l), true) => l.lit_ink,
                (Some(l), false) => l.ink,
                (None, true) => OPTION_LIT_INK,
                (None, false) => OPTION_SHOWN_INK,
            };
            let color = [ink[0], ink[1], ink[2], alpha];
            let baseline = row.y0 + (row_h - (ascent + descent)) * 0.5 + ascent;
            // (a glow's swatch for a value: drawn, its colour, a glow round it as strong as it is; a row of them, each
            // its own, the marked one edged)
            let swatch = swatches_of(price);
            if let Some((list, marked)) = &swatch {
                let side = row_h * 0.62;
                let (wide, step) = (side * 1.6, side * 1.6 + side * 0.35);
                // (left-aligned among rows of several (every row's swatches from the values' column's left); else
                // right-aligned)
                let sy0 = row.y0 + (row_h - side) * 0.5;
                let room = swatches_room(list.len());
                let left = row.x1 - pad - if swatch_rows { price_w.max(room) } else { room };
                // (the glows first: each under the swatches beside it)
                for (k, (g, shine)) in list.iter().enumerate() {
                    let Some(g) = g.filter(|g| g[3] > 0) else { continue };
                    let sx0 = left + step * k as f32;
                    let sw = RectF::new(sx0, sy0, sx0 + wide, sy0 + side);
                    swatch_glow(out, sw, shine.map(|v| f32::from(v) / 255.0), f32::from(g[3]) / 255.0 * alpha);
                }
                for (k, (g, _)) in list.iter().enumerate() {
                    let sx0 = left + step * k as f32;
                    let sw = RectF::new(sx0, sy0, sx0 + wide, sy0 + side);
                    let c = g.map_or(NO_COLOUR_FILL, |g| {
                        [f32::from(g[0]) / 255.0, f32::from(g[1]) / 255.0, f32::from(g[2]) / 255.0]
                    });
                    let mut m = Mesh::default();
                    quad(&mut m, [sw.x0, sw.y0, sw.x1, sw.y1]);
                    solid(out, m, c, alpha);
                    if g.is_none() {
                        cross_out(out, sw, px, alpha);
                    }
                    if *marked == Some(k) {
                        // (the equipment slots' highlight: its pulsing line and glow round it)
                        solid(out, inner_ring(sw, 0.0, px.max(1.0)), [0.05, 0.08, 0.1], alpha);
                        highlight_rect(out, sw, alpha);
                    } else {
                        solid(out, inner_ring(sw, 0.0, px.max(1.0)), OPTION_LIT_INK, alpha);
                    }
                    swatch_rects.push((i, k, sw));
                }
            }
            // (a Glow row's On / Off (a suit part's glow in the colour window): a slide switch, as the mods' menus' on
            // / off rows)
            let toggle = glow_toggle(name, price);
            if let Some(on) = toggle {
                draw_glow_switch(out, row, pad, on, alpha);
            }
            // (the choice picked: a tick, its row's words lit)
            let ticked = price == PICKED;
            if ticked {
                let h = tick_w * 0.8;
                let y0 = row.y0 + (row_h - h) * 0.5;
                tick(out, RectF::new(row.x1 - pad - tick_w, y0, row.x1 - pad, y0 + h), px, BUY_ROW.lit_edge, alpha);
            }
            let color = if ticked && !lit { [BUY_ROW.ink[0], BUY_ROW.ink[1], BUY_ROW.ink[2], alpha] } else { color };
            let price: &str = if swatch.is_some() || toggle.is_some() || ticked { "" } else { price };
            let price_room = match &swatch {
                Some((list, _)) => price_w.max(swatches_room(list.len())),
                None if toggle.is_some() => glow_switch_w(row_h),
                None if ticked => tick_w,
                None => perk_text_width(&fonts, price, size),
            };
            let name = perk_fit(&fonts, name, size, (row.width() - pad * 2.0 - gap - price_room).max(size));
            let gold = if lit { OPTION_LIT_INK } else { [0.95, 0.80, 0.42] };
            let pcolor = [gold[0], gold[1], gold[2], alpha];
            for (text, x0, color) in [(name.as_str(), row.x0 + pad, color), (price, row.x1 - pad - price_room, pcolor)]
            {
                let mut x = x0;
                for c in text.chars() {
                    if let Some((f, g)) = fonts.glyph(c) {
                        let glyph =
                            TextGlyph { font: f, index: g, size, at: (x, baseline), color, faux: Faux::default() };
                        self.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, &mut layers);
                    }
                    x += fonts.advance(c, size);
                }
            }
            drawn.push(row);
        }
        // (the hints: a dark strip along its foot, the hints' text in it)
        if hint_h > 0.0 && grow >= 1.0 {
            let y0 = full.y1 - hint_h;
            let mut m = Mesh::default();
            quad(&mut m, [r.x0, y0, r.x1, r.y1]);
            solid(out, m, [0.0, 0.0, 0.0], 0.55 * alpha);
            let mut m = Mesh::default();
            quad(&mut m, [r.x0, y0, r.x1, y0 + px.max(1.0)]);
            solid(out, m, OPTION_EDGE, alpha);
            // (the keys not in it: its guide dimmed)
            let alpha = if front { alpha } else { alpha * 0.3 };
            let ink = [OPTION_INK[0] * 1.5, OPTION_INK[1] * 1.35, OPTION_INK[2] * 1.25, alpha];
            // (in two rows, spread across the box; one row's side by side from its left)
            let cols = hint_cols.len().max(1);
            let spare = (hint_room - cols_w(&hint_cols, hint_size)).max(0.0);
            let between =
                hint_size * HINT_GAP + if hint_lines > 1 && cols > 1 { spare / (cols - 1) as f32 } else { 0.0 };
            for (k, (icons, word)) in hints.iter().enumerate() {
                let from = hint_rects.len();
                let (line, col) = (k / cols, k % cols);
                let mid = (y0 + (full_size * 0.2).round() + hint_line * (line as f32 + 0.5)).round();
                let mut x = (full.x0 + pad + hint_cols[..col].iter().map(|c| c + between).sum::<f32>()).round();
                for &i in *icons {
                    let Some((image, [iw, ih], iw_at, ih_at)) = hint_icon(i, hint_size) else { continue };
                    let top = (mid - ih_at * 0.5).round();
                    let mut mesh = Mesh::default();
                    quad(&mut mesh, [x, top, x + iw_at, top + ih_at]);
                    out.push(Command::Draw(DrawItem {
                        mesh: Arc::new(mesh),
                        paint: Paint::Bitmap {
                            bitmap: crate::library::BitmapDef::of_rect(image, [0, 0, iw, ih]),
                            matrix: Mat2d::translate(x, top).mul(&Mat2d::scale(iw_at / iw as f32, ih_at / ih as f32)),
                            repeat: false,
                            smooth: true,
                        },
                        transform: Mat2d::IDENTITY,
                        cxform: Cxform { mult: [1.0, 1.0, 1.0, alpha], ..Cxform::IDENTITY },
                        blend: BlendMode::Normal,
                    }));
                    if front {
                        hint_rects.push((i, RectF::new(x, mid - hint_line * 0.5, x + iw_at, mid + hint_line * 0.5)));
                    }
                    x += iw_at + hint_size * HINT_NEAR;
                }
                let baseline = mid + hint_size * 0.36;
                for c in word.chars() {
                    if let Some((f, g)) = fonts.glyph(c) {
                        let glyph = TextGlyph {
                            font: f,
                            index: g,
                            size: hint_size,
                            at: (x, baseline),
                            color: ink,
                            faux: Faux::default(),
                        };
                        self.text_glyph(&glyph, &Mat2d::IDENTITY, &plain, None, &mut layers);
                    }
                    x += fonts.advance(c, hint_size);
                }
                // (the word the last of its buttons')
                if let Some(h) = hint_rects[from..].last_mut() {
                    h.1.x1 = x;
                }
            }
        }
        if grow >= 1.0 {
            if first > 0 {
                more(out, true);
            }
            if first + fit < rows.len() {
                more(out, false);
            }
        }
        layers.emit(out);
        solid(out, inner_ring(r, 0.0, px), OPTION_SHOWN_EDGE, alpha);
        self.perk_overlay.append(&mut local);
        if let Ok(mut d) = PERK_DRAWN.lock() {
            let d = &mut d[which];
            (d.rows, d.whole, d.swatches, d.hints) = (drawn, Some(r), swatch_rects, hint_rects);
        }
        Some(full)
    }
}

/// The shop window's kinds' buttons (suits, boards, gear, mods, top to bottom), drawn over its list's black panel: the
/// one with the highlight lit (and glowing), the one whose list is shown edged.
fn draw_shop_buttons(rects: &[RectF], here: &Inherited, out: &mut Vec<Command>) {
    let Some((kind, on, button)) = shop_window() else { return };
    let alpha = here.cx.mult[3].clamp(0.0, 1.0);
    let mut drawn = Vec::new();
    for (i, g) in rects.iter().enumerate() {
        let r = g.transform(&here.xf);
        if r.is_empty() || r.width() < 2.0 || alpha <= 0.001 {
            drawn.push(r);
            continue;
        }
        // (highlighted: the button the highlight's on; in the list, the button whose list it is, till the highlight's
        // back on the buttons and off it, or the shop's shut)
        let lit = if on { button == i as i64 } else { kind == i as i64 };
        let shown = kind == i as i64;
        // (as the equipment screen's options are: a dark teal box with a thin light edge, faintly lighter inside its
        // edge; highlighted, a lighter box, its edge glowing mint; the picture coloured as their titles are)
        let px = (r.height() / 64.0).clamp(0.75, 4.0);
        let mut fill = Mesh::default();
        quad(&mut fill, [r.x0, r.y0, r.x1, r.y1]);
        solid(out, fill, if lit { OPTION_LIT_FILL } else { OPTION_FILL }, alpha);
        if lit {
            for l in 0..10 {
                let f = 1.0 - l as f32 / 10.0;
                solid(out, inner_ring(r, l as f32 * px, px), OPTION_LIT_EDGE, 0.55 * f * f * alpha);
            }
            solid(out, inner_ring(r, 0.0, (px * 1.5).max(1.0)), OPTION_LIT_EDGE, alpha);
        } else {
            for l in 0..8 {
                let f = 1.0 - l as f32 / 8.0;
                solid(out, inner_ring(r, l as f32 * px, px), OPTION_INNER, 0.7 * f * alpha);
            }
            // (the kind whose list is shown: its edge a little brighter)
            let edge = if shown { OPTION_SHOWN_EDGE } else { OPTION_EDGE };
            solid(out, inner_ring(r, 0.0, px.max(1.0)), edge, alpha);
        }
        drawn.push(r);
        let ink = if lit {
            OPTION_LIT_INK
        } else if shown {
            OPTION_SHOWN_INK
        } else {
            OPTION_INK
        };
        shop_pictogram(out, r, i, ink, if lit { OPTION_LIT_FILL } else { OPTION_FILL }, alpha);
    }
    if let Ok(mut d) = SHOP_BUTTONS_DRAWN.lock() {
        *d = drawn;
    }
}

/// A shape made of triangles (x and y 0 to 1 across a box), in that box.
fn box_shape(r: RectF, tris: &[[(f32, f32); 3]]) -> Mesh {
    let mut m = Mesh::default();
    for t in tris {
        let base = m.vertices.len() as u32;
        for &(x, y) in t {
            m.vertices.push([r.x0 + x * r.width(), r.y0 + y * r.height()]);
        }
        m.indices.extend([base, base + 1, base + 2]);
    }
    m
}

/// A box's quad (x and y 0 to 1) as two triangles.
fn box_quad(x0: f32, y0: f32, x1: f32, y1: f32) -> [[(f32, f32); 3]; 2] {
    [[(x0, y0), (x1, y0), (x1, y1)], [(x0, y0), (x1, y1), (x0, y1)]]
}

/// An ellipse (x and y 0 to 1) as triangles.
fn box_ellipse(cx: f32, cy: f32, rx: f32, ry: f32, tilt: f32) -> Vec<[(f32, f32); 3]> {
    const N: usize = 48;
    let (s, c) = tilt.sin_cos();
    let at = |a: f32| {
        let (x, y) = (rx * a.cos(), ry * a.sin());
        (cx + x * c - y * s, cy + x * s + y * c)
    };
    (0..N)
        .map(|k| {
            let a0 = k as f32 / N as f32 * std::f32::consts::TAU;
            let a1 = (k + 1) as f32 / N as f32 * std::f32::consts::TAU;
            [(cx, cy), at(a0), at(a1)]
        })
        .collect()
}

/// The shop window's kinds' pictures: a jacket, a board, goggles, a bolt (a mod).
fn shop_pictogram(out: &mut Vec<Command>, r: RectF, kind: usize, c: [f32; 3], bg: [f32; 3], alpha: f32) {
    let r = RectF::new(
        r.x0 + r.width() * 0.17,
        r.y0 + r.height() * 0.17,
        r.x1 - r.width() * 0.17,
        r.y1 - r.height() * 0.17,
    );
    let mut tris: Vec<[(f32, f32); 3]> = Vec::new();
    match kind {
        0 => {
            jacket(out, r, c, bg, alpha);
            return;
        }
        1 => {
            // (a snowboard: long, both its ends round alike, on its slant)
            let (cx, cy, half, w) = (0.5, 0.5, 0.5, 0.14);
            let (dx, dy) = (0.62f32.cos(), -(0.62f32.sin()));
            let (nx, ny) = (-dy, dx);
            let mut p = Vec::new();
            for (end, from) in [(1.0f32, -std::f32::consts::FRAC_PI_2), (-1.0, std::f32::consts::FRAC_PI_2)] {
                let (ex, ey) = (cx + dx * (half - w) * end, cy + dy * (half - w) * end);
                for k in 0..=12 {
                    let a = from + std::f32::consts::PI * k as f32 / 12.0;
                    let (ca, sa) = (a.cos(), a.sin());
                    p.push((ex + (dx * ca + nx * sa) * w, ey + (dy * ca + ny * sa) * w));
                }
            }
            tris.extend(polygon_tris(&p));
        }
        2 => {
            goggles(out, r, c, bg, alpha);
            return;
        }
        _ => {
            // (a mod's badge: its big round coin, a thin even curve either side close to it)
            tris.extend(box_ellipse(0.5, 0.5, 0.31, 0.31, 0.0));
            for mid in [std::f32::consts::PI, 0.0] {
                const N: usize = 20;
                let (span, r0, r1) = (0.7f32, 0.365f32, 0.405f32);
                let at = |r: f32, a: f32| (0.5 + r * a.cos(), 0.5 + r * a.sin());
                for k in 0..N {
                    let u = mid - span + 2.0 * span * k as f32 / N as f32;
                    let v = mid - span + 2.0 * span * (k + 1) as f32 / N as f32;
                    let (p0, p1, q0, q1) = (at(r0, u), at(r0, v), at(r1, u), at(r1, v));
                    tris.extend([[p0, q0, q1], [p0, q1, p1]]);
                }
            }
        }
    }
    solid(out, box_shape(r, &tris), c, alpha);
}

static SHOP_TITLE_DRAWING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The shop's title: how much larger, its gold, its shine's, and how often the shine sweeps across it (seconds; the
/// sweep itself the first part of that).
const SHOP_TITLE_SCALE: f32 = 1.18;
const SHOP_TITLE_GOLD: [f32; 3] = [1.0, 0.78, 0.22];
const SHOP_TITLE_SHINE: [f32; 3] = [1.0, 0.98, 0.82];
const SHOP_TITLE_SHINE_EVERY: f32 = 2.6;
const SHOP_TITLE_SHINE_SWEEP: f32 = 0.8;

/// The shop's title as drawn (its draws, as the window has them) made gold, larger (from its left edge, about its
/// middle) and bold (drawn again a little either side), and a bright band sweeping across it (the title drawn again
/// in the shine's colour, inside the band).
fn gold_title(drawn: Vec<Command>, out: &mut Vec<Command>, pictures: Option<[crate::library::ImageId; 3]>) {
    let mut b = RectF::EMPTY;
    for c in &drawn {
        if let Command::Draw(d) = c {
            for v in &d.mesh.vertices {
                let (x, y) = d.transform.apply(v[0], v[1]);
                b.add_point(x, y);
            }
        }
    }
    if b.is_empty() || b.height() < 1.0 {
        out.extend(drawn);
        return;
    }
    let cy = (b.y0 + b.y1) * 0.5;
    let grow = Mat2d::translate(b.x0, cy)
        .mul(&Mat2d::scale(SHOP_TITLE_SCALE, SHOP_TITLE_SCALE))
        .mul(&Mat2d::translate(-b.x0, -cy));
    let tinted = |colour: [f32; 3], dx: f32| -> Vec<Command> {
        let shift = Mat2d::translate(dx, 0.0).mul(&grow);
        drawn
            .iter()
            .map(|c| match c {
                Command::Draw(d) => {
                    let mut d = d.clone();
                    d.transform = shift.mul(&d.transform);
                    let a = d.cxform.mult[3];
                    d.cxform = Cxform::IDENTITY;
                    d.cxform.mult[3] = a;
                    d.paint = match &d.paint {
                        Paint::Glyph { raster, rect, color } => Paint::Glyph {
                            raster: raster.clone(),
                            rect: *rect,
                            color: [colour[0], colour[1], colour[2], color[3]],
                        },
                        Paint::Solid(p) => Paint::Solid([colour[0], colour[1], colour[2], p[3]]),
                        other => other.clone(),
                    };
                    Command::Draw(d)
                }
                other => other.clone(),
            })
            .collect()
    };
    // (bold: the gold drawn three times, a fraction of a pixel apart)
    let w = (b.height() * 0.025).clamp(0.4, 2.0);
    for dx in [-w, w, 0.0] {
        out.extend(tinted(SHOP_TITLE_GOLD, dx));
    }
    // (a credit coin after it, in its gold, as tall as its letters: its title's alpha)
    let alpha = drawn
        .iter()
        .find_map(|c| match c {
            Command::Draw(d) => Some(
                d.cxform.mult[3]
                    * match &d.paint {
                        Paint::Glyph { color, .. } => color[3],
                        Paint::Solid(p) => p[3],
                        _ => 1.0,
                    },
            ),
            _ => None,
        })
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    // (its middle level with the capitals' middle, not the drawn letters' (the "p" reaching below the line), as big
    // as a capital a little under its height, just after the last letter)
    let letters = b.height() * SHOP_TITLE_SCALE;
    // (the first letter's ("S": a capital, no descender) own middle, as drawn grown: the capitals' middle)
    let first = drawn.iter().find_map(|c| match c {
        Command::Draw(d) if matches!(d.paint, Paint::Glyph { .. }) => {
            let mut g = RectF::EMPTY;
            for v in &d.mesh.vertices {
                let (x, y) = d.transform.apply(v[0], v[1]);
                g.add_point(x, y);
            }
            (!g.is_empty()).then_some(g)
        }
        _ => None,
    });
    let caps_mid = match first {
        Some(g) => cy + ((g.y0 + g.y1) * 0.5 - cy) * SHOP_TITLE_SCALE,
        None => cy + (b.y0 + b.height() * 0.385 - cy) * SHOP_TITLE_SCALE,
    };
    let coin_r = letters * 0.3;
    let coin_x = b.x0 + b.width() * SHOP_TITLE_SCALE + w + letters * 0.18 + coin_r;
    let cy = caps_mid;
    credit_coin(out, pictures, coin_x, cy, coin_r, SHOP_TITLE_GOLD, alpha, false);
    let elapsed = PULSE_START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
    // (the shine: a slanted band crossing the title and its coin, then a rest)
    let t = elapsed % SHOP_TITLE_SHINE_EVERY;
    let h = b.height() * SHOP_TITLE_SCALE * 1.4;
    let width = (coin_x + coin_r - b.x0) + h * 2.0;
    let x = b.x0 - h + width * (t.min(SHOP_TITLE_SHINE_SWEEP) / SHOP_TITLE_SHINE_SWEEP);
    let band = h * 0.45;
    // (the glint flaring as the shine reaches it: as it comes up, and dying away a while after it's gone past)
    let (gx, gy) = (coin_x + coin_r * 0.62, cy - coin_r * 0.62);
    let flare = {
        // (the band's middle at the glint's height (it slants: further right higher up), how far past the glint)
        let past = x + (cy - gy) * 0.5 - gx;
        let reach = band * 0.9;
        if past < 0.0 {
            (-(past / reach).powi(2)).exp()
        } else {
            // (gone past: fading by the time since (the band's speed; after the sweep, the rest added))
            let since = past / (width / SHOP_TITLE_SHINE_SWEEP) + (t - SHOP_TITLE_SHINE_SWEEP).max(0.0);
            (-since / 0.35).exp()
        }
    };
    if t < SHOP_TITLE_SHINE_SWEEP {
        let (top, bottom) = (cy - h, cy + h);
        let mut mesh = Mesh::default();
        mesh.vertices.extend([
            [x - band + h * 0.5, top],
            [x + band + h * 0.5, top],
            [x + band - h * 0.5, bottom],
            [x - band - h * 0.5, bottom],
        ]);
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        let clip = DrawItem {
            mesh: Arc::new(mesh),
            paint: Paint::Solid([1.0, 1.0, 1.0, 1.0]),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::IDENTITY,
            blend: BlendMode::Normal,
        };
        out.extend([Command::MaskBegin, Command::Draw(clip.clone()), Command::MaskEnd]);
        for dx in [-w, w, 0.0] {
            out.extend(tinted(SHOP_TITLE_SHINE, dx));
        }
        credit_coin(out, pictures, coin_x, cy, coin_r, SHOP_TITLE_SHINE, alpha, true);
        out.extend([Command::MaskPopBegin, Command::Draw(clip), Command::MaskPopEnd]);
    }
    // (a glint at the coin's top right: a four-pointed star turning, shrinking and growing as it turns)
    let spin = elapsed * 2.2;
    let beat = 0.5 + 0.5 * (elapsed * 3.3).sin();
    let size = coin_r * (0.42 + 0.5 * beat) * (1.0 + 1.2 * flare);
    glint(out, pictures, gx, gy, size, spin, (alpha * (0.55 + 0.45 * beat + 0.45 * flare)).min(alpha));
}

/// The credit coin's pictures (its colours; its shape alone, for the shine), and the glint's, in the library (and the
/// pictures they were, to know they're still there).
static CREDIT_ICONS: std::sync::Mutex<Option<[(crate::library::ImageId, usize); 3]>> = std::sync::Mutex::new(None);
const CREDIT_PX: u32 = 192;
const GLINT_PX: u32 = 160;

fn credit_images(lib: &Library) -> Option<[crate::library::ImageId; 3]> {
    let kept = CREDIT_ICONS.lock().ok().and_then(|s| *s)?;
    let here = |(id, key): (crate::library::ImageId, usize)| {
        lib.images().get(id).is_some_and(|i| Arc::as_ptr(i) as usize == key)
    };
    kept.iter().all(|k| here(*k)).then(|| kept.map(|k| k.0))
}

/// The credit coin as a picture, drawn smooth (each pixel 6 by 6 points): a gold face lit from its top left, a fine
/// darker edge round it, the credits' symbol struck in it (a bold half ring round its left, its ends cut straight just
/// left of its middle) in a deeper gold with a light edge under it. `shape`: white, its shape alone.
fn credit_coin_picture(shape: bool) -> crate::image::ImageData {
    let n = CREDIT_PX;
    const SS: u32 = 6;
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    let gold = SHOP_TITLE_GOLD;
    for py in 0..n {
        for px in 0..n {
            let (mut sum, mut cover) = ([0.0f32; 3], 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    // (-1 to 1 across the picture; the coin's edge at 0.96)
                    let u = ((px as f32 + (sx as f32 + 0.5) / SS as f32) / n as f32) * 2.0 - 1.0;
                    let v = ((py as f32 + (sy as f32 + 0.5) / SS as f32) / n as f32) * 2.0 - 1.0;
                    let rho = u.hypot(v) / 0.96;
                    if rho > 1.0 {
                        continue;
                    }
                    cover += 1;
                    let c = if shape {
                        [1.0, 1.0, 1.0]
                    } else {
                        // (lit from the top left: lighter there, deeper to the bottom right)
                        let lit = 1.0 + 0.16 * (-(u + v) * std::f32::consts::FRAC_1_SQRT_2);
                        let mut c = gold.map(|g| (g * lit).min(1.0));
                        let (cu, cv) = (u / 0.96, v / 0.96);
                        if rho > 0.9 {
                            // (its edge: a darker band)
                            c = [c[0] * 0.78, c[1] * 0.68, c[2] * 0.5];
                        } else if (0.533..=0.757).contains(&rho) && cu <= -0.043 {
                            // (the symbol: struck deeper)
                            c = [gold[0] * 0.66, gold[1] * 0.56, gold[2] * 0.32];
                        } else if (0.757..=0.80).contains(&rho) && cu <= -0.043 && cv > 0.0 {
                            // (the light edge of its cut, below it)
                            c = [1.0, 0.92, 0.6];
                        }
                        c
                    };
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                }
            }
            if cover == 0 {
                continue;
            }
            let i = ((py * n + px) * 4) as usize;
            for k in 0..3 {
                rgba[i + k] = (sum[k] / cover as f32 * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            rgba[i + 3] = (cover * 255 / (SS * SS)) as u8;
        }
    }
    crate::image::ImageData { width: n, height: n, rgba, source: "port: credit coin".into() }
}

/// The glint as a picture: a white four-pointed star, its points long and fine, a soft light round its middle; smooth.
fn glint_picture() -> crate::image::ImageData {
    let n = GLINT_PX;
    let mut rgba = vec![0u8; (n * n * 4) as usize];
    for py in 0..n {
        for px in 0..n {
            let u = (px as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let v = (py as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            // (each point: bright along its axis, thinning to nothing at its tip)
            let ray = |along: f32, across: f32| -> f32 {
                let a = along.abs();
                if a >= 1.0 {
                    return 0.0;
                }
                let width = 0.075 * (1.0 - a).powf(1.4) + 0.004;
                (1.0 - (across.abs() / width)).clamp(0.0, 1.0).powf(0.8) * (1.0 - a).powf(0.35)
            };
            let star = ray(u, v).max(ray(v, u));
            let r = u.hypot(v);
            let glow = (1.0 - r / 0.55).clamp(0.0, 1.0).powi(2) * 0.6;
            let core = (1.0 - r / 0.12).clamp(0.0, 1.0);
            let a = star.max(glow).max(core).clamp(0.0, 1.0);
            let i = ((py * n + px) * 4) as usize;
            // (white at its middle and along its points, a warm light round it)
            let warm = (glow * (1.0 - star.max(core))).clamp(0.0, 1.0);
            rgba[i] = 255;
            rgba[i + 1] = (255.0 * (1.0 - 0.06 * warm)) as u8;
            rgba[i + 2] = (255.0 * (1.0 - 0.35 * warm)) as u8;
            rgba[i + 3] = (a * 255.0).round() as u8;
        }
    }
    crate::image::ImageData { width: n, height: n, rgba, source: "port: glint".into() }
}

/// A picture of the library's (`px` its size) drawn smooth, its middle at (`cx`, `cy`), `size` across, turned `angle`,
/// tinted (`tint`, its alpha with it).
#[allow(clippy::too_many_arguments)]
fn picture_at(
    out: &mut Vec<Command>,
    image: crate::library::ImageId,
    px: u32,
    cx: f32,
    cy: f32,
    size: f32,
    angle: f32,
    tint: [f32; 4],
) {
    let k = size / px as f32;
    let (c, s) = (angle.cos(), angle.sin());
    let rot = Mat2d { a: c, b: s, c: -s, d: c, tx: 0.0, ty: 0.0 };
    let matrix = Mat2d::translate(cx, cy)
        .mul(&rot)
        .mul(&Mat2d::scale(k, k))
        .mul(&Mat2d::translate(-(px as f32) * 0.5, -(px as f32) * 0.5));
    let p = px as f32;
    let corners = [(0.0, 0.0), (p, 0.0), (p, p), (0.0, p)].map(|(x, y)| {
        let (x, y) = matrix.apply(x, y);
        [x, y]
    });
    let mesh = Mesh { vertices: corners.to_vec(), indices: vec![0, 1, 2, 0, 2, 3], paint: Vec::new() };
    out.push(Command::Draw(DrawItem {
        mesh: Arc::new(mesh),
        paint: Paint::Bitmap {
            bitmap: crate::library::BitmapDef::of_rect(image, [0, 0, px, px]),
            matrix,
            repeat: false,
            smooth: true,
        },
        transform: Mat2d::IDENTITY,
        cxform: Cxform { mult: tint, add: [0.0; 4] },
        blend: BlendMode::Normal,
    }));
}

/// The credit symbol on a coin (`r` its radius), as its picture (smooth); the shine's (`flat`) its shape alone in the
/// shine's colour. No pictures yet: plain shapes meanwhile.
#[allow(clippy::too_many_arguments)]
fn credit_coin(
    out: &mut Vec<Command>,
    pictures: Option<[crate::library::ImageId; 3]>,
    cx: f32,
    cy: f32,
    r: f32,
    colour: [f32; 3],
    a: f32,
    flat: bool,
) {
    // (the picture's coin 0.96 of it across)
    if let Some(p) = pictures {
        let (image, tint) =
            if flat { (p[1], [colour[0], colour[1], colour[2], a]) } else { (p[0], [1.0, 1.0, 1.0, a]) };
        picture_at(out, image, CREDIT_PX, cx, cy, r * 2.0 / 0.96, 0.0, tint);
        return;
    }
    solid(out, ellipse_fill(cx, cy, r, r), colour, a);
}

/// A glint (`size` its points' reach) turned `angle`: its picture, smooth.
fn glint(
    out: &mut Vec<Command>,
    pictures: Option<[crate::library::ImageId; 3]>,
    cx: f32,
    cy: f32,
    size: f32,
    angle: f32,
    a: f32,
) {
    if size <= 0.0 || a <= 0.0 {
        return;
    }
    let Some(p) = pictures else { return };
    picture_at(out, p[2], GLINT_PX, cx, cy, size * 2.0, angle, [1.0, 1.0, 1.0, a]);
}

/// The shop's suits button's picture: a hooded zip jacket (x and y 0 to 1): its pieces, filled together; then its
/// neck opening, its zip, drawstrings and pockets, and the lines between its sleeves' cuffs and its hem, cut out of it
/// (lines: their ends and width).
const JACKET_FILLS: &[&[(f32, f32)]] = &[
    &[
        (0.360, 0.300),
        (0.344, 0.299),
        (0.329, 0.296),
        (0.317, 0.290),
        (0.307, 0.283),
        (0.299, 0.273),
        (0.293, 0.261),
        (0.290, 0.246),
        (0.288, 0.230),
        (0.287, 0.190),
        (0.287, 0.173),
        (0.288, 0.158),
        (0.291, 0.144),
        (0.294, 0.131),
        (0.299, 0.120),
        (0.305, 0.110),
        (0.313, 0.102),
        (0.321, 0.095),
        (0.329, 0.090),
        (0.338, 0.084),
        (0.349, 0.079),
        (0.359, 0.074),
        (0.371, 0.070),
        (0.384, 0.066),
        (0.397, 0.063),
        (0.411, 0.060),
        (0.426, 0.058),
        (0.439, 0.057),
        (0.454, 0.055),
        (0.470, 0.054),
        (0.485, 0.054),
        (0.500, 0.053),
        (0.515, 0.054),
        (0.530, 0.054),
        (0.546, 0.055),
        (0.561, 0.057),
        (0.574, 0.058),
        (0.589, 0.060),
        (0.603, 0.063),
        (0.616, 0.066),
        (0.629, 0.070),
        (0.641, 0.074),
        (0.651, 0.079),
        (0.662, 0.084),
        (0.671, 0.090),
        (0.679, 0.095),
        (0.687, 0.102),
        (0.695, 0.110),
        (0.701, 0.120),
        (0.706, 0.131),
        (0.709, 0.144),
        (0.712, 0.158),
        (0.713, 0.173),
        (0.713, 0.190),
        (0.712, 0.230),
        (0.710, 0.246),
        (0.707, 0.261),
        (0.701, 0.273),
        (0.693, 0.283),
        (0.683, 0.290),
        (0.671, 0.296),
        (0.656, 0.299),
        (0.640, 0.300),
    ],
    &[
        (0.269, 0.300),
        (0.270, 0.291),
        (0.272, 0.282),
        (0.275, 0.276),
        (0.280, 0.270),
        (0.285, 0.266),
        (0.292, 0.262),
        (0.301, 0.261),
        (0.310, 0.260),
        (0.690, 0.260),
        (0.699, 0.261),
        (0.708, 0.262),
        (0.715, 0.266),
        (0.720, 0.270),
        (0.725, 0.276),
        (0.728, 0.282),
        (0.730, 0.291),
        (0.731, 0.300),
        (0.744, 0.790),
        (0.744, 0.800),
        (0.744, 0.810),
        (0.743, 0.820),
        (0.742, 0.830),
        (0.741, 0.840),
        (0.739, 0.849),
        (0.738, 0.859),
        (0.735, 0.869),
        (0.730, 0.891),
        (0.727, 0.900),
        (0.723, 0.908),
        (0.718, 0.915),
        (0.712, 0.921),
        (0.706, 0.926),
        (0.698, 0.929),
        (0.690, 0.931),
        (0.680, 0.933),
        (0.540, 0.942),
        (0.530, 0.943),
        (0.520, 0.943),
        (0.510, 0.944),
        (0.500, 0.944),
        (0.490, 0.944),
        (0.480, 0.943),
        (0.470, 0.943),
        (0.460, 0.942),
        (0.320, 0.933),
        (0.310, 0.931),
        (0.302, 0.929),
        (0.294, 0.926),
        (0.288, 0.921),
        (0.282, 0.915),
        (0.277, 0.908),
        (0.273, 0.900),
        (0.270, 0.891),
        (0.265, 0.869),
        (0.262, 0.859),
        (0.261, 0.849),
        (0.259, 0.840),
        (0.258, 0.830),
        (0.257, 0.820),
        (0.256, 0.810),
        (0.256, 0.800),
        (0.256, 0.790),
    ],
    &[
        (0.672, 0.269),
        (0.670, 0.257),
        (0.670, 0.248),
        (0.671, 0.241),
        (0.675, 0.236),
        (0.680, 0.233),
        (0.687, 0.232),
        (0.697, 0.233),
        (0.707, 0.236),
        (0.763, 0.254),
        (0.774, 0.259),
        (0.785, 0.264),
        (0.795, 0.270),
        (0.804, 0.277),
        (0.812, 0.285),
        (0.820, 0.294),
        (0.827, 0.304),
        (0.833, 0.315),
        (0.887, 0.420),
        (0.892, 0.432),
        (0.898, 0.443),
        (0.903, 0.454),
        (0.908, 0.466),
        (0.912, 0.477),
        (0.917, 0.489),
        (0.921, 0.501),
        (0.925, 0.513),
        (0.970, 0.652),
        (0.973, 0.664),
        (0.976, 0.676),
        (0.978, 0.687),
        (0.979, 0.698),
        (0.980, 0.709),
        (0.980, 0.720),
        (0.980, 0.730),
        (0.978, 0.740),
        (0.977, 0.750),
        (0.975, 0.759),
        (0.971, 0.768),
        (0.967, 0.775),
        (0.962, 0.782),
        (0.956, 0.788),
        (0.949, 0.793),
        (0.941, 0.796),
        (0.932, 0.799),
        (0.923, 0.801),
        (0.914, 0.803),
        (0.904, 0.804),
        (0.895, 0.805),
        (0.885, 0.806),
        (0.875, 0.805),
        (0.866, 0.804),
        (0.856, 0.803),
        (0.847, 0.801),
        (0.838, 0.799),
        (0.829, 0.796),
        (0.821, 0.792),
        (0.813, 0.787),
        (0.807, 0.780),
        (0.801, 0.772),
        (0.796, 0.763),
        (0.792, 0.753),
        (0.788, 0.741),
        (0.742, 0.549),
        (0.739, 0.536),
        (0.736, 0.524),
        (0.733, 0.512),
        (0.730, 0.500),
        (0.727, 0.488),
        (0.724, 0.476),
        (0.721, 0.464),
        (0.718, 0.451),
    ],
    &[
        (0.282, 0.451),
        (0.279, 0.464),
        (0.276, 0.476),
        (0.273, 0.488),
        (0.270, 0.500),
        (0.267, 0.512),
        (0.264, 0.524),
        (0.261, 0.536),
        (0.258, 0.549),
        (0.212, 0.741),
        (0.208, 0.753),
        (0.204, 0.763),
        (0.199, 0.772),
        (0.193, 0.780),
        (0.187, 0.787),
        (0.179, 0.792),
        (0.171, 0.796),
        (0.162, 0.799),
        (0.153, 0.801),
        (0.144, 0.803),
        (0.134, 0.804),
        (0.125, 0.805),
        (0.115, 0.806),
        (0.105, 0.805),
        (0.096, 0.804),
        (0.086, 0.803),
        (0.077, 0.801),
        (0.068, 0.799),
        (0.059, 0.796),
        (0.051, 0.793),
        (0.044, 0.788),
        (0.038, 0.782),
        (0.033, 0.775),
        (0.029, 0.768),
        (0.025, 0.759),
        (0.023, 0.750),
        (0.022, 0.740),
        (0.020, 0.730),
        (0.020, 0.720),
        (0.020, 0.709),
        (0.021, 0.698),
        (0.022, 0.687),
        (0.024, 0.676),
        (0.027, 0.664),
        (0.030, 0.652),
        (0.075, 0.513),
        (0.079, 0.501),
        (0.083, 0.489),
        (0.088, 0.477),
        (0.092, 0.466),
        (0.097, 0.454),
        (0.102, 0.443),
        (0.108, 0.432),
        (0.113, 0.420),
        (0.167, 0.315),
        (0.173, 0.304),
        (0.180, 0.294),
        (0.188, 0.285),
        (0.196, 0.277),
        (0.205, 0.270),
        (0.215, 0.264),
        (0.226, 0.259),
        (0.237, 0.254),
        (0.293, 0.236),
        (0.303, 0.233),
        (0.313, 0.232),
        (0.320, 0.233),
        (0.325, 0.236),
        (0.329, 0.241),
        (0.330, 0.248),
        (0.330, 0.257),
        (0.328, 0.269),
    ],
    &[
        (0.870, 0.799),
        (0.869, 0.795),
        (0.869, 0.791),
        (0.870, 0.787),
        (0.871, 0.784),
        (0.873, 0.782),
        (0.876, 0.780),
        (0.880, 0.779),
        (0.885, 0.778),
        (0.945, 0.772),
        (0.950, 0.772),
        (0.954, 0.772),
        (0.957, 0.774),
        (0.960, 0.775),
        (0.963, 0.778),
        (0.965, 0.781),
        (0.966, 0.785),
        (0.967, 0.790),
        (0.973, 0.870),
        (0.973, 0.875),
        (0.973, 0.879),
        (0.972, 0.883),
        (0.970, 0.886),
        (0.967, 0.889),
        (0.964, 0.891),
        (0.960, 0.893),
        (0.955, 0.894),
        (0.915, 0.901),
        (0.910, 0.902),
        (0.906, 0.902),
        (0.902, 0.901),
        (0.899, 0.899),
        (0.896, 0.897),
        (0.894, 0.894),
        (0.892, 0.890),
        (0.890, 0.886),
    ],
    &[
        (0.110, 0.886),
        (0.108, 0.890),
        (0.106, 0.894),
        (0.104, 0.897),
        (0.101, 0.899),
        (0.098, 0.901),
        (0.094, 0.902),
        (0.090, 0.902),
        (0.085, 0.901),
        (0.045, 0.894),
        (0.040, 0.893),
        (0.036, 0.891),
        (0.033, 0.889),
        (0.030, 0.886),
        (0.028, 0.883),
        (0.027, 0.879),
        (0.027, 0.875),
        (0.027, 0.870),
        (0.033, 0.790),
        (0.034, 0.785),
        (0.035, 0.781),
        (0.037, 0.778),
        (0.040, 0.775),
        (0.043, 0.774),
        (0.046, 0.772),
        (0.050, 0.772),
        (0.055, 0.772),
        (0.115, 0.778),
        (0.120, 0.779),
        (0.124, 0.780),
        (0.127, 0.782),
        (0.129, 0.784),
        (0.130, 0.787),
        (0.131, 0.791),
        (0.131, 0.795),
        (0.130, 0.799),
    ],
];
const JACKET_HOLES: &[&[(f32, f32)]] = &[&[
    (0.419, 0.153),
    (0.418, 0.147),
    (0.417, 0.141),
    (0.418, 0.136),
    (0.420, 0.132),
    (0.423, 0.129),
    (0.427, 0.127),
    (0.433, 0.125),
    (0.440, 0.125),
    (0.560, 0.125),
    (0.567, 0.125),
    (0.573, 0.127),
    (0.577, 0.129),
    (0.580, 0.132),
    (0.582, 0.136),
    (0.583, 0.141),
    (0.582, 0.147),
    (0.581, 0.153),
    (0.574, 0.172),
    (0.572, 0.179),
    (0.569, 0.186),
    (0.567, 0.193),
    (0.564, 0.199),
    (0.561, 0.206),
    (0.558, 0.213),
    (0.554, 0.220),
    (0.551, 0.226),
    (0.514, 0.294),
    (0.511, 0.299),
    (0.507, 0.304),
    (0.504, 0.306),
    (0.500, 0.307),
    (0.496, 0.306),
    (0.493, 0.304),
    (0.489, 0.299),
    (0.486, 0.294),
    (0.449, 0.226),
    (0.446, 0.220),
    (0.442, 0.213),
    (0.439, 0.206),
    (0.436, 0.199),
    (0.433, 0.193),
    (0.431, 0.186),
    (0.428, 0.179),
    (0.426, 0.172),
]];
#[allow(clippy::type_complexity)]
const JACKET_LINES: &[((f32, f32), (f32, f32), f32)] = &[
    ((0.860, 0.780), (0.970, 0.770), 0.014),
    ((0.140, 0.780), (0.030, 0.770), 0.014),
    ((0.260, 0.830), (0.740, 0.830), 0.014),
    ((0.500, 0.310), (0.500, 0.945), 0.016),
    ((0.452, 0.255), (0.447, 0.385), 0.012),
    ((0.548, 0.255), (0.553, 0.385), 0.012),
    ((0.370, 0.585), (0.315, 0.750), 0.026),
    ((0.630, 0.585), (0.685, 0.750), 0.026),
];
/// The drawstrings' ends (round).
const JACKET_DOTS: &[(f32, f32, f32)] = &[(0.447, 0.390, 0.013), (0.553, 0.390, 0.013)];

/// The gear button's goggles, from the front: the frame round its one wide lens (a notch for the nose), the lens
/// tinted, the strap's ends either side; each solid, in its colour as it shows over the button (as the jacket), its
/// curves fine.
fn goggles(out: &mut Vec<Command>, r: RectF, c: [f32; 3], bg: [f32; 3], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let under = [bg[0] * a, bg[1] * a, bg[2] * a];
    let shade = |t: f32| {
        let k = a * t;
        [c[0] * k + under[0] * (1.0 - k), c[1] * k + under[1] * (1.0 - k), c[2] * k + under[2] * (1.0 - k)]
    };
    // (a rounded rectangle's outline (a superellipse), finely, its bottom's middle raised in a smooth arch (a cosine's
    // hump, `width` either side of the middle) for the nose)
    let outline = |rx: f32, ry: f32, notch: f32, width: f32| -> Vec<(f32, f32)> {
        const N: usize = 480;
        (0..N)
            .map(|k| {
                let t = std::f32::consts::TAU * k as f32 / N as f32;
                let (cs, sn) = (t.cos(), t.sin());
                let e = 2.0 / 3.2;
                let x = 0.5 + rx * cs.signum() * cs.abs().powf(e);
                let mut y = 0.5 + ry * sn.signum() * sn.abs().powf(e);
                let u = (x - 0.5) / width;
                if sn > 0.0 && u.abs() < 1.0 {
                    y -= notch * (0.5 + 0.5 * (std::f32::consts::PI * u).cos());
                }
                (x, y)
            })
            .collect()
    };
    let mut frame: Vec<[(f32, f32); 3]> = box_quad(0.02, 0.44, 0.11, 0.56).to_vec();
    frame.extend(box_quad(0.89, 0.44, 0.98, 0.56));
    // (each outline seen whole from a point inside it, above the nose: a fan from there, quick to make)
    let fan = |p: Vec<(f32, f32)>| -> Vec<[(f32, f32); 3]> {
        (0..p.len()).map(|k| [(0.5, 0.45), p[k], p[(k + 1) % p.len()]]).collect()
    };
    frame.extend(fan(outline(0.41, 0.22, 0.10, 0.15)));
    solid(out, box_shape(r, &frame), shade(1.0), 1.0);
    solid(out, box_shape(r, &fan(outline(0.34, 0.15, 0.08, 0.13))), shade(0.35), 1.0);
}

/// The suits button's jacket: its pieces in the picture's colour, its cut-outs in the button's, both solid (each as
/// it shows over the button, faded or not, the button over the black panel): its pieces overlapping, and its cut-outs
/// over them, show as one shape with holes.
fn jacket(out: &mut Vec<Command>, r: RectF, c: [f32; 3], bg: [f32; 3], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let under = [bg[0] * a, bg[1] * a, bg[2] * a];
    let ink = [c[0] * a + under[0] * (1.0 - a), c[1] * a + under[1] * (1.0 - a), c[2] * a + under[2] * (1.0 - a)];
    let mut fill = Vec::new();
    for p in JACKET_FILLS {
        fill.extend(polygon_tris(p));
    }
    solid(out, box_shape(r, &fill), ink, 1.0);
    let mut holes = Vec::new();
    for p in JACKET_HOLES {
        holes.extend(polygon_tris(p));
    }
    for &((x0, y0), (x1, y1), w) in JACKET_LINES {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let l = (dx * dx + dy * dy).sqrt().max(1e-6);
        let (nx, ny) = (-dy / l * w * 0.5, dx / l * w * 0.5);
        let (p0, p1, p2, p3) = ((x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny));
        holes.extend([[p0, p1, p2], [p0, p2, p3]]);
    }
    for &(x, y, rad) in JACKET_DOTS {
        holes.extend(box_ellipse(x, y, rad, rad, 0.0));
    }
    solid(out, box_shape(r, &holes), under, 1.0);
}

/// A simple polygon's (no edges crossing) triangles, none overlapping (cut off an ear at a time).
fn polygon_tris(points: &[(f32, f32)]) -> Vec<[(f32, f32); 3]> {
    let mut idx: Vec<usize> = (0..points.len()).collect();
    let area: f32 = (0..points.len())
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum();
    if area < 0.0 {
        idx.reverse();
    }
    let cross = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let inside = |p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
        cross(a, b, p) > 0.0 && cross(b, c, p) > 0.0 && cross(c, a, p) > 0.0
    };
    let mut tris = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < 10_000 {
        guard += 1;
        let n = idx.len();
        let mut cut = None;
        for i in 0..n {
            let (a, b, c) = (points[idx[(i + n - 1) % n]], points[idx[i]], points[idx[(i + 1) % n]]);
            if cross(a, b, c) <= 1e-7 {
                continue;
            }
            let blocked = idx.iter().any(|&k| {
                let p = points[k];
                p != a && p != b && p != c && inside(p, a, b, c)
            });
            if !blocked {
                tris.push([a, b, c]);
                cut = Some(i);
                break;
            }
        }
        match cut {
            Some(i) => {
                idx.remove(i);
            }
            None => break,
        }
    }
    if idx.len() == 3 {
        tris.push([points[idx[0]], points[idx[1]], points[idx[2]]]);
    }
    tris
}

fn view_more_button(v: &ViewMoreCell, here: &Inherited, out: &mut Vec<Command>) {
    let Some(inv) = v.applied.inverse() else { return };
    let r = v.target.transform(&here.xf.mul(&inv));
    let alpha = here.cx.mult[3].clamp(0.0, 1.0);
    if r.is_empty() || r.width() < 2.0 || alpha <= 0.001 {
        return;
    }
    let mut fill = Mesh::default();
    quad(&mut fill, [r.x0, r.y0, r.x1, r.y1]);
    solid(out, fill, if v.lit { VIEW_MORE_LIT_FILL } else { VIEW_MORE_FILL }, alpha);
    let px = (r.width() / 36.0).clamp(0.5, 4.0);
    if v.lit {
        // (the glow inside, pulsing: soft frames growing in from the edge)
        let t = PULSE_START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
        let pulse = 0.55 + 0.45 * (t * std::f32::consts::TAU / 1.2).sin();
        let layers = 8;
        for i in 0..layers {
            let f = 1.0 - i as f32 / layers as f32;
            let w = px * 1.5;
            solid(out, inner_ring(r, i as f32 * w, w), VIEW_MORE_LIT_GLOW, 0.5 * f * f * pulse * alpha);
        }
        solid(out, inner_ring(r, 0.0, (px * 1.5).max(1.0)), VIEW_MORE_LIT_EDGE, alpha);
    }
    // (the plus: the bar across, and the upright's two halves above and below it, none of it drawn twice)
    let (cx, cy) = ((r.x0 + r.x1) * 0.5, (r.y0 + r.y1) * 0.5);
    let arm = (r.width() * 0.3).min(r.height() * 0.2).max(3.0);
    let half = (arm * 0.16).max(1.0);
    let mut plus = Mesh::default();
    for q in [
        [cx - arm, cy - half, cx + arm, cy + half],
        [cx - half, cy - arm, cx + half, cy - half],
        [cx - half, cy + half, cx + half, cy + arm],
    ] {
        quad(&mut plus, q);
    }
    solid(out, plus, if v.lit { [0.0; 3] } else { [1.0; 3] }, alpha);
}

/// The item information's stat bars (each `mcStat0`..`mcStat2`, under the panel with `mcStatsDimmer`), as last found.
static STAT_CLIPS: std::sync::Mutex<(Vec<InstanceId>, u32)> = std::sync::Mutex::new((Vec::new(), 0));

/// The item information's stats: its item's (each its stat and number) and names (in the order its bars are), and the
/// compared item's (what's equipped in its place), as last given (`equipment::info::fill_entry`,
/// `equipment::actions::compare_with_slot`, the shop's `show_board_stats`).
#[derive(Clone, Default)]
struct StatNumbers {
    numbers: Vec<(i64, i64, i64)>,
    names: Vec<String>,
    compared: Vec<(i64, i64, i64)>,
}

static STAT_NUMBERS: std::sync::Mutex<Option<StatNumbers>> = std::sync::Mutex::new(None);

pub fn set_stat_numbers(numbers: Vec<(i64, i64, i64)>, names: Vec<String>) {
    if let Ok(mut n) = STAT_NUMBERS.lock() {
        let n = n.get_or_insert_with(StatNumbers::default);
        n.numbers = numbers;
        n.names = names;
    }
}

pub fn set_compared_stat_numbers(v: Vec<(i64, i64, i64)>) {
    if let Ok(mut n) = STAT_NUMBERS.lock() {
        n.get_or_insert_with(StatNumbers::default).compared = v;
    }
}

/// A port addition: the item information's stats each "Speed: 35" (the bar's `mcTitle.label`), and the difference
/// from what's equipped in its place (the same stat: green "+" more, red "-" less), right-aligned at the right end of
/// its bar on the title's line (a gap right of the title's text, where the bar's short), in the menus' own field for
/// it (`mcStatValue.txt`: outside the title, so not tinted with it). Run after the menus each frame.
pub fn relayout_stat_numbers(lib: &mut Library, player: &mut Player) {
    // (the Enhanced Menus mod off: nothing done)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    let Ok(mut guard) = STAT_CLIPS.lock() else { return };
    let StatNumbers { numbers, names, compared } = STAT_NUMBERS.lock().ok().and_then(|n| n.clone()).unwrap_or_default();
    let (clips, since) = &mut *guard;
    let is_stat = |player: &Player, id: InstanceId| {
        player.get(id).is_some_and(|i| matches!(i.name.as_str(), "mcStat0" | "mcStat1" | "mcStat2"))
            && find_below(player, id, "mcTitle", 1).is_some()
            && bar_of(player, id).is_some()
    };
    clips.retain(|&c| is_stat(player, c));
    *since += 1;
    // (looked for again now and then: often while there are none (a screen with them coming up), less when there are)
    if *since >= (if clips.is_empty() { 10 } else { 60 }) {
        *since = 0;
        let mut found = Vec::new();
        let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
        while let Some((id, depth)) = stack.pop() {
            if player.get(id).is_some_and(|i| i.name == "mcStatsDimmer") {
                if let Some(panel) = player.get(id).and_then(|i| i.parent) {
                    found.extend(player.children(panel).into_iter().map(|(_, c)| c).filter(|&c| is_stat(player, c)));
                }
                continue;
            }
            if depth < 16 {
                stack.extend(player.children(id).into_iter().map(|(_, c)| (c, depth + 1)));
            }
        }
        *clips = found;
    }
    for &stat in clips.iter() {
        let Some(row) = player.get(stat).and_then(|i| i.name.strip_prefix("mcStat")?.parse::<usize>().ok()) else {
            continue;
        };
        let (Some(title), Some(backer)) = (find_below(player, stat, "mcTitle", 1), bar_of(player, stat)) else {
            continue;
        };
        let Some(label) = find_below(player, title, "label", 1) else { continue };
        // (the title: its name and number)
        if let (Some(name), Some(&(_, n, _))) = (names.get(row), numbers.get(row)) {
            let want = format!("{name}: {n}");
            if player.text(label).is_some_and(|t| t != want) {
                player.set_text(lib, label, &want, false);
            }
        }
        // (an earlier build's own field for the number: none now)
        if let Some(old) = find_below(player, title, "__paStatNumber", 1)
            && let Some(o) = player.get_mut(old)
        {
            o.visible = false;
        }
        let Some(value) = find_below(player, stat, "mcStatValue", 1) else { continue };
        let Some(txt) = find_below(player, value, "txt", 1) else { continue };
        // (the difference: the same stat's, the item's less what's equipped there's)
        let same = match (numbers.get(row), compared.get(row)) {
            (Some(&(t, a, pa)), Some(&(u, b, pb))) if t == u => Some((a - b, pa, pb)),
            _ => None,
        };
        let diff = same.map_or(0, |s| s.0);
        // (the bar: what's equipped's length, the difference on its end (green, longer) or off its end (red,
        // shorter)), as the menus draw it comparing)
        match (same, numbers.get(row)) {
            (Some((_, pa, pb)), _) => compare_bar(lib, player, stat, backer, pa, pb),
            (None, Some(&(_, _, pa))) => compare_bar(lib, player, stat, backer, pa, pa),
            _ => {}
        }
        let shown = diff != 0 && player.get(label).is_some_and(|i| i.visible);
        if let Some(v) = player.get_mut(value) {
            v.visible = shown;
            v.cxform = Cxform::IDENTITY;
        }
        if !shown {
            continue;
        }
        let want = if diff > 0 {
            format!("<font color=\"#2FB002\">+{diff}</font>")
        } else {
            format!("<font color=\"#C93D3D\">-{}</font>", diff.abs())
        };
        if player.text_state(txt).is_some_and(|t| t.source != want) {
            player.set_text(lib, txt, &want, true);
        }
        // (placed: its text's right at the bar's right end, else a gap right of the title's text; on the title's line)
        let (Some(bi), Some(ti), Some(li), Some(vi), Some(xi)) =
            (player.get(backer), player.get(title), player.get(label), player.get(value), player.get(txt))
        else {
            continue;
        };
        let (bm, tm, lm, vm, xm) = (bi.matrix, ti.matrix, li.matrix, vi.matrix, xi.matrix);
        let bar = player.local_bounds(lib, backer).transform(&bm);
        let lb = player.local_bounds(lib, label);
        let xb = player.local_bounds(lib, txt);
        if bar.is_empty() || lb.is_empty() || xb.is_empty() {
            continue;
        }
        let g = crate::text::GUTTER;
        let label_w = player.text_state(label).map_or(0.0, |t| t.layout.text_width);
        let diff_w = player.text_state(txt).map_or(0.0, |t| t.layout.text_width);
        // (the title's text's right and top, in the stat's space)
        let to_stat = tm.mul(&lm);
        let (label_right, label_top) = to_stat.apply(lb.x0 + g + label_w, lb.y0);
        let gap = 8.0 * 20.0;
        let right = bar.x1.max(label_right + gap + vm.a * xm.a * diff_w);
        // (the difference's text's right and top in its clip's space: the text left-aligned in its field)
        let (text_right, text_top) = xm.apply(xb.x0 + g + diff_w, xb.y0);
        if let Some(v) = player.get_mut(value) {
            v.matrix.tx = right - vm.a * text_right;
            v.matrix.ty = label_top - vm.d * text_top;
            v.transformed_by_script = true;
        }
    }
}

/// A stat's bar: its `mcBacker` (or, as its timeline has it later, `mcBacker_green`).
fn bar_of(player: &Player, stat: InstanceId) -> Option<InstanceId> {
    find_below(player, stat, "mcBacker", 1).or_else(|| find_below(player, stat, "mcBacker_green", 1))
}

/// The header's first breadcrumb (`mcCrumb0` in `mcBreadcrumb`: EXPLORE) on the equipment screen, as last found.
static GEAR_CRUMB: std::sync::Mutex<(Option<InstanceId>, u32)> = std::sync::Mutex::new((None, 0));

/// The header's first breadcrumb (the gear steps' view lined up under its box): looked for again now and then while
/// it's not there.
fn gear_crumb(player: &Player) -> Option<InstanceId> {
    let ok = |id: InstanceId| {
        player.get(id).is_some_and(|i| {
            i.name == "mcCrumb0" && i.parent.and_then(|p| player.get(p)).is_some_and(|p| p.name == "mcBreadcrumb")
        })
    };
    let mut guard = GEAR_CRUMB.lock().ok()?;
    if let Some(c) = guard.0.filter(|&c| ok(c)) {
        return Some(c);
    }
    guard.0 = None;
    guard.1 = guard.1.wrapping_add(1);
    if guard.1 % 15 != 1 {
        return None;
    }
    let mut stack: Vec<(InstanceId, usize)> = player.levels.values().map(|&r| (r, 0)).collect();
    while let Some((id, depth)) = stack.pop() {
        if ok(id) {
            guard.0 = Some(id);
            return Some(id);
        }
        if depth < 14 {
            stack.extend(player.children(id).into_iter().map(|(_, c)| (c, depth + 1)));
        }
    }
    None
}

/// A stat's bar drawn comparing (as the menus draw it, when they compare): its fill (`mcFill`) what's equipped's length
/// (`was`, of 100), and its difference (`mcFillDelta`) from the fill's end to the item's (`now`): on past it, green,
/// longer; back over it, red, shorter; none, the same.
fn compare_bar(lib: &mut Library, player: &mut Player, stat: InstanceId, backer: InstanceId, now: i64, was: i64) {
    let (Some(fill), Some(delta)) = (find_below(player, stat, "mcFill", 1), find_below(player, stat, "mcFillDelta", 1))
    else {
        return;
    };
    let Some(bm) = player.get(backer).map(|i| i.matrix) else { return };
    let bar = player.local_bounds(lib, backer).transform(&bm);
    let (fl, dl) = (player.local_bounds(lib, fill), player.local_bounds(lib, delta));
    if bar.is_empty() || fl.is_empty() || dl.is_empty() || fl.width() < 1.0 || dl.width() < 1.0 {
        return;
    }
    let w = bar.width();
    let len = |p: i64| w * (p.clamp(0, 100) as f32) / 100.0;
    let (was_w, now_w) = (len(was), len(now));
    let Some(fm) = player.get(fill).map(|i| i.matrix) else { return };
    let left = fm.tx + fm.a * fl.x0;
    if let Some(f) = player.get_mut(fill) {
        f.matrix.a = (was_w / fl.width()).max(0.0);
        f.matrix.tx = left - f.matrix.a * fl.x0;
        f.transformed_by_script = true;
    }
    let (from, to) = (left + was_w.min(now_w), left + was_w.max(now_w));
    let green = now > was;
    if let Some(d) = player.get_mut(delta) {
        d.visible = now != was;
        d.matrix.a = ((to - from) / dl.width()).max(0.0);
        d.matrix.tx = from - d.matrix.a * dl.x0;
        // (green or red, as the menus colour it)
        let c: [u8; 3] = if green { [0x2F, 0xB0, 0x02] } else { [0xC9, 0x3D, 0x3D] };
        d.cxform.mult[..3].copy_from_slice(&[0.0; 3]);
        for k in 0..3 {
            d.cxform.add[k] = f32::from(c[k]) / 255.0;
        }
        d.transformed_by_script = true;
    }
}

#[cfg(test)]
mod hint_icon_tests {
    use super::*;

    #[test]
    fn every_hint_button_has_its_picture_on_both_controllers() {
        for name in HINT_ICON_NAMES {
            assert!(zacksly_icon(name).is_some_and(|i| i.width > 0 && i.height > 0), "{name}");
        }
        // (each PlayStation one the Xbox one's own, in the same place)
        for k in 0..HINT_ICON_NAMES.len() / 2 {
            let ps = playstation_icon_name(HINT_ICON_NAMES[k]);
            assert_eq!(ps.as_deref(), Some(HINT_ICON_NAMES[k + HINT_ICON_NAMES.len() / 2]));
        }
    }
}
