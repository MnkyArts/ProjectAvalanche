use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::mesh::MeshTag;
use bevy::prelude::*;
use bevy::render::batching::NoAutomaticBatching;
use bevy::render::storage::ShaderBuffer;
use ssx_assets::track_objects::Placement;

use super::load::{ModelClass, ObjectLod};
use super::{LoadedObjects, MaterialHandle, PendingObjects, ReloadedObjects};
use crate::render::lighting::game::GameLightAssets;
use crate::render::objects::foreground::ForegroundMaterial;
use crate::render::objects::material::{ObjectMaterial, PLACEMENT_BUFFER, placement_bytes};

const VIEW_SIZE_CULL: f32 = 0.002;

const FADE_SLOPE: f32 = 50.0;

#[derive(Resource)]
pub struct ObjectLods {
    pub(super) objects: Vec<ObjectLod>,
    pub(super) slots: Vec<PlacementSlot>,
    pub(super) buffer: Vec<[f32; 2]>,
    opaque: Vec<Option<Handle<ObjectMaterial>>>,
    low: Vec<Option<Handle<ObjectMaterial>>>,
    blend: Vec<Option<Handle<ObjectMaterial>>>,
    logged: (Vec<usize>, f32),
    by_position: std::collections::HashMap<[u32; 3], Vec<usize>>,
    source: (std::path::PathBuf, super::ObjectsSource),
    pub(super) names: Vec<super::load::ObjectName>,
    pub(super) scripted: super::placed::ScriptedRegion,
    pub(super) props: super::placed::ScriptedRegion,
    pub(super) looks: std::collections::HashMap<usize, super::placed::Look>,
}

impl ObjectLods {
    pub fn source(&self) -> &(std::path::PathBuf, super::ObjectsSource) {
        &self.source
    }
}

pub(super) struct PlacementSlot {
    pub(super) centre: Vec3,
    pub(super) radius: f32,
    pub(super) object: usize,
    pub(super) placement: Placement,
    pub(super) current: Transform,
    pub(super) entities: Vec<Vec<(Entity, usize)>>,
    pub(super) state: Option<(usize, Draw)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Draw {
    Base,
    LowLod,
    Fading,
}

const SPLIT_DEPTH: f32 = 400.0;

pub(super) fn placement_bounds(lod: &ObjectLod, p: &Placement) -> (Vec3, f32) {
    transform_bounds(lod, &placement_transform(p))
}

pub(super) fn transform_bounds(lod: &ObjectLod, t: &Transform) -> (Vec3, f32) {
    let (centre, half) = transform_box(lod, t);
    (centre, half.length())
}

pub(super) fn transform_box(lod: &ObjectLod, t: &Transform) -> (Vec3, Vec3) {
    let centre = t.translation + t.rotation * (t.scale * lod.centre);
    let r = Mat3::from_quat(t.rotation);
    let e = t.scale * lod.half;
    (centre, r.x_axis.abs() * e.x + r.y_axis.abs() * e.y + r.z_axis.abs() * e.z)
}

pub(super) fn follow_bodies(
    ride: Option<Res<crate::ride::Ride>>,
    lods: Option<ResMut<ObjectLods>>,
    mut transforms: Query<&mut Transform>,
) {
    let (Some(ride), Some(mut lods)) = (ride, lods) else { return };
    let Some(c) = ride.session.controllers.as_ref() else { return };
    let lods = &mut *lods;
    for e in c.entities.iter().filter(|e| e.body.is_some()) {
        let Some(slots) = lods.by_position.get(&e.placement_position.to_array().map(f32::to_bits)) else { continue };
        for &i in slots {
            let slot = &mut lods.slots[i];
            if slot.current.translation == e.position && slot.current.rotation == e.rotation {
                continue;
            }
            slot.current = Transform { translation: e.position, rotation: e.rotation, scale: slot.current.scale };
            (slot.centre, slot.radius) = transform_bounds(&lods.objects[slot.object], &slot.current);
            for &(entity, _) in slot.entities.iter().flatten() {
                if let Ok(mut t) = transforms.get_mut(entity) {
                    *t = slot.current;
                }
            }
        }
    }
}

pub fn placement_transform(p: &Placement) -> Transform {
    let [x, y, z, w] = p.rotation;
    Transform {
        translation: Vec3::from_array(p.position),
        rotation: Quat::from_xyzw(x, y, z, w),
        scale: Vec3::from_array(p.scale),
    }
}

// PORT(choice): Bevy draws a bin's entities in the order they entered it (an IndexMap; a removal swaps the last one
// in), so two coincident placements of one mesh show the one the ride's history put last; the last of each group is
// spawned with NoAutomaticBatching and drawn unbatched, after the phase's batched meshes, which gives the game's
// pixels for the group whatever order the others are in. A group: one object, positions within 1 mm, scales within
// 1e-4, unit quaternions within 1e-4 (either sign); the console's draw lists need no such grouping.
pub(super) fn drawn_last(placements: &[(usize, Placement)]) -> Vec<bool> {
    const POSITION: f32 = 1e-3;
    const SCALE: f32 = 1e-4;
    const ROTATION: f32 = 1e-4;
    let near = |a: &[f32], b: &[f32], d: f32| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= d);
    let coincident = |a: &Placement, b: &Placement| {
        let flipped = b.rotation.map(|v| -v);
        near(&a.position, &b.position, POSITION)
            && near(&a.scale, &b.scale, SCALE)
            && (near(&a.rotation, &b.rotation, ROTATION) || near(&a.rotation, &flipped, ROTATION))
    };
    let mut order: Vec<usize> = (0..placements.len()).collect();
    order.sort_by(|&i, &j| {
        let (a, b) = (&placements[i], &placements[j]);
        a.0.cmp(&b.0).then(a.1.position[0].total_cmp(&b.1.position[0]))
    });
    let (mut earlier, mut later) = (vec![false; placements.len()], vec![false; placements.len()]);
    for (k, &i) in order.iter().enumerate() {
        for &j in &order[k + 1..] {
            let (a, b) = (&placements[i], &placements[j]);
            if b.0 != a.0 || b.1.position[0] - a.1.position[0] > POSITION {
                break;
            }
            if coincident(&a.1, &b.1) {
                let (first, second) = if i < j { (i, j) } else { (j, i) };
                later[first] = true;
                earlier[second] = true;
            }
        }
    }
    earlier.iter().zip(&later).map(|(&e, &l)| e && !l).collect()
}

