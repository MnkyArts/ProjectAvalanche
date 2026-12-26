use super::*;
use crate::ghosts::{GhostPose, Track};
use ssx_formats::ghost::UserHeader;

fn pose(velocity_per_second: [f32; 3]) -> GhostPose {
    GhostPose {
        trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
        trajectory_position: [0.0; 3],
        rotations: [[0.0, 0.0, 0.0, 1.0]; 29],
        translations: [[0.0; 3]; 12],
        flags: 0,
        classic_rig: false,
        velocity: velocity_per_second.map(|v| v / VELOCITY_TICKS_PER_SECOND),
        snow_spray_carving: [0.0; 3],
        snow_spray_speed: 0.0,
        landing_impact: 0.0,
        snow_coverage: 0.0,
        snow_coverage_code: 0,
        velocity_code: 0,
        ground_normal: [0.0; 3],
    }
}

fn trail_replay(samples: &[([f32; 3], [f32; 3])]) -> (GhostReplay, GhostPlayback) {
    let times: Vec<f32> = (0..samples.len()).map(|i| i as f32).collect();
    let r = GhostReplay {
        id: 1,
        header: UserHeader { gamertag: String::new(), gear_flags: 0, score: 0, build: 0 },
        posi: Track { times: times.clone(), samples: samples.iter().map(|s| s.0).collect() },
        gmpy: Track {
            times: times.clone(),
            samples: samples.iter().map(|s| GhostPose { trajectory_position: s.0, ..pose(s.1) }).collect(),
        },
        scor: Track { times, samples: vec![0.0; samples.len()] },
    };
    let mut p = GhostPlayback::new();
    p.activate(&r);
    p.start();
    for k in 0..=4 * samples.len() {
        p.update_at(&r, k as f32 * 0.25);
    }
    assert_eq!(p.ring().len(), samples.len());
    (r, p)
}

#[test]
fn the_rider_point_is_the_ring_poses() {
    let v = [10.0, 0.0, 0.0];
    let (r, p) = trail_replay(&[([0.3, 1.7, -2.9], v), ([10.1, 0.25, 5.3], v), ([20.7, -3.3, 0.1], v)]);
    let b = p.played(&r);
    for t in [-1.0, 0.0, 0.1, 0.37, 0.5, 1.0, 1.61, 2.0, 7.0] {
        let line = b.trajectory_position(t).unwrap().map(f32::to_bits);
        assert_eq!(line, p.pose_at(&r, t).unwrap().trajectory_position.map(f32::to_bits), "{t}");
    }
}

#[test]
fn the_trail_follows_the_recorded_velocities_through_every_sample() {
    let arc = |t: f32| ([30.0 * t.sin(), 0.0, 30.0 * t.cos()], [30.0 * t.cos(), 0.0, -30.0 * t.sin()]);
    let (r, p) = trail_replay(&[arc(0.0), arc(1.0), arc(2.0), arc(3.0)]);
    let b = p.played(&r);
    for k in 0..=30 {
        let t = k as f32 * 0.1;
        let off = length3(sub3(b.trail_position(t).unwrap(), arc(t).0));
        assert!(off < 0.15, "{off} m off the arc at {t}");
    }
    let chord: [f32; 3] = std::array::from_fn(|i| (arc(0.0).0[i] + arc(1.0).0[i]) * 0.5);
    assert!(length3(sub3(chord, arc(0.5).0)) > 3.0, "the straight line cuts the corner");
    assert!(length3(sub3(b.trajectory_position(0.5).unwrap(), arc(0.5).0)) < 0.15, "the rider's curve does not");
    assert_eq!(b.trail_position(2.0), Some(r.posi.samples[2]));
}

#[test]
fn a_replay_without_velocities_still_curves_and_a_jump_is_told() {
    let still = [0.0; 3];
    let (r, p) = trail_replay(&[([0.0; 3], still), ([10.0, 0.0, 0.0], still), ([20.0, 0.0, 10.0], still)]);
    let b = p.played(&r);
    assert!(b.trail_position(0.5).unwrap()[2] < 0.0, "the neighbours' slope bends it");
    assert!(!b.jumped_between(0.0, 2.0));
    let v = [10.0, 0.0, 0.0];
    let (r, p) = trail_replay(&[([0.0; 3], v), ([10.0, 0.0, 0.0], v), ([500.0, 0.0, 0.0], v), ([510.0, 0.0, 0.0], v)]);
    let b = p.played(&r);
    assert!(!b.jumped_between(0.1, 0.9) && b.jumped_between(0.9, 1.1) && b.jumped_between(1.4, 1.5));
    assert!(!b.jumped_between(2.0, 2.5));
    assert!(b.trail_position(0.9).unwrap()[0] <= 10.0, "no overshoot towards the far side of the jump");
}

#[test]
fn a_ring_below_two_blocks_gives_no_trail() {
    let v = [10.0, 0.0, 0.0];
    let (r, p) = trail_replay(&[([0.0; 3], v)]);
    let b = p.played(&r);
    assert_eq!((b.trail_position(0.0), b.trajectory_position(0.0)), (None, None));
    assert!(!b.jumped_between(-1.0, 5.0));
    let (r, p) = trail_replay(&[([0.0; 3], v), ([10.0, 0.0, 0.0], v)]);
    assert_eq!(p.played(&r).trail_position(1.5), Some([15.0, 0.0, 0.0]));
}
