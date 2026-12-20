use super::on_foot::{Foot, foot_flow, on_foot_step};
use super::*;

pub fn step(s: &mut RiderState, w: &World, input: &Input, dt: f32) {
    step_with(s, w, input, &TrickInput::default(), dt);
}

pub fn step_with(s: &mut RiderState, w: &World, input: &Input, tricks: &TrickInput, dt: f32) {
    step_full(s, w, input, tricks, dt, StepContext::default());
}

pub fn resolve_item_flags(s: &mut RiderState, w: &World) {
    if s.props_resolved {
        return;
    }
    s.wingsuit.enabled = w.survival.item_enabled(crate::character::SLOT_WINGSUIT);
    s.props_resolved = true;
}

#[derive(Default)]
pub struct StepContext<'a> {
    pub graph: Option<&'a mut RiderGraph>,
    pub rewind: Option<crate::rewind::RewindStep>,
    pub flow: GameFlowFlags,
    pub avalanche: Option<&'a mut crate::avalanche::AvalancheSim>,
    pub workers: Option<&'a dyn crate::workers::Workers>,
}

pub fn avalanche_inputs(
    s: &RiderState,
    prev_spray: &Spray,
    prev_vel: Vec3,
    warped: bool,
    dt: f32,
) -> crate::avalanche::SimInputs {
    let (board_pos, board_z) = board_joint(s);
    crate::avalanche::SimInputs {
        dt,
        pos: s.traj,
        vel: s.traj_velocity,
        prev_vel,
        stopped: s.stopped,
        warped,
        in_air: s.bln_in_air(),
        big_landing: s.score.is_big_landing,
        ground_valid: s.contact.is_some(),
        ground_normal: s.ground_normal,
        spray: prev_spray.carving,
        snow_coverage: s.weights[SNOW_COVERAGE],
        descent: s.score.descent,
        ice_spray: prev_spray.ice,
        ice_weight: s.weights[ICE],
        powder_weight: s.weights[crate::surface::POWDER],
        board_pos,
        board_z,
        switches: s.avalanche.switches,
        snow_depth: s.surface.snow_depth,
    }
}

pub fn board_joint(s: &RiderState) -> (Vec3, Vec3) {
    let (_, z) = board_axes(s);
    if let Some((p, _)) = s.board_particle.placement {
        return (p + s.correction_shift, z);
    }
    if s.graph.driven { (s.traj + s.graph.board_offset, z) } else { (s.position, z) }
}

pub(super) fn avalanche_gather(s: &mut RiderState, w: &World, x: &mut StepContext) {
    particle_gather(s, w, x.avalanche.as_deref_mut());
}

