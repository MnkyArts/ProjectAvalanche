use std::collections::VecDeque;
use std::sync::Arc;

use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use ssx_physics::event::EventType;
use ssx_physics::rider::{RideState, World as PhysicsWorld};
use ssx_physics::session::bots::{Bot, BotRace, RacerName};
use ssx_script::host::game::{
    GameFrame, Ground, InstanceView, KeyEvent, LevelView, LocalState, MarkerBudget, RideEvent, RiderView, StandingView,
};
use ssx_ui::game::hud::billboards::Ghost;

use crate::ride::Ride;
use crate::shell::game_level::LevelGame;
use crate::shell::game_mode::GameUiRes;

mod heard;
#[cfg(test)]
mod tests;

const MAX_EVENTS: usize = 64;
const MARKERS_PER_LEVEL: usize = 1024;

pub(super) const BOT_KEYS: u64 = 1 << 16;
pub(super) const GHOST_KEYS: u64 = 1 << 32;

pub(in crate::script) const KEYS: &[(KeyCode, &str)] = &[
    (KeyCode::F2, "f2"),
    (KeyCode::F3, "f3"),
    (KeyCode::F4, "f4"),
    (KeyCode::F5, "f5"),
    (KeyCode::F6, "f6"),
    (KeyCode::F7, "f7"),
    (KeyCode::F8, "f8"),
    (KeyCode::F10, "f10"),
    (KeyCode::F11, "f11"),
    (KeyCode::F12, "f12"),
    (KeyCode::Digit0, "0"),
    (KeyCode::Digit1, "1"),
    (KeyCode::Digit2, "2"),
    (KeyCode::Digit3, "3"),
    (KeyCode::Digit4, "4"),
    (KeyCode::Digit5, "5"),
    (KeyCode::Digit6, "6"),
    (KeyCode::Digit7, "7"),
    (KeyCode::Digit8, "8"),
    (KeyCode::Digit9, "9"),
    (KeyCode::Numpad0, "num_0"),
    (KeyCode::Numpad1, "num_1"),
    (KeyCode::Numpad3, "num_3"),
    (KeyCode::Numpad7, "num_7"),
    (KeyCode::Numpad9, "num_9"),
    (KeyCode::NumpadAdd, "num_add"),
    (KeyCode::NumpadSubtract, "num_sub"),
    (KeyCode::NumpadMultiply, "num_mul"),
    (KeyCode::NumpadDivide, "num_div"),
    (KeyCode::NumpadDecimal, "num_dec"),
    (KeyCode::KeyB, "b"),
    (KeyCode::KeyM, "m"),
    (KeyCode::KeyO, "o"),
    (KeyCode::KeyP, "p"),
    (KeyCode::KeyU, "u"),
    (KeyCode::Comma, ","),
    (KeyCode::Period, "."),
    (KeyCode::Slash, "/"),
    (KeyCode::Semicolon, ";"),
    (KeyCode::Quote, "'"),
    (KeyCode::BracketLeft, "["),
    (KeyCode::BracketRight, "]"),
    (KeyCode::Minus, "-"),
    (KeyCode::Equal, "="),
    (KeyCode::Backquote, "`"),
    (KeyCode::Backslash, "\\"),
    (KeyCode::Insert, "insert"),
    (KeyCode::Pause, "pause"),
    (KeyCode::ScrollLock, "scroll"),
];

#[derive(Resource, Default)]
pub(super) struct Inbox {
    events: VecDeque<RideEvent>,
    keys: VecDeque<KeyEvent>,
    pub dropped: u64,
    heard: heard::HeardKeys,
    pub(super) riding: bool,
    seen_steps: u64,
    in_air: bool,
    air_steps: u32,
    level: u64,
    last_trick: Option<String>,
    seen_pushed: Option<ssx_physics::scoring::TrickRecord>,
    ride_seen: bool,
    level_markers: Option<Arc<Vec<ssx_script::host::game::LevelMarker>>>,
}

impl Inbox {
    pub(super) fn level(&self) -> Option<u64> {
        self.ride_seen.then_some(self.level)
    }

    fn push_event(&mut self, e: RideEvent) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
            self.dropped += 1;
        }
        self.events.push_back(e);
    }
}

fn airborne(s: RideState) -> bool {
    !matches!(s, RideState::Riding)
}

