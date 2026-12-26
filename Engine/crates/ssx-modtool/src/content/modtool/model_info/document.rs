use serde_json::{Value, json};
use ssx_content::model::collision::SURFACES;
use ssx_content::model::inspect::{Inspection, Tangents, Trace, caps, node_paths};
use ssx_content::model::{ImageRef, Model};

use super::Request;
use super::uses::Info;

pub const INFO_VERSION: u32 = 1;

fn matrix(xf: &ssx_content::model::Transform) -> Vec<f64> {
    xf.0.iter().flatten().copied().collect()
}

fn surface_name(id: u32) -> Option<&'static str> {
    SURFACES.iter().find(|(_, s)| *s == id).map(|(n, _)| *n)
}

fn image(model: &Model, r: Option<ImageRef>) -> Value {
    match r {
        Some(r) => json!({
            "image": r.image,
            "name": model.images.get(r.image).map(|i| i.file_name.as_str()),
            "tex_coord": r.tex_coord,
        }),
        None => Value::Null,
    }
}

fn tangents(t: Tangents) -> &'static str {
    match t {
        Tangents::File => "file",
        Tangents::Generated => "generated",
        Tangents::NotGenerated => "none (MikkTSpace gave none)",
        Tangents::None => "none",
    }
}

pub fn document(req: &Request, info: &Info) -> Value {
    let (findings, counts) = super::super::report::json_findings(&info.findings);
    let mut doc = json!({
        "version": INFO_VERSION,
        "file": info.located.as_ref().map_or_else(|| req.file.to_string_lossy().into_owned(), |l| l.rel.clone()),
        "package": info.located.as_ref().map(|l| l.root.to_string_lossy().into_owned()),
        "manifest": info.located.as_ref().is_some_and(|l| l.manifest),
        "use": req.use_.name(),
        "read": false,
        "nodes": [], "primitives": [], "lod": [], "collision": [], "clusters": [], "materials": [], "skins": [],
        "caps": {},
    });
    if let Some(ins) = &info.inspection {
        model_reading(&mut doc, req, info, ins);
    }
    if let Some(map) = &info.map {
        map_reading(&mut doc, map);
    }
    match req.use_ {
        super::Use::Object => {
            let objects: Vec<Value> = info
                .objects
                .iter()
                .map(|o| json!({"id": o.id.as_str(), "file": o.file, "model": o.as_model, "collision": o.as_collision}))
                .collect();
            doc["objects"] = json!(objects);
        }
        u if u.is_rider() => {
            let parts = info.look.as_ref().map(|parts| {
                parts
                    .iter()
                    .map(|(slot, lod, joints, face)| json!({"slot": slot, "lod": lod, "joints": joints, "face_offsets": face}))
                    .collect::<Vec<_>>()
            });
            let gear_type = info.look_gear_type.as_ref().or(req.gear_type.as_ref());
            let id = info.look_id.as_ref().map(|i| i.as_str());
            doc["look"] = json!({"id": id, "face": req.face, "gear_type": gear_type, "parts": parts});
        }
        _ => {}
    }
    doc["findings"] = json!(findings);
    doc["counts"] = counts;
    doc
}

fn caps_json(t: &Trace, limits: &ssx_content::model::Limits) -> Value {
    let mut out = serde_json::Map::new();
    for c in caps(t, limits) {
        out.insert(c.name.to_string(), json!({"value": c.value, "limit": c.limit, "ok": c.ok()}));
    }
    Value::Object(out)
}

fn node_kind(n: &ssx_content::model::inspect::WalkedNode, t: &Trace) -> &'static str {
    if n.in_collision {
        "collision"
    } else if n.mesh.is_some() {
        "mesh"
    } else if t.joint_nodes.binary_search(&n.index).is_ok() {
        "joint"
    } else if n.names_lod {
        "lod"
    } else {
        "node"
    }
}

fn same<T: PartialEq + serde::Serialize>(mut items: impl Iterator<Item = T>) -> Value {
    match items.next() {
        Some(first) if items.all(|x| x == first) => json!(first),
        _ => Value::Null,
    }
}

