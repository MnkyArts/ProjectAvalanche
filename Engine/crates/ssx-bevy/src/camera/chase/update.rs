use bevy::prelude::*;

use super::collision::{physics_queries, post_update_near};
use super::meta::REVERSE_ANCHOR_Y;
use super::{
    CAMERA_TYPE_15P, CAMERA_TYPE_FAR, CAMERA_TYPE_NORMAL, CAMERA_TYPE_REVERSE, CAMERA_TYPE_TUTORIAL, CamNode,
    CamSnapshot, CameraNoise, Chase, DEFAULT_TAKE_TICKS, MetaFilters, NodeGraph, NoiseSignals, Snapshot, StartState,
    StepContext, TakeBlend, TakeOld, TakePose, Wipeout, camera_node, take_blend_curve,
};
use crate::camera::graph::{Channels, Inputs};

struct Layers<'a> {
    clip: Option<&'a CameraNoise>,
    signals: NoiseSignals,
    shake: f32,
}

fn fade_weight(elapsed: &mut Option<f32>, ticks: f32, curve: i64, dt: f32) -> Option<f32> {
    let e = elapsed.as_mut()?;
    if ticks - *e <= dt {
        *elapsed = None;
        return None;
    }
    *e = (*e + dt.max(0.0)).min(ticks);
    let w = ssx_assets::anim_eval::curve_weight(*e / ticks, curve);
    if w <= 0.01 {
        *elapsed = None;
        return None;
    }
    Some(w)
}

impl Chase {
    pub(super) fn update(&mut self, ctx: StepContext, i: &Inputs, dt: f32, clip: Option<&CameraNoise>) -> Snapshot {
        let exec = ctx.exec;
        if let Some((cur, nb, alpha)) = ctx.playback {
            self.rewinding = true;
            self.target = Some(i.target_pos);
            let block = |k: usize| self.snapshots.get(k).copied().flatten();
            if let Some(a) = block(cur) {
                let b = block(nb).unwrap_or(a);
                (self.rig, self.eye) = a.blend_pose(&b, alpha);
                self.near = a.near;
            }
            return self.view();
        }
        let from_game = (self.rig.position, self.rig.rotation);
        self.camera_update_scene_op(i, dt);
        if self.rewinding && exec.is_some_and(|e| e.rewind.terminating) {
            self.terminate_playback(exec.and_then(|e| e.recorded), i.qol.keep_camera);
        }
        let (up, ideal) = (self.shared.up, self.meta.ideal_distance);
        let safe = self
            .camera_pos
            .zip(self.target)
            .map(|(cam, target)| physics_queries(ctx.collision, &mut self.queries, (cam, target, up), ideal, dt));
        self.target = Some(i.target_pos);
        let shake_weight = self.shared.avalanche_shake;
        let sh = &self.shared;
        let layers = NoiseSignals {
            carving: (sh.carving_trigger, sh.carving_weight),
            wipeout: (sh.wipeout_trigger, sh.wipeout_weight),
        };
        let ty = self.meta.gs_camera_type;
        let leave = match self.graph.node {
            CamNode::Start => self.start.complete || !self.start.was_in_nis,
            CamNode::Normal => ty != CAMERA_TYPE_NORMAL,
            CamNode::Reverse => ty != CAMERA_TYPE_REVERSE,
            CamNode::P15 => ty != CAMERA_TYPE_15P,
            CamNode::Far => ty != CAMERA_TYPE_FAR,
            CamNode::Tutorial => ty != CAMERA_TYPE_TUTORIAL,
        };
        if !self.exited && leave && camera_node(ty).is_some_and(|n| n != self.graph.node) {
            self.take_node(ty);
        }
        let layers = Layers { clip, signals: layers, shake: shake_weight };
        let sub = self.sf_camera(i, from_game, &layers, dt);
        self.eye = sub.eye;
        let sub = sub.channels;
        self.node_tags.update(dt);
        let fin = self.meta(i, &sub, safe, dt);
        if !self.exited {
            self.start.in_procedural = true;
        }
        self.node_tags.monitor(&mut self.graph.flow, &mut self.shared, &i.presets);
        if !self.exited {
            self.near = post_update_near(ctx.collision, fin.position, fin.rotation, fin.fov_deg, i.presets.near_plane);
        }
        if self.logs.update {
            let v = Snapshot { position: fin.position, rotation: fin.rotation, fov_deg: fin.fov_deg, near: self.near };
            let eye = v.position + v.rotation * self.eye.1;
            info!(
                "chase camera: step {} {:?}/{:?}, type {} (intro ticks {}), speeds meta {:.3} flow {:.3}, meta blending \
                 {}, eye {:.2} ({:.2} m from the target), view {:.2}, FOV {:.1}, near {:.3}",
                ctx.steps,
                self.graph.node,
                self.graph.flow.current.node,
                self.meta.camera_type,
                self.meta.ticks_in_intro_cam,
                self.meta.meta_speed,
                self.meta.filtered_speed,
                self.shared.enable_meta_blending,
                eye,
                eye.distance(i.target_pos),
                v.rotation * Vec3::X,
                fin.fov_deg,
                v.near
            );
            let (t, u, vel, p, q) = (i.target_pos, i.target_up, i.velocity, fin.position, fin.rotation);
            let (qs, h) = (&self.queries, self.shared.hinge);
            info!(
                "chase camera row\t{}\t{dt}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\
                 \t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                ctx.steps,
                t.x,
                t.y,
                t.z,
                u.x,
                u.y,
                u.z,
                vel.x,
                vel.y,
                vel.z,
                i.speed,
                u8::from(i.airborne),
                p.x,
                p.y,
                p.z,
                q.x,
                q.y,
                q.z,
                q.w,
                fin.fov_deg,
                self.near,
                u8::from(qs.collided),
                u8::from(qs.collided_all),
                self.ticks_since_collision,
                self.graph.flow.current.node,
                u8::from(i.grinding),
                u8::from(i.wipeout),
                i.ground_normal.x,
                i.ground_normal.y,
                i.ground_normal.z,
                self.eye.0.x,
                self.eye.0.y,
                self.eye.0.z,
                self.eye.0.w,
                self.eye.1.x,
                self.eye.1.y,
                self.eye.1.z,
                self.meta.camera_type,
                h.x,
                h.y,
                h.z
            );
        }
        self.rig = fin;
        self.previous = Some(fin.position);
        if !self.exited
            && let Some(e) = exec
            && let Some(k) = e.recorded
        {
            self.record(k, e.snapshots);
        }
        self.view()
    }

