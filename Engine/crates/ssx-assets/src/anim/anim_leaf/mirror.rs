use super::*;

pub fn mirrored_state(gs: &GameState, list: &[SigId], env: &Env) -> GameState {
    let m = gs.clone();
    for &s in list {
        let v = gs.get(s);
        let b = matches!(env.g.signals[s].kind, crate::anim_graph::SignalKind::Bool(_));
        m.set(s, if b { f32::from(u8::from(v == 0.0)) } else { -v });
    }
    m
}

#[derive(Clone)]
pub struct MirroredInst {
    sub: Box<dyn Controller>,
    list: Vec<SigId>,
}

impl Controller for MirroredInst {
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }
    fn update(&mut self, env: &Env, gs: &mut GameState, dt: f32) {
        let mut m = mirrored_state(gs, &self.list, env);
        self.sub.update(env, &mut m, dt);
        gs.merge_from(&m, &self.list);
        gs.audio_tags.append(&mut m.audio_tags);
        gs.drivers.append(&mut m.drivers);
        gs.queries.append(&mut m.queries);
        gs.pins.append(&mut m.pins);
        gs.updated_nodes.append(&mut m.updated_nodes);
    }
    fn pose(&self, env: &Env, gs: &GameState, out: &mut AnimPose) {
        let m = mirrored_state(gs, &self.list, env);
        let mut p = AnimPose::empty(env.bind);
        self.sub.pose(env, &m, &mut p);
        *out = env.rig.mirror(&p);
    }
    fn time(&self) -> f32 {
        self.sub.time()
    }
    fn length(&self) -> f32 {
        self.sub.length()
    }
    fn looping(&self) -> bool {
        self.sub.looping()
    }
    fn set_time(&mut self, env: &Env, gs: &GameState, t: f32) {
        let m = mirrored_state(gs, &self.list, env);
        self.sub.set_time(env, &m, t);
    }
    fn windows(&self, env: &Env) -> Vec<Window> {
        self.sub.windows(env)
    }
    fn label(&self, env: &Env, weight: f32, out: &mut Vec<(String, f32)>) {
        let mut l = Vec::new();
        self.sub.label(env, weight, &mut l);
        out.extend(l.into_iter().map(|(n, w)| (format!("{n} (mirrored)"), w)));
    }
    fn path(&self, env: &Env, out: &mut Vec<PathNode>) {
        self.sub.path(env, out);
    }
    fn exit(&mut self, env: &Env, gs: &GameState) {
        let m = mirrored_state(gs, &self.list, env);
        self.sub.exit(env, &m);
        gs.merge_from(&m, &self.list);
    }
    fn delta(&self, env: &Env, gs: &GameState) -> Delta {
        self.sub.delta(env, &mirrored_state(gs, &self.list, env)).mirror()
    }
}

#[derive(Clone)]
pub struct AutoMirrorInst {
    ctrl: CtrlId,
    chain: Vec<CtrlId>,
    mirrored: bool,
    sub: Option<Box<dyn Controller>>,
    old: Option<(Box<dyn Controller>, f32)>,
    slave: bool,
}

struct MirrorData<'a> {
    signal: Option<SigId>,
    list: &'a [SigId],
    duration: f32,
    freeze: bool,
    continuous: bool,
}

fn mirror_data<'a>(env: &Env<'a>, ctrl: CtrlId) -> Option<MirrorData<'a>> {
    match &env.g.ctrls[ctrl].1 {
        Ctrl::AutoMirror { signal, mirror_list, duration, freeze, continuous, .. } => Some(MirrorData {
            signal: *signal,
            list: mirror_list,
            duration: *duration,
            freeze: *freeze,
            continuous: *continuous,
        }),
        _ => None,
    }
}

