mod animation;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use ssx_formats::attrib::collection::FieldData;
use ssx_formats::attrib::{Value, fnv1};
use ssx_formats::crsf::{CrsfFile, SceneGraph};

use crate::character::{Skin, Srt};
use crate::ghosts::{CLASS_GAMEOBJECT, FIELD_LOD_THRESHOLDS, FIELD_MODELS, bind_pose, part_refs, skin_of};
use crate::object_mesh::ObjectMesh;
use crate::track_objects::asset_file;
use crate::vault_db::{Material, refs, with_level_db};

pub use animation::*;

const CLASS_UI_DROP: u32 = fnv1(b"ui_drop");
const CLASS_GE_DROP: u32 = fnv1(b"ge_drop");
const CLASS_PEAK: u32 = fnv1(b"peak");
const CLASS_RANGE: u32 = fnv1(b"range");
const CLASS_HELICOPTER: u32 = fnv1(b"helicopter");
const FIELD_UI_DROP_GE_DROP: u32 = 0xB9C2_CFC5;
const FIELD_UI_DROP_HELICOPTER: u32 = 0x2101_12EA;
const FIELD_UI_DROP_PEAK: u32 = 0x8296_DA5A;
const FIELD_GE_DROP_PEAK: u32 = 0x17E8_41D0;
const FIELD_PEAK_RANGE: u32 = 0xAB6B_2547;
const FIELD_RANGE_HELICOPTER: u32 = fnv1(b"helicopter");
const FIELD_HELI_GAMEOBJECT: u32 = 0x58F5_AE0E;
const FIELD_HELI_NAME: u32 = 0x8097_DCBE;
const FIELD_HELI_DISPLAY: u32 = 0x5A0F_251D;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeliSource {
    Drop,
    Range,
    Default,
}

pub const DEFAULT_HELICOPTER: u32 = 0xB48A_C47B;

#[derive(Clone, Debug, PartialEq)]
pub struct HeliChoice {
    pub key: u32,
    pub source: HeliSource,
    pub peak: u32,
    pub range: u32,
    pub name: String,
    pub display: String,
    pub gameobject: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropRef {
    Vault(u32),
    QuickSelect { ge_drop: u32 },
    Generated { setup: ssx_rules::generated::SetupFields, ge_drop: u32 },
}

impl DropRef {
    pub fn named(name: &str) -> Self {
        DropRef::Vault(fnv1(name.as_bytes()))
    }

    fn helicopter(self, v: &impl DropFields) -> Result<u32> {
        match self {
            DropRef::Vault(key) => v.reference(CLASS_UI_DROP, key, FIELD_UI_DROP_HELICOPTER),
            DropRef::QuickSelect { .. } => {
                v.reference(CLASS_UI_DROP, ssx_rules::quick_select::TEMPLATE, FIELD_UI_DROP_HELICOPTER)
            }
            DropRef::Generated { setup, .. } => Ok(setup.helicopter),
        }
    }

    fn peak(self, v: &impl DropFields) -> Result<u32> {
        match self {
            DropRef::Vault(key) => v.reference(CLASS_UI_DROP, key, FIELD_UI_DROP_PEAK),
            DropRef::QuickSelect { .. } => {
                v.reference(CLASS_UI_DROP, ssx_rules::quick_select::TEMPLATE, FIELD_UI_DROP_PEAK)
            }
            DropRef::Generated { setup, .. } => Ok(setup.peak),
        }
    }
}

trait DropFields {
    fn holds(&self, class: u32, coll: u32) -> bool;
    fn reference(&self, class: u32, coll: u32, key: u32) -> Result<u32>;
    fn text(&self, class: u32, coll: u32, key: u32) -> Result<Option<String>>;
}

pub(crate) struct Vaults(crate::career::data::Vaults);

impl Vaults {
    pub(crate) fn load(big_root: &Path) -> Result<Self> {
        Ok(Self(crate::career::data::Vaults::load(big_root)?))
    }

    pub(crate) fn reference(&self, class: u32, coll: u32, key: u32) -> Result<u32> {
        Ok(self.0.rec(class, coll)?.reference(key))
    }

    fn text(&self, class: u32, coll: u32, key: u32) -> Result<Option<String>> {
        Ok(self.0.rec(class, coll)?.text(key))
    }
}

impl DropFields for Vaults {
    fn holds(&self, class: u32, coll: u32) -> bool {
        self.0.keys_of(class).contains(&coll)
    }

    fn reference(&self, class: u32, coll: u32, key: u32) -> Result<u32> {
        Vaults::reference(self, class, coll, key)
    }