pub(super) fn ride_events(
    ride: Res<Ride>,
    mut inbox: ResMut<Inbox>,
    mut ui: ResMut<GameUiRes>,
    level: Option<Res<LevelGame>>,
) {
    if ride.steps == inbox.seen_steps {
        return;
    }
    if ride.steps < inbox.seen_steps {
        (inbox.in_air, inbox.air_steps, inbox.last_trick) = (false, 0, None);
    }
    inbox.seen_steps = ride.steps;
    let s = &ride.state;
    let rider = level.as_ref().map_or_else(String::new, |l| l.script_view().0.rider.clone());
    let mut name_of = |r: &ssx_physics::scoring::TrickRecord| {
        let name = ssx_ui::game::tricks::trick_name(&mut ui.0.loc, &ssx_ui::game::feed::record_view(r), &rider, false);
        (!name.trim().is_empty()).then_some(name)
    };
    let pushed = s.score.last_pushed;
    if s.score.flushed.iter().any(Option::is_some) {
        let captured: Vec<_> =
            s.score.flushed.iter().flatten().filter(|f| f.is_points_captured && !f.is_bad_landing).collect();
        let record = pushed.filter(|r| Some(*r) != inbox.seen_pushed);
        if !captured.is_empty()
            && let Some(name) = record.as_ref().and_then(&mut name_of)
        {
            let points = captured
                .iter()
                .map(|f| f64::from(f.air_bank + f.flow_bank + f.grind_bank + f.board_press_bank + f.interactions_bank))
                .sum();
            inbox.push_event(RideEvent::Trick { name, points });
        }
        inbox.last_trick = None;
    }
    inbox.seen_pushed = pushed;
    if let Some(m) = s.score.combo_ended {
        inbox.push_event(RideEvent::ComboEnd {
            success: m.success,
            trick_points: f64::from(m.trick_points),
            bonus_points: f64::from(m.bonus_points),
            total_points: f64::from(m.total_points),
            combo: m.combo_level,
        });
    }
    if let Some(r) = s.score.trick_update {
        inbox.last_trick = name_of(&r);
    }
    let air = airborne(s.state);
    if air {
        inbox.air_steps = inbox.air_steps.saturating_add(1);
    } else if inbox.in_air {
        let air_time = inbox.air_steps as f32 / ssx_physics::SIM_HZ;
        inbox.push_event(RideEvent::Land { air_time, bail: s.landing.is_bailing() || s.landing.bail_on_landing });
        inbox.air_steps = 0;
        inbox.last_trick = None;
    }
    inbox.in_air = air;
}

pub(super) fn keys(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    pads: Query<(Entity, &Gamepad)>,
    level: Option<Res<LevelGame>>,
    mut inbox: ResMut<Inbox>,
    (ui, capture): (Res<GameUiRes>, Option<Res<crate::shell::game_mode::MenuCapture>>),
) {
    use heard::KeyState;
    let (held_back, released) = capture.map_or((false, 0), |c| (c.held(), c.released()));
    let state = |held, pressed, released| KeyState { held, pressed, released };
    let fe = ui.fe.as_ref();
    let deaf = ui.text_focused() || fe.is_some_and(|f| f.pads.system_ui);
    let riding = level.is_some_and(|l| l.takes_input()) && !fe.is_some_and(|f| f.game_pause.paused) && !held_back;
    let mut now = Vec::new();
    for &(code, name) in KEYS.iter().chain(heard::LEVEL2_KEYBOARD) {
        now.push((name, state(keys.pressed(code), keys.just_pressed(code), keys.just_released(code))));
    }
    let mut sticks = Vec::new();
    for (e, pad) in &pads {
        for &(b, name) in heard::PAD_BUTTONS {
            now.push((name, state(pad.pressed(b), pad.just_pressed(b), pad.just_released(b))));
        }
        sticks.push((e, pad.left_stick()));
    }
    for &(b, name) in heard::MOUSE_BUTTONS {
        now.push((name, state(mouse.pressed(b), mouse.just_pressed(b), mouse.just_released(b))));
    }
    let (mut lines, mut pixels) = (0.0f32, 0.0f32);
    for w in wheel.read() {
        match w.unit {
            MouseScrollUnit::Line => lines += w.y.round().clamp(-64.0, 64.0),
            MouseScrollUnit::Pixel => pixels += w.y,
        }
    }
    let inbox = &mut *inbox;
    inbox.riding = riding;
    now.extend(inbox.heard.sticks(&sticks));
    let (queue, dropped) = (&mut inbox.keys, &mut inbox.dropped);
    let mut push = |key: &'static str, down: bool| {
        if down && queue.len() >= MAX_EVENTS {
            *dropped += 1;
            return false;
        }
        queue.push_back(KeyEvent { key, down, released });
        true
    };
    inbox.heard.step(&now, deaf, riding, &mut push);
    if !deaf {
        inbox.heard.wheel(lines, pixels, &mut push);
    }
}

struct LevelGround(Arc<PhysicsWorld>);

impl Ground for LevelGround {
    fn height(&self, x: f32, y: f32, z: f32) -> Option<f32> {
        let from = Vec3::new(x, y, z);
        self.0.collision.ray_cast(from, Vec3::NEG_Y, y + 1.0e5).map(|h| h.point.y)
    }
}

