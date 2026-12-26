use super::*;
use crate::ghosts::Track;
use ssx_formats::ghost::UserHeader;

fn held(time: f32, sample: usize) -> Held {
    Held { time, stream: 0, sample }
}

fn window(times: &[f32]) -> Window {
    let mut w = Window::default();
    for (k, &t) in times.iter().enumerate() {
        assert_eq!(w.receive(t, held(t, k)), Receipt::Accepted, "{t}");
    }
    w
}

fn times(w: &Window) -> Vec<f32> {
    w.held().map(|h| h.time).collect()
}

#[test]
fn increasing_times_are_taken_and_a_full_window_drops_its_oldest() {
    let mut w = window(&[0.0, 1.0, 2.0, 3.0]);
    assert_eq!(w.count(), WINDOW_ENTRIES);
    assert_eq!(w.receive(4.0, held(4.0, 4)), Receipt::Accepted);
    assert_eq!((times(&w), w.count()), (vec![1.0, 2.0, 3.0, 4.0], 4));
    assert_eq!(w.held().map(|h| h.sample).collect::<Vec<_>>(), [1, 2, 3, 4]);
}

#[test]
fn a_time_within_two_to_the_minus_16_of_a_held_one_is_refused() {
    assert_eq!(NEAR_MATCH, 2f32.powi(-16));
    let mut w = window(&[0.0, 1.0]);
    let close = 1.0 + 2f32.powi(-17);
    assert_eq!(w.receive(close, held(close, 9)), Receipt::NearHeld);
    let edge = 1.0 + NEAR_MATCH;
    assert_eq!(w.receive(edge, held(edge, 9)), Receipt::Accepted, "2⁻¹⁶ away is not near");
    assert_eq!(times(&w), [0.0, 1.0, edge]);
}

#[test]
fn a_time_not_after_the_first_held_one_is_refused() {
    let mut w = window(&[1.0, 2.0]);
    assert_eq!(w.receive(1.0, held(1.0, 9)), Receipt::NotAfterFirst);
    assert_eq!(w.receive(0.5, held(0.5, 9)), Receipt::NotAfterFirst);
    assert_eq!(w.receive(-3.0, held(-3.0, 9)), Receipt::NotAfterFirst);
    assert_eq!(times(&w), [1.0, 2.0]);
}

#[test]
fn a_time_equal_to_a_later_held_one_is_refused_by_the_near_match() {
    let mut w = window(&[0.0, 2.0, 3.0]);
    assert_eq!(w.receive(2.0, held(2.0, 9)), Receipt::NearHeld);
    assert_eq!(w.receive(3.0, held(3.0, 9)), Receipt::NearHeld);
    assert_eq!(w.count(), 3);
}

#[test]
fn a_time_between_held_ones_is_taken_and_sorted_between() {
    let mut w = window(&[0.0, 2.0]);
    assert_eq!(w.receive(1.0, held(1.0, 2)), Receipt::Accepted);
    assert_eq!(times(&w), [0.0, 1.0, 2.0]);
    let mut w = window(&[0.0, 2.0, 4.0, 6.0]);
    assert_eq!(w.receive(3.0, held(3.0, 4)), Receipt::Accepted);
    assert_eq!(times(&w), [2.0, 3.0, 4.0, 6.0]);
}

#[test]
fn nan_is_refused_by_a_window_that_holds_a_sample() {
    let mut w = window(&[0.0, 1.0]);
    assert_eq!(w.receive(f32::NAN, held(f32::NAN, 9)), Receipt::NotAfterFirst);
    assert_eq!(times(&w), [0.0, 1.0]);
}

#[test]
fn an_empty_window_takes_nan_and_then_refuses_every_sample() {
    let mut w = Window::default();
    assert_eq!(w.receive(f32::NAN, held(f32::NAN, 0)), Receipt::Accepted);
    for t in [0.0, 1.0, f32::INFINITY, f32::NAN, -1.0] {
        assert_eq!(w.receive(t, held(t, 1)), Receipt::NotAfterFirst, "{t}");
    }
    assert_eq!(w.count(), 1);
    w.clear();
    assert_eq!(w.receive(0.0, held(0.0, 1)), Receipt::Accepted);
}

