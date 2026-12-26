use std::sync::Arc;

use glam::Vec3;
use ssx_assets::ghosts::{GhostPose, GhostReplay, Track};

use super::super::wipeout::{WipeoutFlow, WipeoutNode};
use super::super::*;
use crate::rider::RiderState;
use crate::testutil::{plane, world};

fn pose(p: [f32; 3]) -> GhostPose {
    GhostPose {
        trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
        trajectory_position: p,
        rotations: [[0.0, 0.0, 0.0, 1.0]; 29],
        translations: [[0.0; 3]; 12],
        flags: 0,
        classic_rig: false,
        velocity: [0.0; 3],
        snow_spray_carving: [0.0; 3],
        snow_spray_speed: 0.0,
        landing_impact: 0.0,
        snow_coverage: 0.0,
        snow_coverage_code: 0,
        velocity_code: 0,
        ground_normal: [0.0; 3],
    }
}

fn replay(at: Vec3, edit: impl FnOnce(&mut [f32], &mut [GhostPose])) -> GhostReplay {
    let times: Vec<f32> = (0..30u8).map(|k| f32::from(k) / 3.0).collect();
    let points: Vec<[f32; 3]> = (0..30u8).map(|k| (at + Vec3::new(3.0, 0.0, 0.1 * f32::from(k))).to_array()).collect();
    let (mut gmpy_times, mut poses) = (times.clone(), points.iter().map(|&p| pose(p)).collect::<Vec<_>>());
    edit(&mut gmpy_times, &mut poses);
    let header = ssx_formats::ghost::UserHeader { gamertag: "Hostile".into(), gear_flags: 0, score: 1, build: 0 };
    GhostReplay {
        id: 9,
        header,
        posi: Track { times: times.clone(), samples: points },
        gmpy: Track { times: gmpy_times, samples: poses },
        scor: Track { times, samples: vec![0.0; 30] },
    }
}

fn flow() -> Arc<WipeoutFlow> {
    let idle = WipeoutNode {
        name: "idle".into(),
        entry: Vec::new(),
        entry_not: Vec::new(),
        transitions: Vec::new(),
        windows: Vec::new(),
        tags: Vec::new(),
        branch_out: None,
    };
    Arc::new(WipeoutFlow { nodes: vec![idle], start: 0 })
}

fn grinding_player() -> RiderState {
    let w = world(plane(500.0, 0.0));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    s.grind.carving.is_grinding = true;
    s
}

fn run(
    s: &mut RiderState,
    replay: GhostReplay,
    course: Option<crate::event::Course>,
    updates: usize,
    mut before: impl FnMut(usize, &mut BotRace),
) -> Vec<(Vec3, bool, f32)> {
    let mut race = BotRace { wipeout: Some(flow()), course, ..BotRace::default() };
    race.add_friend_ghost(friend_ghost_request(9, "Hostile".into()), replay).expect("a race without idles");
    race.on_race_start();
    race.update_racers(FADE_STEP_S, &[]);
    let mut out = Vec::new();
    for k in 0..updates {
        before(k, &mut race);
        race.step(s, k == 0, 1.0 / 60.0, 1.0 / 30.0, 1.0);
        race.update_racers(FADE_STEP_S, &[]);
        let b = &race.bots[0];
        let scale = b.wipeout.as_ref().map_or(1.0, |w| w.time_scale);
        assert!(scale.is_finite(), "update {k}: the time scale {scale}");
        out.push((b.position, b.player_is_grinding, b.clock.seconds));
    }
    out
}

#[test]
fn a_nan_trajectory_beside_a_grinding_player_does_not_panic() {
    let mut s = grinding_player();
    let at = s.traj;
    let r = replay(at, |_, poses| poses[6].trajectory_position = [f32::NAN; 3]);
    let out = run(&mut s, r, None, 120, |_, _| {});
    let nan = out.iter().position(|(p, ..)| p.is_nan()).expect("the NaN reaches the position");
    assert!(out[nan - 1].1, "the racer avoided the grinding player before");
}

#[test]
fn an_infinite_gmpy_time_beside_a_grinding_player_does_not_panic() {
    let mut s = grinding_player();
    let at = s.traj;
    let r = replay(at, |times, _| times[6] = f32::INFINITY);
    let out = run(&mut s, r, None, 120, |_, _| {});
    let nan = out.iter().position(|(p, ..)| !p.is_finite()).expect("the non-finite read reaches the position");
    assert!(out[nan - 1].1, "the racer avoided the grinding player before");
}

#[test]
fn a_curve_that_could_overflow_never_reaches_the_clock() {
    let mut b = vec![0u8; 0x54];
    b[0x10..0x14].copy_from_slice(&4u32.to_be_bytes());
    let (xs, ys) = ([-30.0f32, -20.0, 20.0, 30.0], [-f32::MAX, -f32::MAX, f32::MAX, f32::MAX]);
    for k in 0..4 {
        b[0x14 + 4 * k..0x18 + 4 * k].copy_from_slice(&xs[k].to_be_bytes());
        b[0x34 + 4 * k..0x38 + 4 * k].copy_from_slice(&ys[k].to_be_bytes());
    }
    let curve = CatchUpCurve::from_raw(&b);
    let mut s = grinding_player();
    let at = s.traj;
    let course = Some(crate::event::Course { start_y: at.y + 10.0, end_y: at.y - 5000.0 });
    let out = run(&mut s, replay(at, |_, _| {}), course, 40, |k, race| {
        if k == 20 {
            race.bots[0].curve = curve.clone();
        }
    });
    assert!(out.iter().all(|(p, _, clock)| p.is_finite() && clock.is_finite()), "{out:?}");
    assert_eq!(curve, None);
}

