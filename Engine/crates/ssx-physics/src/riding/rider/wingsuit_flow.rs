use glam::{Quat, Vec2, Vec3};

use super::{
    Input, JUMP_END_WINDOW_TICKS, RideState, RiderState, World, air, carving_ctor, carving_first_update,
    carving_trajectory, heli_trick, ride, transition as takes,
};
use crate::rootmotion::nlerp;
use crate::wingsuit::{
    AerialSlave, ControllerGameState, ControllerInputs, FlowTransition, LandSignal, NodeBlend, OldNode, OldSide,
    RideBlend, WingsuitController, ballistic_step, joint_of, traj_of,
};

pub const WINGSUIT_CLASSES: &[&str] =
    &["WingsuitControllerAsset", "BallisticControllerAsset", "AerialControllerAsset", "CarvingControllerAsset"];

const MAX_ACTIVE_NODES: usize = 3;

fn enter_allowed(s: &RiderState) -> bool {
    s.wingsuit.enabled && s.wingsuit.press()
}

struct Ctx<'a> {
    w: &'a World,
    input: &'a Input,
    j0: Quat,
    dt: f32,
    in_air: bool,
}

#[derive(Clone, Copy, Debug)]
struct Part {
    dp: Vec3,
    q: Option<Quat>,
}

const ZERO: Part = Part { dp: Vec3::ZERO, q: Some(Quat::IDENTITY) };

fn mix(old: Part, new: Part, w: f32) -> Part {
    let q = match (old.q, new.q) {
        (Some(a), Some(b)) => Some(nlerp(a, b, w)),
        (a, None) => a,
        (None, b) => b,
    };
    Part { dp: old.dp.lerp(new.dp, w), q }
}

fn accumulate(first: Part, last: Part, j0: Quat) -> Part {
    let q1 = first.q.unwrap_or(Quat::IDENTITY);
    let dp = first.dp + j0 * (q1 * (j0.conjugate() * last.dp));
    let q = match (first.q, last.q) {
        (Some(a), Some(b)) => Some((b * a).normalize()),
        (a, None) => a,
        (None, b) => b,
    };
    Part { dp, q }
}

const NEVER_WEARS_PEAK_TICKS: f32 = 120.0;

fn wingsuit_part(s: &mut RiderState, w: &World, input: &Input, c: &mut WingsuitController, j0: Quat, dt: f32) -> Part {
    let i = ControllerInputs {
        j: j0,
        velocity: s.traj_velocity,
        angular_velocity: s.filtered_angular_velocity,
        wind: s.grind.wind,
        stick: input.stick(),
        effectiveness: s.wingsuit.effectiveness,
        time_scalar: s.wingsuit.time_scalar,
    };
    let mut g =
        ControllerGameState { time: s.wingsuit.time, has_touched_ground: s.score.has_touched_ground, goofy: s.goofy };
    let out = c.update(&w.tuning.wingsuit, &w.props, &i, &mut g, dt);
    (s.wingsuit.time, s.score.has_touched_ground, s.goofy) = (g.time, g.has_touched_ground, g.goofy);
    // PORT(choice): a package's `gear.neverWears` (or its wingsuit's alone) also stops a flight's clock at its peak,
    // `NEVER_WEARS_PEAK_TICKS` (2 s) of the curves' time: the lift and the turn have reached full (`LiftTimeDampening`
    // and `RollToPitchTimeDampening` are 1 from about 1.5 s) and the gravity's curve has not begun its climb (1.0 at
    // 2 s, 1.5 at 3 s, 5.6 at the falloff), so a flight keeps its best for as long as the wingsuit is out. The console's
    // clock always runs: the longer a flight, the faster it falls. Its wear between flights stops in `step`.
    if s.gear_kept(w).wingsuit {
        let eff = s.wingsuit.effectiveness.max(0.001);
        s.wingsuit.time = s.wingsuit.time.min(NEVER_WEARS_PEAK_TICKS * s.wingsuit.time_scalar * eff);
    }
    let Some(o) = out else { return ZERO };
    (s.wingsuit.lift_velocity, s.wingsuit.use_percentage, s.wingsuit.last) = (o.lift, o.use_percentage, Some(o));
    Part { dp: j0 * o.t, q: Some(o.dq) }
}