    fn text(&self, class: u32, coll: u32, key: u32) -> Result<Option<String>> {
        Vaults::text(self, class, coll, key)
    }
}

pub fn drop_helicopter(big_root: &Path, ui_drop: &str) -> Result<HeliChoice> {
    helicopter_of(big_root, DropRef::named(ui_drop), ui_drop)
}

pub fn helicopter_of(big_root: &Path, drop: DropRef, name: &str) -> Result<HeliChoice> {
    choice(&Vaults::load(big_root)?, drop).with_context(|| format!("ui_drop {name}"))
}

pub fn default_helicopter(big_root: &Path) -> Result<HeliChoice> {
    helicopter(&Vaults::load(big_root)?, DEFAULT_HELICOPTER, HeliSource::Default, 0, 0)
}

pub fn survey(big_root: &Path) -> Result<Vec<(u32, Result<HeliChoice>)>> {
    let v = Vaults::load(big_root)?;
    let keys = v.0.keys_of(CLASS_UI_DROP);
    Ok(keys.into_iter().map(|k| (k, choice(&v, DropRef::Vault(k)))).collect())
}

pub struct QuickSelectRow {
    pub ge_drop: u32,
    pub quick: Result<HeliChoice>,
    pub drops: Vec<(u32, Result<HeliChoice>)>,
}

pub fn quick_select_survey(big_root: &Path) -> Result<Vec<QuickSelectRow>> {
    let v = Vaults::load(big_root)?;
    let mut drops: HashMap<u32, Vec<(u32, Result<HeliChoice>)>> = HashMap::new();
    for k in v.0.keys_of(CLASS_UI_DROP) {
        let ge_drop = v.reference(CLASS_UI_DROP, k, FIELD_UI_DROP_GE_DROP)?;
        drops.entry(ge_drop).or_default().push((k, choice(&v, DropRef::Vault(k))));
    }
    let rows = v.0.keys_of(CLASS_GE_DROP).into_iter().map(|ge_drop| QuickSelectRow {
        ge_drop,
        quick: choice(&v, DropRef::QuickSelect { ge_drop }),
        drops: drops.remove(&ge_drop).unwrap_or_default(),
    });
    Ok(rows.collect())
}

pub fn drop_range(big_root: &Path, ui_drop: &str) -> Result<(u32, u32)> {
    peak_range(&Vaults::load(big_root)?, DropRef::named(ui_drop)).with_context(|| format!("ui_drop {ui_drop}"))
}

fn peak_range(v: &impl DropFields, drop: DropRef) -> Result<(u32, u32)> {
    let mut peak = drop.peak(v)?;
    if peak == 0 {
        let ge_drop = match drop {
            DropRef::Vault(key) => v.reference(CLASS_UI_DROP, key, FIELD_UI_DROP_GE_DROP)?,
            DropRef::QuickSelect { ge_drop } | DropRef::Generated { ge_drop, .. } => ge_drop,
        };
        let name = v
            .text(CLASS_GE_DROP, ge_drop, FIELD_GE_DROP_PEAK)?
            .with_context(|| format!("ge_drop {ge_drop:08x} names no peak"))?;
        peak = fnv1(name.as_bytes());
    }
    let range = if v.holds(CLASS_PEAK, peak) { v.reference(CLASS_PEAK, peak, FIELD_PEAK_RANGE)? } else { 0 };
    Ok((peak, range))
}

fn choice(v: &impl DropFields, drop: DropRef) -> Result<HeliChoice> {
    let own = drop.helicopter(v)?;
    let (peak, range) = peak_range(v, drop)?;
    let (key, source) = if own != 0 {
        (own, HeliSource::Drop)
    } else {
        let r = if v.holds(CLASS_RANGE, range) { v.reference(CLASS_RANGE, range, FIELD_RANGE_HELICOPTER)? } else { 0 };
        if r != 0 { (r, HeliSource::Range) } else { (DEFAULT_HELICOPTER, HeliSource::Default) }
    };
    helicopter(v, key, source, peak, range)
}

fn helicopter(v: &impl DropFields, key: u32, source: HeliSource, peak: u32, range: u32) -> Result<HeliChoice> {
    let gameobject = v.reference(CLASS_HELICOPTER, key, FIELD_HELI_GAMEOBJECT)?;
    anyhow::ensure!(gameobject != 0, "helicopter {key:08x} has no game object");
    Ok(HeliChoice {
        key,
        source,
        peak,
        range,
        name: v.text(CLASS_HELICOPTER, key, FIELD_HELI_NAME)?.unwrap_or_default(),
        display: v.text(CLASS_HELICOPTER, key, FIELD_HELI_DISPLAY)?.unwrap_or_default(),
        gameobject,
    })
}

#[derive(Clone, Debug)]
pub struct HeliPart {
    pub mesh_name: String,
    pub mesh: ObjectMesh,
    pub skin: Option<Skin>,
    pub material: Material,
}

#[derive(Clone, Debug)]
pub struct HeliModel {
    pub lod_thresholds: Vec<f32>,
    pub rig: SceneGraph,
    pub bind: Vec<Srt>,
    pub lod_parts: Vec<Vec<HeliPart>>,
    pub model_box: Option<([f32; 3], [f32; 3])>,
    pub problems: Vec<String>,
}

impl HeliModel {
    pub fn parts(&self) -> &[HeliPart] {
        self.lod_parts.first().map_or(&[], Vec::as_slice)
    }
}

pub fn load_model(big_root: &Path, track: &str, key: u32) -> Result<HeliModel> {
    load_model_in(big_root, Some(track), key)
}

pub fn load_model_in(big_root: &Path, track: Option<&str>, key: u32) -> Result<HeliModel> {
    let (lod_thresholds, models) = with_level_db(big_root, track, |db| {
        let mut thresholds = Vec::new();
        let mut models = Vec::new();
        for f in db.fields(CLASS_GAMEOBJECT, key)? {
            match f.key {
                FIELD_LOD_THRESHOLDS => {
                    let vs: Vec<&Value> = match &f.data {
                        FieldData::Array(vs) => vs.iter().collect(),
                        FieldData::Single(v) => vec![v],
                    };
                    thresholds =
                        vs.into_iter().filter_map(|v| if let Value::Float(x) = v { Some(*x) } else { None }).collect();
                }
                FIELD_MODELS => {
                    for m in refs(&f.data).into_iter().filter(|r| r.collection != 0) {
                        models.push(part_refs(db, m.class, m.collection)?);
                    }
                }
                _ => {}
            }
        }
        if models.is_empty() {
            bail!("game object {key:08x} has no model");
        }
        Ok((thresholds, models))
    })?;
    let mut problems = Vec::new();
    let mut loaded_lods = Vec::new();
    let mut rig: Option<SceneGraph> = None;
    for (lod, refs) in models.into_iter().enumerate() {
        let mut loaded = Vec::new();
        for p in refs {
            let read = || -> Result<(ObjectMesh, CrsfFile)> {
                let crsf_rel = p.crsf.as_deref().context("no FileRef (.crsf)")?;
                let mesh = crate::content::models::rider_mesh(big_root, &p.geom)?;
                let crsf = asset_file(big_root, crsf_rel).with_context(|| format!("{crsf_rel} not found"))?;
                let file =
                    CrsfFile::parse(&std::fs::read(&crsf).with_context(|| format!("reading {}", crsf.display()))?)
                        .with_context(|| format!("parsing {}", crsf.display()))?;
                Ok((mesh, file))
            };
            match read() {
                Ok((mesh, file)) => {
                    if let Some(scene) = &file.scene {
                        let joints = |g: &SceneGraph| -> Vec<(String, Option<String>)> {
                            g.nodes
                                .iter()
                                .filter(|n| matches!(n.kind, ssx_formats::crsf::NodeKind::Joint(_)))
                                .map(|n| (n.name.clone(), n.parent.map(|q| g.nodes[q].name.clone())))
                                .collect()
                        };
                        match &rig {
                            None => rig = Some(scene.clone()),
                            Some(r) if joints(r) != joints(scene) => {
                                problems
                                    .push(format!("LOD {lod} {}: its skeleton differs from the first part's", p.name));
                            }
                            Some(_) => {}
                        }
                    }
                    loaded.push((p, mesh, file));
                }
                Err(e) => problems.push(format!("LOD {lod} {}: {e:#}", p.name)),
            }
        }
        loaded_lods.push(loaded);
    }
    let rig = rig.context("no helicopter part has a scene graph")?;
    let mut face_offsets = HashMap::new();
    for (_, _, file) in loaded_lods.first().into_iter().flatten() {
        for o in file.face_offsets.iter().flatten() {
            face_offsets.insert(o.joint.clone(), o.translate);
        }
    }
    let bind = bind_pose(&rig, &face_offsets);
    let mut lod_parts = Vec::new();
    for (lod, loaded) in loaded_lods.into_iter().enumerate() {
        let mut parts = Vec::new();
        for (p, mesh, file) in loaded {
            let skin = if file.weights.is_some() {
                match skin_of(&file, &rig, mesh.positions.len()) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        problems.push(format!("LOD {lod} {}: {e:#}", p.name));
                        continue;
                    }
                }
            } else {
                None
            };
            parts.push(HeliPart { mesh_name: p.name, mesh, skin, material: p.material });
        }
        if parts.is_empty() {
            problems.push(format!("LOD {lod}: no part loaded"));
        }
        lod_parts.push(parts);
    }
    if lod_parts.first().is_none_or(Vec::is_empty) {
        bail!("game object {key:08x}: no LOD-0 part loaded ({})", problems.join("; "));
    }
    let model_box = lod_parts.first().into_iter().flatten().filter_map(|p| p.mesh.bounds).reduce(|(lo, hi), (l, h)| {
        (std::array::from_fn(|i| lo[i].min(l[i])), std::array::from_fn(|i| hi[i].max(h[i])))
    });
    Ok(HeliModel { lod_thresholds, rig, bind, lod_parts, model_box, problems })
}