fn model_reading(doc: &mut Value, req: &Request, info: &Info, ins: &Inspection) {
    let t = &ins.trace;
    let model = ins.result.as_ref().ok();
    let paths = node_paths(&t.nodes);
    let path_of = |index: usize| t.nodes.iter().position(|n| n.index == index).map(|k| paths[k].clone());
    let material_name = |k: Option<usize>| -> Value {
        match (model, k) {
            (Some(m), Some(k)) => json!(m.materials.get(k).and_then(|x| x.name.as_deref())),
            _ => Value::Null,
        }
    };
    let mut nodes = Vec::with_capacity(t.nodes.len());
    for (k, n) in t.nodes.iter().enumerate() {
        let mine: Vec<_> = t.primitives.iter().filter(|p| p.node == n.index).collect();
        let mesh = n.mesh.map(|m| {
            let mut attributes: Vec<&str> = Vec::new();
            for a in mine.iter().flat_map(|p| &p.attributes) {
                if !attributes.contains(&a.as_str()) {
                    attributes.push(a);
                }
            }
            json!({
                "index": m,
                "primitives": mine.len(),
                "vertices": mine.iter().map(|p| p.vertices).sum::<u64>(),
                "triangles": mine.iter().map(|p| p.triangles).sum::<u64>(),
                "attributes": attributes,
                "materials": mine.iter().map(|p| material_name(p.material)).collect::<Vec<_>>(),
            })
        });
        let drawn = n.mesh.is_some() && !n.in_collision;
        nodes.push(json!({
            "index": n.index,
            "path": paths[k],
            "name": n.name,
            "parent": n.parent,
            "kind": node_kind(n, t),
            "lod": drawn.then(|| n.lod.unwrap_or(0)),
            "collision": n.in_collision,
            "surface": if n.in_collision { same(mine.iter().map(|p| p.surface.clone())) } else { Value::Null },
            "group": if n.in_collision { same(mine.iter().map(|p| p.group)) } else { Value::Null },
            "skin": n.skin,
            "transform": matrix(&n.world),
            "mesh": mesh,
        }));
    }
    let primitives: Vec<Value> = t
        .primitives
        .iter()
        .map(|p| {
            json!({
                "node": path_of(p.node),
                "mesh": p.mesh,
                "primitive": p.primitive,
                "lod": p.lod,
                "collision": p.lod.is_none(),
                "stated_vertices": p.stated_vertices,
                "vertices": p.vertices,
                "triangles": p.triangles,
                "attributes": p.attributes,
                "normals": if p.file_normals { "file" } else { "flat" },
                "tangents": tangents(p.tangents),
                "material": p.material,
                "material_name": material_name(p.material),
            })
        })
        .collect();
    let levels = t.primitives.iter().filter_map(|p| p.lod).max().map_or(0, |l| l + 1);
    let lod: Vec<Value> = (0..levels)
        .map(|level| {
            let parts: Vec<_> = t.primitives.iter().filter(|p| p.lod == Some(level)).collect();
            let mut names: Vec<String> = Vec::new();
            for p in &parts {
                if let Some(path) = path_of(p.node).filter(|x| !names.contains(x)) {
                    names.push(path);
                }
            }
            json!({
                "level": level,
                "nodes": names,
                "parts": parts.len(),
                "vertices": parts.iter().map(|p| p.vertices).sum::<u64>(),
                "triangles": parts.iter().map(|p| p.triangles).sum::<u64>(),
            })
        })
        .collect();
    let collision: Vec<Value> = t
        .primitives
        .iter()
        .filter(|p| p.lod.is_none())
        .map(|p| {
            json!({
                "node": path_of(p.node),
                "mesh": p.mesh,
                "primitive": p.primitive,
                "surface": p.surface,
                "group": p.group,
                "vertices": p.vertices,
                "triangles": p.triangles,
                "degenerate": p.degenerate,
                "clusters": p.clusters,
                "runs": p.cluster_runs.iter().map(|&(cluster, count)| json!([cluster, count])).collect::<Vec<_>>(),
            })
        })
        .collect();
    doc["read"] = json!(model.is_some());
    doc["nodes"] = json!(nodes);
    doc["primitives"] = json!(primitives);
    doc["lod"] = json!(lod);
    doc["collision"] = json!(collision);
    doc["caps"] = caps_json(t, &req.use_.limits());
    if let Some(m) = model {
        model_parts(doc, info, m, t);
    }
}