#[derive(SystemParam)]
pub(super) struct SpawnAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<ObjectMaterial>>,
    foreground_materials: ResMut<'w, Assets<ForegroundMaterial>>,
    images: ResMut<'w, Assets<Image>>,
    buffers: ResMut<'w, Assets<ShaderBuffer>>,
    light: Res<'w, GameLightAssets>,
    post: Option<Res<'w, crate::render::post::PostSettings>>,
    uploads: Option<ResMut<'w, crate::render::uploads::LevelUploads>>,
    reserve: Option<Res<'w, super::placed::ScriptModelReserve>>,
    prop_reserve: Option<Res<'w, super::placed::PropModelReserve>>,
}

pub(super) fn spawn_objects(mut commands: Commands, mut pending: ResMut<PendingObjects>, assets: SpawnAssets) {
    let Some(loaded) = pending.0.take() else { return };
    spawn(&mut commands, loaded, assets);
    commands.remove_resource::<PendingObjects>();
}

pub(super) fn respawn_objects(
    mut commands: Commands,
    mut reloaded: ResMut<ReloadedObjects>,
    old: Option<Res<ObjectLods>>,
    assets: SpawnAssets,
) {
    let Some(loaded) = reloaded.0.take() else { return };
    let scripted = old.iter().flat_map(|o| o.scripted.models.iter().flatten().map(|m| &m.slot));
    for slot in old.iter().flat_map(|o| &o.slots).chain(scripted) {
        for &(entity, _) in slot.entities.iter().flatten() {
            commands.entity(entity).despawn();
        }
    }
    spawn(&mut commands, loaded, assets);
    commands.remove_resource::<ReloadedObjects>();
}

