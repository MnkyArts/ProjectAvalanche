//! The Enhanced Menus game update: the menus' added buttons (the shop, the suit window, the 3-D rider select, the colour
//! wheel, the test peak), taken from each device's frame before the game's own reader has it.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use ssx_ui::game::GameUi;
use ssx_ui::game::input::reader::{self as r, BUTTONS, ButtonFrame, DEVICES, DeviceFrame, SLOTS};
use ssx_ui::game::input::{Button, KEYBOARD_DEVICE};

/// On the rider list: held this long, left or right starts moving the list on its own; then a card every this often
/// (seconds; a card's slide is about this long, so the list never outruns its cards).
const RIDER_REPEAT_DELAY: f32 = 0.4;
const RIDER_REPEAT_EVERY: f32 = 0.22;
/// On the equipment screen's lists (its options, its gear, the full list): held this long, then an item this often.
const LIST_REPEAT_DELAY: f32 = 0.4;
const LIST_REPEAT_EVERY: f32 = 0.13;
/// On the shop's glow colour wheel: held this long, then a step this often (its mark gliding round the wheel).
const WHEEL_REPEAT_DELAY: f32 = 0.15;
const WHEEL_REPEAT_EVERY: f32 = 0.016;
/// The left stick held this far over counts as held that way.
const REPEAT_STICK: f32 = 0.4;
/// A chosen colour wheel's mark gliding (the D-pad or the arrows held, or the left stick tilted all the way): this many
/// of the wheel's radii a second, then faster (up to `WHEEL_FAST`) held a while; the D-pad's and the arrows' after
/// `WHEEL_HOLD` held (a tap a small step), the stick's at once, slower as it's tilted less.
const WHEEL_SPEED: f32 = 1.4;
const WHEEL_FAST: f32 = 2.8;
const WHEEL_HOLD: f32 = 0.12;
/// The left stick tilted less than this (from where it rests): not moving the wheel's mark.
const WHEEL_STICK_DEAD: f32 = 0.2;
/// A stick resting further over than this when the wheel is chosen is taken as held, not as where it rests.
const WHEEL_REST_MAX: f32 = 0.35;
/// A chosen colour wheel's mark gliding: the last frame it moved, and since when it's been held.
static WHEEL_GLIDE: std::sync::Mutex<Option<(Instant, Instant)>> = std::sync::Mutex::new(None);
/// Where each pad's left stick rests, read when the wheel was chosen: a stick that doesn't come back to the middle
/// (worn, or drifting) would else keep gliding the mark after it's let go.
static WHEEL_REST: std::sync::Mutex<Vec<(Entity, Vec2)>> = std::sync::Mutex::new(Vec::new());

/// A pop-up is up (a question, a message): the mouse and the keyboard work in it on any screen.
pub(crate) fn popup_up(fe: &ssx_ui::game::fe::FrontEnd) -> bool {
    !fe.popups.stack.is_empty()
}

/// Where a held direction scrolls on its own (the Custom Event Menus mod): the rider list (left and right), and the
/// equipment screen's other lists and its full list (every way); the first delay and then how often.
fn hold_repeat(ui: &GameUi, b: Button) -> Option<(f32, f32)> {
    if !ssx_core::rider_showcase::enabled() {
        return None;
    }
    let fe = ui.fe.as_ref()?;
    let horizontal = matches!(b, Button::DpadLeft | Button::DpadRight);
    let vertical = matches!(b, Button::DpadUp | Button::DpadDown);
    if ssx_ui::game::fe::equipment::showcase::active(fe) {
        return horizontal.then_some((RIDER_REPEAT_DELAY, RIDER_REPEAT_EVERY));
    }
    // (a chosen colour wheel: its mark glides itself (`glide_wheel`), not by repeated presses)
    if ssx_ui::game::fe::equipment::perk_wheel_active(fe) {
        return None;
    }
    // (the shop's glow colour wheel: its mark and its slider move smoothly while held; its other drop-downs as lists)
    // (its chosen wheel's mark and its sliders' handles glide; moving between its parts steps as a list does)
    if ssx_ui::game::fe::equipment::perk_menu_wheel(fe) {
        if ssx_ui::game::fe::equipment::perk_menu_glides(fe, b) {
            return Some((WHEEL_REPEAT_DELAY, WHEEL_REPEAT_EVERY));
        }
        return (horizontal || vertical).then_some((LIST_REPEAT_DELAY, LIST_REPEAT_EVERY));
    }
    let lists = fe.screen == ssx_ui::game::fe::screens::id::EQUIPMENT || fe.screen == 0x31;
    (lists && (horizontal || vertical)).then_some((LIST_REPEAT_DELAY, LIST_REPEAT_EVERY))
}

