use std::collections::BTreeMap;

use ssx_content::check::{ModelFile, Severity, model_findings, object_collision_fit, object_model_fit};
use ssx_content::manifest::{Entry, MANIFEST_FILE, Manifest};
use ssx_content::material::{DIFFUSE_TEXTURE, TextureRef};
use ssx_content::model::inspect::{Inspection, inspect_file};
use ssx_content::object::{ObjectCollision, ObjectLods};
use ssx_content::path::PackageTree;
use ssx_content::{ContentId, Kind};

use ssx_content::check::Finding;

use crate::content::characters::look::LookKind;
use crate::content::resolve::MaterialUse;

use super::{Located, Request, Use};

#[derive(Default)]
pub struct Info {
    pub located: Option<Located>,
    pub inspection: Option<Inspection>,
    pub map: Option<super::document::MapRead>,
    pub findings: Vec<Finding>,
    pub objects: Vec<ObjectUse>,
    pub look: Option<Vec<(String, usize, usize, bool)>>,
    pub bound: BTreeMap<usize, (ContentId, Option<ContentId>)>,
    pub look_id: Option<ContentId>,
    pub look_gear_type: Option<String>,
}

pub struct ObjectUse {
    pub id: ContentId,
    pub file: String,
    pub as_model: bool,
    pub as_collision: bool,
}

impl Info {
    pub(super) fn push(&mut self, severity: Severity, file: &str, (line, column): (usize, usize), message: String) {
        let message = ssx_core::text::Text::from(message);
        self.findings.push(Finding { severity, file: file.to_string(), line, column, message, id: None });
    }

