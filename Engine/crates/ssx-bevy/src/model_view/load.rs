use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use bevy::math::Vec3;
use bevy::prelude::Transform;
use ssx_assets::anim_db::AssetDb;
use ssx_assets::career::CareerDb;
use ssx_assets::character::Srt;
use ssx_assets::content::GameContent;
use ssx_assets::content::resolve::{MaterialUse, ModelUse};
use ssx_assets::rig_anim::{RIG_BUNDLE, RigClip, load_clips_db};
use ssx_content::object::ObjectLods;
use ssx_content::{BASE_NAMESPACE, ContentId, Layer, LoadError, Source, material};
use ssx_formats::crsf::SceneGraph;

use super::caps::SubjectCost;
use super::light::LightSet;
use super::spec::{Subject, ViewSpec};
use crate::render::objects::{LoadedPart, gltf_default, load_part, part_from_mesh};
use crate::rider::skin::{SkinnedPart, load_parts};

pub(super) type CareerCache = Arc<Mutex<Option<CareerRead>>>;

pub(super) struct CareerRead {
    root: PathBuf,
    generation: u64,
    db: Result<Arc<CareerDb>, String>,
}

pub(super) struct Rig {
    pub graph: SceneGraph,
    pub bind: Vec<Srt>,
    pub pass: Option<super::rig_pass::RigPass>,
}

pub(super) struct Loaded {
    pub rig: Option<Rig>,
    pub skinned: Vec<SkinnedPart>,
    pub statics: Vec<LoadedPart>,
    pub clip: Option<RigClip>,
    pub light: LightSet,
    pub place: Transform,
    pub bounds: (Vec3, Vec3),
    pub cost: SubjectCost,
    pub notes: Vec<String>,
    pub seconds: f64,
    pub reads: ssx_content::reads::Reads,
}

fn career(big_root: &Path, cache: &CareerCache) -> Result<Arc<CareerDb>, String> {
    for kind in ssx_assets::content::characters::RIDER_KINDS {
        ssx_content::reads::note_kind(kind);
    }
    ssx_content::reads::paused(|| career_read(big_root, cache))
}

fn career_read(big_root: &Path, cache: &CareerCache) -> Result<Arc<CareerDb>, String> {
    let generation = GameContent::of(big_root).generation();
    let mut c = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(read) = c.as_ref().filter(|r| r.root == big_root && r.generation == generation) {
        return read.db.clone();
    }
    let db = CareerDb::load(big_root).map(Arc::new).map_err(|e| format!("the career's records: {e:#}"));
    *c = Some(CareerRead { root: big_root.to_path_buf(), generation, db: db.clone() });
    db
}

pub(super) fn load(big_root: &Path, cache: &CareerCache, spec: &ViewSpec) -> Result<Loaded, String> {
    note_named(spec);
    let light = super::light::load(big_root, spec.lighting.as_ref())?;
    let mut notes = Vec::new();
    let parts = subject_parts(big_root, cache, &spec.subject, 0, &mut notes)?;
    let clip = match (&spec.clip, &parts.0) {
        (Some(c), Some(r)) => Some(clip(big_root, &r.graph, &c.clip)?),
        _ => None,
    };
    assemble(parts, clip, light, Transform::default(), notes)
}

pub(super) fn load_preview(
    big_root: &Path,
    cache: &CareerCache,
    p: &super::preview::PreviewSpec,
) -> Result<Loaded, String> {
    use super::preview::{PreviewDraw, PreviewLight};
    let light = match &p.light {
        PreviewLight::Preset(id) => super::light::load(big_root, id.as_ref())?,
        PreviewLight::Studio => super::light::load_studio(big_root)?,
    };
    let mut notes = Vec::new();
    let (parts, place) = match &p.draw {
        PreviewDraw::Subject(subject) => {
            (subject_parts(big_root, cache, subject, p.lod, &mut notes)?, Transform::default())
        }
        PreviewDraw::MapProp { map, node } => {
            let (statics, place) = super::preview::map_prop(big_root, map, node, p.lod, &mut notes)?;
            ((None, Vec::new(), statics), place)
        }
    };
    assemble(parts, None, light, place, notes)
}