fn ballistic_part(s: &mut RiderState, w: &World, j0: Quat, n0: f32, current: bool, dt: f32) -> Part {
    let (v, goofy) = ballistic_step(&w.props, s.traj_velocity, s.grind.wind, j0, s.goofy, dt);
    if current {
        s.goofy = goofy;
    }
    let q = w.tuning.wingsuit.flow.retract_rotation.as_ref().and_then(|r| r.rotation(n0, dt));
    Part { dp: if dt.abs() <= super::TINY { Vec3::ZERO } else { v * dt }, q }
}

fn aerial_slave_part(s: &mut RiderState, c: &Ctx, slave: &mut AerialSlave) -> Part {
    if slave.jump && slave.first {
        slave.jump_flow = Some(c.in_air);
        if c.in_air {
            s.state_airborne = true;
        }
    }
    let entity = (s.state, s.goofy, s.air_jumped, s.velocity, s.last_launch, s.jump.trigger);
    let entity_flags = (s.landing.uber_recovery, s.aerial_correction_pending);
    let current = (s.alignment, s.first_air_tick, s.air, s.jump_ticks, s.jump_airborne);
    s.state = if slave.jump { RideState::Jump } else { RideState::Airborne };
    (s.alignment, s.first_air_tick, s.air, s.jump_ticks) = (slave.alignment, slave.first, slave.air, slave.jump_ticks);
    let dp = air(s, c.w, c.input, c.dt);
    (slave.alignment, slave.first, slave.air, slave.jump_ticks) = (s.alignment, false, s.air, s.jump_ticks);
    s.wingsuit.aerial_layer = Some((s.air.outputs, s.goofy));
    (s.alignment, s.first_air_tick, s.air, s.jump_ticks, s.jump_airborne) = current;
    (s.state, s.goofy, s.air_jumped, s.velocity, s.last_launch, s.jump.trigger) = entity;
    (s.landing.uber_recovery, s.aerial_correction_pending) = entity_flags;
    if slave.jump_flow == Some(false) && JUMP_END_WINDOW_TICKS - (slave.jump_ticks - c.dt) < c.dt {
        slave.jump_flow = Some(true);
        s.state_airborne = true;
    }
    let q = c.j0.conjugate() * joint_of(slave.alignment);
    Part { dp, q: Some(q.normalize()) }
}

fn old_part(s: &mut RiderState, c: &Ctx, node: &mut OldNode, depth: usize) -> Part {
    if depth >= MAX_ACTIVE_NODES {
        node.blend = None;
        return ZERO;
    }
    let new = match &mut node.side {
        OldSide::Wingsuit(ctrl) => wingsuit_part(s, c.w, c.input, ctrl, c.j0, c.dt),
        OldSide::Ballistic { ticks } => {
            let n0 = *ticks;
            *ticks += c.dt;
            ballistic_part(s, c.w, c.j0, n0, false, c.dt)
        }
        OldSide::Aerial(slave) => aerial_slave_part(s, c, slave),
        OldSide::Carving => ZERO,
    };
    blend_with(s, c, &mut node.blend, new, depth)
}

fn blend_with(s: &mut RiderState, c: &Ctx, blend: &mut Option<NodeBlend>, new: Part, depth: usize) -> Part {
    let Some(b) = blend.as_mut() else { return new };
    match b.advance(c.dt) {
        None => {
            *blend = None;
            new
        }
        Some(w_old) => {
            let old = old_part(s, c, &mut b.old, depth + 1);
            match b.blend {
                RideBlend::Curve(_) => mix(old, new, 1.0 - w_old),
                RideBlend::TimeScale { .. } | RideBlend::Pivot { .. } => new,
            }
        }
    }
}

