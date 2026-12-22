use std::path::Path;

use anyhow::{Context, Result};
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::{Assets, Handle, Image, Mesh, Vec3};
use ssx_assets::content::GameContent;
use ssx_assets::content::resolve::ModelUse;
use ssx_assets::object_mesh::ObjectMesh;
use ssx_content::ContentId;
use ssx_content::material::MaterialDef;

use super::MaterialHandle;
use super::load::to_bevy_mesh;
use super::specs::{MaterialInput, MaterialSpec, prepare_materials};
use crate::render::lighting::game::GameLightAssets;
use crate::render::objects::foreground::ForegroundMaterial;
use crate::render::objects::material::ObjectMaterial;
use crate::rider::material::{CharacterMaterial, CharacterShading};

pub struct LoadedPart {
    mesh: Mesh,
    pub bounds: (Vec3, Vec3),
    images: crate::render::uploads::PartImages,
    material: MaterialSpec,
    pub problems: Vec<String>,
    /// The Custom Event Menus mod: a board's sides' corners made their own (copies of these corners, after the
    /// others): their skin's the same as these'.
    copied: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PartCost {
    pub triangles: u64,
    pub mesh_bytes: u64,
    pub image_bytes: u64,
}

pub fn load_part(big_root: &Path, id: &ContentId, use_: ModelUse, material: &MaterialDef) -> Result<LoadedPart> {
    let found = GameContent::of(big_root).model(id, use_)?;
    let (mesh, notes) = found.value.lod0_mesh().map_err(|e| anyhow::anyhow!("{id}: {e}"))?;
    let label = id.path().rsplit('/').next().unwrap_or_default().to_string();
    let mut part = part_from_mesh(big_root, mesh, &label, material)?;
    part.problems.extend(notes.into_iter().map(|n| format!("{id} from {}: {n}", found.source)));
    Ok(part)
}

pub fn part_from_mesh(big_root: &Path, mesh: ObjectMesh, label: &str, material: &MaterialDef) -> Result<LoadedPart> {
    let (lo, hi) = mesh.position_bounds().with_context(|| format!("{label} has no vertices"))?;
    let uv1 = CharacterShading::of(&material.effect).and(mesh.uv1.clone());
    let tangent_sign = mesh.tangent_signs.is_some();
    let mut mesh = to_bevy_mesh(mesh, label);
    if let Some(uv1) = uv1 {
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uv1);
    }
    // (the Custom Event Menus mod: a board's sides (its rails) marked, for a glow round them: its second UVs (which the
    // board's shading doesn't read) each corner's share of its sides; with the Enhanced Menus mod only: the mesh as
    // upstream's otherwise)
    let mut copied = Vec::new();
    if CharacterShading::of(&material.effect) == Some(CharacterShading::Board) && ssx_core::rider_showcase::enabled() {
        copied = split_board_sides(&mut mesh).unwrap_or_default();
        note_board_uvs(&mesh);
    }
    let mut problems = Vec::new();
    let (images, mut specs, _) =
        prepare_materials(big_root, &[MaterialInput { def: material, tangent_sign }], None, &mut problems)?;
    let material = specs.pop().context("no material prepared")?;
    let images = crate::render::uploads::PartImages::Built(images);
    Ok(LoadedPart { mesh, bounds: (Vec3::from_array(lo), Vec3::from_array(hi)), images, material, problems, copied })
}

impl LoadedPart {
    pub fn queue_images(&mut self, uploads: &mut crate::render::uploads::LevelUploads, images: &mut Assets<Image>) {
        self.images.queue(uploads, images);
    }

    pub fn queued_image_ids(&self) -> Vec<bevy::asset::AssetId<Image>> {
        match &self.images {
            crate::render::uploads::PartImages::Queued(handles) => handles.iter().map(|h| h.id()).collect(),
            crate::render::uploads::PartImages::Built(_) => Vec::new(),
        }
    }

