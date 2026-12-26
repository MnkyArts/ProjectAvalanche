pub(super) mod fonts;
mod gpu;
mod process;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, ClearColorConfig, Viewport};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::text::FontSize;
use bevy::window::{PresentMode, PrimaryWindow};
use ssx_assets::port_options::PerfOverlay;
use ssx_ui::game::perf_overlay::{FrameRing, GpuTime, Readings};

use super::GameUiRes;
use super::pace::FramePace;

const ORDER: isize = 999;
const LAYER: usize = 11;
const EVERY_SECS: f64 = 0.5;
const SHARE_OF_HEIGHT: f32 = 0.018;
const MIN_PX: f32 = 14.0;
const PANEL: Color = Color::srgba(0.0, 0.0, 0.0, 0.6);

#[derive(Resource)]
pub struct PerfOverlayState {
    pub level: PerfOverlay,
    shown: PerfOverlay,
    ring: FrameRing,
    last: Option<Instant>,
    next_text: f64,
    cpu: process::CpuClock,
    gpu: Arc<gpu::GpuShared>,
    gpu_time: GpuTime,
    text: String,
    fonts: fonts::OverlayFonts,
    size: Option<(f32, f32)>,
    margin: u32,
}

#[derive(Component)]
struct OverlayCamera;

#[derive(Component)]
struct OverlayText;

impl PerfOverlayState {
    fn new(level: PerfOverlay, gpu: Arc<gpu::GpuShared>) -> Self {
        Self {
            level,
            shown: PerfOverlay::Off,
            ring: FrameRing::default(),
            last: None,
            next_text: 0.0,
            cpu: process::CpuClock::default(),
            gpu,
            gpu_time: GpuTime::Waiting,
            text: String::new(),
            fonts: fonts::OverlayFonts::default(),
            size: None,
            margin: 0,
        }
    }
}

pub(super) fn register(app: &mut App, level: PerfOverlay) {
    let gpu = Arc::new(gpu::GpuShared::default());
    gpu::register(app, gpu.clone());
    app.insert_resource(PerfOverlayState::new(level, gpu))
        .add_systems(Startup, spawn)
        .add_systems(PreUpdate, key.after(bevy::input::InputSystems))
        .add_systems(PostUpdate, (record, show).chain().before(bevy::ui::UiSystems::Prepare))
        .add_systems(PostUpdate, fit.after(bevy::ui::UiSystems::Layout));
}

// PORT(choice): the overlay sits in the bottom right corner, the one the game's HUD and menus leave free (the ride's
// timer and speed take the top left, its racers' list the top right, the hub's profile card the top left), its lines
// ending at the corner's edge; its text 1.8 % of the target's height (at least 14 px: 14 at 720 lines, 19 at 1080, 39
// at 2160) in white on black at 60 %. The console had no such overlay.
fn spawn(mut commands: Commands) {
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: ORDER,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                output_mode: CameraOutputMode::Write {
                    blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    clear_color: ClearColorConfig::None,
                },
                is_active: false,
                ..default()
            },
            Tonemapping::None,
            DebandDither::Disabled,
            Msaa::Off,
            RenderLayers::layer(LAYER),
            OverlayCamera,
        ))
        .id();
    commands.spawn((
        Text::default(),
        TextFont { font_size: FontSize::Px(MIN_PX), ..default() },
        TextColor(Color::WHITE),
        TextLayout::new(Justify::Right, LineBreak::NoWrap),
        Node { position_type: PositionType::Absolute, left: Val::Px(0.0), top: Val::Px(0.0), ..default() },
        BackgroundColor(PANEL),
        Visibility::Hidden,
        UiTargetCamera(camera),
        OverlayText,
    ));
}

// PORT(choice): the Home key steps the performance overlay through off, FPS, FPS and frame time, detailed for the
// session (the start's level is the setting's); no binding of the game, the keyboard's pad or the scripts uses Home.
// The console had no such overlay and no keyboard.
fn key(keys: Res<ButtonInput<KeyCode>>, ui: Option<Res<GameUiRes>>, mut state: ResMut<PerfOverlayState>) {
    if !keys.just_pressed(KeyCode::Home) || ui.is_some_and(|ui| ui.text_focused()) {
        return;
    }
    state.level = state.level.next();
    info!("performance overlay: {} (the Home key)", state.level);
}

fn record(store: Res<DiagnosticsStore>, mut state: ResMut<PerfOverlayState>) {
    if state.shown == PerfOverlay::Off {
        return;
    }
    let Some(m) = store.get(&FrameTimeDiagnosticsPlugin::FRAME_TIME).and_then(|d| d.measurement()) else { return };
    if state.last == Some(m.time) {
        return;
    }
    state.last = Some(m.time);
    state.ring.push(m.value as f32);
}

