//! PORT(choice): the mouse's cursor, the port's own (the console had none): an arrow whose inside inverts what is
//! behind it, with a thin glowing amber edge. The graphics card draws it, over everything (a system's cursor can't
//! invert and glow at once); the system's own is replaced by an empty picture, so it's still shown and hidden as before.

use std::collections::HashMap;

use bevy::camera::NormalizedRenderTarget;
use bevy::ecs::system::NonSendMarker;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::binding_types::{texture_2d, uniform_buffer_sized};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::render::view::ViewTarget;

use super::super::UiCamera;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::Shader;
use bevy::window::{CursorOptions, CustomCursor, CustomCursorImage, PrimaryWindow};

use crate::render::bind_cache::BindGroupCache;

/// Its height on a 1080-line view, and the least it is (pixels).
const SIZE: f32 = 27.0;
const LEAST: f32 = 19.0;
const UNIFORM: u64 = 48;

/// The cursor this frame (`None`: not shown), and whether it's over something to click.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct MouseCursor {
    /// Its place in the window, and the window's size (physical pixels).
    at: Option<(Vec2, Vec2)>,
    pub hand: bool,
    hand_lit: f32,
    down: f32,
    time: f32,
    /// Seconds since the last click (for its ripple), and where the cursor was then (window pixels): it stays there.
    pressed: f32,
    click: Vec2,
    /// The window's handle (Windows), to ask for the mouse's place just before drawing.
    window: isize,
}