fn spawn(commands: &mut Commands, mut loaded: LoadedObjects, mut a: SpawnAssets) {
    let source = loaded.source.clone();
    let stats = &loaded.stats;
    info!(
        "Loaded track objects in {:.2}s: {} of {} game objects drawn, {} placements -> {} entities (all LODs), \
         {} meshes, {} materials, {} textures",
        stats.load_secs,
        stats.objects_drawn,
        stats.objects,
        stats.placements,
        stats.entities,
        stats.meshes,
        stats.materials,
        stats.textures,
    );
    for problem in &stats.problems {
        warn!("{problem}");
    }
    if let Some(d) = &stats.decision {
        info!("track objects: {d}");
    }
    for p in &stats.package_objects {
        info!("track objects: drawn from a package: {p}");
    }
    let names = std::mem::take(&mut loaded.names);
    let h = make_handles(&mut loaded, &mut a);
    let (material_handles, opaque, low, blend, mesh_handles) = (h.materials, h.opaque, h.low, h.blend, h.meshes);
    let mut buffer = vec![[1.0, 1.0]];
    let mut slots = Vec::with_capacity(loaded.placements.len());
    let last = drawn_last(&loaded.placements);
    for ((object, placement), &last) in loaded.placements.iter().zip(&last) {
        let lods = &loaded.parts[*object];
        if lods.iter().all(Vec::is_empty) {
            continue;
        }
        let transform = placement_transform(placement);
        let slot = buffer.len();
        buffer.push([placement.unk[2].max(0.0), 1.0]);
        let tag = MeshTag::new(slot as u32);
        let parts = Parts { meshes: &mesh_handles, materials: &material_handles };
        let entities = spawn_entities(commands, lods, &parts, transform, tag, last);
        let (centre, radius) = placement_bounds(&loaded.lods[*object], placement);
        slots.push(PlacementSlot {
            centre,
            radius,
            object: *object,
            placement: *placement,
            current: transform,
            entities,
            state: None,
        });
    }
    info!("object placements drawn last (coincident with earlier ones): {}", last.iter().filter(|&&l| l).count());
    let pairs: std::collections::BTreeSet<(usize, usize)> =
        loaded.parts.iter().flatten().flatten().map(|&(mesh, material)| (mesh, material)).collect();
    let warm = super::warm_up::spawn(
        commands,
        pairs.into_iter().map(|(mesh, m)| {
            (mesh_handles[mesh].1.clone(), material_handles[m].clone(), [low[m].clone(), blend[m].clone()])
        }),
    );
    info!("object pipelines warmed up by {warm} draws of {} meshes", mesh_handles.len());
    let mut by_position: std::collections::HashMap<[u32; 3], Vec<usize>> = std::collections::HashMap::new();
    for (i, slot) in slots.iter().enumerate() {
        by_position.entry(slot.placement.position.map(f32::to_bits)).or_default().push(i);
    }
    let scripted = super::placed::ScriptedRegion::new(buffer.len(), a.reserve.as_ref().map_or(0, |r| r.0));
    buffer.resize(buffer.len() + scripted.models.len(), [1.0, 1.0]);
    let props = super::placed::ScriptedRegion::new(buffer.len(), a.prop_reserve.as_ref().map_or(0, |r| r.0));
    buffer.resize(buffer.len() + props.models.len(), [1.0, 1.0]);
    let data = ShaderBuffer::new(placement_bytes(&buffer), RenderAssetUsages::default());
    if let Err(e) = a.buffers.insert(PLACEMENT_BUFFER.id(), data) {
        error!("placement buffer: {e}");
    }
    let logged = (Vec::new(), f32::NEG_INFINITY);
    let classes = [ModelClass::Prelight, ModelClass::Forward, ModelClass::Translucent, ModelClass::Empty]
        .map(|c| slots.iter().filter(|s| loaded.lods[s.object].class == c).count());
    info!(
        "object placements by instance bucket: prelight {}, forward {}, translucent {}, empty (not drawn) {}",
        classes[0], classes[1], classes[2], classes[3]
    );
    commands.insert_resource(ObjectLods {
        objects: loaded.lods,
        slots,
        buffer,
        opaque,
        low,
        blend,
        logged,
        by_position,
        source,
        names,
        scripted,
        props,
        looks: Default::default(),
    });
}

