use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};
use ssx_formats::ant::Stream;
use ssx_formats::ant_anim::{Animation, ChannelToDof, VbrBlock, dof_list, nlerp};
use ssx_formats::crsf::{Mat4, SceneGraph};

use crate::character::{Srt, mat_mul, model_matrix};

pub const ANIM_FOLDER: &str = "data/common/anim";
pub const RIG_BUNDLE: &str = "anim_all.cba";
pub fn bundle_file(big_root: &Path, file: &str) -> Option<PathBuf> {
    if file.contains(['/', '\\']) {
        return None;
    }
    crate::data_roots::find(big_root, &format!("{ANIM_FOLDER}/{file}"))
}

pub fn has_bundle(big_root: &Path, file: &str) -> bool {
    bundle_file(big_root, file).is_some()
}

pub fn read_bundle(big_root: &Path, file: &str) -> Result<Stream> {
    let path = bundle_file(big_root, file)
        .with_context(|| format!("{ANIM_FOLDER}/{file}: in no mounted package, title update or disc archive"))?;
    let data = ssx_rules::read::read_file(&path)?;
    Stream::parse(&data).with_context(|| format!("parsing {}", path.display()))
}

pub const ANIM_RIG: &str = "AnimRig";
pub const FACE_POSER: &str = "FacePoser";

pub const FPS: f32 = 60.0;
pub const RIDE_CLIPS: [&str; 7] = [
    "carv_regular_lean",
    "carv_tucked_lean",
    "carv_regular_jump",
    "jump_ride_fwd",
    "air_noise_upright_loop",
    "air_noise_upright_tucked_loop",
    "ride_get_going_fwd",
];

#[derive(Clone, Debug)]
pub struct RigClip {
    pub name: String,
    pub codec: &'static str,
    pub end_frame: u16,
    pub additive: bool,
    pub driven: Vec<usize>,
    anim: crate::anim_clip::ClipData,
    bindings: Vec<Binding>,
    floats: Vec<(usize, usize)>,
    pub unbound: usize,
    cache: BlockCache,
}

#[derive(Default)]
struct BlockCache(Mutex<Blocks>);

#[derive(Default)]
struct Blocks {
    vbr: Vec<(usize, Arc<VbrBlock>)>,
    dct: Vec<(usize, Arc<DctBlock>)>,
}

type DctBlock = Vec<Vec<[f32; 4]>>;

const CACHED_BLOCKS: usize = 4;

impl Clone for BlockCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for BlockCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BlockCache")
    }
}

fn cached<T>(
    list: &mut Vec<(usize, Arc<T>)>,
    block: usize,
    decode: impl FnOnce(usize) -> ssx_formats::Result<T>,
) -> ssx_formats::Result<Arc<T>> {
    if let Some(i) = list.iter().position(|e| e.0 == block) {
        let e = list.remove(i);
        list.insert(0, e);
    } else {
        list.insert(0, (block, Arc::new(decode(block)?)));
        list.truncate(CACHED_BLOCKS);
    }
    Ok(list[0].1.clone())
}

#[derive(Clone, Debug, PartialEq)]
pub struct RigPose {
    pub nodes: Vec<Srt>,
    pub floats: Vec<f32>,
}

impl RigPose {
    pub fn blend(&mut self, other: &RigPose, t: f32) {
        blend_into(&mut self.nodes, &other.nodes, t);
        for (a, b) in self.floats.iter_mut().zip(&other.floats) {
            *a += (b - *a) * t;
        }
    }
}

impl RigClip {
    pub fn package(&self) -> Option<&crate::anim_clip::ModClip> {
        self.anim.package()
    }

    pub fn duration(&self) -> f32 {
        f32::from(self.end_frame) / FPS
    }

    pub fn frame(&self, scaled_time: f32) -> f32 {
        self.anim.frame(scaled_time)
    }

    pub fn float_slots(&self) -> Vec<usize> {
        self.floats.iter().map(|f| f.0).collect()
    }