/// The picture the system's cursor is replaced by: nothing.
pub fn empty_cursor(images: &mut Assets<Image>) -> CustomCursor {
    let image = Image::new_fill(
        Extent3d { width: 32, height: 32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::MAIN_WORLD,
    );
    CustomCursor::Image(CustomCursorImage { handle: images.add(image), ..default() })
}

#[derive(Resource)]
struct CursorShader(Handle<Shader>);

#[derive(Resource)]
pub(super) struct CursorGpu {
    layout: BindGroupLayoutDescriptor,
    /// (over a later camera's picture: the menus' and that one)
    over_layout: BindGroupLayoutDescriptor,
    /// By the view's format: the inside, the edge (over the menus); the copy, the cursor (over a later camera).
    pipelines: HashMap<TextureFormat, [CachedRenderPipelineId; 4]>,
    buffer: Buffer,
    drawn: bool,
    /// The views drawn on the window after the menus' (the 3-D rider's, in its own part of the window): the cursor's
    /// drawn again over each, so it stays in front of all.
    pub(super) over: Vec<Entity>,
}

pub(crate) fn added_shaders() -> [Shader; 1] {
    [Shader::from_wgsl(include_str!("mouse_cursor.wgsl"), "ui/gpu/mouse_cursor.wgsl")]
}

pub(super) fn build(app: &mut App) {
    let [cursor] = added_shaders();
    let shader = app.world_mut().resource_mut::<Assets<Shader>>().add(cursor);
    app.init_resource::<MouseCursor>()
        .add_plugins(ExtractResourcePlugin::<MouseCursor>::default())
        .add_systems(Last, follow);
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
    render_app
        .insert_resource(CursorShader(shader))
        .add_systems(RenderStartup, init)
        .add_systems(Render, prepare.in_set(RenderSystems::PrepareResources));
}

/// Where the mouse is, as long as the cursor is shown.
#[allow(clippy::type_complexity)]
fn follow(
    mut cursor: ResMut<MouseCursor>,
    windows: Query<(Entity, &Window, &CursorOptions), With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time<Real>>,
    mut fixed: Local<Option<Option<(Vec2, Option<(f32, f32)>)>>>,
    _main: NonSendMarker,
) {
    // (the Enhanced Menus mod only: without it none drawn, the system's own cursor as before)
    if !ssx_core::rider_showcase::enabled() {
        cursor.at = None;
        return;
    }
    // (`SSX_CURSOR=x,y`: shown there, for a picture of it)
    let fixed = *fixed.get_or_insert_with(|| {
        // (`x,y,hand,seconds since a click`: shown over something to click, its ripple that far on)
        let v = std::env::var("SSX_CURSOR").ok()?;
        let n: Vec<f32> = v.split(',').filter_map(|w| w.trim().parse().ok()).collect();
        let state = (n.len() >= 4).then(|| (n[2], n[3]));
        Some((Vec2::new(*n.first()?, *n.get(1)?), state))
    });
    let c = &mut *cursor;
    let window = windows.single().ok();
    c.at = window.and_then(|(_, w, o)| {
        let at = fixed.map(|f| f.0).or_else(|| w.physical_cursor_position().filter(|_| o.visible))?;
        Some((at, w.physical_size().as_vec2()))
    });
    if c.window == 0
        && let Some((e, ..)) = window
    {
        c.window = handle(e);
    }
    if fixed.is_some() {
        c.window = 0;
    }
    let dt = time.delta_secs();
    let toward = |from: f32, to: bool, rate: f32| {
        let to = f32::from(to);
        from + (to - from) * (1.0 - (-dt * rate).exp())
    };
    c.hand_lit = toward(c.hand_lit, c.hand, 14.0);
    c.down = toward(c.down, buttons.pressed(MouseButton::Left), 30.0);
    c.time = time.elapsed_secs_wrapped();
    c.pressed = if buttons.just_pressed(MouseButton::Left) { 0.0 } else { (c.pressed + dt).min(60.0) };
    if c.pressed == 0.0
        && let Some((at, _)) = c.at
    {
        c.click = at;
    }
    if let Some((at, Some((hand, age)))) = fixed {
        (c.hand_lit, c.pressed) = (hand, age);
        // (`SSX_CURSOR_CLICK=x,y`: the ripple left there, for a picture of it)
        c.click = std::env::var("SSX_CURSOR_CLICK")
            .ok()
            .and_then(|v| {
                let (x, y) = v.split_once(',')?;
                Some(Vec2::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
            })
            .unwrap_or(at);
    }
}

#[cfg(windows)]
fn handle(window: Entity) -> isize {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    bevy::winit::WINIT_WINDOWS.with_borrow(|w| {
        let Some(h) = w.get_window(window).and_then(|w| w.window_handle().ok()) else { return 0 };
        match h.as_raw() {
            RawWindowHandle::Win32(h) => h.hwnd.get(),
            _ => 0,
        }
    })
}

#[cfg(not(windows))]
fn handle(_: Entity) -> isize {
    0
}

/// Where the mouse is in the window right now.
#[cfg(windows)]
fn mouse_now(window: isize) -> Option<Vec2> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetCursorPos(p: *mut Point) -> i32;
        fn ScreenToClient(window: isize, p: *mut Point) -> i32;
    }
    if window == 0 {
        return None;
    }
    let mut p = Point { x: 0, y: 0 };
    // SAFETY: `p` lives through the calls; a window that's gone only makes the second fail.
    let ok = unsafe { GetCursorPos(&mut p) != 0 && ScreenToClient(window, &mut p) != 0 };
    ok.then_some(Vec2::new(p.x as f32, p.y as f32))
}

#[cfg(not(windows))]
fn mouse_now(_: isize) -> Option<Vec2> {
    None
}

fn init(mut commands: Commands, device: Res<RenderDevice>) {
    let size = BufferSize::new(UNIFORM);
    commands.insert_resource(CursorGpu {
        layout: BindGroupLayoutDescriptor::new(
            "ssx_cursor",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::VERTEX_FRAGMENT,
                (uniform_buffer_sized(false, size), texture_2d(TextureSampleType::Float { filterable: true })),
            ),
        ),
        over_layout: BindGroupLayoutDescriptor::new(
            "ssx_cursor_over",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::VERTEX_FRAGMENT,
                (
                    uniform_buffer_sized(false, size),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                    texture_2d(TextureSampleType::Float { filterable: true }),
                ),
            ),
        ),
        pipelines: HashMap::new(),
        buffer: device.create_buffer(&BufferDescriptor {
            label: Some("ssx_cursor"),
            size: UNIFORM,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        drawn: false,
        over: Vec::new(),
    });
}