/// LB pressed in a colour wheel's drop-down, not let go yet: since when, and whether the right stick's moved the
/// camera meanwhile (LB held with it pans the view: only a tap goes to the last swatch).
static LB_TAP: std::sync::Mutex<Option<(Instant, bool)>> = std::sync::Mutex::new(None);
/// The longest LB's held for a tap (seconds), and how far the right stick's tilted to be moving the camera.
const LB_TAP_SECS: f32 = 0.4;
const LB_PAN_TILT: f32 = 0.2;

/// LB let go in a colour wheel's drop-down: the last swatch, if it was a tap.
pub(super) fn wheel_bumper(pads: &Query<(Entity, &Gamepad)>, ui: &mut GameUi) {
    let Ok(mut tap) = LB_TAP.lock() else { return };
    let Some((since, panned)) = tap.as_mut() else { return };
    *panned |= pads.iter().any(|(_, p)| p.right_stick().length() > LB_PAN_TILT);
    if pads.iter().any(|(_, p)| p.pressed(GamepadButton::LeftTrigger)) {
        return;
    }
    let tapped = !*panned && since.elapsed().as_secs_f32() < LB_TAP_SECS;
    *tap = None;
    if tapped && let Some(fe) = ui.fe.as_mut().filter(|fe| ssx_ui::game::fe::equipment::perk_menu_wheel(fe)) {
        ssx_ui::game::fe::equipment::take_shop_window_press(fe, Button::LeftBumper);
    }
}

/// A chosen colour wheel's mark glided any way (diagonals too) while the D-pad, the arrows or the left stick are
/// held: the stick's tilt its speed, the D-pad's and the arrows' after a moment held (a tap its own small step).
pub(super) fn glide_wheel(
    keys: &ButtonInput<KeyCode>,
    pads: &Query<(Entity, &Gamepad)>,
    no_keys: bool,
    ui: &mut GameUi,
) {
    let active = ui.fe.as_ref().is_some_and(ssx_ui::game::fe::equipment::perk_wheel_active);
    let Ok(mut glide) = WHEEL_GLIDE.lock() else { return };
    let Ok(mut rest) = WHEEL_REST.lock() else { return };
    if !active {
        rest.clear();
    }
    // (across, down)
    let (mut digital, mut analog) = (Vec2::ZERO, Vec2::ZERO);
    if active {
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        for (entity, p) in pads {
            digital += Vec2::new(
                on(p.pressed(GamepadButton::DPadRight)) - on(p.pressed(GamepadButton::DPadLeft)),
                on(p.pressed(GamepadButton::DPadDown)) - on(p.pressed(GamepadButton::DPadUp)),
            );
            let axis = |a: GamepadAxis| p.get(a).unwrap_or(0.0);
            let raw = Vec2::new(axis(GamepadAxis::LeftStickX), -axis(GamepadAxis::LeftStickY));
            let at = match rest.iter().find(|(e, _)| *e == entity) {
                Some(&(_, at)) => at,
                None => {
                    let at = if raw.length() <= WHEEL_REST_MAX { raw } else { Vec2::ZERO };
                    rest.push((entity, at));
                    at
                }
            };
            let s = raw - at;
            let tilt = s.length().min(1.0);
            if tilt > WHEEL_STICK_DEAD {
                // (eased: a small tilt for a fine move)
                let t = (tilt - WHEEL_STICK_DEAD) / (1.0 - WHEEL_STICK_DEAD);
                analog += s / s.length() * t.powf(1.6);
            }
        }
        if !no_keys {
            let k = |c: KeyCode| on(keys.pressed(c));
            digital +=
                Vec2::new(k(KeyCode::ArrowRight) - k(KeyCode::ArrowLeft), k(KeyCode::ArrowDown) - k(KeyCode::ArrowUp));
        }
    }
    if digital == Vec2::ZERO && analog == Vec2::ZERO {
        *glide = None;
        return;
    }
    let now = Instant::now();
    let (last, since) = glide.unwrap_or((now, now));
    *glide = Some((now, since));
    let dt = (now - last).as_secs_f32().min(0.05);
    let held = (now - since).as_secs_f32();
    let speed = WHEEL_SPEED + (WHEEL_FAST - WHEEL_SPEED) * ((held - 0.5) / 0.7).clamp(0.0, 1.0);
    let digital = if held >= WHEEL_HOLD { digital.clamp_length_max(1.0) } else { Vec2::ZERO };
    let v = (digital + analog).clamp_length_max(1.0) * speed * dt;
    if let Some(fe) = ui.fe.as_mut() {
        ssx_ui::game::fe::equipment::perk_wheel_glide(fe, v.x, v.y);
    }
}

