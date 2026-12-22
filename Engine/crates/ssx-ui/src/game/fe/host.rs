use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::super::GameUi;
use super::super::input::{Button, SCRIPT_DEVICE};
use super::super::ride::{RideDriver, RideOptions};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Press(Button),
    Hold(Button, bool),
    SkipMovie,
    Shot(String),
    Nav(String),
    Stick(f32, f32),
    TutorialPopup(String),
    Pad(bool),
    Focus(bool),
    Text(String),
    TextKey(super::ava::keyboard::TextInput),
    Chat(bool),
    PointerMove(f32, f32),
    WindowMove(f32, f32),
    Click(crate::game::pointer::MouseButton),
    PointerHold(crate::game::pointer::MouseButton, bool),
    Wheel(i32),
    /// The window's own mouse, as the real one's (`wclick`, `wrclick`, `wwheel:N`, after a `wmove`).
    WindowClick(crate::game::pointer::MouseButton),
    WindowWheel(i32),
    Display(crate::game::display_class::DisplayClass),
    Input {
        id: String,
        down: bool,
    },
    /// `+<seconds>:<step>`: the step runs that long after the one before it, once the menus have settled.
    After(f64, Box<Step>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
}

pub fn axis_input(id: &str) -> Option<Result<(PadAxis, f32)>> {
    let (name, value) = id.split_once('/').map_or((id, None), |(n, v)| (n, Some(v)));
    let axis = match name {
        "pad:lx" => PadAxis::LeftX,
        "pad:ly" => PadAxis::LeftY,
        "pad:rx" => PadAxis::RightX,
        "pad:ry" => PadAxis::RightY,
        _ => return None,
    };
    let Some(v) = value else { return Some(Ok((axis, 0.0))) };
    let v = match v.parse::<f32>() {
        Ok(v) if v.is_finite() && (-1.0..=1.0).contains(&v) => v,
        Ok(_) => return Some(Err(anyhow::anyhow!("{name}'s value {v:?} is not a finite number in -1…1"))),
        Err(_) => return Some(Err(anyhow::anyhow!("{name}'s value {v:?} is no number"))),
    };
    Some(Ok((axis, v)))
}

fn input_id(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_:".contains(&b))
}

const MAX_POINTER_COORD: f32 = 16_384.0;

fn pointer_point(x: &str, y: &str) -> Result<(f32, f32)> {
    let p = |v: &str| -> Result<f32> {
        let n: f32 = v.trim().parse().with_context(|| format!("pointer coordinate {v:?}"))?;
        anyhow::ensure!(n.is_finite() && n.abs() <= MAX_POINTER_COORD, "pointer coordinate {v:?} out of range");
        Ok(n)
    };
    Ok((p(x)?, p(y)?))
}

fn script_button(w: &str) -> Option<Button> {
    Some(match w {
        "start" => Button::Start,
        "a" => Button::DigitalOne,
        "b" => Button::DigitalTwo,
        "x" => Button::DigitalFour,
        "y" => Button::DigitalThree,
        "up" => Button::DpadUp,
        "down" => Button::DpadDown,
        "left" => Button::DpadLeft,
        "right" => Button::DpadRight,
        "lb" => Button::LeftBumper,
        "rb" => Button::RightBumper,
        "lt" => Button::LeftTrigger,
        "rt" => Button::RightTrigger,
        "back" => Button::Select,
        "rs" => Button::Ras,
        _ => return None,
    })
}