fn node_part(s: &mut RiderState, c: &Ctx) -> Part {
    let new = match s.state {
        RideState::WingsuitEnter | RideState::WingsuitFly => {
            let mut ctrl =
                s.wingsuit.controller.take().unwrap_or_else(|| WingsuitController::new(&c.w.tuning.wingsuit));
            let p = wingsuit_part(s, c.w, c.input, &mut ctrl, c.j0, c.dt);
            s.wingsuit.controller = Some(ctrl);
            p
        }
        RideState::WingsuitExit => ballistic_part(s, c.w, c.j0, s.wingsuit.ticks, true, c.dt),
        _ => {
            let dp = air(s, c.w, c.input, c.dt);
            Part { dp, q: Some((c.j0.conjugate() * joint_of(s.alignment)).normalize()) }
        }
    };
    let mut blend = s.wingsuit.blend.take();
    let p = blend_with(s, c, &mut blend, new, 0);
    s.wingsuit.blend = blend;
    p
}

fn chain_part(s: &mut RiderState, c: &Ctx, new: Part) -> (Part, bool) {
    let mut blend = s.wingsuit.blend.take();
    let curve = blend.as_ref().is_some_and(|b| matches!(b.blend, RideBlend::Curve(_)));
    let p = blend_with(s, c, &mut blend, new, 0);
    let mixed = curve && blend.is_some();
    s.wingsuit.blend = blend;
    (p, mixed)
}

pub(super) fn update_chain(s: &mut RiderState, w: &World, input: &Input, in_air: bool, dt: f32) {
    let c = Ctx { w, input, j0: joint_of(s.traj_orientation), dt, in_air };
    chain_part(s, &c, ZERO);
}

pub(super) fn riding_chain(
    s: &mut RiderState,
    w: &World,
    input: &Input,
    in_air: bool,
    dt: f32,
    dp: Vec3,
) -> Option<(Vec3, Quat)> {
    let j0 = joint_of(s.traj_orientation);
    let new = Part { dp, q: Some((j0.conjugate() * joint_of(carving_trajectory(s))).normalize()) };
    let (p, mixed) = chain_part(s, &Ctx { w, input, j0, dt, in_air }, new);
    mixed.then(|| (p.dp, traj_of(j0 * p.q.unwrap_or(Quat::IDENTITY))))
}

pub(super) fn blends_motion(s: &RiderState) -> bool {
    s.state.is_wingsuit()
        || (matches!(s.state, RideState::Airborne | RideState::Jump)
            && s.wingsuit.blend.as_ref().is_some_and(|b| matches!(b.blend, RideBlend::Curve(_))))
}

fn old_node(s: &mut RiderState, w: &World) -> OldNode {
    let side = match s.state {
        RideState::WingsuitEnter | RideState::WingsuitFly => OldSide::Wingsuit(
            s.wingsuit.controller.take().unwrap_or_else(|| WingsuitController::new(&w.tuning.wingsuit)),
        ),
        RideState::WingsuitExit => OldSide::Ballistic { ticks: s.wingsuit.ticks },
        RideState::Riding => OldSide::Carving,
        RideState::Airborne | RideState::Jump => OldSide::Aerial(Box::new(AerialSlave {
            jump: s.state == RideState::Jump,
            alignment: s.alignment,
            air: s.air,
            first: s.first_air_tick,
            jump_ticks: s.jump_ticks,
            jump_flow: None,
        })),
    };
    OldNode { side, blend: s.wingsuit.blend.take() }
}

fn exit_node(s: &mut RiderState) {
    if s.state == RideState::Airborne || s.state.is_wingsuit() || (s.state == RideState::Jump && s.jump_airborne) {
        s.state_airborne = false;
    }
}

impl RiderState {
    pub fn state_jump(&self) -> bool {
        self.state == RideState::Jump && !self.janked_in_air
    }
}

pub(super) fn enter_node(s: &mut RiderState) {
    if s.state == RideState::Airborne || s.state.is_wingsuit() {
        s.state_airborne = true;
    }
}

