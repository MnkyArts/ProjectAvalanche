pub mod fade;
pub mod globe;
pub mod gpu;
pub mod movie;

use std::collections::HashMap;
use std::sync::Arc;

use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use ssx_assets::port_options::UiAntiAliasing;
use ssx_ui::display::{BlendMode, Player};
use ssx_ui::geom::Mat2d;
use ssx_ui::glyph::GlyphAtlas;
use ssx_ui::image::ImageData;
use ssx_ui::library::{ImageId, Library};
use ssx_ui::render::{Command, DrawItem, RenderList, Renderer, ScaleMode};
use ssx_ui::shape::{GradientKind, GradientPaint, Paint};

use crate::frame_task::FrameTask;

pub const GRADIENT_ROWS: usize = 256;
pub const DRAW_FLOATS: usize = 32;

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct UiPassSystems;

#[derive(Component, Clone, Copy, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct UiCamera;

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, ExtractResource)]
#[extract_app(RenderApp)]
pub struct UiEdges(pub UiAntiAliasing);

pub struct UiSceneState {
    pub lib: Library,
    pub player: Player,
    pub vm: Option<ssx_ui::avm1::Vm>,
    pub renderer: Renderer,
    pub playing: bool,
    pub scale_mode: ScaleMode,
    pub clear: Option<[f32; 3]>,
    pub hidden: bool,
    pub window_hidden: bool,
    pub last_cpu: std::time::Duration,
    glyph_atlas: Option<Arc<GlyphAtlas>>,
    opaque: ssx_ui::render::cover::OpaqueBitmaps,
    stack: u64,
}

impl UiSceneState {
    pub fn new(lib: Library, player: Player) -> Self {
        UiSceneState {
            lib,
            player,
            vm: None,
            renderer: Renderer::new(),
            playing: false,
            scale_mode: ScaleMode::NoBorder,
            clear: None,
            hidden: false,
            window_hidden: false,
            last_cpu: std::time::Duration::ZERO,
            glyph_atlas: None,
            opaque: Default::default(),
            stack: 0,
        }
    }

    pub fn new_stack(&mut self, lib: Library) {
        self.lib = lib;
        let generation = self.renderer.glyphs.atlas.generation + 1;
        let no_filters = self.renderer.no_filters;
        self.renderer = Renderer::new();
        self.renderer.glyphs.atlas.generation = generation;
        self.renderer.no_filters = no_filters;
        self.glyph_atlas = None;
        self.opaque = Default::default();
        self.stack += 1;
    }
}

#[derive(Resource)]
pub struct UiScene(FrameTask<UiSceneState, Built>);

impl UiScene {
    pub fn new(state: UiSceneState) -> Self {
        UiScene(FrameTask::new(state))
    }

    pub fn state(&mut self) -> Option<&mut UiSceneState> {
        self.0.settle()
    }
}

struct Built {
    frame: Option<UiFrame>,
    overlay_cpu: Option<std::time::Duration>,
}

struct OverlayInput {
    draws: Vec<ssx_ui::render::overlay::OverlayDraw>,
    font: String,
    images: Vec<Arc<ImageData>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiBlend {
    Normal,
    Add,
    Multiply,
    Subtract,
    Lighten,
    Darken,
}

impl UiBlend {
    pub const ALL: [UiBlend; 6] =
        [UiBlend::Normal, UiBlend::Add, UiBlend::Multiply, UiBlend::Subtract, UiBlend::Lighten, UiBlend::Darken];

