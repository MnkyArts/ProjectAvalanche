use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use anyhow::Result;
use ssx_content::check::{Checked, Severity, check_package};
use ssx_content::id::{BASE_NAMESPACE, PORT_NAMESPACE};
use ssx_content::install::{ArchiveIndex, StagedArchive};
use ssx_content::limits::MAX_FILE_BYTES;
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::texture::{self, Shape};
use ssx_content::zip::INDEX_FILE;
use ssx_content::{ContentHash, ContentId, Kind, PackageSource};

use super::super::export::{EXPORTS_FILE, parse_exports};
use super::super::mods::MODS_DIR;
use super::super::textures::DiscTextures;
use super::super::{DataDirs, catalogue, hash};
use crate::content::GameContent;

pub const MIN_REFUSED_BYTES: u64 = 64;

pub struct CheckOptions<'a> {
    pub data: &'a Path,
    pub app_dir: &'a Path,
    pub with: &'a [PathBuf],
    pub texture_limits: texture::Limits,
    pub shader_check: Option<&'a Path>,
    pub script_check: Option<&'a Path>,
    pub map_check: Option<&'a Path>,
    pub dlc: Option<&'a Path>,
}

pub struct Report {
    pub checked: Checked,
    pub hashed: usize,
    pub short: usize,
    pub archive: Option<Archive>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    pub prefix: String,
    pub index: ArchiveIndexState,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveIndexState {
    Absent,
    Matches,
    Differs,
}

impl ArchiveIndexState {
    pub fn word(self) -> &'static str {
        match self {
            ArchiveIndexState::Absent => "absent",
            ArchiveIndexState::Matches => "matches",
            ArchiveIndexState::Differs => "differs",
        }
    }
}

const MAX_INDEX_PROBLEMS_SHOWN: usize = 100;

pub(super) fn push(c: &mut Checked, severity: Severity, file: &str, at: (usize, usize), message: String) {
    c.push(severity, file, at, message);
}

pub(super) fn push_for(
    c: &mut Checked,
    id: &ContentId,
    severity: Severity,
    file: &str,
    at: (usize, usize),
    message: String,
) {
    c.push_for(id, severity, file, at, message);
}

pub(super) fn push_in(
    c: &mut Checked,
    id: Option<&ContentId>,
    severity: Severity,
    file: &str,
    at: (usize, usize),
    message: String,
) {
    match id {
        Some(id) => c.push_for(id, severity, file, at, message),
        None => c.push(severity, file, at, message),
    }
}

pub fn check(dir: &Path, opts: &CheckOptions<'_>) -> Result<Report> {
    let mut c = check_package(dir, &opts.texture_limits);
    let (hashed, short) = refuse_base_bytes(&mut c, opts);
    if let Some(m) = c.manifest.clone() {
        check_ids(&mut c, &m, opts);
        super::tracks::check(&mut c, &m, dir, &crate::setup::big_root(opts.data), opts.app_dir);
        super::rider::check(&mut c, &m, dir, &crate::setup::big_root(opts.data), opts.app_dir);
        super::scripts::check(&mut c, &m, opts.script_check);
        let others = super::tricks::other_dirs(opts.app_dir, opts.with);
        super::map_start::check(&mut c, &crate::setup::big_root(opts.data), &others, opts.map_check);
        super::movie::check(&mut c, dir);
        super::data::check(&mut c, &m, dir, &crate::setup::big_root(opts.data), opts.dlc);
        super::lua_overrides::check(&mut c, &m, dir, &crate::setup::big_root(opts.data));
        super::data::check_earlier(&mut c, &m, dir, &crate::setup::big_root(opts.data));
        super::render_recipes::check(&mut c, &m, dir, &crate::setup::big_root(opts.data));
    }
    c.findings.sort_by(|a, b| (&a.file, a.line, a.column, a.severity).cmp(&(&b.file, b.line, b.column, b.severity)));
    Ok(Report { checked: c, hashed, short, archive: None })
}

pub fn check_archive(zip: &Path, opts: &CheckOptions<'_>) -> Result<Report> {
    check_archive_with(zip, opts, |_, _| ()).map(|(report, _)| report)
}