#[test]
fn a_replays_coordinate_bound_is_the_sessions() {
    assert_eq!(ssx_content::package::MAX_GHOST_COORDINATE, ssx_gameplay::pose_rules::MAX_COORDINATE_M);
}

fn level_curve(y: f32) -> CatchUpCurve {
    CatchUpCurve::new(vec![(-50.0, y), (100.0, y)]).expect("a curve within the bounds")
}

struct Hostile {
    name: &'static str,
    place: Option<[f32; 3]>,
    curve: Option<f32>,
    clock: Option<f32>,
}

fn hostile_cases() -> Vec<Hostile> {
    let place = |name, p| Hostile { name, place: Some(p), curve: None, clock: None };
    let clock = |name, c| Hostile { name, place: None, curve: None, clock: Some(c) };
    let third = f32::MAX / 3.0;
    vec![
        place("NaN place", [f32::NAN; 3]),
        place("+inf place", [f32::INFINITY; 3]),
        place("-inf place", [f32::NEG_INFINITY; 3]),
        place("+1.1e36 m place", [1.1e36; 3]),
        place("-1.1e36 m place", [-1.1e36; 3]),
        Hostile { name: "+MAX/3 curve", place: None, curve: Some(third), clock: None },
        Hostile { name: "-MAX/3 curve", place: None, curve: Some(-third), clock: None },
        clock("+1.1e38 s clock", 1.1e38),
        clock("-1.1e38 s clock", -1.1e38),
    ]
}

fn end_volume(at: Vec3) -> crate::triggers::TriggerVolume {
    use crate::triggers::{IG_TRIGGER, TriggerScope, TriggerVolume, VolumeShape, interaction_mask};
    TriggerVolume {
        name: "end".into(),
        type_text: "trigger".into(),
        groups: IG_TRIGGER,
        interacts: interaction_mask(IG_TRIGGER),
        shape: VolumeShape::Box { half_extents: Vec3::splat(30.0) },
        centre: at,
        rotation: glam::Quat::IDENTITY,
        object: 0,
        instance: 0,
        placement: 0,
        scope: TriggerScope::Track,
    }
}

fn session_race(h: &Hostile, updates: usize) -> (crate::session::Session, Vec<(Vec3, f32)>) {
    use crate::event::{Course, EventManager, EventSetup, EventType};
    use crate::rider::{Input, TrickInput};
    use crate::session::Session;
    let mut w = world(plane(500.0, 0.0));
    let mut s = RiderState::spawn(&w, Vec3::new(0.0, 50.0, 0.0), Vec3::Z).expect("ground");
    let course = Course { start_y: s.traj.y + 10.0, end_y: s.traj.y - 5000.0 };
    let r = replay(s.traj, |_, poses| {
        for p in poses.iter_mut().skip(6) {
            p.trajectory_position = h.place.unwrap_or(p.trajectory_position);
        }
    });
    let mut race = BotRace { wipeout: Some(flow()), course: Some(course), ..BotRace::default() };
    race.add_friend_ghost(friend_ghost_request(9, "Hostile".into()), r).expect("a race without idles");
    let setup = EventSetup { event_type: Some(EventType::RaceBots), ..EventSetup::new(None, Some(course)) };
    let mut x = Session { bots: Some(race), event: EventManager::new(setup), ..Session::default() };
    let pad = crate::rewind::RewindPad::default();
    let mut out = Vec::new();
    for k in 0..updates {
        if k == 1 {
            x.last_race_start = true;
            if let Some(b) = x.bots.as_mut() {
                b.on_race_start();
            }
            x.event.on_trigger_race_start(&mut x.timer);
        }
        if let Some(b) = x.bots.as_mut().and_then(|r| r.bots.first_mut()).filter(|_| k == 20) {
            b.curve = h.curve.map(level_curve).or(b.curve.take());
            b.clock.seconds = h.clock.unwrap_or(b.clock.seconds);
        }
        if k == 100 {
            w.triggers.volumes.push(end_volume(s.traj));
        }
        x.execute(&mut s, &w, &Input::default(), &TrickInput::default(), 0.0, &pad, None);
        let b = &x.bots.as_ref().expect("the race").bots[0];
        out.push((b.position, b.clock.seconds));
    }
    (x, out)
}

#[test]
fn a_racer_at_hostile_places_crashes_no_reader_of_the_session() {
    for h in hostile_cases() {
        let (x, out) = session_race(&h, 220);
        let reached = out.iter().any(|(p, c)| !p.is_finite() || p.abs().max_element() > 1e30 || c.abs() > 1e30);
        assert!(reached, "{}: the racer never left the clean replay: {:?}", h.name, out.last());
        let ev = &x.event;
        let progress = ev.racers.first().map(|r| r.progress);
        assert!(progress.is_some_and(|p| (0.0..=1.0).contains(&p)), "{}: progress {progress:?}", h.name);
        assert!(ev.split_gap.is_finite(), "{}: the split gap {}", h.name, ev.split_gap);
        assert!(ev.finish_ms.is_some(), "{}: the player's crossing did not finish the run", h.name);
        let result = ev.result.as_ref().or(ev.built.as_ref());
        assert!(result.is_some(), "{}: no result (state {:?})", h.name, ev.state);
        let r = ev.racers.first();
        eprintln!(
            "{}: racer at {:?}, progress {progress:?}, finish {:?}; result {result:?}",
            h.name,
            out.last(),
            r.map(|r| r.finish_ms)
        );
    }
}