    fn sample(&self, frame: f32) -> ssx_formats::Result<ssx_formats::ant_anim::Pose> {
        let disc = match &self.anim {
            crate::anim_clip::ClipData::Disc(a) => a.as_ref(),
            m @ crate::anim_clip::ClipData::Mod(_) => return m.sample(frame),
        };
        let mut c = self.cache.0.lock().unwrap_or_else(|e| e.into_inner());
        match disc {
            Animation::Vbr(a) => {
                let (k0, k1, t) = a.keys_at(frame);
                let ((b0, r0), (b1, r1)) = (a.key_location(k0), a.key_location(k1));
                let x = cached(&mut c.vbr, b0, |b| a.decode_block(b))?;
                let y = if b1 == b0 { x.clone() } else { cached(&mut c.vbr, b1, |b| a.decode_block(b))? };
                drop(c);
                a.assemble(&x.rows[r0], Some(&y.rows[r1]), t)
            }
            Animation::Dct(a) => {
                let (k0, k1, t) = a.keys_at(frame);
                let x = cached(&mut c.dct, k0 / 8, |b| a.decode_block(b))?;
                let y = cached(&mut c.dct, k1 / 8, |b| a.decode_block(b))?;
                drop(c);
                Ok(a.pose_from(&x[k0 % 8], &y[k1 % 8], t))
            }
            other => {
                drop(c);
                other.sample(frame)
            }
        }
    }

    pub fn sample_into(&self, frame: f32, pose: &mut [Srt]) {
        if let Ok(p) = self.sample(frame) {
            self.apply(&p, pose);
        }
    }

    fn apply(&self, p: &ssx_formats::ant_anim::Pose, pose: &mut [Srt]) {
        for b in &self.bindings {
            let srt = &mut pose[b.node];
            match b.kind {
                'q' => srt.rotation = p.quats[b.slot],
                't' => srt.translation = p.vec3s[b.slot],
                _ => srt.scale = p.vec3s[b.slot],
            }
        }
    }

    pub fn sample_pose_into(&self, frame: f32, pose: &mut RigPose) {
        let Ok(p) = self.sample(frame) else { return };
        self.apply(&p, &mut pose.nodes);
        for &(slot, k) in &self.floats {
            if let Some(v) = pose.floats.get_mut(slot) {
                *v = p.floats[k];
            }
        }
    }

    pub fn sample_anim_into(&self, frame: f32, pose: &mut crate::anim_pose::AnimPose) {
        use crate::anim_pose::{VALID_Q, VALID_S, VALID_T};
        let Ok(p) = self.sample(frame) else { return };
        self.apply(&p, &mut pose.pose.nodes);
        for b in &self.bindings {
            pose.valid_nodes[b.node] |= match b.kind {
                'q' => VALID_Q,
                't' => VALID_T,
                _ => VALID_S,
            };
        }
        for &(slot, k) in &self.floats {
            if let Some(v) = pose.pose.floats.get_mut(slot) {
                *v = p.floats[k];
                pose.valid_floats[slot] = true;
            }
        }
    }

    pub fn frame_at(&self, seconds: f32, looping: bool) -> f32 {
        let f = seconds * FPS;
        let end = f32::from(self.end_frame);
        if looping && end > 0.0 { f.rem_euclid(end) } else { f.clamp(0.0, end) }
    }
}

pub fn lerp_srt(a: &Srt, b: &Srt, t: f32) -> Srt {
    let lerp3 = |x: [f32; 3], y: [f32; 3]| std::array::from_fn(|k| x[k] + (y[k] - x[k]) * t);
    Srt {
        scale: lerp3(a.scale, b.scale),
        rotation: nlerp(a.rotation, b.rotation, t),
        translation: lerp3(a.translation, b.translation),
    }
}

pub fn blend_into(acc: &mut [Srt], other: &[Srt], t: f32) {
    for (a, b) in acc.iter_mut().zip(other) {
        *a = lerp_srt(a, b, t);
    }
}

