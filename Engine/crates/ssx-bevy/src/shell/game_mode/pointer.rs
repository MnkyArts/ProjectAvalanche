mod places;

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::{CursorIcon, CursorMoved, CursorOptions, PrimaryWindow, SystemCursorIcon};
use ssx_ui::avm1::pointer::Cursor;
use ssx_ui::game::pointer::MouseButton as UiButton;
use ssx_ui::geom::RectF;
use ssx_ui::render::{ScaleMode, stage_transform};

pub use places::{PlaceInput, PlaceInputKind, PlaceRegion, PlacementPointer};

use super::GameUiRes;
use crate::ui::gpu::mouse_cursor::{MouseCursor, empty_cursor};
use crate::ui::{UiCamera, UiScene};

// PORT(choice): a pixel-unit scroll of 40 logical pixels is a wheel notch (a line-unit scroll is one per line); the
// console has no wheel.
pub(crate) const PIXELS_PER_NOTCH: f32 = 40.0;

#[derive(Default)]
pub(super) struct PointerShell {
    shown: bool,
    last: Option<Vec2>,
    scroll: f32,
    /// A line-unit scroll's part of a line not yet a notch (a smooth wheel gives a line in small parts).
    lines: f32,
    applied: Option<(bool, bool)>,
    /// The menus haven't been given where the mouse is (they weren't taking it when it moved).
    held: bool,
    /// The left or right button went down on the 3-D rider (the rider showcase): held back from the menus until it's
    /// up, then given to them as a click unless it turned or moved the rider (a drag).
    held_on_model: [bool; 2],
    /// The rider step's list being moved by the mouse (a click on a card, the wheel): cards still to go (right of 0,
    /// as the list shows them), and when the next goes.
    rider_steps: i32,
    rider_next: Option<std::time::Instant>,
    /// The moves under way are quick ones (more than one card to go when they started).
    rider_quick: bool,
    /// The rider a click asked for, and how many moves have gone toward it (the list moves till it's highlighted).
    rider_target: Option<(String, u32)>,
    /// Where the asked-for card was drawn before the last move toward it (cards from the highlighted one), and
    /// whether the list's moves go the other way from the button's side (a move that took it further away turns
    /// them round).
    rider_last_offset: Option<i32>,
    rider_flip: bool,
    /// The rider whose card the pointer was last on (or the highlighted card, or the level's X button), for its
    /// sound.
    hovered_rider: Option<String>,
    ui_down: [bool; 3],
    captured: bool,
    at: Option<Vec2>,
}

impl PointerShell {
    fn capture_edge(&mut self, held: bool) -> (bool, bool) {
        let was = std::mem::replace(&mut self.captured, held);
        (held && !was, was && !held)
    }
}

/// The sound as the pointer comes onto a card: the menus' own highlight (`menu_highlight`, the FE sounds' first).
const HOVER_SOUND: i32 = 0;

/// The most moves toward a clicked card before giving up (it's never more than half the list).
const MAX_TARGET_MOVES: u32 = 40;

/// The rider step (the Custom Event Menus mod), by the mouse: a button for the menus, or cards to move the list.
enum RiderMouse {
    Press(ssx_ui::game::input::Button),
    Steps(i32),
    /// A card clicked: its rider (its portrait's name) brought to the highlighted place, the shorter way round.
    Target(String),
}

/// The rider list's moves for the mouse: one at most this often (seconds), and each only once the last card's slide
/// is done.
const RIDER_STEP_EVERY: f32 = 0.1;

#[derive(SystemParam)]
pub(super) struct PointerInput<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    pads: Query<'w, 's, &'static Gamepad>,
    window: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    moved: MessageReader<'w, 's, CursorMoved>,
    buttons: MessageReader<'w, 's, MouseButtonInput>,
    wheel: MessageReader<'w, 's, MouseWheel>,
    cursor: Query<'w, 's, (Entity, &'static mut CursorOptions), With<PrimaryWindow>>,
    icons: Query<'w, 's, &'static mut CursorIcon, With<PrimaryWindow>>,
    cameras: Query<'w, 's, &'static Camera, With<UiCamera>>,
    scene: Option<ResMut<'w, UiScene>>,
    drawn: Option<ResMut<'w, MouseCursor>>,
    images: Option<ResMut<'w, Assets<Image>>>,
    commands: Commands<'w, 's>,
    state: Local<'s, PointerShell>,
}

pub fn window_to_stage(physical: Vec2, viewport: URect, stage: RectF, mode: ScaleMode) -> Option<(f32, f32)> {
    let size = viewport.size();
    if size.x == 0 || size.y == 0 {
        return None;
    }
    let inv = stage_transform(stage, (size.x, size.y), mode).inverse()?;
    let local = physical - viewport.min.as_vec2();
    let (x, y) = inv.apply(local.x, local.y);
    (x.is_finite() && y.is_finite()).then_some((x / 20.0, y / 20.0))
}