pub(super) struct Handles {
    pub(super) materials: Vec<MaterialHandle>,
    pub(super) opaque: Vec<Option<Handle<ObjectMaterial>>>,
    pub(super) low: Vec<Option<Handle<ObjectMaterial>>>,
    pub(super) blend: Vec<Option<Handle<ObjectMaterial>>>,
    pub(super) meshes: Vec<(Name, Handle<Mesh>)>,
}

pub(super) fn make_handles(loaded: &mut LoadedObjects, a: &mut SpawnAssets) -> Handles {
    let images = std::mem::replace(&mut loaded.images, crate::render::uploads::PartImages::Built(Vec::new()));
    let image_handles: Vec<Handle<Image>> = images.into_handles(&mut a.images);
    let materials: Vec<MaterialHandle> = loaded
        .materials
        .iter()
        .map(|m| m.add(&image_handles, &a.light, &mut a.materials, &mut a.foreground_materials))
        .collect();
    let blend = loaded
        .materials
        .iter()
        .map(|m| m.add_low(&image_handles, &a.light, &mut a.materials, true, a.post.is_some()))
        .collect();
    let low =
        loaded.materials.iter().map(|m| m.add_low(&image_handles, &a.light, &mut a.materials, false, false)).collect();
    let opaque =
        materials.iter().map(|h| if let MaterialHandle::Object(m) = h { Some(m.clone()) } else { None }).collect();
    let meshes = std::mem::take(&mut loaded.meshes)
        .into_iter()
        .map(|(label, mesh)| {
            (Name::new(label), crate::render::uploads::add_mesh(a.uploads.as_deref_mut(), &mut a.meshes, mesh))
        })
        .collect();
    Handles { materials, opaque, low, blend, meshes }
}

pub(super) struct Parts<'a> {
    pub(super) meshes: &'a [(Name, Handle<Mesh>)],
    pub(super) materials: &'a [MaterialHandle],
}

pub(super) fn spawn_entities(
    commands: &mut Commands,
    lods: &[Vec<(usize, usize)>],
    parts: &Parts<'_>,
    transform: Transform,
    tag: MeshTag,
    last: bool,
) -> Vec<Vec<(Entity, usize)>> {
    let mut entities = Vec::with_capacity(lods.len());
    for lod in lods {
        let mut lod_entities = Vec::with_capacity(lod.len());
        for &(mesh, material) in lod {
            let (name, mesh) = (parts.meshes[mesh].0.clone(), Mesh3d(parts.meshes[mesh].1.clone()));
            let id = match &parts.materials[material] {
                MaterialHandle::Object(m) => commands
                    .spawn((name, mesh, MeshMaterial3d(m.clone()), transform, tag.clone(), Visibility::Hidden))
                    .id(),
                MaterialHandle::Foreground(m) => {
                    commands.spawn((name, mesh, MeshMaterial3d(m.clone()), transform, Visibility::Hidden)).id()
                }
            };
            if last {
                commands.entity(id).insert(NoAutomaticBatching);
            }
            lod_entities.push((id, material));
        }
        entities.push(lod_entities);
    }
    entities
}

fn choose_lod(thresholds: &[f32], metric: f32, reach: f32) -> (Option<usize>, f32) {
    // PORT(choice): the view distance reaches the placed objects: the view-0 size cull (0.002), the last threshold's
    // test and the low-LOD fade take the metric scaled by V / 600 (V the slider's metres, 200–8000; exactly the game's
    // at 600), so an object is drawn and fades in V / 600 times as far; the LOD among the nearer ones (the near
    // picture and its triangles) and the 400 m technique split keep the game's metric, and the shadow cascades draw the
    // LOD shown here with their own tests unscaled (their 400 m of shadows). Beyond the game's last-LOD range an object
    // kept by the scaled test shows its last LOD. The console had one object reach: the metric r / (d·tan(min fov / 2))
    // against fixed thresholds, at which the port's objects appear where Xenia's do (Broken Pass: 134 placements,
    // median +0.5 % in distance).
    let far = metric * reach;
    let fade = thresholds.last().map_or(1.0, |&last| ((far - last) * FADE_SLOPE).min(1.0));
    let kept = far > VIEW_SIZE_CULL && thresholds.iter().any(|&t| t <= far.max(0.0));
    (if kept { select_lod(thresholds, metric).or(thresholds.len().checked_sub(1)) } else { None }, fade)
}

