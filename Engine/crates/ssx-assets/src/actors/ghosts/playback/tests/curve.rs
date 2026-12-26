use super::*;
use ssx_formats::ghost::{self, FLAG_IN_AIR};

const SHARE: f64 = f32::from_bits(0x3EAA_A64C) as f64;

fn block(p: [f32; 3], v: [f32; 3], flags: u8, n: [f32; 3]) -> GhostPose {
    GhostPose { trajectory_position: p, velocity: v, flags, ground_normal: n, ..pose(0.0) }
}

struct Model {
    p: [[f64; 3]; 4],
}

impl Model {
    fn of(a: &GhostPose, b: &GhostPose, ticks: f64, collapse: (bool, bool)) -> Self {
        let f = |v: [f32; 3]| v.map(f64::from);
        let (pa, pb, va, vb) = (f(a.trajectory_position), f(b.trajectory_position), f(a.velocity), f(b.velocity));
        let p1 = if collapse.0 { pa } else { std::array::from_fn(|i| pa[i] + va[i] * ticks * SHARE) };
        let p2 = if collapse.1 { pb } else { std::array::from_fn(|i| pb[i] - vb[i] * ticks * SHARE) };
        Self { p: [pa, p1, p2, pb] }
    }

    fn at(&self, s: f64) -> [f64; 3] {
        let t = 1.0 - s;
        let w = [t * t * t, 3.0 * s * t * t, 3.0 * s * s * t, s * s * s];
        std::array::from_fn(|i| (0..4).map(|k| w[k] * self.p[k][i]).sum())
    }

    fn speed(&self, s: f64) -> f64 {
        let t = 1.0 - s;
        let w = [-3.0 * t * t, 3.0 * t * t - 6.0 * s * t, 6.0 * s * t - 3.0 * s * s, 3.0 * s * s];
        let d: [f64; 3] = std::array::from_fn(|i| (0..4).map(|k| w[k] * self.p[k][i]).sum());
        d.iter().map(|x| x * x).sum::<f64>().sqrt()
    }

    fn length(&self, s: f64) -> f64 {
        let n = 4096;
        let h = s / n as f64;
        let sum: f64 = (0..=n)
            .map(|k| {
                let c = if k == 0 || k == n {
                    1.0
                } else if k % 2 == 1 {
                    4.0
                } else {
                    2.0
                };
                c * self.speed(h * k as f64)
            })
            .sum();
        sum * h / 3.0
    }

    fn at_share(&self, share: f64) -> [f64; 3] {
        let target = share * self.length(1.0);
        let (mut lo, mut hi) = (-2.0, 3.0);
        for _ in 0..100 {
            let mid = 0.5 * (lo + hi);
            if self.length(mid) < target { lo = mid } else { hi = mid }
        }
        self.at(0.5 * (lo + hi))
    }
}

fn distance(a: [f32; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (f64::from(a[i]) - b[i]).powi(2)).sum::<f64>().sqrt()
}

#[test]
fn past_the_newer_block_the_curve_runs_on_along_its_velocity() {
    let still = block([0.0; 3], [0.0; 3], 0, [0.0; 3]);
    let b = block([20.0, 1.0, -2.0], [0.5, 0.0, 0.0], 0, [0.0; 3]);
    let p = trajectory_point(&still, 1.0, &b, 2.0, 1.5);
    assert_eq!([p[0], p[1], p[2]], [35.0, 1.0, -2.0]);
    let code = (1000 << 20) | (512 << 10) | 512;
    let v = ghost::unpack_vector(code, [ghost::unpack_half(0x3C01); 3]);
    assert_eq!(v[0].to_bits(), 0x3F74_3D00);
    let b = GhostPose { velocity_code: code, ..block([20.0, 0.0, 0.0], v, 0, [0.0; 3]) };
    let p = trajectory_point(&still, 1.0, &b, 2.0, 1.3);
    assert_eq!(p[0].to_bits(), 0x4214_B127, "one rounding after the product");
    assert_eq!(p[3].to_bits(), 0x418B_8257);
}