/// Whether the cursor (window pixels) is on the 3-D rider (the rider showcase).
fn on_model(at: Option<Vec2>, size: Option<Vec2>) -> bool {
    at.zip(size).is_some_and(|(at, size)| {
        size.x > 0.0 && size.y > 0.0 && ssx_core::rider_showcase::over_model(at.x / size.x, at.y / size.y)
    })
}

fn on_viewport(point: Vec2, window: Vec2, viewport: URect) -> Vec2 {
    if window.x <= 0.0 || window.y <= 0.0 {
        return point;
    }
    point * viewport.size().as_vec2() / window
}

impl PointerInput<'_, '_> {
    fn stage_point(&mut self, logical: Vec2, scale: f32) -> Option<(f32, f32)> {
        let scene = self.scene.as_deref_mut()?.state()?;
        let viewport = self.cameras.iter().find_map(|c| c.physical_viewport_rect())?;
        let root = scene.player.levels.values().next().and_then(|r| scene.player.get(*r))?;
        let stage = scene.lib.movie(root.movie).stage;
        let window = self.window.single().map_or(logical * scale, |w| w.physical_size().as_vec2());
        window_to_stage(on_viewport(logical * scale, window, viewport), viewport, stage, scene.scale_mode)
    }

    fn script_point(&mut self, physical: Vec2) -> Option<(f32, f32)> {
        let scene = self.scene.as_deref_mut()?.state()?;
        let viewport = self.cameras.iter().find_map(|c| c.physical_viewport_rect())?;
        let root = scene.player.levels.values().next().and_then(|r| scene.player.get(*r))?;
        let stage = scene.lib.movie(root.movie).stage;
        let window = self.window.single().map_or(physical, |w| w.physical_size().as_vec2());
        window_to_stage(on_viewport(physical, window, viewport), viewport, stage, scene.scale_mode)
    }
}