/// The rider list's left and right swapped (the 3D Rider Select mod: its list runs from the highlighted card rightwards,
/// so right moves the next rider in).
pub(super) fn rider_list_turned(b: Button) -> Button {
    match b {
        Button::DpadLeft => Button::DpadRight,
        Button::DpadRight => Button::DpadLeft,
        other => other,
    }
}

/// What the added menus do with each device's buttons.
#[derive(Clone, Debug, Default)]
pub(super) struct ModInput {
    devices: [DeviceMods; DEVICES],
    /// A held direction (the D-pad, the arrows or the left stick) on a list that scrolls on its own while it's held:
    /// which, from which device, and when it next moves the list again.
    hold: Option<(Button, u8, Instant)>,
}

#[derive(Clone, Copy, Debug, Default)]
struct DeviceMods {
    /// A button an added menu took, kept from the game until it's up.
    taken: [bool; BUTTONS],
    /// A button that stands for another (Enter for A, the rider list's left and right), until it's up.
    stands_for: [Option<usize>; BUTTONS],
    stick: super::pads::PadState,
    stick_taken: bool,
    stick_turned: bool,
    trigger_taken: [bool; 2],
}

fn rider_list(ui: &GameUi) -> bool {
    ssx_core::rider_showcase::enabled()
        && ui.fe.as_ref().is_some_and(|fe| ssx_ui::game::fe::equipment::showcase::active(fe) && !popup_up(fe))
}

impl ModInput {
    pub(super) fn frame(&mut self, ui: &mut GameUi, device: u8, f: &mut DeviceFrame) {
        let Some(mut m) = self.devices.get(usize::from(device)).copied() else { return };
        let keyboard = device == KEYBOARD_DEVICE;
        let mut out = [ButtonFrame::default(); BUTTONS];
        for s in 0..BUTTONS {
            let b = f.buttons[s];
            if b.pressed {
                m.stands_for[s] = None;
                let mut press = s;
                // (in the menus the keyboard's Enter selects (A), as Space does, but on the "press start" screen,
                // where it's START)
                if keyboard
                    && s == r::START
                    && ssx_core::rider_showcase::enabled()
                    && ui.fe.as_ref().is_none_or(|fe| fe.screen != ssx_ui::game::fe::screens::id::BOOT)
                {
                    press = r::A;
                }
                m.taken[s] = SLOTS[press].is_some_and(|button| self.take(ui, button, device, false));
                if rider_list(ui) {
                    press = match press {
                        r::DPAD_LEFT => r::DPAD_RIGHT,
                        r::DPAD_RIGHT => r::DPAD_LEFT,
                        p => p,
                    };
                }
                if press != s {
                    m.stands_for[s] = Some(press);
                }
            }
            if !m.taken[s] {
                let o = &mut out[m.stands_for[s].unwrap_or(s)];
                o.held |= b.held;
                o.pressed |= b.pressed;
                o.released |= b.released;
            }
            if !b.held {
                m.taken[s] = false;
                if !b.pressed && !b.released {
                    m.stands_for[s] = None;
                }
            }
        }
        f.buttons = out;
        if !keyboard {
            let stick = Vec2::new(f.sticks[0], f.sticks[1]);
            for b in m.stick.step(stick, f.triggers.unwrap_or_default()) {
                let taken = self.take(ui, b, device, true);
                match b {
                    Button::LeftTrigger => m.trigger_taken[0] = taken,
                    Button::RightTrigger => m.trigger_taken[1] = taken,
                    _ => (m.stick_taken, m.stick_turned) = (taken, rider_list(ui)),
                }
            }
            if stick.x.abs().max(stick.y.abs()) <= super::pads::STICK_DPAD {
                (m.stick_taken, m.stick_turned) = (false, false);
            }
            if m.stick_turned {
                f.sticks[0] = -f.sticks[0];
            }
            if m.stick_taken {
                (f.sticks[0], f.sticks[1]) = (0.0, 0.0);
            }
            if let Some(t) = f.triggers.as_mut() {
                for (taken, v) in m.trigger_taken.iter_mut().zip(t) {
                    *taken &= *v >= 0.5;
                    if *taken {
                        *v = 0.0;
                    }
                }
            }
        }
        self.devices[usize::from(device)] = m;
    }

