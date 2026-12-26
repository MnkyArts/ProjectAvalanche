use std::path::Path;

use ssx_content::check::{Checked, Severity};
use ssx_content::data::{Mode, Problem, RecordSchema, check_table_with, check_text};
use ssx_content::limits::MAX_RECORD_BYTES;
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::path::PackageTree;
use ssx_content::{ContentId, Kind};

use super::check::{push, push_for};
use crate::content::data::DATA_KINDS as KINDS;
use crate::content::data::events::DiscEvents;
use crate::content::data::places::DiscPlaces;
use crate::content::data::store::DiscStore;
use crate::content::data::tuning::DiscTuning;

struct Disc {
    tuning: Option<DiscTuning>,
    events: Option<DiscEvents>,
    store: Option<DiscStore>,
    places: Option<DiscPlaces>,
    ge_drops: Option<crate::content::data::ge_drops::DiscGeDrops>,
    vault_records: Option<std::sync::Arc<crate::content::data::vault_records::DiscVaultRecords>>,
    big: std::path::PathBuf,
    patched: std::cell::RefCell<std::collections::BTreeMap<u32, Vec<String>>>,
}

impl Disc {
    fn schema(&self, id: &ContentId) -> Option<RecordSchema> {
        match id.kind() {
            Kind::Tuning | Kind::Scoring | Kind::Camera => self.tuning.as_ref()?.schema_of(id),
            Kind::Store => self.store.as_ref()?.schema_of(id),
            Kind::Peak | Kind::Range => self.places.as_ref()?.schema_of(id),
            Kind::GeDrop => self.ge_drops.as_ref()?.schema_of(id),
            Kind::Vault(_) => self.vault_records.as_ref()?.schema_of(id),
            _ => self.events.as_ref()?.schema_of(id),
        }
    }

    fn record(&self, id: &ContentId) -> Option<toml::Table> {
        match id.kind() {
            Kind::Tuning | Kind::Scoring | Kind::Camera => self.tuning.as_ref()?.record(id).ok(),
            Kind::Store => self.store.as_ref()?.record(id).ok(),
            Kind::Peak | Kind::Range => self.places.as_ref()?.record(id).ok(),
            Kind::GeDrop => self.ge_drops.as_ref()?.record(id).ok(),
            Kind::Vault(_) => self.vault_records.as_ref()?.record(id).ok(),
            _ => self.events.as_ref()?.record(id).ok(),
        }
    }

