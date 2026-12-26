use super::playback::{GhostPlayback, GhostRing, trajectory_point};
use super::{GhostPose, GhostReplay};

const VELOCITY_TICKS_PER_SECOND: f32 = 60.0;

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn length3(v: [f32; 3]) -> f32 {
    v.iter().map(|c| c * c).sum::<f32>().sqrt()
}

#[derive(Clone, Copy, Debug)]
pub struct PlayedBlocks<'a> {
    ring: &'a GhostRing,
    poses: &'a [GhostPose],
}

impl GhostPlayback {
    pub fn played<'a>(&'a self, replay: &'a GhostReplay) -> PlayedBlocks<'a> {
        PlayedBlocks { ring: self.ring(), poses: &replay.gmpy.samples }
    }
}

impl PlayedBlocks<'_> {
    fn len(&self) -> usize {
        self.ring.len()
    }

    fn time(&self, k: usize) -> Option<f32> {
        Some(self.ring.get(k)?.time)
    }

    fn pose(&self, k: usize) -> Option<&GhostPose> {
        self.poses.get(self.ring.get(k)?.sample)
    }

    fn point(&self, k: usize) -> Option<[f32; 3]> {
        Some(self.pose(k)?.trajectory_position)
    }

    pub fn trajectory_position(&self, t: f32) -> Option<[f32; 3]> {
        let r = self.ring.read_at(t)?;
        let (a, b) = (self.poses.get(r.prev.sample)?, self.poses.get(r.next.sample)?);
        let [x, y, z, _] = trajectory_point(a, r.prev.time, b, r.next.time, r.u);
        Some([x, y, z])
    }

    // PORT(choice): the trail's path between two samples (0.366 s apart, 11.6 m at the median speed of 31.8 m/s, over
    // the 727 disc replays) is the cubic Hermite through both samples' trajectory points along both recorded
    // velocities. With every second sample held out (164 043 samples of the 727 replays), it misses the held-out point
    // by 0.26 m (median; 3.2 m at the 99th percentile), the straight line by 1.33 m (6.1 m). A velocity that does not
    // fit the samples (a replay written without velocities) gives way to the neighbours' slope, and no tangent is longer
    // than twice the chord, so the curve makes no loop where a rider crashes. The console's trail sampled the drawn
    // rider every 0.1 s through a Catmull-Rom spline: the rider runs on `FUN_82C795A8`'s Bézier (controls at a third of
    // the tick span's velocity, 0.3333, walked at constant arc length), which this curve does not follow.
    pub fn trail_position(&self, t: f32) -> Option<[f32; 3]> {
        let r = self.ring.read_at(t)?;
        let (a, b) = (r.index - 1, r.index);
        if r.at_end || !(0.0..=1.0).contains(&r.u) || self.jumps(a) {
            return self.trajectory_position(t);
        }
        let h = self.time(b)? - self.time(a)?;
        let (p0, p1) = (self.point(a)?, self.point(b)?);
        let (m0, m1) = (self.trail_tangent(a, a, h)?, self.trail_tangent(b, a, h)?);
        let u = r.u;
        let (u2, u3) = (u * u, u * u * u);
        Some(std::array::from_fn(|k| {
            (2.0 * u3 - 3.0 * u2 + 1.0) * p0[k]
                + (u3 - 2.0 * u2 + u) * m0[k]
                + (3.0 * u2 - 2.0 * u3) * p1[k]
                + (u3 - u2) * m1[k]
        }))
    }

    pub fn jumped_between(&self, from: f32, to: f32) -> bool {
        let n = self.len();
        let count = |f: &dyn Fn(f32) -> bool| (0..n).filter(|&k| self.time(k).is_some_and(f)).count();
        let (first, last) = (count(&|x| x <= from), count(&|x| x < to));
        (first.max(1)..=last.min(n.saturating_sub(1))).any(|b| self.jumps(b - 1))
    }

    fn jumps(&self, a: usize) -> bool {
        let (Some(from), Some(to)) = (self.pose(a), self.pose(a + 1)) else { return false };
        let (Some(t0), Some(t1)) = (self.time(a), self.time(a + 1)) else { return false };
        let speed = length3(from.velocity).max(length3(to.velocity)) * VELOCITY_TICKS_PER_SECOND;
        let span = length3(sub3(to.trajectory_position, from.trajectory_position));
        speed > 0.0 && span > (1.6 * speed + 12.0) * (t1 - t0)
    }

    fn trail_tangent(&self, at: usize, segment: usize, h: f32) -> Option<[f32; 3]> {
        let chord = length3(sub3(self.point(segment + 1)?, self.point(segment)?));
        let (mut before, mut after) = (at.saturating_sub(1), (at + 1).min(self.len().saturating_sub(1)));
        if before < at && self.jumps(before) {
            before = at;
        }
        if after > at && self.jumps(at) {
            after = at;
        }
        let span = (self.time(after)? - self.time(before)?).max(f32::EPSILON);
        let slope = sub3(self.point(after)?, self.point(before)?).map(|d| d / span);
        let velocity = self.pose(at)?.velocity.map(|v| v * VELOCITY_TICKS_PER_SECOND);
        let off = length3(sub3(velocity, slope));
        let v = if off < length3(slope).max(5.0) { velocity } else { slope };
        let m = v.map(|x| x * h);
        let most = (2.0 * chord / length3(m).max(f32::EPSILON)).min(1.0);
        Some(m.map(|x| x * most))
    }
}

#[cfg(test)]
mod tests;
