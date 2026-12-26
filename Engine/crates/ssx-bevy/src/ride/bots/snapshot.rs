use bevy::prelude::{Res, ResMut, Vec3, info, warn};
use ssx_assets::anim_db::AssetDb;
use ssx_physics::session::bots::{Bot, RACER_ALPHA_DRAWN_ABOVE};

use super::{BotVisual, Bots, alpha_inputs};
use crate::rider::anim::{JointRecord, interpolate_records, snapshot_block, world_records};

#[derive(Clone, Debug)]
pub(super) struct RacerSnapshot {
    records: Vec<JointRecord>,
    warps: u32,
    shown: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SnapClock {
    run: u32,
    steps: u64,
    paused: u64,
}

pub(super) fn snapshot(
    ride: Option<Res<crate::ride::Ride>>,
    paused: Option<Res<crate::ride::PausedFrames>>,
    bots: Option<ResMut<Bots>>,
) {
    let (Some(ride), Some(mut bots)) = (ride, bots) else { return };
    let Some(race) = ride.session.bots.as_ref() else { return };
    let phase = SnapClock { run: ride.run(), steps: ride.steps, paused: paused.map_or(0, |p| p.0) };
    let (fresh, updates) = match bots.snapped.replace(phase) {
        Some(last) if last == phase => return,
        Some(last) if last.run == phase.run && last.steps <= phase.steps => (false, phase.steps - last.steps),
        _ => (true, phase.steps.min(1)),
    };
    let ticks = ride.last_exec.map_or(ssx_physics::DT_TICKS, |e| e.dt) * updates as f32;
    let posing = fresh || updates > 0;
    let Bots { list, boards, points, nis_db, floats, .. } = &mut *bots;
    let intro = ride.state.start.as_ref().and_then(|l| l.intro.as_ref());
    let ghost = intro.and_then(|i| i.ghost().map(|g| (i, g)));
    if let Some((i, _)) = ghost
        && nis_db.as_ref().is_none_or(|(b, _)| *b != i.assets.nis.binding)
    {
        let read = match &i.assets.loaded {
            Some(db) => Ok(db.clone()),
            None => {
                let bundles: Vec<&str> = i.assets.nis.bundles.iter().map(String::as_str).collect();
                AssetDb::load(&ride.big_root, &bundles).map(std::sync::Arc::new)
            }
        };
        match read {
            Ok(db) => *nis_db = Some((i.assets.nis.binding.clone(), db)),
            Err(e) => warn!("bots: the NIS {} for its Ghost1: {e:#}", i.assets.nis.binding),
        }
    }
    let inputs = alpha_inputs(&ride, race);
    for (k, slot) in list.iter_mut().enumerate() {
        let Some(v) = slot.as_mut() else { continue };
        let Some((i, b)) = race.request_racer(k).filter(|(_, b)| b.entry.is_some()) else {
            v.snapshots = [None, None];
            (boards[k], points[k]) = (None, None);
            continue;
        };
        if fresh {
            v.snapshots = [None, None];
        }
        let bound = i == 0 && ghost.is_some();
        let shown = v.racer_alpha(b, race, inputs, bound) > RACER_ALPHA_DRAWN_ABOVE;
        let snap = if posing {
            let nis = ghost.filter(|_| bound).zip(nis_db.as_ref());
            let nis = nis.and_then(|((_, (root, t, (q, p))), (_, db))| {
                let classic = b.pose.is_some_and(|block| block.classic_rig);
                let (pose, at) = v.anim.nis_pose(db, &v.rig, floats, root, t, p.to_array(), q.to_array(), classic)?;
                Some((pose.nodes, Vec3::from_array(at)))
            });
            let Some((records, reference)) = pose_records(v, k, b, race.running, nis, ticks, ride.steps) else {
                continue;
            };
            boards[k] = v.rig.board.and_then(|j| records.get(j)).copied();
            points[k] = v.rig.rig.find("AITrajectory").and_then(|j| records.get(j)).copied();
            RacerSnapshot { records: snapshot_block(&records, reference), warps: b.warp.count, shown }
        } else {
            let Some(newest) = v.snapshots[1].as_ref() else { continue };
            RacerSnapshot { shown, ..newest.clone() }
        };
        let older = v.snapshots[1].take();
        v.snapshots = [Some(older.unwrap_or_else(|| snap.clone())), Some(snap)];
    }
}

fn pose_records(
    v: &mut BotVisual,
    k: usize,
    b: &Bot,
    running: bool,
    nis: Option<(Vec<ssx_assets::character::Srt>, Vec3)>,
    ticks: f32,
    steps: u64,
) -> Option<(Vec<JointRecord>, Vec3)> {
    if b.kept.is_none() {
        v.anim.reset_kept();
    }
    if b.warp.this_frame {
        v.anim.reset_rig_history();
    }
    if let Some((nodes, at)) = nis {
        return Some((world_records(&v.rig.rig, &nodes, at), at));
    }
    let Some(block) = b.pose.as_ref().filter(|_| running) else {
        let idle = b.idle.as_ref()?;
        let (offset, q) = idle.frame();
        let (pose, at) = v.anim.idle_pose_at(&v.rig, idle.elapsed(), offset.to_array(), q.to_array())?;
        let at = Vec3::from_array(at);
        return Some((world_records(&v.rig.rig, &pose.nodes, at), at));
    };
    let (pose, at) = if b.ended.is_some() {
        v.anim.set_signal("BLN_TriggerWipeout", 0.0);
        match b.kept {
            Some(Some(pin)) => (v.anim.kept_pose(&v.rig, block, ticks, pin.rotation)?, pin.position),
            _ => (v.anim.pose(&v.rig, block, ticks), Vec3::from_array(block.trajectory_position)),
        }
    } else {
        let wipeout = b.trigger_wipeout && v.trigger_step != Some(steps);
        if wipeout {
            v.trigger_step = Some(steps);
        }
        let flag = |on: bool| if on { 1.0 } else { 0.0 };
        v.anim.set_signal("BLN_TriggerWipeout", flag(wipeout));
        v.anim.set_signal("BLN_PlayerIsGrinding", flag(b.player_is_grinding));
        v.anim.set_signal("BLN_InAir", flag(block.flags & ssx_formats::ghost::FLAG_IN_AIR != 0));
        if let Some(w) = &b.wipeout {
            v.anim.set_wipeout_weight(w.layer_weight);
            v.anim.set_signal("BLN_TriggerGetup", flag(w.trigger_getup));
        }
        let pose = v.anim.pose(&v.rig, block, ticks);
        let wipe: Vec<String> = v
            .anim
            .playing()
            .into_iter()
            .filter(|(n, w)| n.starts_with("bail_") && *w > 0.0)
            .map(|(n, w)| format!("{n} {w:.2}"))
            .collect();
        if wipe != v.wipeout_clips {
            info!("bot {k} ({}): wipeout layer {wipe:?} (contacts {})", v.name, b.contacts);
            v.wipeout_clips = wipe;
        }
        (pose, Vec3::from_array(block.trajectory_position))
    };
    let mut records = world_records(&v.rig.rig, &pose.nodes, at);
    let axe = if b.replay.header.gear_flags & 2 != 0 { 1.0 } else { 0.0 };
    for &op in &v.axes {
        crate::rider::skin::prop_in_hands(&v.rig.rig, &mut records, op, axe);
    }
    Some((records, at))
}

pub(super) fn drawn(v: &mut BotVisual, t: f32) -> Option<bool> {
    let BotVisual { snapshots, drawn, .. } = v;
    let [Some(a), Some(b)] = snapshots else { return None };
    Some(blend(a, b, t, drawn))
}

fn blend(a: &RacerSnapshot, b: &RacerSnapshot, t: f32, out: &mut Vec<JointRecord>) -> bool {
    let f = crate::ride::snapshot_fraction(a.warps == b.warps && a.shown == b.shown, t);
    interpolate_records(&a.records, &b.records, f, out);
    if f < 0.5 { a.shown } else { b.shown }
}

#[cfg(test)]
mod tests {
    use bevy::math::{Quat, Vec3};