pub fn particle_gather(s: &mut RiderState, w: &World, mut sim: Option<&mut crate::avalanche::AvalancheSim>) {
    s.board_particle.rig_op_view();
    let set = s.avalanche.switches.tuning_set;
    if let Some(sim) = sim.as_deref_mut() {
        sim.gather_spray_records(&w.tuning.avalanche);
    }
    s.board_particle.update_record(&w.tuning.board_particle, set, sim.as_deref_mut());
    if let Some(sim) = sim.as_deref_mut() {
        let (board_pos, board_z) = board_joint(s);
        let sa = s.grind.sa.as_deref().unwrap_or(grind::surface_analysis::initial());
        sim.gather(&w.tuning.avalanche, s.traj, board_pos, board_z, Some(sa));
    }
    s.board_particle.spawn_or_clear(sim.as_deref_mut());
    if let Some(sim) = sim {
        s.avalanche.published = sim.published(&w.tuning.avalanche);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StepEvents {
    pub rider_dead: Option<RiderDead>,
    pub race_start: bool,
    pub rider_land: Option<f32>,
}

pub fn step_full(
    s: &mut RiderState,
    w: &World,
    input: &Input,
    tricks: &TrickInput,
    dt: f32,
    x: StepContext,
) -> StepEvents {
    step_with_trigger(s, w, input, tricks, if tricks.tweak { 1.0 } else { 0.0 }, dt, x)
}

pub fn step_with_trigger(
    s: &mut RiderState,
    w: &World,
    input: &Input,
    tricks: &TrickInput,
    r2: f32,
    dt: f32,
    x: StepContext,
) -> StepEvents {
    if dt.abs() <= TINY {
        return StepEvents::default();
    }
    s.audio_tags.clear();
    s.carving.subject_update = false;
    if let Some(sig) = x.graph.as_ref().and_then(|g| g.signature()) {
        s.tricks.signature = sig;
    }
    resolve_item_flags(s, w);
    let (walking, flying) = match s.foot.as_deref() {
        Some(f) => (f.walk.is_some(), f.flying.is_some().then_some(f.pad.gear)),
        None => (false, None),
    };
    let idle = (Input::default(), TrickInput::default());
    let flight;
    let (input, tricks, r2) = match (walking, flying) {
        (true, _) => {
            s.grind.release_l2();
            s.wingsuit.pad_r1 = false;
            (&idle.0, &idle.1, 0.0)
        }
        (false, Some(gear)) => {
            s.grind.release_l2();
            s.wingsuit.pad_r1 = gear;
            s.wingsuit.hold &= s.state.is_wingsuit();
            flight = Input { jump: false, dpad: Vec2::ZERO, dpad_held: false, ..*input };
            (&flight, &idle.1, 0.0)
        }
        (false, None) => (input, tricks, r2),
    };
    s.impacts = 0;
    let in_air = s.bln_in_air();
    let nis = x.flow.nis_active || s.start.is_some();
    let raw_stick = input.stick();
    let matched = crate::graph::stick_axes(raw_stick);
    s.pad_stick = match s.reverse_camera {
        Some(camera) => reverse_camera_stick(matched, camera, s.alignment_frame, s.kin.fwd, s.traj_velocity),
        None => matched,
    };
    let mut input = input.with_stick(s.pad_stick);
    if s.reverse_camera.is_some() && w.tuning.executable.reverse_camera_swaps_dpad() {
        input.dpad = -input.dpad;
    }
    let input = &input;
    let stick = s.pad_stick;
    let job = s.grind.feature.prepare(&surface_analysis_inputs(s, w, dt));
    let head = Head { input, raw_stick, stick, in_air, nis, r2, dt };
    let workers = x.workers;
    let (sa_next, (events, gather)) =
        crate::workers::join(workers, || job.run(&w.collision), || step_after_dispatch(s, w, tricks, head, x));
    if gather {
        s.grind.sa = Some(std::sync::Arc::new(sa_next));
    }
    events
}

pub fn surface_analysis_inputs(s: &RiderState, w: &World, dt: f32) -> grind::surface_analysis::DispatchInputs {
    grind::dispatch_inputs(
        &s.grind,
        &grind::DispatchState {
            r: &w.props,
            traj: s.traj,
            velocity: s.traj_velocity,
            orientation: s.traj_orientation * Quat::from_rotation_y(-FRAC_PI_2),
            in_air: s.bln_in_air(),
            ballistic: &s.ballistic,
            l2: s.grind.l2_hold,
            dt,
        },
    )
}

#[derive(Clone, Copy)]
struct Head<'a> {
    input: &'a Input,
    raw_stick: Vec2,
    stick: Vec2,
    in_air: bool,
    nis: bool,
    r2: f32,
    dt: f32,
}

fn step_after_dispatch(
    s: &mut RiderState,
    w: &World,
    tricks: &TrickInput,
    head: Head,
    mut x: StepContext,
) -> (StepEvents, bool) {
    let Head { input, raw_stick, stick, in_air, nis, r2, dt } = head;
    let t = &w.tuning;
    (s.grind.button, s.grind.l2_hold) = (s.grind.pad_l2, s.grind.pad_l2_hold);
    (s.wingsuit.hold_prev, s.wingsuit.hold) = (s.wingsuit.hold, s.wingsuit.pad_r1);
    s.grind.stick = crate::steering::stick_angle_and_magnitude(stick);
    let cached = (s.traj_velocity, s.traj_cached, s.traj_cached_prev);
    let start = StepStart { velocity: s.traj_velocity, wipeout: s.landing.tumbling, raw_stick };
    s.warped_this_frame = false;
    if let Some(ls) = s.start.as_mut() {
        ls.nis_scene_op();
    }
    let a_prev = s.jump.held;
    s.jump.prewind.tick(crate::tricks::PadSample::new(tricks));
    let prewind_release = s.jump.prewind.release && !s.tricks.classic;
    let prev_spray = s.spray;
    s.spray = Spray::default();
    s.survival.init_outputs(&t.survival, &w.props);
    s.rumble.reset_motors();
    s.survival.shade = match (s.survival.temperature_enabled, s.survival.shade_query, w.survival.sun) {
        (false, ..) => 1.0,
        (true, Some(q), _) => q.clamp(0.0, 1.0),
        (true, None, Some(sun)) => crate::survival::shade_value(&w.collision, s.traj, sun),
        (true, None, None) => 1.0,
    };
    update_prewind(s, w, input, s.jump.prewind.hold, dt);
    update_player_speed(s, in_air);
    let grid = w.collision.boundary.as_ref();
    s.boundary.update(&t.player.out_of_bounds, grid, s.traj_cached, s.traj_velocity, dt);
    let r = &w.props;
    grind::player_update(
        &mut s.grind,
        &grind::PlayerUpdateInputs {
            c: &w.collision,
            steering: &t.grind_steering,
            in_air,
            nis,
            traj: s.traj,
            velocity: s.traj_velocity,
            k_h_air: r.k_h_air,
            k_v_air: r.k_v_air,
            g_air: r.g_air.y.abs(),
            in_wingsuit: s.wingsuit.signal,
            board_particle: s.board_particle.enabled,
            boundary_wind: s.boundary.wind,
            dt,
        },
    );
    let boost_request = BoostRequest {
        requested: crate::tricks::boost_requested(s.tricks.classic, tricks),
        in_air,
        player_speed: s.player_speed,
        crashed: carving_crashed(s, in_air),
        awesome: s.score.is_awesome,
    };
    s.boost.update(&mut s.score.boost, &w.props, &boost_request, dt);
    s.boost.modifier = if s.tricks.classic { if tricks.x { 1.0 } else { 0.0 } } else { r2.clamp(0.0, 1.0) };
    let a_release = s.jump.held && !input.jump;
    let recovery_input =
        crate::tricks::wipeout_recovery_input(prewind_release, a_release, s.tricks.classic, tricks, s.score.boost);
    s.jump.update(input.jump, prewind_release, s.close.is_very_close, dt, &t.player);
    s.jump.update_compression(input.jump, tricks.right_stick.y, dt, &t.player);
    if s.death.is_alive() && !in_air {
        s.last_safe_ground = s.traj;
        if s.track_started && s.close.is_very_close && s.contact.is_some() {
            s.lowest_ground_height = s.lowest_ground_height.min(s.traj.y);
        }
    }
    let raises_descent = s.death.raises_descent();
    if s.uber_trigger && !s.uber_trigger_seen {
        s.uber_gate_timer = UBER_CRASH_GATE_TICKS;
    }
    s.uber_trigger_seen = s.uber_trigger;
    s.uber_gate_timer -= dt;
    let running = s.track_started && !x.flow.track_finished && !nis;
    // PORT(choice): a package's `gear.neverWears`, or its switch for one piece of gear (single player), stops that
    // piece's wear decrement: the wingsuit's (0x82CF4AA0), the ice axe's (0x82CF4B78), the armour's (0x82CF6A30;
    // the armour still takes every damage), the batteries' (0x82CF4C88) and the oxygen tank's (0x82CF8788; its use
    // still gives the oxygen). The console always wears them; the rates are data a patch can lower but never stop.
    let kept = s.gear_kept(w);
    if s.gear_kept_now.is_some() {
        s.survival.refill(&kept, &w.props);
        if kept.wingsuit {
            s.wingsuit.effectiveness = 1.0;
        }
    }
    let started = s.track_started;
    let run_flags = crate::survival::RunFlags { started, finished: x.flow.track_finished, nis, kept };
    let impact = crate::survival::ImpactInputs {
        this_frame: s.impact.impact_this_frame,
        speed: s.impact.impact_speed,
        pre_velocity: s.impact.pre_impact_velocity,
        uber_bail: s.landing.uber_crash && matches!(s.landing.uber_recovery, UberRecovery::Sliding),
    };
    let (st, ds) = (&t.survival, &w.survival);
    s.survival.update_health(st, &w.props, ds, run_flags, impact, dt);
    s.wingsuit.wear(&t.wingsuit, &w.props, running && !kept.wingsuit, dt * (s.survival.lap_count + 1) as f32);
    let tsd = s.death.time_since_death;
    s.survival.ice_axe_wear(st, &w.props, run_flags, s.ice_axe.chop(), dt);
    s.survival.update_temperature(st, &w.props, ds, run_flags, tsd, dt);
    s.survival.update_oxygen(st, &w.props, ds, run_flags, s.player_speed, s.tricks.classic, tsd, dt);
    s.survival.update_batteries(st, &w.props, run_flags, dt);
    let race_start = !s.track_started && s.trigger_go;
    if race_start {
        s.force_race_end_timer = t.player.force_race_end_max_time * TICKS_PER_SECOND;
    }
    s.track_started = s.track_started || s.trigger_go;
    finish_force_stop(s, t, x.flow.track_finished, dt);
    s.wingsuit.decay_handles(&t.wingsuit, dt);
    let carve_y = input.carve_stick_y(s.tricks.classic);
    s.stick_y_filtered = carve_y + (s.stick_y_filtered - carve_y) * (-0.11 * dt).exp();
    let ctx = trick_context(s, s.bln_in_air());
    if is_scoring_wipeout(s, in_air) {
        s.tricks.scene_op_reset(&t.tricks, tricks, &ctx, dt);
    } else {
        s.tricks.scene_op(&t.tricks, tricks, &ctx, dt);
    }
    let flow = GameFlowFlags { nis_active: nis, ..x.flow };
    let rider_dead = s.death.update_health(s.track_started, &flow, dt);
    let rider_dead = rider_dead.or(s.death.update_vitals(&vitals(s, w), dt));
    (s.wingsuit.race_proper_started, s.wingsuit.force_descent_in_air) =
        (x.flow.race_proper_started, x.flow.force_descent_in_air);
    (s.air_jumped, s.jump.take_off) = (false, false);
    let dt = x.rewind.as_ref().map_or(dt, |r| r.delta_ticks);
    if let Some(sim) = x.avalanche.as_deref_mut() {
        let i = avalanche_inputs(s, &prev_spray, sim.inputs.vel, false, dt);
        sim.dispatch(&t.avalanche, i, &w.collision);
    }
    s.board_particle.dispatch(&w.collision, s.traj, dt);
    let handover = match &s.start {
        Some(ls) if ls.trigger_stop => {
            s.start = None;
            true
        }
        Some(_) => {
            let go = GoInputs {
                a_press: input.jump && !a_prev,
                right_stick: tricks.right_stick,
                get_going: get_going(s.reverse_camera.is_some(), raw_stick, s.stick_prev),
            };
            let scoring = (cached, raises_descent);
            return level_start_step(s, w, (input, tricks, &go), (&start, scoring), dt, x, rider_dead);
        }
        None => false,
    };
    let mounted = match foot_flow(s, w, x.flow.track_finished, raw_stick, dt) {
        Foot::Board => false,
        Foot::Mounted => true,
        Foot::Walking => {
            on_foot_step(s, &start, dt, &mut x);
            let touched = s.score.has_touched_ground;
            scoring_op(s, w, input, (cached, raises_descent), &x, dt);
            if s.foot.as_ref().and_then(|f| f.walk).is_some_and(|w| !w.grounded) {
                s.score.has_touched_ground = touched;
            }
            spq(s, w, dt, None);
            s.traj_cached_prev = s.traj_cached;
            s.traj_cached = s.traj;
            s.rumble.cache_velocity(s.traj_velocity);
            avalanche_gather(s, w, &mut x);
            s.heading = (s.traj_orientation * Vec3::X).try_normalize().unwrap_or(s.heading);
            s.position = s.board_point();
            s.stick_prev = raw_stick;
            s.msg_rider_land = None;
            return (StepEvents { rider_dead, race_start, rider_land: None }, true);
        }
    };
    if s.graph.driven
        && let UberRecovery::GettingUp(_) = s.landing.uber_recovery
    {
        s.landing.uber_recovery = UberRecovery::GettingUp(s.graph.recover_ticks);
        if !s.board_particle.stay_dead && s.graph.recover_ticks >= UBER_RECOVER_TRIGGER_CLEAR_TICKS {
            (s.landing.uber_crash, s.uber_trigger) = (false, false);
        }
    }
    let enter_gameplay = handover || mounted || x.rewind.is_some_and(|r| r.terminating);
    if enter_gameplay {
        s.gameplay = Some(GameplayNode::new());
        s.ice_axe.enter_gameplay();
        if mounted
            && s.velocity.length() * TICKS_PER_SECOND > crate::foot::RIDE_ON_SPEED
            && let Some(g) = x.graph.as_deref_mut()
        {
            g.restart();
        }
    }
    let (before, goofy_before) = (s.state, s.goofy);
    let in_air = s.in_air();
    s.reentry = None;
    let (carving, taken) = if enter_gameplay {
        s.tricks.fresh_ride();
        conduit_init(s, w, dt);
        if s.flying_off_foot() {
            (s.state, s.first_air_tick, s.stopped, s.state_airborne) = (RideState::Airborne, true, false, true);
        }
        (None, true)
    } else {
        transition(s, w, raw_stick, dt, x.graph.is_some())
    };
    let air_node = |st: RideState| matches!(st, RideState::Airborne | RideState::Jump);
    if enter_gameplay && air_node(s.state) && s.heli_trick.is_none() {
        if s.janked.janked {
            enter_janked_in_air(s);
        } else {
            s.tricks.enter_air_node(s.state == RideState::Jump);
        }
    }
    s.on_ground = s.state == RideState::Riding;
    if let Some(uber) = carving {
        carving_first_update(s, w, uber, dt);
    }
    let running = x.graph.as_deref().map(|g| g.running_nodes(dt));
    s.aerial_correction_pending = false;
    let rc = wingsuit_flow::RestContext {
        in_air,
        flags: (recovery_input, x.flow.track_finished),
        stick: raw_stick,
        graph: x.graph.is_some(),
        running: running.as_deref(),
    };
    let (dp, root, simulated) = node_motion(s, w, input, &rc, dt);
    let riding_node = s.state == RideState::Riding && s.get_going.is_none();
    if !riding_node || s.reentry.is_some() {
        s.tricks.leave_riding_node();
    }
    if riding_node {
        s.tricks.riding_node_update(dt);
    }
    let mirror_rebuild = s.goofy != goofy_before
        && !taken
        && air_node(before)
        && air_node(s.state)
        && !s.janked.janked
        && s.heli_trick.is_none();
    if mirror_rebuild {
        s.tricks.mirror_rebuild(s.state == RideState::Jump);
    }
    let jump_start_air =
        s.state == RideState::Jump && s.jump.take_off && in_air && !s.jump_airborne && !s.janked.janked;
    let jump_end = JUMP_END_WINDOW_TICKS - (s.jump_ticks - dt) < dt;
    if s.state == RideState::Jump && !s.jump_airborne && !mirror_rebuild && (jump_end || jump_start_air) {
        s.tricks.enter_jump_airborne();
    }
    let air_tricks_left = if mirror_rebuild || jump_start_air { Some(dt) } else { air_tricks_ticks(s, dt) };
    if s.state == RideState::Jump && (mirror_rebuild || jump_end || jump_start_air) {
        (s.jump_airborne, s.state_airborne) = (true, true);
    }
    if !s.janked.janked && s.heli_trick.is_none() && air_node(s.state) {
        s.tricks.air_node_update(dt);
    }
    if !s.janked.janked
        && let Some(left) = air_tricks_left
    {
        let ctx = TrickContext { air_jump: s.air_jumped, ..trick_context(s, true) };
        s.tricks.flow(&ctx, left);
    }
    if let Some(v) = s.tricks.uber_trigger_tag.take() {
        s.uber_trigger = v;
    }
    s.uber_trigger = s.landing.uber_crash || (s.in_air() && s.uber_trigger);
    if s.state == RideState::Riding && !s.janked.janked && s.get_going.is_none() {
        let g = &mut s.tricks.grind;
        let bailing = s.carving.subject_vars.bail_on_landing;
        if !g.is_grind_trick() && g.starting && !s.stopped && !bailing && !s.landing.uber_crash {
            g.enter();
        }
        let double = s.tricks.double_input_gesture();
        let pad_end = s.tricks.pad_grab_end();
        let (node, ticks) = (s.tricks.grind.node, s.tricks.grind.node_ticks);
        let advanced = node == grind::tricks::GrindNode::Exit && grind::tricks::EXIT_END_TICKS - ticks > 0.0;
        let ev = s.tricks.grind.flow(s.grind.is_grinding(), double, pad_end, dt);
        if ev.grab_reset {
            s.tricks.enter_grind_exit();
        }
        if ev.ground_trick_reset {
            s.tricks.leave_trick_grind(advanced);
            s.nested_stable = true;
        }
    } else if s.tricks.grind.abort() {
        s.tricks.trick_grind_exited();
    }
    if s.on_ground {
        s.ride_ticks += dt;
    } else {
        s.air_ticks += dt;
    }
    let mut audio_tags = Vec::new();
    let aerial_layer = s.wingsuit.aerial_layer.take().map(|(o, goofy)| {
        let mut l = o.signals().to_vec();
        l.push(("BLN_Goofy", f32::from(u8::from(goofy))));
        l
    });
    let (dp, root) = match x.graph.as_deref_mut() {
        Some(g) => {
            let layer = aerial_layer.as_deref().unwrap_or(&[]);
            let carving = simulated.contains(&"CarvingControllerAsset");
            let ground = g
                .ground_joint()
                .filter(|_| carving)
                .map(|j| (j, s.alignment * Vec3::Y * s.carving.riding_height, carving_trajectory(s)));
            let physics = step_physics(s.traj_orientation, dp, rig_op_rotation(s, root), simulated, layer, ground);
            s.tricks.left_capture(&g.path_nodes());
            g.update_controllers(s, input, tricks, &start, dt, Some(physics));
            s.transition_correction = g.transition_correction();
            s.tricks.left_step(Some(g.updated_nodes()), dt);
            audio_tags = g.take_audio_tags();
            resolve_root_motion(s, g.root_motion(), (dp, root), dt)
        }
        None => {
            s.tricks.left_step(None, dt);
            (dp, root)
        }
    };
    if let Some(v) = s.tricks.uber_trigger_tag.take() {
        s.uber_trigger = s.landing.uber_crash || (s.in_air() && v);
    }
    s.audio_tags.extend(audio_tags);
    if let Some(g) = s.gameplay.as_mut() {
        if g.tags.update(g.ticks) {
            let mut saved = false;
            for (_, e) in g.tags.process() {
                TRIGGER_GO_TAG.on(e, &mut s.trigger_go, &mut saved);
            }
        }
        g.ticks += dt;
        s.ice_axe.layers_update(w.survival.slots[crate::character::SLOT_ICE_AXE], dt);
    }
    let node = match s.state {
        RideState::WingsuitEnter => Some(crate::wingsuit::WingsuitNode::Enter),
        RideState::WingsuitFly => Some(crate::wingsuit::WingsuitNode::Fly),
        RideState::WingsuitExit => Some(crate::wingsuit::WingsuitNode::Exit),
        _ => None,
    };
    s.wingsuit.handle_tags(&w.tuning.wingsuit.flow, node, s.wingsuit.ticks);
    rig_ops(s, w, dp, root, dt);
    let was_recover = s.graph.uber_recover;
    s.graph = match x.graph.as_deref_mut() {
        Some(g) => g.finish(s),
        None => GraphFeedback::default(),
    };
    if let Some(g) = x.graph.as_deref_mut() {
        s.landing.is_in_rock_slide = carving::rock_slide_tags(s.landing.is_in_rock_slide, &g.take_transition_tags());
    }
    if let Some(g) = x.graph.as_deref_mut() {
        crate::driver::AttachmentDriver::on_events(&mut s.attachment, &g.take_driver_events());
        crate::driver::PinTrajectoryDriver::on_events(&mut s.pin, &g.take_pin_events());
        let queued = g.take_queued_queries();
        s.queued_queries.extend(queued.iter().filter_map(|t| crate::query::QueryTask::from_name(t)));
        if let Some(d) = s.attachment.as_mut() {
            d.source = d.tag.source_joint.as_deref().and_then(|j| g.joint_below_trajectory(j));
        }
    }
    if s.graph.driven && s.graph.uber_recover {
        if !was_recover {
            s.board_particle.stay_dead = should_stay_dead_once_tumbled(s);
        }
        s.board_particle.recover_tag(s.graph.recover_ticks);
    }
    scoring_op(s, w, input, (cached, raises_descent), &x, dt);
    if s.tricks.script_tags().bail_exit {
        on_bail_exit(s);
    }
    spq(s, w, dt, Some(()));
    s.traj_cached_prev = s.traj_cached;
    s.traj_cached = s.traj;
    s.rumble.cache_velocity(s.traj_velocity);
    avalanche_gather(s, w, &mut x);
    s.heading = (s.alignment * Vec3::X).try_normalize().unwrap_or(s.heading);
    s.position = s.board_point();
    s.stick_prev = raw_stick;
    let rider_land = s.msg_rider_land.take();
    (StepEvents { rider_dead, race_start, rider_land }, true)
}

pub(super) fn node_motion(
    s: &mut RiderState,
    w: &World,
    input: &Input,
    rc: &wingsuit_flow::RestContext,
    dt: f32,
) -> (Vec3, Option<Quat>, &'static [&'static str]) {
    if s.heli_trick.is_some() {
        return heli_trick::motion(s, w, input, rc, dt);
    }
    if s.janked.janked && !s.state.is_wingsuit() && s.get_going.is_none() {
        let out = janked_motion(s, w, input, dt, rc.running);
        if s.state == RideState::Riding {
            return match wingsuit_flow::riding_chain(s, w, input, rc.in_air, dt, out.0) {
                Some((dp, root)) => (dp, Some(root), wingsuit_flow::WINGSUIT_CLASSES),
                None => out,
            };
        }
        return out;
    }
    if wingsuit_flow::blends_motion(s) {
        let (dp, root) = wingsuit_flow::motion(s, w, input, rc, dt);
        return (dp, root, wingsuit_flow::WINGSUIT_CLASSES);
    }
    let out = if s.get_going.is_some() {
        get_going_motion(s, w, input, rc.flags, dt, rc.running)
    } else {
        match s.state {
            RideState::Riding => (ride(s, w, input, rc.flags, dt), None, CARVING),
            RideState::Airborne | RideState::Jump => (air(s, w, input, dt), None, AERIAL),
            RideState::WingsuitEnter | RideState::WingsuitFly | RideState::WingsuitExit => (Vec3::ZERO, None, AERIAL),
        }
    };
    if s.state == RideState::Riding && s.get_going.is_none() {
        match wingsuit_flow::riding_chain(s, w, input, rc.in_air, dt, out.0) {
            Some((dp, root)) => (dp, Some(root), wingsuit_flow::WINGSUIT_CLASSES),
            None => out,
        }
    } else {
        wingsuit_flow::update_chain(s, w, input, rc.in_air, dt);
        out
    }
}