pub(super) fn pointer_system(
    mut p: PointerInput,
    mut shell: ResMut<super::Shell>,
    mut ui: ResMut<GameUiRes>,
    level: Option<Res<crate::shell::game_level::LevelGame>>,
    mut capture: ResMut<super::MenuCapture>,
    mut places: ResMut<PlacementPointer>,
) {
    if shell.exiting.is_some() {
        return;
    }
    // (without the Enhanced Menus mod: the mouse and the system's cursor as before it, `pointer_system_plain`)
    if !ssx_core::rider_showcase::enabled() {
        pointer_system_plain(&mut p, &mut shell, &mut ui, level.as_deref(), &mut capture, &mut places);
        return;
    }
    // (no cursor at all over the port's intro, the system's or the game's: shown again as before once it lets go)
    if ui.fe.as_ref().is_some_and(|f| f.ava.intro.covers()) {
        if let Ok((_, mut options)) = p.cursor.single_mut()
            && options.visible
        {
            options.visible = false;
        }
        p.state.applied = None;
        return;
    }
    let captured = capture.held();
    let riding =
        level.as_ref().is_some_and(|l| l.takes_input()) && !ui.fe.as_ref().is_some_and(|f| f.game_pause.paused);
    // (Alt not: held in a list, it keeps the mouse's highlight where it is (the Custom Event Menus mod), the cursor shown)
    let alt = |k: &KeyCode| matches!(k, KeyCode::AltLeft | KeyCode::AltRight);
    let other_input = p.keys.get_just_pressed().any(|k| !alt(k))
        || p.pads.iter().any(|g| g.get_just_pressed().next().is_some() || g.left_stick().length() > 0.5)
        || std::mem::take(&mut shell.host.script_pad);
    if std::mem::take(&mut shell.host.script_pointer) {
        p.state.shown = true;
    }
    let scale = p.window.single().map_or(1.0, |w| w.scale_factor());
    // (a port addition: the ranges' globe takes the mouse too (not the keyboard))
    // (and the gear steps and their full list (the Custom Event Menus mod): the mouse, laid out as they're drawn)
    let pad_only = ui.fe.as_ref().is_some_and(|fe| {
        ssx_core::rider_showcase::enabled()
            && ssx_ui::game::fe::equipment::showcase::active(fe)
            && !super::mod_input::popup_up(fe)
    });
    let active = shell.started && !riding && !pad_only;
    // (the Custom Event Menus mod: the rider step's own mouse: cards clicked, the wheel, the level's X)
    let rider_step = shell.started
        && !riding
        && !captured
        && ssx_core::rider_showcase::enabled()
        && ui
            .fe
            .as_ref()
            .is_some_and(|fe| ssx_ui::game::fe::equipment::showcase::active(fe) && !super::mod_input::popup_up(fe));
    let script_clicks = std::mem::take(&mut shell.host.window_clicks);
    let script_wheel = std::mem::take(&mut shell.host.window_wheel);
    let mut script_moves = Vec::new();
    for (x, y) in std::mem::take(&mut shell.host.window_moves) {
        match p.script_point(Vec2::new(x, y)) {
            Some((sx, sy)) => {
                info!("shell: pointer at window ({x}, {y}) → stage ({sx:.1}, {sy:.1}) (script)");
                // (as the real mouse: kept while the menus don't take it (the rider step), given to them once they do)
                let at = Vec2::new(x, y) / scale.max(0.01);
                p.state.last = Some(at);
                script_moves.push((at, (sx, sy)));
            }
            None => warn!("shell: pointer at window ({x}, {y}): no UI viewport to map it to (script)"),
        }
    }
    ui.pointer_hold(p.keys.pressed(KeyCode::AltLeft) || p.keys.pressed(KeyCode::AltRight));
    ui.pointer_in_use(p.state.shown);
    let device = ssx_ui::game::input::KEYBOARD_DEVICE;
    // (a pop-up up, or the run paused: the cursor shows for its choices)
    let menu_up = active && ui.fe.as_ref().is_some_and(|f| f.game_pause.paused || super::mod_input::popup_up(f));
    let f =
        Frame { scale, active, other_input, captured, rider_step, menu_up, script_moves, script_clicks, script_wheel };
    for m in pointer_frame(&mut p, &mut ui, &mut capture, &mut places, f) {
        match m {
            RiderMouse::Press(b) => {
                ui.press(device, b);
            }
            RiderMouse::Steps(n) => {
                p.state.rider_target = None;
                p.state.rider_steps = (p.state.rider_steps + n).clamp(-32, 32);
                p.state.rider_next.get_or_insert_with(std::time::Instant::now);
            }
            RiderMouse::Target(r) => {
                p.state.rider_steps = 0;
                p.state.rider_last_offset = None;
                p.state.rider_target = Some((r, 0));
                p.state.rider_next.get_or_insert_with(std::time::Instant::now);
            }
        }
    }
    if !rider_step {
        (p.state.rider_steps, p.state.rider_next, p.state.rider_target) = (0, None, None);
    }
    // (a clicked card: the list moves the shorter way till its rider's highlighted, a move at a time, looking again
    // after each)
    if let Some((rider, moves)) = p.state.rider_target.clone()
        && p.state.rider_steps == 0
        && !ssx_core::rider_showcase::menu_animating()
        && p.state.rider_next.is_none_or(|t| std::time::Instant::now() >= t)
    {
        // (where its card is drawn now: the way to move is toward it; a move that took it further away means the
        // list goes the other way from the button's side, and the moves turn round)
        let offset =
            ssx_core::rider_showcase::rider_offset(&rider).or_else(|| ssx_core::rider_showcase::steps_to(&rider));
        if let (Some(now), Some(before)) = (offset, p.state.rider_last_offset)
            && now.abs() > before.abs()
        {
            p.state.rider_flip = !p.state.rider_flip;
        }
        match offset {
            Some(n) if n != 0 && moves < MAX_TARGET_MOVES => {
                p.state.rider_quick = n.abs() > 1 || moves > 0;
                // (a card to the right comes in with the left move (the list's moves, as the game makes them, go the
                // other way from the cards' side); turned round should a move ever take it further away)
                p.state.rider_steps = if p.state.rider_flip { n.signum() } else { -n.signum() };
                p.state.rider_last_offset = Some(n);
                p.state.rider_target = Some((rider, moves + 1));
                p.state.rider_next = Some(std::time::Instant::now());
            }
            _ => {
                p.state.rider_target = None;
                p.state.rider_last_offset = None;
            }
        }
    }
    // (where the pointer is on the rider step: the card under it shows it)
    let size = p.window.single().map(|w| Vec2::new(w.width(), w.height())).ok();
    let at = p
        .state
        .last
        .zip(size)
        .filter(|(_, s)| rider_step && p.state.shown && s.x > 0.0 && s.y > 0.0)
        .map(|(a, s)| (a.x / s.x, a.y / s.y));
    ssx_core::rider_showcase::set_pointer(at);
    // (a soft sound (the menus' highlight) as the pointer comes onto another card; not while the list's moving under
    // it on its own)
    // (the highlighted card and the level's X button too)
    let hovered = at.and_then(|(x, y)| {
        if ssx_core::rider_showcase::on_prompt(x, y) {
            Some("\u{1}x-button".to_string())
        } else if ssx_core::rider_showcase::on_highlighted(x, y) {
            Some("\u{1}highlighted".to_string())
        } else {
            ssx_core::rider_showcase::hovered_rider()
        }
    });
    let moving =
        p.state.rider_target.is_some() || p.state.rider_steps != 0 || ssx_core::rider_showcase::menu_animating();
    if hovered != p.state.hovered_rider {
        if hovered.is_some()
            && !moving
            && let Some(fe) = ui.fe.as_mut()
        {
            fe.play_sound(HOVER_SOUND);
        }
        p.state.hovered_rider = hovered;
    }
    let now = std::time::Instant::now();
    // (several cards to go: the slides quick, each move as soon as the last slide's done)
    let far = p
        .state
        .rider_target
        .as_ref()
        .and_then(|(r, _)| ssx_core::rider_showcase::rider_offset(r))
        .is_some_and(|n| n.abs() > 1);
    ssx_core::rider_showcase::set_quick_scroll(p.state.rider_steps.abs() > 1 || p.state.rider_quick || far);
    if p.state.rider_steps != 0
        && p.state.rider_next.is_some_and(|t| now >= t)
        && !ssx_core::rider_showcase::menu_animating()
    {
        use ssx_ui::game::input::Button;
        let right = p.state.rider_steps > 0;
        let shown = if right { Button::DpadRight } else { Button::DpadLeft };
        ui.press(device, super::mod_input::rider_list_turned(shown));
        p.state.rider_quick = p.state.rider_steps.abs() > 1 || (p.state.rider_quick && p.state.rider_steps != 0);
        p.state.rider_steps -= if right { 1 } else { -1 };
        p.state.rider_next = Some(now + std::time::Duration::from_secs_f32(RIDER_STEP_EVERY));
    } else if p.state.rider_steps == 0 && p.state.rider_target.is_none() {
        p.state.rider_next = None;
        if !ssx_core::rider_showcase::menu_animating() {
            p.state.rider_quick = false;
        }
    }
    for line in std::mem::take(&mut ui.pointer.log) {
        info!("{line}");
    }
}

