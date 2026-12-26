use super::text::TextObject;
use super::{Component, HudEnv};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::clip::Clip;
use crate::game::values::UiValues;

pub const ACTIVE: u16 = 0xEE;
pub const SHOW_SPONSOR: u16 = 0xEF;
pub const SPONSOR_IMAGE: u16 = 0xF0;
pub const HIDE_TO_AVOID_OVERLAP: u16 = 0xF1;
pub const SHOW_BUSY_ICON: u16 = 0x9C;
pub const REMAINING_TIME_STATE: u16 = 0x167;
pub const REMAINING_MS: u16 = 0x18F;
pub const IS_WIDESCREEN: u16 = 0x1C7;

const RED_MS: u32 = 120_000;
const YELLOW_MS: u32 = 300_000;
const WEEK_MS: u32 = 604_800_000;
const DAY_MS: u32 = 86_400_000;
const HOUR_MS: u32 = 3_600_000;
const MINUTE_MS: u32 = 60_000;
const SECOND_MS: u32 = 1000;

pub const BINDINGS: &[&str] = &[
    "db_hud_timer_container",
    "db_hud_timer_title",
    "db_hud_timer_sponsor_image_container",
    "db_hud_timer_sponsor_image",
    "db_hud_timer_label_left",
    "db_hud_timer_value_left",
    "db_hud_timer_value_left_holder",
    "db_hud_timer_label_right",
    "db_hud_timer_value_right",
    "db_hud_timer_value_right_holder",
    "db_hud_timer_event_over_label",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Band {
    Green = 0,
    Yellow = 1,
    Red = 2,
    Over = 3,
    None = 4,
}

pub struct EventTimer {
    container: Option<Clip>,
    left_holder: Option<Clip>,
    right_holder: Option<Clip>,
    sponsor_container: Option<Clip>,
    sponsor_image: Option<Clip>,
    title: TextObject,
    label_left: TextObject,
    value_left: TextObject,
    label_right: TextObject,
    value_right: TextObject,
    event_over: TextObject,
    active: bool,
    band: Band,
    left: i32,
    right: i32,
    bound: bool,
    shown: bool,
    animating: bool,
    busy_hidden: bool,
    overlap_hidden: bool,
    widescreen: bool,
    frame: i32,
    title_key: &'static str,
}

pub const TITLE: &str = "TXT_LE_RESULTS_TIME_LEFT";
pub const TITLE_302: &str = "TXT_H2H_EVENT_TIMER";

impl Default for EventTimer {
    fn default() -> Self {
        EventTimer {
            container: None,
            left_holder: None,
            right_holder: None,
            sponsor_container: None,
            sponsor_image: None,
            title: TextObject::default(),
            label_left: TextObject::default(),
            value_left: TextObject::default(),
            label_right: TextObject::default(),
            value_right: TextObject::default(),
            event_over: TextObject::default(),
            active: false,
            band: Band::None,
            left: -1,
            right: -1,
            bound: false,
            shown: false,
            animating: false,
            busy_hidden: false,
            overlap_hidden: false,
            widescreen: false,
            frame: 0,
            title_key: TITLE,
        }
    }
}

impl EventTimer {
    pub fn construct(values: &UiValues, head_to_head: bool) -> Self {
        let title_key = if head_to_head { TITLE_302 } else { TITLE };
        EventTimer { widescreen: values.bool(IS_WIDESCREEN), title_key, ..Self::default() }
    }

    // PORT(choice): the port's window can change the display's class while the game runs, and the event timer takes
    // the new class at once like the display's other readers; the console's provider read UI 0x1C7 once, at its
    // construction (0x826365B4), and its display never changed (`XGetVideoMode` once, 0x82FB57A0)
    pub fn set_widescreen(&mut self, cx: &mut Ctx, widescreen: bool) {
        self.widescreen = widescreen;
        if !widescreen || !(self.busy_hidden || self.overlap_hidden) {
            return;
        }
        (self.busy_hidden, self.overlap_hidden) = (false, false);
        if self.shown
            && let Some(c) = self.container.as_mut()
        {
            c.set_visible(cx, true);
        }
    }

    fn set(&mut self, name: &str, clip: Option<Clip>) {
        match name {
            "db_hud_timer_container" => self.container = clip,
            "db_hud_timer_title" => self.title.bind(clip),
            "db_hud_timer_sponsor_image_container" => self.sponsor_container = clip,
            "db_hud_timer_sponsor_image" => self.sponsor_image = clip,
            "db_hud_timer_label_left" => self.label_left.bind(clip),
            "db_hud_timer_value_left" => self.value_left.bind(clip),
            "db_hud_timer_value_left_holder" => self.left_holder = clip,
            "db_hud_timer_label_right" => self.label_right.bind(clip),
            "db_hud_timer_value_right" => self.value_right.bind(clip),
            "db_hud_timer_value_right_holder" => self.right_holder = clip,
            "db_hud_timer_event_over_label" => self.event_over.bind(clip),
            _ => {}
        }
    }

    fn read_frame(&mut self, cx: &mut Ctx) {
        if let Some(c) = self.container.as_mut() {
            self.frame = c.current_frame(cx);
        }
    }

    fn show(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        if !self.bound || self.animating {
            return;
        }
        let title = env.loc.text(self.title_key);
        self.title.write(cx, &title);
        if let Some(c) = self.container.as_mut() {
            c.goto_label(cx, "Intro", false);
        }
        self.animating = true;
        self.read_frame(cx);
        if let Some(c) = self.container.as_mut() {
            c.set_visible(cx, true);
        }
        self.shown = true;
    }

    fn hide(&mut self, cx: &mut Ctx) {
        if !self.bound || self.animating {
            return;
        }
        self.read_frame(cx);
        if let Some(c) = self.container.as_mut() {
            c.set_visible(cx, false);
        }
        self.shown = false;
    }
}

impl EventTimer {
    fn band_labels(&mut self, cx: &mut Ctx, container: &str, holders: &str) {
        if let Some(c) = self.container.as_mut() {
            c.goto_label(cx, container, false);
        }
        for h in [self.left_holder.as_mut(), self.right_holder.as_mut()].into_iter().flatten() {
            h.goto_label(cx, holders, true);
        }
    }

    fn countdown(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        let ms = env.values.int(REMAINING_MS) as u32;
        let state = env.values.int(REMAINING_TIME_STATE);
        if ms == 0 || state == 4 {
            let key = if state == 4 { "TXT_LIVEEVENT_EVENT_WAITING_TO_START" } else { "TXT_LIVEEVENT_EVENT_OVER" };
            let text = env.loc.text(key);
            self.event_over.write(cx, &text);
            if self.band != Band::Over {
                self.band = Band::Over;
                self.band_labels(cx, "eventOver", "over");
                self.animating = true;
            }
        } else {
            let (band, container, holders) = if ms <= RED_MS {
                (Band::Red, "red", "red")
            } else if ms <= YELLOW_MS {
                (Band::Yellow, "yellow", "yellow")
            } else {
                (Band::Green, "Idle", "green")
            };
            if self.band != band {
                self.band = band;
                self.band_labels(cx, container, holders);
                self.animating = false;
            }
        }
        let weeks = ms / WEEK_MS;
        let rest = ms - weeks * WEEK_MS;
        let days = rest / DAY_MS;
        let rest = rest - days * DAY_MS;
        let hours = rest / HOUR_MS;
        let rest = rest - hours * HOUR_MS;
        let minutes = rest / MINUTE_MS;
        let seconds = (rest - minutes * MINUTE_MS) / SECOND_MS;
        let (left, right, keys) = if weeks > 0 {
            (weeks, days, ("TXT_LE_RESULTS_TIME_W_SHORT", "TXT_LE_RESULTS_TIME_D_SHORT"))
        } else if days > 0 {
            (days, hours, ("TXT_LE_RESULTS_TIME_D_SHORT", "TXT_LE_RESULTS_TIME_H_SHORT"))
        } else if hours > 0 {
            (hours, minutes, ("TXT_LE_RESULTS_TIME_H_SHORT", "TXT_LE_RESULTS_TIME_M_SHORT"))
        } else {
            (minutes, seconds, ("TXT_LE_RESULTS_TIME_M_SHORT", "TXT_LE_RESULTS_TIME_S_SHORT"))
        };
        let (label_left, label_right) = (env.loc.text(keys.0), env.loc.text(keys.1));
        self.label_left.write(cx, &label_left);
        self.label_right.write(cx, &label_right);
        let (left, right) = (left as i32, right as i32);
        self.value_left.write(cx, &format!("{left:02}"));
        self.value_right.write(cx, &format!("{right:02}"));
        (self.left, self.right) = (left, right);
        self.read_frame(cx);
    }

    fn sponsor(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        let url = env.values.str(SPONSOR_IMAGE).to_string();
        let show = env.values.bool(SHOW_SPONSOR) && !url.is_empty();
        if let Some(c) = self.sponsor_container.as_mut() {
            c.set_visible(cx, show);
        }
        if let Some(c) = self.sponsor_image.as_mut() {
            c.invoke(cx, "LoadImage", &[Value::str(&url)]);
        }
    }

    fn toggle(&mut self, cx: &mut Ctx, values: &UiValues, id: u16, hidden: bool) -> bool {
        let to = if !hidden && values.bool(id) && values.is_dirty(id) {
            true
        } else if hidden && !values.bool(id) {
            false
        } else {
            return hidden;
        };
        if let Some(c) = self.container.as_mut() {
            c.set_visible(cx, !to);
        }
        to
    }

    fn step(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        self.active = env.values.bool(ACTIVE);
        if self.active {
            if !self.shown {
                self.show(cx, env);
            }
        } else if self.shown {
            self.hide(cx);
        }
        if !self.active {
            self.band = Band::None;
            return;
        }
        self.countdown(cx, env);
        self.sponsor(cx, env);
        if self.widescreen {
            return;
        }
        self.busy_hidden = self.toggle(cx, env.values, SHOW_BUSY_ICON, self.busy_hidden);
        self.overlap_hidden = self.toggle(cx, env.values, HIDE_TO_AVOID_OVERLAP, self.overlap_hidden);
    }
}

impl Component for EventTimer {
    fn bindings(&self) -> &'static [&'static str] {
        BINDINGS
    }

    fn bind(&mut self, _cx: &mut Ctx, _env: &mut HudEnv, name: &str, clip: Clip) {
        self.set(name, Some(clip));
        self.bound = true;
    }

    fn unbind(&mut self, name: &str) {
        self.set(name, None);
        (self.bound, self.shown, self.animating) = (false, false, false);
    }

    fn update(&mut self, cx: &mut Ctx, env: &mut HudEnv, _dt: f64) {
        if !self.bound {
            return;
        }
        if self.animating
            && let Some(c) = self.container.as_mut()
        {
            let f = c.current_frame(cx);
            self.animating = f != std::mem::replace(&mut self.frame, f);
        }
        self.step(cx, env);
    }

    fn view_gone(&mut self) {
        *self = EventTimer { widescreen: self.widescreen, title_key: self.title_key, ..Self::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::hud::with_hud;

    const PLACES: [&str; 11] = [
        "container",
        "title",
        "sponsor",
        "picture",
        "label_left",
        "value_left",
        "left_holder",
        "label_right",
        "value_right",
        "right_holder",
        "over",
    ];

    fn bound(cx: &mut Ctx, env: &mut HudEnv, t: &mut EventTimer) {
        for (name, place) in BINDINGS.iter().zip(PLACES) {
            let c = Clip::resolve(cx, &format!("_level0.{place}")).expect("placed");
            t.bind(cx, env, name, c);
        }
    }

    fn text(cx: &mut Ctx, place: &str) -> String {
        Clip::resolve(cx, &format!("_level0.{place}")).expect("placed").text(cx)
    }

    fn visible(cx: &mut Ctx, place: &str) -> bool {
        Clip::resolve(cx, &format!("_level0.{place}")).expect("placed").visible(cx)
    }

    #[test]
    fn a_widescreen_window_shows_a_timer_the_busy_icon_hid() {
        with_hud(&PLACES, |cx, env| {
            let mut t = EventTimer::construct(env.values, false);
            bound(cx, env, &mut t);
            env.values.set_bool(ACTIVE, true);
            env.values.set_int(REMAINING_MS, 400_000);
            t.update(cx, env, 1.0 / 30.0);
            env.values.set_bool(SHOW_BUSY_ICON, true);
            t.update(cx, env, 1.0 / 30.0);
            assert!(t.busy_hidden && !visible(cx, "container"));
            t.set_widescreen(cx, true);
            assert!(!t.busy_hidden && visible(cx, "container"));
            t.update(cx, env, 1.0 / 30.0);
            assert!(visible(cx, "container"), "widescreen: no toggle");
            t.set_widescreen(cx, false);
            t.update(cx, env, 1.0 / 30.0);
            assert!(t.busy_hidden && !visible(cx, "container"), "4:3 again: the busy icon (still changed) hides it");
        });
    }

    #[test]
    fn the_3_02_timer_shows_the_head_to_head_title() {
        with_hud(&PLACES, |cx, env| {
            let mut t = EventTimer::construct(env.values, true);
            bound(cx, env, &mut t);
            env.values.set_bool(ACTIVE, true);
            env.values.set_int(REMAINING_MS, 90 * SECOND_MS as i32);
            t.update(cx, env, 1.0 / 30.0);
            assert_eq!(text(cx, "title"), "TXT_H2H_EVENT_TIMER");
            assert_eq!((text(cx, "value_left"), text(cx, "value_right")), ("01".into(), "30".into()));
            assert_eq!(t.band, Band::Red);
            t.view_gone();
            assert_eq!(t.title_key, TITLE_302);
        });
    }

    #[test]
    fn the_timer_shows_the_two_largest_units_and_its_band() {
        with_hud(&PLACES, |cx, env| {
            let mut t = EventTimer::construct(env.values, false);
            bound(cx, env, &mut t);
            env.values.set_bool(ACTIVE, true);
            env.values.set_int(REMAINING_MS, 3 * DAY_MS as i32 + 4 * HOUR_MS as i32 + 59 * MINUTE_MS as i32);
            t.update(cx, env, 1.0 / 30.0);
            assert!(t.shown && visible(cx, "container"));
            assert_eq!(text(cx, "title"), "TXT_LE_RESULTS_TIME_LEFT");
            assert_eq!((text(cx, "value_left"), text(cx, "value_right")), ("03".into(), "04".into()));
            assert_eq!(text(cx, "label_left"), "TXT_LE_RESULTS_TIME_D_SHORT");
            assert_eq!(text(cx, "label_right"), "TXT_LE_RESULTS_TIME_H_SHORT");
            assert_eq!(t.band, Band::Green);
            env.values.set_int(REMAINING_MS, 2 * WEEK_MS as i32 + DAY_MS as i32);
            t.update(cx, env, 1.0 / 30.0);
            assert_eq!((text(cx, "value_left"), text(cx, "value_right")), ("02".into(), "01".into()));
            assert_eq!(text(cx, "label_left"), "TXT_LE_RESULTS_TIME_W_SHORT");
            env.values.set_int(REMAINING_MS, 300_000);
            t.update(cx, env, 1.0 / 30.0);
            assert_eq!(t.band, Band::Yellow, "at most 5 min");
            env.values.set_int(REMAINING_MS, 90_500);
            t.update(cx, env, 1.0 / 30.0);
            assert_eq!(t.band, Band::Red, "at most 2 min");
            assert_eq!((text(cx, "value_left"), text(cx, "value_right")), ("01".into(), "30".into()));
            assert_eq!(text(cx, "label_right"), "TXT_LE_RESULTS_TIME_S_SHORT");
            env.values.set_int(REMAINING_MS, 0);
            t.update(cx, env, 1.0 / 30.0);
            assert_eq!(t.band, Band::Over);
            assert_eq!(text(cx, "over"), "TXT_LIVEEVENT_EVENT_OVER");
            assert_eq!((text(cx, "value_left"), text(cx, "value_right")), ("00".into(), "00".into()));
            env.values.set_int(REMAINING_TIME_STATE, 4);
            env.values.set_int(REMAINING_MS, 600_000);
            t.update(cx, env, 1.0 / 30.0);
            assert_eq!(text(cx, "over"), "TXT_LIVEEVENT_EVENT_WAITING_TO_START", "state 4: not started, time or not");
            assert_eq!(t.band, Band::Over);
        });
    }

    #[test]
    fn the_timer_hides_when_inactive_and_forgets_its_band() {
        with_hud(&PLACES, |cx, env| {
            let mut t = EventTimer::construct(env.values, false);
            env.values.set_bool(ACTIVE, true);
            env.values.set_int(REMAINING_MS, 400_000);
            t.update(cx, env, 1.0 / 30.0);
            assert!(!t.shown && t.band == Band::None, "unbound: nothing");
            bound(cx, env, &mut t);
            t.update(cx, env, 1.0 / 30.0);
            assert!(t.shown && !t.animating && t.band == Band::Green);
            env.values.set_bool(ACTIVE, false);
            t.update(cx, env, 1.0 / 30.0);
            assert!(!t.shown && !visible(cx, "container"));
            assert_eq!(t.band, Band::None);
            t.unbind("db_hud_timer_title");
            env.values.set_bool(ACTIVE, true);
            t.update(cx, env, 1.0 / 30.0);
            assert!(!t.shown, "an unbind clears +0x94: nothing runs until the next bind");
        });
    }

    #[test]
    fn the_sponsor_shows_only_with_a_picture() {
        with_hud(&PLACES, |cx, env| {
            let mut t = EventTimer::construct(env.values, false);
            bound(cx, env, &mut t);
            env.values.set_bool(ACTIVE, true);
            env.values.set_int(REMAINING_MS, 400_000);
            env.values.set_bool(SHOW_SPONSOR, true);
            t.update(cx, env, 1.0 / 30.0);
            assert!(!visible(cx, "sponsor"), "no picture: hidden");
            env.values.set_str(SPONSOR_IMAGE, "img://sponsor.dds");
            t.update(cx, env, 1.0 / 30.0);
            assert!(visible(cx, "sponsor"));
            env.values.set_bool(SHOW_SPONSOR, false);
            t.update(cx, env, 1.0 / 30.0);
            assert!(!visible(cx, "sponsor"));
        });
    }

    #[test]
    fn the_busy_icon_hides_the_timer_on_a_4_3_display_only() {
        with_hud(&PLACES, |cx, env| {
            for wide in [false, true] {
                env.values.set_bool(IS_WIDESCREEN, wide);
                let mut t = EventTimer::construct(env.values, false);
                bound(cx, env, &mut t);
                env.values.set_bool(ACTIVE, true);
                env.values.set_int(REMAINING_MS, 400_000);
                env.values.set_bool(SHOW_BUSY_ICON, false);
                t.update(cx, env, 1.0 / 30.0);
                assert!(visible(cx, "container"));
                env.values.set_bool(SHOW_BUSY_ICON, true);
                t.update(cx, env, 1.0 / 30.0);
                assert_eq!(visible(cx, "container"), wide, "widescreen {wide}");
                env.values.clear_dirty();
                env.values.set_bool(SHOW_BUSY_ICON, false);
                env.values.clear_dirty();
                t.update(cx, env, 1.0 / 30.0);
                assert!(visible(cx, "container"), "shown again once false (widescreen {wide})");
                t.unbind("db_hud_timer_container");
            }
        });
    }
}