fn pose(x: f32) -> GhostPose {
    GhostPose {
        trajectory_rotation: [0.0, 0.0, 0.0, 1.0],
        trajectory_position: [x, 0.0, 0.0],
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

fn replay(times: &[f32], xs: &[f32]) -> GhostReplay {
    GhostReplay {
        id: 1,
        header: UserHeader { gamertag: String::new(), gear_flags: 0, score: 0, build: 0 },
        posi: Track { times: times.to_vec(), samples: xs.iter().map(|&x| [x, 0.0, 0.0]).collect() },
        gmpy: Track { times: times.to_vec(), samples: xs.iter().map(|&x| pose(x)).collect() },
        scor: Track { times: times.to_vec(), samples: xs.to_vec() },
    }
}

fn ride(r: &GhostReplay, dt: f32, updates: usize) -> Vec<(f32, Feed)> {
    let mut p = GhostPlayback::new();
    p.start();
    let mut out = Vec::new();
    for _ in 0..updates {
        let f = p.advance(r, 1.0, dt);
        out.push((p.position().unwrap_or_default()[0], f));
    }
    out
}

#[test]
fn the_read_takes_a_held_nan_sample() {
    let r = replay(&[f32::NAN, 0.0, 1.0, 2.0], &[7.0, 1.0, 2.0, 3.0]);
    let mut p = GhostPlayback::new();
    p.start();
    for _ in 0..30 {
        assert_eq!(p.advance(&r, 1.0, 0.1), Feed::Fed, "a NaN time never ends its stream");
        assert_eq!(p.position(), Some([7.0, 0.0, 0.0]));
        assert_eq!(p.window(Stream::Posi).count(), 1);
    }
}

#[test]
fn a_time_between_held_ones_moves_the_position() {
    let r = replay(&[0.0, 2.0, 1.0], &[0.0, 20.0, 4.0]);
    let got = ride(&r, 0.5, 5);
    let fed = Feed::Fed;
    assert_eq!(got, [(2.0, fed), (4.0, fed), (12.0, fed), (20.0, fed), (20.0, Feed::Ended)]);
    let mut p = GhostPlayback::new();
    p.start();
    p.advance(&r, 1.0, 0.5);
    assert_eq!(times(p.window(Stream::Posi)), [0.0, 1.0, 2.0]);
}

#[test]
fn the_feed_hands_over_the_samples_around_the_clock() {
    let r = replay(&[0.0, 1.0, 2.0, 3.0], &[0.0, 10.0, 20.0, 30.0]);
    let mut p = GhostPlayback::new();
    assert_eq!(p.advance(&r, 1.0, 1.0), Feed::Idle, "not started");
    p.start();
    assert_eq!(p.clock.to_bits(), (-0.0f32).to_bits(), "base = clock = −offset");
    assert_eq!(p.update_at(&r, 0.0), Feed::Fed);
    assert_eq!((times(p.window(Stream::Posi)), p.fed(), p.gmpy_held()), (vec![0.0], false, false));
    assert_eq!(p.update_at(&r, 0.5), Feed::Fed);
    assert_eq!((times(p.window(Stream::Gmpy)), p.fed(), p.gmpy_held()), (vec![0.0, 1.0, 2.0], true, true));
    assert_eq!(p.position(), Some([5.0, 0.0, 0.0]));
    assert_eq!(p.update_at(&r, 2.5), Feed::Fed);
    assert_eq!(times(p.window(Stream::Scor)), [0.0, 1.0, 2.0, 3.0], "2 refused again, 3 taken, no sample past 3");
    assert_eq!(p.update_at(&r, 3.0), Feed::Fed, "3.0 is not past the last sample");
    assert_eq!(p.update_at(&r, 3.01), Feed::Ended);
    assert!(!p.playing() && p.position() == Some([30.0, 0.0, 0.0]));
    assert_eq!(p.update_at(&r, 9.0), Feed::Idle);
    p.start();
    assert!(p.playing() && !p.fed() && !p.gmpy_held() && p.window(Stream::Posi).count() == 0);
}

#[test]
fn the_handlers_reach_only_an_active_racer() {
    let r = replay(&[0.0, 1.0, 2.0, 3.0], &[5.0, 6.0, 7.0, 8.0]);
    let mut p = GhostPlayback::new();
    p.start();
    p.update_at(&r, 0.5);
    assert!(p.ring().is_empty() && p.points() == 0.0 && p.pose(&r).is_none());
    p.activate(&r);
    assert_eq!(p.points(), 7.0, "samples 0, 1, 2 handed over in order");
    assert_eq!(p.ring().iter().map(|e| e.time).collect::<Vec<_>>(), [0.0, 1.0, 2.0]);
    assert_eq!(p.ring().time, 0.0, "the first push into an empty ring sets its time");
    p.update_at(&r, 1.5);
    assert_eq!((p.ring().time, p.points()), (1.5, 8.0));
    assert_eq!(p.pose(&r).unwrap().trajectory_position, [6.5, 0.0, 0.0]);
    p.deactivate();
    p.update_at(&r, 2.5);
    assert_eq!((p.ring().time, p.points(), p.ring().len()), (1.5, 8.0, 4));
}

fn entry(time: f32, sample: usize) -> RingEntry {
    RingEntry { time, stream: 1, sample }
}

#[test]
fn the_ring_takes_only_newer_blocks_and_keeps_449() {
    let mut ring = GhostRing::default();
    assert!(ring.push(entry(3.0, 0)) && ring.time == 3.0);
    for t in [3.0, 2.0, f32::NAN] {
        assert!(!ring.push(entry(t, 1)), "{t}");
    }
    for k in 1..RING_ENTRIES {
        assert!(ring.push(entry(3.0 + k as f32, k)));
    }
    assert_eq!(ring.len(), RING_ENTRIES - 1);
    assert_eq!((ring.get(0).unwrap().time, ring.get(448).unwrap().time), (4.0, 452.0));
    assert_eq!(ring.time, 3.0, "only the first push sets the time");
    ring.clear();
    assert!(ring.is_empty() && ring.read_at(5.0).is_none());
    assert!(ring.push(entry(1.0, 0)) && ring.time == 1.0, "empty again: the first push sets the time");
}

#[test]
fn the_ring_read_blends_between_the_blocks_around_its_time() {
    let mut ring = GhostRing::default();
    ring.push(entry(1.0, 0));
    assert!(ring.read_at(1.0).is_none(), "one block: nothing written");
    ring.push(entry(2.0, 1));
    ring.push(entry(4.0, 2));
    let r = ring.read_at(3.0).unwrap();
    assert_eq!((r.prev.sample, r.next.sample, r.u, r.at_end), (1, 2, 0.5, false));
    let r = ring.read_at(5.0).unwrap();
    assert_eq!((r.prev.sample, r.next.sample, r.u, r.at_end), (1, 2, 1.5, true));
    let r = ring.read_at(0.5).unwrap();
    assert_eq!((r.prev.sample, r.next.sample, r.u, r.at_end), (0, 1, -0.5, false));
    let r = ring.read_at(f32::NAN).unwrap();
    assert_eq!((r.prev.sample, r.next.sample), (0, 1));
    assert!(r.u.is_nan());
    let mut ring = GhostRing::default();
    ring.push(entry(0.0, 0));
    ring.push(entry(3.0, 1));
    let u = ring.read_at(1.0).unwrap().u;
    assert_eq!(u, ssx_formats::vmx::mul(ssx_formats::vmx::recip(3.0), 1.0));
}

#[test]
fn the_pose_is_the_blend_of_the_ring_read() {
    let r = replay(&[0.0, 1.0, 2.0], &[0.0, 10.0, 30.0]);
    let mut p = GhostPlayback::new();
    p.activate(&r);
    p.start();
    p.update_at(&r, 0.25);
    let x = p.pose(&r).unwrap().trajectory_position;
    assert!((x[0] - 2.5).abs() <= 10.0 * 0.001 && x[1..] == [0.0, 0.0], "{x:?}");
    let x = p.pose_at(&r, 1.5).unwrap().trajectory_position;
    assert!((x[0] - 20.0).abs() <= 20.0 * 0.001 && x[1..] == [0.0, 0.0], "{x:?}");
    let past = p.pose_at(&r, 3.0).unwrap();
    assert_eq!(past.trajectory_position, [30.0, 0.0, 0.0], "past the newest: on along its velocity, 0");
    assert_eq!(past.rotations, r.gmpy.samples[2].rotations, "the blend clamped to the newest block");
}

fn streamed(time: f32, x: f32) -> PoseEntry {
    PoseEntry { time, pose: pose(x) }
}

#[test]
fn a_streamed_ring_wraps_at_450_and_reads_across_the_seam() {
    let mut ring: GhostRing<PoseEntry> = GhostRing::default();
    for k in 0..RING_ENTRIES + 10 {
        assert!(ring.push(streamed(k as f32, 2.0 * k as f32)));
    }
    assert_eq!(ring.len(), RING_ENTRIES - 1, "449 held: the head met the tail eleven times");
    assert_eq!(ring.get(0).map(|e| e.time), Some(11.0), "0…10 dropped, the oldest is 11");
    assert_eq!(ring.get(RING_ENTRIES - 2).map(|e| e.time), Some(459.0));
    let p = ring.pose_at(449.25).unwrap();
    assert!((p.trajectory_position[0] - 898.5).abs() <= 2.0 * 0.001, "{:?}", p.trajectory_position);
    let r = ring.read_at(449.25).unwrap();
    assert_eq!((r.prev.time, r.next.time, r.at_end), (449.0, 450.0, false));
    assert!(ring.iter().zip(ring.iter().skip(1)).all(|(a, b)| a.time < b.time), "age order across the seam");
}

#[test]
fn a_streamed_ring_blends_hand_computed_samples() {
    let mut ring: GhostRing<PoseEntry> = GhostRing::default();
    assert!(ring.pose_at(10.0).is_none());
    ring.push(streamed(10.0, 4.0));
    assert!(ring.pose_at(10.0).is_none(), "one block: nothing written (0x82C6530C)");
    ring.push(streamed(10.5, 7.0));
    let u = ssx_formats::vmx::mul(ssx_formats::vmx::recip(0.5), 10.2f32 - 10.0);
    assert_eq!(ring.read_at(10.2).unwrap().u, u);
    let x = ring.pose_at(10.2).unwrap().trajectory_position[0];
    assert!((x - (4.0 + 3.0 * u)).abs() <= 3.0 * 0.001, "{x}");
    assert_eq!(ring.pose_at(11.0).unwrap().trajectory_position[0], 7.0, "u = 2: on along the newest's velocity, 0");
    ring.clear();
    assert!(ring.is_empty() && ring.pose_at(10.2).is_none(), "the clear 0x82C65170 empties it");
}

mod curve;
