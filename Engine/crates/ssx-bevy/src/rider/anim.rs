use bevy::math::{Quat, Vec3, Vec4};
use ssx_assets::anim_eval::Animator;
use ssx_assets::anim_rigops::LegRigOps;
use ssx_assets::character::Srt;
use ssx_assets::rig_anim::RigPose;
use ssx_assets::rigamate::RigamateRig;
use ssx_formats::crsf::SceneGraph;
use ssx_physics::curve::Curve;
use ssx_physics::graph::{BigHeadOp, RiderGraph, RiderRigOps};
use ssx_physics::rider::RiderState;

pub use ssx_physics::graph::CarveAnimTuning;

#[derive(Clone, Copy, Debug)]
pub struct AnimInput<'a> {
    pub state: &'a RiderState,
    pub frac: f32,
    pub roots: (Vec3, Vec3),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointRecord {
    pub s: Vec3,
    pub q: Quat,
    pub p: Vec3,
}

pub fn world_records(rig: &SceneGraph, nodes: &[Srt], root: Vec3) -> Vec<JointRecord> {
    ssx_assets::anim_rigops::global_pose(rig, nodes)
        .into_iter()
        .map(|w| JointRecord {
            s: Vec3::new(w.s[0], w.s[1], w.s[2]),
            q: Quat::from_array(w.q),
            p: root + Vec3::new(w.t[0], w.t[1], w.t[2]),
        })
        .collect()
}

pub fn interpolate_records(a: &[JointRecord], b: &[JointRecord], frac: f32, out: &mut Vec<JointRecord>) {
    out.clear();
    if a.len() != b.len() {
        out.extend_from_slice(if frac < 0.5 { a } else { b });
        return;
    }
    out.extend(a.iter().zip(b).map(|(a, b)| {
        let qb = if a.q.dot(b.q) > 0.0 { b.q } else { -b.q };
        JointRecord {
            s: a.s.lerp(b.s, frac),
            q: Quat::from_vec4(Vec4::from(a.q).lerp(Vec4::from(qb), frac)).normalize(),
            p: a.p.lerp(b.p, frac),
        }
    }));
}

pub fn snapshot_block(records: &[JointRecord], reference: Vec3) -> Vec<JointRecord> {
    use ssx_formats::vmx::{add, pack_half, sub, unpack_half};
    let half = |x: f32| unpack_half(pack_half(x));
    let r = reference.to_array();
    records
        .iter()
        .map(|j| {
            let p = j.p.to_array();
            JointRecord {
                s: Vec3::from_array(j.s.to_array().map(half)),
                q: Quat::from_array(j.q.to_array().map(half)),
                p: Vec3::from_array(std::array::from_fn(|i| add(half(sub(p[i], r[i])), r[i]))),
            }
        })
        .collect()
}

pub fn player_speed(s: &RiderState, in_air: bool) -> f32 {
    let _ = in_air;
    s.player_speed
}

pub struct RiderAnimation {
    graph: RiderGraph,
    rig_ops: RiderRigOps,
    rig: SceneGraph,
    prev: RigPose,
    curr: RigPose,
    render: Vec<JointRecord>,
    bind_records: Vec<JointRecord>,
    player_speed: f32,
    posed: u64,
    foot: Option<Box<OnFoot>>,
}

struct OnFoot {
    fit: super::foot::Fit,
    bind: RigPose,
    poser: Option<super::foot::FootPoser>,
    mixed: RigPose,
    drawn: RigPose,
}

pub struct LoadedAnimation {
    pub anim: RiderAnimation,
    pub rig: SceneGraph,
    pub bind: Vec<Srt>,
    pub problems: Vec<String>,
}