fn subject_parts(
    big_root: &Path,
    cache: &CareerCache,
    subject: &Subject,
    lod: usize,
    notes: &mut Vec<String>,
) -> Result<Parts, String> {
    Ok(match subject {
        Subject::Rider { rider, items } => {
            let outfit = super::dress::outfit(big_root, &*career(big_root, cache)?, rider, items)?;
            rigged(big_root, outfit, lod, notes)?
        }
        Subject::Item { item, rider } => {
            let outfit = super::dress::item_alone(big_root, &*career(big_root, cache)?, item, rider.as_ref())?;
            rigged(big_root, outfit, lod, notes)?
        }
        Subject::Model { model, material } => {
            (None, Vec::new(), model_parts(big_root, model, material.as_ref(), lod, notes)?)
        }
        Subject::Object { object } => (None, Vec::new(), object_parts(big_root, object, lod, notes)?),
        Subject::Look { look, rider } => {
            let outfit = super::dress::look_alone(big_root, &*career(big_root, cache)?, *look, rider.as_ref())?;
            rigged(big_root, outfit, lod, notes)?
        }
    })
}

fn assemble(
    (rig, skinned, statics): Parts,
    clip: Option<RigClip>,
    light: LightSet,
    place: Transform,
    mut notes: Vec<String>,
) -> Result<Loaded, String> {
    let parts = skinned.iter().map(SkinnedPart::part).chain(&statics);
    let (mut lo, mut hi, mut cost) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN), SubjectCost::default());
    for p in parts {
        (lo, hi) = (lo.min(p.bounds.0), hi.max(p.bounds.1));
        let c = p.cost();
        cost =
            cost.plus(SubjectCost { triangles: c.triangles, mesh_bytes: c.mesh_bytes, texture_bytes: c.image_bytes });
        notes.extend(p.problems.iter().cloned());
    }
    let masks: u64 = skinned.iter().map(SkinnedPart::look_mask_bytes).sum();
    cost = cost.plus(SubjectCost { texture_bytes: masks, ..SubjectCost::default() });
    if skinned.is_empty() && statics.is_empty() {
        return Err(format!("the subject has no part to draw ({})", notes.join("; ")));
    }
    if !(lo.is_finite() && hi.is_finite() && lo.cmple(hi).all()) {
        return Err("the subject's parts have no finite bounds".into());
    }
    let (lo, hi) = placed_bounds((lo, hi), &place);
    if !(lo.is_finite() && hi.is_finite()) {
        return Err("the subject's parts have no finite bounds as placed".into());
    }
    if let Some(why) = cost.over() {
        return Err(why);
    }
    let reads = ssx_content::reads::Reads::default();
    Ok(Loaded { rig, skinned, statics, clip, light, place, bounds: (lo, hi), cost, notes, seconds: 0.0, reads })
}

fn placed_bounds((lo, hi): (Vec3, Vec3), place: &Transform) -> (Vec3, Vec3) {
    if *place == Transform::default() {
        return (lo, hi);
    }
    let corners = (0..8).map(|k| {
        let pick = |bit: usize, a: f32, b: f32| if k & bit == 0 { a } else { b };
        place.transform_point(Vec3::new(pick(1, lo.x, hi.x), pick(2, lo.y, hi.y), pick(4, lo.z, hi.z)))
    });
    corners.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), c| (a.min(c), b.max(c)))
}

fn note_named(spec: &ViewSpec) {
    use ssx_content::live::view::Worn;
    let note = ssx_content::reads::note;
    let worn = |w: &Worn| {
        if let Worn::Content(id) = w {
            note(id);
        }
    };
    match &spec.subject {
        Subject::Rider { rider, items } => {
            note(rider);
            items.iter().for_each(worn);
        }
        Subject::Item { item, rider } => {
            worn(item);
            rider.iter().for_each(note);
        }
        Subject::Model { model, material } => {
            note(model);
            material.iter().for_each(note);
        }
        Subject::Object { object } => note(object),
        Subject::Look { rider, .. } => rider.iter().for_each(note),
    }
    spec.clip.iter().for_each(|c| note(&c.clip));
    spec.lighting.iter().for_each(note);
}