impl AutoMirrorInst {
    pub fn new(env: &Env, gs: &GameState, ctrl: CtrlId, chain: Vec<CtrlId>) -> Self {
        let d = mirror_data(env, ctrl).expect("auto mirror");
        let mirrored = d.signal.is_some_and(|s| gs.bool(s));
        let mut a = AutoMirrorInst { ctrl, chain, mirrored, sub: None, old: None, slave: false };
        a.sub = a.make(env, gs, mirrored);
        a
    }

    fn make(&self, env: &Env, gs: &GameState, mirrored: bool) -> Option<Box<dyn Controller>> {
        if self.chain.is_empty() {
            return None;
        }
        let d = mirror_data(env, self.ctrl)?;
        if mirrored {
            let m = mirrored_state(gs, d.list, env);
            let sub = crate::anim_eval::instantiate_chain(env, &m, &self.chain);
            gs.merge_from(&m, d.list);
            Some(Box::new(MirroredInst { sub, list: d.list.to_vec() }))
        } else {
            Some(crate::anim_eval::instantiate_chain(env, gs, &self.chain))
        }
    }
}

impl Controller for AutoMirrorInst {
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }
    fn update(&mut self, env: &Env, gs: &mut GameState, dt: f32) {
        let Some(d) = mirror_data(env, self.ctrl) else { return };
        let want = d.signal.is_some_and(|s| gs.bool(s));
        if d.continuous && !self.slave && want != self.mirrored {
            let old_phase = self.sub.as_ref().map_or(0.0, |s| phase(s.as_ref()));
            if let Some(o) = &mut self.sub {
                o.exit(env, gs);
            }
            let mut new = self.make(env, gs, want);
            if let Some(n) = &mut new {
                set_phase(env, gs, n.as_mut(), old_phase);
            }
            if let Some(prev) = std::mem::replace(&mut self.sub, new) {
                let side: Box<dyn Controller> = match self.old.take() {
                    Some((old, elapsed)) => Box::new(MirrorBlend { new: prev, old, elapsed, duration: d.duration }),
                    None => prev,
                };
                self.old = Some((side, 0.0));
            }
            self.mirrored = want;
        }
        if let Some((old, e)) = &mut self.old {
            *e += dt;
            if !d.freeze {
                old.update(env, gs, dt);
            }
            if d.duration - *e <= 0.001 {
                self.old = None;
            }
        }
        if let Some(s) = &mut self.sub {
            s.update(env, gs, dt);
        }
    }
    fn pose(&self, env: &Env, gs: &GameState, out: &mut AnimPose) {
        let mut new = AnimPose::empty(env.bind);
        if let Some(s) = &self.sub {
            s.pose(env, gs, &mut new);
        }
        if let (Some((old, e)), Some(d)) = (&self.old, mirror_data(env, self.ctrl)) {
            new = blended(env, gs, old.as_ref(), new, *e, d.duration);
        }
        *out = new;
    }
    fn time(&self) -> f32 {
        self.sub.as_ref().map_or(0.0, |s| s.time())
    }
    fn length(&self) -> f32 {
        self.sub.as_ref().map_or(0.0, |s| s.length())
    }
    fn looping(&self) -> bool {
        self.sub.as_ref().is_some_and(|s| s.looping())
    }
    fn set_time(&mut self, env: &Env, gs: &GameState, t: f32) {
        if let Some(s) = &mut self.sub {
            s.set_time(env, gs, t);
        }
    }
    fn windows(&self, env: &Env) -> Vec<Window> {
        self.sub.as_ref().map_or_else(Vec::new, |s| s.windows(env))
    }
    fn label(&self, env: &Env, weight: f32, out: &mut Vec<(String, f32)>) {
        if let Some(s) = &self.sub {
            s.label(env, weight, out);
        }
    }
    fn path(&self, env: &Env, out: &mut Vec<PathNode>) {
        if let Some(s) = &self.sub {
            s.path(env, out);
        }
    }
    fn delta(&self, env: &Env, gs: &GameState) -> Delta {
        self.sub.as_ref().map_or(Delta::None, |s| s.delta(env, gs))
    }
    fn exit(&mut self, env: &Env, gs: &GameState) {
        self.slave = true;
        if let Some(s) = &mut self.sub {
            s.exit(env, gs);
        }
        if let Some((o, _)) = &mut self.old {
            o.exit(env, gs);
        }
    }
}