#[test]
fn the_ring_pose_takes_the_curves_vector_over_the_velocity_word() {
    let code = (1000 << 20) | (512 << 10) | 512;
    let v = ghost::unpack_vector(code, [ghost::unpack_half(0x3C01); 3]);
    let a = GhostPose { velocity_code: code | 0x8000_0000, ..block([0.0; 3], v, 0, [0.0; 3]) };
    let b = GhostPose { velocity_code: code, ..block([20.0, 0.0, 0.0], v, 0, [0.0; 3]) };
    let speed = GhostPose::blend_with_speed(&a, &b, 1.0).1;
    let past = ring_pose(&a, 1.0, &b, 2.0, 1.3);
    assert_eq!((past.trajectory_position[0].to_bits(), past.velocity_code), (0x4214_B127, 0x418B_8257));
    assert_eq!(past.velocity, ghost::unpack_vector(0x018B_8257, [speed; 3]), "bit 30 (grinding) is not read");
    assert_eq!(past.rotations, b.rotations, "the blend at 1");
    let on = ring_pose(&a, 1.0, &b, 2.0, 0.5);
    let speed = GhostPose::blend_with_speed(&a, &b, 0.5).1;
    assert_eq!((on.velocity_code, on.velocity), (0, [-speed; 3]));
    assert_ne!(GhostPose::blend(&a, &b, 0.5).velocity_code, 0, "the blend alone writes the packed lerp, bit 31");
    let before = ring_pose(&a, 1.0, &b, 2.0, -0.5);
    assert_eq!(before.flags, a.flags);
    assert_eq!(before.snow_coverage.to_bits(), GhostPose::blend(&a, &b, 0.0).snow_coverage.to_bits());
}

#[test]
fn the_curve_starts_and_ends_at_the_blocks() {
    let a = block([1.0, 2.0, 3.0], [0.25, 0.0, 0.125], 0, [0.0; 3]);
    let b = block([9.0, 2.0, 7.0], [0.0, 0.5, 0.25], 0, [0.0; 3]);
    assert_eq!(trajectory_point(&a, 0.0, &b, 0.5, 0.0), [1.0, 2.0, 3.0, 0.0]);
    let end = trajectory_point(&a, 0.0, &b, 0.5, 1.0);
    assert!(distance([end[0], end[1], end[2]], [9.0, 2.0, 7.0]) < 1e-5, "{end:?}");
}

#[test]
fn between_the_blocks_the_curve_is_the_bezier_at_constant_arc_length() {
    let a = block([0.0, 0.0, 0.0], [0.6, 0.0, 0.0], 0, [0.0; 3]);
    let b = block([10.0, 0.0, 10.0], [0.0, 0.0, 0.6], 0, [0.0; 3]);
    let model = Model::of(&a, &b, 30.0, (false, false));
    let whole = model.length(1.0);
    for u in [0.1, 0.25, 0.5, 0.75, 0.9] {
        let p = trajectory_point(&a, 4.0, &b, 4.5, u);
        let p = [p[0], p[1], p[2]];
        assert!(distance(p, model.at_share(f64::from(u))) <= 0.001 * whole + 1e-4, "{u}: {p:?}");
        let chord = [10.0 * f64::from(u), 0.0, 10.0 * f64::from(u)];
        assert!(distance(p, chord) > 0.5, "{u}: the curve, not the chord");
    }
}

#[test]
fn the_in_air_switch_drops_a_control_point() {
    let up = [0.0, 1.0, 0.0];
    let ground = block([0.0; 3], [0.5, 0.0, 0.0], 0, up);
    let steep = block([10.0, 4.0, 0.0], [0.3, 0.4, 0.0], FLAG_IN_AIR, up);
    let flat = block([10.0, 0.5, 0.0], [0.5, 0.1, 0.0], FLAG_IN_AIR, up);
    let check = |a: &GhostPose, b: &GhostPose, collapse| {
        let model = Model::of(a, b, 30.0, collapse);
        let p = trajectory_point(a, 0.0, b, 0.5, 0.4);
        let d = distance([p[0], p[1], p[2]], model.at_share(0.4));
        assert!(d <= 0.001 * model.length(1.0) + 1e-4, "{collapse:?}: {p:?} {d}");
    };
    check(&ground, &steep, (true, false));
    check(&ground, &flat, (false, false));
    let landing = block([10.0, -3.0, 0.0], [0.5, 0.0, 0.0], 0, up);
    let falling = block([0.0; 3], [0.4, -0.3, 0.0], FLAG_IN_AIR, up);
    check(&falling, &landing, (false, true));
    let level = block([0.0; 3], [0.5, 0.0, 0.0], FLAG_IN_AIR, up);
    check(&level, &landing, (false, false));
}

#[test]
fn below_zero_the_curve_runs_back_or_halves_towards_the_first_block() {
    let a = block([0.0; 3], [0.5, 0.0, 0.0], 0, [0.0; 3]);
    let b = block([10.0, 0.0, 0.0], [0.0; 3], 0, [0.0; 3]);
    let p = trajectory_point(&a, 0.0, &b, 1.0, -0.1);
    assert!((p[0] + 1.0).abs() <= 0.001 * 10.0 && p[1..3] == [0.0, 0.0], "{p:?}");
    let still = block([0.0; 3], [0.0; 3], 0, [0.0; 3]);
    let p = trajectory_point(&still, 0.0, &block([10.0, 0.0, 0.0], [0.0; 3], 0, [0.0; 3]), 1.0, -0.25);
    assert_eq!(p, [30.0 * 2f32.powi(-36) + 20.0 * 2f32.powi(-54), 0.0, 0.0, 0.0]);
}