fn model_parts(doc: &mut Value, info: &Info, m: &Model, t: &Trace) {
    let clusters: Vec<Value> = m
        .collision
        .iter()
        .flat_map(|c| &c.clusters)
        .enumerate()
        .map(|(k, c)| {
            json!({
                "index": k,
                "surface": surface_name(c.surface_id),
                "surface_id": c.surface_id,
                "group": c.group,
                "vertices": c.vertices.len(),
                "triangles": c.triangles.len(),
            })
        })
        .collect();
    let materials: Vec<Value> = m
        .materials
        .iter()
        .enumerate()
        .map(|(k, x)| {
            let bound = info.bound.get(&k);
            json!({
                "index": k,
                "name": x.name,
                "primitives": t.primitives.iter().filter(|p| p.material == Some(k)).count(),
                "base_color_factor": x.base_colour,
                "base_color": image(m, x.base_colour_texture),
                "normal": image(m, x.normal_texture),
                "alpha": format!("{:?}", x.alpha).to_ascii_lowercase(),
                "double_sided": x.double_sided,
                "material": bound.map(|(id, _)| id.as_str()),
                "base_color_texture": bound.and_then(|(_, t)| t.as_ref()).map(|t| t.as_str()),
            })
        })
        .collect();
    let skins: Vec<Value> =
        m.skins.iter().enumerate().map(|(k, s)| json!({"index": k, "joints": s.joints.len()})).collect();
    doc["clusters"] = json!(clusters);
    doc["materials"] = json!(materials);
    doc["skins"] = json!(skins);
}

#[derive(Default)]
pub struct MapRead {
    pub maps: Vec<(ssx_content::ContentId, String, bool)>,
    pub scene: Option<ssx_content::model::scene::Scene>,
    pub types: Vec<Option<String>>,
    pub definition: Option<ssx_content::map::MapDefinition>,
    pub props: Option<ssx_content::model::ModelCost>,
    pub file_bytes: u64,
}

pub(super) fn read_map(info: &mut Info, at: &super::Located, tree: &ssx_content::path::PackageTree, bytes: &[u8]) {
    use ssx_content::manifest::Entry;
    let what = "a map's scene is read with the map.toml files of its package that name it";
    let Some(m) = super::uses::manifest(info, at, tree, what) else { return };
    let mut out = MapRead { file_bytes: bytes.len() as u64, ..MapRead::default() };
    for id in m.ids_of(ssx_content::Kind::Map).cloned().collect::<Vec<_>>() {
        let Some(Entry::File(f)) = m.entry(&id).cloned() else { continue };
        let Some(text) = super::uses::record(info, tree, &f) else { continue };
        let toml = match ssx_content::map::parse_toml(text.as_bytes()) {
            Ok(t) => t,
            Err(problems) => {
                for (line, column, message) in problems {
                    info.push(ssx_content::check::Severity::Error, &f, (line, column), message);
                }
                continue;
            }
        };
        if toml.scene != at.rel {
            continue;
        }
        let (scene, read) = ssx_content::map::read_map_with_scene(text.as_bytes(), &f, tree);
        for (severity, file, pos, message) in ssx_content::check::map_findings(&id, &f, &text, &read) {
            info.push(severity, &file, pos, message);
        }
        if out.scene.is_none()
            && let Some(scene) = scene
        {
            out.types = ssx_content::map::node_types(&scene);
            out.scene = Some(scene);
        }
        out.maps.push((id, f, read.is_ok()));
        if out.definition.is_none()
            && let Ok(map) = read
        {
            out.props = map.props.map(|p| p.cost);
            out.definition = Some(map.definition);
        }
    }
    if out.maps.is_empty() {
        let message = format!("no map.toml of the package names this file as its scene: {what}");
        info.push(ssx_content::check::Severity::Error, ssx_content::manifest::MANIFEST_FILE, (0, 0), message);
    }
    info.map = Some(out);
}