type Parts = (Option<Rig>, Vec<SkinnedPart>, Vec<LoadedPart>);

fn rigged(big_root: &Path, outfit: super::dress::Outfit, lod: usize, notes: &mut Vec<String>) -> Result<Parts, String> {
    notes.extend(outfit.notes);
    let mut character =
        ssx_assets::content::characters::dress::dress_lod(big_root, None, &outfit.request, &outfit.loadout, lod)
            .map_err(|e| format!("{}: {e:#}", outfit.request.id))?;
    if let Some(keep) = &outfit.keep_slots {
        character.parts.retain(|p| keep.contains(&p.slot));
        if character.parts.is_empty() {
            return Err(format!("{} wears no part of the item's slots {keep:?}", outfit.request.id));
        }
    }
    if character.parts.is_empty() {
        return Err(format!("{}: no part loaded ({})", outfit.request.id, character.problems.join("; ")));
    }
    let id = outfit.request.id.clone();
    let (graph, bind, _) =
        ssx_assets::anim_rigops::extend_character_rig(big_root, &character.rig, &character.bind_pose())
            .map_err(|e| format!("{id}: its rig: {e:#}"))?;
    notes.extend(character.problems.iter().cloned());
    let (parts, _lights) = load_parts(big_root, character, &graph, notes);
    let pass = match super::rig_pass::RigPass::load(big_root, &graph, &bind, &outfit.request.stand_in, notes) {
        Ok(p) => Some(p),
        Err(e) => {
            notes.push(format!("rigamate not loaded: {e}"));
            None
        }
    };
    Ok((Some(Rig { graph, bind, pass }), parts, Vec::new()))
}

pub(crate) fn clip(big_root: &Path, rig: &SceneGraph, id: &ContentId) -> Result<RigClip, String> {
    if id.namespace() != BASE_NAMESPACE {
        return Err(format!("{id}: a package's clip plays in place of a disc clip; name the disc's id"));
    }
    let anims = GameContent::of(big_root).disc_anims().ok_or("the disc's animation clips are not indexed")?;
    let c = anims.clips.get(id).ok_or_else(|| format!("{id}: no such clip"))?;
    if let Some(why) = c.not_offered() {
        return Err(why);
    }
    let bundle = format!("{}.cba", c.bundle);
    let bundles: Vec<&str> = if bundle == RIG_BUNDLE { vec![RIG_BUNDLE] } else { vec![RIG_BUNDLE, &bundle] };
    let db = AssetDb::load(big_root, &bundles).map_err(|e| format!("{id}: {e:#}"))?;
    let (mut clips, _, problems) =
        load_clips_db(&db, rig, &[(c.guid, id.path().to_string())]).map_err(|e| format!("{id}: {e:#}"))?;
    if clips.is_empty() {
        return Err(format!("{id}: not bound ({})", problems.join("; ")));
    }
    Ok(clips.swap_remove(0))
}

fn model_parts(
    big_root: &Path,
    model: &ContentId,
    bound: Option<&ContentId>,
    lod: usize,
    notes: &mut Vec<String>,
) -> Result<Vec<LoadedPart>, String> {
    let content = GameContent::of(big_root);
    let found = content.model(model, ModelUse::Static).map_err(|e| e.to_string())?;
    let def = match bound {
        Some(id) => Some(disc_or(content.material(id, MaterialUse::Objects).map(|f| f.value), &content, id)?),
        None if found.layer == Layer::Base => {
            return Err(format!("{model} is a disc model without a material of its own: name one"));
        }
        None => None,
    };
    let lod = lod_of(model, &found.value.lods, lod)?;
    let mut out = Vec::new();
    for (p, part) in lod.parts.iter().enumerate() {
        let label = format!("{model} part {p}");
        let def = match &def {
            Some(d) => (**d).clone(),
            None => {
                gltf_material(model, part.material.and_then(|s| found.value.materials.get(s)), part.material, notes)
            }
        };
        out.push(part_from_mesh(big_root, (*part.mesh).clone(), &label, &def).map_err(|e| format!("{label}: {e:#}"))?);
    }
    Ok(out)
}

