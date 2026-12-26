use std::path::{Path, PathBuf};
use std::sync::Arc;

use ssx_content::check::{Finding, Severity};
use ssx_content::live::view::{Subject, Worn};
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::map::PropLook;
use ssx_content::path::PackageTree;
use ssx_content::{BASE_NAMESPACE, ContentId, Kind, PackageSource};

use super::super::model_info::{self, Info, Located, Mounting, Use, entries_naming, ids_of_file};
use super::reply::finding;
use super::request::Request;
use crate::content::GameContent;
use crate::content::dev::{DevMount, Refresh};
use crate::content::resolve::MaterialUse;

const LISTED_NODES: usize = 20;

pub struct Options {
    pub package: PathBuf,
    pub big_root: PathBuf,
    pub app_dir: PathBuf,
    pub dlc: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Draw {
    Subject(Subject),
    MapProp { map: ContentId, node: String },
}

impl std::fmt::Display for Draw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Draw::Subject(s) => s.fmt(f),
            Draw::MapProp { map, node } => write!(f, "{map} prop {}", ssx_core::text::quoted(node)),
        }
    }
}

pub struct Prepared {
    pub draw: Option<Draw>,
    pub findings: Vec<Finding>,
}

pub struct Session {
    big_root: PathBuf,
    root: PathBuf,
    content: Arc<GameContent>,
    mount: DevMount,
    career: Option<(u64, Refusals)>,
}

type Refusals = Arc<Vec<(ContentId, String)>>;