pub(super) fn chain(s: &mut RiderState, w: &World, blend: RideBlend) {
    let old = old_node(s, w);
    exit_node(s);
    s.wingsuit.blend = Some(NodeBlend::new(old, blend));
    let mut link = &mut s.wingsuit.blend;
    for _ in 0..MAX_ACTIVE_NODES {
        match link {
            Some(b) => link = &mut b.old.blend,
            None => return,
        }
    }
    *link = None;
}

fn take_tags(s: &mut RiderState, tr: FlowTransition) {
    if let Some(v) = tr.uber_trigger {
        s.tricks.uber_trigger_tag = Some(v);
    }
}

fn enter(s: &mut RiderState, w: &World, to: RideState, tr: FlowTransition) {
    let from = s.state;
    take_tags(s, tr);
    chain(s, w, tr.blend.into());
    if matches!(from, RideState::Airborne | RideState::Jump) {
        s.tricks.leave_air_node();
        s.jump_airborne = false;
    }
    s.state = to;
    enter_node(s);
    s.wingsuit.signal = true;
    s.wingsuit.ticks = 0.0;
    s.wingsuit.controller = (to != RideState::WingsuitExit).then(|| WingsuitController::new(&w.tuning.wingsuit));
}

fn leave_to_airborne(s: &mut RiderState, w: &World) {
    let tr = w.tuning.wingsuit.flow.exit_to_airborne;
    take_tags(s, tr);
    chain(s, w, tr.blend.into());
    (s.state, s.first_air_tick, s.jump_airborne) = (RideState::Airborne, true, false);
    enter_node(s);
    s.tricks.enter_air_node(false);
    s.wingsuit.signal = false;
    s.wingsuit.ticks = 0.0;
}

fn land_signals(s: &RiderState) -> u8 {
    [
        (LandSignal::StateAirborne, s.state_airborne),
        (LandSignal::VeryClose, s.close.is_very_close),
        (LandSignal::UberTrigger, s.uber_trigger),
        (LandSignal::SignatureTrick, s.tricks.is_signature),
        (LandSignal::BoardParticle, s.board_particle.enabled),
        (LandSignal::ImpactBail, s.survival.trigger_impact_bail),
    ]
    .iter()
    .filter(|(_, on)| *on)
    .fold(0, |m, (l, _)| m | l.bit())
}

pub(super) fn land(s: &mut RiderState, w: &World, early_open: bool, carving: &mut Option<bool>) -> bool {
    let set = land_signals(s);
    let Some(route) = w.tuning.wingsuit.flow.ride.land.iter().find(|r| r.passes(set, early_open)).copied() else {
        return false;
    };
    if !route.to_riding {
        return false;
    }
    let from = s.state;
    chain(s, w, route.blend);
    if from.is_wingsuit() {
        (s.wingsuit.signal, s.wingsuit.ticks) = (false, 0.0);
    }
    s.state = RideState::Riding;
    *carving = Some(carving_ctor(s, w));
    s.tricks.land();
    true
}

pub(super) fn transition_once(
    s: &mut RiderState,
    w: &World,
    correcting: bool,
    in_air: bool,
    carving: &mut Option<bool>,
) -> bool {
    let very_close = s.close.is_very_close;
    let f = &w.tuning.wingsuit.flow;
    match s.state {
        RideState::Airborne if !correcting && !s.recovering_from_uber_bail() => {
            if s.wingsuit.can_use() && enter_allowed(s) {
                enter(s, w, RideState::WingsuitEnter, f.airborne_to_enter);
            } else if s.wingsuit.signal {
                enter(s, w, RideState::WingsuitFly, f.airborne_to_fly);
            } else {
                return false;
            }
        }
        RideState::Jump if in_air && s.wingsuit.can_use() && enter_allowed(s) => {
            enter(s, w, RideState::WingsuitEnter, f.jump_to_enter)
        }
        RideState::WingsuitEnter | RideState::WingsuitFly if very_close => return land(s, w, false, carving),
        RideState::WingsuitExit if very_close && !s.uber_trigger => return land(s, w, false, carving),
        RideState::WingsuitFly if !s.wingsuit.hold => {
            let tr = if s.board_particle.enabled { f.fly_to_exit_board_particle } else { f.fly_to_exit };
            enter(s, w, RideState::WingsuitExit, tr)
        }
        _ => return false,
    }
    true
}