fn codec_name(a: &crate::anim_clip::ClipData) -> &'static str {
    let crate::anim_clip::ClipData::Disc(a) = a else { return "package" };
    match a.as_ref() {
        Animation::Vbr(_) => "VBR",
        Animation::Dct(_) => "DCT",
        Animation::Curve(_) => "curve",
        Animation::Raw(_) => "raw",
        Animation::Frame(_) => "frame",
    }
}

pub fn load_clips(big_root: &Path, rig: &SceneGraph, bind: &[Srt], names: &[&str]) -> Result<Vec<RigClip>> {
    if bind.len() != rig.nodes.len() {
        bail!("rest pose has {} nodes, the rig {}", bind.len(), rig.nodes.len());
    }
    let stream = crate::content::data::tuning::anim_all(big_root)?;
    let dofs = dof_list(&stream, "genchar_rig", ANIM_RIG).context("genchar_rig AnimRig DOF list")?;
    let slots = float_dof_names(&dofs);
    let mut tables = HashMap::new();
    for a in stream.assets_of_class(ChannelToDof::CLASS) {
        if let Some(g) = a.object.guid(&stream.schema) {
            tables.insert(g, ChannelToDof::parse(&stream.schema, &a.object)?);
        }
    }
    let mut out = Vec::with_capacity(names.len());
    for &name in names {
        let (guid, anim) = stream
            .assets
            .iter()
            .filter(|a| a.object.name(&stream.schema).is_some_and(|n| n.strip_suffix(" Anim").unwrap_or(n) == name))
            .find_map(|a| {
                let anim = Animation::from_object(&stream.schema, &a.object).transpose()?;
                Some(anim.map(|x| (a.object.guid(&stream.schema).unwrap_or_default(), x)))
            })
            .with_context(|| format!("no animation {name} in {RIG_BUNDLE}"))?
            .with_context(|| format!("decoding {name}"))?;
        let table = tables
            .get(&anim.info().channel_to_dof)
            .with_context(|| format!("{name}: its ChannelToDof table is not in {RIG_BUNDLE}"))?;
        let (clip, indices) = crate::content::anims::clip_for(Some(big_root), guid, anim, table.indices.clone());
        out.push(bind_clip(name, &clip, &indices, &dofs, rig, &slots)?);
    }
    Ok(out)
}

thread_local! {
    static SHARING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A port addition: while `f` runs, the riders loaded on this thread share what's the same in every gear (their clips,
/// bound to the rig, and the rig itself), read once for each rider: the menus' riders, one loaded for each suit or
/// board of a list. (A run's riders each have their own: they play at once, each clip's unpacked blocks its own.)
pub fn sharing<T>(f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            SHARING.with(|s| s.set(self.0));
        }
    }
    let _back = Back(SHARING.with(|s| s.replace(true)));
    f()
}

pub fn is_sharing() -> bool {
    SHARING.with(std::cell::Cell::get)
}

/// The clips and the faces' clips after them, kept for the riders that share theirs (see `sharing`).
pub fn clips_with_faces(
    db: &crate::anim_db::AssetDb,
    rig: &SceneGraph,
    clips: &[(ssx_formats::ant::Guid, String)],
    face_clips: &[(ssx_formats::ant::Guid, String)],
) -> Result<Arc<LoadedClips>> {
    struct Kept {
        root: std::path::PathBuf,
        bundles: Vec<String>,
        rig: SceneGraph,
        clips: [Vec<(ssx_formats::ant::Guid, String)>; 2],
        loaded: Arc<LoadedClips>,
    }
    static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
    /// (a few riders', each with its ride's, its level start's and its rewind's)
    const MOST: usize = 12;
    if !is_sharing() {
        return Ok(Arc::new(read_with_faces(db, rig, clips, face_clips)?));
    }
    let same = |k: &Kept| {
        k.root == db.data_root()
            && k.bundles.iter().eq(db.streams.iter().map(|(n, _)| n))
            && k.clips[0] == clips
            && k.clips[1] == face_clips
            && k.rig == *rig
    };
    if let Ok(mut kept) = KEPT.lock()
        && let Some(at) = kept.iter().position(same)
    {
        let k = kept.remove(at);
        let loaded = k.loaded.clone();
        kept.push(k);
        return Ok(loaded);
    }
    let loaded = Arc::new(read_with_faces(db, rig, clips, face_clips)?);
    if let Ok(mut kept) = KEPT.lock()
        && !kept.iter().any(same)
    {
        if kept.len() >= MOST {
            kept.remove(0);
        }
        kept.push(Kept {
            root: db.data_root().to_path_buf(),
            bundles: db.streams.iter().map(|(n, _)| n.clone()).collect(),
            rig: rig.clone(),
            clips: [clips.to_vec(), face_clips.to_vec()],
            loaded: loaded.clone(),
        });
    }
    Ok(loaded)
}