pub(super) fn rest_motion(
    s: &mut RiderState,
    w: &World,
    input: &Input,
    rc: &wingsuit_flow::RestContext,
    rest: f32,
) -> (Vec3, Option<Quat>, &'static [&'static str]) {
    let (carving, _) = transition(s, w, rc.stick, rest, rc.graph);
    s.on_ground = s.state == RideState::Riding;
    if let Some(uber) = carving {
        carving_first_update(s, w, uber, rest);
    }
    node_motion(s, w, input, rc, rest)
}

fn on_bail_exit(s: &mut RiderState) {
    (s.landing.backslide, s.landing.tumbling) = (false, false);
    (s.ice_axe.chopped, s.ice_axe.frame.active) = (false, false);
    s.rumble.bail_exit();
}

pub fn vitals(s: &RiderState, w: &World) -> crate::death::Vitals {
    crate::death::Vitals {
        health: s.survival.health,
        temperature: s.survival.temperature,
        oxygen: s.survival.oxygen,
        death_permanent: w.survival.death_permanent,
        in_air: s.bln_in_air(),
    }
}

pub fn finish_force_stop(s: &mut RiderState, t: &Tuning, track_finished: bool, dt: f32) {
    s.force_stop = track_finished;
    if track_finished {
        s.allow_race_end =
            s.stopped || s.player_speed < t.player.stopped_speed_threshold || s.force_race_end_timer < 0.0;
        s.force_race_end_timer -= dt;
    }
}

