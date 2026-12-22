use std::time::Duration;

use super::poll::{FrameSpan, Poll};
use super::{Button, Input, InputProvider, KEYBOARD_DEVICE, PADS};

pub const DEVICES: usize = PADS + 1;

pub const BUTTONS: usize = 16;
pub const DPAD_LEFT: usize = 0;
pub const DPAD_UP: usize = 1;
pub const DPAD_RIGHT: usize = 2;
pub const DPAD_DOWN: usize = 3;
pub const X: usize = 4;
pub const Y: usize = 5;
pub const B: usize = 6;
pub const A: usize = 7;
pub const BACK: usize = 8;
pub const START: usize = 9;
pub const LEFT_SHOULDER: usize = 10;
pub const RIGHT_SHOULDER: usize = 11;
pub const LEFT_TRIGGER: usize = 12;
pub const RIGHT_TRIGGER: usize = 13;
pub const LEFT_STICK_CLICK: usize = 14;
pub const RIGHT_STICK_CLICK: usize = 15;

pub const SLOTS: [Option<Button>; BUTTONS] = [
    Some(Button::DpadLeft),
    Some(Button::DpadUp),
    Some(Button::DpadRight),
    Some(Button::DpadDown),
    Some(Button::DigitalFour),
    Some(Button::DigitalThree),
    Some(Button::DigitalTwo),
    Some(Button::DigitalOne),
    Some(Button::Select),
    Some(Button::Start),
    Some(Button::LeftBumper),
    Some(Button::RightBumper),
    Some(Button::LeftTrigger),
    Some(Button::RightTrigger),
    None,
    None,
];