    fn from_mode(b: BlendMode) -> Option<UiBlend> {
        Some(match b {
            BlendMode::Add => UiBlend::Add,
            BlendMode::Multiply => UiBlend::Multiply,
            BlendMode::Subtract => UiBlend::Subtract,
            BlendMode::Lighten => UiBlend::Lighten,
            BlendMode::Darken => UiBlend::Darken,
            BlendMode::Alpha | BlendMode::Erase => return None,
            _ => UiBlend::Normal,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiTexture {
    None,
    Image { image: ImageId, smooth: bool },
    Gradients,
    Glyphs,
    View { slot: u32, smooth: bool },
}

pub const VIEW_IMAGE_BASE: usize = 1 << 20;
pub const MAX_VIEW_SLOTS: u32 = 64;

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct UiViewImages(pub Vec<Option<AssetId<Image>>>);

#[derive(Clone, Copy, Debug)]
pub enum UiOp {
    Draw { draw: u32, first_index: u32, index_count: u32, base_vertex: i32, texture: UiTexture, blend: UiBlend },
    MaskBegin,
    MaskEnd,
    MaskPopBegin,
    MaskPopEnd,
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct UiFrame {
    pub viewport: UVec2,
    pub vertices: Arc<Vec<[f32; 2]>>,
    pub paint_coords: Arc<Vec<[f32; 2]>>,
    pub draw_ids: Arc<Vec<u32>>,
    pub indices: Arc<Vec<u32>>,
    pub draws: Arc<Vec<[f32; DRAW_FLOATS]>>,
    pub ops: Arc<Vec<UiOp>>,
    pub gradients: Arc<Vec<[u8; 4]>>,
    pub gradient_rows_used: u32,
    pub images: Arc<Vec<Arc<ImageData>>>,
    pub glyphs: Option<Arc<GlyphAtlas>>,
    pub clear: Option<[f32; 3]>,
    pub views: Arc<Vec<(u32, UVec2)>>,
    pub stack: u64,
}

impl UiFrame {
    pub fn triangle_count(&self) -> usize {
        let count = |ops: &[UiOp]| -> usize {
            ops.iter()
                .map(|o| match o {
                    UiOp::Draw { index_count, .. } => *index_count as usize / 3,
                    _ => 0,
                })
                .sum()
        };
        count(&self.ops)
    }
}

#[derive(Resource, Default)]
pub struct UiOverlay {
    pub draws: Vec<ssx_ui::render::overlay::OverlayDraw>,
    pub images: Vec<Arc<ImageData>>,
    pub font: String,
    pub cpu: std::time::Duration,
}

struct FrameBuilder<'a> {
    lib: &'a Library,
    extra: &'a [Arc<ImageData>],
    vertices: Vec<[f32; 2]>,
    paint_coords: Vec<[f32; 2]>,
    draw_ids: Vec<u32>,
    indices: Vec<u32>,
    draws: Vec<[f32; DRAW_FLOATS]>,
    gradients: Vec<[u8; 4]>,
    gradient_rows: HashMap<*const GradientPaint, u32>,
    glyph_size: (u32, u32),
    views: Vec<(u32, UVec2)>,
}

impl FrameBuilder<'_> {
    fn mesh(&mut self, vertices: &[[f32; 2]], paint: &[[f32; 2]], indices: &[u32], draw: u32) -> (u32, u32) {
        let base = self.vertices.len() as u32;
        let r = (self.indices.len() as u32, indices.len() as u32);
        self.vertices.extend_from_slice(vertices);
        self.paint_coords.extend_from_slice(if paint.is_empty() { vertices } else { paint });
        self.draw_ids.resize(self.vertices.len(), draw);
        self.indices.extend(indices.iter().map(|i| i + base));
        r
    }

    fn gradient_row(&mut self, g: &Arc<GradientPaint>) -> u32 {
        let key = Arc::as_ptr(g);
        if let Some(&r) = self.gradient_rows.get(&key) {
            return r;
        }
        let row = (self.gradient_rows.len()).min(GRADIENT_ROWS - 1) as u32;
        let ramp = g.ramp();
        let at = row as usize * 256;
        self.gradients[at..at + 256].copy_from_slice(&ramp);
        self.gradient_rows.insert(key, row);
        row
    }

    fn draw(&mut self, d: &DrawItem, target: Vec2) -> (u32, UiTexture) {
        let xf = d.transform;
        let (inv, kind, rect, tex, texture) = match &d.paint {
            Paint::Solid(c) => (Mat2d::IDENTITY, 0.0, *c, [1.0, 1.0], UiTexture::None),
            Paint::Gradient(g) => {
                let row = self.gradient_row(g);
                let (kind, focal) = match g.kind {
                    GradientKind::Linear => (1.0, 0.0),
                    GradientKind::Radial => (2.0, 0.0),
                    GradientKind::Focal(f) => (3.0, f),
                };
                let v = (row as f32 + 0.5) / GRADIENT_ROWS as f32;
                let inv = g.matrix.inverse().unwrap_or(Mat2d::scale(0.0, 0.0));
                (inv, kind, [v, focal, f32::from(g.spread), 0.0], [256.0, GRADIENT_ROWS as f32], UiTexture::Gradients)
            }
            Paint::Bitmap { bitmap, matrix, smooth, .. }
                if let Some(slot) = bitmap.image.checked_sub(self.lib.images().len() + VIEW_IMAGE_BASE) =>
            {
                match u32::try_from(slot).ok().filter(|&s| s < MAX_VIEW_SLOTS) {
                    Some(slot) => {
                        self.view_drawn(slot, d);
                        let r = bitmap.rect.map(|v| v as f32);
                        let inv = matrix.inverse().unwrap_or(Mat2d::scale(0.0, 0.0));
                        let tex = [(r[2] - r[0]).max(1.0), (r[3] - r[1]).max(1.0)];
                        (inv, 6.0, r, tex, UiTexture::View { slot, smooth: *smooth })
                    }
                    None => (Mat2d::IDENTITY, 0.0, [0.0; 4], [1.0, 1.0], UiTexture::None),
                }
            }
            Paint::Bitmap { bitmap, matrix, repeat, smooth } => {
                let n = self.lib.images().len();
                let img = match bitmap.image.checked_sub(n) {
                    Some(k) => self.extra.get(k),
                    None => Some(self.lib.image(bitmap.image)),
                };
                match img {
                    Some(img) => {
                        let r = bitmap.rect.map(|v| v as f32);
                        let inv = matrix.inverse().unwrap_or(Mat2d::scale(0.0, 0.0));
                        let kind = if *repeat { 5.0 } else { 4.0 };
                        let tex = [img.width as f32, img.height as f32];
                        (inv, kind, r, tex, UiTexture::Image { image: bitmap.image, smooth: *smooth })
                    }
                    None => (Mat2d::IDENTITY, 0.0, [0.0; 4], [1.0, 1.0], UiTexture::None),
                }
            }
            Paint::Glyph { raster, rect, .. } => {
                let inv = Mat2d::translate(-(raster.x0 as f32), -(raster.y0 as f32));
                let (w, h) = self.glyph_size;
                (inv, 7.0, rect.map(|v| v as f32), [w as f32, h as f32], UiTexture::Glyphs)
            }
        };
        let colour = match &d.paint {
            Paint::Glyph { color, .. } => *color,
            _ => [1.0; 4],
        };
        let lerp_white = matches!(UiBlend::from_mode(d.blend), Some(UiBlend::Multiply | UiBlend::Darken));
        let multiply = if lerp_white { 1.0 } else { 0.0 };
        let c = &d.cxform;
        let rec: [f32; DRAW_FLOATS] = [
            xf.a,
            xf.b,
            xf.c,
            xf.d,
            xf.tx,
            xf.ty,
            target.x,
            target.y,
            c.mult[0] * colour[0],
            c.mult[1] * colour[1],
            c.mult[2] * colour[2],
            c.mult[3] * colour[3],
            c.add[0],
            c.add[1],
            c.add[2],
            c.add[3],
            inv.a,
            inv.b,
            inv.c,
            inv.d,
            inv.tx,
            inv.ty,
            kind,
            multiply,
            rect[0],
            rect[1],
            rect[2],
            rect[3],
            tex[0],
            tex[1],
            0.0,
            0.0,
        ];
        self.draws.push(rec);
        (self.draws.len() as u32 - 1, texture)
    }

    fn view_drawn(&mut self, slot: u32, d: &DrawItem) {
        let xf = d.transform;
        let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
        for &[x, y] in &d.mesh.vertices {
            let p = Vec2::from(xf.apply(x, y));
            (lo, hi) = (lo.min(p), hi.max(p));
        }
        let size = (hi - lo).max(Vec2::ZERO);
        if !size.is_finite() {
            return;
        }
        let size = UVec2::new(size.x.ceil().min(65_536.0) as u32, size.y.ceil().min(65_536.0) as u32);
        match self.views.iter_mut().find(|(s, _)| *s == slot) {
            Some((_, at)) => *at = at.max(size),
            None => self.views.push((slot, size)),
        }
    }

    fn op(&mut self, d: &DrawItem, target: Vec2) -> Option<UiOp> {
        let blend = UiBlend::from_mode(d.blend)?;
        let (draw, texture) = self.draw(d, target);
        let (first_index, index_count) = self.mesh(&d.mesh.vertices, &d.mesh.paint, &d.mesh.indices, draw);
        Some(UiOp::Draw { draw, first_index, index_count, base_vertex: 0, texture, blend })
    }
}

pub fn flatten(lib: &Library, list: &RenderList, glyphs: Option<Arc<GlyphAtlas>>, extra: &[Arc<ImageData>]) -> UiFrame {
    let mut b = FrameBuilder {
        lib,
        extra,
        vertices: Vec::new(),
        paint_coords: Vec::new(),
        draw_ids: Vec::new(),
        indices: Vec::new(),
        draws: Vec::new(),
        gradients: vec![[0; 4]; GRADIENT_ROWS * 256],
        gradient_rows: HashMap::new(),
        glyph_size: glyphs.as_ref().map_or((1, 1), |a| (a.width, a.height)),
        views: Vec::new(),
    };
    let vp = Vec2::new(list.viewport.0 as f32, list.viewport.1 as f32);
    let mut ops = Vec::new();
    for cmd in &list.commands {
        match cmd {
            Command::Draw(d) => ops.extend(b.op(d, vp)),
            Command::MaskBegin => ops.push(UiOp::MaskBegin),
            Command::MaskEnd => ops.push(UiOp::MaskEnd),
            Command::MaskPopBegin => ops.push(UiOp::MaskPopBegin),
            Command::MaskPopEnd => ops.push(UiOp::MaskPopEnd),
        }
    }
    UiFrame {
        viewport: UVec2::new(list.viewport.0, list.viewport.1),
        gradient_rows_used: b.gradient_rows.len() as u32,
        vertices: Arc::new(b.vertices),
        paint_coords: Arc::new(b.paint_coords),
        draw_ids: Arc::new(b.draw_ids),
        indices: Arc::new(b.indices),
        draws: Arc::new(b.draws),
        ops: Arc::new(ops),
        gradients: Arc::new(b.gradients),
        images: Arc::new(lib.images().iter().chain(extra).cloned().collect()),
        glyphs,
        clear: None,
        views: Arc::new(b.views),
        stack: 0,
    }
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractResourcePlugin::<UiFrame>::default(),
            ExtractResourcePlugin::<UiViewImages>::default(),
            ExtractComponentPlugin::<UiCamera>::default(),
            ExtractResourcePlugin::<UiHookDrawn>::default(),
            ExtractResourcePlugin::<UiEdges>::default(),
        ))
        .init_resource::<UiFrame>()
        .init_resource::<UiViewImages>()
        .init_resource::<UiHookDrawn>()
        .add_systems(Update, follow_ui_hook)
        .add_systems(PostUpdate, build_frame)
        .add_systems(Last, finish_frame);
        gpu::build(app);
        fade::build(app);
    }
}

#[derive(Resource)]
pub struct UiHookSource {
    pub content: Arc<ssx_assets::content::GameContent>,
    seen: Option<u64>,
}

impl UiHookSource {
    pub fn new(content: Arc<ssx_assets::content::GameContent>) -> Self {
        UiHookSource { content, seen: None }
    }
}

#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct UiHookDrawn(pub Option<(u64, String)>);

fn follow_ui_hook(source: Option<ResMut<UiHookSource>>, mut drawn: ResMut<UiHookDrawn>) {
    use crate::render::hooks::runtime::{self, HookRequest};
    let Some(mut source) = source else { return };
    let generation = source.content.generation();
    if source.seen == Some(generation) {
        return;
    }
    source.seen = Some(generation);
    let Some(h) = source.content.ui_hook() else {
        drawn.0 = None;
        return;
    };
    let text = match h.text {
        Ok(text) => text,
        Err(why) => {
            warn!("ui: {}'s shader hook {} is not used ({why}); the UI's own fill draws", h.package, h.file);
            drawn.0 = None;
            return;
        }
    };
    let sets = vec![(gpu::HOOK_ENTRY, Vec::new())];
    let hash = runtime::request(HookRequest::own(ssx_content::shader::HookFamily::Ui, &h.file, text, sets));
    match runtime::refusal(hash) {
        None => info!("ui: the fills draw through the shader hook {} ({})", h.file, h.package),
        Some(why) => warn!("ui: {}'s shader hook {} is not used (refused: {why})", h.package, h.file),
    }
    drawn.0 = Some((hash, "ui".to_string()));
}

const HUD_LAYOUT_FONT: &str = "DIN Mittelschrift Std";

pub(crate) fn build_frame(
    time: Res<Time>,
    scene: Option<ResMut<UiScene>>,
    cameras: Query<&Camera, With<UiCamera>>,
    overlay: Option<Res<UiOverlay>>,
    game: Option<Res<crate::shell::game_mode::GameUiRes>>,
) {
    let Some(mut scene) = scene else { return };
    let Some(size) = cameras.iter().find_map(|c| c.physical_viewport_size()) else { return };
    let mut overlay = overlay.as_deref().filter(|o| !o.draws.is_empty()).map(|o| OverlayInput {
        draws: o.draws.clone(),
        font: o.font.clone(),
        images: o.images.clone(),
    });
    let editor = game.as_deref().map(|g| g.hud_editor_draws()).unwrap_or_default();
    if !editor.is_empty() {
        use ssx_ui::render::overlay::OverlayDraw;
        let o = overlay.get_or_insert_with(|| OverlayInput {
            draws: Vec::new(),
            font: HUD_LAYOUT_FONT.to_string(),
            images: Vec::new(),
        });
        let open = o.draws.iter().fold(0usize, |n, d| match d {
            OverlayDraw::Clip { .. } => n + 1,
            OverlayDraw::Unclip => n.saturating_sub(1),
            _ => n,
        });
        o.draws.extend(std::iter::repeat_n(OverlayDraw::Unclip, open));
        o.draws.extend(editor);
    }
    let dt = time.delta_secs_f64();
    // PORT(choice): the build (the timelines' advance when playing, the render list, its flattening) runs as a task
    // of Bevy's compute pool beside the frame's later systems, and `finish_frame` joins it in `Last`, before the
    // frame's extract: the same work in the same order on the same player, so the same frame. Run in the system it
    // held PostUpdate's first command sync and every system after it (the racers, the transforms, the visibility) for
    // its 1.5–2 ms on every frame. Bevy's schedule and its command syncs are the port's engine; the console had
    // neither.
    scene.0.spawn(move |s| build(s, size, dt, overlay));
}

fn build(s: &mut UiSceneState, size: UVec2, dt: f64, overlay: Option<OverlayInput>) -> Built {
    let _lag = ssx_core::lag::part(|| "ui build");
    let t0 = std::time::Instant::now();
    // (the Enhanced Menus mod's menu changes: only with it (`rider_showcase::enabled`), else the menus as upstream)
    let showcase = ssx_core::rider_showcase::enabled();
    // (the suit window's View More button: its clips back where the menus have them while the menus run)
    if showcase {
        ssx_ui::render::view_more_restore(&mut s.player);
    }
    if s.playing {
        match s.vm.as_mut() {
            Some(vm) => {
                let _lag = ssx_core::lag::part(|| "vm advance");
                let _ = vm.advance(&mut s.lib, &mut s.player, dt);
            }
            None => drop(s.player.tick(&s.lib, dt)),
        }
    }
    // (the shop button's icon: its picture in the library)
    if showcase {
        ssx_ui::render::ensure_shop_icon(&mut s.lib);
    }
    // (the equipment's icons rendered from their 3-D models, in the originals' places)
    if ssx_core::icon_studio::enabled() {
        let _lag = ssx_core::lag::part(|| "rendered icons");
        s.lib.apply_rendered_icons();
    }
    // (the test peak: Y "Switch Event" beside Freeride on its drop screen)
    if let Some(vm) = s.vm.as_mut() {
        let show = ssx_assets::content::data::dev_peak::drop_screen();
        let mut cx = vm.ctx(&mut s.lib, &mut s.player);
        ssx_ui::render::test_peak_callout(&mut cx, show);
        if showcase {
            // (the suit window's gear list five wide: View More in a column of its own)
            ssx_ui::render::wide_gear_grid(&mut cx);
            // (the options' highlight let go while the shop button has it)
            ssx_ui::render::shop_menu_sync(&mut cx);
        }
    }
    // (the 3D Rider Select mod: the rider list laid out in a row across the window, each card known by the rider the
    // list's menu has put in it)
    if showcase && let Some(vm) = s.vm.as_mut() {
        let mut cx = vm.ctx(&mut s.lib, &mut s.player);
        ssx_ui::render::read_rider_menu(&mut cx);
        // (logged as it changes)
        static SEEN: std::sync::Mutex<(usize, usize)> = std::sync::Mutex::new((0, 0));
        let counts = ssx_ui::render::rider_menu_counts();
        if let Ok(mut seen) = SEEN.lock()
            && *seen != counts
        {
            *seen = counts;
            info!("rider list: the menu has {} cards for {} riders", counts.0, counts.1);
        }
    }
    if showcase {
        ssx_ui::render::relayout_rider_list(&s.lib, &mut s.player, (size.x, size.y), s.scale_mode);
        ssx_ui::render::relayout_view_more(&s.lib, &mut s.player);
        ssx_ui::render::relayout_stat_numbers(&mut s.lib, &mut s.player);
        if let Some(note) = ssx_ui::render::take_view_more_note() {
            info!("{note}");
        }
        if let Some(note) = ssx_ui::render::take_gear_debug_note() {
            info!("{note}");
        }
        if let Some(note) = ssx_ui::render::take_gear_options_note() {
            info!("{note}");
        }
        if let Some(note) = ssx_ui::render::take_event_tab_note() {
            info!("{note}");
        }
    }
    if s.window_hidden {
        s.last_cpu = t0.elapsed();
        return Built { frame: None, overlay_cpu: None };
    }
    let lag_list = ssx_core::lag::part(|| "list");
    let mut list = if s.hidden {
        RenderList { viewport: (size.x, size.y), ..Default::default() }
    } else {
        let list = s.renderer.build(&s.lib, &s.player, (size.x, size.y), s.scale_mode);
        for note in s.renderer.take_refused() {
            warn!("ui: a shape not drawn: {note}");
        }
        list
    };
    // PORT(choice): beside a stage that a screen covers opaquely (the title's backdrop) a wider window shows black, not
    // the 3-D layer under the screen (the globe), which the game's 16:9 picture never showed under such a screen; black
    // is what the title's backdrop ends in at both edges (at 1920 x 1080: (0, 0, 0) to (0, 1, 2)); the game drew
    // nothing beside its 16:9 stage.
    // PORT(choice): a colour or gradient backdrop over the whole stage (the pause's and the results' dimmers) reaches
    // the window's edges, so the side is dimmed as the stage is; the game drew nothing beside its stage.
    let beside = list.shows_beside_stage();
    let hidden_beside = beside && list.covers_stage(&s.lib, &mut s.opaque);
    if beside {
        list.extend_backdrops();
    }
    let mut overlay_cpu = None;
    let extra = match overlay {
        Some(o) if !s.hidden => {
            let t = std::time::Instant::now();
            let viewport = (size.x, size.y);
            let stage = ssx_ui::render::overlay::stage_transform(viewport, s.scale_mode);
            let base = s.lib.images().len();
            let more = s.renderer.overlay(&s.lib, &o.font, &o.draws, stage, viewport, base);
            list.commands.extend(more);
            overlay_cpu = Some(t.elapsed());
            o.images
        }
        _ => Vec::new(),
    };
    let atlas = &s.renderer.glyphs.atlas;
    if s.glyph_atlas.as_ref().is_none_or(|a| a.generation != atlas.generation) {
        s.glyph_atlas = Some(Arc::new(atlas.clone()));
    }
    drop(lag_list);
    let _lag = ssx_core::lag::part(|| "flatten");
    let mut frame = flatten(&s.lib, &list, s.glyph_atlas.clone(), &extra);
    frame.clear = s.clear.or(hidden_beside.then_some([0.0; 3]));
    frame.stack = s.stack;
    s.last_cpu = t0.elapsed();
    Built { frame: Some(frame), overlay_cpu }
}

// PORT(choice): it runs on the main thread (`NonSendMarker`), as the particles' and the snow tracks' joins in `Last`
// do: a join that waits there, while a pool thread runs the build, takes no thread of Bevy's compute pool from the
// frame's other systems; the console had no task pool.
fn finish_frame(
    _main_thread: NonSendMarker,
    scene: Option<ResMut<UiScene>>,
    mut frame: ResMut<UiFrame>,
    overlay: Option<ResMut<UiOverlay>>,
) {
    let Some(mut scene) = scene else { return };
    if !scene.0.pending() {
        return;
    }
    let _lag = ssx_core::lag::part(|| "wait ui build");
    scene.0.settle();
    let Some(built) = scene.0.take_done() else { return };
    if let (Some(mut o), Some(cpu)) = (overlay, built.overlay_cpu) {
        o.cpu = cpu;
    }
    if let Some(f) = built.frame {
        *frame = f;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx_ui::geom::Cxform;
    use ssx_ui::tess::Mesh;

    struct NoFiles;

    impl ssx_ui::fs::FileSource for NoFiles {
        fn read(&self, _: &str) -> Option<Vec<u8>> {
            None
        }

        fn exists(&self, _: &str) -> bool {
            false
        }

        fn list(&self, _: &str, _: &str) -> Vec<String> {
            Vec::new()
        }

        fn image(&self, path: &str) -> anyhow::Result<ssx_ui::image::ImageData> {
            anyhow::bail!("{path}: no files")
        }
    }

    fn draw(mesh: &Arc<Mesh>, blend: BlendMode) -> Command {
        Command::Draw(DrawItem {
            mesh: mesh.clone(),
            paint: Paint::Solid([1.0, 0.0, 0.0, 1.0]),
            transform: Mat2d::IDENTITY,
            cxform: Cxform::default(),
            blend,
        })
    }

    #[test]
    fn every_draw_has_its_own_vertices_its_record_and_absolute_indices() {
        let lib = Library::new(Box::new(NoFiles));
        let quad = Arc::new(Mesh {
            vertices: vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]],
            indices: vec![0, 1, 2, 0, 2, 3],
            paint: Vec::new(),
        });
        let list = RenderList {
            commands: vec![
                draw(&quad, BlendMode::Normal),
                draw(&quad, BlendMode::Normal),
                Command::MaskBegin,
                draw(&quad, BlendMode::Normal),
                Command::MaskEnd,
                draw(&quad, BlendMode::Add),
            ],
            viewport: (64, 64),
            background: None,
            stage: None,
        };
        let f = flatten(&lib, &list, None, &[]);
        assert_eq!(f.vertices.len(), 16);
        assert_eq!(f.paint_coords.len(), 16);
        assert_eq!(*f.draw_ids, [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3]);
        let expected: Vec<u32> = (0..4u32).flat_map(|k| [0, 1, 2, 0, 2, 3].map(|i| i + 4 * k)).collect();
        assert_eq!(*f.indices, expected);
        let draws: Vec<(u32, u32, u32, i32)> = f
            .ops
            .iter()
            .filter_map(|o| match *o {
                UiOp::Draw { draw, first_index, index_count, base_vertex, .. } => {
                    Some((draw, first_index, index_count, base_vertex))
                }
                _ => None,
            })
            .collect();
        assert_eq!(draws, [(0, 0, 6, 0), (1, 6, 6, 0), (2, 12, 6, 0), (3, 18, 6, 0)]);
        assert!(matches!(f.ops[2], UiOp::MaskBegin) && matches!(f.ops[4], UiOp::MaskEnd));
    }
}