    /// Whether an added menu takes this press (the game's menus then don't get it).
    fn take(&mut self, ui: &mut GameUi, b: Button, device: u8, stick: bool) -> bool {
        use ssx_ui::game::fe::equipment as eq;
        // (without the Enhanced Menus mod (its menus off): only the test peak's Y, none of its added buttons)
        if !ssx_core::rider_showcase::enabled() {
            return !stick && ui.fe.as_mut().is_some_and(|fe| ssx_ui::game::fe::globe::take_test_peak_press(fe, b));
        }
        let direction = matches!(b, Button::DpadUp | Button::DpadDown | Button::DpadLeft | Button::DpadRight);
        // (LB in a colour wheel: when it's let go (`wheel_bumper`))
        if b == Button::LeftBumper && ui.fe.as_ref().is_some_and(eq::perk_menu_wheel) {
            if let Ok(mut tap) = LB_TAP.lock() {
                *tap = Some((Instant::now(), false));
            }
            return true;
        }
        // (a chosen colour wheel: the stick glides its mark (`glide_wheel`), no steps as the D-pad's)
        if stick && direction && ui.fe.as_ref().is_some_and(eq::perk_wheel_active) {
            return true;
        }
        if !stick && let Some(fe) = ui.fe.as_mut() {
            // (A on Start Run as the gear steps come up (the menu has nothing chosen yet): put in as down, up, A; the
            // 3D Rider Select mod: Y on a suit opens its menu (a favourite, its full portrait), which then takes the
            // buttons while it's up; X in the suit window, its items all shown, sells the hovered item)
            if eq::take_start_press(fe, b, device) || eq::take_suit_press(fe, b) || eq::take_sell_press(fe, b) {
                return true;
            }
        }
        // (the right stick having scrolled the gear list: the next direction (or A) highlights its top left item)
        if ssx_ui::render::take_gear_view_nav(b) {
            return true;
        }
        // (the Custom Event Menus mod: B in a suit window with no items shuts it (the menu doesn't); left from the Suit
        // or the Board onto the shop button, and its buttons while it's highlighted; up and down round the suit
        // window's list, top to bottom)
        let shop = ui.fe.as_mut().is_some_and(|fe| {
            (!stick && eq::take_empty_back(fe, b))
                || eq::take_shop_press(fe, b)
                || eq::take_shop_window_press(fe, b)
                || eq::take_grid_wrap(fe, b)
        });
        if shop {
            // (held in the shop's drop-downs: it keeps going there too)
            if ui.fe.as_ref().is_some_and(eq::perk_menu_open) {
                self.hold(ui, b, device);
            }
            return true;
        }
        // (the test peak: Y on its drop screen turns its events between Trick It and Race It)
        if !stick && ui.fe.as_mut().is_some_and(|fe| ssx_ui::game::fe::globe::take_test_peak_press(fe, b)) {
            return true;
        }
        self.hold(ui, b, device);
        false
    }

    fn hold(&mut self, ui: &GameUi, b: Button, device: u8) {
        if let Some((delay, _)) = hold_repeat(ui, b) {
            self.hold = Some((b, device, Instant::now() + Duration::from_secs_f32(delay)));
        }
    }

    /// A direction held keeps the list going, an item at a time (on the rider list no faster than the cards slide).
    pub(super) fn repeat(
        &mut self,
        ui: &mut GameUi,
        keys: &ButtonInput<KeyCode>,
        pads: &Query<(Entity, &Gamepad)>,
        focused: bool,
    ) {
        let Some((b, device, next)) = self.hold else { return };
        let (key, button, axis, sign) = match b {
            Button::DpadLeft => (KeyCode::ArrowLeft, GamepadButton::DPadLeft, GamepadAxis::LeftStickX, -1.0),
            Button::DpadRight => (KeyCode::ArrowRight, GamepadButton::DPadRight, GamepadAxis::LeftStickX, 1.0),
            Button::DpadUp => (KeyCode::ArrowUp, GamepadButton::DPadUp, GamepadAxis::LeftStickY, 1.0),
            _ => (KeyCode::ArrowDown, GamepadButton::DPadDown, GamepadAxis::LeftStickY, -1.0),
        };
        let held = (keys.pressed(key) && !focused)
            || pads.iter().any(|(_, p)| p.pressed(button) || p.get(axis).unwrap_or(0.0) * sign > REPEAT_STICK);
        let Some((_, every)) = hold_repeat(ui, b).filter(|_| held) else {
            self.hold = None;
            return;
        };
        let now = Instant::now();
        if now < next {
            return;
        }
        // (the shop's drop-downs take it themselves)
        let taken = ui.fe.as_mut().is_some_and(|fe| {
            ssx_ui::game::fe::equipment::perk_menu_open(fe)
                && ssx_ui::game::fe::equipment::take_shop_window_press(fe, b)
        });
        if !taken {
            ui.press_again(device, if rider_list(ui) { rider_list_turned(b) } else { b });
        }
        self.hold = Some((b, device, now + Duration::from_secs_f32(every)));
    }
}