    pub fn with_skin(mut self, mut joints: Vec<[u16; 4]>, mut weights: Vec<[f32; 4]>) -> Result<Self> {
        // (a board's sides' corners, copied: skinned as the corners they're copies of)
        for &i in &self.copied {
            let i = i as usize;
            if let (Some(&j), Some(&w)) = (joints.get(i), weights.get(i)) {
                joints.push(j);
                weights.push(w);
            }
        }
        self.mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(joints));
        self.mesh.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, weights);
        self.mesh.generate_skinned_mesh_bounds()?;
        Ok(self)
    }

    pub fn add(
        self,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
        light: &GameLightAssets,
        objects: &mut Assets<ObjectMaterial>,
        foreground: &mut Assets<ForegroundMaterial>,
    ) -> (Handle<Mesh>, MaterialHandle) {
        let handles = self.images.into_handles(images);
        (meshes.add(self.mesh), self.material.add(&handles, light, objects, foreground))
    }

    pub fn add_images(&mut self, images: &mut Assets<Image>) -> Vec<Handle<Image>> {
        let built = std::mem::replace(&mut self.images, crate::render::uploads::PartImages::Queued(Vec::new()));
        let handles = built.into_handles(images);
        self.images = crate::render::uploads::PartImages::Queued(handles.clone());
        handles
    }

    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    pub fn is_character(&self) -> bool {
        self.material.character.is_some()
    }

    pub fn cost(&self) -> PartCost {
        let triangles = self.mesh.indices().map_or(0, |i| i.len() / 3) as u64;
        let index_bytes = self.mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
        let mesh_bytes = (self.mesh.get_vertex_buffer_size() + index_bytes) as u64;
        let image_bytes = match &self.images {
            crate::render::uploads::PartImages::Built(built) => {
                built.iter().map(|(image, _)| image.data.as_ref().map_or(0, Vec::len) as u64).sum()
            }
            crate::render::uploads::PartImages::Queued(_) => 0,
        };
        PartCost { triangles, mesh_bytes, image_bytes }
    }

    pub fn add_character(
        self,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
        light: &GameLightAssets,
        characters: &mut Assets<CharacterMaterial>,
    ) -> (Handle<Mesh>, Handle<CharacterMaterial>) {
        let handles = self.images.into_handles(images);
        let material = self.material.character_material(&handles, light);
        (meshes.add(self.mesh), characters.add(material))
    }
}