pub struct RestContext<'a> {
    pub in_air: bool,
    pub flags: (bool, bool),
    pub stick: Vec2,
    pub graph: bool,
    pub running: Option<&'a [String]>,
}

pub(super) fn motion(s: &mut RiderState, w: &World, input: &Input, rc: &RestContext, dt: f32) -> (Vec3, Option<Quat>) {
    let in_air = rc.in_air;
    let t0 = s.traj_orientation;
    let j0 = joint_of(t0);
    let f = &w.tuning.wingsuit.flow;
    let window = match s.state {
        RideState::WingsuitEnter => Some(f.deploy_end),
        RideState::WingsuitExit => Some(f.retract_end),
        _ => None,
    };
    let due = window.map(|e| (e - s.wingsuit.ticks).max(0.0)).filter(|&d| d < dt);
    let part = match due {
        Some(due) => {
            let first = node_part(s, &Ctx { w, input, j0, dt: due, in_air });
            s.wingsuit.ticks += due;
            if s.state == RideState::WingsuitEnter {
                take_tags(s, f.enter_to_fly);
                chain(s, w, f.enter_to_fly.blend.into());
                s.state = RideState::WingsuitFly;
                enter_node(s);
                (s.wingsuit.ticks, s.wingsuit.controller) = (0.0, Some(WingsuitController::new(&w.tuning.wingsuit)));
            } else {
                leave_to_airborne(s, w);
            }
            let rest = dt - due;
            let (carving, _) = takes(s, w, rc.stick, rest, rc.graph);
            let last = rest_part(s, w, input, rc, carving, j0, rest);
            accumulate(first, last, j0)
        }
        None => {
            let p = node_part(s, &Ctx { w, input, j0, dt, in_air });
            s.wingsuit.ticks += dt;
            p
        }
    };
    let root = traj_of(j0 * part.q.unwrap_or(Quat::IDENTITY));
    if s.state.is_wingsuit() {
        s.alignment = root;
    }
    if dt.abs() > super::TINY && s.state != RideState::Riding {
        s.velocity = part.dp / dt;
    }
    (part.dp, Some(root))
}

fn rest_part(
    s: &mut RiderState,
    w: &World,
    input: &Input,
    rc: &RestContext,
    carving: Option<bool>,
    j0: Quat,
    rest: f32,
) -> Part {
    let in_air = rc.in_air;
    let to_part =
        |(dp, root): (Vec3, Option<Quat>)| Part { dp, q: root.map(|r| (j0.conjugate() * joint_of(r)).normalize()) };
    if s.heli_trick.is_some() {
        let (dp, root, _) = heli_trick::motion(s, w, input, rc, rest);
        return to_part((dp, root));
    }
    if s.janked.janked && s.get_going.is_none() && !s.state.is_wingsuit() {
        if let Some(uber) = carving {
            carving_first_update(s, w, uber, rest);
        }
        s.on_ground = s.state == RideState::Riding;
        let (dp, root, _) = super::node_motion(s, w, input, rc, rest);
        return to_part((dp, root));
    }
    if s.state != RideState::Riding {
        let p = node_part(s, &Ctx { w, input, j0, dt: rest, in_air });
        s.wingsuit.ticks = rest;
        return p;
    }
    s.on_ground = true;
    if let Some(uber) = carving {
        carving_first_update(s, w, uber, rest);
    }
    if s.get_going.is_some() {
        let (dp, root, _) = super::get_going_motion(s, w, input, rc.flags, rest, rc.running);
        update_chain(s, w, input, in_air, rest);
        return to_part((dp, root));
    }
    let dp = ride(s, w, input, rc.flags, rest);
    let p = Part { dp, q: Some((j0.conjugate() * joint_of(carving_trajectory(s))).normalize()) };
    chain_part(s, &Ctx { w, input, j0, dt: rest, in_air }, p).0
}