pub(crate) fn select_lod(thresholds: &[f32], metric: f32) -> Option<usize> {
    if metric > VIEW_SIZE_CULL { thresholds.iter().position(|&t| t <= metric.max(0.0)) } else { None }
}

pub(crate) fn metric_view(camera: &Camera, view: &GlobalTransform) -> Option<(Vec3, f32)> {
    let clip = camera.clip_from_view();
    let (tan_x, tan_y) = (1.0 / clip.x_axis.x.abs(), 1.0 / clip.y_axis.y.abs());
    let narrower = tan_x < tan_y * crate::camera::GAME_ASPECT * (1.0 - 1e-4);
    let tan_min =
        if narrower { tan_x / crate::camera::GAME_ASPECT } else { 1.0 / clip.x_axis.x.abs().max(clip.y_axis.y.abs()) };
    (tan_min.is_finite() && tan_min > 0.0).then(|| (view.translation(), tan_min))
}

pub(crate) fn size_metric(centre: Vec3, radius: f32, (eye, tan_min): (Vec3, f32)) -> f32 {
    let distance = centre.distance(eye);
    if distance == 0.0 { radius * f32::INFINITY } else { radius / (distance * tan_min) }
}

pub(crate) fn game_object_bounds(
    joints: impl IntoIterator<Item = Vec3>,
    model_centre: Vec3,
    model_half: Vec3,
) -> (Vec3, f32) {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut any = false;
    for p in joints {
        (lo, hi, any) = (lo.min(p), hi.max(p), true);
    }
    let joint_centre = if any { (lo + hi) * 0.5 } else { Vec3::ZERO };
    let centre = joint_centre + model_centre;
    (lo, hi) = (lo.min(centre - model_half), hi.max(centre + model_half));
    ((lo + hi) * 0.5, ((hi - lo) * 0.5).length())
}

pub(crate) fn model_box(boxes: impl IntoIterator<Item = ([f32; 3], [f32; 3])>) -> (Vec3, Vec3) {
    let union = boxes
        .into_iter()
        .map(|(lo, hi)| (Vec3::from_array(lo), Vec3::from_array(hi)))
        .reduce(|(lo, hi), (l, h)| (lo.min(l), hi.max(h)));
    match union {
        Some((lo, hi)) => ((lo + hi) * 0.5, (hi - lo) * 0.5),
        None => (Vec3::ZERO, Vec3::splat(f32::EPSILON)),
    }
}

fn fade_alpha(fade: f32) -> f32 {
    f32::from((fade * 1000.0) as i64 as u16) * 0.001
}

#[derive(Clone, Copy)]
pub(super) struct LodView {
    eye: Vec3,
    tan_min: f32,
    forward: Vec3,
    reach: f32,
}

pub(super) struct Materials<'a> {
    pub(super) opaque: &'a [Option<Handle<ObjectMaterial>>],
    pub(super) low: &'a [Option<Handle<ObjectMaterial>>],
    pub(super) blend: &'a [Option<Handle<ObjectMaterial>>],
}

fn show_slot(
    slot: &mut PlacementSlot,
    object: &ObjectLod,
    hidden: bool,
    view: LodView,
    mats: &Materials<'_>,
    visibility: &mut Query<&mut Visibility>,
    object_materials: &mut Query<&mut MeshMaterial3d<ObjectMaterial>>,
) -> (Option<(usize, Draw)>, f32) {
    let metric = size_metric(slot.centre, slot.radius, (view.eye, view.tan_min));
    let (lod, fade) = choose_lod(&object.thresholds, metric, view.reach);
    let lod = lod.filter(|&k| k < slot.entities.len() && !hidden);
    let near_depth = (slot.centre - view.eye).dot(view.forward) - slot.radius;
    let draw = match object.class {
        ModelClass::Prelight if fade < 1.0 => Draw::Fading,
        ModelClass::Prelight if near_depth >= SPLIT_DEPTH => Draw::LowLod,
        _ => Draw::Base,
    };
    let state = lod.map(|k| (k, draw));
    let alpha = if state.is_some_and(|(_, d)| d == Draw::Fading) { fade_alpha(fade) } else { 1.0 };
    if state == slot.state {
        return (state, alpha);
    }
    if let Some((k, _)) = slot.state {
        for &(e, _) in &slot.entities[k] {
            if let Ok(mut v) = visibility.get_mut(e) {
                *v = Visibility::Hidden;
            }
        }
    }
    if let Some((k, draw)) = state {
        for &(e, material) in &slot.entities[k] {
            if let Ok(mut v) = visibility.get_mut(e) {
                *v = Visibility::Inherited;
            }
            let handle = match draw {
                Draw::Base => &mats.opaque[material],
                Draw::LowLod => &mats.low[material],
                Draw::Fading => &mats.blend[material],
            };
            if let (Some(handle), Ok(mut m)) = (handle, object_materials.get_mut(e))
                && m.0 != *handle
            {
                m.0 = handle.clone();
            }
        }
    }
    slot.state = state;
    (state, alpha)
}