    pub(super) fn camera_update_scene_op(&mut self, i: &Inputs, dt: f32) {
        self.nis_and_start_state();
        if !self.shared.in_air {
            self.shared.goofy = i.tutorial.goofy;
        }
        self.meta.gs_camera_type = self.meta.camera_type;
        if self.exited {
            self.start.in_procedural = false;
        }
        self.shared.update_skews(i.lean, dt);
    }

    fn terminate_playback(&mut self, recorded: Option<usize>, keep_pick: bool) {
        if let Some(sn) = recorded.and_then(|k| self.snapshots.get(k).copied().flatten()) {
            self.restore(&sn, keep_pick);
        }
        self.metac = MetaFilters::default();
        self.rebuild(self.meta.gs_camera_type.max(0));
        self.rewinding = false;
    }

    fn take_node(&mut self, ty: i32) {
        let Some(node) = camera_node(ty) else { return };
        let mut left = std::mem::replace(&mut self.graph, NodeGraph::entered(node, self.shared.carving_weight));
        left.flow.exit(&mut self.shared);
        self.node_tags.take(node.tags(), &mut left.flow);
        let (ticks, curve) = if left.node == CamNode::Start { (0.0, 0) } else { (DEFAULT_TAKE_TICKS, 0) };
        let old = TakeOld::Left { graph: Box::new(left), blend: self.take.take().map(Box::new), ticks, curve };
        let (ticks, curve) = take_blend_curve(node);
        self.take = Some(TakeBlend { elapsed: 0.0, ticks, curve, old });
    }

    fn rebuild(&mut self, ty: i32) {
        let mut old =
            std::mem::replace(&mut self.graph, NodeGraph::entered(CamNode::Start, self.shared.carving_weight));
        self.node_tags.take(&[], &mut old.flow);
        self.take = None;
        self.take_node(ty);
    }

    fn sf_camera(&mut self, i: &Inputs, from_game: (Vec3, Quat), layers: &Layers, dt: f32) -> TakePose {
        let found = TakePose { channels: self.rig, eye: self.eye };
        let mut g = std::mem::take(&mut self.graph);
        let new = self.node_sub(&mut g, i, &found, from_game, layers, dt);
        self.graph = g;
        self.take_blend(new, from_game, i, layers, dt)
    }

    fn node_sub(
        &mut self,
        g: &mut NodeGraph,
        i: &Inputs,
        rig: &TakePose,
        from_game: (Vec3, Quat),
        layers: &Layers,
        dt: f32,
    ) -> TakePose {
        let mut eye = rig.eye;
        let (clip, sig, shake) = (layers.clip, layers.signals, layers.shake);
        let channels = match g.node {
            CamNode::Start => self.start_camera(i, from_game),
            CamNode::Normal => {
                let out = g.flow.update(&mut self.shared, i, &rig.channels, dt);
                let m3 = self.meta3p(&mut g.meta3p, i, &out, dt, i.presets.distance, 0.3);
                self.noise(g, &mut eye, clip, sig, Wipeout::OnWeight, dt);
                m3
            }
            CamNode::Far => {
                let out = g.flow.update(&mut self.shared, i, &rig.channels, dt);
                let m3 = self.meta3p(&mut g.meta3p, i, &out, dt, i.presets.distance_far, 0.3);
                self.noise(g, &mut eye, clip, sig, Wipeout::Always, dt);
                m3
            }
            CamNode::Reverse => {
                let out = g.flow.update(&mut self.shared, i, &rig.channels, dt);
                self.queries.collided_all = false;
                let m3 = self.meta3p(&mut g.meta3p, i, &out, dt, i.presets.reverse_distance, REVERSE_ANCHOR_Y);
                self.shake(g, &mut eye, clip, shake, dt);
                m3
            }
            CamNode::P15 => {
                let out = g.flow.update(&mut self.shared, i, &rig.channels, dt);
                let m15 = self.meta15p(&mut g.meta15, i, &out, dt);
                self.noise(g, &mut eye, clip, sig, Wipeout::None, dt);
                m15
            }
            CamNode::Tutorial => {
                let out = g.flow.update(&mut self.shared, i, &rig.channels, dt);
                let m3 = self.meta3p_tutorial(&mut g.meta_tutorial, i, &out, dt);
                self.noise(g, &mut eye, clip, sig, Wipeout::None, dt);
                self.shake(g, &mut eye, clip, shake, dt);
                m3
            }
        };
        TakePose { channels, eye }
    }

    fn take_blend(&mut self, new: TakePose, from_game: (Vec3, Quat), i: &Inputs, layers: &Layers, dt: f32) -> TakePose {
        let Some(mut t) = self.take.take() else { return new };
        let mut elapsed = Some(t.elapsed);
        let Some(w) = fade_weight(&mut elapsed, t.ticks, t.curve, dt) else { return new };
        t.elapsed = elapsed.unwrap_or(t.ticks);
        let old = self.frozen(&mut t.old, &new, from_game, i, layers);
        self.take = Some(t);
        new.blend(&old, w)
    }

    fn frozen(
        &mut self,
        old: &mut TakeOld,
        in_place: &TakePose,
        from_game: (Vec3, Quat),
        i: &Inputs,
        layers: &Layers,
    ) -> TakePose {
        let pose = match old {
            TakeOld::Frozen(p) => return *p,
            TakeOld::Left { graph, blend, ticks, curve } => {
                let left = self.left_update(graph, blend.take(), in_place, from_game, i, layers);
                if graph.node == CamNode::Start {
                    let fov_deg = in_place.channels.fov_deg;
                    TakePose { channels: Channels { fov_deg, ..left.channels }, eye: in_place.eye }
                } else {
                    in_place.blend(&left, TakeBlend::weight_after(0.0, *ticks, *curve))
                }
            }
        };
        *old = TakeOld::Frozen(pose);
        pose
    }

