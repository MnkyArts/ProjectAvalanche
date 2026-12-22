mod lists;

use crate::avm1::Ctx;
use crate::avm1::pointer::PointerEvent;
use crate::display::InstanceId;
use crate::display::hit::Hit;

use super::GameUi;
use super::input::{Button, Input, KEYBOARD_DEVICE};
use lists::{Direct, Reach};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

impl MouseButton {
    fn index(self) -> usize {
        match self {
            MouseButton::Left => 0,
            MouseButton::Right => 1,
            MouseButton::Middle => 2,
        }
    }
}

const MAX_WHEEL_STEPS: i32 = 8;

/// PORT(choice): after a wheel notch the entry under the mouse takes no hover till the mouse has moved this far from
/// where it was (a hand on the wheel nudges the mouse; the list scrolled under it put another entry there, and the
/// hover pulled the highlight back against the wheel).
const WHEEL_HOVER_SLACK: f32 = 12.0;
const MAX_FOCUS_STEPS: u32 = 64;

#[derive(Clone, Debug, Default)]
struct Latch {
    position: Option<(f32, f32)>,
    down: [bool; 3],
    went_down: [bool; 3],
    wheel: i32,
    /// Alt held (the Custom Event Menus mod): in a list, the highlight kept where the mouse left it.
    hold: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub menu: InstanceId,
    pub item: i32,
}

// PORT(choice): a hover on an entry of a menu selects it straight away (`lists::select_direct`, the equipment
// screen's options `lists::select_equipment`, a view's own rows `lists::select_row`: none of those between highlighted
// on the way); on any other list the pad
// drives it presses the pad's D-pad (one step a read, toward the
// entry's slot, the other axis when a step moved nothing within 8 reads, at most 64 steps) until the list's selection
// is that entry, and a click is the pad's A on it once selected; an entry a carousel shows outside the band its
// selection stays in (`components.RiderMenu`'s `mUnselectableLeft` / `mUnselectableRight` cells, a `GridMenu`'s
// unselectable grids) takes no hover — a step toward it turns the carousel and puts another item under a pointer that
// did not move — and a click on it only selects it; a click on a toggle's arrow in an entry (a settings row's
// `components.ToggleImpl`: `mcArrowLeft`, `mcArrowRight`) is the pad's D-pad left or right on it once selected, the
// press the row takes for the toggle's `Previous` / `Next`; the wheel's notches are capped at 8 a read; the console
// has no pointer: the disc's lists answer only the pad's input, and its Scaleform root drops pointer events (mouse
// cursor count 0, `crate::avm1::pointer`), so the arrows' own `onPress` never ran there.
#[derive(Clone, Copy, Debug)]
struct Focus {
    entry: Entry,
    step: Step<i32>,
    /// Reads waited for the screen to finish changing over, before the entry can be selected.
    waited: u32,
}

impl Focus {
    fn on(entry: Entry) -> Self {
        Self { entry, step: Step::default(), waited: 0 }
    }
}

/// How long (in reads) after the equipment screen's options come up the one under the mouse at rest is looked for.
const OPTIONS_OWED_READS: u32 = 150;

/// The longest (in reads) a hover waits for the screen under it to finish changing over.
const MAX_FOCUS_WAIT: u32 = 300;

#[derive(Clone, Copy, Debug)]
struct SlotFocus {
    entry: Entry,
    slot: i32,
    step: Step<i32>,
    click: bool,
    /// Reads still to wait with the option selected before the first step (the option's own slot settles first).
    settle: u32,
    /// Hovered from another option (the highlight is on its way from the option's own first slot).
    switching: bool,
    /// The option's slots (the highlight goes round them: the shorter way's taken).
    count: usize,
}

/// Reads waited, the option selected, before stepping to a slot.
const SLOT_SETTLE: u32 = 1;

/// The menus' sound as the highlight moves (`gameData.AudioActions.menu_highlight`).
const HIGHLIGHT_SOUND: i32 = 0;
/// The equipment options' as it moves from slot to slot (`eg_gear_highlight`).
const SLOT_SOUND: i32 = 43;

/// At most this many left / right steps to a slot.
const MAX_SLOT_STEPS: u32 = 8;

#[derive(Clone, Copy, Debug, Default)]
struct Step<T> {
    at: Option<T>,
    since: u32,
    steps: u32,
    tried: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Step,
    Wait,
    Stalled,
}

// (a port mod: a read, not 8: the selection follows the pointer at once (a step a frame), the menus answering a step
// within the frame after it; 8 as before without the Enhanced Menus mod)
fn step_wait() -> u32 {
    if ssx_core::rider_showcase::enabled() { 1 } else { 8 }
}
const START_RUN_WAIT: u32 = 6;

impl<T: PartialEq + Copy> Step<T> {
    fn next(&mut self, now: T, max_steps: u32, ways: usize) -> Next {
        self.next_waiting(now, max_steps, ways, step_wait())
    }

    fn next_waiting(&mut self, now: T, max_steps: u32, ways: usize, wait: u32) -> Next {
        if let Some(at) = self.at {
            if at == now {
                self.since += 1;
                if self.since <= wait {
                    return Next::Wait;
                }
                if self.tried + 1 >= ways {
                    return Next::Stalled;
                }
                self.tried += 1;
            } else {
                self.tried = 0;
            }
            self.at = None;
        }
        if self.steps >= max_steps { Next::Stalled } else { Next::Step }
    }

    fn made(&mut self, at: T) {
        self.at = Some(at);
        self.since = 0;
        self.steps += 1;
    }
}

#[derive(Default)]
pub struct PointerRouter {
    latch: Latch,
    read_position: Option<(f32, f32)>,
    read_down: [bool; 3],
    release: Vec<Button>,
    focus: Option<Focus>,
    click: Option<(Entry, Button)>,
    /// The equipment screen's Gear and Mods options (a port addition): the slot of the option under the pointer the
    /// selection is moving to (left / right within the option), and whether a click waits for it (A once there).
    slot: Option<SlotFocus>,
    globe: Option<GlobeFocus>,
    globe_click: Option<u32>,
    /// The ranges' globe pulled with the left button (a port addition): where the pointer last was, and how far it
    /// has gone since the button went down (a left click that never moved is a click).
    globe_drag: Option<((f32, f32), f32)>,
    /// The mouse is what's being used (its cursor shown), not the keys or a pad.
    in_use: bool,
    /// The equipment screen's options were up at the last read, and, as they come up, the reads left in which the one
    /// under the mouse at rest is highlighted as if it had moved onto it.
    options_up: bool,
    options_owed: u32,
    /// Alt held in a list at the last read (the highlight kept).
    held: bool,
    /// A Gear or Mods option's slot the highlight wouldn't go to (an empty slot, as Griff's are, the menu keeping it
    /// on the option's first): not tried again while the pointer stays on it (each try a press that flickered the
    /// options' highlight).
    refused: Option<(Entry, i32)>,
    #[cfg(feature = "net")]
    tab: Option<(super::fe::ava::browser::Tab, Step<super::fe::ava::browser::Tab>)>,
    mods_tab: Option<(usize, Step<usize>)>,
    mods_drag: Option<((f32, f32), super::fe::ava::mods::overlay::InputRow)>,
    /// Wheel notches still to give as D-pad steps (a step a read, so a quick turn moves the list evenly).
    wheel_queue: i32,
    /// Where the mouse was at the last wheel notch: hover set aside till it moves away (`WHEEL_HOVER_SLACK`).
    wheel_anchor: Option<(f32, f32)>,
    pub log: Vec<String>,
}

const MAX_LOG_LINES: usize = 256;
const MAX_LOG_CHARS: usize = 400;

impl PointerRouter {
    fn note(&mut self, line: String) {
        if self.log.len() >= MAX_LOG_LINES {
            self.log.remove(0);
        }
        self.log.push(ssx_core::text::shown_max(&line, MAX_LOG_CHARS).to_string());
    }
}

#[derive(Clone, Copy, Debug)]
struct GlobeFocus {
    key: u32,
    step: Step<u32>,
}

// PORT(choice): the pointer steers the ranges' globe with a light push of the stick (0.26 on its larger axis) toward
// the hovered node's billboard, so the pick follows its direction while the globe turns little; the console has no
// pointer.
const STICK_PUSH: f32 = 0.26;

const MAX_GLOBE_STEPS: u32 = 32;

/// A peak's drops: the nearest within this many stage pixels of the pointer is the one under it.
const DROP_REACH: f32 = 90.0;

/// The ranges' globe: the pointer moved this far (stage pixels) with the left button down is a drag, not a click.
const DRAG_START: f32 = 4.0;

#[derive(Default)]
struct Under {
    prompts_shown: bool,
    globe: Option<(u32, usize)>,
    entry: Option<(Entry, usize)>,
    preview: bool,
    arrow: Option<Button>,
    prompt: Option<(Button, usize)>,
}

