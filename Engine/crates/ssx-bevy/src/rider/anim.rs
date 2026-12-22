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
    /// The menus' showcase: the rider's own standing loop (from its race intro), its bind pose and how far into it
    /// the view is (seconds); None: the level start's idle.
    stand: Option<(ssx_assets::rig_anim::RigClip, RigPose, f32)>,
    /// (and how high the level start's idle has the feet: the loop's are brought to it, the card framed for it)
    stand_feet: Option<f32>,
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
        use ssx_assets::rig_anim::{RIG_BUNDLE, has_bundle};
        let mut problems = Vec::new();
        let RigSetup { rig, bind, rigamate, problems: found } = rig_setup(big_root, character, name)?;
        problems.extend(found);
        let floats = cached_floats(big_root)?;
        let own = format!("{name}.cba");
        let bundles: Vec<&str> =
            if has_bundle(big_root, &own) { vec![RIG_BUNDLE, own.as_str()] } else { vec![RIG_BUNDLE] };
        let db = cached_db(big_root, &bundles)?;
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
            stand: None,
            stand_feet: None,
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

    /// The menus' showcase: the rider stands in this loop (its own, from its race intro) in place of the level
    /// start's idle.
    pub fn set_stand(&mut self, clip: ssx_assets::rig_anim::RigClip) {
        self.stand = Some((clip, self.graph.pose().clone(), 0.0));
    }

    fn feet_y(&self, r: &[JointRecord]) -> Option<f32> {
        ["LeftFoot", "RightFoot"]
            .iter()
            .filter_map(|n| self.rig.find(n).and_then(|i| r.get(i)).map(|j| j.p.y))
            .reduce(f32::min)
    }

    pub fn has_stand(&self) -> bool {
        self.stand.is_some()
    }

    /// How far into its standing loop the rider is (seconds; counted on past its end, round again).
    pub fn stand_time(&self) -> Option<f32> {
        self.stand.as_ref().map(|s| s.2)
    }

    pub fn set_stand_time(&mut self, t: f32) {
        if let Some(s) = &mut self.stand {
            s.2 = t;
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

    /// A port addition (the menus' 3-D rider showcase): the level start's idle stepped by `dt`, as joint records
    /// with the rider's feet at the origin; None without the level start's animation.
    pub fn idle_records(&mut self, dt: f32) -> Option<Vec<JointRecord>> {
        if self.stand.is_some() && self.stand_feet.is_none() {
            let idle = self.graph.idle_pose(0.0).map(|mut p| {
                self.rig_ops.apply_pose(&self.rig, &mut p);
                world_records(&self.rig, &p.nodes, Vec3::ZERO)
            });
            self.stand_feet = Some(idle.as_deref().and_then(|r| self.feet_y(r)).unwrap_or(-0.85));
        }
        let mut pose = match &mut self.stand {
            Some((clip, bind, t)) => {
                // (dt in ticks, 60 a second)
                *t += dt / 60.0;
                let mut pose = bind.clone();
                clip.sample_pose_into(clip.frame_at(*t, true), &mut pose);
                pose
            }
            None => self.graph.idle_pose(dt)?,
        };
        if pose.nodes.len() != self.rig.nodes.len() {
            return None;
        }
        // (the passes a ride's pose gets too: each character's own proportions, its legs)
        self.rig_ops.apply_pose(&self.rig, &mut pose);
        let mut records = world_records(&self.rig, &pose.nodes, Vec3::ZERO);
        if self.stand.is_some() {
            // (an intro's loop stands where its scene put the rider: its feet brought to where the level start's
            // idle has them, which the card is framed for)
            if let (Some(now), Some(bind)) = (self.feet_y(&records), self.stand_feet) {
                for r in &mut records {
                    r.p.y += bind - now;
                }
            }
        }
        Some(records)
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

/// A rider's rig with its helper joints, and the pass that moves them.
#[derive(Clone)]
struct RigSetup {
    rig: SceneGraph,
    bind: Vec<Srt>,
    rigamate: Option<RigamateRig>,
    problems: Vec<String>,
}

/// A rider's rig set up (kept, for the menus' riders that share theirs: the same in every gear).
fn rig_setup(
    big_root: &std::path::Path,
    character: &ssx_assets::character::Character,
    name: &str,
) -> anyhow::Result<RigSetup> {
    use anyhow::Context;
    type Kept = Vec<((std::path::PathBuf, String, SceneGraph, Vec<Srt>), RigSetup)>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(Vec::new());
    let from = character.bind_pose();
    let sharing = ssx_assets::rig_anim::is_sharing();
    if sharing
        && let Ok(kept) = KEPT.lock()
        && let Some((_, s)) =
            kept.iter().find(|((b, n, r, p), _)| b == big_root && n == name && *p == from && *r == character.rig)
    {
        return Ok(s.clone());
    }
    let (rig, bind, _) = ssx_assets::anim_rigops::extend_character_rig(big_root, &character.rig, &from)?;
    rig.find("AITrajectory").context("the rig has no AITrajectory node")?;
    let (rigamate, problems) = match RigamateRig::load(big_root, &rig, &bind, name) {
        Ok((r, p)) => (Some(r), p),
        Err(e) => (None, vec![format!("rigamate not loaded: {e:#}")]),
    };
    let setup = RigSetup { rig, bind, rigamate, problems };
    if sharing && let Ok(mut kept) = KEPT.lock() {
        // (a few riders')
        if kept.len() >= 6 {
            kept.remove(0);
        }
        kept.push(((big_root.to_path_buf(), name.to_string(), character.rig.clone(), from), setup.clone()));
    }
    Ok(setup)
}

/// A port addition: the animation bundles as read (by the game's data folder and the bundles' names), kept, so the
/// menus' riders (loaded again for each suit or board hovered) don't read and parse them again each time.
fn cached_db(
    big_root: &std::path::Path,
    bundles: &[&str],
) -> anyhow::Result<std::sync::Arc<ssx_assets::anim_db::AssetDb>> {
    type Kept = Vec<((std::path::PathBuf, Vec<String>), std::sync::Arc<ssx_assets::anim_db::AssetDb>)>;
    static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(Vec::new());
    // (kept only for the menus' riders that share theirs (`rig_anim::sharing`): a run's read as upstream)
    if !ssx_assets::rig_anim::is_sharing() {
        return Ok(std::sync::Arc::new(ssx_assets::anim_db::AssetDb::load(big_root, bundles)?));
    }
    let key = (big_root.to_path_buf(), bundles.iter().map(|b| (*b).to_string()).collect::<Vec<_>>());
    if let Some(db) = KEPT.lock().ok().and_then(|k| k.iter().find(|e| e.0 == key).map(|e| e.1.clone())) {
        return Ok(db);
    }
    let db = std::sync::Arc::new(ssx_assets::anim_db::AssetDb::load(big_root, bundles)?);
    if let Ok(mut k) = KEPT.lock() {
        // (a few: the shared bundle with each rider's own)
        if k.len() >= 6 {
            k.remove(0);
        }
        k.push((key, db.clone()));
    }
    Ok(db)
}

/// The rig's float channels' names as read, kept (as the bundles).
fn cached_floats(big_root: &std::path::Path) -> anyhow::Result<Vec<String>> {
    static KEPT: std::sync::Mutex<Vec<(std::path::PathBuf, Vec<String>)>> = std::sync::Mutex::new(Vec::new());
    if !ssx_assets::rig_anim::is_sharing() {
        return ssx_assets::rig_anim::float_dofs(big_root);
    }
    if let Some(f) = KEPT.lock().ok().and_then(|k| k.iter().find(|e| e.0 == big_root).map(|e| e.1.clone())) {
        return Ok(f);
    }
    let f = ssx_assets::rig_anim::float_dofs(big_root)?;
    if let Ok(mut k) = KEPT.lock() {
        k.push((big_root.to_path_buf(), f.clone()));
    }
    Ok(f)
}