pub fn button_slot(b: Button) -> Option<usize> {
    match b {
        Button::Ras => Some(RIGHT_STICK_CLICK),
        Button::Disconnect => None,
        b => SLOTS.iter().position(|m| *m == Some(b)),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonFrame {
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeviceFrame {
    pub buttons: [ButtonFrame; BUTTONS],
    pub triggers: Option<[f32; 2]>,
    pub sticks: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadValues {
    pub connected: bool,
    pub sticks: [f32; 4],
    pub buttons: [f32; BUTTONS],
}

#[derive(Clone, Copy, Debug, Default)]
struct DevicePolls {
    buttons: [Poll; BUTTONS],
    triggers: Option<[f32; 2]>,
    sticks: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadContext {
    pub active_pad: Option<usize>,
    pub disconnect: Option<u8>,
    pub search: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PadReader {
    devices: [DevicePolls; DEVICES],
    frames: [Option<DeviceFrame>; DEVICES],
    clock: Duration,
    pulses: [u16; DEVICES],
    script_holds: u16,
    script_stick: Option<[f32; 2]>,
    polled: [PadValues; DEVICES],
    last: [PadValues; DEVICES],
}

impl PadReader {
    pub fn set_frame(&mut self, device: usize, frame: DeviceFrame) {
        if let Some(f) = self.frames.get_mut(device) {
            *f = Some(frame);
        }
    }

    pub fn pulse(&mut self, device: usize, button: Button) -> bool {
        match (button_slot(button), self.pulses.get_mut(device)) {
            (Some(s), Some(p)) => {
                *p |= 1 << s;
                true
            }
            _ => false,
        }
    }

    pub fn script_hold(&mut self, button: Button, down: bool) -> bool {
        let Some(s) = button_slot(button) else { return false };
        if down {
            self.script_holds |= 1 << s;
        } else {
            self.script_holds &= !(1 << s);
        }
        true
    }

    pub fn script_stick(&mut self, x: f32, y: f32) {
        self.script_stick = (x != 0.0 || y != 0.0).then_some([x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)]);
    }

    pub fn frame(&mut self, dt: f64, step: f64) {
        let start = self.clock;
        self.clock += Duration::from_secs_f64(dt.max(0.0));
        let span = FrameSpan { start, end: self.clock, step: Duration::from_secs_f64(step) };
        for (d, f) in self.devices.iter_mut().zip(self.frames.iter_mut()) {
            match f.take() {
                Some(f) => {
                    for (p, b) in d.buttons.iter_mut().zip(&f.buttons) {
                        p.observe(b.held, b.pressed, b.released, span);
                    }
                    (d.triggers, d.sticks) = (f.triggers, f.sticks);
                }
                None => {
                    for p in &mut d.buttons {
                        p.observe(p.state(), false, false, span);
                    }
                }
            }
        }
    }

    pub fn poll(&mut self, connected: [bool; DEVICES]) -> &[PadValues; DEVICES] {
        for (i, d) in self.devices.iter_mut().enumerate() {
            let mut pulses = std::mem::take(&mut self.pulses[i]);
            if i == usize::from(super::SCRIPT_DEVICE) {
                pulses |= self.script_holds;
            }
            let mut v = PadValues { connected: connected[i], sticks: d.sticks, buttons: [0.0; BUTTONS] };
            for (s, p) in d.buttons.iter_mut().enumerate() {
                v.buttons[s] = if p.step() || pulses & (1 << s) != 0 { 1.0 } else { 0.0 };
            }
            if let Some(t) = d.triggers {
                for (s, t) in [(LEFT_TRIGGER, t[0]), (RIGHT_TRIGGER, t[1])] {
                    v.buttons[s] = if pulses & (1 << s) != 0 { 1.0 } else { t };
                }
            }
            if i == usize::from(super::SCRIPT_DEVICE)
                && let Some([x, y]) = self.script_stick
            {
                (v.sticks[0], v.sticks[1]) = (x, y);
            }
            self.polled[i] = v;
        }
        &self.polled
    }

    pub fn polled(&self) -> &[PadValues; DEVICES] {
        &self.polled
    }

    pub fn clear_pads(&mut self) {
        for v in &mut self.polled[..PADS] {
            *v = PadValues { connected: v.connected, ..PadValues::default() };
        }
    }

    pub fn read(&mut self, cx: ReadContext, out: &mut InputProvider) {
        for d in 0..PADS {
            if cx.active_pad.is_none_or(|a| a == d) {
                self.read_pad(d, cx, out);
            }
        }
        self.read_keyboard(cx, out);
    }

    fn read_pad(&mut self, d: usize, cx: ReadContext, out: &mut InputProvider) {
        let device = d as u8;
        let mut cur = self.polled[d];
        if !cur.connected {
            if cx.disconnect == Some(device) {
                out.push_from(Input::Button { button: Button::Disconnect, down: true }, device);
            }
            self.last[d] = PadValues::default();
            return;
        }
        let last = self.last[d];
        post_changes(&cur, &last, device, cx.search, out);
        stick_dpad(&mut cur, &last, device, out);
        self.last[d] = cur;
    }

    // PORT(choice): the PC keyboard is read as one device with a pad's buttons (`KEYBOARD_DEVICE`, the port's key map),
    // their changes posted in the pad's id order and no stick; the console's keyboard handler 0x82576CD0 posts the
    // changes of each connected keyboard's 255 keys in key order with the keyboard's own index (0…3) as the device and
    // maps only Escape, End, Home and the arrows (`controllermap.cfg`: 27 → START, 35 → A, 36 → B, the arrows → the
    // D-pad).
    fn read_keyboard(&mut self, cx: ReadContext, out: &mut InputProvider) {
        let d = usize::from(KEYBOARD_DEVICE);
        let cur = self.polled[d];
        post_changes(&cur, &self.last[d], KEYBOARD_DEVICE, cx.search, out);
        self.last[d] = cur;
    }
}

// PORT(choice): the right stick's click (the PC keyboard's F) posts `RAS` while a screen with a search is up (the
// server browser, a package's list in the Mods screens) or the HUD layout screen (its fine or coarse step), the one
// input those port screens need beyond the game's controller map; `controllermap.cfg` names no stick click (2022,
// 2023), so the console posts none.
fn post_changes(cur: &PadValues, last: &PadValues, device: u8, search: bool, out: &mut InputProvider) {
    for s in 0..BUTTONS {
        let (c, l) = (cur.buttons[s], last.buttons[s]);
        let down = c >= 0.5 && l < 0.5;
        let up = c <= 0.5 && l > 0.5;
        let button = match (SLOTS[s], s) {
            (Some(b), _) => Some(b),
            (None, RIGHT_STICK_CLICK) if search => Some(Button::Ras),
            _ => None,
        };
        if let Some(button) = button.filter(|_| down || up) {
            out.push_from(Input::Button { button, down }, device);
        }
    }
}

fn stick_dpad(cur: &mut PadValues, last: &PadValues, device: u8, out: &mut InputProvider) {
    const T: f64 = 0.4;
    let past = |v: f32| f64::from(v) < -T || f64::from(v) > T;
    let (last_x, last_y) = (f64::from(last.sticks[0]), f64::from(last.sticks[1]));
    let (cur_x, cur_y) = (f64::from(cur.sticks[0]), f64::from(cur.sticks[1]));
    let (mut down, mut up, mut left, mut right) = (cur_y < -T, cur_y > T, cur_x < -T, cur_x > T);
    let mut vertical = down || up;
    if past(last.sticks[1]) && vertical {
        cur.sticks[0] = 0.0;
        (left, right) = (false, false);
    }
    if past(last.sticks[0]) && (down || up) {
        cur.sticks[1] = 0.0;
        (down, up, vertical) = (false, false, false);
    }
    if vertical {
        cur.sticks[0] = 0.0;
        (left, right) = (false, false);
    }
    for (was, now, button) in [
        (last_y < -T, down, Button::DpadDown),
        (last_y > T, up, Button::DpadUp),
        (last_x < -T, left, Button::DpadLeft),
        (last_x > T, right, Button::DpadRight),
    ] {
        if was != now {
            out.push_from(Input::Button { button, down: now }, device);
        }
    }
}

#[cfg(test)]
mod tests;