fn pipelines(
    cache: &PipelineCache,
    layout: &BindGroupLayoutDescriptor,
    over_layout: &BindGroupLayoutDescriptor,
    shader: &Handle<Shader>,
    format: TextureFormat,
) -> [CachedRenderPipelineId; 4] {
    use BlendFactor::*;
    let add = |src, dst| BlendComponent { src_factor: src, dst_factor: dst, operation: BlendOperation::Add };
    let keep = add(Zero, One);
    let one = |entry: &'static str, color: Option<BlendComponent>| {
        let over = color.is_none();
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(format!("ssx_cursor_{entry}").into()),
            layout: vec![if over { over_layout.clone() } else { layout.clone() }],
            vertex: VertexState {
                shader: shader.clone(),
                shader_defs: Vec::new(),
                entry_point: Some(if entry == "fs_copy" { "vs_full" } else { "vs" }.into()),
                buffers: Vec::new(),
                constants: Vec::new(),
            },
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: color.map(|color| BlendState { color, alpha: keep }),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            primitive: PrimitiveState { topology: PrimitiveTopology::TriangleStrip, cull_mode: None, ..default() },
            ..default()
        })
    };
    let blend = Some(add(One, OneMinusSrcAlpha));
    [one("fs_invert", blend), one("fs_edge", blend), one("fs_copy", None), one("fs_over", None)]
}

fn prepare(
    cursor: Option<Res<MouseCursor>>,
    gpu: Option<ResMut<CursorGpu>>,
    shader: Res<CursorShader>,
    views: Query<(Entity, &ViewTarget, &ExtractedCamera, Has<UiCamera>)>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
) {
    let Some(mut gpu) = gpu else { return };
    let gpu = &mut *gpu;
    gpu.drawn = false;
    // (the Enhanced Menus mod only: nothing made or drawn without it)
    if !ssx_core::rider_showcase::enabled() {
        gpu.over.clear();
        return;
    }
    // (made before the cursor's first shown)
    for (_, view, ..) in &views {
        let format = view.main_texture_format();
        gpu.pipelines
            .entry(format)
            .or_insert_with(|| pipelines(&cache, &gpu.layout, &gpu.over_layout, &shader.0, format));
    }
    let window = |cam: &ExtractedCamera| matches!(cam.target, Some(NormalizedRenderTarget::Window(_)));
    let menus = views.iter().filter(|(_, _, cam, ui)| *ui && window(cam)).max_by_key(|(_, _, cam, _)| cam.order);
    // (the window's cameras drawn after the menus': not one drawing a speck (made ready ahead))
    gpu.over.clear();
    if let Some((_, _, m, _)) = menus {
        let after = (m.order, m.sorted_camera_index_for_target);
        gpu.over.extend(
            views
                .iter()
                .filter(|(_, _, cam, ui)| !*ui && window(cam))
                .filter(|(_, _, cam, _)| (cam.order, cam.sorted_camera_index_for_target) > after)
                .filter(|(_, _, cam, _)| cam.physical_viewport_size.is_none_or(|v| v.x >= 8 && v.y >= 8))
                .map(|(e, ..)| e),
        );
    }
    let (Some(c), Some((_, view, ..))) = (cursor, menus) else { return };
    let Some((at, window)) = c.at.filter(|(_, w)| w.x > 0.0 && w.y > 0.0) else { return };
    // (moved on since the frame began: where it's now, unless it's left the window)
    let at = mouse_now(c.window).filter(|p| p.cmpge(Vec2::ZERO).all() && p.cmplt(window).all()).unwrap_or(at);
    let size = view.main_texture().size();
    let view = Vec2::new(size.width as f32, size.height as f32);
    let at = at * view / window;
    let click = c.click * view / window;
    let height = (SIZE * view.y.min(view.x * 9.0 / 16.0) / 1080.0).max(LEAST * view.y / window.y);
    let words = [at.x, at.y, view.x, view.y, height, c.hand_lit, c.down, c.time, c.pressed, click.x, click.y, 0.0];
    let mut bytes = [0u8; UNIFORM as usize];
    for (b, w) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *b = w.to_le_bytes();
    }
    queue.write_buffer(&gpu.buffer, 0, &bytes);
    gpu.drawn = true;
}