fn read_with_faces(
    db: &crate::anim_db::AssetDb,
    rig: &SceneGraph,
    clips: &[(ssx_formats::ant::Guid, String)],
    face_clips: &[(ssx_formats::ant::Guid, String)],
) -> Result<LoadedClips> {
    let (mut clips, mut index, mut problems) = load_clips_db(db, rig, clips)?;
    if !face_clips.is_empty() {
        let (face, at, failed) = load_face_clips_db(db, rig, face_clips)?;
        index.extend(at.into_iter().map(|(g, i)| (g, i + clips.len())));
        clips.extend(face);
        problems.extend(failed);
    }
    Ok((clips, index, problems))
}

pub type LoadedClips = (Vec<RigClip>, HashMap<ssx_formats::ant::Guid, usize>, Vec<String>);

pub fn load_clips_db(
    db: &crate::anim_db::AssetDb,
    rig: &SceneGraph,
    clips: &[(ssx_formats::ant::Guid, String)],
) -> Result<LoadedClips> {
    let (_, all) = db.streams.iter().find(|(n, _)| n == RIG_BUNDLE).context("anim_all.cba not loaded")?;
    let dofs = dof_list(all, "genchar_rig", ANIM_RIG).context("genchar_rig AnimRig DOF list")?;
    let slots = float_dof_names(&dofs);
    let tables = channel_tables(db)?;
    let (mut out, mut index, mut problems) = (Vec::new(), HashMap::new(), Vec::new());
    let tricks = crate::content::tricks::tricks_for(Some(db.data_root()));
    for (g, name) in clips {
        if let Some(m) = tricks.as_ref().and_then(|t| t.by_guid.get(g)).filter(|_| db.get(*g).is_none()) {
            let clip = crate::anim_clip::ClipData::Mod(m.clone());
            match bind_clip(name, &clip, &m.channel_to_dof, &dofs, rig, &slots) {
                Ok(c) => {
                    index.insert(*g, out.len());
                    out.push(c);
                }
                Err(e) => problems.push(format!("{e:#}")),
            }
            continue;
        }
        let Some(a) = db.get(*g) else {
            problems.push(format!("{name}: animation not loaded"));
            continue;
        };
        let bound = Animation::from_object(a.schema, a.obj)
            .map_err(anyhow::Error::from)
            .and_then(|x| x.with_context(|| format!("{name}: not an animation")))
            .and_then(|anim| {
                let table =
                    tables.get(&anim.info().channel_to_dof).with_context(|| format!("{name}: no channel table"))?;
                let (clip, indices) =
                    crate::content::anims::clip_for(Some(db.data_root()), *g, anim, table.indices.clone());
                bind_clip(name, &clip, &indices, &dofs, rig, &slots)
            });
        match bound {
            Ok(c) => {
                index.insert(*g, out.len());
                out.push(c);
            }
            Err(e) => problems.push(format!("{e:#}")),
        }
    }
    Ok((out, index, problems))
}