pub(super) fn mode_name(t: Option<EventType>) -> &'static str {
    match t {
        Some(EventType::TrickScore) => "trick",
        Some(EventType::TrickBots) => "trick_bots",
        Some(EventType::TrickGhosts) => "trick_ghosts",
        Some(EventType::SurviveToBottom) => "survive",
        Some(EventType::SurviveToDeath) => "survive_to_death",
        Some(EventType::RaceClock) => "race",
        Some(EventType::RaceGhosts) => "race_ghosts",
        Some(EventType::RaceBots) => "race_bots",
        Some(EventType::FreeRide) => "freeride",
        None => "none",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seen {
    Own,
    Session,
    Blind,
}

#[derive(SystemParam)]
pub(super) struct FrameView<'w> {
    time: Res<'w, Time<Real>>,
    ride: Option<Res<'w, Ride>>,
    level: Option<Res<'w, LevelGame>>,
    live: Option<Res<'w, crate::shell::live::LiveSession>>,
    bots: Option<Res<'w, crate::ride::bots::Bots>>,
    #[cfg(feature = "net")]
    poses: Option<Res<'w, ssx_net::client::RemotePoses>>,
    #[cfg(feature = "net")]
    roster: Option<Res<'w, ssx_net::client::ClientRoster>>,
}

impl FrameView<'_> {
    pub(super) fn ride(&self) -> Option<&Ride> {
        self.ride.as_deref()
    }

    pub(super) fn live(&self) -> Option<&crate::shell::live::LiveSession> {
        self.live.as_deref()
    }

    pub(super) fn rider_name(&self) -> Option<String> {
        self.level.as_deref().map(|l| l.script_view().0.rider.clone())
    }

    pub(super) fn build(
        &self,
        inbox: &mut Inbox,
        state: &mut super::orders::OrderState,
        content: &ssx_assets::content::GameContent,
        values: &ssx_ui::game::values::UiValues,
        loc: &mut ssx_ui::game::loc::Localization,
        seen: Seen,
    ) -> GameFrame {
        let mut f = GameFrame {
            now: self.time.elapsed(),
            events: inbox.events.drain(..).collect(),
            keys: inbox.keys.drain(..).collect(),
            ..GameFrame::default()
        };
        f.hud_busy = state.hud.game_busy(values);
        if seen == Seen::Blind {
            f.events.clear();
            inbox.ride_seen = false;
            return f;
        }
        let Some(ride) = self.ride.as_deref() else {
            inbox.ride_seen = false;
            return f;
        };
        if !inbox.ride_seen {
            inbox.ride_seen = true;
            inbox.level += 1;
            inbox.level_markers = ride.map.as_ref().map(|m| Arc::new(m.markers.iter().map(level_marker).collect()));
        }
        f.level_markers = inbox.level_markers.clone();
        let s = &ride.state;
        let (feed, launch) = match self.level.as_deref() {
            Some(l) => {
                let (feed, launch) = l.script_view();
                (Some(feed), Some(launch))
            }
            None => (None, None),
        };
        let drop = launch.map_or_else(String::new, |l| format!("ssx:drop/{}", l.event.to_ascii_lowercase()));
        let used = launch
            .and_then(|l| content.decisions().into_iter().find(|d| d.track == l.track))
            .map(|d| (d.used.vertices, d.used.triangles))
            .unwrap_or((0, 0));
        let (own, own_markers) = ride.map.as_ref().map_or(((0, 0), 0), |m| (m.drawn, m.markers.len()));
        let budget = MarkerBudget {
            markers: MARKERS_PER_LEVEL.saturating_sub(own_markers),
            vertices: ssx_assets::content::track_packages::MAX_VERTICES.saturating_sub(used.0).saturating_sub(own.0),
            triangles: ssx_assets::content::track_packages::MAX_TRIANGLES.saturating_sub(used.1).saturating_sub(own.1),
        };
        f.level = Some(LevelView { id: inbox.level, drop: drop.clone(), budget });
        f.ground = Some(Arc::new(LevelGround(ride.world_arc())));
        let v = s.velocity * ssx_physics::TICKS_PER_SECOND;
        let health = if s.survival.health_max > 0.0 { s.survival.health / s.survival.health_max } else { 1.0 };
        let local = LocalState {
            velocity: v.to_array(),
            speed: v.length(),
            air: airborne(s.state),
            grind: s.score.prev_is_grinding,
            trick: inbox.last_trick.clone(),
            score: f64::from(s.score.score),
            health,
            finished: ride.session.event.result.is_some(),
        };
        let name = feed.map_or_else(String::new, |f| f.rider.clone());
        f.riders.push(RiderView { key: 0, name, position: s.traj.to_array(), local: Some(local), shown: true });
        if let Some(race) = &ride.session.bots {
            let bots = self.bots.as_deref();
            let titles = feed.map(|f| &f.rider_titles);
            let name = |b: &Bot| {
                leaderboard_key(b, titles).map(|name| match name {
                    LeaderboardName::Text(key) => loc.text(key),
                    LeaderboardName::Player(name) => name.to_string(),
                })
            };
            f.riders.extend(racer_riders(race, name, |k| bots.is_some_and(|v| v.drawn_racer(race, k))));
        }
        #[cfg(feature = "net")]
        if seen == Seen::Session
            && let (Some(poses), Some(roster)) = (self.poses.as_deref(), self.roster.as_deref())
        {
            let own = roster.own.map(|(r, _)| r);
            for (rider, p) in &roster.players {
                let Some(pose) = poses.riders.get(rider).filter(|_| Some(*rider) != own) else { continue };
                let shown = self.bots.as_deref().is_some_and(|b| b.live.drawn_rider(rider.0));
                f.riders.push(RiderView {
                    key: ssx_script::host::game::SESSION_KEYS + u64::from(rider.0),
                    name: p.name.clone(),
                    position: pose.pose.block().trajectory_position,
                    local: None,
                    shown,
                });
            }
        }
        let ghosts = feed.and_then(|f| f.ghosts.as_deref());
        f.riders.extend(hud_ghost_riders(ride.session.bots.is_some(), ghosts));
        state.follow_shown(|key| f.riders.iter().any(|r| r.key == key && r.shown));
        let e = &ride.session.event;
        let state_name = if e.result.is_some() {
            "results"
        } else if ride.go_step.is_none() {
            "countdown"
        } else {
            "running"
        };
        let mode = mode_name(e.setup.event_type).to_string();
        f.instance = Some(InstanceView { mode, drop, state: state_name, clock_ms: f64::from(e.clock.ms()) });
        if values.bool(ssx_ui::game::values::id::LEADERBOARD_IS_ACTIVE) {
            for row in values.rows(ssx_ui::game::values::id::LEADERBOARD) {
                let rider =
                    if row.is_player { Some(0) } else { f.riders.iter().find(|r| r.name == row.name).map(|r| r.key) };
                let finished = row.is_player && ride.session.event.result.is_some();
                let place = u32::try_from(row.rank).ok().filter(|&p| p >= 1).unwrap_or(1);
                f.standings.push(StandingView {
                    rider,
                    name: row.name.clone(),
                    place,
                    value: f64::from(row.value),
                    finished,
                });
            }
        }
        f
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeaderboardName<'a> {
    Text(&'a str),
    Player(&'a str),
}

fn leaderboard_key<'a>(
    b: &'a Bot,
    titles: Option<&'a std::collections::BTreeMap<u32, String>>,
) -> Option<LeaderboardName<'a>> {
    let titles = titles?;
    match &b.request.name {
        RacerName::Text(key) if b.request.identity_kind() != 1 => Some(LeaderboardName::Text(key)),
        RacerName::Player(name) if b.request.identity_kind() != 1 => Some(LeaderboardName::Player(name)),
        _ => titles.get(&b.request.character).map(|key| LeaderboardName::Text(key)),
    }
}

