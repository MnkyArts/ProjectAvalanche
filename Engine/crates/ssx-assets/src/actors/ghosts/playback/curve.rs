use ssx_formats::ghost::FLAG_IN_AIR;
use ssx_formats::vmx;

use super::super::GhostPose;

type Lanes = [f32; 4];

const TICKS_PER_SECOND: f32 = 60.0;
const CONTROL_SHARE: f32 = f32::from_bits(0x3EAA_A64C);
const TAKEOFF_LIMIT: f32 = 0.25;
const LANDING_LIMIT: f32 = 0.0;
const BASIS: [Lanes; 4] = [[-1.0, 3.0, -3.0, 1.0], [3.0, -6.0, 3.0, 0.0], [-3.0, 3.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]];
const NODES: [u32; 5] = [0x0000_0000, 0x3F09_D920, 0xBF09_D920, 0x3F67_FB67, 0xBF67_FB67];
const WEIGHTS: [u32; 5] = [0x3F11_A2B4, 0x3EF5_0ED1, 0x3EF5_0ED1, 0x3E72_9CF6, 0x3E72_9CF6];
const TOLERANCE_SHARE: f32 = f32::from_bits(0x3A83_126F);
const INSIDE_BRACKET: f32 = f32::from_bits(0xB8D1_B717);
const SEARCH_STEPS: usize = 16;

fn lanes(f: impl Fn(usize) -> f32) -> Lanes {
    std::array::from_fn(f)
}

fn xyz(v: Lanes) -> [f32; 3] {
    [v[0], v[1], v[2]]
}

fn abs(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7FFF_FFFF)
}

fn point(p: &GhostPose) -> Lanes {
    let [x, y, z] = p.trajectory_position;
    [x, y, z, f32::from_bits(p.velocity_code)]
}

fn velocity(p: &GhostPose) -> Lanes {
    let [x, y, z] = p.velocity;
    [x, y, z, x]
}

fn span_ticks(ta: f32, tb: f32) -> f32 {
    let ticks = (tb - ta) * TICKS_PER_SECOND;
    if -ticks >= 0.0 { 0.0 } else { ticks }
}

fn length(v: Lanes) -> f32 {
    let d = vmx::dot3(xyz(v), xyz(v));
    if vmx::eq(0.0, d) { 0.0 } else { vmx::mul(d, vmx::rsqrt(d)) }
}

fn unit(v: Lanes) -> Lanes {
    let d = vmx::dot3(xyz(v), xyz(v));
    let r = vmx::rsqrt(d);
    let len = if vmx::eq(d, 0.0) { 0.0 } else { vmx::mul(d, r) };
    if vmx::gt(len, 0.0) { lanes(|i| vmx::mul(v[i], r)) } else { [0.0; 4] }
}

fn coefficients(p: [Lanes; 4]) -> [Lanes; 4] {
    let p = p.map(|q| [q[0], q[1], q[2], 0.0]);
    BASIS.map(|row| {
        lanes(|i| {
            let c = vmx::mul(p[0][i], row[0]);
            let c = vmx::madd(p[1][i], row[1], c);
            let c = vmx::madd(p[2][i], row[2], c);
            vmx::madd(p[3][i], row[3], c)
        })
    })
}

fn speed_at(m: &[Lanes; 4], t: f32) -> f32 {
    let (squared, doubled) = ((t * t) * 3.0, t * 2.0);
    length(lanes(|i| {
        let d = vmx::mul(m[0][i], squared);
        let d = vmx::madd(m[1][i], doubled, d);
        let d = vmx::madd(m[2][i], 1.0, d);
        vmx::madd(m[3][i], 0.0, d)
    }))
}

fn arc_length(m: &[Lanes; 4], lo: f32, hi: f32) -> f32 {
    let (mid, span) = ((lo + hi) * 0.5, hi - lo);
    let mut sum = 0.0f32;
    for (node, weight) in NODES.iter().zip(WEIGHTS) {
        let t = (f32::from_bits(*node) * span).mul_add(0.5, mid);
        sum += vmx::mul(speed_at(m, t), f32::from_bits(weight));
    }
    (sum * span) * 0.5
}

fn arc_parameter(m: &[Lanes; 4], u: f32) -> f32 {
    let whole = arc_length(m, 0.0, 1.0);
    let (target, tolerance) = (whole * u, whole * TOLERANCE_SHARE);
    let (mut lo, mut hi, mut s) = (0.0f32, 1.0f32, u);
    for _ in 0..SEARCH_STEPS {
        let e = arc_length(m, 0.0, s) - target;
        if !vmx::gt(abs(e), tolerance) {
            break;
        }
        if e < 0.0 {
            lo = s;
        } else {
            hi = s;
        }
        let rate = speed_at(m, s);
        let past_hi = (s - hi).mul_add(rate, -e);
        let past_lo = (s - lo).mul_add(rate, -e);
        s = if past_hi * past_lo < INSIDE_BRACKET { s - e / rate } else { (hi + lo) * 0.5 };
    }
    s
}

pub fn trajectory_point(a: &GhostPose, ta: f32, b: &GhostPose, tb: f32, u: f32) -> Lanes {
    let ticks = span_ticks(ta, tb);
    let share = ticks * CONTROL_SHARE;
    let (pa, pb, va, vb) = (point(a), point(b), velocity(a), velocity(b));
    let mut p1 = lanes(|i| vmx::madd(va[i], share, pa[i]));
    let mut p2 = lanes(|i| vmx::sub(pb[i], vmx::mul(vb[i], share)));
    let (a_air, b_air) = (a.flags & FLAG_IN_AIR != 0, b.flags & FLAG_IN_AIR != 0);
    if a_air != b_air {
        let (direction, normal, limit) =
            if a_air { (va, b.ground_normal, LANDING_LIMIT) } else { (vb, a.ground_normal, TAKEOFF_LIMIT) };
        let along = abs(vmx::dot3(normal, xyz(unit(direction))));
        if vmx::gt(along, limit) && vmx::gt(1.0, u) {
            if a_air {
                p2 = pb;
            } else {
                p1 = pa;
            }
        }
    }
    if vmx::gt(u, 1.0) {
        let past = vmx::sub(u, 1.0);
        return lanes(|i| vmx::madd(vmx::mul(vb[i], ticks), past, pb[i]));
    }
    let m = coefficients([pa, p1, p2, pb]);
    let s = arc_parameter(&m, u);
    let squared = s * s;
    let cubed = squared * s;
    lanes(|i| {
        let c = vmx::mul(m[0][i], cubed);
        let c = vmx::madd(m[1][i], squared, c);
        let c = vmx::madd(m[2][i], s, c);
        vmx::madd(m[3][i], 1.0, c)
    })
}