fn show(
    mut state: ResMut<PerfOverlayState>,
    real: Res<Time<Real>>,
    (pace, windows): (Res<FramePace>, Query<&Window, With<PrimaryWindow>>),
    mut ui: Option<ResMut<GameUiRes>>,
    mut font_assets: ResMut<Assets<Font>>,
    mut cameras: Query<&mut Camera, With<OverlayCamera>>,
    mut texts: Query<(&mut Text, &mut TextFont, &mut Node, &mut Visibility), With<OverlayText>>,
) {
    let state = &mut *state;
    if let Some(ui) = ui.as_mut()
        && ui.fe.as_ref().is_some_and(|fe| fe.ava.options.host_perf_overlay != state.level)
        && let Some(fe) = ui.fe.as_mut()
    {
        ssx_ui::game::fe::ava::options::tell_perf_overlay(fe, state.level);
    }
    let (Ok(mut camera), Ok((mut text, mut font, mut node, mut visibility))) =
        (cameras.single_mut(), texts.single_mut())
    else {
        return;
    };
    let now = real.elapsed_secs_f64();
    if state.level != state.shown {
        take_level(state, now);
        if state.shown == PerfOverlay::Off {
            camera.is_active = false;
            *visibility = Visibility::Hidden;
            text.0.clear();
            return;
        }
    }
    if state.shown == PerfOverlay::Off {
        return;
    }
    if let Some(source) = state.fonts.poll(&mut font_assets) {
        font.font = source;
    }
    if let (Some(target), Some(scale)) = (camera.physical_target_size(), camera.target_scaling_factor())
        && scale > 0.0
    {
        let px = (target.y as f32 * SHARE_OF_HEIGHT).max(MIN_PX).round();
        if state.size != Some((px, scale)) {
            state.size = Some((px, scale));
            font.font_size = FontSize::Px(px / scale);
            let (margin, inner) = ((px * 0.4).round(), (px * 0.2).round());
            state.margin = margin as u32;
            node.padding = UiRect::axes(Val::Px(margin / scale), Val::Px(inner / scale));
        }
    }
    if now >= state.next_text
        && let Some(mut ui) = ui
    {
        state.next_text = now + EVERY_SECS;
        let readings = readings(state, &pace, windows.single().ok());
        let loc = &mut ui.bypass_change_detection().0.loc;
        ssx_ui::game::perf_overlay::text(state.shown, &readings, loc, &mut state.text);
        state.fonts.need(&state.text);
        if text.0 != state.text {
            text.0.clone_from(&state.text);
        }
    }
    if !text.0.is_empty() && state.fonts.idle() && state.size.is_some() && *visibility != Visibility::Visible {
        *visibility = Visibility::Visible;
    }
}

fn fit(
    state: Res<PerfOverlayState>,
    mut cameras: Query<&mut Camera, With<OverlayCamera>>,
    texts: Query<(&ComputedNode, &Visibility), With<OverlayText>>,
) {
    if state.shown == PerfOverlay::Off {
        return;
    }
    let (Ok(mut camera), Ok((node, visibility))) = (cameras.single_mut(), texts.single()) else { return };
    let Some(target) = camera.physical_target_size() else { return };
    if *visibility != Visibility::Visible {
        return;
    }
    let size = node.size().ceil().as_uvec2().min(target);
    if size.x == 0 || size.y == 0 {
        return;
    }
    let position = target.saturating_sub(size + UVec2::splat(state.margin));
    if camera.viewport.as_ref().is_none_or(|v| v.physical_position != position || v.physical_size != size) {
        camera.viewport = Some(Viewport { physical_position: position, physical_size: size, ..default() });
    }
    if !camera.is_active {
        camera.is_active = true;
    }
}

fn take_level(state: &mut PerfOverlayState, now: f64) {
    let (from, to) = (state.shown, state.level);
    info!("performance overlay: {to}");
    let detailed = to == PerfOverlay::Detailed;
    if from == PerfOverlay::Off {
        state.ring.clear();
        state.last = None;
    }
    state.cpu.reset();
    if detailed && from != PerfOverlay::Detailed {
        let _ = state.gpu.take();
        state.gpu_time = GpuTime::Waiting;
        let _ = state.cpu.read();
    }
    state.gpu.on.store(detailed, Ordering::Relaxed);
    state.shown = to;
    state.next_text =
        if from == PerfOverlay::Off || (detailed && from != PerfOverlay::Detailed) { now + EVERY_SECS } else { now };
}

fn readings(state: &mut PerfOverlayState, pace: &FramePace, window: Option<&Window>) -> Readings {
    let detailed = state.shown == PerfOverlay::Detailed;
    if detailed {
        state.gpu_time = match (state.gpu.take(), state.gpu.supported.get().copied()) {
            (Some(ms), _) => GpuTime::Ms(ms),
            (None, Some(false)) => GpuTime::Unavailable,
            (None, _) => state.gpu_time,
        };
    }
    let vsync = window.is_some_and(|w| {
        matches!(w.present_mode, PresentMode::Fifo | PresentMode::FifoRelaxed | PresentMode::AutoVsync)
    });
    Readings {
        frames: state.ring.stats(),
        gpu: state.gpu_time,
        cpu: if detailed { state.cpu.read() } else { None },
        memory: if detailed { process::resident_bytes() } else { None },
        limit: pace.limit,
        refresh_mhz: pace.refresh_mhz,
        vsync,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_key_steps_the_level_and_no_other_key_does() {
        let mut app = App::new();
        let state = PerfOverlayState::new(PerfOverlay::Off, Arc::default());
        app.insert_resource(ButtonInput::<KeyCode>::default()).insert_resource(state).add_systems(Update, key);
        let mut press = |key: KeyCode| {
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key);
            app.update();
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(key);
            keys.clear();
            app.world().resource::<PerfOverlayState>().level
        };
        use PerfOverlay::*;
        assert_eq!([KeyCode::Home; 4].map(&mut press), [Fps, FrameTime, Detailed, Off]);
        assert_eq!([KeyCode::End, KeyCode::F3, KeyCode::Insert].map(&mut press), [Off; 3]);
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Home);
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
        app.update();
        assert_eq!(app.world().resource::<PerfOverlayState>().level, Fps);
    }
}