pub(super) fn update_object_lods(
    lods: Option<ResMut<ObjectLods>>,
    cameras: Query<(&Camera, &GlobalTransform), crate::model_view::GameCamera3d>,
    mut visibility: Query<&mut Visibility>,
    mut object_materials: Query<&mut MeshMaterial3d<ObjectMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    time: Res<Time>,
    distance: Option<Res<crate::render::terrain::ViewDistance>>,
) {
    let Some(mut lods) = lods else { return };
    let Some((camera, view)) = cameras.iter().find(|(c, _)| c.is_active) else { return };
    let Some((eye, tan_min)) = metric_view(camera, view) else { return };
    let reach = distance.map_or(1.0, |d| d.object_reach());
    let view = LodView { eye, tan_min, forward: view.forward().as_vec3(), reach };
    let lods = &mut *lods;
    let max_lods = lods.objects.iter().map(|o| o.thresholds.len()).max().unwrap_or(0);
    let mut counts = vec![0usize; max_lods + 3];
    let mut buffer_changed = false;
    let mats = Materials { opaque: &lods.opaque, low: &lods.low, blend: &lods.blend };
    for (i, slot) in lods.slots.iter_mut().enumerate() {
        let look = lods.looks.get(&i);
        let hidden = look.is_some_and(|l| l.visible == Some(false));
        let ao = look.and_then(|l| l.ao).unwrap_or(slot.placement.unk[2].max(0.0));
        let (state, alpha) =
            show_slot(slot, &lods.objects[slot.object], hidden, view, &mats, &mut visibility, &mut object_materials);
        match state {
            Some((k, draw)) => {
                counts[k + 1] += 1;
                counts[max_lods + 1] += usize::from(draw == Draw::Fading);
                counts[max_lods + 2] += usize::from(draw == Draw::LowLod);
            }
            None => counts[0] += 1,
        }
        if lods.buffer[i + 1] != [ao, alpha] {
            lods.buffer[i + 1] = [ao, alpha];
            buffer_changed = true;
        }
    }
    for region in [&mut lods.scripted, &mut lods.props] {
        let first = region.first;
        for (k, m) in region.models.iter_mut().enumerate() {
            let Some(m) = m.as_mut() else { continue };
            let mats = Materials { opaque: &m.model.opaque, low: &m.model.low, blend: &m.model.blend };
            let (_, alpha) =
                show_slot(&mut m.slot, &m.model.lod, !m.shown, view, &mats, &mut visibility, &mut object_materials);
            let at = first + k;
            if lods.buffer[at] != [m.ao, alpha] {
                lods.buffer[at] = [m.ao, alpha];
                buffer_changed = true;
            }
        }
    }
    if buffer_changed && let Some(mut b) = buffers.get_mut(&PLACEMENT_BUFFER) {
        b.clear();
        b.extend_from_slice(&placement_bytes(&lods.buffer));
    }
    let now = time.elapsed_secs();
    if counts != lods.logged.0 && now - lods.logged.1 >= 1.0 {
        let per_lod: Vec<String> = (0..max_lods).map(|k| format!("LOD{k} {}", counts[k + 1])).collect();
        info!(
            "object LODs at {eye:.0}: {} | not drawn {} | fading {} | forward_low_lod {} (of {} placements)",
            per_lod.join(", "),
            counts[0],
            counts[max_lods + 1],
            counts[max_lods + 2],
            lods.slots.len()
        );
        lods.logged = (counts, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod_choice_follows_0x82d474c8() {
        let t = [0.6, 0.4, 0.2, 0.02];
        assert_eq!(choose_lod(&t, 0.7, 1.0).0, Some(0));
        assert_eq!(choose_lod(&t, 0.4, 1.0).0, Some(1));
        assert_eq!(choose_lod(&t, 0.03, 1.0).0, Some(3));
        assert_eq!(choose_lod(&t, 0.019, 1.0).0, None);
        assert_eq!(choose_lod(&[0.0], 0.0021, 1.0).0, Some(0));
        assert_eq!(choose_lod(&[0.0], 0.002, 1.0).0, None);
        assert_eq!(choose_lod(&t, 0.5, 1.0).1, 1.0);
        assert!((choose_lod(&t, 0.03, 1.0).1 - 0.5).abs() < 1e-5);
        assert_eq!(fade_alpha(0.5), 0.5);
        assert_eq!(fade_alpha(0.9999), 999.0 * 0.001);
    }

    #[test]
    fn the_view_distance_scales_the_cull_and_the_fade_only() {
        let t = [0.4, 0.2, 0.05];
        for i in 0..2000 {
            let m = i as f32 * 0.0005;
            let game = (select_lod(&t, m), ((m - 0.05) * FADE_SLOPE).min(1.0));
            assert_eq!(choose_lod(&t, m, 1.0), game, "metric {m}");
        }
        assert_eq!(choose_lod(&t, 0.03, 2.0).0, Some(2));
        assert_eq!(choose_lod(&t, 0.0249, 2.0).0, None);
        assert!((choose_lod(&t, 0.03, 2.0).1 - 0.5).abs() < 1e-5);
        assert_eq!(choose_lod(&t, 0.3, 2.0).0, Some(1));
        assert_eq!(choose_lod(&t, 0.5, 2.0).0, Some(0));
        assert_eq!(choose_lod(&t, 0.09, 0.5).0, None);
        assert_eq!(choose_lod(&t, 0.11, 0.5).0, Some(2));
        assert_eq!(choose_lod(&[0.0], 0.0011, 2.0).0, Some(0));
        assert_eq!(choose_lod(&[0.0], 0.001, 2.0).0, None);
        assert_eq!(choose_lod(&t, f32::NAN, 2.0).0, None);
    }

    #[test]
    fn the_last_of_a_coincident_group_is_drawn_last() {
        let at = |object: usize, x: f32, rotation: [f32; 4]| {
            (
                object,
                Placement { scale: [1.0; 3], rotation, position: [x, 2.0, 3.0], unk: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0] },
            )
        };
        let q = [0.0, 0.6, 0.0, 0.8];
        let placements = [
            at(0, 10.0, q),
            at(1, 10.0, q),
            at(0, 10.0 + 5e-4, [0.0, -0.6, 0.0, -0.8]),
            at(0, 20.0, q),
            at(0, 20.0, q),
            at(0, 20.0, [0.0, 0.6 + 5e-5, 0.0, 0.8]),
            at(0, 30.0, q),
            at(0, 30.002, q),
            at(0, 40.0, q),
            at(0, 40.0, [0.0, 0.0, 0.0, 1.0]),
        ];
        assert_eq!(drawn_last(&placements), [false, false, true, false, false, true, false, false, false, false]);
    }

    #[test]
    fn game_object_bounds_follow_0x829ca1b8() {
        let joints = [Vec3::new(9.0, -1.0, 0.0), Vec3::new(11.0, 1.0, 0.0)];
        let (c, r) = game_object_bounds(joints, Vec3::new(0.0, 1.0, 0.0), Vec3::new(2.0, 1.0, 3.0));
        assert!(c.abs_diff_eq(Vec3::new(10.0, 0.5, 0.0), 1e-6));
        assert!((r - Vec3::new(2.0, 1.5, 3.0).length()).abs() < 1e-6);
        let (c, r) = game_object_bounds([Vec3::new(0.0, 0.0, 0.0), Vec3::new(20.0, 0.0, 0.0)], Vec3::ZERO, Vec3::ONE);
        assert!(c.abs_diff_eq(Vec3::new(10.0, 0.0, 0.0), 1e-6));
        assert!((r - Vec3::new(10.0, 1.0, 1.0).length()).abs() < 1e-5);
        let (c, r) = game_object_bounds([], Vec3::new(0.0, 1.0, 0.0), Vec3::splat(2.0));
        assert!(c.abs_diff_eq(Vec3::new(0.0, 1.0, 0.0), 1e-6));
        assert!((r - Vec3::splat(2.0).length()).abs() < 1e-6);
        let t = [1.6, 1.15, 0.02];
        assert_eq!(size_metric(Vec3::new(0.0, 0.0, 100.0), 10.0, (Vec3::ZERO, 0.5)), 0.2);
        assert_eq!(select_lod(&t, 2.0), Some(0));
        assert_eq!(select_lod(&t, 1.15), Some(1));
        assert_eq!(select_lod(&t, 0.2), Some(2));
        assert_eq!(select_lod(&t, 0.0199), None);
        let (c, h) = model_box([([-1.0, 0.0, -2.0], [1.0, 2.0, 0.0]), ([0.0, -1.0, 0.0], [3.0, 1.0, 2.0])]);
        assert!(c.abs_diff_eq(Vec3::new(1.0, 0.5, 0.0), 1e-6) && h.abs_diff_eq(Vec3::new(2.0, 1.5, 2.0), 1e-6));
        assert_eq!(model_box([]), (Vec3::ZERO, Vec3::splat(f32::EPSILON)));
    }

    #[test]
    fn bounds_rotate_the_box() {
        let lod = ObjectLod::from_box(
            vec![0.0],
            Some((Vec3::new(-1.0, 0.0, -2.0), Vec3::new(1.0, 4.0, 2.0))),
            ModelClass::Prelight,
        );
        let q = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let p = Placement {
            scale: [2.0; 3],
            rotation: [q.x, q.y, q.z, q.w],
            position: [10.0, 0.0, 0.0],
            unk: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
        };
        let (c, r) = placement_bounds(&lod, &p);
        assert!(c.abs_diff_eq(Vec3::new(10.0, 4.0, 0.0), 1e-5));
        assert!((r - 6.0).abs() < 1e-5);
    }
}

#[cfg(test)]
mod hostile_tests {
    use super::*;

    #[test]
    fn a_centre_that_is_not_a_number_has_no_lod() {
        let (eye, tan) = (Vec3::new(0.0, 12.0, -10.0), 0.6);
        let t = [0.5, 0.1, 0.02];
        for p in [Vec3::NAN, Vec3::new(f32::NAN, f32::NAN, f32::NEG_INFINITY), Vec3::new(3.0, f32::NAN, 0.0)] {
            let (c, r) = game_object_bounds([p, p + Vec3::Y], Vec3::ZERO, Vec3::ONE);
            let m = size_metric(c, r, (eye, tan));
            assert!(m.is_nan(), "{p}: the bounds ({c}, {r}) give the metric {m}");
            assert_eq!(select_lod(&t, m), None, "{p}");
            assert_eq!(choose_lod(&t, m, 1.0).0, None, "{p}");
            assert!(size_metric(Vec3::ZERO, 1.0, (p, tan)).is_nan(), "{p}: the eye");
        }
        for p in [Vec3::INFINITY, Vec3::NEG_INFINITY, Vec3::splat(1.1e36), Vec3::splat(-1.1e36)] {
            let (c, r) = game_object_bounds([p], Vec3::ZERO, Vec3::ONE);
            let m = size_metric(c, r, (eye, tan));
            assert!(m.is_nan() || m <= VIEW_SIZE_CULL, "{p}: the bounds ({c}, {r}) give the metric {m}");
            assert_eq!(choose_lod(&t, m, 1.0).0, None, "{p}");
        }
        assert_eq!(size_metric(eye, 1.0, (eye, tan)), f32::INFINITY);
        assert!(size_metric(eye, 0.0, (eye, tan)).is_nan());
    }
}
