use bevy::prelude::{Vec3, info};
use ssx_physics::collision::CollisionWorld;
use ssx_physics::session::bots::ribbon::smooth::{PATH_REACH_S, SmoothPath, Trail, TrailDraw, TrailRecord, over_snow};
use ssx_physics::session::bots::ribbon::{RibbonTrack, ribbon_visible, tint_colour};
use ssx_physics::session::bots::{Bot, BotRace, RacerAlphaInputs};

use super::BotVisual;
use crate::rider::anim::JointRecord;

#[derive(Clone, Debug, Default)]
pub(super) struct RacerTrail {
    trail: Trail,
    path: SmoothPath,
    track: RibbonTrack,
    point: Option<TrailSource>,
    records: [TrailRecord; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TrailSource {
    Still(Vec3),
    Replay(f32),
}

fn trail_source(b: &Bot, running: bool, in_nis: bool, point: Option<JointRecord>) -> Option<TrailSource> {
    let still = || point.map(|r| TrailSource::Still(r.p));
    if in_nis || !running || b.playback.ring().len() < 2 {
        return still();
    }
    match (b.kept, b.ended) {
        (Some(Some(pin)), _) => Some(TrailSource::Still(pin.position)),
        (Some(None), _) => still(),
        (None, Some(ended)) => Some(TrailSource::Replay(ended)),
        (None, None) => Some(TrailSource::Replay(b.clock.seconds)),
    }
}

const TRAIL_POINTS_PER_STEP: u32 = 2;

pub(super) struct TrailStep<'a> {
    pub race: &'a BotRace,
    pub inputs: RacerAlphaInputs,
    pub ghost: bool,
    pub steps: u64,
    pub ride_steps: u64,
    pub flags: [bool; 3],
    pub collision: &'a CollisionWorld,
}

pub(super) fn step(v: &mut BotVisual, k: usize, point: Option<JointRecord>, s: &TrailStep) {
    let held = s.race.request_racer(k).filter(|(_, b)| b.entry.is_some());
    let source = held.and_then(|(i, b)| trail_source(b, s.race.running, i == 0 && s.ghost, point));
    let r = &mut v.trail;
    let (racing, before) = (r.track.racing(), r.track.time());
    let mut laid = 0;
    for _ in 0..s.steps {
        laid += u32::from(r.point.is_some() && r.track.advance(s.flags, ssx_physics::session::LOOP_STEP_S));
    }
    if r.track.time() < before {
        r.trail.cut();
        r.path.clear();
    }
    if let (Some((_, b)), Some(to)) = (held, source)
        && laid > 0
    {
        lay(r, b, s.collision, to, laid);
    }
    if r.track.racing() != racing {
        let what = if racing { "stops" } else { "starts" };
        let points = r.trail.points().len();
        info!("ribbons: racer {k}'s trail {what} at ride step {} ({points} points)", s.ride_steps);
    }
    if s.steps > 0 || source.is_none() {
        r.point = source;
    }
    let record = match held {
        Some((i, b)) => {
            let alpha = v.racer_alpha(b, s.race, s.inputs, i == 0 && s.ghost);
            TrailRecord {
                visible: ribbon_visible(true, alpha),
                time: v.trail.track.time(),
                colour: tint_colour(v.tint, alpha),
            }
        }
        None => TrailRecord::default(),
    };
    let r = &mut v.trail;
    r.records = [std::mem::take(&mut r.records[1]), record];
}

fn lay(r: &mut RacerTrail, b: &Bot, collision: &CollisionWorld, to: TrailSource, steps: u32) {
    let (time, over) = (r.track.time(), ssx_physics::session::LOOP_STEP_S * steps as f32);
    let z = match to {
        TrailSource::Still(p) => return r.trail.add_point(time, p),
        TrailSource::Replay(z) => z,
    };
    let from = match r.point {
        Some(TrailSource::Replay(a)) if a <= z => a,
        _ => z,
    };
    let blocks = b.playback.played(&b.replay);
    let Some(last) = blocks.trajectory_position(z) else { return };
    if blocks.jumped_between(from - PATH_REACH_S, z + PATH_REACH_S) {
        r.trail.cut();
        r.path.clear();
        return;
    }
    let place = |t: f32| {
        let rider = blocks.trajectory_position(t).unwrap_or(last);
        let curve = blocks.trail_position(t).unwrap_or(rider);
        over_snow(collision, Vec3::from_array(curve), Vec3::from_array(rider))
    };
    let n = TRAIL_POINTS_PER_STEP * steps;
    for k in 1..=n {
        let u = k as f32 / n as f32;
        let p = r.path.at(from + (z - from) * u, place);
        r.trail.add_point(time - over * (1.0 - u), p);
    }
}

pub(super) fn draw(v: &BotVisual, t: f32, drawn: Option<JointRecord>, out: &mut TrailDraw) {
    let r = &v.trail;
    let at = TrailRecord::interpolated(&r.records[0], &r.records[1], t);
    r.trail.drawn(at.time, drawn.filter(|_| r.track.racing()).map(|d| d.p), &mut out.points);
    (out.visible, out.colour) = (at.visible, at.colour);
}