impl MirroredInst {
    pub fn new(sub: Box<dyn Controller>, list: Vec<SigId>) -> Self {
        MirroredInst { sub, list }
    }
}

fn blended(env: &Env, gs: &GameState, old: &dyn Controller, new: AnimPose, elapsed: f32, duration: f32) -> AnimPose {
    let mut o = AnimPose::empty(env.bind);
    old.pose(env, gs, &mut o);
    let t = if duration > 0.0 { (elapsed / duration).clamp(0.0, 1.0) } else { 1.0 };
    o.blend(&new, t);
    o
}

#[derive(Clone)]
struct MirrorBlend {
    new: Box<dyn Controller>,
    old: Box<dyn Controller>,
    elapsed: f32,
    duration: f32,
}

impl Controller for MirrorBlend {
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(self.clone())
    }
    fn update(&mut self, env: &Env, gs: &mut GameState, dt: f32) {
        self.elapsed += dt;
        self.new.update(env, gs, dt);
    }
    fn pose(&self, env: &Env, gs: &GameState, out: &mut AnimPose) {
        let mut new = AnimPose::empty(env.bind);
        self.new.pose(env, gs, &mut new);
        *out = blended(env, gs, self.old.as_ref(), new, self.elapsed, self.duration);
    }
    fn time(&self) -> f32 {
        self.new.time()
    }
    fn length(&self) -> f32 {
        self.new.length()
    }
    fn looping(&self) -> bool {
        self.new.looping()
    }
    fn set_time(&mut self, env: &Env, gs: &GameState, t: f32) {
        self.new.set_time(env, gs, t);
    }
    fn windows(&self, env: &Env) -> Vec<Window> {
        self.new.windows(env)
    }
    fn label(&self, env: &Env, weight: f32, out: &mut Vec<(String, f32)>) {
        self.new.label(env, weight, out);
    }
    fn path(&self, env: &Env, out: &mut Vec<PathNode>) {
        self.new.path(env, out);
    }
    fn exit(&mut self, env: &Env, gs: &GameState) {
        self.new.exit(env, gs);
        self.old.exit(env, gs);
    }
    fn delta(&self, env: &Env, gs: &GameState) -> Delta {
        self.new.delta(env, gs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim_graph::{AudioTag, Graph};

    #[test]
    fn a_mirrored_sequences_audio_tags_reach_the_outer_state() {
        let mut g = Graph::default();
        g.ctrls.push(("mirror".into(), Ctrl::Mirror { subject: Some(1), phase_offset: 0.0 }));
        let tag =
            AudioTag { name: "trigger_F_Board_Release".into(), time: 3.0, duration: 0.0, system: 4139, event: 17014 };
        let seq = Ctrl::Sequence {
            tracks: Vec::new(),
            length: 10.0,
            windows: Vec::new(),
            start_tick: 0.0,
            audio_tags: vec![tag],
            game_tags: Vec::new(),
            drivers: Vec::new(),
            queries: Vec::new(),
            pins: Vec::new(),
        };
        g.ctrls.push(("seq".into(), seq));
        let rig = crate::anim_pose::PoseRig::new(&ssx_formats::crsf::SceneGraph { nodes: Vec::new() }, &[], &[]);
        let bind = crate::rig_anim::RigPose { nodes: Vec::new(), floats: Vec::new() };
        let clip_index = std::collections::HashMap::new();
        let env = Env { g: &g, clips: &[], clip_index: &clip_index, bind: &bind, rig: &rig, physics: None };
        let mut gs = GameState::new(&g);
        let mut mirror = instantiate(&env, &gs, 0);
        mirror.update(&env, &mut gs, 2.0);
        assert!(gs.audio_tags.is_empty(), "tick 2: before the tag");
        mirror.update(&env, &mut gs, 2.0);
        let names: Vec<&str> = gs.audio_tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["trigger_F_Board_Release"], "tick 4: the window (2, 4] holds the tag");
    }

    #[test]
    fn a_change_during_a_mirror_blend_goes_on_from_the_drawn_pose() {
        use crate::anim_graph::{Signal, SignalKind};
        let mut g = Graph::default();
        g.signals.push(Signal { name: "BLN_Goofy".into(), kind: SignalKind::Bool(false), trigger: false });
        let mirror = Ctrl::AutoMirror {
            subject: Some(1),
            signal: Some(0),
            mirror_list: Vec::new(),
            duration: 40.0,
            freeze: true,
            continuous: true,
        };
        g.ctrls.push(("layer_carv_and_grind".into(), mirror));
        g.ctrls.push(("carve".into(), Ctrl::Physics { class: "CarvingControllerAsset".into(), subject: Some(2) }));
        let seq = Ctrl::Sequence {
            tracks: Vec::new(),
            length: 100.0,
            windows: Vec::new(),
            start_tick: 0.0,
            audio_tags: Vec::new(),
            game_tags: Vec::new(),
            drivers: Vec::new(),
            queries: Vec::new(),
            pins: Vec::new(),
        };
        g.ctrls.push(("seq".into(), seq));
        let node = |n: &str| ssx_formats::crsf::SceneNode {
            parent: None,
            child_count: 0,
            name: n.into(),
            unk_a: 0,
            flags: 0,
            attributes: None,
            unk_group_flag: 0,
            kind: ssx_formats::crsf::NodeKind::Group,
        };
        let sg = ssx_formats::crsf::SceneGraph { nodes: vec![node("AITrajectory"), node("Ground")] };
        let rig = crate::anim_pose::PoseRig::new(&sg, &[], &[]);
        let srt = crate::character::Srt { scale: [1.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], translation: [0.0; 3] };
        let bind = crate::rig_anim::RigPose { nodes: vec![srt; 2], floats: Vec::new() };
        let clip_index = std::collections::HashMap::new();
        let carving = crate::anim_pose::StepPhysics {
            q: [0.0, 0.0, 0.0, 1.0],
            t: [0.0; 3],
            controllers: vec!["CarvingControllerAsset".into()],
            aerial_layer: Vec::new(),
            aerial_scripts: Vec::new(),
            ground: Some((1, [0.1, -0.8, 0.3])),
        };
        let env = Env { g: &g, clips: &[], clip_index: &clip_index, bind: &bind, rig: &rig, physics: Some(&carving) };
        let mut gs = GameState::new(&g);
        let mut layer = instantiate(&env, &gs, 0);
        let z = |c: &dyn Controller, gs: &GameState| {
            let mut out = AnimPose::empty(&bind);
            c.pose(&env, gs, &mut out);
            out.pose.nodes[1].translation[2]
        };
        layer.update(&env, &mut gs, 2.0);
        assert_eq!(z(layer.as_ref(), &gs), 0.3, "plain");
        gs.set(0, 1.0);
        for _ in 0..3 {
            layer.update(&env, &mut gs, 2.0);
        }
        let drawn = z(layer.as_ref(), &gs);
        assert!((drawn - (0.3 - 0.6 * 6.0 / 40.0)).abs() < 1e-6, "6 of 40 ticks towards the mirrored side: {drawn}");
        gs.set(0, 0.0);
        layer.update(&env, &mut gs, 2.0);
        let after = z(layer.as_ref(), &gs);
        let want = drawn + (0.3 - drawn) * 2.0 / 40.0;
        assert!(
            (after - want).abs() < 1e-6,
            "2 of 40 ticks from the drawn pose back to the plain one: {after}, {want}"
        );
        for _ in 0..19 {
            layer.update(&env, &mut gs, 2.0);
        }
        assert_eq!(z(layer.as_ref(), &gs), 0.3, "the blend done: plain again");
    }
}
