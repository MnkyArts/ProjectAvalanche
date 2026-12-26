use crate::death::{DeathState, DeathTimer, DeathTimerEvent, GameFlowFlags, RiderDead};
use crate::event::{EventInputs, EventManager, EventUpdate};
use crate::graph::RiderGraph;
use crate::rewind::{LiveRewindRule, RecordFlags, RewindBuffer, RewindManager, RewindPad, RewindStep, RewindTuning};
use crate::rider::{Input, RiderState, StepContext, TrickInput, World, scoring_context, step_with_trigger};
use crate::triggers::TriggerTracker;
use crate::{DT_TICKS, TICKS_PER_SECOND};

pub mod bots;
pub mod camera;
pub mod dilation;
pub mod geotags;

pub const LOOP_STEP_S: f32 = DT_TICKS / TICKS_PER_SECOND;

pub const LOOP_TIME_SCALE: f32 = 1.0;

pub fn loop_step(held_without_reason_2: bool) -> f32 {
    if held_without_reason_2 { LOOP_STEP_S } else { LOOP_STEP_S * LOOP_TIME_SCALE }
}
pub mod heli_jump;
mod player_values;
pub mod read_ahead;
pub mod recorder;
pub mod results_job;
pub mod survive;
pub mod tombstones;
pub mod tutorial;

mod execute;
mod scripts;

pub use player_values::{REWIND_ENABLED, TRACK_END_REACTION, player_state_value};
pub use scripts::{ScriptsBuild, ScriptsInputs};

#[derive(Clone, Debug)]
pub struct Session {
    pub buffer: RewindBuffer,
    pub manager: RewindManager,
    pub dilation: f32,
    pub time_dilation: dilation::TimeDilation,
    pub executed_dilation: dilation::DilationGameState,
    pub tracker: TriggerTracker,
    pub timer: DeathTimer,
    pub flow: GameFlowFlags,
    pub event_ended: bool,
    pub results_job: results_job::ResultsJob,
    pub results_live: bool,
    pub results_object: bool,
    pub racer_loops: u32,
    pub pads_released: bool,
    pub heat_hold: bool,
    pub heat_go: bool,
    pub event: EventManager,
    pub ui_rewind_count: i32,
    pub avalanche: crate::avalanche::AvalancheSim,
    pub survive: Option<survive::SurviveLoop>,
    pub bots: Option<bots::BotRace>,
    pub ghost_manager: bots::GhostLatches,
    pub recorder: recorder::GhostRecorder,
    pub ui_ghost_clock_ms: u32,
    pub heli_jump: Option<heli_jump::HeliJump>,
    pub tutorial: Option<tutorial::Tutorial>,
    pub sequence_nis: Option<read_ahead::SequenceNis>,
    pub nis_events: crate::nis_events::NisEvents,
    pub scripts: Option<std::sync::Arc<crate::objectives::LevelScripts>>,
    pub geotags: Option<geotags::GeotagRun>,
    pub tombstones: Option<tombstones::Tombstones>,
    pub objectives: Option<crate::objectives::LevelObjectives>,
    pub controllers: Option<crate::controllers::Controllers>,
    pub controllers_log: bool,
    pub workers: Option<std::sync::Arc<dyn crate::workers::Workers>>,
    pub named_entities: Vec<crate::controllers::NamedEntity>,
    pub flag_overrides: Vec<(String, bool)>,
    pub objectives_loaded: bool,
    pub scripts_ahead: Option<ScriptsBuild>,
    pub scripts_built_ahead: bool,
    pub objectives_log: bool,
    pub screen: crate::outro::ScreenFade,
    pub stats: crate::stats::StatsStore,
    pub stats_record: crate::scoring::TrickRecord,
    pub rewind_backwards: bool,
    pub named_flag_seed: std::collections::BTreeSet<u32>,
    pub ui_flags: std::collections::BTreeMap<u16, bool>,
    pub first_frame: bool,
    pub frame: Option<FrameHead>,
    pub last_race_start: bool,
    pub last_dt: f32,
    pub racer_end: [bool; crate::event::MAX_RACERS],
    pub effects_fresh: bool,
    pub effects_from: usize,
    pub audio_posts: Vec<AudioPost>,
    pub scripting_updates: u32,
    pub last_sim_dt_s: f32,
    pub loop_step_s: f32,
    pub downwash: Option<crate::helicopter::downwash::Downwash>,
    pub presentation: i32,
    pub postfx: ssx_assets::postfx_state::PostFxService,
    pub camera: camera::CameraActor,
}