struct Frame {
    scale: f32,
    active: bool,
    other_input: bool,
    captured: bool,
    rider_step: bool,
    menu_up: bool,
    script_moves: Vec<(Vec2, (f32, f32))>,
    script_clicks: Vec<UiButton>,
    script_wheel: i32,
}

/// `captured`: a mod's menu holds the menu keys (port addition): the mouse is its, so the game's screens get no
/// moves, clicks or wheel, and the cursor shows (in a ride too). When the menu lets go, the game's pointer catches up
/// with the cursor.
fn pointer_frame(
    p: &mut PointerInput,
    ui: &mut GameUiRes,
    capture: &mut super::MenuCapture,
    places: &mut PlacementPointer,
    f: Frame,
) -> Vec<RiderMouse> {
    let Frame { scale, active, other_input, captured, rider_step, menu_up, script_moves, script_clicks, script_wheel } =
        f;
    let mut rider = Vec::new();
    if other_input {
        p.state.shown = false;
    }
    if p.state.capture_edge(captured).0 {
        for (i, b) in [UiButton::Left, UiButton::Right, UiButton::Middle].into_iter().enumerate() {
            if std::mem::take(&mut p.state.ui_down[i]) {
                ui.pointer_button(b, false);
                capture.keep_pointer_button(i);
            }
        }
    }
    let gate = active && capture.placements_open();
    let mut drag_ended = places.frame(gate);
    for (w, at) in script_moves {
        p.state.at = Some(w);
        if gate {
            places.moved(at, w);
        }
        if active && !captured && !places.dragging() {
            ui.pointer_move(at.0, at.1);
        } else {
            p.state.held = true;
        }
    }
    let moved: Vec<Vec2> = p.moved.read().map(|m| m.position).collect();
    // (the menus not taking the mouse (a mod's menu up, the rider step): where it is kept back, and given to them once
    // they do, so what comes up under a mouse at rest is found there, not where it was before)
    let taken = active && !captured && !places.dragging();
    if !taken {
        p.state.held = true;
    }
    if let Some(&pos) = moved.last()
        && p.state.last != Some(pos)
    {
        p.state.last = Some(pos);
        p.state.shown = true;
        p.state.at = Some(pos);
        if let Some((x, y)) = p.stage_point(pos, scale) {
            if gate {
                places.moved((x, y), pos);
            }
            if taken {
                ui.pointer_move(x, y);
                p.state.held = false;
            }
        }
    }
    let clicked = !p.buttons.is_empty() || !script_clicks.is_empty();
    if taken
        && p.state.held
        && (p.state.shown || clicked)
        && let Some(pos) = p.state.last
        && let Some((x, y)) = p.stage_point(pos, scale)
    {
        ui.pointer_move(x, y);
        p.state.held = false;
    }
    let buttons: Vec<(UiButton, bool)> = p
        .buttons
        .read()
        .filter_map(|b| {
            let ui_button = match b.button {
                MouseButton::Left => UiButton::Left,
                MouseButton::Right => UiButton::Right,
                MouseButton::Middle => UiButton::Middle,
                _ => return None,
            };
            Some((ui_button, b.state == ButtonState::Pressed))
        })
        .chain(script_clicks.into_iter().flat_map(|b| [(b, true), (b, false)]))
        .collect();
    let size = p.window.single().map(|w| Vec2::new(w.width(), w.height())).ok();
    for (b, down) in buttons {
        if down {
            p.state.shown = true;
        }
        // (the rider step: the 3-D rider turned as before (a click on it, the highlighted card, picks the rider), a
        // click on another card brings it to the highlighted place, on the level's X prompt buys it; the right button
        // is back)
        if rider_step {
            use ssx_ui::game::input::Button as Pad;
            let k = match b {
                UiButton::Left => 0,
                UiButton::Right => 1,
                _ => continue,
            };
            if down && on_model(p.state.last, size) {
                p.state.held_on_model[k] = true;
                continue;
            }
            if !down {
                if std::mem::take(&mut p.state.held_on_model[k]) && !ssx_core::rider_showcase::dragged() {
                    rider.push(RiderMouse::Press(if k == 0 { Pad::DigitalOne } else { Pad::DigitalTwo }));
                }
                continue;
            }
            if k == 1 {
                rider.push(RiderMouse::Press(Pad::DigitalTwo));
                continue;
            }
            let at =
                p.state.last.zip(size).filter(|(_, s)| s.x > 0.0 && s.y > 0.0).map(|(a, s)| (a.x / s.x, a.y / s.y));
            if let Some((x, y)) = at {
                if ssx_core::rider_showcase::on_prompt(x, y) {
                    rider.push(RiderMouse::Press(Pad::DigitalFour));
                } else if ssx_core::rider_showcase::on_highlighted(x, y) {
                    rider.push(RiderMouse::Press(Pad::DigitalOne));
                } else if let Some(r) = ssx_core::rider_showcase::rider_at(x, y) {
                    rider.push(RiderMouse::Target(r));
                } else {
                    match ssx_core::rider_showcase::card_at(x, y) {
                        Some(0) => rider.push(RiderMouse::Press(Pad::DigitalOne)),
                        Some(n) => rider.push(RiderMouse::Steps(n)),
                        None => {}
                    }
                }
            }
            continue;
        }
        let i = match b {
            UiButton::Left => 0,
            UiButton::Right => 1,
            UiButton::Middle => 2,
        };
        // (a package's placement under the pointer: its clicks and drags are the package's)
        if down {
            if gate
                && let Some(w) = p.state.at
                && let Some(at) = p.stage_point(w, scale)
                && places.press(i, at, w)
            {
                continue;
            }
        } else {
            match places.release(i) {
                places::Release::Pass => {}
                places::Release::Kept => continue,
                places::Release::DragEnd => {
                    drag_ended = true;
                    continue;
                }
                places::Release::Click => {
                    if capture.pointer_button(i, true) && active {
                        ui.pointer_button(b, true);
                        p.state.ui_down[i] = true;
                    }
                }
            }
        }
        let which = (i < 2).then_some(i);
        if let Some(k) = which
            && active
            && !captured
        {
            if down && on_model(p.state.last, size) {
                p.state.held_on_model[k] = true;
                continue;
            }
            if !down && std::mem::take(&mut p.state.held_on_model[k]) {
                if !ssx_core::rider_showcase::dragged() {
                    ui.pointer_button(b, true);
                    ui.pointer_button(b, false);
                }
                continue;
            }
        }
        if capture.pointer_button(i, down) && (active || !down) {
            ui.pointer_button(b, down);
            p.state.ui_down[i] = down;
        }
    }
    if drag_ended
        && active
        && !captured
        && let Some(w) = p.state.at
        && let Some((x, y)) = p.stage_point(w, scale)
    {
        ui.pointer_move(x, y);
    }
    let mut notches = script_wheel;
    for w in p.wheel.read() {
        match w.unit {
            MouseScrollUnit::Line => {
                // (turned back, the part left over from the other way is dropped)
                if p.state.lines * w.y < 0.0 {
                    p.state.lines = 0.0;
                }
                p.state.lines += w.y.clamp(-64.0, 64.0);
                let n = p.state.lines.trunc();
                p.state.lines -= n;
                notches = notches.saturating_add(n as i32);
            }
            MouseScrollUnit::Pixel => {
                if p.state.scroll * w.y < 0.0 {
                    p.state.scroll = 0.0;
                }
                p.state.scroll += w.y.clamp(-4096.0, 4096.0);
                let n = (p.state.scroll / PIXELS_PER_NOTCH).trunc();
                p.state.scroll -= n * PIXELS_PER_NOTCH;
                notches = notches.saturating_add(n as i32);
            }
        }
    }
    // (the wheel over the 3-D rider zooms it, not the menus)
    let at = if notches != 0 && gate { p.state.at.and_then(|w| p.stage_point(w, scale)) } else { None };
    let placed = at.is_some_and(|at| places.wheel(notches, at));
    if active && !captured && notches != 0 && !placed && !on_model(p.state.last, size) {
        ui.pointer_wheel(notches);
    }
    // (the rider step: the wheel moves the list, down to the right, up to the left)
    if rider_step && notches != 0 && !on_model(p.state.last, size) {
        rider.push(RiderMouse::Steps(-notches));
    }
    let scene = p.scene.as_deref_mut().and_then(UiScene::state);
    let kind = match scene.and_then(|s| s.vm.as_mut().map(|vm| (vm, &mut s.lib, &mut s.player))) {
        Some((vm, lib, player)) => vm.pointer_cursor(lib, player),
        None => Cursor::Arrow,
    };
    let visible = p.state.shown && (captured || rider_step || menu_up || (active && kind != Cursor::Hidden));
    let hand = !captured && kind == Cursor::Hand;
    if p.state.applied != Some((visible, hand)) {
        p.state.applied = Some((visible, hand));
        info!(
            "shell: the cursor {} ({})",
            if visible { "shown" } else { "hidden" },
            if hand { "hand" } else { "arrow" }
        );
        if let Ok((window, mut options)) = p.cursor.single_mut() {
            options.visible = visible;
            if let Some(c) = p.drawn.as_deref_mut() {
                c.hand = hand;
                // (drawn by the game, `ui::gpu::mouse_cursor`: the system's own shows nothing)
                if p.icons.is_empty()
                    && let Some(images) = p.images.as_deref_mut()
                {
                    p.commands.entity(window).insert(CursorIcon::from(empty_cursor(images)));
                }
            }
        }
    }
    rider
}