impl RiderAnimation {
    pub fn load(
        big_root: &std::path::Path,
        character: &ssx_assets::character::Character,
        name: &str,
    ) -> anyhow::Result<LoadedAnimation> {
        use anyhow::Context;
        use ssx_assets::rig_anim::{RIG_BUNDLE, float_dofs, has_bundle};
        let mut problems = Vec::new();
        let (rig, bind, _) =
            ssx_assets::anim_rigops::extend_character_rig(big_root, &character.rig, &character.bind_pose())?;
        rig.find("AITrajectory").context("the rig has no AITrajectory node")?;
        let floats = float_dofs(big_root)?;
        let rigamate = match RigamateRig::load(big_root, &rig, &bind, name) {
            Ok((r, p)) => {
                problems.extend(p);
                Some(r)
            }
            Err(e) => {
                problems.push(format!("rigamate not loaded: {e:#}"));
                None
            }
        };
        let own = format!("{name}.cba");
        let bundles: Vec<&str> =
            if has_bundle(big_root, &own) { vec![RIG_BUNDLE, own.as_str()] } else { vec![RIG_BUNDLE] };
        let db = ssx_assets::anim_db::AssetDb::load(big_root, &bundles)?;
        let animator = Animator::new(&db, ssx_physics::graph::RIDER_GRAPH_ROOT, &rig, bind.clone(), &floats)?;
        let legs = LegRigOps::new(&rig, &floats);
        if legs.is_none() {
            problems.push("leg rig ops: the rig lacks a leg or effector joint".into());
        }
        let curve = db
            .by_name("curve_traj_height_lean_modifier_blend_curve")
            .map(|c| {
                c.array("RuntimeControlPoints")
                    .iter()
                    .filter_map(|v| match v {
                        ssx_formats::ant::Value::Vector2(p) => Some(*p),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let big_head = match BigHeadOp::load(&db, &rig) {
            Ok(b) => Some(b),
            Err(e) => {
                problems.push(format!("PlayerBigHeadSceneOp not loaded: {e:#}"));
                None
            }
        };
        let faces = [name, character.face_set.as_str()];
        let face = match ssx_assets::face_poser::FacePoser::of_character(big_root, &db, faces, &rig, &floats) {
            Ok(Some((face, missing))) => {
                problems.extend(missing.iter().map(|dof| format!("{}: the rig has no {dof}", face.library)));
                Some(face)
            }
            Ok(None) => None,
            Err(e) => {
                problems.push(format!("face poser not loaded: {e:#}"));
                None
            }
        };
        let rig_ops = RiderRigOps::new(legs, Curve::new(curve), rigamate, big_head, face, &floats);
        let carve = CarveAnimTuning::load(&db)?;
        let level_start = match ssx_physics::graph::LevelStartGraph::load(&db, &rig, bind.clone(), &floats) {
            Ok(s) => Some(s),
            Err(e) => {
                problems.push(format!("level start graph not loaded: {e:#}"));
                None
            }
        };
        let scripts = ssx_physics::anim_lua::AnimScripts::from_db(&db)?;
        let mut anim = RiderAnimation::new(animator, rig_ops, rig.clone(), carve, &floats, scripts);
        if let Some(level_start) = level_start {
            anim.set_level_start(level_start);
        }
        match ssx_physics::graph::RewindAssets::load(&db, &rig, bind.clone(), &floats) {
            Ok(r) => anim.graph_mut().set_rewind(r),
            Err(e) => problems.push(format!("rewind graph not loaded: {e:#}")),
        }
        Ok(LoadedAnimation { anim, rig, bind, problems })
    }

    pub fn new(
        animator: Animator,
        rig_ops: RiderRigOps,
        rig: SceneGraph,
        carve: CarveAnimTuning,
        floats: &[String],
        scripts: ssx_physics::anim_lua::AnimScripts,
    ) -> Self {
        let graph = RiderGraph::new(animator, rig.clone(), floats, carve, scripts);
        let bind = graph.pose().clone();
        let bind_records = world_records(&rig, &bind.nodes, Vec3::ZERO);
        Self {
            graph,
            rig_ops,
            rig,
            prev: bind.clone(),
            render: Vec::new(),
            bind_records,
            curr: bind,
            player_speed: 0.0,
            posed: 0,
            foot: None,
        }
    }

    pub fn prepare_foot(&mut self, fit: super::foot::Fit) {
        let bind = self.graph.pose().clone();
        let (mixed, drawn) = (bind.clone(), bind.clone());
        self.foot = Some(Box::new(OnFoot { fit, bind, poser: None, mixed, drawn }));
    }

    pub fn load_foot(&mut self, big_root: &std::path::Path) {
        if let Some(f) = self.foot.as_deref_mut()
            && f.poser.is_none()
        {
            f.poser = Some(super::foot::FootPoser::new(big_root, &self.rig, &f.bind, f.fit));
        }
    }

    pub fn set_level_start(&mut self, start: ssx_physics::graph::LevelStartGraph) {
        self.graph.set_level_start(start);
    }

    pub fn graph_mut(&mut self) -> &mut RiderGraph {
        &mut self.graph
    }

    pub fn reset(&mut self) {
        self.graph.reset();
        self.rig_ops.reset();
        self.posed = 0;
    }

    pub fn clip_lines(&self) -> Vec<String> {
        let a = self.graph.animator();
        let mut v = vec![format!(
            "graph SF_Ride: {} controllers, {} signals, {} clips bound",
            a.graph.ctrls.len(),
            a.graph.signals.len(),
            a.clip_count()
        )];
        v.extend(a.problems.iter().map(|p| format!("clip problem: {p}")));
        if let Some(summary) = self.rig_ops.rigamate_summary() {
            v.push(format!("rigamate: {summary}"));
        }
        if let Some(face) = self.rig_ops.face() {
            v.push(format!("face poser: {}, {} poses on {} joints", face.library, face.len(), face.joints().len()));
        }
        if let Some(joints) = self.rig_ops.big_head_joints() {
            let name = |j: Option<usize>| j.and_then(|i| self.rig.nodes.get(i)).map_or("-", |n| n.name.as_str());
            let [head, left, right] = joints.map(name);
            v.push(format!("PlayerBigHeadSceneOp: head {head}, hands {left} / {right}"));
        }
        v
    }
}

impl RiderAnimation {
    pub fn after_step(&mut self, s: &RiderState) {
        self.player_speed = s.player_speed;
        let mut pose = self.rig_ops.apply(s, &self.graph);
        if let Some(poser) = self.foot.as_deref_mut().and_then(|f| f.poser.as_mut())
            && !self.graph.path().first().is_some_and(|n| n == "state_rewind")
            && poser.apply(s, &self.rig, &mut pose)
        {
            self.rig_ops.rigamate_again(&mut pose);
        }
        self.graph.set_actor_pose(&pose);
        self.prev = if self.posed == 0 { pose.clone() } else { std::mem::replace(&mut self.curr, pose.clone()) };
        self.curr = pose;
        self.posed += 1;
    }

    pub fn update(&mut self, a: &AnimInput) -> &[JointRecord] {
        if self.posed == 0 {
            self.after_step(a.state);
        }
        let frac = a.frac.clamp(0.0, 1.0);
        if self.foot_between(a.state, frac)
            && let Some(f) = self.foot.as_deref()
        {
            self.render = world_records(&self.rig, &f.drawn.nodes, a.roots.0.lerp(a.roots.1, frac));
            return &self.render;
        }
        let a_records = world_records(&self.rig, &self.prev.nodes, a.roots.0);
        let b_records = world_records(&self.rig, &self.curr.nodes, a.roots.1);
        interpolate_records(&a_records, &b_records, frac, &mut self.render);
        &self.render
    }

    fn foot_between(&mut self, s: &RiderState, frac: f32) -> bool {
        let Some(f) = self.foot.as_deref_mut() else { return false };
        let Some(poser) = f.poser.as_mut() else { return false };
        if !s.walking() || self.prev.nodes.len() != self.curr.nodes.len() {
            return false;
        }
        f.mixed.nodes.clone_from(&self.prev.nodes);
        f.mixed.floats.clone_from(&self.prev.floats);
        f.mixed.blend(&self.curr, frac);
        f.drawn.nodes.clone_from(&f.mixed.nodes);
        f.drawn.floats.clone_from(&f.mixed.floats);
        if !poser.apply_between(s, &self.rig, &mut f.drawn, frac) {
            return false;
        }
        self.rig_ops.rigamate_again(&mut f.drawn);
        for ((to, from), node) in f.drawn.nodes.iter_mut().zip(&f.mixed.nodes).zip(&self.rig.nodes) {
            if node.name.ends_with("_Jiggle") {
                *to = *from;
            }
        }
        true
    }

    pub fn posed(&self) -> (&RigPose, &SceneGraph, Option<[ssx_assets::anim_rigops::Effector; 2]>) {
        (&self.curr, &self.rig, self.rig_ops.effectors())
    }

    pub fn drawn_joint(&self, name: &str) -> Option<JointRecord> {
        self.rig.find(name).and_then(|i| self.render.get(i).copied())
    }

    pub fn drawn_axis(&self, name: &str, axis: Vec3) -> Option<Vec3> {
        let i = self.rig.find(name)?;
        Some(self.render.get(i)?.q * (self.bind_records.get(i)?.q.inverse() * axis))
    }

    pub fn graph(&self) -> &RiderGraph {
        &self.graph
    }

    pub fn player_speed(&self) -> f32 {
        self.player_speed
    }

    pub fn trajectory_joint(&self) -> Option<usize> {
        self.graph.trajectory_joint()
    }

    pub fn label(&self) -> String {
        let a = self.graph.animator();
        let clips: Vec<String> = a.playing().iter().take(4).map(|(n, w)| format!("{n} {w:.2}")).collect();
        let (angle, board_move) = self.graph.carving_outputs();
        format!(
            "anim: {} | {} | angle to ground {:+.2}, board move {:+.2} (fwd {:+.0})",
            a.path().join(" > "),
            clips.join(", "),
            angle,
            board_move,
            if self.graph.forward() { 1.0 } else { -1.0 }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(q: Quat, p: Vec3) -> JointRecord {
        JointRecord { s: Vec3::ONE, q, p }
    }

    #[test]
    fn records_interpolate_like_the_pose_block() {
        let qa = Quat::from_rotation_y(0.2);
        let qb = -Quat::from_rotation_y(0.6);
        let a = [rec(qa, Vec3::new(0.0, 1.0, 0.0))];
        let b = [rec(qb, Vec3::new(2.0, 1.0, 0.0))];
        let mut out = Vec::new();
        interpolate_records(&a, &b, 0.5, &mut out);
        assert!(out[0].q.dot(Quat::from_rotation_y(0.4)) > 1.0 - 1e-6);
        assert!((out[0].p - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-6);
        let b2 = [b[0], b[0]];
        interpolate_records(&a, &b2, 0.49, &mut out);
        assert_eq!(out, a);
        interpolate_records(&a, &b2, 0.5, &mut out);
        assert_eq!(out, b2);
    }

    #[test]
    fn world_records_compose_from_the_root() {
        use ssx_formats::crsf::{NodeKind, SceneNode};
        let node = |parent| SceneNode {
            parent,
            child_count: 0,
            name: String::new(),
            unk_a: 0,
            flags: 0,
            attributes: None,
            unk_group_flag: 0,
            kind: NodeKind::Group,
        };
        let rig = SceneGraph { nodes: vec![node(None), node(Some(0))] };
        let (h, root) = (std::f32::consts::FRAC_1_SQRT_2, Vec3::new(0.0, 0.0, 5.0));
        let nodes = [
            Srt { scale: [2.0; 3], rotation: [0.0, 0.0, h, h], translation: [1.0, 0.0, 0.0] },
            Srt { scale: [1.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], translation: [1.0, 0.0, 0.0] },
        ];
        let w = world_records(&rig, &nodes, root);
        assert!((w[1].p - (root + Vec3::new(1.0, 2.0, 0.0))).length() < 1e-6, "{w:?}");
        assert_eq!(w[1].s, Vec3::splat(2.0));
        let s = 1.01f32;
        let long = [Srt { rotation: [0.0, 0.0, h * s, h * s], ..nodes[0] }, nodes[1]];
        let w = world_records(&rig, &long, Vec3::ZERO);
        let want = (1.0 - s * s) * Vec3::new(2.0, 0.0, 0.0) + s * s * Vec3::new(0.0, 2.0, 0.0) + Vec3::X;
        assert!((w[1].p - want).length() < 1e-5, "{:?} {want:?}", w[1].p);
        assert!((w[0].q.length() - s).abs() < 1e-6 && (w[1].q.length() - 1.0).abs() < 1e-6);
        let rig = SceneGraph { nodes: vec![node(None), node(Some(0)), node(Some(1))] };
        let three = [
            nodes[0],
            Srt { rotation: [0.0, 0.0, h * 0.98, h * 0.98], ..nodes[1] },
            Srt { translation: [0.0, 1.0, 0.0], ..nodes[1] },
        ];
        let w = world_records(&rig, &three, Vec3::ZERO);
        assert!((w[2].p - (w[1].p + Vec3::new(0.0, -2.0, 0.0))).length() < 1e-5, "{w:?}");
    }
}