    fn left_update(
        &mut self,
        g: &mut NodeGraph,
        blend: Option<Box<TakeBlend>>,
        in_place: &TakePose,
        from_game: (Vec3, Quat),
        i: &Inputs,
        layers: &Layers,
    ) -> TakePose {
        let own = self.node_sub(g, i, in_place, from_game, layers, 0.0);
        let Some(mut b) = blend else { return own };
        let w = TakeBlend::weight_after(b.elapsed, b.ticks, b.curve);
        if w <= 0.01 {
            return own;
        }
        let old = self.frozen(&mut b.old, &own, from_game, i, layers);
        own.blend(&old, w)
    }

    fn nis_and_start_state(&mut self) {
        let st = &mut self.start;
        if !st.in_procedural {
            (st.iterations, st.state, st.complete) = StartState::defaults();
            self.camera_pos = Some(self.rig.position);
            self.shared.camera_pos = self.rig.position;
            self.shared.camera_orientation = self.rig.rotation;
        }
        st.was_in_nis = st.in_nis;
        st.in_nis = st.nis_active;
        st.nis_active = false;
    }

    fn start_camera(&mut self, i: &Inputs, from_game: (Vec3, Quat)) -> Channels {
        let (st, s, m) = (&mut self.start, &mut self.shared, &mut self.meta);
        let was = st.was_in_nis;
        if was {
            s.fov = self.rig.fov_deg;
        }
        m.type_speed_set = if was { 0.02 } else { 1.0 };
        let old = st.iterations;
        let second = old > -1.0 && old < 1.0;
        st.iterations = if st.state { old + 1.0 } else { -1.0 };
        st.complete = st.iterations > 1.0;
        let off = !was && second;
        let first = st.state && st.iterations < 1.0 && was;
        s.enable_meta_blending = !off;
        let p = &i.presets;
        m.ideal_distance = match m.camera_type {
            CAMERA_TYPE_REVERSE => p.reverse_distance,
            CAMERA_TYPE_FAR => p.distance_far,
            CAMERA_TYPE_15P => p.p15_distance,
            _ => m.ideal_distance,
        };
        s.force_hinge_reset |= first;
        m.trigger_blend_reset = first || off;
        if first {
            (m.meta_position_offset, m.meta_position_desired) = (Vec3::ZERO, Vec3::ZERO);
            (m.meta_target_offset, m.meta_target_desired) = (Vec3::ZERO, Vec3::ZERO);
            (m.position_offset, m.position_desired) = (Vec3::ZERO, Vec3::ZERO);
            (m.target_offset, m.target_desired) = (Vec3::ZERO, Vec3::ZERO);
        }
        let held = (s.camera_pos, s.camera_orientation);
        let (position, rotation) = if m.trigger_blend_reset { (from_game.0, from_game.1) } else { held };
        self.camera_pos = Some(position);
        (s.camera_pos, s.camera_orientation) = (position, rotation);
        Channels {
            position,
            rotation,
            interest: i.target_pos + Vec3::new(0.0, s.player_offset_y, 0.0),
            fov_deg: self.rig.fov_deg,
        }
    }

    pub(super) fn view(&self) -> Snapshot {
        let (q, t) = self.eye;
        Snapshot {
            position: self.rig.position + self.rig.rotation * t,
            rotation: (self.rig.rotation * q).normalize(),
            fov_deg: self.rig.fov_deg,
            near: self.near,
        }
    }

    fn record(&mut self, k: usize, ring: usize) {
        if self.snapshots.len() < ring {
            self.snapshots.resize(ring, None);
        }
        let Some(slot) = self.snapshots.get_mut(k) else { return };
        *slot = Some(CamSnapshot {
            shared: self.shared,
            meta: self.meta,
            queries: self.queries,
            ticks_since_collision: self.ticks_since_collision,
            previous: self.previous,
            camera_pos: self.camera_pos,
            target: self.target,
            pose: self.rig,
            eye: self.eye,
            start: self.start,
            near: self.near,
            picks: self.picks.0,
        });
    }

    fn restore(&mut self, sn: &CamSnapshot, keep_pick: bool) {
        let live = (self.meta.camera_type, self.meta.cycle_index, self.meta.snap);
        (self.shared, self.meta, self.queries) = (sn.shared, sn.meta, sn.queries);
        (self.meta.camera_type, self.meta.cycle_index, self.meta.snap) = live;
        // PORT(choice): with the Camera Settings' switch `keep_camera` on (the user's decision of 2026-12-18) a Back
        // press after the hand-back snapshot (the port's press count differs from the snapshot's) also sets
        // INT_CameraFallbackType, INT_CameraTypeLast and GSENUM_CameraType to the newest press's type, so a rewind past
        // the press keeps the picked type; everything else, a script's type write after the snapshot included, comes
        // back as the console's. The console's restore excludes only the type, the cycle index and the snap
        // (list_rewind_gamestate_exclusion 0x82C7A1E8), and the snapshot's fallback brings the old type back.
        if keep_pick && self.picks.0 != sn.picks {
            let t = self.picks.1;
            (self.meta.fallback_type, self.meta.camera_type_last, self.meta.gs_camera_type) = (t, t, t);
        }
        (self.ticks_since_collision, self.previous, self.camera_pos, self.target) =
            (sn.ticks_since_collision, sn.previous, sn.camera_pos, sn.target);
        self.rig = sn.pose;
        self.near = sn.near;
        self.eye = sn.eye;
        self.start = sn.start;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MetaState, TutorialMetaFilters};
    use super::*;
    use crate::camera::graph::{CameraPresets, Shared};
    use ssx_physics::rewind::REWIND_SNAPSHOTS;