/// The pointer without the Enhanced Menus mod: as before it (the cursor shown over the intro, Alt a key like any
/// other, a wheel's line a notch as rounded, the system's own cursor with its hand); a script's clicks and wheel
/// (the port's tests) given as the mouse's.
fn pointer_system_plain(
    p: &mut PointerInput,
    shell: &mut super::Shell,
    ui: &mut GameUiRes,
    level: Option<&crate::shell::game_level::LevelGame>,
    capture: &mut super::MenuCapture,
    places: &mut PlacementPointer,
) {
    let riding = level.is_some_and(|l| l.takes_input()) && !ui.fe.as_ref().is_some_and(|f| f.game_pause.paused);
    let other_input = p.keys.get_just_pressed().len() > 0
        || p.pads.iter().any(|g| g.get_just_pressed().next().is_some() || g.left_stick().length() > 0.5)
        || std::mem::take(&mut shell.host.script_pad);
    if std::mem::take(&mut shell.host.script_pointer) {
        p.state.shown = true;
    }
    let scale = p.window.single().map_or(1.0, |w| w.scale_factor());
    let active = shell.started && !riding;
    let script_clicks = std::mem::take(&mut shell.host.window_clicks);
    let script_wheel = std::mem::take(&mut shell.host.window_wheel);
    let mut script_moves = Vec::new();
    for (x, y) in std::mem::take(&mut shell.host.window_moves) {
        match p.script_point(Vec2::new(x, y)) {
            Some((sx, sy)) => {
                info!("shell: pointer at window ({x}, {y}) → stage ({sx:.1}, {sy:.1}) (script)");
                script_moves.push((Vec2::new(x, y) / scale.max(f32::MIN_POSITIVE), (sx, sy)));
            }
            None => warn!("shell: pointer at window ({x}, {y}): no UI viewport to map it to (script)"),
        }
    }
    let f = Frame {
        scale,
        active,
        other_input,
        captured: false,
        rider_step: false,
        menu_up: false,
        script_moves,
        script_clicks,
        script_wheel,
    };
    pointer_frame_plain(p, ui, capture, places, f);
    for line in std::mem::take(&mut ui.pointer.log) {
        info!("{line}");
    }
}