pub fn load_face_clips_db(
    db: &crate::anim_db::AssetDb,
    rig: &SceneGraph,
    clips: &[(ssx_formats::ant::Guid, String)],
) -> Result<LoadedClips> {
    let (_, all) = db.streams.iter().find(|(n, _)| n == RIG_BUNDLE).context("anim_all.cba not loaded")?;
    let list = |h: &str| dof_list(all, "genchar_rig", h).with_context(|| format!("genchar_rig {h} DOF list"));
    let (dofs, slots) = (list(FACE_POSER)?, float_dof_names(&list(ANIM_RIG)?));
    let tables = channel_tables(db)?;
    let (mut out, mut index, mut problems) = (Vec::new(), HashMap::new(), Vec::new());
    for (g, name) in clips {
        let bound = db.get(*g).with_context(|| format!("{name}: animation not loaded")).and_then(|a| {
            let anim = Animation::from_object(a.schema, a.obj)?.with_context(|| format!("{name}: not an animation"))?;
            let table = tables.get(&anim.info().channel_to_dof).with_context(|| format!("{name}: no channel table"))?;
            let clip = crate::anim_clip::ClipData::Disc(Box::new(anim));
            bind_clip(name, &clip, &table.indices, &dofs, rig, &slots)
        });
        match bound {
            Ok(c) => {
                index.insert(*g, out.len());
                out.push(c);
            }
            Err(e) => problems.push(format!("{e:#}")),
        }
    }
    Ok((out, index, problems))
}

fn channel_tables(db: &crate::anim_db::AssetDb) -> Result<HashMap<ssx_formats::ant::Guid, ChannelToDof>> {
    db.all_of_class(ChannelToDof::CLASS).map(|a| Ok((a.guid, ChannelToDof::parse(a.schema, a.obj)?))).collect()
}

#[derive(Clone, Copy, Debug)]
struct Binding {
    node: usize,
    kind: char,
    slot: usize,
}

pub(crate) fn bind_clip(
    name: &str,
    anim: &crate::anim_clip::ClipData,
    table: &[u16],
    dofs: &[ssx_formats::ant_anim::Dof],
    rig: &SceneGraph,
    float_list: &[String],
) -> Result<RigClip> {
    let counts = anim.counts();
    if table.len() != counts.total() {
        bail!("{name}: {} channels, its table has {}", counts.total(), table.len());
    }
    let mut bindings = Vec::new();
    let mut unbound = 0;
    let mut floats: Vec<(usize, usize)> = Vec::new();
    for (c, &d) in table.iter().enumerate() {
        if c >= counts.quats + counts.vec3s {
            let name = dofs.get(usize::from(d)).filter(|dof| dof.ty == ssx_formats::ant_anim::DofType::Float);
            match name.and_then(|dof| float_list.iter().position(|n| *n == format!("{}.{}", dof.layout, dof.name))) {
                Some(slot) => floats.push((slot, c - counts.quats - counts.vec3s)),
                None => unbound += 1,
            }
            continue;
        }
        let joint = dofs.get(usize::from(d)).and_then(|dof| dof.joint());
        let node = joint.and_then(|(j, _)| rig.find(j));
        let binding = match (joint, node) {
            (Some((_, 'q')), Some(node)) if c < counts.quats => Some(Binding { node, kind: 'q', slot: c }),
            (Some((_, k @ ('t' | 's'))), Some(node)) if (counts.quats..counts.quats + counts.vec3s).contains(&c) => {
                Some(Binding { node, kind: k, slot: c - counts.quats })
            }
            _ => None,
        };
        match binding {
            Some(b) => bindings.push(b),
            None => unbound += 1,
        }
    }
    let mut driven: Vec<usize> = bindings.iter().map(|b| b.node).collect();
    driven.sort_unstable();
    driven.dedup();
    for f in [0.0, f32::from(anim.end_frame())] {
        anim.sample(f).with_context(|| format!("{name}: frame {f}"))?;
    }
    Ok(RigClip {
        name: name.to_string(),
        codec: codec_name(anim),
        end_frame: anim.end_frame(),
        additive: anim.additive(),
        driven,
        anim: anim.clone(),
        bindings,
        floats,
        unbound,
        cache: BlockCache::default(),
    })
}

