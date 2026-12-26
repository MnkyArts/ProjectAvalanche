use std::time::Instant;

use bevy::prelude::*;
use ssx_physics::SIM_HZ;
use ssx_physics::death::DeathTimerEvent;
use ssx_physics::rewind::RewindPad;
use ssx_physics::rider::{RideState, RiderState};
use ssx_physics::session::Execution;
use ssx_physics::survival::OxygenPad;

use super::clock::{playback_pose, pose_of};
use super::controls::{PadLock, scheme_holds};
use super::scripted::{AutoRewind, avalanche_override, back_script, forced_tricky};
use super::start::level_start;
use super::{CasterContact, Clock, OutroRun, Pose, Ride};
use crate::rider::anim::RiderAnimation;

#[derive(Default)]
pub(super) struct HeadBind {
    state: Option<RiderState>,
    graph: Option<(&'static str, HeldGraph)>,
    heli: Option<Option<ssx_physics::helicopter::Helicopter>>,
}

enum HeldGraph {
    Nis(Option<std::sync::Arc<ssx_physics::nis::IntroAssets>>),
    Assets(std::sync::Arc<ssx_physics::nis::IntroAssets>),
}

impl Ride {
    pub(super) fn on_foot(&mut self) -> Option<&mut ssx_physics::foot::FootState> {
        if !self.world.switches.on_foot {
            return None;
        }
        Some(self.state.foot.get_or_insert_with(Default::default))
    }

    pub(super) fn foot_view(&mut self, forward: Option<Vec3>) {
        if let Some(f) = self.on_foot() {
            f.view = forward.unwrap_or(Vec3::ZERO);
        }
    }

    fn foot_inputs(&mut self, free: bool) {
        if !self.world.switches.on_foot {
            return;
        }
        let f = self.state.foot.get_or_insert_with(Default::default);
        (f.pad, f.woman) = (if free { self.foot_pad } else { Default::default() }, self.foot_woman);
        f.others.clear();
        if let Some(race) = self.session.bots.as_ref() {
            let bots = race.bots.iter().filter(|b| b.present && !b.removed).map(|b| b.position);
            f.others.extend(bots.chain(race.live.iter().map(|r| r.position)));
        }
    }

    fn outro_after_head(&mut self) {
        use ssx_physics::outro::{OutroScript, game_mode, outro_of_scripts, track_end_reaction};
        if self.outro.is_none() {
            if !self.session.event.allow_outro {
                return;
            }
            let def = self.event_def.as_ref();
            let script = def.and_then(|d| outro_of_scripts(&d.scripts));
            let reaction = if self.game_mode == Some(3) {
                match self.session.track_end_reaction() {
                    Some(r) => Some(r),
                    None => return,
                }
            } else {
                match (def, &self.session.event.result) {
                    (Some(d), Some(r)) => track_end_reaction(game_mode(&d.name), r),
                    _ => None,
                }
            };
            let assets = match (def, script, reaction) {
                _ if crate::render::post::env_is("SSX_OUTRO", "off") => None,
                (Some(d), Some(OutroScript::Standard), Some(r)) if !self.session.event.setup.free_ride => {
                    match ssx_physics::outro::prepare(&self.big_root, &d.name, &self.character, r) {
                        Ok(a) => Some(a),
                        Err(e) => {
                            warn!("outro: {e:#}");
                            None
                        }
                    }
                }
                _ => None,
            };
            info!(
                "outro: {script:?}, INT_TrackEndReaction {reaction:?}{}",
                assets.as_ref().map_or(" (not played)".into(), |a| format!(
                    ": {} then {} (unresolved: {:?})",
                    a.nis.ready.sequence,
                    a.nis.jump.sequence,
                    a.nis.ready.problems.iter().chain(&a.nis.jump.problems).collect::<Vec<_>>()
                ))
            );
            self.outro = Some(OutroRun { playing: false, assets, reaction });
        }
        let Some(run) = self.outro.as_mut() else { return };
        let Some(assets) = run.assets.clone() else { return };
        let asked = self.session.objectives.as_ref().and_then(|o| {
            o.effects.iter().find_map(|(_, e)| match e {
                ssx_physics::objectives::Effect::PlayNis(r) => Some(r.name == assets.choice.binding),
                _ => None,
            })
        });
        if run.playing || asked != Some(true) {
            return;
        }
        run.playing = true;
        match ssx_physics::outro::start(&self.world, assets.clone()) {
            Ok(state) => {
                info!("Ride step {}: outro NIS {} bound", self.steps + 1, assets.nis.binding);
                self.intro_graph = false;
                self.bind.state = Some(state);
                self.bind.graph = Some(("outro", HeldGraph::Nis(Some(assets))));
            }
            Err(e) => {
                warn!("outro: {e:#}");
                run.assets = None;
            }
        }
    }