fn shown(p: &Path) -> String {
    ssx_core::text::shown_max(&p.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string()
}

impl Session {
    pub fn open(o: &Options) -> Result<(Session, Vec<Finding>), String> {
        let root = std::path::absolute(&o.package).map_err(|e| format!("{}: {e}", shown(&o.package)))?;
        let m = std::fs::symlink_metadata(&root).map_err(|e| format!("{}: {e}", shown(&root)))?;
        if m.file_type().is_symlink() || !m.is_dir() {
            return Err(format!("{}: --package names a package folder (not a link)", shown(&root)));
        }
        let name = PackageSource::open(&root).map_err(|e| format!("{}: {e}", shown(&root)))?.manifest.resource.name;
        let content = GameContent::of(&o.big_root);
        let mut findings = Vec::new();
        let dlc = content.mount_dlc(&o.dlc);
        if !dlc.mounted.is_empty() {
            let names: Vec<&str> = dlc.mounted.iter().map(|d| d.name.as_str()).collect();
            findings.push(finding(Severity::Note, format!("DLC packages mounted: {}", names.join(", "))));
        }
        let mods = content.mount_client_mods_except(&o.app_dir, Some(&name));
        if let Some(e) = &mods.list_error {
            findings.push(finding(Severity::Warning, format!("the client mods' list: {e} (none mounted)")));
        }
        if !mods.mounted.is_empty() {
            let names: Vec<&str> = mods.mounted.iter().map(|m| m.name.as_str()).collect();
            let message = format!("client mods mounted beside the package: {}", names.join(", "));
            findings.push(finding(Severity::Note, message));
        }
        let mounted = mods.mounted.iter().map(|m| (m.name.clone(), m.version)).collect();
        let mount = DevMount::new(&root, mounted);
        let mut s = Session { big_root: o.big_root.clone(), root, content, mount, career: None };
        match s.refresh() {
            Ok(more) | Err(more) => findings.extend(more),
        }
        Ok((s, findings))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn refresh(&mut self) -> Result<Vec<Finding>, Vec<Finding>> {
        match self.mount.refresh(&self.content) {
            Refresh::Unchanged => Ok(Vec::new()),
            Refresh::Reloaded { ids } => {
                let name = self.mount.name().unwrap_or_default();
                Ok(vec![finding(Severity::Note, format!("{name} read and mounted ({ids} ids changed)"))])
            }
            Refresh::Broken(reasons) => Err(reasons
                .into_iter()
                .map(|r| finding(Severity::Error, format!("the package as saved does not mount: {r}")))
                .collect()),
        }
    }

    pub fn prepare(&mut self, req: &Request) -> Prepared {
        let mut findings = match self.refresh() {
            Ok(f) => f,
            Err(f) => return Prepared { draw: None, findings: f },
        };
        let career = match rider_kind(req.use_) {
            Some(_) => match self.career() {
                Ok(c) => Some(c),
                Err(e) => {
                    findings.push(Finding { file: MANIFEST_FILE.into(), ..finding(Severity::Error, e) });
                    return Prepared { draw: None, findings };
                }
            },
            None => None,
        };
        let draw = self.bind(req, career.as_ref().map(|c| c.as_slice()), &mut findings);
        let refused = findings.iter().any(|f| f.severity == Severity::Error);
        Prepared { draw: draw.filter(|_| !refused), findings }
    }

    fn career(&mut self) -> Result<Refusals, String> {
        let generation = self.content.generation();
        if let Some((g, refused)) = &self.career
            && *g == generation
        {
            return Ok(refused.clone());
        }
        let mut db = crate::career::CareerDb::load_disc(&self.big_root)
            .map_err(|e| format!("the disc's career records cannot be read ({e:#}): riders are not drawn"))?;
        let refused = Arc::new(crate::content::characters::career::apply(&self.big_root, &mut db));
        self.career = Some((generation, refused.clone()));
        Ok(refused)
    }

    fn bind(&self, req: &Request, career: Option<&[(ContentId, String)]>, findings: &mut Vec<Finding>) -> Option<Draw> {
        let manifest = self.manifest(findings)?;
        let rider_kind = rider_kind(req.use_);
        let rider_entry = match rider_kind {
            Some(kind) => {
                Some(choose(entries_naming(&manifest, kind, &req.model), req.entry.as_ref(), kind, findings)?)
            }
            None => None,
        };
        if let Some(entry) = &rider_entry {
            let what = if manifest.add.contains_key(entry) {
                "is not added"
            } else {
                "its record is not used (the disc's is)"
            };
            for (_, why) in career.unwrap_or_default().iter().filter(|(id, _)| id == entry) {
                let message = format!("{entry} {what}: {why}");
                findings.push(Finding {
                    file: MANIFEST_FILE.into(),
                    id: Some(entry.clone()),
                    ..finding(Severity::Error, message)
                });
            }
        }
        let face = match (&rider_entry, req.use_) {
            (Some(id), Use::Character) => self.face_of(id),
            _ => req.rider.as_ref().and_then(|r| self.face_of(r)),
        };
        let mreq = model_info::Request {
            file: self.root.join(&req.model),
            use_: req.use_,
            big_root: self.big_root.clone(),
            face,
            gear_type: None,
        };
        let at = Located { root: self.root.clone(), rel: req.model.clone(), manifest: true };
        let info = model_info::read_at(&mreq, at, Mounting::Mounted);
        findings.extend(info.findings.iter().cloned());
        if req.use_ != Use::Map {
            let lods = info.inspection.as_ref().and_then(|i| i.result.as_ref().ok()).map(|m| m.lods.len())?;
            if req.lod >= lods {
                let message =
                    format!("LOD {} asked; the file has {lods} LODs (0 … {})", req.lod, lods.saturating_sub(1));
                findings.push(Finding { file: req.model.clone(), ..finding(Severity::Error, message) });
                return None;
            }
        }
        let draw = match req.use_ {
            Use::Static => {
                let ids = ids_of_file(&manifest, Kind::Model, &req.model);
                let model = choose(ids, req.entry.as_ref(), Kind::Model, findings)?;
                Draw::Subject(Subject::Model { model, material: req.material.clone() })
            }
            Use::Object => {
                let ids: Vec<ContentId> = info.objects.iter().filter(|o| o.as_model).map(|o| o.id.clone()).collect();
                Draw::Subject(Subject::Object { object: choose(ids, req.entry.as_ref(), Kind::Object, findings)? })
            }
            Use::Character => Draw::Subject(Subject::Rider { rider: rider_entry?, items: Vec::new() }),
            Use::Gear | Use::Board => {
                Draw::Subject(Subject::Item { item: Worn::Content(rider_entry?), rider: req.rider.clone() })
            }
            Use::Map => self.map_prop(req, &info, findings)?,
        };
        self.view_notes(req, &info, &draw, findings);
        Some(draw)
    }

    fn manifest(&self, findings: &mut Vec<Finding>) -> Option<Manifest> {
        let read = PackageTree::open(&self.root)
            .and_then(|t| t.read(MANIFEST_FILE, ssx_content::limits::MAX_MANIFEST_BYTES as u64))
            .map_err(|e| e.to_string());
        let parsed =
            read.and_then(|b| Manifest::parse_bytes(&b, &self.root.join(MANIFEST_FILE)).map_err(|e| e.to_string()));
        parsed.map_err(|e| findings.push(Finding { file: MANIFEST_FILE.into(), ..finding(Severity::Error, e) })).ok()
    }

    fn face_of(&self, rider: &ContentId) -> Option<String> {
        if rider.namespace() == BASE_NAMESPACE {
            return Some(rider.path().to_string());
        }
        let def = self.content.character_def(rider).ok()?;
        crate::content::characters::look::face_set(rider, &def.value)
    }

    fn map_prop(&self, req: &Request, info: &Info, findings: &mut Vec<Finding>) -> Option<Draw> {
        let read = info.map.as_ref()?;
        let maps: Vec<ContentId> = read.maps.iter().filter(|m| m.2).map(|m| m.0.clone()).collect();
        let map = choose(maps, req.entry.as_ref(), Kind::Map, findings)?;
        let props = read.definition.as_ref().map(|d| &d.props[..]).unwrap_or_default();
        let listed = || {
            let names: Vec<&str> = props.iter().take(LISTED_NODES).map(|p| p.node.as_str()).collect();
            let more = props.len().saturating_sub(LISTED_NODES);
            match (names.is_empty(), more) {
                (true, _) => "the map has no prop".to_string(),
                (false, 0) => format!("its props: {}", names.join(", ")),
                (false, n) => format!("its props: {} and {n} more", names.join(", ")),
            }
        };
        let not_alone = "a map's terrain, collision, rails and volumes are drawn by a level (ride the map with \
                         --mod-dev), not alone; a preview draws one prop";
        let Some(node) = req.node.clone() else {
            let message = format!("the map use draws one prop: name its node ({}); {not_alone}", listed());
            findings.push(finding(Severity::Error, message));
            return None;
        };
        let Some(prop) = props.iter().find(|p| p.node == node) else {
            let ty = read.scene.as_ref().and_then(|s| {
                let k = (0..s.nodes.len()).find(|&k| s.path(k) == node)?;
                Some(read.types.get(k).cloned().flatten().unwrap_or_else(|| "a group".into()))
            });
            let what = match ty {
                Some(t) => format!("{} is {t}, not a prop", ssx_core::text::quoted(&node)),
                None => format!("no node {} in the scene", ssx_core::text::quoted(&node)),
            };
            findings.push(finding(Severity::Error, format!("{what} ({}); {not_alone}", listed())));
            return None;
        };
        if let PropLook::Mesh { .. } = prop.look
            && req.lod > 0
        {
            let message = format!("{node}: a map's own mesh has one LOD (LOD 0); LOD {} was asked", req.lod);
            findings.push(finding(Severity::Error, message));
            return None;
        }
        Some(Draw::MapProp { map, node })
    }

    fn view_notes(&self, req: &Request, info: &Info, draw: &Draw, findings: &mut Vec<Finding>) {
        let (use_, mut ids): (MaterialUse, Vec<ContentId>) = match req.use_ {
            Use::Character | Use::Gear | Use::Board => (MaterialUse::Riders, Vec::new()),
            _ => (MaterialUse::Objects, Vec::new()),
        };
        ids.extend(info.bound.values().map(|(id, _)| id.clone()));
        ids.extend(req.material.iter().cloned());
        if let Draw::MapProp { map, node } = draw
            && let Ok(found) = self.content.map(map)
            && let Some(m) =
                found.value.definition.props.iter().find(|p| p.node == *node).and_then(|p| p.material.clone())
        {
            ids.push(m);
        }
        ids.sort();
        ids.dedup();
        for id in ids {
            let Ok(found) = self.content.material(&id, use_) else { continue };
            if let Some(note) = crate::content::view::material_check_note(&found.value) {
                let message =
                    format!("{id}: {note}; drawn here: a preview is no session, so no server's policy applies");
                findings.push(finding(Severity::Note, message));
            }
        }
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

fn choose(
    ids: Vec<ContentId>,
    wanted: Option<&ContentId>,
    kind: Kind,
    findings: &mut Vec<Finding>,
) -> Option<ContentId> {
    let kind = kind.as_str();
    if let Some(w) = wanted {
        if ids.contains(w) {
            return Some(w.clone());
        }
        let message = format!("entry {w}: not among the package's {kind} entries that draw this file");
        findings.push(Finding { file: MANIFEST_FILE.into(), ..finding(Severity::Error, message) });
        return None;
    }
    match ids.len() {
        0 => {
            let message = format!(
                "no {kind} entry of the package draws this file: a preview draws what the game draws, an entry by its id"
            );
            findings.push(Finding { file: MANIFEST_FILE.into(), ..finding(Severity::Error, message) });
            None
        }
        1 => ids.into_iter().next(),
        n => {
            let names: Vec<&str> = ids.iter().map(ContentId::as_str).collect();
            let message = format!(
                "{n} {kind} entries draw this file ({}): {} is drawn; name one with entry",
                names.join(", "),
                ids[0]
            );
            findings.push(Finding { file: MANIFEST_FILE.into(), ..finding(Severity::Note, message) });
            ids.into_iter().next()
        }
    }
}