pub fn float_dof_names(dofs: &[ssx_formats::ant_anim::Dof]) -> Vec<String> {
    dofs.iter()
        .filter(|d| d.ty == ssx_formats::ant_anim::DofType::Float)
        .map(|d| format!("{}.{}", d.layout, d.name))
        .collect()
}

pub fn float_dofs(big_root: &Path) -> Result<Vec<String>> {
    let stream = crate::content::data::tuning::anim_all(big_root)?;
    Ok(float_dof_names(&dof_list(&stream, "genchar_rig", ANIM_RIG)?))
}

pub fn inverse_rigid(m: &Mat4) -> Mat4 {
    let r: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]));
    let t: [f32; 3] = std::array::from_fn(|j| -(0..3).map(|k| m[3][k] * r[k][j]).sum::<f32>());
    [
        [r[0][0], r[0][1], r[0][2], 0.0],
        [r[1][0], r[1][1], r[1][2], 0.0],
        [r[2][0], r[2][1], r[2][2], 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

pub fn ground_roll_table(clip: &RigClip, rig: &SceneGraph, bind: &[Srt], board: usize, ground: usize) -> Vec<f32> {
    let mut pose = bind.to_vec();
    (0..=usize::from(clip.end_frame))
        .map(|f| {
            clip.sample_into(f as f32, &mut pose);
            let rel = mat_mul(&model_matrix(rig, &pose, ground), &board_space(rig, bind, &pose, board));
            rel[1][2].atan2(rel[1][1]).to_degrees()
        })
        .collect()
}

pub fn board_space(rig: &SceneGraph, bind: &[Srt], pose: &[Srt], board: usize) -> Mat4 {
    mat_mul(&inverse_rigid(&model_matrix(rig, pose, board)), &model_matrix(rig, bind, board))
}

pub fn frame_for_roll(table: &[f32], roll: f32) -> f32 {
    for (i, w) in table.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        if (a - roll) * (b - roll) <= 0.0 && a != b {
            return i as f32 + (roll - a) / (b - a);
        }
    }
    let nearest = |x: &f32| (x - roll).abs();
    match (table.first(), table.last()) {
        (Some(first), Some(last)) if nearest(last) < nearest(first) => (table.len() - 1) as f32,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_lookup() {
        let table = [90.0, 45.0, 0.0, -45.0, -90.0];
        assert_eq!(frame_for_roll(&table, 0.0), 2.0);
        assert!((frame_for_roll(&table, 22.5) - 1.5).abs() < 1e-6);
        assert_eq!(frame_for_roll(&table, 120.0), 0.0);
        assert_eq!(frame_for_roll(&table, -120.0), 4.0);
    }

    #[test]
    fn bundles_resolve_through_the_packages_then_the_disc() {
        let _guard = crate::OVERLAY_TEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("ssx-rig-anim-bundles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (disc, pkg) = (dir.join("big"), dir.join("dlc_paid_mnt_eddie"));
        let write = |path: PathBuf| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
            path
        };
        let disc_bundle = write(disc.join("cache0").join(ANIM_FOLDER).join("moby.cba"));
        let pkg_bundle = write(pkg.join(ANIM_FOLDER).join("dlcmoby.cba"));
        let pkg_boot = write(pkg.join("bootcache").join(ANIM_FOLDER).join("ghost_dlcmoby.cba"));
        assert_eq!(bundle_file(&disc, "dlcmoby.cba"), None);
        crate::data_roots::set_overlays(vec![pkg.clone()]);
        let found = (
            bundle_file(&disc, "dlcmoby.cba"),
            bundle_file(&disc, "ghost_dlcmoby.cba"),
            bundle_file(&disc, "moby.cba"),
            ["../dlcmoby.cba", "x/dlcmoby.cba", "x\\dlcmoby.cba", ".."].map(|f| bundle_file(&disc, f)),
        );
        crate::data_roots::set_overlays(Vec::new());
        assert_eq!(found.0, Some(pkg_bundle));
        assert_eq!(found.1, Some(pkg_boot));
        assert_eq!(found.2, Some(disc_bundle));
        assert_eq!(found.3, [None, None, None, None]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