    fn push_all(&mut self, file: &str, list: Vec<(Severity, String)>) {
        for (s, m) in list {
            self.push(s, file, (0, 0), m);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mounting {
    Mount,
    Mounted,
}

pub fn read_for(req: &Request) -> Info {
    let at = match super::locate(&req.file) {
        Ok(at) => at,
        Err(e) => {
            let mut info = Info::default();
            let file = req.file.to_string_lossy().into_owned();
            info.push(Severity::Error, &file, (0, 0), e);
            return info;
        }
    };
    read_at(req, at, Mounting::Mount)
}

pub fn read_at(req: &Request, at: Located, mounting: Mounting) -> Info {
    let mut info = Info::default();
    let limits = req.use_.limits();
    let (tree, bytes) = match super::read(&at, &limits) {
        Ok(read) => read,
        Err(e) => {
            info.push(Severity::Error, &at.rel.clone(), (0, 0), e);
            info.located = Some(at);
            return info;
        }
    };
    let rel = at.rel.clone();
    if req.use_ == Use::Map {
        super::document::read_map(&mut info, &at, &tree, &bytes);
        info.located = Some(at);
        return info;
    }
    let inspection = inspect_file(&rel, &bytes, &tree, &limits);
    match req.use_ {
        Use::Static | Use::Object => {
            info.push_all(&rel, model_findings(&inspection.result, &ssx_content::texture::Limits::default()))
        }
        _ => info.push_all(&rel, ssx_content::check::rider_model_findings(&inspection.result)),
    }
    if let Ok(model) = &inspection.result {
        match req.use_ {
            Use::Object => objects(&mut info, req, &at, &tree, model),
            u if u.is_rider() => rider(&mut info, req, &at, &tree, model, mounting),
            _ => {}
        }
    }
    info.inspection = Some(inspection);
    info.located = Some(at);
    info
}

pub(super) fn manifest(info: &mut Info, at: &Located, tree: &PackageTree, what: &str) -> Option<Manifest> {
    if !at.manifest {
        let message = format!("no resource.toml in a folder above the file: {what}");
        info.push(Severity::Error, &at.rel, (0, 0), message);
        return None;
    }
    let read = tree.read(MANIFEST_FILE, ssx_content::limits::MAX_MANIFEST_BYTES as u64).map_err(|e| e.to_string());
    match read.and_then(|b| Manifest::parse_bytes(&b, &at.root.join(MANIFEST_FILE)).map_err(|e| e.to_string())) {
        Ok(m) => Some(m),
        Err(e) => {
            info.push(Severity::Error, MANIFEST_FILE, (0, 0), e);
            None
        }
    }
}

pub(super) fn record(info: &mut Info, tree: &PackageTree, f: &str) -> Option<String> {
    let read = tree.read(f, ssx_content::limits::MAX_RECORD_BYTES).map_err(|e| e.to_string());
    match read.and_then(|b| String::from_utf8(b).map_err(|e| format!("{f}: not UTF-8: {e}"))) {
        Ok(t) => Some(t),
        Err(e) => {
            info.push(Severity::Error, f, (0, 0), e);
            None
        }
    }
}

pub(in crate::content::modtool) fn ids_of_file(m: &Manifest, kind: Kind, rel: &str) -> Vec<ContentId> {
    m.ids_of(kind).filter(|id| matches!(m.entry(id), Some(Entry::File(f)) if f == rel)).cloned().collect()
}

fn objects(info: &mut Info, req: &Request, at: &Located, tree: &PackageTree, model: &ssx_content::model::Model) {
    let what = "an object's model is read with the object.toml files of its package that name it";
    let Some(m) = manifest(info, at, tree, what) else { return };
    let models = ids_of_file(&m, Kind::Model, &at.rel);
    let mf = ModelFile::of(&at.rel, model);
    for oid in m.ids_of(Kind::Object).cloned().collect::<Vec<_>>() {
        let Some(Entry::File(f)) = m.entry(&oid).cloned() else { continue };
        let Some(text) = record(info, tree, &f) else { continue };
        let o = match ssx_content::object::parse_toml(text.as_bytes(), &f) {
            Ok(o) => o,
            Err(problems) => {
                for (line, column, message) in problems {
                    info.push(Severity::Error, &f, (line, column), message);
                }
                continue;
            }
        };
        let as_model = matches!(&o.lods, ObjectLods::Model { model, .. } if models.contains(model));
        let as_collision = matches!(&o.collision, ObjectCollision::Model(cm) if models.contains(cm));
        if !as_model && !as_collision {
            continue;
        }
        if as_model {
            for (severity, pos, message) in object_model_fit(&o, &mf, &text) {
                info.push(severity, &f, pos, message);
            }
            if let ObjectLods::Model { materials, .. } = &o.lods {
                bind_materials(info, req, &m, tree, model, materials);
            }
        }
        if let ObjectCollision::Model(cm) = &o.collision
            && as_collision
            && let Some(message) = object_collision_fit(&oid, cm, &mf)
        {
            info.push(Severity::Note, &f, (0, 0), message);
        }
        info.objects.push(ObjectUse { id: oid, file: f, as_model, as_collision });
    }
    if models.is_empty() {
        let message = format!("no [add] or [override] model entry of the package is this file: {what}");
        info.push(Severity::Error, MANIFEST_FILE, (0, 0), message);
    } else if info.objects.is_empty() {
        let message = format!("no object.toml of the package names this file's model ({})", models[0]);
        info.push(Severity::Error, MANIFEST_FILE, (0, 0), message);
    }
}

fn diffuse(d: &ssx_content::material::MaterialDef) -> Option<ContentId> {
    match d.textures.get(DIFFUSE_TEXTURE) {
        Some(TextureRef::Id(t)) => Some(t.clone()),
        _ => None,
    }
}

fn bind_materials(
    info: &mut Info,
    req: &Request,
    m: &Manifest,
    tree: &PackageTree,
    model: &ssx_content::model::Model,
    materials: &BTreeMap<String, ContentId>,
) {
    let mut content = None;
    for (k, gm) in model.materials.iter().enumerate() {
        let Some(id) = gm.name.as_ref().and_then(|n| materials.get(n)) else { continue };
        let texture = if id.namespace() == m.resource.name {
            match m.entry(id) {
                Some(Entry::File(f)) => tree
                    .read(f, ssx_content::limits::MAX_RECORD_BYTES)
                    .ok()
                    .and_then(|b| ssx_content::material::parse_toml(&b, f).ok())
                    .and_then(|d| diffuse(&d)),
                _ => None,
            }
        } else {
            let content = content.get_or_insert_with(|| crate::content::GameContent::of(&req.big_root));
            content
                .with_registry(|r| r.load(id))
                .ok()
                .and_then(|r| r.asset.into_value::<ssx_content::material::MaterialDef>())
                .and_then(|d| diffuse(&d))
        };
        info.bound.insert(k, (id.clone(), texture));
    }
}

fn rider_kind(u: Use) -> Option<Kind> {
    match u {
        Use::Character => Some(Kind::Character),
        Use::Gear => Some(Kind::Gear),
        Use::Board => Some(Kind::Board),
        _ => None,
    }
}

pub(in crate::content::modtool) fn entries_naming(m: &Manifest, kind: Kind, rel: &str) -> Vec<ContentId> {
    let model =
        |f: &str| ssx_content::model::FORMATS.iter().any(|e| f.to_ascii_lowercase().ends_with(&format!(".{e}")));
    m.ids_of(kind)
        .filter(|id| match m.entry(id) {
            Some(Entry::File(f)) => f == rel && model(f),
            Some(Entry::Files(files)) => files.get("model").is_some_and(|f| f == rel),
            None => false,
        })
        .cloned()
        .collect()
}

fn naming_entries(
    info: &mut Info,
    req: &Request,
    at: &Located,
    tree: &PackageTree,
    content: &crate::content::GameContent,
    mounting: Mounting,
) -> Option<(String, Vec<ContentId>)> {
    let kind = rider_kind(req.use_)?;
    let unbound = "its glTF materials are mapped onto the character family as a ride maps a look without [materials]";
    if !at.manifest {
        let message = format!("no resource.toml in a folder above the file: no entry names it, so {unbound}");
        info.push(Severity::Note, &at.rel, (0, 0), message);
        return None;
    }
    let what = "a rider's model is read with the entries of its package that name it";
    let m = manifest(info, at, tree, what)?;
    for other in crate::content::characters::RIDER_KINDS.into_iter().filter(|k| *k != kind) {
        for id in entries_naming(&m, other, &at.rel) {
            let message =
                format!("{id} names this file as a {}: read it with --use {}", other.as_str(), other.as_str());
            info.push(Severity::Note, MANIFEST_FILE, (0, 0), message);
        }
    }
    let ids = entries_naming(&m, kind, &at.rel);
    if ids.is_empty() {
        let message = format!("no {} entry of the package names this file: {unbound}", kind.as_str());
        info.push(Severity::Note, MANIFEST_FILE, (0, 0), message);
        return None;
    }
    if mounting == Mounting::Mounted {
        return Some((m.resource.name, ids));
    }
    match ssx_content::PackageSource::open(&at.root) {
        Ok(source) => {
            let all = m.add.keys().chain(m.overrides.keys()).cloned().collect();
            content.swap_dev_package(None, source, all);
            Some((m.resource.name, ids))
        }
        Err(e) => {
            info.push(Severity::Error, MANIFEST_FILE, (0, 0), format!("the package does not mount: {e}"));
            None
        }
    }
}

fn rider(
    info: &mut Info,
    req: &Request,
    at: &Located,
    tree: &PackageTree,
    model: &ssx_content::model::Model,
    mounting: Mounting,
) {
    use crate::content::characters::LookSource;
    let content = crate::content::GameContent::of(&req.big_root);
    let Some((package, ids)) = naming_entries(info, req, at, tree, &content, mounting) else {
        let Some(kind) = requested_kind(info, req, at) else { return };
        let kind_name = req.use_.name();
        let id = match format!("{}:{kind_name}/model_info", ssx_content::id::PORT_NAMESPACE).parse::<ContentId>() {
            Ok(id) => id,
            Err(e) => return info.push(Severity::Error, &at.rel, (0, 0), e.to_string()),
        };
        // PORT(choice): a file no entry names is bound under the label `ava:<kind>/model_info`: the id only names the
        // look and its glTF images for drawing, no rule of the binding reads it; the console had no mod tools.
        let source = LookSource { source: "model info".into(), layer: ssx_content::Layer::ClientMods };
        let bound = Bound { id: &id, source: &source, kind, materials: &BTreeMap::new(), prefix: false };
        return bind(info, req, at, &content, model, &bound, true);
    };
    if ids.len() > 1 {
        let names: Vec<&str> = ids.iter().map(ContentId::as_str).collect();
        let message = format!(
            "{} entries name this file ({}): each is bound; the look and materials shown are {}'s",
            ids.len(),
            names.join(", "),
            ids[0]
        );
        info.push(Severity::Note, MANIFEST_FILE, (0, 0), message);
    }
    let source = LookSource { source: package, layer: ssx_content::Layer::ClientMods };
    for (i, id) in ids.iter().enumerate() {
        let record = match id.kind() {
            Kind::Character => content.character_def(id).map(|d| (d.value.materials, None)),
            _ => content.item_def(id).map(|d| (d.value.materials, Some(d.value.slot))),
        };
        let (materials, slot) = match record {
            Ok(r) => r,
            Err(e) => {
                info.push(Severity::Error, MANIFEST_FILE, (0, 0), format!("{id}: its record: {e}"));
                continue;
            }
        };
        let Some(kind) = entry_kind(info, req, at, id, slot) else { continue };
        if i == 0 {
            info.look_id = Some(id.clone());
            info.look_gear_type = slot.filter(|_| id.kind() == Kind::Gear).map(str::to_string);
        }
        let bound = Bound { id, source: &source, kind, materials: &materials, prefix: ids.len() > 1 };
        bind(info, req, at, &content, model, &bound, i == 0);
    }
}

fn requested_kind(info: &mut Info, req: &Request, at: &Located) -> Option<LookKind> {
    match req.use_ {
        Use::Character => Some(LookKind::Character),
        Use::Board => Some(LookKind::Board),
        _ => {
            let types: Vec<&str> = ssx_content::rider::GEAR_TYPES.iter().map(|(n, _, _)| *n).collect();
            match req.gear_type.as_deref().and_then(ssx_content::rider::gear_type) {
                Some(("board", _, _)) => {
                    let message = "--gear-type board is a board item: read its model with --use board".to_string();
                    info.push(Severity::Error, &at.rel, (0, 0), message);
                    None
                }
                Some((_, _, slots)) => Some(LookKind::Gear(slots)),
                None => {
                    let message = format!(
                        "a gear item's model is bound with its GearItemType (gear.toml's slot): --gear-type one of {}",
                        types.join(", ")
                    );
                    info.push(Severity::Error, &at.rel, (0, 0), message);
                    None
                }
            }
        }
    }
}

fn entry_kind(info: &mut Info, req: &Request, at: &Located, id: &ContentId, slot: Option<&str>) -> Option<LookKind> {
    let Some(slot) = slot else { return Some(LookKind::Character) };
    if id.kind() == Kind::Board {
        return Some(LookKind::Board);
    }
    if let Some(asked) = req.gear_type.as_deref().filter(|g| *g != slot) {
        let message =
            format!("{id}: its record's slot {slot} binds the look as a ride binds it, not --gear-type {asked}");
        info.push(Severity::Note, &at.rel, (0, 0), message);
    }
    match ssx_content::rider::gear_type(slot) {
        Some(("board", _, _)) => {
            let message = format!("{id}: its record's slot is board: a board item's look is read with --use board");
            info.push(Severity::Error, MANIFEST_FILE, (0, 0), message);
            None
        }
        Some((_, _, slots)) => Some(LookKind::Gear(slots)),
        None => {
            info.push(Severity::Error, MANIFEST_FILE, (0, 0), format!("{id}: {slot}: not a GearItemType"));
            None
        }
    }
}

struct Bound<'a> {
    id: &'a ContentId,
    source: &'a crate::content::characters::LookSource,
    kind: LookKind,
    materials: &'a BTreeMap<String, ContentId>,
    prefix: bool,
}

fn bind(
    info: &mut Info,
    req: &Request,
    at: &Located,
    content: &crate::content::GameContent,
    model: &ssx_content::model::Model,
    b: &Bound<'_>,
    shown: bool,
) {
    let (look, found) = super::super::rider::bound_look(
        content,
        b.id,
        b.source,
        std::sync::Arc::new(model.clone()),
        b.kind,
        b.materials,
        req.face.as_deref(),
    );
    let found = found.into_iter().map(|(s, m)| (s, if b.prefix { format!("{}: {m}", b.id) } else { m })).collect();
    info.push_all(&at.rel, found);
    if !shown {
        return;
    }
    info.look =
        look.map(|l| l.parts.iter().map(|p| (p.slot.to_string(), p.lod, p.palette.len(), p.face_offsets)).collect());
    for (k, gm) in model.materials.iter().enumerate() {
        let Some(id) = gm.name.as_ref().and_then(|n| b.materials.get(n)) else { continue };
        let texture = content.material(id, MaterialUse::Riders).ok().and_then(|f| diffuse(&f.value));
        info.bound.insert(k, (id.clone(), texture));
    }
}