fn scoring_op(s: &mut RiderState, w: &World, input: &Input, at: ScoringAt, x: &StepContext, dt: f32) {
    let (cached, raises_descent) = at;
    let mut ctx = scoring_context(s, w, cached);
    ctx.death_by_death_plane = !raises_descent;
    ctx.force_descent_in_air = x.flow.force_descent_in_air;
    ctx.track_finished = x.flow.track_finished;
    ctx.nis_active = x.flow.nis_active || s.start.is_some();
    if let Some(r) = &x.rewind {
        r.apply_to(&mut ctx);
    }
    score(s, w, input, &ctx, dt);
}

type ScoringAt = ((Vec3, Vec3, Vec3), bool);

#[allow(clippy::too_many_arguments)]
pub(super) fn level_start_step(
    s: &mut RiderState,
    w: &World,
    (input, tricks, go): (&Input, &TrickInput, &GoInputs),
    (start, scoring): (&StepStart, ScoringAt),
    dt: f32,
    mut x: StepContext,
    rider_dead: Option<RiderDead>,
) -> (StepEvents, bool) {
    let rm = &w.tuning.root_motion;
    s.audio_tags.clear();
    let Some(ls) = s.start.as_mut() else { return (StepEvents { rider_dead, ..StepEvents::default() }, false) };
    ls.controller_update(dt, || crate::levelstart::go_pick(rm.random_seed));
    let (phase, idle_pose, go_pose) = (ls.phase, ls.idle_pose(rm), ls.go_pose());
    let attached = ls.attached_step().zip(idle_pose);
    let tags: Vec<_> = ls
        .intro
        .as_ref()
        .map_or_else(Vec::new, |i| i.game_state_events().into_iter().map(|(t, e)| (t.clone(), e)).collect());
    let mut warp_saved = s.warped_this_frame;
    for &e in ls.idle_tag_events() {
        crate::levelstart::IDLE_WARP_TAG.on(e, &mut s.warped_this_frame, &mut warp_saved);
    }
    for (t, e) in tags {
        let w = match e {
            crate::tags::TagEvent::Apply(w) | crate::tags::TagEvent::Leave(w) => w,
            crate::tags::TagEvent::Enter => 0.0,
        };
        let ws = &mut s.wingsuit;
        match (t.state.as_str(), t.float) {
            ("BLN_WarpedThisFrame", false) => {
                let reset = t.reset_on_leave.then_some(t.default != 0.0);
                let tag = crate::tags::BoolTag { value: t.value != 0.0, mode: t.mode, reset };
                tag.on(e, &mut s.warped_this_frame, &mut warp_saved);
            }
            ("BLN_State_Wingsuit", false) => {
                let reset = t.reset_on_leave.then_some(t.default != 0.0);
                let tag = crate::tags::BoolTag { value: t.value != 0.0, mode: t.mode, reset };
                let mut saved = ws.signal;
                tag.on(e, &mut ws.signal, &mut saved);
            }
            ("FLT_Wingsuit_BlendWeight", true) => {
                let spline = crate::ice_axe::tag_spline(&t.spline, w);
                let reset = t.reset_on_leave.then_some(t.default);
                let tag = crate::tags::FloatTag { value: t.value, mode: t.mode, reset, spline };
                tag.on(e, &mut ws.handle_weight, &mut ws.handle_saved);
            }
            _ => {}
        }
    }
    if let Some((p, t)) = go_pose {
        (s.traj, s.traj_orientation) = (p, t);
    }
    let q = s.traj_orientation;
    let (dp, root) = match phase {
        Phase::Idle { .. } => match attached {
            Some(((dq, dt_step), _)) => {
                let (dp, root) = world_motion(s.traj_orientation, dq.to_array(), dt_step.to_array());
                (dp, Some(root))
            }
            None => {
                if let Some((p, t)) = idle_pose {
                    (s.traj, s.traj_orientation) = (p, t);
                }
                (Vec3::ZERO, Some(s.traj_orientation))
            }
        },
        Phase::Go { from, ticks, clip } => {
            match rm.go.as_ref().and_then(|g| g.get(clip)).and_then(|c| c.delta(from, ticks).ok()) {
                Some((d, r)) => (q * d, Some((q * r).normalize())),
                None => (Vec3::ZERO, Some(q)),
            }
        }
    };
    let mut audio_tags = Vec::new();
    let (dp, root) = match x.graph.as_deref_mut() {
        Some(g) => {
            g.update_controllers(s, input, tricks, start, dt, None);
            s.transition_correction = g.transition_correction();
            audio_tags = g.take_audio_tags();
            if matches!(phase, Phase::Idle { .. }) {
                (dp, root)
            } else {
                resolve_root_motion(s, g.root_motion(), (dp, root), dt)
            }
        }
        None => (dp, root),
    };
    s.audio_tags.extend(audio_tags);
    rig_ops(s, w, dp, root, dt);
    if let (Phase::Idle { .. }, Some((_, (p, t)))) = (phase, attached) {
        (s.traj, s.traj_orientation) = (p, t);
    }
    s.alignment = s.traj_orientation;
    s.graph = match x.graph.as_deref_mut() {
        Some(g) => g.finish(s),
        None => GraphFeedback::default(),
    };
    if let Some(g) = x.graph.as_deref_mut() {
        s.landing.is_in_rock_slide = carving::rock_slide_tags(s.landing.is_in_rock_slide, &g.take_transition_tags());
    }
    if let Some(ls) = s.start.as_mut() {
        ls.tags(go);
    }
    scoring_op(s, w, input, scoring, &x, dt);
    spq(s, w, dt, None);
    s.traj_cached_prev = s.traj_cached;
    s.traj_cached = s.traj;
    s.rumble.cache_velocity(s.traj_velocity);
    avalanche_gather(s, w, &mut x);
    s.heading = (s.traj_orientation * Vec3::X).try_normalize().unwrap_or(s.heading);
    s.position = s.board_point();
    s.stick_prev = start.raw_stick;
    (StepEvents { rider_dead, ..StepEvents::default() }, true)
}