/// A board's sides (its rails) made their own: each triangle that faces out sideways (across its thickness, the way
/// it's thinnest) given corners of its own (copies, after the others), their second UVs (which the board's shading
/// doesn't read) 1 where the others' are 0, for a glow on them alone. The corners copied (which, in order), or None if
/// the mesh couldn't be split (left as it was, nothing glowing).
fn split_board_sides(mesh: &mut Mesh) -> Option<Vec<u32>> {
    let positions: Vec<Vec3> = match mesh.attribute(Mesh::ATTRIBUTE_POSITION)? {
        VertexAttributeValues::Float32x3(p) => p.iter().map(|p| Vec3::from_array(*p)).collect(),
        _ => return None,
    };
    let mut indices: Vec<u32> = match mesh.indices()? {
        Indices::U32(i) => i.clone(),
        Indices::U16(i) => i.iter().map(|&i| u32::from(i)).collect(),
    };
    if positions.is_empty() || indices.len() < 3 {
        return None;
    }
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for &p in &positions {
        (lo, hi) = (lo.min(p), hi.max(p));
    }
    let size = hi - lo;
    let up = if size.x <= size.y && size.x <= size.z {
        Vec3::X
    } else if size.y <= size.z {
        Vec3::Y
    } else {
        Vec3::Z
    };
    // (its top and its base found as surfaces: from the triangles lying flat, out across each edge to the next while the
    // surface turns gently (its nose and tail turning up included); what's left, met only across a sharp turn, is its
    // sides (its rails, and its nose's and tail's ends). Corners at the same place (split for their pictures) are one)
    let key = |p: Vec3| (p * 4096.0).round().as_ivec3();
    let mut welded: std::collections::HashMap<bevy::prelude::IVec3, u32> = std::collections::HashMap::new();
    let place: Vec<u32> = positions
        .iter()
        .map(|&p| {
            let next = welded.len() as u32;
            *welded.entry(key(p)).or_insert(next)
        })
        .collect();
    let tris = indices.len() / 3;
    let corner = |t: usize, k: usize| indices[t * 3 + k];
    let faces: Vec<Vec3> = (0..tris)
        .map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| positions.get(corner(t, k) as usize).copied().unwrap_or(Vec3::ZERO));
            (b - a).cross(c - a).normalize_or_zero()
        })
        .collect();
    let mut by_edge: std::collections::HashMap<(u32, u32), Vec<usize>> = std::collections::HashMap::new();
    for t in 0..tris {
        for k in 0..3 {
            let (a, b) = (place[corner(t, k) as usize], place[corner(t, (k + 1) % 3) as usize]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    let mut surface = vec![false; tris];
    let mut todo: Vec<usize> = (0..tris).filter(|&t| faces[t].dot(up).abs() > 0.9).collect();
    for &t in &todo {
        surface[t] = true;
    }
    while let Some(t) = todo.pop() {
        for k in 0..3 {
            let (a, b) = (place[corner(t, k) as usize], place[corner(t, (k + 1) % 3) as usize]);
            for &o in by_edge.get(&(a.min(b), a.max(b))).map_or(&[][..], |v| v.as_slice()) {
                if !surface[o] && faces[o].dot(up).abs() > 0.5 && faces[o].dot(faces[t]) > 0.82 {
                    surface[o] = true;
                    todo.push(o);
                }
            }
        }
    }
    let n = positions.len() as u32;
    let mut copied: Vec<u32> = Vec::new();
    for (t, tri) in indices.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        if surface[t] || faces[t] == Vec3::ZERO {
            continue;
        }
        for i in tri.iter_mut() {
            copied.push(*i);
            *i = n + copied.len() as u32 - 1;
        }
    }
    if copied.is_empty() {
        return None;
    }
    // (every one of its corners' values copied for the copies; a kind not known, the mesh left as it was)
    let mut grown = Vec::new();
    for (attribute, values) in mesh.attributes() {
        let more = |v: &[[f32; 2]]| -> Vec<[f32; 2]> { copied.iter().map(|&i| v[i as usize]).collect() };
        let values = match values {
            VertexAttributeValues::Float32x2(v) => {
                VertexAttributeValues::Float32x2(v.iter().copied().chain(more(v)).collect())
            }
            VertexAttributeValues::Float32x3(v) => VertexAttributeValues::Float32x3(
                v.iter().copied().chain(copied.iter().map(|&i| v[i as usize])).collect(),
            ),
            VertexAttributeValues::Float32x4(v) => VertexAttributeValues::Float32x4(
                v.iter().copied().chain(copied.iter().map(|&i| v[i as usize])).collect(),
            ),
            _ => return None,
        };
        grown.push((*attribute, values));
    }
    for (attribute, values) in grown {
        mesh.insert_attribute(attribute, values);
    }
    // (its sides' share: 0 on the corners it had, 1 on the copies)
    let sides: Vec<[f32; 2]> = (0..n + copied.len() as u32).map(|i| [if i < n { 0.0 } else { 1.0 }, 0.0]).collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, sides);
    mesh.insert_indices(Indices::U32(indices));
    Some(copied)
}

/// The Custom Event Menus mod: a board's triangles where its picture goes on it (their corners' places in its picture,
/// 0 to 1), as the first board loaded has them: the custom boards' layout template drawn from them.
pub static BOARD_UVS: std::sync::Mutex<Vec<[[f32; 2]; 3]>> = std::sync::Mutex::new(Vec::new());

fn note_board_uvs(mesh: &Mesh) {
    let Ok(mut kept) = BOARD_UVS.lock() else { return };
    if !kept.is_empty() {
        return;
    }
    let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else { return };
    let indices: Vec<u32> = match mesh.indices() {
        Some(Indices::U32(i)) => i.clone(),
        Some(Indices::U16(i)) => i.iter().map(|&i| u32::from(i)).collect(),
        None => return,
    };
    *kept = indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| Some([*uv.get(t[0] as usize)?, *uv.get(t[1] as usize)?, *uv.get(t[2] as usize)?]))
        .collect();
}