pub(super) fn object_parts(
    big_root: &Path,
    id: &ContentId,
    lod: usize,
    notes: &mut Vec<String>,
) -> Result<Vec<LoadedPart>, String> {
    let content = GameContent::of(big_root);
    let def = disc_or(content.map_object_def(id).map(|f| f.value), &content, id)?;
    let (model, materials, fallback) = match &def.lods {
        ObjectLods::Model { model, materials, material } => (model, materials, material),
        ObjectLods::None => {
            notes.push(format!("{id}: its object.toml names no model: nothing to show"));
            return Ok(Vec::new());
        }
        ObjectLods::Records(_) => {
            let object = content.disc_game_object(id).map_err(|e| format!("{e:#}"))?;
            if lod >= object.lods.len().max(1) {
                return Err(format!("{id} has {} LODs; LOD {lod} was asked", object.lods.len()));
            }
            let mut out = Vec::new();
            for m in object.lods.get(lod).map(Vec::as_slice).unwrap_or_default() {
                let Some(mid) = ssx_assets::content::models::model_id(&m.geometry).filter(|i| content.has(i)) else {
                    notes.push(format!("{id}: {} is not on the disc; left out", m.geometry));
                    continue;
                };
                let def = content.material_for(&m.material, MaterialUse::Objects);
                out.push(load_part(big_root, &mid, ModelUse::Static, &def).map_err(|e| format!("{mid}: {e:#}"))?);
            }
            return Ok(out);
        }
    };
    let m = content.model(model, ModelUse::Static).map_err(|e| e.to_string())?;
    let lod = lod_of(model, &m.value.lods, lod)?;
    let mut out = Vec::new();
    for (p, part) in lod.parts.iter().enumerate() {
        let gltf = part.material.and_then(|s| m.value.materials.get(s));
        let named = gltf.and_then(|g| g.name.as_ref()).and_then(|n| materials.get(n));
        let by_id = named.or(if part.material.is_none() { fallback.as_ref() } else { None });
        let def = match by_id
            .map(|mid| (mid, disc_or(content.material(mid, MaterialUse::Objects).map(|f| f.value), &content, mid)))
        {
            Some((_, Ok(def))) => (*def).clone(),
            Some((mid, Err(e))) => {
                notes.push(format!("{id}: material {mid}: {e}; its glTF material is drawn"));
                gltf_material(model, gltf, part.material, notes)
            }
            None => gltf_material(model, gltf, part.material, notes),
        };
        let label = format!("{id} part {p}");
        out.push(part_from_mesh(big_root, (*part.mesh).clone(), &label, &def).map_err(|e| format!("{label}: {e:#}"))?);
    }
    Ok(out)
}

fn lod_of<'a, L>(model: &ContentId, lods: &'a [L], k: usize) -> Result<&'a L, String> {
    match lods.get(k) {
        Some(l) => Ok(l),
        None if lods.is_empty() => Err(format!("{model} has no LOD")),
        None => Err(format!("{model} has {} LODs; LOD {k} was asked", lods.len())),
    }
}

fn gltf_material(
    model: &ContentId,
    gltf: Option<&ssx_content::model::ModelMaterial>,
    slot: Option<usize>,
    notes: &mut Vec<String>,
) -> material::MaterialDef {
    let (def, problems) = material::from_gltf(model, &gltf.cloned().unwrap_or_else(gltf_default), slot.unwrap_or(0));
    notes.extend(problems);
    def
}

fn disc_or<T: std::any::Any + Send + Sync>(
    found: Result<Arc<T>, LoadError>,
    content: &GameContent,
    id: &ContentId,
) -> Result<Arc<T>, String> {
    match found {
        Err(LoadError::Missing(_)) if id.namespace() == BASE_NAMESPACE => {
            let records = content.disc_records().ok_or("the disc's records are not indexed")?;
            let asset = records.load(id).map_err(|e| e.to_string())?;
            asset.into_value::<T>().ok_or_else(|| format!("{id}: not a record of its kind"))
        }
        other => other.map_err(|e| e.to_string()),
    }
}