#[derive(Clone, Debug)]
pub struct AudioPost {
    pub entity: crate::objectives::Name,
    pub event: crate::objectives::Name,
    pub parameter: crate::objectives::Name,
    pub update: u32,
    pub rider_position: glam::Vec3,
}

pub struct RewindRings {
    buffer: RewindBuffer,
    camera: camera::CameraRing,
}

impl RewindRings {
    pub fn reserve(snapshots: usize) -> std::result::Result<Self, std::collections::TryReserveError> {
        let buffer = RewindBuffer::with_snapshots(snapshots)?;
        let camera = camera::CameraActor::reserve_ring(buffer.snapshots())?;
        Ok(Self { buffer, camera })
    }

    pub fn snapshots(&self) -> usize {
        self.buffer.snapshots()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Execution {
    pub rewind: RewindStep,
    pub dt: f32,
    pub was_alive: bool,
    pub rider_dead: Option<RiderDead>,
    pub rider_land: Option<f32>,
    pub timer: DeathTimerEvent,
    pub recorded: Option<usize>,
    pub played: Option<usize>,
    pub snapshots: usize,
    pub race_start: bool,
    pub event: EventUpdate,
    pub survive: survive::SurviveStep,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pads {
    pub input: Input,
    pub tricks: TrickInput,
    pub r2: f32,
    pub rewind: RewindPad,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameHead {
    pub survive: survive::SurviveStep,
    pub heli_jump: heli_jump::HeliJumpUpdate,
    pub heli_jump_error: Option<String>,
}

impl Session {
    pub fn hold_for_heat(&mut self) {
        self.heat_hold = true;
    }

    pub fn release_heat_hold(&mut self) {
        (self.heat_hold, self.heat_go) = (false, true);
    }

    pub fn stepped_pads(&self, pads: Pads) -> Pads {
        if self.heat_hold || self.heat_go {
            let tuck = if self.heat_go { 1.0 } else { 0.0 };
            Pads { input: Input { tuck, ..Input::default() }, ..Pads::default() }
        } else if self.pads_released {
            Pads::default()
        } else {
            pads
        }
    }

    pub fn pads_replaced(&self) -> bool {
        self.pads_released || self.heat_hold || self.heat_go
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new(RewindTuning::default())
    }
}

impl Session {
    pub fn new(tuning: RewindTuning) -> Self {
        Session {
            buffer: RewindBuffer::new(),
            manager: RewindManager::new(tuning),
            dilation: 1.0,
            time_dilation: dilation::TimeDilation::default(),
            executed_dilation: dilation::DilationGameState::default(),
            tracker: TriggerTracker::default(),
            timer: DeathTimer::default(),
            flow: GameFlowFlags::default(),
            event_ended: false,
            results_job: results_job::ResultsJob::Idle,
            results_live: false,
            results_object: true,
            racer_loops: 0,
            pads_released: false,
            heat_hold: false,
            heat_go: false,
            event: EventManager::default(),
            ui_rewind_count: 0,
            avalanche: crate::avalanche::AvalancheSim::default(),
            survive: None,
            bots: None,
            ghost_manager: bots::GhostLatches::default(),
            recorder: recorder::GhostRecorder::default(),
            ui_ghost_clock_ms: 0,
            heli_jump: None,
            tutorial: None,
            sequence_nis: None,
            nis_events: crate::nis_events::NisEvents::default(),
            scripts: None,
            geotags: None,
            tombstones: None,
            objectives: None,
            controllers: None,
            controllers_log: false,
            workers: None,
            named_entities: Vec::new(),
            flag_overrides: Vec::new(),
            objectives_loaded: false,
            scripts_ahead: None,
            scripts_built_ahead: false,
            objectives_log: false,
            screen: crate::outro::ScreenFade::default(),
            rewind_backwards: false,
            ui_flags: std::collections::BTreeMap::new(),
            named_flag_seed: Default::default(),
            stats: crate::stats::StatsStore::default(),
            stats_record: Default::default(),
            first_frame: true,
            frame: None,
            last_race_start: false,
            last_dt: DT_TICKS,
            racer_end: [false; crate::event::MAX_RACERS],
            effects_fresh: true,
            effects_from: 0,
            audio_posts: Vec::new(),
            scripting_updates: 0,
            last_sim_dt_s: 0.0,
            loop_step_s: LOOP_STEP_S,
            downwash: None,
            presentation: 0,
            postfx: ssx_assets::postfx_state::PostFxService::default(),
            camera: camera::CameraActor::built(),
        }
    }

    pub fn heli_contact_query(
        &mut self,
        s: &crate::rider::RiderState,
        heli: Option<&crate::helicopter::Helicopter>,
        nodes: Option<&[String]>,
    ) {
        if let Some(h) = self.heli_jump.as_mut() {
            h.contact_query(s, heli, nodes);
        }
    }

    pub fn executed_time_dilation(&self) -> (bool, bool, f32) {
        let g = self.executed_dilation;
        (g.is_dilating(), g.op.state == dilation::DilationState::HeliTrick, g.factor)
    }

    pub fn reset(&mut self, old: &mut RiderState, w: &World) {
        if let Some(o) = self.objectives.as_mut() {
            o.runner.events.reset();
            o.shut_down_level();
        }
        if let Some(g) = self.geotags.as_mut() {
            g.restart();
        }
        self.restart_controllers(old, w);
        if let Some(o) = self.objectives.as_mut() {
            o.load_level_again();
        }
        if let Some(t) = self.tutorial.as_mut() {
            t.message.request(tutorial::HudMessage::READY, 0.0);
        }
        self.manager.restart(&mut self.buffer);
        self.recorder.rewind_node_rebuilt();
        (self.dilation, self.time_dilation) = (1.0, dilation::TimeDilation::default());
        self.tracker = TriggerTracker::default();
        self.timer = DeathTimer::default();
        self.event_ended = false;
        self.results_job = results_job::ResultsJob::Idle;
        self.racer_loops = 0;
        self.pads_released = false;
        (self.heat_hold, self.heat_go) = (false, false);
        if let Some(c) = self.controllers.as_mut() {
            c.reset_bodies();
        }
        self.event.reset();
        self.forget_player_values();
        self.flow.track_finished = false;
        self.avalanche.warp();
        if let Some(b) = self.bots.as_mut() {
            b.reset();
        }
        self.ghost_manager = bots::GhostLatches::default();
        self.recorder.on_restart();
        if let Some(t) = self.tombstones.as_mut() {
            t.reset();
        }
        self.camera.rebuild();
        (self.first_frame, self.frame, self.racer_end) = (true, None, [false; crate::event::MAX_RACERS]);
        (self.last_race_start, self.last_dt) = (false, DT_TICKS);
        self.downwash = None;
        if let Some(h) = self.heli_jump.as_mut() {
            h.restart();
        }
    }

    pub fn set_loop_step(&mut self, held_without_reason_2: bool) {
        self.loop_step_s = loop_step(held_without_reason_2);
    }

    pub fn pause_begin(&mut self) {
        self.event.waiting = true;
        self.recorder.pause(true);
    }

    pub fn pause_end(&mut self) {
        self.event.waiting = false;
        self.recorder.pause(false);
    }

    pub fn paused_frame(&mut self, s: &mut RiderState, w: &World) -> EventUpdate {
        let rewinding = self.rewind_backwards;
        self.job_pass();
        if let Some(t) = self.tutorial.as_mut() {
            t.update(self.loop_step_s);
        }
        self.recorder.sample(s.traj, s.score.score);
        if let Some(b) = self.bots.as_mut() {
            if let Some(sp) = b.spawner.as_mut() {
                sp.reference = s.traj;
            }
            b.update_racers(bots::FADE_STEP_S, &self.event.racers);
        }
        self.recorder.after_execution(None);
        self.score_manager(s, w, self.last_sim_dt_s, (rewinding, None), true)
    }

    fn job_pass(&mut self) {
        self.results_job.pass(&self.stats, self.results_live);
    }

    pub fn update_live_racers(&mut self, now: f64, player: glam::Vec3) {
        let Some(b) = self.bots.as_mut() else { return };
        for k in b.update_live(now, player) {
            if let Some(r) = self.event.racers.get_mut(k) {
                *r = crate::event::RacerProgress::default();
            }
            self.racer_end[k] = false;
        }
    }

    pub fn rewinding(&self) -> bool {
        self.buffer.is_active()
    }

    pub fn apply_rewind_switches(
        &mut self,
        sw: &ssx_assets::career::switches::RuleSwitches,
        rings: Option<RewindRings>,
    ) -> std::result::Result<(), std::collections::TryReserveError> {
        if sw.unlimited_rewinds {
            self.manager.set_live_rule(LiveRewindRule::Unlimited);
        }
        self.manager.held_speed = sw.rewind_held_speed.get();
        let n = sw.rewind_snapshots();
        if n != self.buffer.snapshots() {
            let rings = match rings.filter(|r| r.snapshots() == n) {
                Some(r) => r,
                None => RewindRings::reserve(n)?,
            };
            self.buffer = rings.buffer;
            self.camera.take_ring(rings.camera);
        }
        Ok(())
    }

    pub fn hand_rider_block<E>(
        &mut self,
        e: &Execution,
        pack: impl FnOnce() -> std::result::Result<ssx_formats::ghost::PoseBlock, E>,
    ) -> std::result::Result<(), E> {
        if let Some(slot) = e.recorded {
            match pack() {
                Ok(b) => {
                    self.buffer.set_rider_block(slot, Some(b.clone()));
                    self.recorder.after_execution(Some(b));
                }
                Err(err) => {
                    self.recorder.block_lost();
                    return Err(err);
                }
            }
        } else if let Some(slot) = e.played {
            match self.buffer.played_rider_block(slot, e.rewind.speed) {
                Some(b) => self.recorder.after_execution(Some(b)),
                None => self.recorder.block_lost(),
            }
        } else {
            self.recorder.after_execution(None);
        }
        Ok(())
    }

    pub fn seed_named_flags(&mut self, keys: impl IntoIterator<Item = u32>) {
        for key in keys {
            self.set_named_flag(key, true);
        }
    }

    pub fn set_ui_flag(&mut self, id: u16, on: bool) {
        self.ui_flags.insert(id, on);
    }

    pub fn permanent_named_flags(&self) -> Vec<u32> {
        match &self.objectives {
            Some(o) => o.runner.flags.permanent_hashes(),
            None => self.named_flag_seed.iter().copied().collect(),
        }
    }

    pub fn set_named_flag(&mut self, key: u32, value: bool) {
        if value {
            self.named_flag_seed.insert(key);
        } else {
            self.named_flag_seed.remove(&key);
        }
        if let Some(o) = self.objectives.as_mut() {
            o.runner.flags.set_permanent_hash(key, value);
        }
    }
}

#[cfg(test)]
mod tests;