    use super::{RacerSnapshot, blend};
    use crate::rider::anim::{JointRecord, snapshot_block};

    fn snap(x: f32, warps: u32, shown: bool) -> RacerSnapshot {
        let r = JointRecord { s: Vec3::ONE, q: Quat::from_rotation_y(x), p: Vec3::new(x, 1.0, 0.0) };
        RacerSnapshot { records: vec![r], warps, shown }
    }

    #[test]
    fn the_pose_blocks_blend_unless_the_headers_differ() {
        let mut out = Vec::new();
        assert!(blend(&snap(0.0, 0, true), &snap(1.0, 0, true), 0.5, &mut out));
        assert!((out[0].p.x - 0.5).abs() < 1e-6, "the half-way blend");
        blend(&snap(0.0, 0, true), &snap(1.0, 1, true), 0.4, &mut out);
        assert_eq!(out[0].p.x, 0.0, "a warp: A below one half");
        blend(&snap(0.0, 0, true), &snap(1.0, 1, true), 0.5, &mut out);
        assert_eq!(out[0].p.x, 1.0, "a warp: B from one half");
        assert!(!blend(&snap(0.0, 0, false), &snap(1.0, 0, true), 0.25, &mut out), "A's flag below one half");
        assert!(blend(&snap(0.0, 0, false), &snap(1.0, 0, true), 0.75, &mut out), "B's from one half");
    }

    #[test]
    fn the_block_is_packed_around_the_entity() {
        let at = Vec3::new(1832.5, 1201.25, -940.75);
        let r = JointRecord { s: Vec3::ONE, q: Quat::IDENTITY, p: at + Vec3::new(0.1234, 0.9876, -0.0421) };
        let packed = snapshot_block(&[r], at);
        assert!((packed[0].p - r.p).abs().max_element() < 1e-3, "{:?} {:?}", packed[0].p, r.p);
    }
}