fn racer_riders(
    race: &BotRace,
    mut name: impl FnMut(&Bot) -> Option<String>,
    drawn: impl Fn(usize) -> bool,
) -> Vec<RiderView> {
    race.bots
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.removed)
        .map(|(k, b)| RiderView {
            key: BOT_KEYS + k as u64,
            name: name(b).unwrap_or_else(|| format!("Rival {}", k + 1)),
            position: b.position.to_array(),
            local: None,
            shown: drawn(k),
        })
        .collect()
}

fn hud_ghost_riders(racers: bool, ghosts: Option<&[Ghost]>) -> Vec<RiderView> {
    let mut out: Vec<RiderView> = Vec::new();
    for g in ghosts.filter(|_| !racers).into_iter().flatten() {
        let key = GHOST_KEYS | (g.id & 0xFFFF_FFFF);
        if !out.iter().any(|r| r.key == key) {
            out.push(RiderView { key, name: g.name.clone(), position: g.position, local: None, shown: true });
        }
    }
    out
}

fn level_marker(m: &crate::ride::MapMarker) -> ssx_script::host::game::LevelMarker {
    let d = &m.look.def;
    ssx_script::host::game::LevelMarker {
        node: m.node.clone(),
        id: m.look.id.clone(),
        position: m.position,
        heading: m.heading,
        size: d.size,
        colour: d.colour,
        hit: super::worker::hit_shape(d.hit),
        sound: d.sound.clone(),
    }
}