    pub fn place_next(&mut self, at: Vec3, heading: Vec3) -> Result<(), String> {
        let Some(state) = level_start(&self.world, (at, heading), None) else {
            return Err(format!(
                "no ground below {at:.2}: the level start stands the rider on the surface from {} m above it to {} m \
                 below",
                ssx_physics::rider::SPAWN_RAY_UP,
                ssx_physics::rider::SPAWN_RAY_LENGTH - ssx_physics::rider::SPAWN_RAY_UP
            ));
        };
        let deaths = ssx_physics::map::deaths_at(&self.world.triggers, &[], state.traj);
        if deaths.base > 0 {
            return Err(format!("the start at {:.2} is in {} death volumes of the level", state.traj, deaths.base));
        }
        self.placed = Some((at, heading));
        Ok(())
    }

    pub fn respawn(&mut self) {
        self.bind = HeadBind::default();
        self.stream_from_start = true;
        self.run = self.run.wrapping_add(1);
        if let Some(short) = self.intro_short.take() {
            info!("intro: a restart takes the short path");
            self.intro = Some(short);
            (self.intro_graph, self.cabin_seen) = (false, None);
        }
        let (spawn, intro) = match self.placed.take() {
            Some(at) => (at, None),
            None => (self.spawn, self.intro.as_ref()),
        };
        if let Some(mut state) = level_start(&self.world, spawn, intro) {
            state.score.set_boost_meter(self.boost_meter, &self.world.tuning.scoring);
            state.tricks.classic = self.classic;
            let hide = super::clock::hide_goggles(&state, &self.session.nis_events);
            self.curr = Pose { snapshot: false, ..pose_of(&state, CasterContact::default(), 0, hide) };
            self.prev = self.curr;
            (self.render_lag, self.render_steps) = (0.0, 0);
            self.render = self.curr;
            self.heli = state
                .start
                .as_ref()
                .and_then(|l| l.intro.as_ref())
                .map(|i| ssx_physics::helicopter::Helicopter::with_flight(i, self.heli_flight.clone()));
            let mut old = std::mem::replace(&mut self.state, state);
            self.steps = 0;
            self.audio_tag_log.clear();
            self.distance = 0.0;
            self.session.reset(&mut old, &self.world);
            self.flare_pushes = 0;
            if let Some(m) = self.map.as_mut() {
                m.gates.reset(&mut self.session);
                m.player = m.player.new_run();
                m.finished = false;
            }
            self.outro = None;
            self.rewinding = false;
            self.auto_rewind = AutoRewind::default();
            self.autoplay_waited = 0;
            self.autoplay_sat_out = false;
            self.course_clock.restart();
            self.last_grind_capture = 0.0;
            self.rewind_backwards = false;
            self.last_exec = None;
            self.last_press_capture = 0.0;
            self.motion_blur_cue = 0;
            (self.ws_pressed, self.ws_deployed) = (None, None);
            (self.grind_since, self.grind_ended) = (None, None);
            self.a_lock = PadLock::default();
            self.messages_logged = 0.0;
            self.go_step = None;
            if let Some(pb) = self.pose_blocks.as_mut() {
                pb.respawned();
            }
            self.ghost_rumble = ssx_physics::graph::LandingRumble::default();
            self.rumble.restart();
            if let Some(data) = self.session.heli_jump.as_ref().map(|h| h.data.clone())
                && let Some(mut s) = super::start::ride_from_ghost(
                    &self.world,
                    self.event_def.as_ref(),
                    &self.big_root,
                    &data,
                    &mut self.session,
                    self.heli.as_mut(),
                    None,
                )
            {
                s.score.carry_boost(&self.state.score);
                s.tricks.classic = self.classic;
                self.state = s;
                self.intro = None;
                self.curr = self.pose_now();
                (self.prev, self.render) = (self.curr, self.curr);
            }
        }
    }

