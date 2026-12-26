use super::*;

#[derive(Clone)]
pub struct GhostIdle {
    animator: Animator,
    trajectory: usize,
    elapsed: f32,
}

impl GhostIdle {
    pub fn new(db: &AssetDb, rig: &GhostRig, floats: &[String]) -> Result<Self> {
        let animator = Animator::new(db, GHOST_IDLE, &rig.rig, rig.bind.clone(), floats)?;
        Ok(Self { animator, trajectory: rig.trajectory, elapsed: 0.0 })
    }

    pub fn update(&mut self, dt_ticks: f32) {
        self.animator.set("deltaTicks", dt_ticks);
        self.animator.update(dt_ticks);
        self.elapsed += dt_ticks;
    }

    pub fn pose(&self) -> RigPose {
        self.animator.pose()
    }

    pub fn elapsed(&self) -> f32 {
        self.elapsed
    }

    pub fn placed(&self, offset: [f32; 3], orientation: [f32; 4]) -> [f32; 3] {
        let pose = self.pose();
        place_trajectory(&pose.nodes[self.trajectory], offset, orientation).0
    }

    pub fn reset(&mut self) {
        self.animator.reset();
        self.elapsed = 0.0;
    }
}

impl std::fmt::Debug for GhostIdle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GhostIdle")
            .field("elapsed", &self.elapsed)
            .field("playing", &self.animator.playing())
            .finish_non_exhaustive()
    }
}

pub fn place_trajectory(clip: &Srt, offset: [f32; 3], orientation: [f32; 4]) -> ([f32; 3], [f32; 4]) {
    let [x, y, z, _] =
        crate::rigamate::rotate(orientation, [clip.translation[0], clip.translation[1], clip.translation[2], 0.0]);
    ([offset[0] + x, offset[1] + y, offset[2] + z], crate::rigamate::quat_mul(orientation, clip.rotation))
}