/// `pointer_frame` without the Enhanced Menus mod: as before it.
fn pointer_frame_plain(
    p: &mut PointerInput,
    ui: &mut GameUiRes,
    capture: &mut super::MenuCapture,
    places: &mut PlacementPointer,
    f: Frame,
) {
    let Frame { scale, active, other_input, script_moves, script_clicks, script_wheel, .. } = f;
    if other_input {
        p.state.shown = false;
    }
    let held = capture.held();
    let (began, ended) = p.state.capture_edge(held);
    if began {
        for (i, b) in [UiButton::Left, UiButton::Right, UiButton::Middle].into_iter().enumerate() {
            if std::mem::take(&mut p.state.ui_down[i]) {
                ui.pointer_button(b, false);
                capture.keep_pointer_button(i);
            }
        }
    }
    let gate = active && capture.placements_open();
    let mut drag_ended = places.frame(gate);
    for (w, at) in script_moves {
        p.state.at = Some(w);
        if gate {
            places.moved(at, w);
        }
        if !places.dragging() {
            ui.pointer_move(at.0, at.1);
        }
    }
    let moved: Vec<Vec2> = p.moved.read().map(|m| m.position).collect();
    let mut place = None;
    if let Some(&pos) = moved.last()
        && p.state.last != Some(pos)
    {
        p.state.last = Some(pos);
        p.state.shown = true;
        p.state.at = Some(pos);
        place = Some(pos);
    }
    if gate
        && let Some(pos) = place
        && let Some(at) = p.stage_point(pos, scale)
    {
        places.moved(at, pos);
    }
    if ended {
        place = place.or(p.state.last);
    }
    if active
        && !held
        && !places.dragging()
        && let Some(pos) = place
        && let Some((x, y)) = p.stage_point(pos, scale)
    {
        ui.pointer_move(x, y);
    }
    let buttons: Vec<(UiButton, bool)> = p
        .buttons
        .read()
        .filter_map(|b| {
            let ui_button = match b.button {
                MouseButton::Left => UiButton::Left,
                MouseButton::Right => UiButton::Right,
                MouseButton::Middle => UiButton::Middle,
                _ => return None,
            };
            Some((ui_button, b.state == ButtonState::Pressed))
        })
        .chain(script_clicks.into_iter().flat_map(|b| [(b, true), (b, false)]))
        .collect();
    for (b, down) in buttons {
        if down {
            p.state.shown = true;
        }
        let i = match b {
            UiButton::Left => 0,
            UiButton::Right => 1,
            UiButton::Middle => 2,
        };
        if down {
            if gate
                && let Some(w) = p.state.at
                && let Some(at) = p.stage_point(w, scale)
                && places.press(i, at, w)
            {
                continue;
            }
        } else {
            match places.release(i) {
                places::Release::Pass => {}
                places::Release::Kept => continue,
                places::Release::DragEnd => {
                    drag_ended = true;
                    continue;
                }
                places::Release::Click => {
                    if capture.pointer_button(i, true) && active {
                        ui.pointer_button(b, true);
                        p.state.ui_down[i] = true;
                    }
                }
            }
        }
        if capture.pointer_button(i, down) && (active || !down) {
            ui.pointer_button(b, down);
            p.state.ui_down[i] = down;
        }
    }
    if drag_ended
        && active
        && !held
        && let Some(w) = p.state.at
        && let Some((x, y)) = p.stage_point(w, scale)
    {
        ui.pointer_move(x, y);
    }
    let mut notches = script_wheel;
    for w in p.wheel.read() {
        match w.unit {
            MouseScrollUnit::Line => notches = notches.saturating_add(w.y.round().clamp(-64.0, 64.0) as i32),
            MouseScrollUnit::Pixel => {
                p.state.scroll += w.y.clamp(-4096.0, 4096.0);
                let n = (p.state.scroll / PIXELS_PER_NOTCH).trunc();
                p.state.scroll -= n * PIXELS_PER_NOTCH;
                notches = notches.saturating_add(n as i32);
            }
        }
    }
    let at = if notches != 0 && gate { p.state.at.and_then(|w| p.stage_point(w, scale)) } else { None };
    let placed = at.is_some_and(|at| places.wheel(notches, at));
    if active && !held && notches != 0 && !placed {
        ui.pointer_wheel(notches);
    }
    let scene = p.scene.as_deref_mut().and_then(UiScene::state);
    let kind = match scene.and_then(|s| s.vm.as_mut().map(|vm| (vm, &mut s.lib, &mut s.player))) {
        Some((vm, lib, player)) => vm.pointer_cursor(lib, player),
        None => Cursor::Arrow,
    };
    let visible = p.state.shown && (held || (active && kind != Cursor::Hidden));
    let hand = !held && kind == Cursor::Hand;
    if p.state.applied != Some((visible, hand)) {
        p.state.applied = Some((visible, hand));
        info!(
            "shell: the cursor {} ({})",
            if visible { "shown" } else { "hidden" },
            if hand { "hand" } else { "arrow" }
        );
        if let Ok((window, mut options)) = p.cursor.single_mut() {
            options.visible = visible;
            let icon: CursorIcon = if hand { SystemCursorIcon::Pointer } else { SystemCursorIcon::Default }.into();
            match p.icons.single_mut() {
                Ok(mut i) => *i = icon,
                Err(_) => {
                    p.commands.entity(window).insert(icon);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAGE: RectF = RectF { x0: 0.0, y0: 0.0, x1: 25600.0, y1: 14400.0 };

    fn at(w: u32, h: u32, x: f32, y: f32) -> (f32, f32) {
        let vp = URect::new(0, 0, w, h);
        window_to_stage(Vec2::new(x, y), vp, STAGE, ScaleMode::NoBorder).expect("a point")
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn window_points_map_onto_the_stage_at_every_size_and_aspect() {
        assert!(near(at(1920, 1080, 960.0, 540.0), (640.0, 360.0)));
        assert!(near(at(1920, 1080, 0.0, 0.0), (0.0, 0.0)));
        assert!(near(at(1920, 1080, 1920.0, 1080.0), (1280.0, 720.0)));
        assert!(near(at(2560, 1440, 1280.0, 720.0), (640.0, 360.0)));
        assert!(near(at(2560, 1440, 256.0, 1296.0), (128.0, 648.0)));
        assert!(near(at(1280, 720, 300.0, 250.0), (300.0, 250.0)));
        assert!(near(at(1024, 768, 512.0, 384.0), (640.0, 360.0)));
        let left = at(1024, 768, 0.0, 0.0);
        assert!(near(left, ((1365.333 - 1024.0) / 2.0 / (768.0 / 720.0), 0.0)), "{left:?}");
        assert!(near(at(1280, 800, 640.0, 400.0), (640.0, 360.0)));
        assert!(near(at(1280, 800, 0.0, 800.0), (64.0, 720.0)));
        assert!(near(at(2560, 1080, 1280.0, 540.0), (640.0, 360.0)));
        assert!(near(at(2560, 1080, 320.0, 0.0), (0.0, 0.0)));
        assert!(near(at(2560, 1080, 2240.0, 1080.0), (1280.0, 720.0)));
        assert!(near(at(2560, 1080, 0.0, 540.0), (-213.333, 360.0)));
        assert!(near(at(3440, 1440, 440.0, 1440.0), (0.0, 720.0)));
        assert!(near(at(5120, 1440, 5120.0, 0.0), (1920.0, 0.0)));
        let vp = URect::new(100, 50, 100 + 1280, 50 + 720);
        let p = window_to_stage(Vec2::new(100.0, 50.0), vp, STAGE, ScaleMode::NoBorder).unwrap();
        assert!(near(p, (0.0, 0.0)));
        assert_eq!(window_to_stage(Vec2::ZERO, URect::new(0, 0, 0, 0), STAGE, ScaleMode::NoBorder), None);
    }

    #[test]
    fn a_capture_begins_and_ends_once() {
        let mut s = PointerShell::default();
        assert_eq!(s.capture_edge(false), (false, false));
        assert_eq!(s.capture_edge(true), (true, false));
        assert_eq!(s.capture_edge(true), (false, false));
        assert_eq!(s.capture_edge(false), (false, true));
        assert_eq!(s.capture_edge(false), (false, false));
    }

    #[test]
    fn a_render_resolution_scales_the_pointer_with_the_frame() {
        let viewport = URect::new(0, 0, 1920, 1080);
        assert_eq!(
            on_viewport(Vec2::new(3840.0, 2160.0), Vec2::new(3840.0, 2160.0), viewport),
            Vec2::new(1920.0, 1080.0)
        );
        assert_eq!(
            on_viewport(Vec2::new(1920.0, 1080.0), Vec2::new(3840.0, 2160.0), viewport),
            Vec2::new(960.0, 540.0)
        );
        let own = URect::new(0, 0, 3840, 2160);
        assert_eq!(on_viewport(Vec2::new(1920.0, 1080.0), Vec2::new(3840.0, 2160.0), own), Vec2::new(1920.0, 1080.0));
        assert_eq!(on_viewport(Vec2::new(10.0, 20.0), Vec2::ZERO, viewport), Vec2::new(10.0, 20.0));
    }
}
