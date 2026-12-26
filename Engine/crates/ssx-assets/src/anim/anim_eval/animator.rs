use super::*;

#[derive(Clone)]
pub struct Animator {
    pub graph: Graph,
    clips: std::sync::Arc<Vec<RigClip>>,
    clip_index: std::sync::Arc<HashMap<ssx_formats::ant::Guid, usize>>,
    pub bind: RigPose,
    pub rig: crate::anim_pose::PoseRig,
    root: Box<dyn Controller>,
    pub root_id: CtrlId,
    pub gs: GameState,
    pub problems: Vec<String>,
    physics: Option<StepPhysics>,
}

impl Animator {
    pub fn new(
        db: &crate::anim_db::AssetDb,
        root: &str,
        rig: &ssx_formats::crsf::SceneGraph,
        bind: Vec<crate::character::Srt>,
        floats: &[String],
    ) -> anyhow::Result<Self> {
        let (graph, root_id) = Graph::load(db, root)?;
        Self::of_graph(db, graph, root_id, rig, bind, floats)
    }

    pub fn new_looping(
        db: &crate::anim_db::AssetDb,
        root: &str,
        looping: crate::anim_graph::LoopFields,
        rig: &ssx_formats::crsf::SceneGraph,
        bind: Vec<crate::character::Srt>,
        floats: &[String],
    ) -> anyhow::Result<Self> {
        let (mut graph, subject) = Graph::load(db, root)?;
        let id = graph.ctrls.len();
        graph.ctrls.push((format!("{root} (Looping)"), looping.ctrl(Some(subject))));
        Self::of_graph(db, graph, id, rig, bind, floats)
    }

    fn of_graph(
        db: &crate::anim_db::AssetDb,
        graph: Graph,
        root_id: CtrlId,
        rig: &ssx_formats::crsf::SceneGraph,
        bind: Vec<crate::character::Srt>,
        floats: &[String],
    ) -> anyhow::Result<Self> {
        let (mut clips, mut clip_index, mut problems) = crate::rig_anim::load_clips_db(db, rig, &graph.clip_guids())?;
        let face = graph.clips_on(crate::rig_anim::FACE_POSER);
        if !face.is_empty() {
            let (face, index, failed) = crate::rig_anim::load_face_clips_db(db, rig, &face)?;
            clip_index.extend(index.into_iter().map(|(g, i)| (g, i + clips.len())));
            clips.extend(face);
            problems.extend(failed);
        }
        let (_, all) = db
            .streams
            .iter()
            .find(|(n, _)| n == crate::rig_anim::RIG_BUNDLE)
            .ok_or_else(|| anyhow::anyhow!("anim_all.cba not loaded"))?;
        let dofs = ssx_formats::ant_anim::dof_list(all, "genchar_rig", "AnimRig")?;
        let pose_rig = crate::anim_pose::PoseRig::new(rig, &dofs, floats);
        if let Some(p) =
            graph.blends.iter().filter_map(|b| b.pivot.as_deref()).find(|p| pose_rig.node(&p.joint).is_none())
        {
            anyhow::bail!("a {} pivots on {}, which the rig does not have", crate::anim_graph::PIVOT_BLEND, p.joint);
        }
        let bind = RigPose { nodes: bind, floats: vec![0.0; floats.len()] };
        let gs = GameState::new(&graph);
        let root = {
            let env =
                Env { g: &graph, clips: &clips, clip_index: &clip_index, bind: &bind, rig: &pose_rig, physics: None };
            instantiate(&env, &gs, root_id)
        };
        let (clips, clip_index) = (std::sync::Arc::new(clips), std::sync::Arc::new(clip_index));
        Ok(Self { graph, clips, clip_index, bind, rig: pose_rig, root, root_id, gs, problems, physics: None })
    }