    #[test]
    fn the_snapshot_ring_is_the_buffers_length() {
        let pose = Channels { position: Vec3::ZERO, rotation: Quat::IDENTITY, interest: Vec3::ZERO, fov_deg: 90.0 };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        for ring in [REWIND_SNAPSHOTS, 18_000] {
            let mut c = Chase::base(
                0,
                Shared::new(Vec3::ZERO, &CameraPresets::DISC),
                MetaState::default(),
                CamNode::Normal,
                pose,
                eye,
            );
            assert!(c.snapshots.is_empty());
            c.record(5, ring);
            let (len, at) = (c.snapshots.len(), c.snapshots.as_ptr());
            assert_eq!(len, ring);
            for k in [0, ring - 1, 7] {
                c.record(k, ring);
            }
            assert_eq!((c.snapshots.len(), c.snapshots.as_ptr()), (len, at), "sized once");
            let written: Vec<usize> = (0..ring).filter(|&k| c.snapshots[k].is_some()).collect();
            assert_eq!(written, [0, 5, 7, ring - 1]);
        }
    }

    fn airborne_at(target_pos: Vec3) -> Inputs {
        Inputs {
            target_pos,
            target_up: Vec3::Y,
            velocity: Vec3::ZERO,
            speed: 0.0,
            ground_normal: Vec3::Y,
            lean: 0.0,
            airborne: true,
            wipeout: false,
            boosting: false,
            grinding: false,
            dead: false,
            track_finished: false,
            aggregate_mass: 0.0,
            bailed_by_avalanche: false,
            alive: true,
            heli_position: Vec3::ZERO,
            heli_interact: false,
            heli_time: 0.0,
            back_press: false,
            tutorial: crate::camera::graph::TutorialInputs::defaults(Quat::IDENTITY, &CameraPresets::DISC),
            presets: CameraPresets::DISC,
            qol: Default::default(),
        }
    }

    #[test]
    fn the_camera_on_a_racer_at_hostile_places_does_not_panic() {
        let pose = Channels {
            position: Vec3::new(-8.0, 5.0, 0.0),
            rotation: Quat::IDENTITY,
            interest: Vec3::ZERO,
            fov_deg: 90.0,
        };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        let layers =
            Layers { clip: None, signals: NoiseSignals { carving: (0.0, 0.0), wipeout: (0.0, 0.0) }, shake: 0.0 };
        let places = [
            Vec3::NAN,
            Vec3::INFINITY,
            Vec3::NEG_INFINITY,
            Vec3::splat(1.1e36),
            Vec3::splat(-1.1e36),
            Vec3::new(f32::NAN, f32::NAN, f32::NEG_INFINITY),
        ];
        for (camera_type, node) in [(CAMERA_TYPE_NORMAL, CamNode::Normal), (CAMERA_TYPE_15P, CamNode::P15)] {
            for place in places {
                let shared = Shared::new(Vec3::ZERO, &CameraPresets::DISC);
                let mut c = Chase::base(0, shared, MetaState::typed(camera_type), node, pose, eye);
                for _ in 0..20 {
                    c.sf_camera(&airborne_at(Vec3::ZERO), (pose.position, pose.rotation), &layers, 2.0);
                }
                for k in 0..120 {
                    let i = Inputs { airborne: k % 2 == 0, velocity: place, speed: f32::NAN, ..airborne_at(place) };
                    c.sf_camera(&i, (pose.position, pose.rotation), &layers, 2.0);
                }
                c.rebuild(camera_type);
                for _ in 0..20 {
                    c.sf_camera(&airborne_at(Vec3::ZERO), (pose.position, pose.rotation), &layers, 2.0);
                }
                let back = c.sf_camera(&airborne_at(Vec3::ZERO), (pose.position, pose.rotation), &layers, 2.0);
                ssx_core::eprintln!(
                    "type {camera_type} after {place}: the pose back on a finite target {:?}",
                    back.channels
                );
            }
        }
    }