    pub(super) fn advance(&mut self, mut anim: Option<&mut RiderAnimation>, reverse_camera: Option<Quat>) -> f32 {
        let last_reverse_camera = self.state.reverse_camera.is_some();
        self.state.reverse_camera = reverse_camera;
        if let Some(i) = self.state.start.as_mut().and_then(|l| l.intro.as_mut())
            && i.held()
        {
            if let super::live::StartGate::Go { .. } = self.start_gate {
                i.round_go();
                info!(
                    "Ride step {}: the round's start: the GO given to the held intro (its last scene from the next step)",
                    self.steps + 1
                );
            }
            self.steps += 1;
            self.prev = self.curr;
            return 0.0;
        }
        let clock_dt = self.session.last_sim_dt_s;
        let t0 = Instant::now();
        if self.steps == 0
            && let Some(a) = anim.as_deref_mut()
        {
            if !self.intro_graph {
                self.intro_graph = true;
                self.cabin_seen = self.intro.as_deref().filter(|i| !i.nis.cabin.is_empty()).map(|_| 0);
                if let Err(e) = a.graph_mut().set_intro_assets(&self.big_root, self.intro.as_deref()) {
                    warn!("intro: the rider's NIS graph failed ({e:#}); the level start poses nothing");
                }
            }
            a.reset();
            if self.world.switches.on_foot {
                a.load_foot(&self.big_root);
                crate::audio::foot_sounds::warm();
            }
        }
        if let Some(race) = self.session.bots.as_mut()
            && let Some((at, k)) = std::env::var("SSX_BOT_WIPEOUT").ok().and_then(|v| {
                let mut it = v.split(',');
                Some((
                    it.next()?.trim().parse::<f32>().ok()?,
                    it.next().and_then(|k| k.trim().parse().ok()).unwrap_or(0),
                ))
            })
            && (self.steps as f32 / SIM_HZ..(self.steps + 1) as f32 / SIM_HZ).contains(&at)
        {
            race.forced_wipeout = Some(k);
        }
        if let Ok(list) = std::env::var("SSX_NIS_POST")
            && let Some(o) = self.session.objectives.as_mut()
        {
            for (event, step) in list.split(',').filter_map(|e| e.split_once('@')) {
                if step.trim().parse::<u64>().is_ok_and(|n| n == self.steps + 1) {
                    o.runner.events.post(ssx_physics::objectives::Name::new(event.trim()), None);
                }
            }
        }
        if !self.session.objectives_loaded
            && let Some(task) = self.scripts_task.take()
        {
            match bevy::tasks::block_on(task) {
                Ok(build) => self.session.scripts_ahead = Some(build),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        let ahead = self.session.scripts_ahead.is_some();
        let (was_in_area, loops) = (self.state.avalanche.switches.carving_sensitivity > 0.0, self.session.event.loops);
        let (input, tricks) = self.locked_controls();
        if let Some(p) = self.session.geotags.as_mut().and_then(|g| g.placing.as_mut()) {
            p.a_held = tricks.a;
        }
        let head = self.session.begin_frame(&mut self.state, &self.world);
        if ahead && self.session.scripts_ahead.is_none() {
            if self.session.scripts_built_ahead {
                info!("objectives: the first execution took the level's scripts built ahead");
            } else {
                warn!("objectives: the level's scripts built ahead had other inputs: built in the first execution");
            }
        }
        self.log_messages();
        self.bind_after_head(&head, anim.as_deref_mut());
        self.state.reverse_camera = reverse_camera;
        let (before, was_air) = (self.state.position, self.state.state != RideState::Riding);
        let was_janked = self.state.janked.janked;
        let in_gameplay = self.state.gameplay.is_some();
        let at_start = self.state.start.is_some();
        self.classic =
            self.world.tuning.executable.classic_controls(self.scheme, self.state.track_started, last_reverse_camera);
        let (grind_held, wingsuit_held, rewind_held) =
            scheme_holds(self.classic, &input, &tricks, self.l2, self.r1, &self.rewind_pad);
        self.state.tricks.classic = self.classic;
        self.state.grind.pad_l2 = grind_held;
        self.state.grind.pad_l2_hold = self.l2_hold;
        self.state.wingsuit.pad_r1 = wingsuit_held;
        self.state.survival.oxygen_pad = OxygenPad { use_oxygen: self.r1, use_oxygen_classic: self.r3 };
        let pad =
            RewindPad { flip_accel: input.matched().flip_acceleration(self.classic), rewind_held, ..self.rewind_pad };
        let gate = if at_start { self.start_gate } else { super::live::StartGate::Free };
        let foot_free = matches!(gate, super::live::StartGate::Free) && !self.reads_released();
        self.foot_inputs(foot_free);
        let released =
            || (ssx_physics::rider::Input::default(), ssx_physics::rider::TrickInput::default(), RewindPad::default());
        let (input, tricks, pad) = match gate {
            super::live::StartGate::Hold => {
                self.state.grind.release_l2();
                self.state.wingsuit.pad_r1 = false;
                self.state.survival.oxygen_pad = OxygenPad::default();
                released()
            }
            super::live::StartGate::Go { pressed } => {
                self.state.grind.release_l2();
                self.state.wingsuit.pad_r1 = false;
                self.state.survival.oxygen_pad = OxygenPad::default();
                let releasing = self
                    .state
                    .start
                    .as_ref()
                    .and_then(|l| l.intro.as_ref())
                    .is_some_and(|i| i.round_hold() == ssx_physics::nis::RoundHold::Held { go: true });
                if releasing {
                    released()
                } else {
                    self.start_gate = super::live::StartGate::Go { pressed: !pressed };
                    let (mut i, t, p) = released();
                    i.jump = !pressed;
                    (i, t, p)
                }
            }
            super::live::StartGate::Free if self.reads_released() => {
                self.state.grind.release_l2();
                self.state.wingsuit.pad_r1 = false;
                self.state.survival.oxygen_pad = OxygenPad::default();
                released()
            }
            super::live::StartGate::Free => (input, tricks, pad),
        };
        let ready = |s: &RiderState| s.start.as_ref().and_then(|l| l.intro.as_ref()).is_some_and(|i| i.in_ready_loop());
        let waiting =
            |s: &RiderState| s.start.as_ref().is_some_and(|l| l.intro.as_ref().map_or(l.idle(), |i| i.waits_for_go()));
        let was_ready = ready(&self.state);
        let was_waiting = waiting(&self.state);
        if let Some(h) = self.heli.as_mut() {
            h.game_loop();
            let (was, was_prepared) = (h.interaction.interact, h.interaction.prepare);
            self.session.heli_interaction(h, &mut self.state, &self.world, &tricks);
            if h.interaction.prepare != was_prepared {
                info!(
                    "Ride step {}: heli interaction: prepare {} (BLN_HeliPrepareForInteraction: the right stick down \
                     on the ground; the helicopter {:.1} m away)",
                    self.steps + 1,
                    if h.interaction.prepare { "on" } else { "off" },
                    h.interaction.avoid_distance
                );
            }
            if !was && h.interaction.interact {
                info!(
                    "Ride step {}: heli interaction: meeting in {:.1} ticks, kind {:?}",
                    self.steps + 1,
                    h.interaction.time,
                    h.interaction_node.kind
                );
            }
            if self.state.heli.helicopter_interaction {
                info!(
                    "Ride step {}: heli interaction: the trick starts (kind {:?}, rate {:.3})",
                    self.steps + 1,
                    h.interaction_node.kind,
                    self.state.heli.anim_time_scale
                );
            }
        }
        let held = self.reads_released() || gate != super::live::StartGate::Free;
        let r2 = if held { 0.0 } else { self.r2 };
        let (heli, world, steps) = (&mut self.heli, &self.world, self.steps);
        let mut actors = |session: &mut ssx_physics::session::Session, state: &mut RiderState, dt: f32| {
            if let Some(h) = heli.as_mut() {
                let course = session.event.setup.course;
                h.step(&ssx_physics::helicopter::HeliStep {
                    intro: state.start.as_ref().and_then(|l| l.intro.as_ref()),
                    dt,
                    time: (steps + 1) as f32 / SIM_HZ,
                    race_proper_started: session.flow.race_proper_started,
                    track_finished: session.flow.track_finished,
                    remaining: course.map(|c| (1.0 - session.event.progress) * (c.start_y - c.end_y)),
                    target: (state.traj, state.traj_velocity),
                });
                session.heli_physics_queries(h, world);
            }
            session.interaction_toolkit(heli.as_ref(), state, dt);
        };
        let graph = anim.as_deref_mut().map(RiderAnimation::graph_mut);
        let pads = ssx_physics::session::Pads { input, tricks, r2, rewind: pad };
        let e = self.session.simulate_with(&mut self.state, &self.world, pads, graph, &mut actors);
        self.rumble.executed(&self.state.rumble, e.rewind.active);
        if self.session.event.loops != loops {
            self.stream_from_start = true;
        }
        if !in_gameplay && self.state.gameplay.is_some() {
            self.stream_from_start = false;
        }
        // PORT(choice): a test start only (unset in play): at a survive loop's race start the rider is replaced by one
        // placed on a rival's recording S s before its helicopter contact; the console starts every loop at the top.
        if e.race_start
            && self.session.event.loops > 0
            && let Some(before) = super::start::loop_ghost_start(self.session.event.loops)
            && let Some(data) = self.session.heli_jump.as_ref().map(|h| h.data.clone())
            && let Some(mut s) = super::start::ride_from_ghost(
                &self.world,
                self.event_def.as_ref(),
                &self.big_root,
                &data,
                &mut self.session,
                self.heli.as_mut(),
                Some(before),
            )
        {
            s.carry_game_state(&self.state);
            s.score.carry_boost(&self.state.score);
            s.tricks.classic = self.classic;
            s.carry_controller_state(&self.state);
            self.state = s;
            self.curr = self.pose_now();
            (self.prev, self.render) = (self.curr, self.curr);
            info!(
                "Ride step {}: SSX_RIDE_FROM_GHOST_LOOPS: loop {} on the recording",
                self.steps + 1,
                self.session.event.loops
            );
        }
        if let Some(m) = self.map.as_mut() {
            let g = m.gates.update(&mut self.session, self.state.traj);
            if let Some(k) = g.passed {
                let ms = m.gates.times.last().copied().unwrap_or(0);
                let opened = if g.opened { "; the finish opens" } else { "" };
                info!(
                    "Ride step {}: map gate {} of {} passed ({ms} ms){opened}",
                    self.steps + 1,
                    k + 1,
                    m.gates.checkpoints.len()
                );
            }
            if g.time_up {
                info!("Ride step {}: the map's time limit ends the event", self.steps + 1);
            }
            if !m.finished {
                m.player.hash(&self.state);
                let (f, n) = (m.player.fingerprint, m.player.hashed);
                if e.rider_dead.is_some() && e.was_alive {
                    info!(
                        "Ride step {}: map ride: the rider dies at {:.2}; fingerprint {f:016x} over {n} steps",
                        self.steps + 1,
                        self.state.traj
                    );
                }
                if self.session.event.track_finished {
                    m.finished = true;
                    let ms = self.session.event.finish_ms.unwrap_or(0);
                    info!(
                        "Ride step {}: map ride: finish at {:.2}: {ms} ms on the event clock; fingerprint {f:016x} over \
                         {n} steps",
                        self.steps + 1,
                        self.state.traj
                    );
                }
            }
        }
        if was_waiting && !waiting(&self.state) {
            self.go_step = Some(self.steps + 1);
            if let super::live::StartGate::Go { .. } = self.start_gate {
                info!("Ride step {}: the round's start: the GO taken", self.steps + 1);
                self.start_gate = super::live::StartGate::Free;
            }
        }
        if was_ready && !ready(&self.state) {
            info!(
                "Ride step {}: the ready loop ends (GO; this step's controls: A {}, the left stick {:.2} / {:.2})",
                self.steps + 1,
                input.jump,
                input.steer,
                input.tuck - input.brake
            );
        }
        if let Some(v) = ssx_physics::outro::session_vista(&self.session, &self.world.triggers) {
            self.vista = Some(v);
        }
        let intro_now = self.state.start.as_ref().and_then(|l| l.intro.as_ref());
        self.world_hidden = intro_now.is_some_and(|i| i.signals().iter().any(|x| x == "BLN_DisableWorldRender"));
        if let Some(i) = intro_now
            && i.cabin.map(|c| c.index) != self.cabin_seen
        {
            self.cabin_seen = i.cabin.map(|c| c.index);
            info!("Ride step {}: intro {} ({})", self.steps + 1, i.current().node, i.current().sequence);
        }
        if self.world.survival.avalanche.objective_tuning_set.is_some()
            && !was_in_area
            && self.state.avalanche.switches.carving_sensitivity > 0.0
        {
            self.motion_blur_cue -= 1;
        }
        if let Some((set, k)) = avalanche_override() {
            let w = &mut self.state.avalanche.switches;
            (w.tuning_set, w.carving_sensitivity, w.impact_sensitivity) = (set, k, k);
        }
        if let Some(sup) = forced_tricky(self.seconds()) {
            let k = &self.world.tuning.scoring;
            let sc = &mut self.state.score;
            sc.awesome_timer = sc.awesome_timer.max(k.awesome_time);
            if sup {
                (sc.super_activation, sc.super_timer) = (1.0, k.super_awesome_time);
            }
            info!("Ride step {}: test switch: {} forced", self.steps, if sup { "Super Tricky" } else { "Tricky" });
        }
        if self.session.heli_jump.is_some() {
            let nodes = anim.as_deref().map(|a| a.graph().path());
            self.session.heli_contact_query(&self.state, self.heli.as_ref(), nodes.as_deref());
        }
        let r = e.rewind;
        if self.autoplay && !self.autoplay_sat_out {
            let time = (self.steps - self.autoplay_waited) as f32 / SIM_HZ;
            match self.course.as_mut() {
                Some(p) => p.after(&r, time),
                None => self.auto_rewind.after(&r, time),
            }
        }
        if let Some(c) = self.session.controllers.as_ref() {
            let pushes = c.entities.iter().map(|e| e.fx.physics.pushes.len()).sum::<usize>();
            if pushes > self.flare_pushes {
                for e in &c.entities {
                    if let Some(p) = e.fx.physics.pushes.last().filter(|p| p.time > c.time - 0.5 / SIM_HZ) {
                        info!(
                            "Ride step {}: {} pushed at {:.1} (object {:08x}): linear {:.1} m/s, angular {:.1} rad/s",
                            self.steps + 1,
                            e.script,
                            e.position,
                            e.object,
                            p.linear,
                            p.angular
                        );
                    }
                }
                self.flare_pushes = pushes;
            }
        }
        if self.state.score.interaction_capture != 0.0 {
            info!(
                "Ride step {}: interactions bank captured {:+.0} (record kind {:?}, type {})",
                self.steps + 1,
                self.state.score.interaction_capture,
                self.state.score.last_pushed.map(|r| r.kind),
                self.state.score.last_pushed.map_or(-1, |r| r.interaction)
            );
        }
        if !was_janked && self.state.janked.janked {
            info!(
                "Ride step {}: janked (BLN_Janked, JankedDetect 0x82CDF2D8) at {:.1}: frozen until a rewind (L1)",
                self.steps + 1,
                self.state.traj
            );
        }
        self.last_exec = Some(e);
        self.step_ticks = e.dt;
        if let Some(a) = anim {
            a.after_step(&self.state);
            let landing = self.ghost_rumble.step(&self.state);
            let sampled = self.session.recorder.wants_block() && !self.session.recorder.incomplete();
            let (state, graph, posed) = (&self.state, a.graph(), a.posed().0);
            let packed = self.session.hand_rider_block(&e, || {
                ssx_physics::graph::pose_source(state, graph, posed, landing)
                    .map(|src| ssx_formats::ghost::PoseBlock::record(&src))
            });
            if sampled && self.session.recorder.incomplete() {
                match packed {
                    Err(err) => {
                        warn!("ghost recorder: the pose block was not packed ({err:#}): the run is not kept as a ghost")
                    }
                    Ok(()) if e.played.is_some() => warn!(
                        "ghost recorder: the rewound snapshot's pose block was never packed: the run is not kept as a \
                         ghost"
                    ),
                    Ok(()) => {}
                }
            }
            if let Some(pb) = self.pose_blocks.as_mut()
                && let Err(err) = pb.record(self.steps + 1, &self.state, a.graph(), a.posed().0, &e, r.active)
                && pb.failures == 1
            {
                warn!("live: the pose block was not recorded: {err:#}");
            }
        } else {
            self.session.recorder.after_execution(None);
        }
        self.rewinding = r.active;
        if self.state.score.grind_capture > 0.0 {
            self.last_grind_capture = self.state.score.grind_capture;
        }
        if self.state.score.press_capture > 0.0 {
            self.last_press_capture = self.state.score.press_capture;
        }
        if matches!(self.clock, Clock::PerFrame { .. }) {
            log_event(self, &e);
        }
        if e.event.crossed {
            info!(
                "Ride step {}: crossed the finish line at {:.1}, clock {:.3} s (event state {:?})",
                self.steps + 1,
                self.state.traj,
                self.session.event.clock.seconds,
                self.session.event.state
            );
        }
        if let Some(d) = e.rider_dead.filter(|_| e.was_alive && !r.active) {
            info!(
                "Ride step {}: MsgRiderDead {d:?} at {:.1} (event state {:?})",
                self.steps + 1,
                self.state.traj,
                self.session.event.state
            );
        }
        match e.timer {
            DeathTimerEvent::RewoundOutOfDeath => info!("Ride step {}: rewound out of death", self.steps + 1),
            DeathTimerEvent::EventEnds => info!("Ride step {}: the death timer ended the event", self.steps + 1),
            DeathTimerEvent::None => {}
        }
        self.rewind_backwards = r.active && r.speed <= 1.525_878_9e-5;
        if was_air && self.state.state == RideState::Riding && matches!(self.clock, Clock::PerFrame { .. }) {
            let (l, sc) = (&self.state.landing, &self.state.score);
            info!(
                "Ride touchdown after step {}: {:?}, pitch {:+.0} deg, yaw {:+.0} deg, spin {:.0} / flip {:.0} deg",
                self.steps + 1,
                l.quality,
                l.touchdown_pitch.to_degrees(),
                l.touchdown_spin.to_degrees(),
                (sc.spin_fs + sc.spin_bs).to_degrees(),
                (sc.flip_fwd + sc.flip_bwd).to_degrees(),
            );
        }
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        self.step_ms = if self.steps == 0 { ms } else { self.step_ms + 0.05 * (ms - self.step_ms) };
        self.distance += f64::from(before.distance(self.state.position));
        self.steps += 1;
        self.audio_tag_log.record(self.steps, &self.state.audio_tags);
        if self.scripted()
            && let Some(times) = back_script()
        {
            let t = self.seconds();
            self.back_held = times.iter().any(|&b| t > b && t <= b + 1.0 / SIM_HZ);
        }
        (self.back_press, self.back_was) = (self.back_held && !self.back_was, self.back_held);
        self.prev = self.curr;
        self.curr = match self.session.buffer.playback() {
            Some((a, b, alpha)) => {
                playback_pose(a, b, alpha, self.contact_now(), (self.warps_now(), self.hide_goggles_now()))
            }
            None => self.pose_now(),
        };
        clock_dt
    }

    fn bind_after_head(&mut self, head: &ssx_physics::session::FrameHead, mut anim: Option<&mut RiderAnimation>) {
        if head.survive != ssx_physics::session::survive::SurviveStep::None
            && let Some(l) = self.session.survive.as_ref()
        {
            let nis = match head.survive {
                ssx_physics::session::survive::SurviveStep::Outro => l.outro.clone(),
                _ => l.intro.clone(),
            };
            let warps = self.heli.as_ref().map_or(0, |h| h.warp_state.count);
            let heli = self.state.start.as_ref().and_then(|l| l.intro.as_ref()).map(|i| {
                let mut h = ssx_physics::helicopter::Helicopter::with_flight(i, self.heli_flight.clone());
                h.warp_state.count = warps;
                h
            });
            info!(
                "Ride step {}: survive loop {:?} ({}; loops {}, lap {}, health {:.2})",
                self.steps + 1,
                head.survive,
                nis.as_ref().map_or("the default level start", |i| i.nis.binding.as_str()),
                self.session.event.loops,
                self.state.survival.lap_count,
                self.state.survival.health
            );
            (self.bind.graph, self.bind.heli) = (Some(("survive loop", HeldGraph::Nis(nis))), Some(heli));
            self.take_bind(anim.as_deref_mut());
        }
        let end_nis = self.session.objectives.as_ref().and_then(|o| {
            o.effects.iter().find_map(|(_, e)| match e {
                ssx_physics::objectives::Effect::PlayNis(r) if r.name == ssx_assets::nis::TUTORIAL_END_BINDING => {
                    Some(r.name.clone())
                }
                _ => None,
            })
        });
        if let Some(binding) = end_nis.filter(|_| self.state.start.is_none()) {
            let event = self.event_def.as_ref().map_or("", |d| d.name.as_str());
            let (at, heading) = self.spawn;
            let q = ssx_physics::spawn::level_start_orientation(&self.world, at, heading);
            let ground = self.world.collision.ray_cast(at, -Vec3::Y, 20_000.0).map_or(at, |h| h.point + Vec3::Y);
            let ahead = self.session.sequence_nis.as_ref().filter(|n| n.binding == binding);
            let read_ahead = ahead.is_some_and(|n| n.read_started());
            let assets = match ahead {
                Some(n) => n.take(),
                None => ssx_physics::outro::prepare_sequence(&self.big_root, event, &self.character, "", &binding),
            };
            let bound = assets.and_then(|a| {
                let n = ssx_physics::outro::start_sequence(&self.world, &self.state, a.clone(), at, q, ground)?;
                Ok((a, n))
            });
            match bound {
                Ok((assets, state)) => {
                    self.intro_graph = false;
                    info!(
                        "Ride step {}: end NIS {} bound (read ahead: {read_ahead}), the rider from {:.1} to {:.2}",
                        self.steps + 1,
                        assets.nis.binding,
                        self.state.traj,
                        state.traj
                    );
                    self.bind.state = Some(state);
                    self.bind.graph = Some(("end NIS", HeldGraph::Assets(assets)));
                    self.take_bind(anim.as_deref_mut());
                }
                Err(e) => warn!("end NIS: {e:#}"),
            }
        }
        if self.session.event_ended && self.session.heli_jump.as_ref().is_none_or(|h| h.outro.is_none()) {
            self.outro_after_head();
            self.take_bind(anim.as_deref_mut());
        }
        if self.session.heli_jump.is_some() {
            if let Some(err) = &head.heli_jump_error {
                warn!("heli jump: {err}");
            }
            let u = head.heli_jump;
            if u.intercept_changed
                && let Some(h) = self.session.heli_jump.as_ref()
            {
                info!("Ride step {}: heli jump assistance {:?}", self.steps + 1, h.intercept);
            }
            if u.outro
                && let Some(assets) = self.session.heli_jump.as_ref().and_then(|h| h.outro.clone())
            {
                self.cabin_seen = (!assets.nis.cabin.is_empty()).then_some(0);
                let (move_to, warps) = self.heli.as_ref().map_or((None, 0), |h| (h.move_to, h.warp_state.count));
                let heli = self.state.start.as_ref().and_then(|l| l.intro.as_ref()).map(|i| {
                    let mut h = ssx_physics::helicopter::Helicopter::with_flight(i, self.heli_flight.clone());
                    h.move_to = move_to.or(h.move_to);
                    h.warp_state.count = warps;
                    h
                });
                (self.bind.graph, self.bind.heli) =
                    (Some(("heli jump", HeldGraph::Assets(assets.clone()))), Some(heli));
                self.take_bind(anim);
                info!(
                    "Ride step {}: heli jump — BLN_PlayerHeliContact, {} at worlds_heli_end_location ({} → {}), \
                     BLN_AllowRaceEnd",
                    self.steps + 1,
                    assets.nis.binding,
                    assets.nis.ready.node,
                    assets.nis.jump.node
                );
            }
        }
        if let Some(h) = self.heli.as_mut() {
            self.session.drive_helicopter(h);
        }
    }

    fn take_bind(&mut self, anim: Option<&mut RiderAnimation>) {
        let held = std::mem::take(&mut self.bind);
        if let Some(state) = held.state {
            self.state = state;
        }
        if let Some(heli) = held.heli {
            self.heli = heli;
        }
        let (Some((site, graph)), Some(a)) = (held.graph, anim) else { return };
        let set = match &graph {
            HeldGraph::Nis(nis) => a.graph_mut().set_intro(&self.big_root, nis.as_deref().map(|i| &i.nis)),
            HeldGraph::Assets(assets) => a.graph_mut().set_intro_assets(&self.big_root, Some(assets)),
        };
        if let Err(e) = set {
            warn!("{site}: the rider's NIS graph failed ({e:#})");
        }
    }

    fn contact_now(&self) -> CasterContact {
        CasterContact::step(self.curr.contact, &self.state, self.rewind_backwards)
    }

    fn warps_now(&self) -> u32 {
        self.curr.warps.wrapping_add(u32::from(self.state.warped_this_frame))
    }

    fn hide_goggles_now(&self) -> bool {
        super::clock::hide_goggles(&self.state, &self.session.nis_events)
    }

    fn pose_now(&self) -> Pose {
        pose_of(&self.state, self.contact_now(), self.warps_now(), self.hide_goggles_now())
    }

    fn log_messages(&mut self) {
        use ssx_physics::objectives::Effect;
        let Some(o) = self.session.objectives.as_ref() else { return };
        if o.runner.time == self.messages_logged {
            return;
        }
        self.messages_logged = o.runner.time;
        for (objective, e) in &o.effects {
            let what = match e {
                Effect::TutorialMessage { body, seconds, .. } => format!("tutorial message {body} ({seconds} s)"),
                Effect::TutorialPopup(text) => format!("tutorial popup {text}"),
                Effect::ObjectiveMessage { title, body, seconds, .. } => {
                    format!("objective message {title} / {body} ({seconds} s)")
                }
                Effect::ObjectiveMessageHide => "objective message hidden".to_string(),
                _ => continue,
            };
            info!("Ride step {}: {objective}: {what}", self.steps + 1);
        }
    }

    pub(super) fn shade_query(&self, q: Option<&crate::particles::shadow_query::PlayerShadowQuery>) -> Option<f32> {
        static MODE: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
        let forced = *MODE.get_or_init(|| match std::env::var("SSX_SHADE_QUERY").as_deref() {
            Ok("cpu") => Some(true),
            Ok("gpu") => Some(false),
            _ => None,
        });
        if forced.unwrap_or(self.autoplay) { None } else { q.map(|q| q.value) }
    }
}

fn log_event(ride: &Ride, e: &Execution) {
    let (s, ev, step) = (&ride.state, &ride.session.event, ride.steps + 1);
    if e.race_start {
        info!("Ride step {step}: MsgTriggerRaceStart, the event clock runs ({:?})", ev.setup.event_type);
    }
    if let Some((k, ms)) = e.event.split {
        info!("Ride step {step}: split {k} at {:.2} s", ms as f32 / 1000.0);
    }
    if e.event.results
        && let Some(r) = &ev.result
    {
        info!(
            "Ride step {step}: results: time {:.3} s, points {}, place {:?} of {}, medal {:?}{}",
            r.time_ms as f32 / 1000.0,
            r.points,
            r.rank.map(|k| k + 1),
            r.rivals.len() + 1,
            r.medal,
            if r.failed { " (failed)" } else { "" }
        );
    }
    if s.score.press_capture > 0.0 {
        info!("Ride step {step}: board press scored {:.0}", s.score.press_capture);
    }
    for b in ride.session.bots.iter().flat_map(|r| r.bots.iter()).filter(|b| b.trigger_wipeout) {
        info!(
            "Ride step {step}: bot {} BLN_TriggerWipeout (contacts within 0.75 m: {}; its VEC_Velocity {:.1} m/s)",
            b.replay.id,
            b.contacts,
            b.velocity * 60.0
        );
    }
}