impl GameUi {
    pub fn pointer_move(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.pointer.latch.position = Some((x, y));
        }
    }

    /// Alt held, or not (the Custom Event Menus mod: in a suit window's or the shop's list, the mouse moved over other
    /// items doesn't move the highlight off the one it's on, so the 3D model can be reached and turned).
    pub fn pointer_hold(&mut self, held: bool) {
        self.pointer.latch.hold = held;
    }

    /// Whether the mouse is what's being used (its cursor shown).
    pub fn pointer_in_use(&mut self, on: bool) {
        self.pointer.in_use = on;
    }

    pub fn pointer_button(&mut self, b: MouseButton, down: bool) {
        let i = b.index();
        self.pointer.latch.down[i] = down;
        self.pointer.latch.went_down[i] |= down;
    }

    pub fn pointer_position(&self) -> Option<(f32, f32)> {
        self.pointer.latch.position
    }

    pub fn pointer_wheel(&mut self, notches: i32) {
        let w = &mut self.pointer.latch.wheel;
        *w = w.saturating_add(notches).clamp(-MAX_WHEEL_STEPS, MAX_WHEEL_STEPS);
    }

    pub(super) fn pointer_lost(&mut self) {
        self.pointer.latch.went_down = [false; 3];
        self.pointer.latch.wheel = 0;
        self.pointer.wheel_queue = 0;
    }

    pub(super) fn pointer_read(&mut self, cx: &mut Ctx) {
        // (without the Enhanced Menus mod: the mouse as before it, `pointer_read_plain`)
        if !ssx_core::rider_showcase::enabled() {
            self.pointer_read_plain(cx);
            return;
        }
        self.test_peak_markers(cx);
        for b in std::mem::take(&mut self.pointer.release) {
            self.input.push_from(Input::Button { button: b, down: false }, KEYBOARD_DEVICE);
        }
        let latch = self.pointer.latch.clone();
        self.pointer.latch.went_down = [false; 3];
        self.pointer.latch.wheel = 0;
        let pressed = |i: usize| latch.went_down[i] || (latch.down[i] && !self.pointer.read_down[i]);
        let released = |i: usize| !latch.down[i] && (self.pointer.read_down[i] || latch.went_down[i]);
        let (mut left_down, left_up, right_down, middle_down) = (pressed(0), released(0), pressed(1), pressed(2));
        self.pointer.read_down = latch.down;
        // (a port mod (the test peak): the wheel's click on its drops turns its events between Trick It and Race It,
        // as Y does)
        // (the 3D Rider Select mod: the wheel's click on a suit, board or piece of gear marks it favourite, as Y does)
        if middle_down
            && let Some(fe) = self.fe.as_mut()
            && crate::game::fe::equipment::take_suit_press(fe, Button::DigitalThree)
        {
            self.pointer.note("pointer: the wheel's click on the gear: Y (favourite)".into());
        }
        if middle_down && self.fe.as_ref().is_some_and(crate::game::fe::globe::test_peak_drop_screen) {
            self.pointer.note("pointer: the wheel's click on the test peak: Y (switch event)".into());
            self.fe_call(|fe, _| {
                crate::game::fe::globe::take_test_peak_press(fe, Button::DigitalThree);
            });
        }
        let Some(pos) = latch.position else { return };
        let moved = self.pointer.read_position != Some(pos);
        // (the equipment screen's options come up under the mouse at rest (a rider just clicked): the one under it is
        // highlighted, not Start Run till the mouse next moves)
        let options = self.fe.as_ref().is_some_and(super::fe::equipment::showcase::gear_view);
        if options && !std::mem::replace(&mut self.pointer.options_up, options) {
            self.pointer.options_owed = OPTIONS_OWED_READS;
        }
        self.pointer.options_up = options;
        if !options || !self.pointer.in_use {
            self.pointer.options_owed = 0;
        }
        self.pointer.options_owed = self.pointer.options_owed.saturating_sub(1);
        let moved = moved || self.pointer.options_owed > 0;
        self.pointer.read_position = Some(pos);
        let mut wheel = latch.wheel;
        if let Some(fe) = self.fe.as_mut().filter(|f| f.ava.hud.open) {
            use super::fe::ava::hud_layout::input::{Pointer, pointer};
            let read = Pointer {
                at: [pos.0, pos.1],
                moved,
                left: [left_down, latch.down[0]],
                middle: [middle_down, latch.down[2]],
                wheel,
            };
            wheel = 0;
            if !pointer(fe, read) {
                if moved {
                    cx.vm.pointer_event(PointerEvent::Move { x: pos.0, y: pos.1 });
                }
                if left_up {
                    cx.vm.pointer_event(PointerEvent::Button { down: false });
                }
                if right_down {
                    self.pointer_press(Button::DigitalTwo, "the right button: B");
                }
                return;
            }
        }
        self.mods_drag(pos, left_down, latch.down[0]);
        // (the Custom Event Menus mod: Alt held in a list: the mouse's moves not taken (the highlight stays on the item
        // it was on); let go, the item under the mouse taken at once)
        let held = latch.hold && self.fe.as_ref().is_some_and(crate::game::fe::equipment::view_more_open);
        let let_go = std::mem::replace(&mut self.pointer.held, held) && !held;
        if held && moved {
            self.pointer.focus = None;
            self.pointer.click = None;
        }
        let moved = (moved && !held) || let_go;
        if latch.wheel != 0 {
            self.pointer.wheel_anchor = Some(pos);
        }
        let moved = match self.pointer.wheel_anchor {
            Some(a) if moved && !let_go => {
                let away = (pos.0 - a.0).hypot(pos.1 - a.1) > WHEEL_HOVER_SLACK;
                if away {
                    self.pointer.wheel_anchor = None;
                }
                away
            }
            _ => moved,
        };
        // (a port addition: on the ranges' globe the left button held pulls the globe round; a left click that didn't
        // move it is a click, given as the button comes up)
        let range_globe = self.fe.as_ref().is_some_and(super::fe::globe::range_screen);
        if range_globe {
            if left_down {
                self.pointer.globe_drag = Some((pos, 0.0));
            }
            left_down = false;
            if let Some((from, gone)) = self.pointer.globe_drag {
                let (dx, dy) = (pos.0 - from.0, pos.1 - from.1);
                if gone + dx.abs() + dy.abs() >= DRAG_START && (dx != 0.0 || dy != 0.0) {
                    self.fe_call(|fe, _| super::fe::globe::pointer_drag(fe, dx, dy));
                }
                let gone = gone + (dx * dx + dy * dy).sqrt();
                self.pointer.globe_drag = Some((pos, gone));
                if left_up || !latch.down[0] {
                    self.pointer.globe_drag = None;
                    left_down = gone < DRAG_START;
                }
            }
        } else {
            self.pointer.globe_drag = None;
        }
        let dragging = self.pointer.globe_drag.is_some();
        // TODO(guess): a move only when the position changed (the game's handler 0x825757F0 posts one every read; whether GFx's mouse state 0x82667938 reports an unchanged point to the movies was not read); settle: 0x82667938 and the AS2 root's mouse processing.
        // (a port mod (the 3D Rider Select mod): on the gear steps, a part drawn moved is found where it's drawn)
        let raw = (pos.0 * 20.0, pos.1 * 20.0);
        let stage = crate::draw::render::pointer_place(raw);
        // (the Custom Event Menus mod: a suit's or board's perks dropped down over it in the shop: they take the mouse
        // (the list under them not): a row under it highlighted, a click on it buys with that perk, a click off them
        // (or the right button) shuts them, the wheel moves their highlight)
        if self.fe.as_ref().is_some_and(crate::game::fe::equipment::perk_menu_open) {
            // (the glow's colour wheel: the left button down on it (and held, dragged round it) takes the colour under
            // the mouse)
            // (its brightness slider under it: pressed on, the glow's brightness follows the mouse across till let go)
            static SLIDER_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            // (a button in its guide clicked: that button; the wheel's click: Y)
            let guide = if middle_down {
                Some(Button::DigitalThree)
            } else if left_down {
                use crate::draw::render::HintIcon as H;
                crate::draw::render::perk_menu_hint_at(raw).and_then(|h| match h {
                    H::A => Some(Button::DigitalOne),
                    H::B => Some(Button::DigitalTwo),
                    H::X => Some(Button::DigitalFour),
                    H::Y => Some(Button::DigitalThree),
                    H::Lb => Some(Button::LeftBumper),
                    H::Rb => Some(Button::RightBumper),
                    _ => None,
                })
            } else {
                None
            };
            if let Some(b) = guide {
                self.pointer.note(format!("pointer: the shop's drop-down's guide: {b:?}"));
                self.fe_call(|fe, _| {
                    crate::game::fe::equipment::take_shop_window_press(fe, b);
                });
                return;
            }
            // (a window up beside a custom suit's rows, the keys on those: pressed on, they're in it)
            if left_down
                && !self.fe.as_ref().is_some_and(crate::game::fe::equipment::perk_menu_window)
                && crate::draw::render::perk_menu_over(raw, true)
            {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_window_enter(fe));
            }
            let wheel = self.fe.as_ref().is_some_and(crate::game::fe::equipment::perk_menu_wheel);
            // (the rows beside the window: one clicked (or one of its swatches), on to that)
            if left_down
                && self.fe.as_ref().is_some_and(crate::game::fe::equipment::perk_menu_window)
                && let Some(r) = crate::draw::render::perk_menu_row_at(raw, true)
            {
                let part = crate::draw::render::perk_menu_swatch_at(raw, true).map(|s| s.1);
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_beside(fe, Some((r, part))));
                left_down = false;
            }
            if !wheel || (!left_down && !latch.down[0]) {
                SLIDER_HELD.store(false, std::sync::atomic::Ordering::Relaxed);
            } else if left_down && crate::draw::render::colour_slider_at(raw, false).is_some() {
                SLIDER_HELD.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // (a piece's colour's finish's sliders (gloss, metal): pressed on one, it follows the mouse across till let go)
            static FINISH_HELD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
            if !wheel || (!left_down && !latch.down[0]) {
                FINISH_HELD.store(0, std::sync::atomic::Ordering::Relaxed);
            } else if left_down && let Some((which, _)) = crate::draw::render::finish_slider_at(raw, None) {
                FINISH_HELD.store(which, std::sync::atomic::Ordering::Relaxed);
            }
            let finish_held = FINISH_HELD.load(std::sync::atomic::Ordering::Relaxed);
            if finish_held != 0 {
                if let Some((which, at)) = crate::draw::render::finish_slider_at(raw, Some(finish_held)) {
                    self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_finish(fe, which, at));
                }
                left_down = false;
            } else if SLIDER_HELD.load(std::sync::atomic::Ordering::Relaxed) {
                if let Some(at) = crate::draw::render::colour_slider_at(raw, true) {
                    self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_brightness(fe, at));
                }
                left_down = false;
            } else if wheel
                && (left_down || latch.down[0])
                && let Some((hue, sat)) = crate::draw::render::colour_wheel_at(raw)
            {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_colour(fe, hue, sat));
                if left_down {
                    left_down = false;
                }
            }
            // (the recent colours under the wheel: one under the mouse highlighted (shown on the 3-D rider), clicked
            // taken)
            if wheel && let Some(i) = crate::draw::render::colour_recent_at(raw) {
                if left_down {
                    self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_recent(fe, i, true));
                    left_down = false;
                } else if moved {
                    self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_recent(fe, i, false));
                }
            }
            // (a custom suit's piece's swatches (each part of its design's colour): one pointed at highlighted, clicked
            // its colour's wheel opened)
            if let Some((r, k)) = crate::draw::render::perk_menu_swatch_at(raw, false) {
                if left_down {
                    self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_swatch(fe, r, k, true));
                    left_down = false;
                } else if moved {
                    self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_swatch(fe, r, k, false));
                }
            }
            let row = crate::draw::render::perk_menu_row_at(raw, false);
            // (a colour wheel's drop-down's wheel or sliders under the mouse: highlighted)
            let control = if !wheel {
                None
            } else if crate::draw::render::colour_wheel_at(raw).is_some() {
                Some(0)
            } else if crate::draw::render::colour_slider_at(raw, false).is_some() {
                Some(1)
            } else {
                crate::draw::render::finish_slider_at(raw, None).map(|(which, _)| which)
            };
            if moved
                && !latch.down[0]
                && let Some(c) = control
            {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_hover_control(fe, c));
            }
            // (a colour wheel's drop-down: the mouse off its rows, recent colours, wheel and sliders, nothing there
            // highlighted)
            if moved
                && wheel
                && !latch.down[0]
                && row.is_none()
                && control.is_none()
                && crate::draw::render::colour_recent_at(raw).is_none()
            {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_unhover(fe));
            }
            if moved && let Some(r) = row {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_hover(fe, r));
            }
            // (a click off it doesn't shut it: B (or a right-click) goes back out of it)
            if left_down && let Some(r) = row {
                self.pointer.note(format!("pointer: a click on the shop's perk {r}"));
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_choose(fe, r));
            }
            if left_up {
                cx.vm.pointer_event(PointerEvent::Button { down: false });
            }
            if right_down {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_back(fe));
            }
            let w = latch.wheel;
            if w != 0 {
                self.fe_call(|fe, _| crate::game::fe::equipment::perk_menu_step(fe, w < 0));
            }
            self.pointer.focus = None;
            self.pointer.click = None;
            self.pointer.slot = None;
            return;
        }
        // (the Custom Event Menus mod: a list all shown's scroll bar: the left button pressed on it takes its thumb, the
        // list scrolled as it's dragged, till let go; meanwhile the mouse does nothing else)
        if self.fe.as_ref().is_some_and(crate::game::fe::equipment::view_more_open) {
            if left_down && crate::draw::render::list_bar_grab(raw) {
                self.pointer.note("pointer: the list's scroll bar taken".into());
            } else if crate::draw::render::list_bar_held() && moved {
                crate::draw::render::list_bar_drag(raw);
            }
            if crate::draw::render::list_bar_held() {
                if left_up || !latch.down[0] {
                    crate::draw::render::list_bar_release();
                }
                self.pointer.focus = None;
                self.pointer.click = None;
                return;
            }
        } else {
            crate::draw::render::list_bar_release();
        }
        if moved {
            cx.vm.pointer_event(PointerEvent::Move { x: stage.0 / 20.0, y: stage.1 / 20.0 });
        }
        // (the Custom Event Menus mod: the shop's window's kinds' buttons (left of its list): highlighted under the
        // mouse, a click that kind's list; off them, the list's highlight back)
        if let Some(kind) = crate::draw::render::shop_window_button_at(raw) {
            if moved {
                self.fe_call(|fe, _| super::fe::equipment::shop_button_hover(fe, kind as i64));
            }
            if left_down {
                self.pointer.note(format!("pointer: a click on the shop's button {kind}"));
                self.fe_call(|fe, _| super::fe::equipment::shop_button_choose(fe, kind as i64));
            }
            if left_up {
                cx.vm.pointer_event(PointerEvent::Button { down: false });
            }
            if right_down {
                self.pointer_press(Button::DigitalTwo, "the right button: B");
            }
            return;
        }
        // (the black round them, left of the list: nothing highlighted for it (not the list's nearest item), what is
        // kept)
        if crate::draw::render::shop_window_blank_at(raw) {
            self.pointer.focus = None;
            self.pointer.click = None;
            if left_up {
                cx.vm.pointer_event(PointerEvent::Button { down: false });
            }
            if right_down {
                self.pointer_press(Button::DigitalTwo, "the right button: B");
            }
            return;
        }
        if moved && self.fe.as_ref().is_some_and(|fe| fe.equipment.shop.as_ref().is_some_and(|s| s.on_buttons)) {
            self.fe_call(|fe, _| super::fe::equipment::shop_buttons_left(fe));
        }
        // (the Custom Event Menus mod: the shop button left of the Suit and the Board: highlighted under the mouse, a
        // click the shop; not the menus')
        let focused = self.fe.as_ref().is_some_and(|fe| fe.equipment.shop_focus);
        if crate::draw::render::shop_button_at(raw, focused) {
            self.pointer.options_owed = 0;
            if moved && !focused {
                self.fe_call(|fe, _| super::fe::equipment::set_shop_focus(fe, true));
            }
            // (the options the mouse was last on let go of: their highlight isn't stepped back onto one of them (off the
            // shop button) while the mouse is on it)
            self.pointer.focus = None;
            self.pointer.click = None;
            self.pointer.slot = None;
            if left_down {
                // (not while the menus are still changing over from the rider list: the keys and the pad can't choose
                // then either)
                if self.fe.as_ref().is_some_and(super::fe::equipment::mouse_may_choose) {
                    self.pointer.note("pointer: a click on the shop button".into());
                    self.fe_call(|fe, _| super::fe::equipment::open_shop(fe));
                } else {
                    self.pointer
                        .note("pointer: a click on the shop button, the menus not taking choices yet: none".into());
                }
            }
            if left_up {
                cx.vm.pointer_event(PointerEvent::Button { down: false });
            }
            // (the right button: B, back out of the equipment screen, as anywhere else)
            if right_down {
                self.pointer_press(Button::DigitalTwo, "the right button: B");
            }
            return;
        }
        let need = moved
            || left_down
            || right_down
            || wheel != 0
            || self.pointer.wheel_queue != 0
            || self.pointer.focus.is_some()
            || self.pointer.slot.is_some()
            || self.pointer.globe.is_some()
            || self.pointer_tab_pending();
        if !need {
            if left_up {
                cx.vm.pointer_event(PointerEvent::Button { down: false });
            }
            return;
        }
        let subscribers = self.input.subscribers.clone();
        let order = lists::paint_order(cx);
        let reach = lists::reach(cx, &subscribers, &order);
        // (the entries whose drawn places the drawing notes, for the next read)
        crate::draw::render::pointer_watch(reach.lists.iter().flat_map(|l| l.cells.iter().map(|c| c.clip)));
        // (the Custom Event Menus mod: the suit and shop windows' bottom prompts too: where they're drawn)
        let gear_prompts = crate::draw::render::gear_prompt_clips();
        crate::draw::render::pointer_watch_more(gear_prompts.iter().map(|p| p.0));
        let globe = self.globe_level().map(|level| (level, self.globe_nodes()));
        let mut under = under(cx, &order, &reach, raw);
        if let Some((level, nodes)) = &globe {
            under.globe = globe_under(cx, &order, nodes, stage);
            // (a port addition: a peak's drops sit close together: the drop nearest the pointer, near enough, is
            // under it)
            if *level == 3 && under.globe.is_none() && under.entry.is_none() {
                under.globe = globe_near(cx, &order, nodes, pos, DROP_REACH);
            }
        }
        if self.pointer.options_owed > 0
            && let Some((e, _)) = under.entry
        {
            // (a rider's card, still there as the options come up, isn't one of them: none under the mouse yet)
            if cx.player.get(e.menu).is_some_and(|i| i.name == "mcRiderMenu") {
                under.entry = None;
            } else {
                self.pointer.options_owed = 0;
            }
        }
        // (off the shop button onto an option: the option's highlight back)
        if moved && under.entry.is_some() && self.fe.as_ref().is_some_and(|fe| fe.equipment.shop_focus) {
            self.fe_call(|fe, _| super::fe::equipment::set_shop_focus(fe, false));
        }
        if moved
            && let Some((e, _)) = under.entry
            && !under.preview
        {
            let same = self.pointer.focus.is_some_and(|f| f.entry == e);
            if !same {
                self.pointer.focus = Some(Focus::on(e));
                self.pointer.click = None;
            }
        } else if moved && self.pointer.focus.is_some_and(|f| f.waited > 0) {
            // (off an entry still waiting to be selected: not selected any more)
            self.pointer.focus = None;
            self.pointer.click = None;
        }
        // (a port addition: on the equipment screen's Gear and Mods options, the slot under the pointer is the one
        // highlighted)
        if moved {
            // (the gear steps only: not the rider step's cards, over the options)
            let on_equipment = self.fe.as_ref().is_some_and(super::fe::equipment::showcase::gear_view);
            let hovered = under.entry.filter(|_| !under.preview && on_equipment).and_then(|(e, _)| {
                let found = equipment_slot_under(cx, &reach, e, raw);
                // (what was found, in the log, as it changes)
                static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
                let line = match &found {
                    Ok((slot, n, why)) => format!("pointer: option {} slot {slot} of {n} {why}", e.item),
                    Err(why) => format!("pointer: no slots of option {}: {why}", e.item),
                };
                // (once each time the slot (or the reason) changes)
                let key = line.split(" (x ").next().unwrap_or(&line).to_string();
                if !line.ends_with("not an equipment option")
                    && let Ok(mut l) = LAST.lock()
                    && *l != key
                {
                    *l = key;
                    self.pointer.note(line);
                }
                found.ok().map(|(slot, n, _)| (e, slot, n))
            });
            // (off the slot refused: it may be tried again later)
            if self.pointer.refused.is_some_and(|r| hovered.is_none_or(|(e, slot, _)| r != (e, slot))) {
                self.pointer.refused = None;
            }
            match hovered {
                Some((e, slot, _)) if self.pointer.refused == Some((e, slot)) => self.pointer.slot = None,
                Some((e, slot, count)) => {
                    if self.pointer.slot.is_none_or(|f| f.entry != e || f.slot != slot) {
                        let selected = reach.lists.iter().find(|l| l.clip == e.menu).map(|l| l.selected);
                        // (still switching from another option: carried on)
                        let switching =
                            selected != Some(e.item) || self.pointer.slot.is_some_and(|f| f.entry == e && f.switching);
                        self.pointer.slot = Some(SlotFocus {
                            entry: e,
                            slot,
                            step: Step::default(),
                            click: false,
                            settle: if switching { SLOT_SETTLE } else { 0 },
                            switching,
                            count,
                        });
                    }
                }
                None => self.pointer.slot = None,
            }
        }
        if moved && !dragging {
            match under.globe {
                Some((k, _)) if self.pointer.globe.is_none_or(|g| g.key != k) => {
                    self.pointer.globe = Some(GlobeFocus { key: k, step: Step::default() });
                    self.pointer.globe_click = None;
                }
                None if self.pointer.globe.is_some() && self.pointer.globe_click.is_none() => self.globe_release(),
                _ => {}
            }
        }
        // (the Custom Event Menus mod: a click on one of the suit or shop window's bottom prompts ("(A) Equip",
        // "(X) Sell", "(Y) Favorite", "(A) Purchase", "(X) Legendary", ...) where it's drawn is its button)
        let gear_prompt = gear_prompts.iter().find_map(|&(id, b)| {
            let (r, p) = crate::draw::render::pointer_drawn(id, raw)?;
            let inside = (r.x0..=r.x1).contains(&p.0) && (r.y0..=r.y1).contains(&p.1) && lists::drawn(cx, id);
            inside.then_some(match b {
                0 => Button::DigitalOne,
                1 => Button::DigitalFour,
                2 => Button::DigitalThree,
                _ => Button::RightBumper,
            })
        });
        if left_down && !dragging {
            cx.vm.pointer_event(PointerEvent::Button { down: true });
            match gear_prompt {
                Some(b) => self.pointer_press(b, "a click on the gear window's bottom prompt"),
                None => self.click_at(cx, stage, &under, &reach, &order),
            }
        }
        if left_up {
            cx.vm.pointer_event(PointerEvent::Button { down: false });
        }
        // PORT(choice): the right button is the pad's B and the wheel the D-pad (up away from the player) on the screen
        // under it (the game reads no wheel: its mouse handler 0x825757F0 posts buttons 0…3 only, and the movies'
        // button events take the primary one); the console has no mouse.
        if right_down {
            self.pointer_press(Button::DigitalTwo, "the right button: B");
        }
        let w = wheel;
        // (the Custom Event Menus mod: in a suit window's (or the shop's) list all shown, the wheel scrolls the list a row
        // a notch, the highlighted item left where it is (not moving the highlight to the edge first))
        let mut list = false;
        if w != 0 {
            self.fe_call(|fe, _| list = crate::game::fe::equipment::view_more_open(fe));
        }
        if list {
            crate::draw::render::gear_view_scroll(-w);
        }
        if list {
            self.pointer.wheel_queue = 0;
        } else if w != 0 {
            // (the wheel takes the highlight: a hover on its way is dropped; turned back, the steps not yet given are)
            self.pointer.focus = None;
            self.pointer.click = None;
            self.pointer.slot = None;
            let q = self.pointer.wheel_queue;
            let q = if q.signum() == -w.signum() { w } else { q.saturating_add(w) };
            self.pointer.wheel_queue = q.clamp(-MAX_WHEEL_STEPS, MAX_WHEEL_STEPS);
        }
        let q = self.pointer.wheel_queue;
        if q != 0 && lists::wheel_at_end(&reach, q > 0) {
            self.pointer.wheel_queue = 0;
        } else if q != 0 {
            self.pointer.wheel_queue -= q.signum();
            let b = if q > 0 { Button::DpadUp } else { Button::DpadDown };
            self.pointer_press(b, "the wheel");
        }
        self.focus_step(cx, &reach);
        self.slot_step(cx, &reach);
        // (the highlight not drawn while it's on its way to a slot other than the first: the option's own first, then
        // the slot, would show)
        let stepping = self.pointer.slot.is_some_and(|f| f.switching && f.slot > 0);
        crate::draw::render::set_slot_stepping(stepping);
        #[cfg(feature = "net")]
        self.tab_step();
        self.mods_tab_step();
        if let Some((level, nodes)) = globe {
            self.globe_step(level, &nodes);
        } else if self.pointer.globe.is_some() {
            self.globe_release();
        }
    }

    /// The pointer's read without the Enhanced Menus mod: as before it (each hover a D-pad step every 8 reads, a
    /// wheel notch a step, entries hit where the menus lay them out, the globe stepped to); only the test peak's
    /// (its own switch, `dev_peak`) kept.
    fn pointer_read_plain(&mut self, cx: &mut Ctx) {
        self.test_peak_markers(cx);
        for b in std::mem::take(&mut self.pointer.release) {
            self.input.push_from(Input::Button { button: b, down: false }, KEYBOARD_DEVICE);
        }
        let latch = self.pointer.latch.clone();
        self.pointer.latch.went_down = [false; 3];
        self.pointer.latch.wheel = 0;
        let pressed = |i: usize| latch.went_down[i] || (latch.down[i] && !self.pointer.read_down[i]);
        let released = |i: usize| !latch.down[i] && (self.pointer.read_down[i] || latch.went_down[i]);
        let (left_down, left_up, right_down, middle_down) = (pressed(0), released(0), pressed(1), pressed(2));
        self.pointer.read_down = latch.down;
        if middle_down && self.fe.as_ref().is_some_and(crate::game::fe::globe::test_peak_drop_screen) {
            self.pointer.note("pointer: the wheel's click on the test peak: Y (switch event)".into());
            self.fe_call(|fe, _| {
                crate::game::fe::globe::take_test_peak_press(fe, Button::DigitalThree);
            });
        }
        let Some(pos) = latch.position else { return };
        let moved = self.pointer.read_position != Some(pos);
        self.pointer.read_position = Some(pos);
        let mut wheel = latch.wheel;
        if let Some(fe) = self.fe.as_mut().filter(|f| f.ava.hud.open) {
            use super::fe::ava::hud_layout::input::{Pointer, pointer};
            let read = Pointer {
                at: [pos.0, pos.1],
                moved,
                left: [left_down, latch.down[0]],
                middle: [middle_down, latch.down[2]],
                wheel,
            };
            wheel = 0;
            if !pointer(fe, read) {
                if moved {
                    cx.vm.pointer_event(PointerEvent::Move { x: pos.0, y: pos.1 });
                }
                if left_up {
                    cx.vm.pointer_event(PointerEvent::Button { down: false });
                }
                if right_down {
                    self.pointer_press(Button::DigitalTwo, "the right button: B");
                }
                return;
            }
        }
        self.mods_drag(pos, left_down, latch.down[0]);
        // TODO(guess): a move only when the position changed (the game's handler 0x825757F0 posts one every read; whether GFx's mouse state 0x82667938 reports an unchanged point to the movies was not read); settle: 0x82667938 and the AS2 root's mouse processing.
        if moved {
            cx.vm.pointer_event(PointerEvent::Move { x: pos.0, y: pos.1 });
        }
        let stage = (pos.0 * 20.0, pos.1 * 20.0);
        let need = moved
            || left_down
            || right_down
            || wheel != 0
            || self.pointer.focus.is_some()
            || self.pointer.globe.is_some()
            || self.pointer_tab_pending();
        if !need {
            if left_up {
                cx.vm.pointer_event(PointerEvent::Button { down: false });
            }
            return;
        }
        let subscribers = self.input.subscribers.clone();
        let order = lists::paint_order(cx);
        let reach = lists::reach(cx, &subscribers, &order);
        let globe = self.globe_level().map(|level| (level, self.globe_nodes()));
        let mut under = under(cx, &order, &reach, stage);
        if let Some((_, nodes)) = &globe {
            under.globe = globe_under(cx, &order, nodes, stage);
        }
        if moved
            && let Some((e, _)) = under.entry
            && !under.preview
        {
            let same = self.pointer.focus.is_some_and(|f| f.entry == e);
            if !same {
                self.pointer.focus = Some(Focus::on(e));
                self.pointer.click = None;
            }
        }
        if moved {
            match under.globe {
                Some((k, _)) if self.pointer.globe.is_none_or(|g| g.key != k) => {
                    self.pointer.globe = Some(GlobeFocus { key: k, step: Step::default() });
                    self.pointer.globe_click = None;
                }
                None if self.pointer.globe.is_some() && self.pointer.globe_click.is_none() => self.globe_release(),
                _ => {}
            }
        }
        if left_down {
            cx.vm.pointer_event(PointerEvent::Button { down: true });
            self.click_at(cx, stage, &under, &reach, &order);
        }
        if left_up {
            cx.vm.pointer_event(PointerEvent::Button { down: false });
        }
        // PORT(choice): the right button is the pad's B and the wheel the D-pad (up away from the player) on the screen
        // under it (the game reads no wheel: its mouse handler 0x825757F0 posts buttons 0…3 only, and the movies'
        // button events take the primary one); the console has no mouse.
        if right_down {
            self.pointer_press(Button::DigitalTwo, "the right button: B");
        }
        let w = wheel;
        for _ in 0..w.unsigned_abs() {
            let b = if w > 0 { Button::DpadUp } else { Button::DpadDown };
            self.pointer_press(b, "the wheel");
        }
        self.focus_step(cx, &reach);
        #[cfg(feature = "net")]
        self.tab_step();
        self.mods_tab_step();
        if let Some((level, nodes)) = globe {
            self.globe_step(level, &nodes);
        } else if self.pointer.globe.is_some() {
            self.globe_release();
        }
    }

    /// A port mod (the test peak): where its markers are drawn, for its path.
    fn test_peak_markers(&mut self, cx: &mut Ctx) {
        let markers = match self.fe.as_ref() {
            Some(fe) if crate::game::fe::globe::test_peak_drop_screen(fe) => {
                let order = lists::paint_order(cx);
                // (each where it's drawn: the middle of what it draws, on the stage (the clip itself sits at 0, 0,
                // what it draws moved out to the marker's place))
                crate::game::fe::globe::test_peak_markers(fe, lists::billboards(cx, &order))
                    .into_iter()
                    .filter_map(|(p, id, chosen)| {
                        let r = crate::display::hit::drawn_bounds(cx.player, cx.lib, id)
                            .transform(&cx.player.world_matrix(id));
                        (!r.is_empty()).then(|| (p, ((r.x0 + r.x1) / 40.0, (r.y0 + r.y1) / 40.0), id, chosen))
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        crate::draw::render::set_test_peak_markers(markers);
    }

    fn pointer_press(&mut self, b: Button, why: &str) {
        self.pointer.note(format!("pointer: {why} → {b:?}"));
        // (the Enhanced Menus mod's presses below: none without it)
        let menus = ssx_core::rider_showcase::enabled();
        // (A on Start Run as the gear steps come up (the menu has nothing chosen yet): put in as down, up, A)
        if menus && b == Button::DigitalOne {
            let mut taken = false;
            self.fe_call(|fe, _| taken = crate::game::fe::equipment::take_start_press(fe, b, KEYBOARD_DEVICE));
            if taken {
                return;
            }
        }
        // (the Custom Event Menus mod: B (the right button) in a suit window with no items shuts it (the menu doesn't))
        if menus && b == Button::DigitalTwo {
            let mut taken = false;
            self.fe_call(|fe, _| taken = crate::game::fe::equipment::take_empty_back(fe, b));
            if taken {
                return;
            }
            // (the Custom Event Menus mod: the right button in the shop's list shuts the whole shop)
            if why == "the right button: B" {
                self.fe_call(|fe, _| crate::game::fe::equipment::shop_right_click(fe));
            }
        }
        // (the Custom Event Menus mod: a click on a locked slot chooses nothing (the menus' "can't" sound))
        if menus && b == Button::DigitalOne {
            let mut locked = false;
            self.fe_call(|fe, _| {
                if crate::game::fe::equipment::slot_locked(fe) {
                    fe.play_sound(3);
                    locked = true;
                }
            });
            if locked {
                return;
            }
        }
        // (the Custom Event Menus mod: X and Y (a click on the suit window's "(X) Sell" or "(Y) Favorite" prompt) sell
        // the hovered item or mark it favourite, as the pad's X and Y do)
        if menus && matches!(b, Button::DigitalThree | Button::DigitalFour) {
            let mut taken = false;
            self.fe_call(|fe, _| {
                taken = crate::game::fe::equipment::take_suit_press(fe, b)
                    || crate::game::fe::equipment::take_sell_press(fe, b);
            });
            if taken {
                return;
            }
        }
        // (a port mod (the test peak): Y (a click on its "Switch Event" prompt) turns its events, as the pad's Y does)
        if b == Button::DigitalThree {
            let mut taken = false;
            self.fe_call(|fe, _| taken = crate::game::fe::globe::take_test_peak_press(fe, b));
            if taken {
                return;
            }
        }
        self.input.push_from(Input::Button { button: b, down: true }, KEYBOARD_DEVICE);
        self.pointer.release.push(b);
        if matches!(b, Button::DpadLeft | Button::DpadRight) {
            let x = if b == Button::DpadRight { 1.0 } else { -1.0 };
            self.fe_call(|fe, _| super::fe::globe::dpad(fe, x));
        }
        // (the test peak's drops, down the mountain: with the Enhanced Menus mod or the test peak only)
        if (menus || ssx_assets::content::data::dev_peak::enabled()) && matches!(b, Button::DpadUp | Button::DpadDown) {
            let y = if b == Button::DpadDown { 1.0 } else { -1.0 };
            self.fe_call(|fe, _| super::fe::globe::dpad_y(fe, y));
        }
    }

    fn pointer_tab_pending(&self) -> bool {
        #[cfg(feature = "net")]
        return self.pointer.tab.is_some() || self.pointer.mods_tab.is_some();
        #[cfg(not(feature = "net"))]
        self.pointer.mods_tab.is_some()
    }

    fn mods_tab_step(&mut self) {
        let Some((target, mut step)) = self.pointer.mods_tab else { return };
        let Some(fe) = self.fe.as_ref() else { return };
        use super::fe::ava::mods::pointer::{open_tab, tab_step};
        let (Some(open), Some(b)) = (open_tab(fe), tab_step(fe, target)) else {
            self.pointer.mods_tab = None;
            return;
        };
        match step.next(open, MAX_FOCUS_STEPS, 1) {
            Next::Wait => self.pointer.mods_tab = Some((target, step)),
            Next::Stalled => self.pointer.mods_tab = None,
            Next::Step => {
                step.made(open);
                self.pointer.mods_tab = Some((target, step));
                self.pointer_press(b, &format!("the mods list's tab {open} → {target}"));
            }
        }
    }

    #[cfg(feature = "net")]
    fn tab_step(&mut self) {
        let Some((target, mut step)) = self.pointer.tab else { return };
        let Some(fe) = self.fe.as_ref() else { return };
        let open = fe.ava.browser.tab;
        let Some(b) = super::fe::ava::browser::pointer::tab_step(fe, target) else {
            self.pointer.tab = None;
            return;
        };
        match step.next(open, MAX_FOCUS_STEPS, 1) {
            Next::Wait => self.pointer.tab = Some((target, step)),
            Next::Stalled => self.pointer.tab = None,
            Next::Step => {
                step.made(open);
                self.pointer.tab = Some((target, step));
                self.pointer_press(b, &format!("the browser's tab {open:?} → {target:?}"));
            }
        }
    }

    fn globe_level(&self) -> Option<u8> {
        let fe = self.fe.as_ref()?;
        fe.globe_scene.as_ref()?;
        match fe.screen {
            0xC | 0x42 | 0xF => Some(1),
            0xD | 0x43 | 0x10 => Some(2),
            0xE | 0x44 | 0x11 => Some(3),
            _ => None,
        }
    }

    fn globe_nodes(&self) -> Vec<super::fe::globe_scene::GlobeEntry> {
        self.fe.as_ref().map(super::fe::globe::entries).unwrap_or_default()
    }

    fn globe_step(&mut self, level: u8, nodes: &[super::fe::globe_scene::GlobeEntry]) {
        let Some(mut g) = self.pointer.globe else { return };
        let selected = nodes.iter().find(|n| n.selected);
        let target = nodes.iter().find(|n| n.key == g.key);
        // (a port addition: on the ranges' globe the range under the pointer is selected at once, the globe left as
        // it is; a click on it, once selected, is the pad's A)
        if ssx_core::rider_showcase::enabled() && matches!(level, 1 | 3) && target.is_some() {
            let key = g.key;
            let mut ok = false;
            if level == 1 {
                self.fe_call(|fe, _| ok = super::fe::globe::pointer_focus(fe, key));
            } else {
                self.fe_call(|fe, env| ok = super::fe::globe::pointer_drop(fe, env, key));
            }
            let clicked = self.pointer.globe_click == Some(key);
            self.pointer.globe = None;
            self.pointer.globe_click = None;
            if ok && clicked {
                self.pointer_press(Button::DigitalOne, "a click on a globe node: A");
            }
            return;
        }
        let (Some(sel), Some(target)) = (selected, target) else {
            self.globe_release();
            return;
        };
        if sel.key == g.key {
            self.globe_release();
            if self.pointer.globe_click.take() == Some(g.key) {
                self.pointer_press(Button::DigitalOne, "a click on a globe node, now selected: A");
            }
            return;
        }
        match g.step.next(sel.key, MAX_GLOBE_STEPS, 1) {
            Next::Wait => {
                self.pointer.globe = Some(g);
                return;
            }
            Next::Stalled => {
                let line = format!("pointer: the globe stays on {:#010x}: no focus on {:#010x}", sel.key, g.key);
                self.pointer.note(line);
                self.globe_release();
                return;
            }
            Next::Step => {}
        }
        g.step.made(sel.key);
        self.pointer.globe = Some(g);
        let (dx, dy) = (target.x - sel.x, target.y - sel.y);
        if level == 1 {
            let len = (dx * dx + dy * dy).sqrt();
            if len < 1.0 {
                return;
            }
            let (ux, uy) = (dx / len, -dy / len);
            let k = STICK_PUSH / ux.abs().max(uy.abs());
            let (x, y) = (ux * k, uy * k);
            self.pointer.note(format!("pointer: the stick toward {:#010x} ({x:.2}, {y:.2})", g.key));
            self.fe_call(|fe, _| super::fe::globe::stick(fe, x, y));
        } else {
            let b = if dx >= 0.0 { Button::DpadRight } else { Button::DpadLeft };
            self.pointer_press(b, &format!("the globe toward {:#010x}", g.key));
        }
    }

    fn globe_release(&mut self) {
        if self.pointer.globe.take().is_some_and(|g| g.step.steps > 0) && self.globe_level() == Some(1) {
            self.fe_call(|fe, _| super::fe::globe::stick(fe, 0.0, 0.0));
        }
        self.pointer.globe_click = None;
    }

    fn mods_drag(&mut self, pos: (f32, f32), pressed: bool, held: bool) {
        if pressed {
            let row = self.fe.as_ref().and_then(|f| f.ava.mods.overlay.input.clone());
            let inside = |r: &[f32; 4]| (r[0]..r[0] + r[2]).contains(&pos.0) && (r[1]..r[1] + r[3]).contains(&pos.1);
            self.pointer.mods_drag = row.filter(|r| inside(&r.rect)).map(|r| (pos, r));
            return;
        }
        if !held {
            self.pointer.mods_drag = None;
            return;
        }
        let Some((last, row)) = self.pointer.mods_drag.clone() else { return };
        if last == pos {
            return;
        }
        self.pointer.mods_drag = Some((pos, row.clone()));
        let (dx, dy) = (pos.0 - last.0, pos.1 - last.1);
        self.fe_call(|fe, _| {
            use super::fe::ava::mods::{Event, InputKind};
            let (package, page, row) = (row.package, row.page, row.row);
            let _ = fe.ava.mods.push_event(Event::RowInput { package, page, row, dx, dy, kind: InputKind::Drag });
        });
    }

    fn click_at(&mut self, cx: &mut Ctx, stage: (f32, f32), under: &Under, reach: &Reach, order: &[InstanceId]) {
        let flash = cx.pointer_pick_at(stage);
        if let Some((b, _)) = under.prompt {
            self.pointer_press(b, "a click on a button prompt");
            return;
        }
        #[cfg(feature = "net")]
        if let Some(fe) = self.fe.as_ref() {
            use super::fe::ava::browser::pointer::{Click, click};
            match click(fe, cx, &mut self.loc, order, stage) {
                Some(Click::Press(b)) => {
                    self.pointer_press(b, "a click on the browser's line");
                    return;
                }
                Some(Click::Tab(t)) => {
                    self.pointer.note(format!("pointer: a click on the browser's tab {t:?}"));
                    self.pointer.tab = Some((t, Step::default()));
                    return;
                }
                None => {}
            }
        }
        if let Some(fe) = self.fe.as_mut()
            && super::fe::ava::mods::overlay::colour_click(fe, (stage.0 / 20.0, stage.1 / 20.0))
        {
            self.pointer.note("pointer: a click on the mods colour editor".into());
            return;
        }
        if let Some(fe) = self.fe.as_ref() {
            use super::fe::ava::mods::pointer::{Click, click};
            let selected =
                under.entry.map(|(e, _)| reach.lists.iter().any(|l| l.clip == e.menu && l.selected == e.item));
            match click(fe, cx, order, stage, selected) {
                Some(Click::Press(b)) => {
                    self.pointer_press(b, "a click on the mods menu's line");
                    return;
                }
                Some(Click::Tab(t)) => {
                    self.pointer.note(format!("pointer: a click on the mods list's tab {t}"));
                    self.pointer.mods_tab = Some((t, Step::default()));
                    return;
                }
                Some(Click::Focus) => {
                    if let Some((e, _)) = under.entry {
                        self.pointer.note("pointer: a click on another row's value: select it".into());
                        self.pointer.focus = Some(Focus::on(e));
                        self.pointer.click = None;
                    }
                    return;
                }
                None => {}
            }
        }
        if let Some(f) = flash {
            let name = cx.player.path(f);
            self.pointer.note(format!("pointer: a click on the movies' button {name}"));
            return;
        }
        if under.entry.is_none()
            && let Some((k, _)) = under.globe
        {
            let selected = self.globe_nodes().iter().find(|n| n.selected).map(|n| n.key);
            if selected == Some(k) {
                self.pointer_press(Button::DigitalOne, "a click on the globe's selected node: A");
            } else {
                self.pointer.globe = Some(GlobeFocus { key: k, step: Step::default() });
                self.pointer.globe_click = Some(k);
            }
            return;
        }
        let Some((e, _)) = under.entry else {
            // PORT(choice): a click anywhere on a screen that offers the pad no list and no prompt is that screen's A
            // (the results' continue); the console has no pointer.
            if reach.lists.is_empty() && !under.prompts_shown && under.globe.is_none() && self.globe_level().is_none() {
                self.pointer_press(Button::DigitalOne, "a click on a screen of one action: A");
            }
            return;
        };
        let press = under.arrow.unwrap_or(Button::DigitalOne);
        match reach.lists.iter().find(|l| l.clip == e.menu).map(|l| l.selected) {
            Some(s) if s == e.item && under.arrow.is_some() => {
                self.pointer_press(press, "a click on the selected entry's arrow")
            }
            Some(s) if s == e.item => {
                if let Some(f) = self.pointer.slot.as_mut().filter(|f| f.entry == e)
                    && Some(f.slot) != self.fe.as_ref().map(|fe| fe.equipment.slot)
                {
                    // (a slot of the option not highlighted yet: A once it is)
                    f.click = true;
                } else {
                    self.pointer_press(press, "a click on the selected entry: A");
                }
            }
            Some(_) => {
                self.pointer.focus = Some(Focus::on(e));
                self.pointer.click = (!under.preview).then_some((e, press));
                if under.preview {
                    self.pointer.note(format!("pointer: a click on {} outside the carousel's band: select it", e.item));
                }
            }
            None => {}
        }
    }

    fn focus_step(&mut self, cx: &mut Ctx, reach: &Reach) {
        let Some(mut f) = self.pointer.focus else { return };
        let Some(menu) = reach.lists.iter().find(|m| m.clip == f.entry.menu) else {
            self.pointer.focus = None;
            self.pointer.click = None;
            return;
        };
        if menu.selected == f.entry.item {
            self.pointer.focus = None;
            match self.pointer.click.take() {
                Some((e, Button::DigitalOne)) if e == f.entry => {
                    if let Some(s) = self.pointer.slot.as_mut().filter(|s| s.entry == f.entry) {
                        // (a slot of the option to get to first: A once there)
                        s.click = true;
                    } else {
                        self.pointer_press(Button::DigitalOne, "a click on an entry, now selected: A");
                    }
                }
                Some((e, b)) if e == f.entry => self.pointer_press(b, "a click on an entry's arrow, now selected"),
                _ => {}
            }
            return;
        }
        // (a port mod: on the suit window's lists, straight to the item in the same list, not a step at a time through
        // the items between (the grid's rows don't lead to the View More box beside them); tried once, then the steps)
        // (direct selection: the Enhanced Menus mod only; without it the D-pad's steps, as before)
        let direct_on = ssx_core::rider_showcase::enabled();
        if direct_on
            && f.step.steps == 0
            && f.step.at.is_none()
            && menu.selected >= 0
            && lists::gear_grid_select(cx, menu, f.entry.item)
        {
            f.step.made(menu.selected);
            self.pointer.focus = Some(f);
            self.pointer.note(format!("pointer: the suit window's selection set {} → {}", menu.selected, f.entry.item));
            return;
        }
        if direct_on && f.step.steps == 0 && f.step.at.is_none() {
            let slot = self.pointer.slot.filter(|s| s.entry == f.entry).map(|s| s.slot);
            let mut direct = lists::select_equipment(cx, menu, f.entry.item, slot);
            if direct == Direct::Steps {
                direct = lists::select_direct(cx, menu, f.entry.item);
            }
            if direct == Direct::Steps {
                direct = lists::select_row(cx, menu, f.entry.item);
            }
            match direct {
                Direct::Done | Direct::DoneHeard => {
                    f.step.made(menu.selected);
                    self.pointer.focus = Some(f);
                    self.pointer.note(format!("pointer: the selection set {} → {}", menu.selected, f.entry.item));
                    if direct == Direct::Done {
                        self.fe_call(|fe, _| fe.play_sound(HIGHLIGHT_SOUND));
                    }
                    return;
                }
                Direct::Wait if f.waited < MAX_FOCUS_WAIT => {
                    f.waited += 1;
                    self.pointer.focus = Some(f);
                    return;
                }
                Direct::Wait | Direct::Steps => {}
            }
        }
        let ways = lists::step_ways(cx, menu, f.entry.item);
        // (a port mod: off the equipment screen's Start Run (-1) the screen changes its state first: a few reads)
        let wait = if menu.selected < 0 && ssx_core::rider_showcase::enabled() { START_RUN_WAIT } else { step_wait() };
        match f.step.next_waiting(menu.selected, MAX_FOCUS_STEPS, ways.len(), wait) {
            Next::Wait => {
                self.pointer.focus = Some(f);
                return;
            }
            Next::Stalled => {
                let line = format!("pointer: the selection stays at {}: no focus on {}", menu.selected, f.entry.item);
                self.pointer.note(line);
                self.pointer.focus = None;
                self.pointer.click = None;
                return;
            }
            Next::Step => {}
        }
        let Some(&dir) = ways.get(f.step.tried) else {
            self.pointer.focus = None;
            self.pointer.click = None;
            return;
        };
        f.step.made(menu.selected);
        self.pointer.focus = Some(f);
        self.pointer_press(dir, &format!("focus {} → {}", menu.selected, f.entry.item));
    }
}

impl GameUi {
    /// The 3D Rider Select mod: which item each of the full list's (View More's) cells shows, for the favourites'
    /// stars (its cells are used again for other items as it scrolls), read once the movies have run this frame, so
    /// the stars go with what's drawn.
    pub(super) fn full_list_read(&mut self, cx: &mut Ctx) {
        // (the Enhanced Menus mod only)
        if !ssx_core::rider_showcase::enabled() {
            return;
        }
        let full_cells: Vec<(InstanceId, usize)> = if ssx_core::rider_showcase::full_list_view()
            && ssx_core::rider_showcase::favourite_cells().1.iter().any(|&f| f)
        {
            let menus: Vec<InstanceId> =
                crate::draw::render::full_list_grids().into_iter().filter(|&m| cx.player.get(m).is_some()).collect();
            let mut cells = Vec::new();
            for &m in &menus {
                // (each cell the list hands out, with the item it shows: the grid's first cells (its rows kept empty
                // above the items, `mNumUnselectableGridsTop`) show none, so a cell's item is its place less those)
                let obj = crate::avm1::value::Value::Object(cx.object_for(m));
                let top = cx.get_member(&obj, "mNumUnselectableGridsTop").unwrap_or_default();
                let top = cx.to_number(&top);
                let top = if top.is_finite() && top > 0.0 { top as i32 } else { 0 };
                if let Some(l) = lists::menu_cells(cx, m) {
                    cells.extend(
                        l.cells.into_iter().filter_map(|c| usize::try_from(c.item - top).ok().map(|i| (c.clip, i))),
                    );
                }
            }
            // (what was found, in the log, as it changes)
            static LAST: std::sync::Mutex<(usize, usize)> = std::sync::Mutex::new((0, 0));
            if let Ok(mut l) = LAST.lock()
                && *l != (menus.len(), cells.len())
            {
                *l = (menus.len(), cells.len());
                let names: Vec<String> = menus.iter().map(|&m| cx.player.path(m)).collect();
                self.pointer.note(format!("pointer: the full list's {} cells, in {}", cells.len(), names.join(", ")));
            }
            cells
        } else {
            Vec::new()
        };
        // (for the log: the favourites' items, and the cells read showing them, as they change)
        if !full_cells.is_empty() {
            let favs: Vec<usize> = ssx_core::rider_showcase::favourite_cells()
                .1
                .iter()
                .enumerate()
                .filter_map(|(i, &f)| f.then_some(i))
                .collect();
            let lo = full_cells.iter().map(|c| c.1).min().unwrap_or(0);
            let hi = full_cells.iter().map(|c| c.1).max().unwrap_or(0);
            let shown: Vec<String> = full_cells
                .iter()
                .filter(|c| favs.contains(&c.1))
                .map(|c| format!("{} {}", c.1, cx.player.get(c.0).map_or("?", |i| i.name.as_str())))
                .collect();
            let line = format!(
                "pointer: the full list's favourites {favs:?}; cells for items {lo}..{hi}; favourites' cells [{}]; stars \
                 drawn {}",
                shown.join(", "),
                crate::draw::render::full_list_stars()
            );
            static SAID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
            if let Ok(mut l) = SAID.lock()
                && *l != line
            {
                l.clone_from(&line);
                self.pointer.note(line);
            }
        }
        // (each cell with whether its item is a favourite, by the favourites as they are now, and its item's picture)
        let favourites = ssx_core::rider_showcase::favourite_cells().1;
        let pictures = crate::draw::render::full_list_pictures();
        crate::draw::render::set_full_list_cells(
            full_cells
                .into_iter()
                .map(|(c, i)| {
                    (c, i, favourites.get(i).copied().unwrap_or(false), pictures.get(i).cloned().unwrap_or_default())
                })
                .collect(),
        );
        let seen = crate::draw::render::take_star_seen();
        let calls = crate::draw::render::take_star_calls();
        if ssx_core::rider_showcase::full_list_view() {
            let seen = if seen.is_empty() {
                vec![format!("nothing ({})", if calls > 0 { "items drawn" } else { "no items drawn" })]
            } else {
                seen
            };
            static SEEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
            let line = format!("pointer: the stars saw {}", seen.join(" "));
            if let Ok(mut l) = SEEN.lock()
                && *l != line
            {
                l.clone_from(&line);
                self.pointer.note(line);
            }
        }
        if let Some(miss) = crate::draw::render::take_star_miss() {
            static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
            if let Ok(mut l) = LAST.lock()
                && *l != miss
            {
                l.clone_from(&miss);
                self.pointer.note(format!("pointer: no cell read for the full list's item {miss}"));
            }
        }
    }

    /// The mouse is moving the equipment options' highlight to a slot (a port addition): the steps' sounds are held,
    /// and only the last (the slot's own) played.
    pub(super) fn slot_stepping(&self) -> bool {
        ssx_core::rider_showcase::enabled() && self.pointer.slot.is_some()
    }

    /// The equipment screen's Gear and Mods options (a port addition): once the option under the pointer is the one
    /// selected, left / right (a step a read) till its slot under the pointer is the one highlighted; then A if a
    /// click waits for it.
    fn slot_step(&mut self, cx: &mut Ctx, reach: &Reach) {
        let Some(mut f) = self.pointer.slot else { return };
        // (the option itself first)
        if self.pointer.focus.is_some_and(|x| x.entry == f.entry) {
            f.settle = SLOT_SETTLE;
            self.pointer.slot = Some(f);
            return;
        }
        let Some(menu) = reach.lists.iter().find(|m| m.clip == f.entry.menu) else {
            self.pointer.note(format!("pointer: slot {} let go: the options' list is gone", f.slot));
            self.pointer.slot = None;
            return;
        };
        if menu.selected != f.entry.item {
            // (the option never came to be selected: nothing to do)
            self.pointer.note(format!(
                "pointer: slot {} let go: option {} selected, not {}",
                f.slot, menu.selected, f.entry.item
            ));
            self.pointer.slot = None;
            return;
        }
        if f.settle > 0 {
            f.settle -= 1;
            self.pointer.slot = Some(f);
            return;
        }
        let Some(current) = self.fe.as_ref().map(|fe| fe.equipment.slot) else { return };
        if current == f.slot {
            // (there: let go, so the keys and the pad move the highlight on from here as they like)
            self.pointer.slot = None;
            if f.click {
                self.pointer_press(Button::DigitalOne, "a click on a slot, now highlighted: A");
            }
            return;
        }
        // (straight to the slot)
        if f.step.steps == 0 && f.step.at.is_none() {
            match lists::select_equipment(cx, menu, f.entry.item, Some(f.slot)) {
                Direct::Done | Direct::DoneHeard => {
                    f.step.made(current);
                    self.pointer.slot = Some(f);
                    self.pointer.note(format!("pointer: the slot set {current} → {}", f.slot));
                    self.fe_call(|fe, _| fe.play_sound(SLOT_SOUND));
                    return;
                }
                Direct::Wait => {
                    self.pointer.slot = Some(f);
                    return;
                }
                Direct::Steps => {}
            }
        }
        match f.step.next(current, MAX_SLOT_STEPS, 1) {
            Next::Wait => {}
            Next::Stalled => {
                self.pointer.note(format!("pointer: the slot stays at {current}: no focus on slot {}", f.slot));
                self.pointer.refused = Some((f.entry, f.slot));
                self.pointer.slot = None;
                return;
            }
            Next::Step => {
                f.step.made(current);
                // (the shorter way round: the slots wrap)
                let n = i32::try_from(f.count).unwrap_or(0);
                let right = if n > 1 {
                    (f.slot - current).rem_euclid(n) <= (current - f.slot).rem_euclid(n)
                } else {
                    f.slot > current
                };
                let dir = if right { Button::DpadRight } else { Button::DpadLeft };
                self.pointer.slot = Some(f);
                self.pointer_press(dir, &format!("slot {current} → {}", f.slot));
                return;
            }
        }
        self.pointer.slot = Some(f);
    }
}

/// The equipment screen's Gear and Mods options (a port addition): which of the option's slots (its icons, left to
/// right) the pointer is over, for an option of more than one. (`Err`: why not, for the log.)
fn equipment_slot_under(
    cx: &mut Ctx,
    reach: &Reach,
    e: Entry,
    raw: (f32, f32),
) -> Result<(i32, usize, String), String> {
    let list = reach.lists.iter().find(|l| l.clip == e.menu).ok_or("no list")?;
    let cell = list.cells.iter().find(|c| c.item == e.item).ok_or("no cell")?;
    // (the option's icons: its `mcSlots`, wherever it is in the option; only the gear steps' options (in their
    // `mcCategoryMenu`), not the rider list's cards, say)
    let mut icons = find_named(cx.player, cell.clip, "mcSlots", 6).ok_or("not an equipment option")?;
    if !cx.player.path(icons).contains(".mcCategoryMenu.") {
        return Err("not an equipment option".into());
    }
    // (the icons side by side: the first level down with more than one)
    let mut slots = Vec::new();
    for _ in 0..4 {
        slots = side_by_side(cx, icons);
        if slots.len() >= 2 {
            break;
        }
        match visible_kids(cx.player, icons).as_slice() {
            [only] => icons = *only,
            _ => break,
        }
    }
    if slots.len() < 2 {
        return Err(format!("{} slot(s) in {}", slots.len(), cx.player.path(icons)));
    }
    // (where the slots were drawn, when they were seen drawn (the highlighted option is drawn grown, and the options
    // moved), else where the menus have them)
    crate::draw::render::pointer_watch_more(slots.iter().flat_map(|s| s.2.iter().copied()));
    let drawn: Option<Vec<(f32, f32, Vec<InstanceId>)>> = slots
        .iter()
        .map(|s| {
            let mut span: Option<(f32, f32)> = None;
            for &k in &s.2 {
                if let Some((r, _)) = crate::draw::render::pointer_drawn(k, raw) {
                    span = Some(span.map_or((r.x0, r.x1), |(a, b)| (a.min(r.x0), b.max(r.x1))));
                }
            }
            span.map(|(a, b)| (a, b, Vec::new()))
        })
        .collect();
    let at_drawn = slots
        .first()
        .and_then(|s| s.2.first())
        .and_then(|&k| crate::draw::render::pointer_drawn(k, raw))
        .map(|(_, p)| p.0);
    let (x, slots, how) = match (drawn, at_drawn) {
        (Some(d), Some(x)) => (x, d, "drawn"),
        _ => {
            let stage = crate::draw::render::pointer_place_for(cx.player, icons, raw);
            (cx.player.to_local(icons, stage).ok_or("no local place")?.0, slots, "laid out")
        }
    };
    let spans: Vec<String> = slots.iter().map(|s| format!("{:.0}..{:.0}", s.0, s.1)).collect();
    let why = format!("(x {x:.0}, {how} slots {})", spans.join(" "));
    // (the slot whose icon the pointer is over, or the nearest one along the row, within the icons' span)
    let (lo, hi) = (slots[0].0, slots[slots.len() - 1].1);
    if x < lo || x > hi {
        return Err(format!("the pointer outside the icons {why}"));
    }
    let i = slots
        .iter()
        .enumerate()
        .min_by(|a, b| {
            let d = |r: &(f32, f32, Vec<InstanceId>)| (r.0 - x).max(x - r.1).max(0.0);
            d(a.1).total_cmp(&d(b.1))
        })
        .map(|(i, _)| i)
        .ok_or("no slot")?;
    Ok((i32::try_from(i).map_err(|e| e.to_string())?, slots.len(), why))
}

fn visible_kids(player: &crate::display::Player, id: InstanceId) -> Vec<InstanceId> {
    match player.get(id).map(|i| &i.kind) {
        Some(crate::display::InstanceKind::Sprite(s)) => {
            s.children.values().copied().filter(|&k| player.get(k).is_some_and(|i| i.visible)).collect()
        }
        _ => Vec::new(),
    }
}

/// The slots the visible parts of `id` draw, by their left and right edges in its own space, left to right: parts
/// drawn over one another (an icon, its empty mark, the highlight's frame) are one slot, and a part as wide as more
/// than one slot (a backing) isn't one.
fn side_by_side(cx: &mut Ctx, id: InstanceId) -> Vec<(f32, f32, Vec<InstanceId>)> {
    let mut parts: Vec<(f32, f32, InstanceId)> = visible_kids(cx.player, id)
        .into_iter()
        .filter_map(|k| {
            let m = cx.player.get(k)?.matrix;
            let r = crate::display::hit::drawn_bounds(cx.player, cx.lib, k).transform(&m);
            (!r.is_empty() && r.x1 - r.x0 > 1.0).then_some((r.x0, r.x1, k))
        })
        .collect();
    let Some(narrowest) = parts.iter().map(|p| p.1 - p.0).min_by(f32::total_cmp) else { return Vec::new() };
    parts.retain(|p| p.1 - p.0 <= narrowest * 1.6);
    parts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut slots: Vec<(f32, f32, Vec<InstanceId>)> = Vec::new();
    for p in parts {
        match slots.last_mut() {
            // (overlapping the slot before by more than half the narrower of the two: the same slot)
            Some(last) if last.1.min(p.1) - p.0 > 0.5 * (p.1 - p.0).min(last.1 - last.0) => {
                last.0 = last.0.min(p.0);
                last.1 = last.1.max(p.1);
                last.2.push(p.2);
            }
            _ => slots.push((p.0, p.1, vec![p.2])),
        }
    }
    slots
}

fn find_named(player: &crate::display::Player, id: InstanceId, name: &str, depth: u32) -> Option<InstanceId> {
    let kids: Vec<InstanceId> = match player.get(id).map(|i| &i.kind) {
        Some(crate::display::InstanceKind::Sprite(s)) => s.children.values().copied().collect(),
        _ => return None,
    };
    if let Some(&k) = kids.iter().find(|&&k| player.get(k).is_some_and(|i| i.name == name)) {
        return Some(k);
    }
    if depth == 0 {
        return None;
    }
    kids.into_iter().find_map(|k| find_named(player, k, name, depth - 1))
}

impl Ctx<'_> {
    pub fn pointer_pick_at(&mut self, stage: (f32, f32)) -> Option<InstanceId> {
        let saved = std::mem::replace(&mut self.vm.pointer.position, stage);
        let picked = self.pointer_pick();
        self.vm.pointer.position = saved;
        picked
    }
}

// PORT(choice): an entry is hit anywhere in the slot its menu lays it out in (`mCellWidth` × the row's height from the
// cell's `_x` / `_y`; the rows a view stacks itself — a popup's buttons, a settings page's rows, RiderNet's music rows
// — bands from each row's top to the next's, as wide as the rows are drawn together), a toggle's arrow in an entry
// where the arrow is drawn, a prompt in its own button area (`mcHitArea`), a globe's billboard where its body is drawn
// (the union of the bounds of its visible, not faded, not additive / screen / lighten parts; the menus' cells, prompts
// and billboards are not the movies' buttons, and their invisible, faded or glowing decorations reach over their
// neighbours); the console has no pointer.
fn under(cx: &mut Ctx, order: &[InstanceId], reach: &Reach, stage: (f32, f32)) -> Under {
    let rank: std::collections::HashMap<InstanceId, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let prompts = reach.prompts(cx, lists::instances_of(cx, order, lists::Kind::Label));
    let mut meshes = std::mem::take(&mut cx.vm.pointer.meshes);
    let mut out = Under { prompts_shown: prompts.iter().any(|&id| lists::drawn(cx, id)), ..Under::default() };
    let mut shown_prompts = Vec::new();
    {
        let mut hit = Hit { player: cx.player, lib: cx.lib, meshes: &mut meshes };
        let mut cell = None;
        let mut best_depth: Option<(f32, usize)> = None;
        // (the Enhanced Menus mod: entries where they're drawn, the one the pointer's most inside winning; without it
        // as before: where the menus lay them out, the one drawn on top)
        let menus = ssx_core::rider_showcase::enabled();
        for l in &reach.lists {
            for c in &l.cells {
                let Some(&r) = rank.get(&c.clip) else { continue };
                if !menus {
                    if lists::cell_hit(cx, &mut hit, c, stage) && out.entry.is_none_or(|(_, o)| r > o) {
                        out.entry = Some((Entry { menu: l.clip, item: c.item }, r));
                        out.preview = c.preview;
                        cell = Some(c.clip);
                    }
                    continue;
                }
                if crate::draw::render::pointer_hidden(cx.player, c.clip) {
                    continue;
                }
                // (each entry where it was drawn (on the gear steps, moved): else where the menus have it)
                let on = match crate::draw::render::pointer_on_drawn(c.clip, stage) {
                    Some(on) if crate::draw::render::pointer_map_on() => on && lists::drawn(cx, c.clip),
                    _ => {
                        let stage = crate::draw::render::pointer_place_for(cx.player, c.clip, stage);
                        lists::cell_hit(cx, &mut hit, c, stage)
                    }
                };
                if !on {
                    continue;
                }
                let stage = crate::draw::render::pointer_place_for(cx.player, c.clip, stage);
                // (of entries one over another (a box reaching over its neighbour), the one the pointer's most inside
                // wins: 0 at its middle, 1 at its edge; then the one drawn on top)
                let depth =
                    cx.player.get(c.clip).and_then(|i| i.parent).and_then(|p| cx.player.to_local(p, stage)).map_or(
                        1.0,
                        |(x, y)| {
                            let s = c.slot;
                            let (hw, hh) = (((s.x1 - s.x0) * 0.5).max(1e-3), ((s.y1 - s.y0) * 0.5).max(1e-3));
                            ((x - (s.x0 + s.x1) * 0.5).abs() / hw).max((y - (s.y0 + s.y1) * 0.5).abs() / hh)
                        },
                    );
                // (a box standing apart from its list, as Start Run from the options (item -1), only when no entry of
                // the list is under the pointer: its area reaches over the first option)
                let apart = |item: i32| item < 0;
                let best_item = out.entry.map(|(e, _)| e.item);
                let better = match best_depth {
                    None => true,
                    _ if best_item.is_some_and(apart) && !apart(c.item) => true,
                    _ if apart(c.item) && best_item.is_some_and(|i| !apart(i)) => false,
                    Some((d, o)) => depth < d - 0.05 || ((depth - d).abs() <= 0.05 && r > o),
                };
                if better {
                    best_depth = Some((depth, r));
                    out.entry = Some((Entry { menu: l.clip, item: c.item }, r));
                    out.preview = c.preview;
                    cell = Some(c.clip);
                }
            }
        }
        out.arrow = cell.and_then(|c| lists::toggle_arrow(cx, &mut hit, c, stage));
        for id in prompts {
            if menus && crate::draw::render::pointer_hidden(cx.player, id) {
                continue;
            }
            let stage = if menus { crate::draw::render::pointer_place_for(cx.player, id, stage) } else { stage };
            let area = cx.player.child_by_name(id, "mcHitArea", true);
            let inside = match area {
                Some(a) => hit.bounds(a, stage),
                None => hit.drawn(id, stage),
            };
            if inside && hit.shown_at(id, stage) && lists::drawn(cx, id) {
                shown_prompts.push(id);
            }
        }
    }
    cx.vm.pointer.meshes = meshes;
    for id in shown_prompts {
        let Some(&r) = rank.get(&id) else { continue };
        if out.prompt.is_none_or(|(_, o)| r > o)
            && let Some(b) = lists::prompt_button(cx, id)
        {
            out.prompt = Some((b, r));
        }
    }
    out
}

pub(crate) fn menu_cell_clips(cx: &mut Ctx, clip: InstanceId) -> Vec<(i32, InstanceId)> {
    lists::menu_cells(cx, clip).map(|l| l.cells.iter().map(|c| (c.item, c.clip)).collect()).unwrap_or_default()
}

pub fn targets(cx: &mut Ctx, subscribers: &[String]) -> Vec<String> {
    let px = |b: crate::geom::RectF| {
        format!("({:.0}, {:.0})–({:.0}, {:.0})", b.x0 / 20.0, b.y0 / 20.0, b.x1 / 20.0, b.y1 / 20.0)
    };
    let order = lists::paint_order(cx);
    let reach = lists::reach(cx, subscribers, &order);
    let mut out = Vec::new();
    for m in lists::instances_of(cx, &order, lists::Kind::Menu) {
        let obj = crate::avm1::value::Value::Object(cx.object_for(m));
        let (a, ps) = (lists::flag(cx, &obj, "mIsActive"), lists::flag(cx, &obj, "mIsPassive"));
        let n = |cx: &mut Ctx, k: &str| lists::number(cx, &obj, k).map_or("-".to_string(), |v| v.to_string());
        let fields = ["mFirstVisibleItemIndex", "mSelectedCellIndex", "mNumTotalItems", "mNumVisibleItems"]
            .map(|k| format!("{k} {}", n(cx, k)))
            .join(", ");
        out.push(format!("menu {} active {a} passive {ps}: {fields}", cx.player.path(m)));
    }
    for m in lists::instances_of(cx, &order, lists::Kind::Popup) {
        let obj = crate::avm1::value::Value::Object(cx.object_for(m));
        let r = lists::flag(cx, &obj, "mReceivedPublish");
        let n = |cx: &mut Ctx, k: &str| lists::number(cx, &obj, k).map_or("-".to_string(), |v| v.to_string());
        let (b, sel) = (n(cx, "mNumButtons"), n(cx, "mSelectedIndex"));
        out.push(format!("popup {} received {r} buttons {b} selected {sel}", cx.player.path(m)));
    }
    for (l, p) in lists::listeners(cx, subscribers) {
        out.push(format!("listener {} priority {p}", cx.player.path(l)));
    }
    for l in &reach.lists {
        out.push(format!("list {} selected {}", cx.player.path(l.clip), l.selected));
        for c in &l.cells {
            let parent = cx.player.get(c.clip).and_then(|i| i.parent);
            let w = parent.map_or(crate::geom::Mat2d::IDENTITY, |p| cx.player.world_matrix(p));
            let outside = if c.preview { " outside the band" } else { "" };
            out.push(format!("  entry {} {}{outside}", c.item, px(c.slot.transform(&w))));
            for (arrow, b) in lists::toggle_arrows(cx, c.clip) {
                let r = crate::display::hit::drawn_bounds(cx.player, cx.lib, arrow)
                    .transform(&cx.player.world_matrix(arrow));
                out.push(format!("    arrow {b:?} {} {}", cx.player.path(arrow), px(r)));
            }
        }
    }
    {
        for id in reach.prompts(cx, lists::instances_of(cx, &order, lists::Kind::Label)) {
            {
                let b = lists::prompt_button(cx, id);
                let r = match cx.player.child_by_name(id, "mcHitArea", true) {
                    Some(a) => crate::display::hit::stage_bounds(cx.player, cx.lib, a),
                    None => {
                        crate::display::hit::drawn_bounds(cx.player, cx.lib, id).transform(&cx.player.world_matrix(id))
                    }
                };
                out.push(format!("prompt {} {b:?} {}", cx.player.path(id), px(r)));
            }
        }
    }
    for (k, id) in lists::billboards(cx, &order) {
        let r = crate::display::hit::drawn_bounds(cx.player, cx.lib, id).transform(&cx.player.world_matrix(id));
        out.push(format!("billboard {k:#010x} {} {}", cx.player.path(id), px(r)));
    }
    for id in order {
        let Some(&obj) = cx.vm.display_objs.get(&id) else { continue };
        if crate::avm1::pointer::reaches(cx.player, id)
            && crate::avm1::pointer::BUTTON_EVENTS.iter().any(|n| cx.has_property(obj, n))
        {
            let r = crate::display::hit::stage_bounds(cx.player, cx.lib, id);
            out.push(format!("button {} {}", cx.player.path(id), px(r)));
        }
    }
    out
}

fn globe_under(
    cx: &mut Ctx,
    order: &[InstanceId],
    nodes: &[super::fe::globe_scene::GlobeEntry],
    stage: (f32, f32),
) -> Option<(u32, usize)> {
    let rank: std::collections::HashMap<InstanceId, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let boards: Vec<(u32, InstanceId)> =
        lists::billboards(cx, order).into_iter().filter(|(k, _)| nodes.iter().any(|n| n.key == *k)).collect();
    let mut meshes = std::mem::take(&mut cx.vm.pointer.meshes);
    let mut best: Option<(u32, usize)> = None;
    {
        let mut hit = Hit { player: cx.player, lib: cx.lib, meshes: &mut meshes };
        for (k, id) in boards {
            let Some(&r) = rank.get(&id) else { continue };
            if hit.drawn(id, stage)
                && hit.shown_at(id, stage)
                && lists::drawn(cx, id)
                && best.is_none_or(|(_, o)| r > o)
            {
                best = Some((k, r));
            }
        }
    }
    cx.vm.pointer.meshes = meshes;
    best
}

/// The globe's node whose billboard's middle is nearest `at` (stage pixels), within `reach`.
fn globe_near(
    cx: &mut Ctx,
    order: &[InstanceId],
    nodes: &[super::fe::globe_scene::GlobeEntry],
    at: (f32, f32),
    reach: f32,
) -> Option<(u32, usize)> {
    let rank: std::collections::HashMap<InstanceId, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let mut best: Option<(u32, usize, f32)> = None;
    for (k, id) in lists::billboards(cx, order) {
        if !nodes.iter().any(|n| n.key == k) || !lists::drawn(cx, id) {
            continue;
        }
        let Some(&r) = rank.get(&id) else { continue };
        let b = crate::display::hit::drawn_bounds(cx.player, cx.lib, id).transform(&cx.player.world_matrix(id));
        if b.is_empty() {
            continue;
        }
        let (x, y) = ((b.x0 + b.x1) / 40.0, (b.y0 + b.y1) / 40.0);
        let d = ((x - at.0).powi(2) + (y - at.1).powi(2)).sqrt();
        if d <= reach && best.is_none_or(|(_, _, bd)| d < bd) {
            best = Some((k, r, d));
        }
    }
    best.map(|(k, r, _)| (k, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_focus_wait_is_bounded() {
        let mut s = Step::<i32>::default();
        assert_eq!(s.next(0, MAX_FOCUS_STEPS, 2), Next::Step);
        s.made(0);
        for _ in 0..step_wait() {
            assert_eq!(s.next(0, MAX_FOCUS_STEPS, 2), Next::Wait);
        }
        assert_eq!(s.next(0, MAX_FOCUS_STEPS, 2), Next::Step, "the other way");
        assert_eq!(s.tried, 1);
        s.made(0);
        for _ in 0..step_wait() {
            assert_eq!(s.next(0, MAX_FOCUS_STEPS, 2), Next::Wait);
        }
        assert_eq!(s.next(0, MAX_FOCUS_STEPS, 2), Next::Stalled, "no way moved it");
        let mut s = Step::<i32>::default();
        for at in 0..MAX_FOCUS_STEPS as i32 {
            assert_eq!(s.next(at, MAX_FOCUS_STEPS, 1), Next::Step);
            s.made(at);
        }
        assert_eq!(s.next(MAX_FOCUS_STEPS as i32, MAX_FOCUS_STEPS, 1), Next::Stalled, "the steps' cap");
    }

    #[test]
    fn the_log_is_bounded() {
        let mut r = PointerRouter::default();
        for i in 0..MAX_LOG_LINES + 44 {
            r.note(format!("line {i}"));
        }
        assert_eq!(r.log.len(), MAX_LOG_LINES);
        assert_eq!(r.log[0], "line 44");
        r.note("x".repeat(100_000));
        let last = r.log.last().expect("a line");
        assert!(last.ends_with("… (100000 bytes)"), "{last}");
        assert_eq!(last.chars().count(), MAX_LOG_CHARS + "… (100000 bytes)".chars().count());
        r.note("a\nb\u{1b}[2J".into());
        assert_eq!(r.log.last().map(String::as_str), Some("a\\nb\\u{1b}[2J"));
    }
}