pub fn parse_script(s: &str) -> Result<Vec<(f64, Step)>> {
    let mut out = Vec::new();
    let mut pieces = s.split(',').map(str::trim).filter(|x| !x.is_empty());
    let mut n = 0usize;
    let mut last_t = 0.0f64;
    while let Some(item) = pieces.next() {
        n += 1;
        let (t, what) = item.split_once(':').with_context(|| format!("script item {item:?}: <seconds>:<step>"))?;
        // PORT(choice): test switch, no game behaviour: `+0.2:a` presses A 0.2 s after the step before, once the menus
        // are idle (no movie, the UI manager reading the pad, no nav event in flight, the globe still, nothing saving), so a walk goes as fast as the
        // menus allow instead of waiting out fixed times.
        if let Some(gap) = t.strip_prefix('+') {
            let gap: f64 = gap.parse().with_context(|| format!("script time {t:?}"))?;
            anyhow::ensure!(gap.is_finite() && gap >= 0.0, "script time {t:?}: a gap of 0 s or more");
            let mut inner = parse_script(&format!("0:{what}"))?;
            anyhow::ensure!(inner.len() == 1, "script item {item:?}: one step after a + time");
            out.push((last_t, Step::After(gap, Box::new(inner.remove(0).1))));
            continue;
        }
        if let Some(x) = what.strip_prefix("move:").or_else(|| what.strip_prefix("wmove:")) {
            let t: f64 = t.parse().with_context(|| format!("script time {t:?}"))?;
            let y = pieces.next().with_context(|| format!("script step {what:?}: <x>,<y>"))?;
            let (x, y) = pointer_point(x, y)?;
            out.push((t, if what.starts_with('w') { Step::WindowMove(x, y) } else { Step::PointerMove(x, y) }));
            last_t = t;
            continue;
        }
        let t: f64 = t.parse().with_context(|| format!("script time {t:?}"))?;
        last_t = t;
        let step = if let Some(b) = script_button(what) {
            Step::Press(b)
        } else {
            match what {
                w if w.starts_with("hold=") || w.starts_with("lift=") => {
                    let b = script_button(&w[5..]).with_context(|| format!("script step {w:?}: hold=<button>"))?;
                    Step::Hold(b, w.starts_with("hold="))
                }
                "skip" => Step::SkipMovie,
                "pad_off" => Step::Pad(false),
                "pad_on" => Step::Pad(true),
                "focus_off" => Step::Focus(false),
                "focus_on" => Step::Focus(true),
                "chat" => Step::Chat(false),
                "quickchat" => Step::Chat(true),
                "click" => Step::Click(crate::game::pointer::MouseButton::Left),
                "rclick" => Step::Click(crate::game::pointer::MouseButton::Right),
                "wclick" => Step::WindowClick(crate::game::pointer::MouseButton::Left),
                "wrclick" => Step::WindowClick(crate::game::pointer::MouseButton::Right),
                w if w.starts_with("wwheel:") => {
                    let n: i32 = w[7..].parse().with_context(|| format!("script step {w:?}: wwheel:<notches>"))?;
                    anyhow::ensure!((-64..=64).contains(&n), "script step {w:?}: at most 64 notches");
                    Step::WindowWheel(n)
                }
                w if w.starts_with("mhold=") || w.starts_with("mlift=") => {
                    use crate::game::pointer::MouseButton as M;
                    let b = match &w[6..] {
                        "left" => M::Left,
                        "right" => M::Right,
                        "middle" => M::Middle,
                        _ => anyhow::bail!("script step {w:?}: mhold=<left|right|middle> or mlift=<…>"),
                    };
                    Step::PointerHold(b, w.starts_with("mhold="))
                }
                w if w.starts_with("wheel:") => {
                    let n: i32 = w[6..].parse().with_context(|| format!("script step {w:?}: wheel:<notches>"))?;
                    anyhow::ensure!((-64..=64).contains(&n), "script step {w:?}: at most 64 notches");
                    Step::Wheel(n)
                }
                w if w.starts_with("shot=") => Step::Shot(w[5..].to_string()),
                w if w.starts_with("nav=") => Step::Nav(w[4..].to_string()),
                w if w.starts_with("popup=") => Step::TutorialPopup(w[6..].to_string()),
                w if w.starts_with("text=") => Step::Text(w[5..].to_string()),
                w if w.starts_with("key=") => {
                    use super::ava::keyboard::TextInput as T;
                    Step::TextKey(match &w[4..] {
                        "backspace" => T::Backspace,
                        "delete" => T::Delete,
                        "left" => T::Left,
                        "right" => T::Right,
                        "home" => T::Home,
                        "end" => T::End,
                        "enter" => T::Enter,
                        "escape" => T::Escape,
                        k => anyhow::bail!(
                            "script step key={k}: backspace, delete, left, right, home, end, enter, escape"
                        ),
                    })
                }
                w if w.starts_with("down=") || w.starts_with("up=") => {
                    let (down, id) = match w.split_once('=') {
                        Some(("down", id)) => (true, id),
                        Some((_, id)) => (false, id),
                        None => anyhow::bail!("script step {w:?}"),
                    };
                    match axis_input(id) {
                        Some(a) => {
                            let at = || format!("script item {n} ({item:?})");
                            a.with_context(at)?;
                            anyhow::ensure!(
                                down == id.contains('/'),
                                "{}: a stick's down= takes its value (pad:lx/0.5), its up= the axis alone (pad:lx)",
                                at()
                            );
                        }
                        None => anyhow::ensure!(
                            input_id(id),
                            "script step {w:?}: a key id of the game's key table (num_7, pad:ls, …)"
                        ),
                    }
                    Step::Input { id: id.to_string(), down }
                }
                w if w.starts_with("display=") => Step::Display(crate::game::display_class::DisplayClass {
                    widescreen: match &w[8..] {
                        "wide" => true,
                        "4x3" => false,
                        d => anyhow::bail!("script step display={d}: 4x3 or wide"),
                    },
                }),
                w if w.starts_with("stick=") => {
                    let (x, y) = w[6..].split_once('/').with_context(|| format!("script step {w:?}: stick=<x>/<y>"))?;
                    Step::Stick(x.parse()?, y.parse()?)
                }
                w => anyhow::bail!("script step {w:?}"),
            }
        };
        out.push((t, step));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(out)
}

/// The menus take a scripted press: no movie, the UI manager's reader on, the nav and the globe idle, nothing saving.
pub fn menus_settled(ui: &GameUi) -> bool {
    let Some(fe) = ui.fe.as_ref() else { return false };
    fe.movie.is_none()
        && fe.reader_reads()
        && ui.nav.idle()
        && !fe.savemgr.busy()
        && !fe.globe_scene.as_ref().is_some_and(|s| s.entity_busy())
}

pub fn script_interrupt(ui: &mut GameUi, step: &Step) {
    match *step {
        Step::Pad(on) => ui.fe_call(|fe, env| super::pads::connection(fe, env, usize::from(SCRIPT_DEVICE), on)),
        Step::Focus(on) => ui.fe_call(|fe, env| super::pads::system_ui(fe, env, !on)),
        _ => {}
    }
}

pub fn demo_profile(big_root: &Path, which: &str) -> Result<ssx_assets::career::Profile> {
    use ssx_assets::career::profile::EventOutcome;
    let career = ssx_assets::career::CareerDb::load(big_root)?;
    let rules = career.rules();
    let mut p = ssx_assets::career::Profile::new();
    match which {
        "new" => {}
        "tutorials" => {
            let _ = ssx_assets::career::new_game::run_new_game(&mut p, &rules, |p, d| {
                let _ = p.apply_result(&rules, &EventOutcome { event: d, ..Default::default() });
            });
            let gen1 = ssx_formats::attrib::fnv1(b"chapter_2_drop_gen_1");
            let _ = p.apply_result(&rules, &EventOutcome { event: gen1, ..Default::default() });
        }
        w => anyhow::bail!("profile {w:?}: new or tutorials"),
    }
    Ok(p)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Menus,
    Loading(f64),
    Riding,
    Results(f64),
}

pub struct Host {
    pub big_root: PathBuf,
    pub script: Vec<(f64, Step)>,
    pub time: f64,
    pub phase: Phase,
    pub ride: Option<RideDriver>,
    pub steps_per_frame: usize,
    pub loading_seconds: f64,
    reported: bool,
    pub external_movies: bool,
    pub external_pause: bool,
    pub movie_cap: f64,
    movie_left: Option<(String, f64, f64)>,
    movie_played: f64,
    pub viewer_movie_frame: Option<i32>,
    pointer_release: Vec<crate::game::pointer::MouseButton>,
    pub window_moves: Vec<(f32, f32)>,
    pub window_clicks: Vec<crate::game::pointer::MouseButton>,
    pub window_wheel: i32,
    pub displays: Vec<crate::game::display_class::DisplayClass>,
    pub inputs: Vec<(String, bool)>,
    pub script_pointer: bool,
    pub script_pad: bool,
    pub paused: bool,
    pub log: Vec<String>,
    pub ride_win: Option<f32>,
    ride_rows: Vec<u32>,
    pub exit_asked: bool,
    settled_since: Option<f64>,
    last_step_at: f64,
    stat_names: Option<std::sync::Arc<std::collections::BTreeMap<u32, String>>>,
}

pub fn ghost_values(big_root: &Path, drop: u32) -> Vec<u32> {
    let text = ssx_assets::content::data::events::ghost_db_text(big_root).unwrap_or_default();
    ssx_physics::event::parse_ghost_db(&text)
        .into_iter()
        .filter(|(id, _)| *id == drop)
        .map(|(_, r)| r.value())
        .collect()
}

pub fn forced_win(event: &ssx_physics::event::EventManager, rows: &[u32]) -> ssx_physics::event::EventResult {
    let t = event.setup.event_type;
    let clock_ms = event.clock.ms();
    let race = t.is_some_and(|t| t.is_race());
    let trick = t.is_some_and(|t| t.is_trick());
    let beaten = || rows.iter().chain(&event.setup.rivals).copied().filter(|&v| v != u32::MAX);
    let value = if race {
        beaten().min().map_or(clock_ms, |m| m.saturating_sub(1)).max(1)
    } else {
        beaten().max().map_or(1, |m| m.saturating_add(1))
    };
    let s = event.setup.rank(value, false, Vec::new());
    ssx_physics::event::EventResult {
        event_type: t,
        points: if trick { value } else { 0 },
        time_ms: if race { value } else { clock_ms },
        descent_mm: if race || trick { 0 } else { value },
        rewinds: 0,
        loops: 0,
        failed: false,
        value,
        rivals: s.rivals,
        rank: s.rank,
        medal: s.medal,
        place: s.place,
        geotag_credits: 0,
        geotag_count: 0,
    }
}

pub fn movie_info(big_root: &Path, name: &str) -> Option<(u32, f64)> {
    let id = ssx_assets::content::fmv::movie_id(name)?;
    let fmv = ssx_assets::content::GameContent::of(big_root).fmv(&id)?;
    match &fmv {
        ssx_assets::content::fmv::Fmv::Disc(path) => ssx_assets::content::fmv::disc_info(path),
        _ => {
            let (seconds, fps) = (fmv.seconds()?, fmv.fps()?);
            Some(((seconds * fps).round() as u32, fps))
        }
    }
}

pub fn movie_seconds(big_root: &Path, name: &str) -> Option<f64> {
    movie_info(big_root, name).map(|(frames, fps)| f64::from(frames) / fps)
}

impl Host {
    pub fn new(big_root: &Path, script: Vec<(f64, Step)>) -> Self {
        Host {
            big_root: big_root.to_path_buf(),
            script,
            time: 0.0,
            phase: Phase::Menus,
            ride: None,
            steps_per_frame: 1,
            loading_seconds: 2.0,
            reported: false,
            external_movies: false,
            external_pause: false,
            movie_cap: f64::INFINITY,
            movie_left: None,
            movie_played: 0.0,
            viewer_movie_frame: None,
            pointer_release: Vec::new(),
            window_moves: Vec::new(),
            window_clicks: Vec::new(),
            window_wheel: 0,
            displays: Vec::new(),
            inputs: Vec::new(),
            script_pointer: false,
            script_pad: false,
            paused: false,
            log: Vec::new(),
            ride_win: None,
            ride_rows: Vec::new(),
            exit_asked: false,
            settled_since: None,
            last_step_at: 0.0,
            stat_names: None,
        }
    }

    fn begin_stats(&mut self, ui: &mut GameUi, d: &mut RideDriver) {
        let Some(fe) = ui.fe.as_mut() else { return };
        if self.stat_names.is_none() {
            match ssx_assets::career::save::SaveSchema::load(&self.big_root, &fe.career) {
                Ok(schema) => {
                    self.stat_names = Some(std::sync::Arc::new(ssx_assets::career::save::modelled_stats(&schema)))
                }
                Err(e) => self.log.push(format!("[{:7.2}] host: the save's schema: {e:#}", self.time)),
            }
        }
        let names = self.stat_names.clone().unwrap_or_default();
        fe.ride_stats = Some(crate::game::stats::StatsLink::begin(&mut d.session.stats, &mut fe.profile, names));
    }

    fn end_stats(&mut self, ui: &mut GameUi, d: Option<RideDriver>) {
        if let Some(d) = d {
            let badges = crate::game::stats::level_take(ui, &d.session.stats);
            self.note_badges(&badges);
        }
        if let Some(fe) = ui.fe.as_mut() {
            crate::game::stats::level_end(fe);
        }
    }

    fn exchange_stats(&mut self, ui: &mut GameUi) {
        let Some(d) = self.ride.as_mut() else { return };
        let badges = crate::game::stats::level_exchange(ui, &mut d.session.stats);
        self.note_badges(&badges);
    }

    fn note_badges(&mut self, badges: &[ssx_assets::career::profile::BadgeText]) {
        for b in badges {
            self.note(format!("badge {} awarded ({})", b.name, b.title));
        }
    }

    fn note(&mut self, what: String) {
        self.log.push(format!("[{:7.2}] host: {what}", self.time));
    }

    pub fn finish_movie(&mut self, ui: &mut GameUi) {
        ui.fe_call(|fe, env| fe.movie_finished(env));
        let held = ui.fe.as_ref().and_then(|f| f.movie.as_ref().map(|m| m.name.as_str()));
        match &mut self.movie_left {
            Some((n, left, _)) if held == Some(n.as_str()) => *left = f64::NEG_INFINITY,
            _ => self.movie_left = None,
        }
    }

    pub fn frame(&mut self, ui: &mut GameUi, dt: f64) -> Vec<String> {
        self.time += dt;
        let mut shots = Vec::new();
        for b in std::mem::take(&mut self.pointer_release) {
            ui.pointer_button(b, false);
        }
        const SETTLE_S: f64 = 0.12;
        let settled = matches!(self.phase, Phase::Menus | Phase::Riding) && menus_settled(ui);
        self.settled_since = if settled { self.settled_since.or(Some(self.time)) } else { None };
        while self.script.first().is_some_and(|(t, _)| *t <= self.time) {
            if let Some((_, Step::After(gap, inner))) = self.script.first() {
                let waited = self.time - self.last_step_at >= *gap;
                let calm = self.settled_since.is_some_and(|s| self.time - s >= SETTLE_S);
                // the start screen reads only Start, and the hub nothing under the port's intro: the other presses wait
                // for the front end proper
                let start_screen = ui
                    .fe
                    .as_ref()
                    .is_some_and(|f| f.frame_state == super::frame_state::FrameState::Startup || f.ava.intro.covers());
                let any_time = matches!(**inner, Step::Press(Button::Start) | Step::Shot(_) | Step::SkipMovie);
                if !(waited && calm && (any_time || !start_screen)) {
                    break;
                }
            }
            let (_, step) = self.script.remove(0);
            self.last_step_at = self.time;
            let step = match step {
                Step::After(_, s) => {
                    self.settled_since = None;
                    *s
                }
                s => s,
            };
            match step {
                Step::Press(b) => {
                    self.note(format!("press {b:?}"));
                    self.press(ui, b);
                    self.script_pad = true;
                }
                Step::SkipMovie => {
                    if ui.fe.as_ref().is_some_and(|f| f.movie.is_some()) {
                        self.note("skip the movie".into());
                        self.finish_movie(ui);
                    }
                }
                Step::Shot(n) => shots.push(n),
                Step::Nav(e) => {
                    self.note(format!("nav event {e} (script)"));
                    ui.nav.raise(&e);
                }
                Step::Stick(x, y) => {
                    self.note(format!("stick ({x}, {y})"));
                    ui.script_stick(x, y);
                }
                Step::Hold(b, down) => {
                    self.note(format!("{} {b:?}", if down { "hold" } else { "lift" }));
                    ui.script_hold(b, down);
                }
                Step::TutorialPopup(text) => {
                    self.note(format!("DO_TutorialPopup({text}) (script)"));
                    ui.tutorial_popup(&text);
                }
                step @ (Step::Pad(_) | Step::Focus(_)) => {
                    self.note(format!("{step:?} (script)"));
                    script_interrupt(ui, &step);
                }
                Step::Text(t) => {
                    self.note(format!("type {t:?} (script)"));
                    for c in t.chars() {
                        ui.text_input(super::ava::keyboard::TextInput::Char(c));
                    }
                }
                Step::TextKey(k) => {
                    self.note(format!("key {k:?} (script)"));
                    ui.text_input(k);
                }
                Step::Chat(quick) => self.note(format!("chat key (quick {quick}) outside a level: nothing (script)")),
                Step::PointerMove(x, y) => {
                    self.note(format!("pointer at ({x}, {y}) (script)"));
                    ui.pointer_move(x, y);
                    self.script_pointer = true;
                }
                Step::WindowMove(x, y) => {
                    self.note(format!("pointer at window ({x}, {y}) (script)"));
                    self.window_moves.push((x, y));
                    self.script_pointer = true;
                }
                Step::WindowClick(b) => {
                    self.note(format!("window {b:?} click (script)"));
                    self.window_clicks.push(b);
                    self.script_pointer = true;
                }
                Step::WindowWheel(n) => {
                    self.note(format!("window wheel {n} (script)"));
                    self.window_wheel += n;
                    self.script_pointer = true;
                }
                Step::Click(b) => {
                    self.note(format!("pointer {b:?} click (script)"));
                    ui.pointer_button(b, true);
                    self.pointer_release.push(b);
                    self.script_pointer = true;
                }
                Step::PointerHold(b, down) => {
                    self.note(format!("pointer {b:?} {} (script)", if down { "held" } else { "let go" }));
                    ui.pointer_button(b, down);
                    self.script_pointer = true;
                }
                Step::Wheel(n) => {
                    self.note(format!("pointer wheel {n} (script)"));
                    ui.pointer_wheel(n);
                    self.script_pointer = true;
                }
                Step::Display(d) => {
                    self.note(format!("display {} (script)", if d.widescreen { "widescreen" } else { "4:3" }));
                    self.displays.push(d);
                }
                Step::Input { id, down } => {
                    self.note(format!("{} {id} (script)", if down { "press" } else { "release" }));
                    self.inputs.push((id, down));
                }
                Step::After(..) => {}
            }
        }
        self.movies(ui, dt);
        let frame = self.movie_frame();
        if let Some(fe) = ui.fe.as_mut() {
            fe.movie_frame = frame;
        }
        self.drop(ui);
        shots
    }

    pub fn movie_frame(&self) -> i32 {
        let own = self.movie_left.as_ref().map_or(0, |(_, _, fps)| (self.movie_played * fps) as i32);
        self.viewer_movie_frame.unwrap_or(own)
    }

    pub fn press(&mut self, ui: &mut GameUi, b: Button) {
        // (the added menus (the equipment screen's shop, its drop-downs, the suit window) take a scripted press as they
        // take a pad's, before the game's menus get it)
        if ui.fe.as_mut().is_some_and(|fe| super::equipment::added_menus_take(fe, b, SCRIPT_DEVICE)) {
            return;
        }
        if !ui.press(SCRIPT_DEVICE, b) {
            self.note(format!("press {b:?}: no button of a pad"));
        }
        if b == Button::Start && self.phase == Phase::Riding {
            ui.game_input(true);
        }
    }

    fn movies(&mut self, ui: &mut GameUi, dt: f64) {
        let current = ui.fe.as_ref().and_then(|f| f.movie.as_ref().map(|m| m.name.clone()));
        let stopped = ui.fe.as_ref().is_some_and(|f| f.movie_stop);
        match (&mut self.movie_left, current) {
            (_, None) => self.movie_left = None,
            (Some((n, left, _)), Some(m)) if *n == m => {
                if !self.external_movies {
                    *left -= dt;
                    self.movie_played += dt;
                    if *left <= 0.0 || stopped {
                        if left.is_finite() {
                            self.note(format!("movie {m} {}", if stopped { "stopped" } else { "played" }));
                        }
                        self.finish_movie(ui);
                    }
                }
            }
            (_, Some(m)) => {
                let info = movie_info(&self.big_root, &m);
                let len = info.map_or(0.0, |(frames, fps)| f64::from(frames) / fps).min(self.movie_cap);
                self.note(format!("movie {m} ({len:.1} s)"));
                self.movie_left = Some((m, len, info.map_or(0.0, |i| i.1)));
                self.movie_played = 0.0;
            }
        }
    }

    fn drop(&mut self, ui: &mut GameUi) {
        use super::pause::GameRequest;
        if let Some(paused) = ui.fe.as_mut().filter(|_| !self.external_pause).and_then(|fe| fe.pause_step()) {
            self.note(format!("the game {}", if paused { "pauses" } else { "runs again" }));
            self.paused = paused;
        }
        if self.phase == Phase::Riding {
            ui.game_input(false);
        }
        // PORT(choice): the headless host keeps the profile in memory and writes no save file: the save library's device
        // write it is asked for ends well at once (a game's host writes the file, `ssx-bevy`'s shell).
        if let Some(fe) = ui.fe.as_mut()
            && let Some(group) = fe.savemgr.take_write()
        {
            self.note(format!("the save library's {group:?} write (kept in memory)"));
            fe.savemgr.written(true);
        }
        for r in ui.take_requests() {
            self.note(format!("game request {r:?}"));
            match r {
                GameRequest::Restart { .. } => {
                    self.paused = false;
                    if let Some(fe) = ui.fe.as_mut() {
                        fe.game_pause.reset();
                    }
                    let launch = ui.fe.as_ref().and_then(|f| f.launch.clone());
                    if let Some(l) = launch {
                        match self.load_ride(&l) {
                            Ok(mut d) => {
                                self.note("ride restarted".into());
                                // PORT(choice): the headless host loads its ride again for a restart, so the old
                                // store is taken and the new one joined; the game's level keeps its one store
                                let old = self.ride.take();
                                self.end_stats(ui, old);
                                self.begin_stats(ui, &mut d);
                                self.ride = Some(d);
                            }
                            Err(e) => self.note(format!("the ride did not restart: {e:#}")),
                        }
                        self.phase = Phase::Loading(self.time);
                        self.reported = false;
                    }
                }
                GameRequest::SaveSettings => {}
                GameRequest::ExitGame => {
                    self.note("Exit: the session ends".into());
                    self.exit_asked = true;
                }
                GameRequest::Quit => {
                    self.paused = false;
                    if self.phase == Phase::Riding || matches!(self.phase, Phase::Loading(_)) {
                        self.note("left the drop".into());
                        let old = self.ride.take();
                        self.end_stats(ui, old);
                        self.phase = Phase::Menus;
                        ui.fe_call(super::flow::front_end_entered);
                    }
                }
            }
        }
        let launched = ui.fe.as_ref().and_then(|f| f.launch.clone());
        match self.phase {
            Phase::Menus => {
                if let Some(l) = launched {
                    self.phase = Phase::Loading(self.time);
                    self.reported = false;
                    match self.load_ride(&l) {
                        Ok(mut d) => {
                            self.begin_stats(ui, &mut d);
                            let nis = crate::game::feed::nis_is_active(&d.rider, &d.session);
                            ui.set_drop(d.drop_key, d.event_type, l.free_ride, nis);
                            self.ride_rows = ghost_values(&self.big_root, d.drop_key);
                            self.note(format!(
                                "ride loaded: {} drop {} event {:?} (type {}), rider {}",
                                d.opts.track, d.opts.drop, d.event_name, d.event_type, d.opts.character
                            ));
                            self.ride = Some(d);
                        }
                        Err(e) => self.note(format!("the ride did not load: {e:#}")),
                    }
                }
            }
            Phase::Loading(since) => {
                // PORT(choice): a test harness's stand-in — the headless host loads no world (no world to stream here);
                // the load and the streaming report take `loading_seconds`; the game always loads its level.
                if !self.reported && self.time - since >= self.loading_seconds {
                    self.reported = true;
                    self.note("level loaded: the camera's streaming report (0xDAE83AFD {0})".into());
                    ui.fe_call(|fe, _| super::flow::simulation_begins(fe));
                    ui.fe_call(super::flow::stream_ready);
                }
                if self.reported && ui.fe.as_ref().is_some_and(|f| f.screen == super::screens::id::HUD) {
                    self.note("on the HUD (A_GameGameplayStarted → GoToScreen(0x37)): the ride runs".into());
                    self.phase = Phase::Riding;
                }
            }
            Phase::Riding if ui.fe.as_ref().is_some_and(|f| f.level_start.query) => {
                self.note("the survive loop's streaming report (0xDAE83AFD {0})".into());
                ui.fe_call(super::flow::stream_ready);
            }
            Phase::Riding if !self.paused => {
                let Some(d) = self.ride.as_mut() else { return };
                for _ in 0..self.steps_per_frame {
                    let _ = d.step(ui);
                    let popup =
                        ui.fe.as_ref().is_some_and(|f| f.game_pause.asked(super::pause::reason::TUTORIAL_POPUP));
                    if d.results.is_some() || popup {
                        break;
                    }
                }
                if d.results.is_none() && self.ride_win.is_some_and(|s| d.time() >= s) {
                    let r = forced_win(&d.session.event, &self.ride_rows);
                    let t = d.time();
                    d.session.results_job.queue();
                    d.results = Some((t, r));
                    self.log
                        .push(format!("[{:7.2}] host: --ride-win at {t:.2} s ride time (a test option)", self.time));
                }
                if let Some((t, r)) = d.results.clone() {
                    let death = r.failed;
                    let line = format!(
                        "results at {t:.2} s ride time: {} ms, {} points, place {:?}, failed {}",
                        r.time_ms,
                        r.points,
                        r.rank.map(|k| k + 1),
                        r.failed
                    );
                    self.note(line);
                    ui.fe_call(|fe, env| super::flow::results_posted(fe, env, death));
                    self.phase = Phase::Results(self.time);
                }
                self.exchange_stats(ui);
            }
            Phase::Results(_) if self.ride.as_ref().is_some_and(|d| d.results.is_some() && d.processed.is_none()) => {
                let Some(d) = self.ride.as_mut() else { return };
                let _ = d.step(ui);
                let processed = d.processed.map(|t| (t, std::mem::take(&mut d.results_badges)));
                self.exchange_stats(ui);
                if let Some((t, badges)) = processed {
                    self.note(format!("Results_Process at {t:.2} s ride time: the results into the profile"));
                    for b in badges {
                        self.note(format!("badge {b} awarded by the results"));
                    }
                    ui.fe_call(super::flow::results_processed);
                }
            }
            Phase::Results(_) if ui.fe.as_ref().is_some_and(|f| !f.in_drop) => {
                self.note("back in the front end".into());
                let old = self.ride.take();
                self.end_stats(ui, old);
                self.phase = Phase::Menus;
            }
            _ => {}
        }
    }

    fn load_ride(&self, l: &super::Launch) -> Result<RideDriver> {
        let starts = ssx_physics::spawn::load_drop_starts(&self.big_root, &l.track)?;
        let career = ssx_assets::career::CareerDb::load(&self.big_root)?;
        let ge_drop = career.event(l.drop).map(|e| e.drop).unwrap_or(0);
        let drop = starts.iter().position(|s| s.drop_key == ge_drop).unwrap_or(0);
        let opts = RideOptions {
            track: l.track.clone(),
            drop,
            event: l.event.clone(),
            character: l.rider.clone(),
            intro: true,
            setup: Some(super::super::ride::game_setup(&l.setup)),
            ..Default::default()
        };
        RideDriver::load(&self.big_root, opts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_after() {
        let s = parse_script("10:a,+0.2:down,+0:shot=x").unwrap();
        assert_eq!(s[0], (10.0, Step::Press(Button::DigitalOne)));
        assert_eq!(s[1], (10.0, Step::After(0.2, Box::new(Step::Press(Button::DpadDown)))));
        assert_eq!(s[2], (10.0, Step::After(0.0, Box::new(Step::Shot("x".into())))));
        assert!(parse_script("+x:a").is_err());
        assert!(parse_script("+-1:a").is_err());
    }

    #[test]
    fn script() {
        let s = parse_script("10:a, 7:start,12:shot=fe_menu,13:skip,14:nav=go_to_menu").unwrap();
        assert_eq!(s.len(), 5);
        assert_eq!(s[0], (7.0, Step::Press(Button::Start)));
        assert_eq!(s[1], (10.0, Step::Press(Button::DigitalOne)));
        assert_eq!(s[2], (12.0, Step::Shot("fe_menu".into())));
        assert_eq!(s[3], (13.0, Step::SkipMovie));
        assert_eq!(s[4], (14.0, Step::Nav("go_to_menu".into())));
        assert!(parse_script("7:jump").is_err());
        assert!(parse_script("start").is_err());
        assert!(parse_script("").unwrap().is_empty());
    }

    #[test]
    fn input_steps() {
        let s = parse_script("5:down=num_7,5.5:up=num_7,6:down=pad:ls,7:down").unwrap();
        assert_eq!(s[0], (5.0, Step::Input { id: "num_7".into(), down: true }));
        assert_eq!(s[1], (5.5, Step::Input { id: "num_7".into(), down: false }));
        assert_eq!(s[2], (6.0, Step::Input { id: "pad:ls".into(), down: true }));
        assert_eq!(s[3], (7.0, Step::Press(Button::DpadDown)));
        for bad in ["5:down=", "5:up=Num 7", "5:down=NUM_7", &format!("5:down={}", "a".repeat(33))] {
            assert!(parse_script(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn stick_steps() {
        let s = parse_script("5:down=pad:lx/0.75,5.5:down=pad:ry/-1,6:up=pad:lx").unwrap();
        assert_eq!(s[0], (5.0, Step::Input { id: "pad:lx/0.75".into(), down: true }));
        assert_eq!(axis_input("pad:lx/0.75").unwrap().unwrap(), (PadAxis::LeftX, 0.75));
        assert_eq!(axis_input("pad:ry/-1").unwrap().unwrap(), (PadAxis::RightY, -1.0));
        assert_eq!(axis_input("pad:lx").unwrap().unwrap(), (PadAxis::LeftX, 0.0));
        assert_eq!(s[2], (6.0, Step::Input { id: "pad:lx".into(), down: false }));
        assert!(axis_input("pad:ls").is_none() && axis_input("num_7").is_none());
        for (bad, why) in [
            ("1:a,5:down=pad:lx/nan", "item 2"),
            ("5:down=pad:ly/inf", "not a finite number"),
            ("5:down=pad:rx/1.5", "not a finite number"),
            ("5:down=pad:rx/-1.01", "not a finite number"),
            ("5:down=pad:lx/x", "no number"),
            ("5:down=pad:lx", "takes its value"),
            ("5:up=pad:lx/0.5", "the axis alone"),
        ] {
            let e = format!("{:#}", parse_script(bad).unwrap_err());
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn pointer_steps() {
        use crate::game::pointer::MouseButton;
        let s = parse_script(
            "6.5:move:1000,335.5,7:click,7.5:rclick,8:wheel:-3,9:wmove:-20,16384,10:mhold=middle,11:mlift=left",
        )
        .unwrap();
        assert_eq!(s[0], (6.5, Step::PointerMove(1000.0, 335.5)));
        assert_eq!(s[1], (7.0, Step::Click(MouseButton::Left)));
        assert_eq!(s[2], (7.5, Step::Click(MouseButton::Right)));
        assert_eq!(s[3], (8.0, Step::Wheel(-3)));
        assert_eq!(s[4], (9.0, Step::WindowMove(-20.0, 16_384.0)));
        assert_eq!(s[5], (10.0, Step::PointerHold(MouseButton::Middle, true)));
        assert_eq!(s[6], (11.0, Step::PointerHold(MouseButton::Left, false)));
        for bad in [
            "1:move:10",
            "1:move:10,",
            "1:move:NaN,5",
            "1:move:inf,5",
            "1:move:16385,5",
            "1:wmove:5,-16385",
            "1:move:x,5",
            "1:wheel:65",
            "1:wheel:-65",
            "1:wheel:two",
            "1:wheel:",
            "1:mhold=",
            "1:mhold=back",
            "1:mlift=Left",
        ] {
            assert!(parse_script(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn forced_win_beats_the_rows() {
        use ssx_physics::event::{EventManager, EventSetup, EventType, Medal, ResultsFlow};
        let rows = [146_034, 151_000, 120_500];
        let tour = |t| EventSetup { event_type: Some(t), results: Some(ResultsFlow::WorldTour), ..Default::default() };
        let race = EventManager::new(tour(EventType::RaceBots));
        let r = forced_win(&race, &rows);
        assert_eq!((r.value, r.time_ms, r.rank, r.place, r.failed), (120_499, 120_499, Some(0), 0, false));
        assert_eq!((r.rivals.len(), r.medal), (0, None));
        let explore = EventManager::new(EventSetup {
            event_type: Some(EventType::RaceGhosts),
            rivals: vec![77_532, 92_631, 120_965],
            results: Some(ResultsFlow::Explore),
            ..Default::default()
        });
        let e = forced_win(&explore, &rows);
        assert_eq!((e.value, e.rank, e.medal), (77_531, Some(0), Some(Medal::Gold)));
        let trick = EventManager::new(tour(EventType::TrickBots));
        let t = forced_win(&trick, &rows);
        assert_eq!((t.value, t.points, t.rank), (151_001, 151_001, Some(0)));
        let rule = ssx_assets::career::profile::EventRule {
            key: 0,
            name: String::new(),
            drop_type: ssx_assets::career::data::DropType::Campaign,
            event_type: 1,
            reward: 0,
            places: Some(1),
            goal: None,
            cost: 0,
            peak: 0,
            range: 0,
            ghost_drop: false,
            deadly_descent: false,
            rivals: Vec::new(),
        };
        let o = ssx_assets::career::profile::EventOutcome {
            value: t.value,
            bot_scores: rows.to_vec(),
            ..Default::default()
        };
        assert!(ssx_assets::career::profile::campaign_success(&rule, &o));
        let survive =
            EventManager::new(EventSetup { event_type: Some(EventType::SurviveToBottom), ..Default::default() });
        let v = forced_win(&survive, &[]);
        assert_eq!((v.value, v.rank, v.medal, v.failed), (1, None, None, false));
    }
}