    #[test]
    fn the_rewind_restore_keeps_the_excluded_camera_type() {
        let pose = Channels {
            position: Vec3::new(-8.0, 5.0, 0.0),
            rotation: Quat::IDENTITY,
            interest: Vec3::ZERO,
            fov_deg: 90.0,
        };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::ZERO, &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Normal,
            pose,
            eye,
        );
        c.meta.ticks_in_intro_cam = 1000.0;
        c.record(5, REWIND_SNAPSHOTS);
        let mut back = airborne_at(Vec3::ZERO);
        back.back_press = true;
        c.meta(&back, &pose, None, 2.0);
        assert_eq!((c.meta.camera_type, c.meta.cycle_index, c.meta.snap), (CAMERA_TYPE_15P, 0, true));
        assert_eq!(c.meta.fallback_type, CAMERA_TYPE_15P);
        c.shared.hinge_distance = 24.0;
        let sn = c.snapshots[5].expect("recorded");
        c.restore(&sn, false);
        assert_eq!((c.meta.camera_type, c.meta.cycle_index, c.meta.snap), (CAMERA_TYPE_15P, 0, true), "excluded");
        assert_eq!((c.meta.fallback_type, c.meta.camera_type_last), (CAMERA_TYPE_NORMAL, CAMERA_TYPE_NORMAL));
        assert_eq!(c.shared.hinge_distance, 13.0);
        c.meta(&airborne_at(Vec3::ZERO), &pose, None, 2.0);
        assert_eq!((c.meta.camera_type, c.meta.snap), (CAMERA_TYPE_NORMAL, false), "the fallback's type");
    }

    #[test]
    fn the_smooth_close_camera_starts_on_its_input_after_a_rewind() {
        let pose = Channels {
            position: Vec3::new(-8.0, 5.0, 0.0),
            rotation: Quat::IDENTITY,
            interest: Vec3::ZERO,
            fov_deg: 90.0,
        };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        let layers =
            Layers { clip: None, signals: NoiseSignals { carving: (0.0, 0.0), wipeout: (0.0, 0.0) }, shake: 0.0 };
        let run = |smooth: bool| {
            let mut c = Chase::base(
                0,
                Shared::new(Vec3::ZERO, &CameraPresets::DISC),
                MetaState::typed(CAMERA_TYPE_15P),
                CamNode::P15,
                pose,
                eye,
            );
            let qol = ssx_assets::port_options::Qol { smooth_close_camera: smooth, ..Default::default() };
            let at = |p: Vec3| Inputs { qol, ..airborne_at(p) };
            for _ in 0..40 {
                c.sf_camera(&at(Vec3::ZERO), (pose.position, pose.rotation), &layers, 2.0);
            }
            c.rebuild(CAMERA_TYPE_15P);
            let back = Vec3::new(300.0, -20.0, 40.0);
            c.sf_camera(&at(back), (pose.position, pose.rotation), &layers, 2.0).channels
        };
        let (on, off) = (run(true), run(false));
        assert!(on.position.distance(off.position) < 1e-3, "{on:?} {off:?}");
        assert!(on.position.distance(Vec3::new(300.0, -20.0, 40.0)) < 20.0, "at the rider's new place");
    }

    #[test]
    fn the_keep_camera_switch_keeps_the_pick_through_a_rewind() {
        let pose = Channels {
            position: Vec3::new(-8.0, 5.0, 0.0),
            rotation: Quat::IDENTITY,
            interest: Vec3::ZERO,
            fov_deg: 90.0,
        };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        for keep in [false, true] {
            let mut c = Chase::base(
                0,
                Shared::new(Vec3::ZERO, &CameraPresets::DISC),
                MetaState::default(),
                CamNode::Normal,
                pose,
                eye,
            );
            c.meta.ticks_in_intro_cam = 1000.0;
            c.record(5, REWIND_SNAPSHOTS);
            let qol = ssx_assets::port_options::Qol { keep_camera: keep, ..Default::default() };
            let back = Inputs { back_press: true, qol, ..airborne_at(Vec3::ZERO) };
            c.meta(&back, &pose, None, 2.0);
            assert_eq!((c.meta.camera_type, c.picked.take()), (CAMERA_TYPE_15P, Some(CAMERA_TYPE_15P)), "reported");
            c.meta.gs_camera_type = CAMERA_TYPE_15P;
            let sn = c.snapshots[5].expect("recorded");
            c.terminate_playback(Some(5), keep);
            let want = if keep { CAMERA_TYPE_15P } else { CAMERA_TYPE_NORMAL };
            assert_eq!((c.meta.fallback_type, c.meta.camera_type_last), (want, want), "keep {keep}");
            assert_eq!((c.graph.node, sn.meta.fallback_type), (camera_node(want).expect("a node"), CAMERA_TYPE_NORMAL));
            c.meta(&Inputs { qol, ..airborne_at(Vec3::ZERO) }, &pose, None, 2.0);
            assert_eq!((c.meta.camera_type, c.picked), (want, None), "keep {keep}: no press, no report");
            c.record(6, REWIND_SNAPSHOTS);
            (c.meta.camera_type, c.meta.fallback_type, c.meta.camera_type_last, c.meta.gs_camera_type) =
                (CAMERA_TYPE_FAR, CAMERA_TYPE_FAR, CAMERA_TYPE_FAR, CAMERA_TYPE_FAR);
            c.terminate_playback(Some(6), keep);
            assert_eq!((c.meta.fallback_type, c.meta.gs_camera_type), (want, want), "keep {keep}: the snapshot's");
        }
    }

    #[test]
    fn fade_weights_follow_the_node_update() {
        let mut e = Some(0.0);
        let w: Vec<Option<f32>> = (0..4).map(|_| fade_weight(&mut e, 8.0, 0, 2.0)).collect();
        assert!(w[..3].iter().all(Option::is_some) && w[3].is_none() && e.is_none(), "{w:?}");
        assert!((w[0].unwrap_or(0.0) - (std::f32::consts::FRAC_PI_8).cos()).abs() < 1e-5);
    }

    #[test]
    fn start_camera_holds_the_nis_pose_for_two_executions() {
        let rig = Channels {
            position: Vec3::new(1.0, 2.0, 3.0),
            rotation: Quat::from_rotation_y(0.4),
            interest: Vec3::ZERO,
            fov_deg: 57.0,
        };
        let meta = MetaState { position_offset: Vec3::X, ..MetaState::default() };
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::ZERO, &CameraPresets::DISC),
            meta,
            CamNode::Start,
            rig,
            (Quat::IDENTITY, Vec3::ZERO),
        );
        (c.start.in_nis, c.start.nis_active) = (true, true);
        let i = airborne_at(Vec3::new(0.0, -1.0, 0.0));
        c.nis_and_start_state();
        assert!(c.start.was_in_nis && c.camera_pos == Some(rig.position));
        let first = c.start_camera(&i, (rig.position, rig.rotation));
        assert!(c.meta.trigger_blend_reset && c.shared.force_hinge_reset && c.meta.position_offset == Vec3::ZERO);
        assert_eq!(
            (first.position, first.fov_deg, c.shared.fov, c.meta.type_speed_set),
            (rig.position, 57.0, 57.0, 0.02)
        );
        (c.shared.camera_pos, c.shared.camera_orientation, c.start.in_procedural) = (Vec3::ONE, Quat::IDENTITY, true);
        c.nis_and_start_state();
        assert!(c.start.was_in_nis);
        let second = c.start_camera(&i, (rig.position, rig.rotation));
        assert!(!c.meta.trigger_blend_reset && !c.start.complete && c.shared.enable_meta_blending);
        assert_eq!((second.position, second.rotation), (Vec3::ONE, Quat::IDENTITY));
        c.nis_and_start_state();
        assert!(!c.start.was_in_nis, "the third execution leaves the node (¬BLN_CameraWasInNIS)");
    }

    #[test]
    fn the_tutorial_meta_settles_from_the_transition_speed_to_the_default() {
        let rig = Channels {
            position: Vec3::new(-7.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            interest: Vec3::ZERO,
            fov_deg: 105.0,
        };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::ZERO, &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Tutorial,
            rig,
            eye,
        );
        let i = airborne_at(Vec3::ZERO);
        let s = &mut c.shared;
        (s.transition_occurred, s.transition_triggered, s.transition_speed_set) = (true, true, 0.1);
        let mut f = TutorialMetaFilters::default();
        let out = c.meta3p_tutorial(&mut f, &i, &rig, 2.0);
        assert!(out.position.distance(rig.position) < 1e-5 && out.rotation == rig.rotation, "{out:?}");
        assert!(!c.shared.transition_occurred && !c.shared.transition_triggered);
        let turned = Channels { rotation: Quat::from_rotation_y(0.5), ..rig };
        let speeds: Vec<f32> = (0..200)
            .map(|_| {
                c.meta3p_tutorial(&mut f, &i, &turned, 2.0);
                c.meta.transition_speed_current
            })
            .collect();
        assert_eq!(c.shared.transition_speed_set, 0.1);
        assert!(speeds[..31].iter().all(|&k| k == 0.1) && speeds[31] > 0.1, "{:?}", &speeds[..34]);
        assert!(speeds[198] > 0.999, "{}", speeds[198]);
        let out = c.meta3p_tutorial(&mut f, &i, &turned, 2.0);
        assert!(out.rotation.angle_between(turned.rotation) < 1e-4, "{out:?}");
    }

    #[test]
    fn the_playback_draws_the_blended_pose_blocks_and_keeps_the_game_state() {
        let rig = |x: f32, yaw: f32, fov_deg: f32| Channels {
            position: Vec3::new(x, 1.0, 0.0),
            rotation: Quat::from_rotation_y(yaw),
            interest: Vec3::ZERO,
            fov_deg,
        };
        let eye0 = (Quat::IDENTITY, Vec3::new(-3.0, 0.0, 0.0));
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::ZERO, &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Normal,
            rig(0.0, 0.0, 60.0),
            eye0,
        );
        (c.near, c.meta.camera_type) = (0.5, CAMERA_TYPE_NORMAL);
        c.record(4, REWIND_SNAPSHOTS);
        (c.rig, c.eye, c.near) = (rig(4.0, 0.8, 80.0), (-Quat::from_rotation_z(0.2), Vec3::new(-5.0, 0.0, 0.0)), 0.1);
        c.rig.rotation = -c.rig.rotation;
        c.meta.camera_type = CAMERA_TYPE_FAR;
        c.record(3, REWIND_SNAPSHOTS);
        c.meta.camera_type = CAMERA_TYPE_15P;
        let w = ssx_physics::collision::CollisionWorld::default();
        let ctx = StepContext { collision: &w, steps: 1, exec: None, playback: Some((4, 3, 0.25)) };
        let v = c.update(ctx, &airborne_at(Vec3::new(1.0, 0.0, 0.0)), 2.0, None);
        let nlerp = |a: Quat, b: Quat| Quat::from_vec4(Vec4::from(a).lerp(Vec4::from(b), 0.25)).normalize();
        let (q, eye_q) =
            (nlerp(Quat::IDENTITY, Quat::from_rotation_y(0.8)), nlerp(Quat::IDENTITY, Quat::from_rotation_z(0.2)));
        let position = Vec3::new(1.0, 1.0, 0.0) + q * Vec3::new(-3.5, 0.0, 0.0);
        assert!(v.position.distance(position) < 1e-5, "{:?} {position:?}", v.position);
        assert!(v.rotation.angle_between(q * eye_q) < 1e-5);
        assert!((v.fov_deg - 65.0).abs() < 1e-4 && v.near == 0.5, "{v:?}");
        assert_eq!(c.meta.camera_type, CAMERA_TYPE_15P, "no restore of the game state while playing");
        assert!(c.rewinding && c.target == Some(Vec3::new(1.0, 0.0, 0.0)));
        let ctx = StepContext { playback: Some((4, 3, 0.0)), ..ctx };
        let v = c.update(ctx, &airborne_at(Vec3::ZERO), 2.0, None);
        assert!(v.position.distance(Vec3::new(-3.0, 1.0, 0.0)) < 1e-5 && (v.fov_deg - 60.0).abs() < 1e-5);
    }

    #[test]
    fn the_hand_back_takes_the_snapshots_camera_type() {
        use ssx_physics::{death::DeathTimerEvent, event::EventUpdate, rewind, session};
        let pose = pose_at(0.0, 0.0, 90.0).channels;
        let ty = CAMERA_TYPE_15P;
        let meta = MetaState {
            camera_type: ty,
            gs_camera_type: ty,
            camera_type_last: ty,
            fallback_type: ty,
            ticks_in_intro_cam: 1000.0,
            ..MetaState::default()
        };
        let eye = (Quat::IDENTITY, Vec3::ZERO);
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::new(0.0, 10.0, -13.0), &CameraPresets::DISC),
            meta,
            CamNode::P15,
            pose,
            eye,
        );
        c.start.in_procedural = true;
        c.record(5, REWIND_SNAPSHOTS);
        (c.meta.camera_type, c.meta.gs_camera_type, c.meta.fallback_type) =
            (CAMERA_TYPE_FAR, CAMERA_TYPE_FAR, CAMERA_TYPE_FAR);
        c.take_node(CAMERA_TYPE_FAR);
        c.take = None;
        c.rewinding = true;
        let rewind = rewind::RewindStep {
            physics: true,
            next_dilation: 1.0,
            active: false,
            terminating: true,
            speed: 0.0,
            stopped_at_start: false,
            state: rewind::RewindState::default(),
            delta_ticks: 2.0,
        };
        let exec = session::Execution {
            rewind,
            dt: 2.0,
            was_alive: true,
            rider_dead: None,
            rider_land: None,
            timer: DeathTimerEvent::None,
            recorded: Some(5),
            played: None,
            snapshots: REWIND_SNAPSHOTS,
            race_start: false,
            event: EventUpdate::default(),
            survive: session::survive::SurviveStep::default(),
        };
        let w = ssx_physics::collision::CollisionWorld::default();
        let ctx = StepContext { collision: &w, steps: 1, exec: Some(exec), playback: None };
        c.update(ctx, &airborne_at(Vec3::new(0.0, 0.0, 1.0)), 2.0, None);
        assert!(!c.rewinding);
        assert_eq!(c.graph.node, CamNode::P15, "the snapshot's type node");
        assert_eq!((c.meta.camera_type, c.meta.fallback_type), (ty, ty), "the restored fallback");
    }

    #[test]
    fn the_hand_back_draws_the_rebuilt_graph_unblended() {
        use ssx_physics::{death::DeathTimerEvent, event::EventUpdate, rewind, session};
        let pose = pose_at(0.0, 0.0, 90.0).channels;
        let chase = || {
            let ty = CAMERA_TYPE_15P;
            let meta = MetaState {
                camera_type: ty,
                gs_camera_type: ty,
                camera_type_last: ty,
                fallback_type: ty,
                ticks_in_intro_cam: 1000.0,
                ..MetaState::default()
            };
            let eye = (Quat::IDENTITY, Vec3::ZERO);
            let mut c = Chase::base(
                0,
                Shared::new(Vec3::new(0.0, 10.0, -13.0), &CameraPresets::DISC),
                meta,
                CamNode::P15,
                pose,
                eye,
            );
            c.start.in_procedural = true;
            c.record(5, REWIND_SNAPSHOTS);
            c.rewinding = true;
            c
        };
        let exec = |terminating: bool| session::Execution {
            rewind: rewind::RewindStep {
                physics: true,
                next_dilation: 1.0,
                active: false,
                terminating,
                speed: 0.0,
                stopped_at_start: false,
                state: rewind::RewindState::default(),
                delta_ticks: 2.0,
            },
            dt: 2.0,
            was_alive: true,
            rider_dead: None,
            rider_land: None,
            timer: DeathTimerEvent::None,
            recorded: terminating.then_some(5),
            played: None,
            snapshots: REWIND_SNAPSHOTS,
            race_start: false,
            event: EventUpdate::default(),
            survive: session::survive::SurviveStep::default(),
        };
        let w = ssx_physics::collision::CollisionWorld::default();
        let rider = airborne_at(Vec3::new(0.0, 0.0, 1.0));
        let mut handed = chase();
        let ctx = StepContext { collision: &w, steps: 1, exec: Some(exec(true)), playback: None };
        let out = handed.update(ctx, &rider, 2.0, None);
        let mut rebuilt = chase();
        let sn = rebuilt.snapshots[5].expect("recorded");
        rebuilt.restore(&sn, false);
        rebuilt.metac = MetaFilters::default();
        rebuilt.rebuild(CAMERA_TYPE_15P);
        rebuilt.rewinding = false;
        let ctx = StepContext { collision: &w, steps: 1, exec: Some(exec(false)), playback: None };
        let fresh = rebuilt.update(ctx, &rider, 2.0, None);
        assert_eq!((out.position, out.rotation, out.fov_deg), (fresh.position, fresh.rotation, fresh.fov_deg));
        assert!(
            out.position.distance(pose.position) > 0.1 || (out.fov_deg - pose.fov_deg).abs() > 0.5,
            "the rebuilt graph moved off the snapshot's pose: {out:?}"
        );
    }

    fn no_layers() -> Layers<'static> {
        Layers { clip: None, signals: NoiseSignals { carving: (0.0, 0.0), wipeout: (0.0, 0.0) }, shake: 0.0 }
    }

    fn pose_at(x: f32, yaw: f32, fov_deg: f32) -> TakePose {
        let channels = Channels {
            position: Vec3::new(x, 2.0, 0.0),
            rotation: Quat::from_rotation_y(yaw),
            interest: Vec3::ZERO,
            fov_deg,
        };
        TakePose { channels, eye: (Quat::IDENTITY, Vec3::new(0.0, 0.0, x)) }
    }

    fn frozen_pose(c: &Chase) -> Option<TakePose> {
        match c.take.as_ref().map(|t| &t.old) {
            Some(TakeOld::Frozen(p)) => Some(*p),
            _ => None,
        }
    }

    fn same_rotation(a: Quat, b: Quat) -> bool {
        let (a, b) = (Vec4::from(a), Vec4::from(b));
        a.distance(b) < 1e-5 || a.distance(-b) < 1e-5
    }

    fn close(a: &TakePose, b: &TakePose) -> bool {
        a.channels.position.distance(b.channels.position) < 1e-5
            && same_rotation(a.channels.rotation, b.channels.rotation)
            && a.channels.interest.distance(b.channels.interest) < 1e-5
            && (a.channels.fov_deg - b.channels.fov_deg).abs() < 1e-4
            && a.eye.1.distance(b.eye.1) < 1e-5
            && same_rotation(a.eye.0, b.eye.0)
    }

    #[test]
    fn the_take_blend_fades_the_frozen_pose_out_over_its_curve() {
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::ZERO, &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Normal,
            pose_at(0.0, 0.0, 90.0).channels,
            (Quat::IDENTITY, Vec3::ZERO),
        );
        let (new, old) = (pose_at(1.0, 0.2, 60.0), pose_at(-3.0, -0.4, 90.0));
        let i = airborne_at(Vec3::ZERO);
        use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_3, FRAC_PI_6, FRAC_PI_8};
        let eight = vec![FRAC_PI_8.cos(), FRAC_1_SQRT_2, (3.0 * FRAC_PI_8).cos()];
        for (ticks, weights) in [(8.0, eight), (6.0, vec![FRAC_PI_6.cos(), FRAC_PI_3.cos()]), (0.0, vec![])] {
            c.take = Some(TakeBlend { elapsed: 0.0, ticks, curve: 0, old: TakeOld::Frozen(old) });
            for (k, a) in weights.iter().enumerate() {
                let w = ssx_assets::anim_eval::curve_weight(2.0 * (k + 1) as f32 / ticks, 0);
                assert!((w - a).abs() < 2e-3, "{ticks} ticks, update {k}: {w}");
                let out = c.take_blend(new, (Vec3::ZERO, Quat::IDENTITY), &i, &no_layers(), 2.0);
                assert!(close(&out, &new.blend(&old, w)), "{ticks} ticks at {w}: {out:?}");
            }
            let out = c.take_blend(new, (Vec3::ZERO, Quat::IDENTITY), &i, &no_layers(), 2.0);
            assert!(close(&out, &new) && c.take.is_none(), "{ticks} ticks: dropped after {} updates", weights.len());
        }
    }

    #[test]
    fn a_type_take_runs_the_left_graph_once_more_after_the_new_one() {
        let rig = pose_at(0.0, 0.0, 90.0).channels;
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::new(0.0, 10.0, -13.0), &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Normal,
            rig,
            (Quat::IDENTITY, Vec3::ZERO),
        );
        let mut i = airborne_at(Vec3::ZERO);
        let step = |c: &mut Chase, i: &Inputs| {
            let out = c.sf_camera(i, (c.rig.position, c.rig.rotation), &no_layers(), 2.0);
            c.rig = out.channels;
            out
        };
        for k in 0..20 {
            i.target_pos = Vec3::new(0.0, 0.0, k as f32 * 0.5);
            step(&mut c, &i);
        }
        assert_eq!(c.meta.ideal_distance, CameraPresets::DISC.distance);
        c.meta.camera_type = CAMERA_TYPE_15P;
        c.take_node(CAMERA_TYPE_15P);
        assert_eq!(c.graph.node, CamNode::P15);
        i.target_pos.z += 0.5;
        let (shared, meta) = (c.shared, c.meta);
        let mut alone = NodeGraph::entered(CamNode::P15, c.shared.carving_weight);
        let found = TakePose { channels: c.rig, eye: c.eye };
        let new = c.node_sub(&mut alone, &i, &found, (c.rig.position, c.rig.rotation), &no_layers(), 2.0);
        assert_eq!(c.meta.ideal_distance, CameraPresets::DISC.p15_distance);
        (c.shared, c.meta) = (shared, meta);
        let out = step(&mut c, &i);
        assert_eq!(c.meta.ideal_distance, CameraPresets::DISC.distance, "the left graph's write lands last");
        let f = frozen_pose(&c).expect("stored at the first update");
        assert!(f.channels.position.distance(new.channels.position) > 0.1, "the left graph's pose");
        assert!(close(&out, &new.blend(&f, (std::f32::consts::PI / 8.0).cos())), "{out:?}");
        i.target_pos.z += 0.5;
        step(&mut c, &i);
        assert_eq!(c.meta.ideal_distance, CameraPresets::DISC.p15_distance);
        assert!(close(&frozen_pose(&c).expect("held"), &f), "the stored pose is not moved");
        step(&mut c, &i);
        step(&mut c, &i);
        assert!(c.take.is_none(), "8 ticks: three blended updates");
    }

    #[test]
    fn the_reverse_take_is_a_cut() {
        let rig = pose_at(0.0, 0.0, 90.0).channels;
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::new(0.0, 10.0, -13.0), &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Normal,
            rig,
            (Quat::IDENTITY, Vec3::ZERO),
        );
        let i = airborne_at(Vec3::new(0.0, 0.0, 1.0));
        c.sf_camera(&i, (rig.position, rig.rotation), &no_layers(), 2.0);
        assert_eq!(c.meta.ideal_distance, CameraPresets::DISC.distance);
        c.meta.camera_type = CAMERA_TYPE_REVERSE;
        c.take_node(CAMERA_TYPE_REVERSE);
        let (shared, meta, queries) = (c.shared, c.meta, c.queries);
        let mut alone = NodeGraph::entered(CamNode::Reverse, c.shared.carving_weight);
        let found = TakePose { channels: c.rig, eye: c.eye };
        let new = c.node_sub(&mut alone, &i, &found, (rig.position, rig.rotation), &no_layers(), 2.0);
        (c.shared, c.meta, c.queries) = (shared, meta, queries);
        let out = c.sf_camera(&i, (rig.position, rig.rotation), &no_layers(), 2.0);
        assert!(close(&out, &new) && c.take.is_none(), "{out:?}");
        assert_eq!(
            c.meta.ideal_distance,
            CameraPresets::DISC.reverse_distance,
            "the reverse graph's write is the last"
        );
    }

    #[test]
    fn the_start_nodes_take_stores_the_start_cameras_pose_of_that_execution() {
        let rig = pose_at(0.0, 0.0, 65.0).channels;
        let mut c = Chase::base(
            0,
            Shared::new(Vec3::new(0.0, 10.0, -13.0), &CameraPresets::DISC),
            MetaState::default(),
            CamNode::Start,
            rig,
            (Quat::from_rotation_x(0.1), Vec3::new(0.0, 0.0, 0.3)),
        );
        let held = Quat::from_rotation_y(0.7);
        (c.shared.camera_pos, c.shared.camera_orientation, c.shared.player_offset_y) = (Vec3::splat(5.0), held, 0.8);
        let i = airborne_at(Vec3::new(0.0, 0.0, 1.0));
        c.take_node(CAMERA_TYPE_NORMAL);
        let (shared, meta, start) = (c.shared, c.meta, c.start);
        let mut alone = NodeGraph::entered(CamNode::Normal, c.shared.carving_weight);
        let found = TakePose { channels: c.rig, eye: c.eye };
        let new = c.node_sub(&mut alone, &i, &found, (rig.position, rig.rotation), &no_layers(), 2.0);
        assert!(new.channels.position.distance(Vec3::splat(5.0)) > 0.1 && c.shared.camera_pos == new.channels.position);
        (c.shared, c.meta, c.start) = (shared, meta, start);
        let out = c.sf_camera(&i, (rig.position, rig.rotation), &no_layers(), 2.0);
        let f = frozen_pose(&c).expect("stored");
        assert_eq!(c.start.iterations, start.iterations + 1.0, "the start camera ran once more");
        assert!(f.channels.position.distance(new.channels.position) < 1e-5, "VEC_CameraPos as the meta graph wrote it");
        assert!(same_rotation(f.channels.rotation, held), "the held QUAT_CameraOrientation");
        assert!(f.channels.interest.distance(Vec3::new(0.0, 0.8, 1.0)) < 1e-5, "the target + the player offset");
        assert!((f.channels.fov_deg - new.channels.fov_deg).abs() < 1e-4 && f.eye == new.eye, "the new side's");
        assert!(close(&out, &new.blend(&f, (std::f32::consts::PI / 8.0).cos())), "{out:?}");
        c.rig = out.channels;
        let out2 = c.sf_camera(
            &Inputs { target_pos: Vec3::new(0.0, -1.0, 2.0), ..i },
            (c.rig.position, c.rig.rotation),
            &no_layers(),
            2.0,
        );
        assert!(close(&frozen_pose(&c).expect("held"), &f) && c.start.iterations == start.iterations + 1.0);
        assert!(out2.channels.position.distance(f.channels.position) > 1e-3);
    }
}