    fn rules(&self, id: &ContentId, table: &toml::Table) -> Vec<(String, String)> {
        use crate::content::data::ge_drops;
        match (id.kind(), &self.store, &self.ge_drops) {
            (Kind::Store, Some(s), _) => s.rules(id, table),
            (Kind::GeDrop, _, Some(g)) => {
                let meshes = |track: &str| ge_drops::track_meshes(&self.big, track).map_err(|e| format!("{e:#}"));
                let rules = ge_drops::unrouted(|| g.rules(&self.big, id, table, &meshes));
                if let (Some(key), Some(files)) = (g.key_of(id), &rules.files) {
                    self.patched.borrow_mut().insert(key, files.clone());
                }
                rules.refused
            }
            (Kind::Vault(_), _, _) => self.vault_records.as_ref().map(|v| v.rules(id, table)).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn check(&self, schema: &RecordSchema, bytes: &[u8], mode: Mode) -> Result<toml::Table, Vec<Problem>> {
        match &self.tuning {
            Some(t) => check_text(schema, bytes, mode, Some(&|g: &[u8; 16]| t.guid_class(g))),
            None => check_text(schema, bytes, mode, None),
        }
    }

    fn check_whole(&self, schema: &RecordSchema, table: &toml::Table) -> Vec<Problem> {
        let spans = ssx_content::data::spans::Spans::default();
        match &self.tuning {
            Some(t) => check_table_with(schema, table, &spans, Mode::Whole, Some(&|g: &[u8; 16]| t.guid_class(g))),
            None => check_table_with(schema, table, &spans, Mode::Whole, None),
        }
    }
}

pub(super) fn check(c: &mut Checked, m: &Manifest, dir: &Path, big: &Path, dlc: Option<&Path>) {
    let ours = |id: &ContentId| KINDS.contains(&id.kind());
    let added_kinds = crate::content::data::places::routed::ADDED_KINDS;
    for (id, _) in m.add.iter().filter(|(id, _)| ours(id) && !added_kinds.contains(&id.kind())) {
        let at = m.positions.entries.get(id).copied().unwrap_or((0, 0));
        let message = match id.kind() {
            Kind::Vault(_) => format!(
                "{id}: not added ({}); override or patch a disc record",
                crate::content::data::vault_records::added_why(id)
            ),
            _ => format!(
                "{id}: {} records are changed, not added (the game reads the disc's records by their keys); override \
                 or patch a disc record",
                id.kind()
            ),
        };
        push_for(c, id, Severity::Error, MANIFEST_FILE, at, message);
    }
    let (patched, places) = changes(c, m, dir, big);
    super::places::check(c, m, dir, big, &patched, &places, dlc);
}

type Changes = (std::collections::BTreeMap<u32, Vec<String>>, std::collections::BTreeMap<ContentId, toml::Table>);

fn changes(c: &mut Checked, m: &Manifest, dir: &Path, big: &Path) -> Changes {
    let ours = |id: &ContentId| KINDS.contains(&id.kind());
    let overrides: Vec<(&ContentId, &str)> = m
        .overrides
        .iter()
        .filter(|(id, _)| ours(id))
        .filter_map(|(id, e)| e.files().first().map(|f| (id, *f)))
        .collect();
    let patches: Vec<(&ContentId, &str)> =
        m.patches.iter().filter(|(id, _)| ours(id)).map(|(id, f)| (id, f.as_str())).collect();
    if overrides.is_empty() && patches.is_empty() {
        return Default::default();
    }
    let tree = match PackageTree::open(dir) {
        Ok(t) => t,
        Err(e) => {
            push(c, Severity::Error, MANIFEST_FILE, (0, 0), e.to_string());
            return Default::default();
        }
    };
    let wants = |kinds: &[Kind]| overrides.iter().chain(&patches).any(|(id, _)| kinds.contains(&id.kind()));
    let load_note = |c: &mut Checked, what: &str, e: anyhow::Error| {
        push(
            c,
            Severity::Error,
            MANIFEST_FILE,
            (0, 0),
            format!("the disc's {what} cannot be read ({e:#}): not checked"),
        )
    };
    let tuning = if wants(&[Kind::Tuning, Kind::Scoring, Kind::Camera]) {
        DiscTuning::load(big).map_err(|e| load_note(c, "tuning", e)).ok()
    } else {
        None
    };
    let events = if wants(&[Kind::Event, Kind::Drop]) {
        DiscEvents::load(big).map_err(|e| load_note(c, "events", e)).ok()
    } else {
        None
    };
    let store = if wants(&[Kind::Store]) {
        DiscStore::load(big).map_err(|e| load_note(c, "store records", e)).ok()
    } else {
        None
    };
    let places = if wants(&[Kind::Peak, Kind::Range]) {
        DiscPlaces::load(big).map_err(|e| load_note(c, "ranges and peaks", e)).ok()
    } else {
        None
    };
    let ge_drops = if wants(&[Kind::GeDrop]) {
        crate::content::data::ge_drops::DiscGeDrops::load(big).map_err(|e| load_note(c, "ge_drops", e)).ok()
    } else {
        None
    };
    let vault_kinds = crate::content::data::vault_records::kinds();
    let vault_records = if wants(&vault_kinds) {
        crate::content::data::vault_records::DiscVaultRecords::load(big)
            .map(std::sync::Arc::new)
            .map_err(|e| load_note(c, "vault records", e))
            .ok()
    } else {
        None
    };
    let disc = Disc {
        tuning,
        events,
        store,
        places,
        ge_drops,
        vault_records,
        big: big.to_path_buf(),
        patched: Default::default(),
    };
    let mut results: std::collections::BTreeMap<ContentId, toml::Table> = std::collections::BTreeMap::new();
    for (mode, list) in [(Mode::Whole, &overrides), (Mode::Patch, &patches)] {
        for (id, file) in list {
            let at = match mode {
                Mode::Whole => m.positions.entries.get(*id),
                Mode::Patch => m.positions.patches.get(*id),
            }
            .copied()
            .unwrap_or((0, 0));
            let errors = |c: &Checked| c.findings.iter().filter(|x| x.severity == Severity::Error).count();
            let before = errors(c);
            let checked = c.within(id, |c| entry(c, &tree, &disc, id, file, at, mode));
            if id.kind() == Kind::GeDrop
                && (checked.is_none() || errors(c) > before)
                && let Some(key) = disc.ge_drops.as_ref().and_then(|g| g.key_of(id))
            {
                disc.patched.borrow_mut().remove(&key);
            }
            if let Some(t) = checked {
                let merged = match (mode, results.get(*id)) {
                    (Mode::Patch, Some(over)) => ssx_content::patch::apply(over, [&t]),
                    (Mode::Patch, None) => match disc.record(id) {
                        Some(base) => ssx_content::patch::apply(&base, [&t]),
                        None => t,
                    },
                    _ => t,
                };
                results.insert((*id).clone(), merged);
            }
        }
    }
    linked(c, m, &disc, &results);
    camera(c, m, &disc, &results);
    vault_ties(c, m, &disc, &results);
    let places = results.into_iter().filter(|(id, _)| matches!(id.kind(), Kind::Range | Kind::Peak)).collect();
    (disc.patched.take(), places)
}

fn vault_ties(
    c: &mut Checked,
    m: &Manifest,
    disc: &Disc,
    results: &std::collections::BTreeMap<ContentId, toml::Table>,
) {
    let Some(records) = disc.vault_records.as_ref() else { return };
    let ours: std::collections::BTreeMap<ContentId, toml::Table> = results
        .iter()
        .filter(|(id, _)| matches!(id.kind(), Kind::Vault(_)))
        .map(|(id, t)| (id.clone(), t.clone()))
        .collect();
    if ours.is_empty() {
        return;
    }
    for (id, why) in records.ties(&ours) {
        let at = m.positions.entries.get(&id).or_else(|| m.positions.patches.get(&id)).copied().unwrap_or((0, 0));
        push_for(c, &id, Severity::Error, MANIFEST_FILE, at, format!("{id}: {why}"));
    }
}

fn camera(c: &mut Checked, m: &Manifest, disc: &Disc, results: &std::collections::BTreeMap<ContentId, toml::Table>) {
    let Some(tuning) = disc.tuning.as_ref() else { return };
    let ours: Vec<(&ContentId, &toml::Table)> = results.iter().filter(|(id, _)| id.kind() == Kind::Camera).collect();
    let Some((first, _)) = ours.first() else { return };
    let at = |id: &ContentId| m.positions.entries.get(id).or_else(|| m.positions.patches.get(id)).copied();
    let mut stream = tuning.stream.clone();
    for (id, table) in &ours {
        let (Some(&i), Ok(obj)) = (tuning.by_id.get(*id), tuning.applied(id, table)) else { continue };
        if let Some(a) = stream.assets.get_mut(i) {
            a.object = obj;
        }
    }
    if let Err(why) = crate::content::data::camera::CameraPresets::check(&stream) {
        let shown = ssx_core::text::shown_max(&why, 480).to_string();
        let message = format!("{shown} (the game reads the disc's values of a group that breaks a rule)");
        push(c, Severity::Error, MANIFEST_FILE, at(first).unwrap_or((0, 0)), message);
    }
    let view: Vec<&str> = ours
        .iter()
        .filter_map(|(id, _)| tuning.preset(id).filter(|p| p.record_class() == ssx_content::data::Class::View))
        .map(|p| p.name)
        .collect();
    if !view.is_empty() {
        let names = crate::content::view::shown_names(&view);
        let note = crate::content::view::check_note(&format!("sets the camera preset(s) {names}"));
        push(c, Severity::Note, MANIFEST_FILE, at(first).unwrap_or((0, 0)), note);
    }
}

fn linked(c: &mut Checked, m: &Manifest, disc: &Disc, results: &std::collections::BTreeMap<ContentId, toml::Table>) {
    for &(a, b, source) in ssx_content::data::ant_schema::LINKED_FLOATS {
        let (Ok(a), Ok(b)) = (a.parse::<ContentId>(), b.parse::<ContentId>()) else { continue };
        if !results.contains_key(&a) && !results.contains_key(&b) {
            continue;
        }
        let table = |id: &ContentId| results.get(id).cloned().or_else(|| disc.record(id));
        let (Some(ta), Some(tb)) = (table(&a), table(&b)) else { continue };
        if let Some(d) = ssx_content::data::ant_schema::floats_differ(&ta, &tb) {
            let id = if results.contains_key(&a) { &a } else { &b };
            let at = m.positions.entries.get(id).or_else(|| m.positions.patches.get(id)).copied().unwrap_or((0, 0));
            push_for(c, id, Severity::Error, MANIFEST_FILE, at, format!("{a} and {b} differ ({d}): {source}"));
        }
    }
}

fn entry(
    c: &mut Checked,
    tree: &PackageTree,
    disc: &Disc,
    id: &ContentId,
    file: &str,
    at: (usize, usize),
    mode: Mode,
) -> Option<toml::Table> {
    if id.namespace() != ssx_content::BASE_NAMESPACE {
        let message = format!("{id}: only the disc's {} records are changed (namespace `ssx`)", id.kind());
        push(c, Severity::Error, MANIFEST_FILE, at, message);
        return None;
    }
    let Some(schema) = disc.schema(id) else {
        let loaded = match id.kind() {
            Kind::Tuning | Kind::Scoring | Kind::Camera => disc.tuning.is_some(),
            Kind::Store => disc.store.is_some(),
            Kind::Peak | Kind::Range => disc.places.is_some(),
            Kind::GeDrop => disc.ge_drops.is_some(),
            Kind::Vault(_) => disc.vault_records.is_some(),
            _ => disc.events.is_some(),
        };
        if loaded {
            let message =
                format!("{id}: the disc has no such record (`ssx-assets content ids --kind {}` lists them)", id.kind());
            push(c, Severity::Error, MANIFEST_FILE, at, message);
        }
        return None;
    };
    if c.findings.iter().any(|x| x.file == file && x.severity == Severity::Error) {
        return None;
    }
    let bytes = match tree.read(file, MAX_RECORD_BYTES) {
        Ok(b) => b,
        Err(e) => {
            push(c, Severity::Error, file, (0, 0), e.to_string());
            return None;
        }
    };
    let table = match disc.check(&schema, &bytes, mode) {
        Ok(t) => t,
        Err(problems) => {
            for p in problems {
                push(c, Severity::Error, file, (p.line, p.column), described(&p));
            }
            return None;
        }
    };
    let rules = disc.rules(id, &table);
    if !rules.is_empty() {
        let spans = ssx_content::data::spans::Spans::of(&String::from_utf8_lossy(&bytes));
        for (at, why) in rules {
            let shown = ssx_core::text::shown_max(&at, ssx_core::text::PATH_CHARS);
            push(c, Severity::Error, file, spans.find(&at), format!("{shown}: {why}"));
        }
    }
    if mode == Mode::Patch
        && let Some(base) = disc.record(id)
    {
        let merged = ssx_content::patch::apply(&base, [&table]);
        for p in disc.check_whole(&schema, &merged) {
            let message = format!("merged onto the disc's record: {}", described(&p));
            push(c, Severity::Error, file, (0, 0), message);
        }
    }
    Some(table)
}

fn described(p: &Problem) -> String {
    if p.path.is_empty() {
        p.message.clone()
    } else {
        format!("{}: {}", ssx_core::text::shown_max(&p.path, ssx_core::text::PATH_CHARS), p.message)
    }
}

pub(super) fn check_earlier(c: &mut Checked, m: &Manifest, dir: &Path, big: &Path) {
    const EARLIER: [Kind; 6] = [Kind::Character, Kind::Gear, Kind::Board, Kind::Marker, Kind::Lighting, Kind::Postfx];
    let mut files: Vec<(&ContentId, &str)> = Vec::new();
    for (id, e) in m.add.iter().chain(&m.overrides).filter(|(id, _)| EARLIER.contains(&id.kind())) {
        files.extend(e.files().into_iter().map(|f| (id, f)));
    }
    files.extend(m.patches.iter().filter(|(id, _)| EARLIER.contains(&id.kind())).map(|(id, f)| (id, f.as_str())));
    files.retain(|(_, f)| f.to_ascii_lowercase().ends_with(".toml"));
    files.retain(|(_, f)| !c.findings.iter().any(|x| x.file == *f && x.severity == Severity::Error));
    if files.is_empty() {
        return;
    }
    let Ok(tree) = PackageTree::open(dir) else { return };
    let mut schemas: std::collections::BTreeMap<Kind, Option<RecordSchema>> = std::collections::BTreeMap::new();
    for (id, file) in files {
        let schema = schemas.entry(id.kind()).or_insert_with(|| earlier_schema(c, id.kind(), big));
        let Some(schema) = schema.as_ref() else { continue };
        let Ok(bytes) = tree.read(file, MAX_RECORD_BYTES) else { continue };
        if let Err(problems) = check_text(schema, &bytes, Mode::Patch, None) {
            for p in problems {
                let message = format!("{id}: {} (its kind's schema)", described(&p));
                push_for(c, id, Severity::Error, file, (p.line, p.column), message);
            }
        }
    }
}

fn earlier_schema(c: &mut Checked, kind: Kind, big: &Path) -> Option<RecordSchema> {
    let made = match kind {
        Kind::Character => Ok(ssx_content::data::kinds::character()),
        Kind::Gear => Ok(ssx_content::data::kinds::item(false)),
        Kind::Board => Ok(ssx_content::data::kinds::item(true)),
        Kind::Marker => Ok(ssx_content::data::kinds::marker()),
        Kind::Lighting => {
            crate::content::data::kinds::lighting(&crate::content::GameContent::of(big)).map_err(anyhow::Error::msg)
        }
        _ => crate::content::data::kinds::postfx(big),
    };
    made.map_err(|e| {
        let message = format!("the disc's {kind} fields cannot be read ({e:#}): the {kind} schema is not checked");
        push(c, Severity::Warning, MANIFEST_FILE, (0, 0), message);
    })
    .ok()
}