fn map_reading(doc: &mut Value, map: &MapRead) {
    use ssx_content::map::{
        MAX_CAMERAS, MAX_CHECKPOINTS, MAX_COLLISION_TRIANGLES, MAX_MARKERS, MAX_SPAWNS, MAX_VOLUMES,
    };
    let limits = ssx_content::map::scene_limits();
    let mut nodes = Vec::new();
    let (mut vertices, mut triangles) = (0u64, 0u64);
    if let Some(scene) = &map.scene {
        for (k, n) in scene.nodes.iter().enumerate() {
            let mesh = n.mesh.as_ref().map(|m| {
                let v: u64 = m.primitives.iter().map(|p| p.positions.len() as u64).sum();
                let t: u64 = m.primitives.iter().map(|p| p.triangles.len() as u64).sum();
                (vertices, triangles) = (vertices + v, triangles + t);
                json!({"index": m.index, "primitives": m.primitives.len(), "vertices": v, "triangles": t})
            });
            nodes.push(json!({
                "index": n.index,
                "path": scene.path(k),
                "name": n.name,
                "parent": n.parent.and_then(|p| scene.nodes.get(p)).map(|p| p.index),
                "kind": map.types.get(k).cloned().flatten().unwrap_or_else(|| "node".into()),
                "lod": Value::Null,
                "collision": false,
                "transform": matrix(&n.xf),
                "mesh": mesh,
            }));
        }
    }
    let d = map.definition.as_ref();
    let measured = |f: &dyn Fn(&ssx_content::map::MapDefinition) -> usize| d.map(|d| f(d) as u64);
    let read = map.scene.is_some();
    let caps = [
        ("file_bytes", Some(map.file_bytes), limits.max_file_bytes),
        ("vertices", read.then_some(vertices), limits.max_vertices),
        ("triangles", read.then_some(triangles), limits.max_triangles),
        ("collision_triangles", measured(&|d| d.collision_triangles()), MAX_COLLISION_TRIANGLES as u64),
        ("volumes", measured(&|d| d.volume_count()), MAX_VOLUMES as u64),
        ("spawns", measured(&|d| d.spawns.len()), MAX_SPAWNS as u64),
        ("checkpoints", measured(&|d| d.checkpoints.len()), MAX_CHECKPOINTS as u64),
        ("markers", measured(&|d| d.markers.len()), MAX_MARKERS as u64),
        ("cameras", measured(&|d| d.cameras.len()), MAX_CAMERAS as u64),
    ];
    let mut cap_doc = serde_json::Map::new();
    for (name, value, limit) in caps {
        cap_doc.insert(name.into(), json!({"value": value, "limit": limit, "ok": value.map(|v| v <= limit)}));
    }
    let collision: Vec<Value> = d.map_or_else(Vec::new, |d| {
        let kinds = d.collision.iter().map(|c| ("collision", c)).chain(d.rails.iter().map(|c| ("rail", c)));
        kinds
            .map(|(kind, c)| {
                let mut surfaces: Vec<&str> = Vec::new();
                for t in &c.triangles {
                    let s = surface_name(t.surface_id).unwrap_or("powder");
                    if !surfaces.contains(&s) {
                        surfaces.push(s);
                    }
                }
                json!({"node": c.node, "kind": kind, "triangles": c.triangles.len(), "surfaces": surfaces})
            })
            .collect()
    });
    let maps: Vec<Value> =
        map.maps.iter().map(|(id, f, ok)| json!({"id": id.as_str(), "file": f, "read": ok})).collect();
    doc["read"] = json!(map.definition.is_some());
    doc["nodes"] = json!(nodes);
    doc["collision"] = json!(collision);
    doc["caps"] = Value::Object(cap_doc);
    doc["maps"] = json!(maps);
    doc["props"] = json!(map.props.map(|c| json!({
        "vertices": c.vertices, "triangles": c.triangles, "held_bytes": c.held_bytes, "drawn_image_bytes": c.drawn_image_bytes,
    })));
}