/// Draws it over `view`, which shows the picture `behind` (the menus' target, in gamma).
pub(super) fn draw(
    gpu: &CursorGpu,
    cache: &PipelineCache,
    binds: &mut BindGroupCache,
    format: TextureFormat,
    behind: &TextureView,
    view: &TextureView,
    ctx: &mut RenderContext,
) {
    if !gpu.drawn {
        return;
    }
    let Some(ids) = gpu.pipelines.get(&format) else { return };
    let [Some(inside), Some(edge)] = [ids[0], ids[1]].map(|id| cache.get_render_pipeline(id)) else { return };
    let layout = cache.get_bind_group_layout(&gpu.layout);
    let device = ctx.render_device().clone();
    let entries = BindGroupEntries::sequential((gpu.buffer.as_entire_binding(), behind));
    let group = binds.get(&device, "ssx_cursor", &layout, &entries);
    let mut rp = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("ssx_cursor"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load: LoadOp::Load, store: StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    rp.set_bind_group(0, &group, &[]);
    // (the edge drawn twice: round the cursor, and its click's ripple where it was clicked)
    rp.set_pipeline(inside);
    rp.draw(0..4, 0..1);
    rp.set_pipeline(edge);
    rp.draw(0..4, 0..2);
}

impl CursorGpu {
    /// Whether it's to be drawn this frame, over a later camera's picture of this format, and can be.
    pub(super) fn ready_over(&self, cache: &PipelineCache, format: TextureFormat) -> bool {
        self.drawn
            && self.pipelines.get(&format).is_some_and(|ids| {
                cache.get_render_pipeline(ids[2]).is_some() && cache.get_render_pipeline(ids[3]).is_some()
            })
    }
}

/// Draws it over a camera drawn after the menus (the 3-D rider's): its picture `source` copied to
/// `destination` with the cursor over it, inverting the rider and the menus (`menus`, gamma) under it alike.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_over(
    this: Entity,
    gpu: &CursorGpu,
    cache: &PipelineCache,
    binds: &mut BindGroupCache,
    format: TextureFormat,
    menus: &TextureView,
    source: &TextureView,
    destination: &TextureView,
    ctx: &mut RenderContext,
) -> bool {
    if !gpu.drawn || !gpu.over.contains(&this) {
        return false;
    }
    let Some(ids) = gpu.pipelines.get(&format) else { return false };
    let [Some(copy), Some(cursor)] = [ids[2], ids[3]].map(|id| cache.get_render_pipeline(id)) else { return false };
    let layout = cache.get_bind_group_layout(&gpu.over_layout);
    let device = ctx.render_device().clone();
    let entries = BindGroupEntries::sequential((gpu.buffer.as_entire_binding(), menus, source));
    let group = binds.get(&device, "ssx_cursor_over", &layout, &entries);
    let mut rp = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
        label: Some("ssx_cursor_over"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load: LoadOp::Clear(Default::default()), store: StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    rp.set_bind_group(0, &group, &[]);
    rp.set_pipeline(copy);
    rp.draw(0..3, 0..1);
    rp.set_pipeline(cursor);
    rp.draw(0..4, 0..2);
    true
}