    pub(super) fn env(&self) -> Env<'_> {
        Env {
            g: &self.graph,
            clips: &self.clips,
            clip_index: &self.clip_index,
            bind: &self.bind,
            rig: &self.rig,
            physics: self.physics.as_ref(),
        }
    }

    pub fn exit(&mut self) {
        let env = Env {
            g: &self.graph,
            clips: &self.clips,
            clip_index: &self.clip_index,
            bind: &self.bind,
            rig: &self.rig,
            physics: self.physics.as_ref(),
        };
        self.root.exit(&env, &self.gs);
    }

    pub fn set_physics(&mut self, physics: Option<StepPhysics>) {
        self.physics = physics;
    }

    pub fn delta(&self) -> Delta {
        let env = self.env();
        self.root.delta(&env, &self.gs)
    }

    pub fn clip_count(&self) -> usize {
        self.clips.len()
    }

    pub fn package_clips(&self) -> Vec<(&str, &str)> {
        self.clips.iter().filter_map(|c| c.package().map(|m| (c.name.as_str(), m.source.as_str()))).collect()
    }

    pub fn reset(&mut self) {
        self.reset_with_random(RandomState(std::sync::atomic::AtomicU32::new(self.graph.random_seed.unwrap_or(0))));
    }

    pub fn reset_with_random(&mut self, random: RandomState) {
        self.gs = GameState::new(&self.graph);
        self.gs.random = random;
        let env = self.env();
        let root = instantiate(&env, &self.gs, self.root_id);
        self.root = root;
    }

    pub fn set_time(&mut self, t: f32) {
        let env = Env {
            g: &self.graph,
            clips: &self.clips,
            clip_index: &self.clip_index,
            bind: &self.bind,
            rig: &self.rig,
            physics: self.physics.as_ref(),
        };
        self.root.set_time(&env, &self.gs, t);
    }

    pub fn take_audio_tags(&mut self) -> Vec<AudioTagEvent> {
        std::mem::take(&mut self.gs.audio_tags)
    }

    pub fn clear_audio_tags(&mut self) {
        self.gs.audio_tags.clear();
        self.gs.drivers.clear();
        self.gs.queries.clear();
        self.gs.pins.clear();
    }

    pub fn take_driver_events(&mut self) -> Vec<DriverEvent> {
        std::mem::take(&mut self.gs.drivers)
    }

    pub fn take_pin_events(&mut self) -> Vec<PinEvent> {
        std::mem::take(&mut self.gs.pins)
    }

    pub fn take_queued_queries(&mut self) -> Vec<String> {
        std::mem::take(&mut self.gs.queries)
    }

    pub fn update(&mut self, dt: f32) {
        let env = Env {
            g: &self.graph,
            clips: &self.clips,
            clip_index: &self.clip_index,
            bind: &self.bind,
            rig: &self.rig,
            physics: self.physics.as_ref(),
        };
        self.gs.updated_nodes.clear();
        self.gs.transition_tags.clear();
        self.root.update(&env, &mut self.gs, dt);
    }

    pub fn anim_pose(&self) -> AnimPose {
        let env = self.env();
        let mut out = AnimPose::empty(&self.bind);
        self.root.pose(&env, &self.gs, &mut out);
        out.fill_invalid(&self.bind);
        out
    }

    pub fn pose(&self) -> RigPose {
        self.anim_pose().pose
    }

    pub fn playing(&self) -> Vec<(String, f32)> {
        let env = self.env();
        let mut out = Vec::new();
        self.root.label(&env, 1.0, &mut out);
        out.retain(|x| x.1 > 0.01);
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out
    }

    pub fn path(&self) -> Vec<String> {
        self.path_times().into_iter().map(|n| n.0).collect()
    }

    pub fn path_times(&self) -> Vec<(String, f32)> {
        self.path_nodes().into_iter().map(|n| (n.name, n.time)).collect()
    }

    pub fn path_nodes(&self) -> Vec<PathNode> {
        let env = self.env();
        let mut out = Vec::new();
        self.root.path(&env, &mut out);
        out
    }

    pub fn updated_nodes(&self) -> &[u64] {
        &self.gs.updated_nodes
    }

    pub fn take_transition_tags(&mut self) -> Vec<crate::anim_graph::GameTag> {
        std::mem::take(&mut self.gs.transition_tags)
    }

    pub fn running_nodes(&self, dt: f32) -> Vec<String> {
        let env = self.env();
        self.root.as_flow().map_or_else(Vec::new, |f| f.running_nodes(&env, dt))
    }

    pub fn set(&mut self, name: &str, v: f32) {
        if let Some(i) = self.graph.signal_id(name) {
            self.gs.set(i, v);
        }
    }

    pub fn get(&self, name: &str) -> f32 {
        self.graph.signal_id(name).map_or(0.0, |i| self.gs.get(i))
    }

    pub fn set_vector(&mut self, name: &str, v: [f32; 4]) {
        if let Some(i) = self.graph.signal_id(name) {
            self.gs.set_vector(i, v);
        }
    }

    pub fn vector(&self, name: &str) -> [f32; 4] {
        self.graph.signal_id(name).map_or([0.0; 4], |i| self.gs.vector(i))
    }
}