pub fn check_archive_with<T>(
    zip: &Path,
    opts: &CheckOptions<'_>,
    read: impl FnOnce(&Report, &StagedArchive) -> T,
) -> Result<(Report, Option<T>)> {
    // PORT(choice): the payload is staged in a fresh hidden folder (`.check-<pid>-<time>-<n>`) of the system's
    // temporary folder (`std::env::temp_dir`: TMPDIR, TEMP), removed after the check, up to the package limits (2 GiB,
    // 65 536 entries); not in the app folder's `Mods/` where an install stages, as the check reads every folder there as
    // an installed package (the required packages, the tricks' and maps' others). The console had no packages.
    let staged = match ssx_content::install::stage_zip(zip, &std::env::temp_dir()) {
        Ok(s) => s,
        Err(e) => {
            let mut checked = Checked::default();
            push(&mut checked, Severity::Error, "", (0, 0), e.to_string());
            return Ok((Report { checked, hashed: 0, short: 0, archive: None }, None));
        }
    };
    let mut report = check(staged.root(), opts)?;
    let c = &mut report.checked;
    let index = match &staged.index {
        ArchiveIndex::Absent => {
            let message = format!(
                "the archive has no {INDEX_FILE} (the content index `mod pack` writes): its files are not compared with \
                 one"
            );
            push(c, Severity::Note, "", (0, 0), message);
            ArchiveIndexState::Absent
        }
        ArchiveIndex::Matches => ArchiveIndexState::Matches,
        ArchiveIndex::Differs(problems) => {
            for (file, problem) in problems.iter().take(MAX_INDEX_PROBLEMS_SHOWN) {
                push(c, Severity::Error, file, (0, 0), problem.clone());
            }
            if problems.len() > MAX_INDEX_PROBLEMS_SHOWN {
                let message =
                    format!("{} more disagreements with {INDEX_FILE}", problems.len() - MAX_INDEX_PROBLEMS_SHOWN);
                push(c, Severity::Error, INDEX_FILE, (0, 0), message);
            }
            ArchiveIndexState::Differs
        }
    };
    for f in c.findings.iter_mut().filter(|f| !f.file.is_empty()) {
        f.file = format!("{}{}", staged.prefix, f.file);
    }
    c.findings.sort_by(|a, b| (&a.file, a.line, a.column, a.severity).cmp(&(&b.file, b.line, b.column, b.severity)));
    let bytes = staged.files.values().map(|(size, _)| size).sum();
    report.archive = Some(Archive { prefix: staged.prefix.clone(), index, files: staged.files.len(), bytes });
    let read = read(&report, &staged);
    report.checked.tree = None;
    drop(staged);
    Ok((report, Some(read)))
}

