use super::*;
use crate::game::fe::menus::boot::ATTRACT_MOVIE;
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

const STEP: f64 = 1.0 / 30.0;
const CONTROLLER: u16 = 0x229;

struct Boot {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
}

impl Boot {
    fn new(port_layer: bool) -> Self {
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        fe.boot = boot::BootFlow::of(false);
        fe.ava.intro.on = port_layer;
        let mut b = Boot { fe, values: UiValues::new(), loc: Localization::empty(Language::English), nav: Vec::new() };
        boot::set_launch_data(&mut b.values, true);
        b.call(boot::activate);
        assert!(!b.fe.boot.attract_off && b.fe.boot.handle_input, "the start screen listens");
        b
    }

    fn call<R>(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> R {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        let ridernet = &mut crate::game::ridernet::NoRiderNet::default();
        f(
            &mut self.fe,
            &mut FeEnv {
                values,
                loc,
                nav_events,
                nav_idle: true,
                ridernet,
                live_events: (&mut Default::default(), 0),
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        )
    }

    fn step(&mut self, menu_up: bool) {
        self.fe.time += STEP;
        self.call(|fe, env| {
            boot::update(fe, env, STEP);
            update(fe, env, STEP, menu_up);
        });
    }

    fn attract_asked(&self) -> bool {
        self.fe.log.iter().any(|l| l.contains(&format!("FLOW_PlayMovie {ATTRACT_MOVIE}")))
    }

    fn started(&self) -> bool {
        boot::flow_started(&self.values)
    }

    fn until_started(&mut self, max: usize) -> f64 {
        for n in 1..=max {
            self.step(false);
            if self.started() {
                return n as f64 * STEP;
            }
        }
        panic!("no start within {max} updates: {:?}", self.fe.log);
    }
}

#[test]
fn the_intro_starts_the_boot_flow_at_one_and_a_half_seconds() {
    let mut b = Boot::new(true);
    b.step(false);
    assert_eq!(b.fe.ava.intro.phase(), Phase::Playing);
    assert!(b.fe.ava.intro.covers() && b.fe.ava.intro.holds_music() && b.fe.ava.intro.holds_start());
    assert_eq!(b.fe.ava.intro.alpha(), 1.0);
    let at = b.until_started(90) + STEP;
    assert!((at - AUTO_START_S).abs() <= STEP + 1e-9, "started {at:.3} s into the intro");
    assert_eq!(b.values.int(CONTROLLER), i32::from(crate::game::input::KEYBOARD_DEVICE));
    assert_eq!(b.fe.ava.intro.phase(), Phase::Started);
    assert!(b.fe.ava.intro.holds_music() && b.fe.ava.intro.covers());
    let mut t = at;
    while b.fe.ava.intro.holds_music() {
        b.step(false);
        t += STEP;
        assert!(t < MUSIC_S + 1.0, "the music held on");
    }
    assert!((t - MUSIC_S).abs() <= STEP + 1e-9, "the music let go {t:.3} s into the intro");
    for _ in 0..(40.0 / STEP) as usize {
        b.step(false);
    }
    assert!(!b.attract_asked(), "no attract movie: {:?}", b.fe.log);
    assert!(b.fe.log.iter().any(|l| l.contains("the Project Avalanche intro starts the boot flow")));
}

#[test]
fn the_pictures_clock_decides_and_a_lagging_one_is_not_waited_for() {
    let mut b = Boot::new(true);
    b.step(false);
    let mut fe_time = STEP;
    while !b.started() {
        b.fe.ava.intro.player_time((fe_time - 0.5).max(0.0));
        b.step(false);
        fe_time += STEP;
        assert!(fe_time < 3.0, "no start");
    }
    assert!((fe_time - (AUTO_START_S + 0.5)).abs() <= 2.0 * STEP, "started at {fe_time:.3} s of the front end's clock");

    let mut b = Boot::new(true);
    b.step(false);
    b.fe.ava.intro.player_time(0.2);
    let at = b.until_started(150) + STEP;
    assert!((at - (AUTO_START_S + PLAYER_LAG_S)).abs() <= STEP + 1e-9, "started at {at:.3} s");
    assert!(b.fe.log.iter().any(|l| l.contains("lags")));
}

#[test]
fn the_music_and_the_hand_over_go_by_the_pictures_clock() {
    let mut b = Boot::new(true);
    let mut fe_time = 0.0;
    let mut released = None;
    while b.fe.ava.intro.phase() != Phase::Fading(0.0) {
        b.fe.ava.intro.player_time((fe_time - 0.2f64).max(0.0));
        b.step(true);
        fe_time += STEP;
        if released.is_none() && b.started() && !b.fe.ava.intro.holds_music() {
            released = Some(fe_time);
        }
        assert!(fe_time < MIN_SHOWN_S + 1.0, "no hand-over");
    }
    let released = released.expect("the music let go");
    assert!((released - (MUSIC_S + 0.2)).abs() <= 2.0 * STEP, "the music let go at {released:.3} s");
    assert!((fe_time - (MIN_SHOWN_S + 0.2)).abs() <= 2.0 * STEP, "the hand-over at {fe_time:.3} s");
}

#[test]
fn a_failed_picture_starts_at_once() {
    let mut b = Boot::new(true);
    b.step(false);
    b.fe.ava.intro.player_failed("no decoder");
    b.fe.ava.intro.player_failed("a second reason is not kept");
    b.step(false);
    assert!(b.started() && b.fe.ava.intro.phase() == Phase::Started);
    assert!(!b.fe.ava.intro.holds_music());
    assert!(b.fe.log.iter().any(|l| l.contains("does not play (no decoder)")));
    b.step(true);
    assert_eq!(b.fe.ava.intro.phase(), Phase::Fading(0.0));
}

#[test]
fn the_hand_over_waits_for_the_menu_and_five_seconds() {
    let mut b = Boot::new(true);
    for _ in 0..15 {
        b.step(false);
    }
    b.call(|fe, env| fe.action(env, "bootflow", "A_BootStart", &ActionParam::number(1.0)));
    b.step(false);
    assert_eq!(b.fe.ava.intro.phase(), Phase::Started);
    assert_eq!(b.values.int(CONTROLLER), 1, "the press's pad");
    let mut t = 16.0 * STEP;
    while b.fe.ava.intro.phase() == Phase::Started {
        b.step(true);
        t += STEP;
        assert!(t < MIN_SHOWN_S + 0.5, "no hand-over");
    }
    assert!((t - MIN_SHOWN_S).abs() <= STEP + 1e-9, "the hand-over at {t:.3} s");
    let mut alphas = vec![b.fe.ava.intro.alpha()];
    while b.fe.ava.intro.phase() != Phase::Done {
        b.step(true);
        alphas.push(b.fe.ava.intro.alpha());
    }
    assert!(alphas.windows(2).all(|w| w[1] <= w[0]) && alphas[0] == 1.0, "{alphas:?}");
    assert_eq!(alphas.len(), (FADE_S / STEP).round() as usize + 1, "{alphas:?}");
    assert!(!b.fe.ava.intro.covers() && !b.fe.ava.intro.holds_start() && b.fe.ava.intro.alpha() == 0.0);
}

#[test]
fn without_a_menu_the_intro_gives_way_after_its_wait() {
    let mut b = Boot::new(true);
    b.until_started(90);
    let mut waited = 0.0;
    while b.fe.ava.intro.phase() == Phase::Started {
        b.step(false);
        waited += STEP;
        assert!(waited < MENU_WAIT_S + 1.0, "it never gave way");
    }
    assert!((waited - MENU_WAIT_S).abs() <= STEP + 1e-9, "gave way after {waited:.3} s");
}

#[test]
fn a_flow_started_before_the_intro_means_none() {
    let b = Boot::new(true);
    assert_eq!(b.fe.ava.intro.phase(), Phase::Playing, "begun at the activation");
    let mut b = Boot::new(false);
    b.fe.ava.intro.on = true;
    b.call(|fe, env| fe.action(env, "bootflow", "A_BootStart", &ActionParam::number(0.0)));
    b.step(false);
    assert_eq!(b.fe.ava.intro.phase(), Phase::Done);
    assert!(!b.fe.ava.intro.covers());
}

#[test]
fn without_the_port_layer_the_start_screen_waits() {
    let mut b = Boot::new(false);
    for _ in 0..(31.0 / STEP) as usize {
        b.step(true);
    }
    assert!(!b.started() && !b.fe.ava.intro.covers() && b.fe.ava.intro.phase() == Phase::Waiting);
    assert!(b.attract_asked(), "{:?}", b.fe.log);
}

#[test]
fn the_hidden_prompt_is_not_heard() {
    let mut b = Boot::new(true);
    b.step(false);
    assert_eq!(b.fe.ava.intro.phase(), Phase::Playing);
    b.fe.play_sound(PRESS_START_SHOW);
    b.fe.play_sound(48);
    assert_eq!(std::mem::take(&mut b.fe.ui_sounds), vec![48]);
    b.until_started(90);
    b.fe.play_sound(PRESS_START_SHOW);
    assert_eq!(std::mem::take(&mut b.fe.ui_sounds), vec![PRESS_START_SHOW]);

    let mut b = Boot::new(false);
    b.step(false);
    b.fe.play_sound(PRESS_START_SHOW);
    assert_eq!(b.fe.ui_sounds, vec![PRESS_START_SHOW]);
}

#[test]
fn the_menus_sound_waits_for_the_hand_over() {
    let mut b = Boot::new(true);
    b.step(false);
    b.fe.play_sound(MENU_READY);
    assert_eq!(std::mem::take(&mut b.fe.ui_sounds), vec![MENU_READY], "before the start");
    b.until_started(90);
    b.fe.play_sound(MENU_READY);
    b.fe.play_sound(48);
    assert_eq!(std::mem::take(&mut b.fe.ui_sounds), vec![48], "held under the intro");
    while b.fe.ava.intro.phase() == Phase::Started {
        assert!(b.fe.ui_sounds.is_empty(), "played before the hand-over");
        b.step(true);
    }
    assert!(matches!(b.fe.ava.intro.phase(), Phase::Fading(_)));
    assert_eq!(std::mem::take(&mut b.fe.ui_sounds), vec![MENU_READY], "at the hand-over");
    while b.fe.ava.intro.phase() != Phase::Done {
        b.step(true);
    }
    assert!(b.fe.ui_sounds.is_empty(), "once");
    b.fe.play_sound(MENU_READY);
    assert_eq!(std::mem::take(&mut b.fe.ui_sounds), vec![MENU_READY], "after the intro");

    let mut b = Boot::new(false);
    b.step(false);
    b.fe.play_sound(MENU_READY);
    assert_eq!(b.fe.ui_sounds, vec![MENU_READY]);
}