fn refuse_base_bytes(c: &mut Checked, opts: &CheckOptions<'_>) -> (usize, usize) {
    let mut known: HashMap<ContentHash, String> = HashMap::new();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    match hash::ensure_index(opts.data, threads) {
        Ok(index) => {
            for (path, (_, h)) in &index.entries {
                known.entry(*h).or_insert_with(|| format!("the disc's {path} ({})", hash::INDEX_FILE));
            }
        }
        Err(e) => push(
            c,
            Severity::Error,
            "",
            (0, 0),
            format!("the disc's content index cannot be read ({e:#}): disc bytes are not checked"),
        ),
    }
    let exports = opts.app_dir.join(EXPORTS_FILE);
    match std::fs::read_to_string(&exports) {
        Ok(text) => match parse_exports(&text) {
            Ok(rows) => {
                for r in rows {
                    known
                        .entry(r.hash)
                        .or_insert_with(|| format!("your export of {} ({}, {EXPORTS_FILE})", r.id, r.file));
                }
            }
            Err(e) => push(
                c,
                Severity::Error,
                "",
                (0, 0),
                format!("{}: {e}: exported bytes are not checked", exports.display()),
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            push(c, Severity::Error, "", (0, 0), format!("{}: {e}: exported bytes are not checked", exports.display()))
        }
    }
    let Some(tree) = c.tree.take() else { return (0, 0) };
    let (mut hashed, mut short) = (0, 0);
    let files: Vec<String> = tree.files().map(str::to_string).collect();
    for f in files {
        if tree.size(&f).unwrap_or(0) < MIN_REFUSED_BYTES {
            short += 1;
            continue;
        }
        match tree.copy_to(&f, MAX_FILE_BYTES, &mut std::io::sink()) {
            Ok((_, hash)) => {
                hashed += 1;
                if let Some(what) = known.get(&hash) {
                    let message = format!(
                        "the same bytes as {what}: a mod may name the game's content by id, never contain it or an \
                         export of it"
                    );
                    push(c, Severity::Error, &f, (0, 0), message);
                }
            }
            Err(e) => push(c, Severity::Error, &f, (0, 0), e.to_string()),
        }
    }
    c.tree = Some(tree);
    (hashed, short)
}

struct Other {
    manifest: Manifest,
}

fn other_packages(c: &mut Checked, opts: &CheckOptions<'_>) -> BTreeMap<String, Other> {
    let mut out = BTreeMap::new();
    for dir in ssx_content::install::package_folders(&opts.app_dir.join(MODS_DIR)) {
        if let Ok(p) = PackageSource::open(&dir) {
            out.insert(p.manifest.resource.name.clone(), Other { manifest: p.manifest });
        }
    }
    for dir in opts.with {
        match PackageSource::open(dir) {
            Ok(p) => {
                out.insert(p.manifest.resource.name.clone(), Other { manifest: p.manifest });
            }
            Err(e) => push(c, Severity::Error, "", (0, 0), format!("--with {}: {e}", dir.display())),
        }
    }
    out
}

fn check_ids(c: &mut Checked, m: &Manifest, opts: &CheckOptions<'_>) {
    let others = other_packages(c, opts);
    let mut required: BTreeMap<&str, &Manifest> = BTreeMap::new();
    for dep in &m.dependencies.require {
        let at = m.positions.requires.get(&dep.name).copied().unwrap_or((0, 0));
        match others.get(&dep.name) {
            Some(o) if dep.req.matches(o.manifest.resource.version) => {
                required.insert(&dep.name, &o.manifest);
            }
            Some(o) => {
                let v = &o.manifest.resource.version;
                push(
                    c,
                    Severity::Error,
                    MANIFEST_FILE,
                    at,
                    format!("requires {} {}; the one found is {v}", dep.name, dep.req),
                );
            }
            None => {
                let message = format!("requires {}, which is neither installed nor given with --with", dep.name);
                push(c, Severity::Error, MANIFEST_FILE, at, message);
            }
        }
    }
    let targets: Vec<(&ContentId, (usize, usize), &str)> = m
        .overrides
        .keys()
        .map(|id| (id, m.positions.entries.get(id).copied().unwrap_or((0, 0)), "[override]"))
        .chain(m.patches.keys().map(|id| (id, m.positions.patches.get(id).copied().unwrap_or((0, 0)), "[patch]")))
        .collect();
    let m4_ids: Vec<ContentId> = super::m4::named_ids(c).into_iter().chain(super::audio::named_ids(c)).collect();
    let base_kinds: BTreeSet<Kind> = targets
        .iter()
        .map(|(id, ..)| *id)
        .chain(c.references.iter().map(|r| &r.id))
        .chain(m4_ids.iter())
        .filter(|id| id.namespace() == BASE_NAMESPACE)
        .map(ContentId::kind)
        .collect();
    let (base, dlc_mounted) = base_ids(c, opts, &base_kinds);
    let disc = base_kinds.contains(&Kind::Texture).then(|| DiscTextures::index(&crate::setup::big_root(opts.data)));
    for (id, at, section) in targets {
        let ns = id.namespace();
        let known = if ns == BASE_NAMESPACE {
            base.as_ref().map(|b| b.contains(id))
        } else if ns == PORT_NAMESPACE {
            use ssx_content::Source;
            Some(
                *id == ssx_content::sky::scattering_id()
                    || super::m6::is_port_id(id)
                    || super::super::markers::PortMarkers.has(id)
                    || super::super::fmv::port::is_slot(id),
            )
        } else if ns == m.resource.name {
            Some(m.add.contains_key(id))
        } else if let Some(o) = required.get(ns) {
            Some(o.add.contains_key(id))
        } else {
            let message = format!("{section} {id}: names {ns}'s content, but [dependencies] does not require {ns}");
            push_for(c, id, Severity::Error, MANIFEST_FILE, at, message);
            continue;
        };
        match known {
            Some(true) => {
                if let Some(note) = super::super::fmv::port::slot_note(id) {
                    push_for(c, id, Severity::Note, MANIFEST_FILE, at, format!("{section} {id}: {note}"));
                }
            }
            Some(false) => {
                let whose = match ns {
                    BASE_NAMESPACE if dlc_mounted == 0 => {
                        "the base game has no such id (`ssx-assets content ids` lists \
                                                           them; no DLC package was mounted: a DLC's ids need it in \
                                                           `<app dir>/DLC` or `--dlc`)"
                            .to_string()
                    }
                    BASE_NAMESPACE => "the base game and its DLC packages have no such id (`ssx-assets content ids` \
                                       lists them)"
                        .to_string(),
                    PORT_NAMESPACE => "the port's own content is `ava:sky/scattering`, its built views \
                                       (`ava:ui/views/ava_*`), its popups, view models and data definitions \
                                       (`ava:ui/popups/ava_*`, `ava:ui/viewmodels/ava*`, \
                                       `ava:ui/viewmodels/datadefinitions/ava*`), strings \
                                       (`ava:string/txt_ava_*`), markers \
                                       (`ava:marker/{ring, cylinder, arrow, chevron, beam, gate}`) and its movie \
                                       slot (`ava:movie/fe_background`)"
                        .to_string(),
                    _ => format!("{ns}'s [add] has no such id"),
                };
                push_for(c, id, Severity::Error, MANIFEST_FILE, at, format!("{section} {id}: {whose}"));
            }
            None => {}
        }
    }
    super::records::check(c, m, &crate::setup::big_root(opts.data), base.as_ref());
    super::maps::check(c, &crate::setup::big_root(opts.data), base.as_ref());
    super::anims::check(c, &crate::setup::big_root(opts.data));
    super::tricks::check(c, &crate::setup::big_root(opts.data), &super::tricks::other_dirs(opts.app_dir, opts.with));
    super::m4::check(c, m, &crate::setup::big_root(opts.data), base.as_ref(), opts.shader_check);
    super::audio::check(c, m, &crate::setup::big_root(opts.data), base.as_ref());
    super::m6::check(c, m, &crate::setup::big_root(opts.data));
    super::flow::check(c, m, &crate::setup::big_root(opts.data));
    if let Some(Ok(disc)) = &disc {
        fit_base_textures(c, m, disc, &crate::setup::big_root(opts.data));
    } else if let Some(Err(e)) = &disc {
        push(
            c,
            Severity::Error,
            "",
            (0, 0),
            format!("the disc's textures cannot be indexed ({e:#}): texture shapes are not checked"),
        );
    }
}

fn base_ids(c: &mut Checked, opts: &CheckOptions<'_>, kinds: &BTreeSet<Kind>) -> (Option<BTreeSet<ContentId>>, usize) {
    if kinds.is_empty() {
        return (Some(BTreeSet::new()), 0);
    }
    let (big, disc) = (opts.data.join("big"), opts.data.join("disc"));
    let only = (kinds.len() == 1).then(|| kinds.first().copied()).flatten();
    let content = opts.dlc.map(|_| GameContent::of(&big));
    let mounted = opts.dlc.zip(content.as_ref()).map(|(root, content)| content.mount_dlc(root));
    let listed = catalogue(&DataDirs { big: &big, disc: &disc }, only).and_then(|mut ids| {
        if let Some((content, report)) = content.as_ref().zip(mounted.as_ref()) {
            super::super::records::add_dlc(&mut ids, content, report, &|k| only.is_none_or(|o| o == k))?;
        }
        Ok(ids)
    });
    let count = mounted.as_ref().map_or(0, |m| m.mounted.len());
    match listed {
        Ok(ids) => (Some(ids.rows.into_iter().map(|(id, _)| id).collect()), count),
        Err(e) => {
            let message = format!(
                "the base game's ids cannot be listed from {} ({e:#}): ids are not checked",
                opts.data.display()
            );
            push(c, Severity::Error, "", (0, 0), message);
            (None, count)
        }
    }
}

pub(crate) fn volume_sentence(id: &ContentId) -> String {
    format!("{id}: the post-FX colour cube is a volume, the postfx kind's data, not a texture a file replaces")
}

fn fit_base_textures(c: &mut Checked, m: &Manifest, disc: &DiscTextures, big_root: &Path) {
    let mut wanted = Vec::new();
    for (id, t) in c.textures.clone() {
        if id.namespace() != BASE_NAMESPACE || !m.overrides.contains_key(&id) {
            continue;
        }
        let at = m.positions.entries.get(&id).copied().unwrap_or((0, 0));
        match disc.shape(&id) {
            Ok(Some(Shape::Volume)) => push_for(c, &id, Severity::Error, MANIFEST_FILE, at, volume_sentence(&id)),
            Ok(Some(_)) => wanted.push((id, t, at)),
            Ok(None) => {}
            Err(e) => push_for(c, &id, Severity::Error, MANIFEST_FILE, at, format!("{id}: the disc's texture: {e:#}")),
        }
    }
    if wanted.is_empty() {
        return;
    }
    let ids = wanted.iter().map(|(id, ..)| id.clone()).collect();
    let uses = match super::texture::uses::uses_of_all(big_root, &ids) {
        Ok(u) => u,
        Err(e) => {
            for (id, _, at) in &wanted {
                push_for(c, id, Severity::Error, MANIFEST_FILE, *at, format!("{id}: its uses: {e:#}"));
            }
            return;
        }
    };
    let content = GameContent::of(big_root);
    for (id, t, at) in wanted {
        let Some(u) = uses.get(&id) else { continue };
        for (severity, message) in super::texture::check::package_findings(&content, &id, t.shape, t.kind, &t.levels, u)
        {
            push_for(c, &id, severity, MANIFEST_FILE, at, message);
        }
    }
}

#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod others_tests;
#[cfg(test)]
mod view_tests;
