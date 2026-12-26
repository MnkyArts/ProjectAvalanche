use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use ssx_formats::attrib::{
    Collection, DecodedCollection, Field, FieldData, FieldSource, NameDict, Schema, Value, Vault, collection,
    container::cstr_in, value::ValueKind,
};

pub const fn fnv1(s: &str) -> u32 {
    ssx_formats::attrib::fnv1(s.as_bytes())
}

pub const CLASS_MATERIAL: u32 = fnv1("ge_material");
pub const CLASS_TEXTURE: u32 = fnv1("ge_texture");
pub const CLASS_EFFECT: u32 = fnv1("ge_effect");
const FIELD_EFFECT: u32 = fnv1("Effect");
const FIELD_TECHNIQUE: u32 = fnv1("Technique");

#[derive(Clone, Debug, Default)]
pub struct Material {
    pub name: String,
    pub key: u32,
    pub effect: Option<String>,
    pub technique: Option<String>,
    pub textures: BTreeMap<String, String>,
    pub floats: BTreeMap<String, f32>,
    pub vectors: BTreeMap<String, Vec<f32>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldOverrides {
    values: BTreeMap<(u32, u32, u32), BTreeMap<u32, Value>>,
}

static NO_OVERRIDES: FieldOverrides = FieldOverrides::new();

impl FieldOverrides {
    pub const fn new() -> Self {
        FieldOverrides { values: BTreeMap::new() }
    }

    pub fn none() -> &'static FieldOverrides {
        &NO_OVERRIDES
    }

    pub fn set(&mut self, class: u32, collection: u32, field: u32, index: u32, value: Value) {
        self.values.entry((class, collection, field)).or_default().insert(index, value);
    }

    pub fn get(&self, class: u32, collection: u32, field: u32, index: u32) -> Option<&Value> {
        self.values.get(&(class, collection, field))?.get(&index)
    }

    pub fn element<'a>(&'a self, class: u32, collection: u32, field: &'a Field, index: u32) -> Option<&'a Value> {
        self.get(class, collection, field.key, index).or_else(|| match &field.data {
            FieldData::Single(v) => (index == 0).then_some(v),
            FieldData::Array(vs) => vs.get(usize::try_from(index).ok()?),
        })
    }

    pub fn single<'a>(&'a self, class: u32, collection: u32, field: &'a Field) -> Option<&'a Value> {
        match &field.data {
            FieldData::Single(v) => Some(self.get(class, collection, field.key, 0).unwrap_or(v)),
            FieldData::Array(_) => None,
        }
    }

    pub fn refs(&self, class: u32, collection: u32, field: &Field) -> Vec<ssx_formats::attrib::RefSpec> {
        let stored: Vec<&Value> = match &field.data {
            FieldData::Single(v) => vec![v],
            FieldData::Array(vs) => vs.iter().collect(),
        };
        (0u32..)
            .zip(stored)
            .filter_map(|(i, v)| match self.get(class, collection, field.key, i).unwrap_or(v) {
                Value::Ref(r) => Some(*r),
                _ => None,
            })
            .collect()
    }
}

impl Material {
    pub fn float(&self, name: &str) -> Option<f32> {
        self.floats.get(name).copied()
    }

    pub fn texture_file(&self, big_root: &Path, param: &str) -> Option<PathBuf> {
        let rel = self.textures.get(param)?.replace('\\', "/");
        if crate::data_roots::overlays().is_empty() {
            let disc = big_root.join("cache3/data/xenon/gameexplorer").join(format!("{rel}.xpr"));
            if disc.is_file() {
                return Some(disc);
            }
        }
        crate::data_roots::find(big_root, &format!("data/xenon/gameexplorer/{rel}.xpr"))
    }
}

struct Files {
    vlt: Vec<u8>,
    bin: Vec<u8>,
}

#[derive(Clone)]
enum Pair {
    File(PathBuf),
    Tuner(Arc<crate::data_roots::TunerVault>),
}

fn read_pair(pair: &Pair) -> Result<Files> {
    match pair {
        Pair::File(vlt) => {
            let bin = vlt.with_extension("bin");
            Ok(Files { vlt: crate::read::read_file(vlt)?, bin: crate::read::read_file(&bin)? })
        }
        Pair::Tuner(t) => Ok(Files { vlt: t.vlt.to_vec(), bin: t.bin.to_vec() }),
    }
}

fn tuner_pair() -> Option<Pair> {
    crate::data_roots::tuner().map(Pair::Tuner)
}

// PORT(choice): 1 024 files and 64 MiB in all, port limits about ten times the disc's 92 files and 6.2 MB, so that a
// damaged or hostile data folder cannot grow the dictionary without bound; tuning: a name dictionary that no longer
// needs the shader files (the rules subset's own list of names); the original has no dedicated server.
pub const MAX_SHADER_FILES: usize = 1024;
pub const MAX_SHADER_BYTES: u64 = 64 << 20;

const MAX_CACHED_DBS: usize = 4;
const MAX_CACHED_BYTES: usize = 256 << 20;

pub struct Loaded {
    pub cols: Vec<Collection>,
    pub decoded: Vec<DecodedCollection>,
    pub local: HashMap<(u32, u32), usize>,
    files: Files,
}

pub struct Db {
    pub dict: NameDict,
    pub vaults: Vec<Loaded>,
    pub unknown: BTreeMap<u32, usize>,
    kinds: HashMap<u32, ValueKind>,
    pub routed_starts: BTreeMap<u32, crate::placement::Placement>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Routed {
    pub generation: u64,
    pub drop_fields: BTreeMap<u32, Vec<Field>>,
    pub starts: BTreeMap<u32, crate::placement::Placement>,
    pub records: BTreeMap<(u32, u32), Vec<Field>>,
}

pub type Router = fn(&Path) -> Option<Arc<Routed>>;

static ROUTER: OnceLock<Router> = OnceLock::new();

pub fn set_router(router: Router) -> bool {
    ROUTER.set(router).is_ok()
}

fn routed(big_root: &Path) -> Option<Arc<Routed>> {
    ROUTER.get().and_then(|r| r(big_root))
}

fn apply_routed(vaults: &mut [Loaded], routed: &Routed) {
    let drops = routed.drop_fields.iter().map(|(key, f)| ((crate::locators::CLASS_DROP, *key), f));
    for (at, fields) in drops.chain(routed.records.iter().map(|(at, f)| (*at, f))) {
        let Some(l) = vaults.iter_mut().find(|l| l.local.contains_key(&at)) else { continue };
        let i = l.local[&at];
        write_own(&mut l.decoded[i].fields, fields);
    }
}

fn write_own(own: &mut Vec<Field>, fields: &[Field]) {
    for f in fields {
        match own.iter_mut().find(|o| o.key == f.key) {
            Some(o) => *o = f.clone(),
            None => own.push(f.clone()),
        }
    }
}

pub fn route_decoded(big_root: &Path, cols: &[Collection], decoded: &mut [DecodedCollection]) {
    if let Some(r) = routed(big_root) {
        route_records(&r, cols, decoded);
    }
}

pub fn route_records(routed: &Routed, cols: &[Collection], decoded: &mut [DecodedCollection]) {
    for (&(class, key), fields) in &routed.records {
        let Some(i) = cols.iter().position(|c| c.class == class && c.key == key) else { continue };
        if let Some(d) = decoded.get_mut(i) {
            write_own(&mut d.fields, fields);
        }
    }
}

fn disc_attribdb(big_root: &Path) -> PathBuf {
    big_root.join("bootcache/data/xenon/attribdb")
}

fn schema_path(big_root: &Path) -> PathBuf {
    disc_attribdb(big_root).join("attribdb_schema.vlt")
}

pub fn with_local_attribdb<R>(root: &Path, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    let dir = root.join("bootcache/data/xenon/attribdb");
    with_vaults(root, &[Pair::File(dir.join("ge_attribdb.vlt")), Pair::File(dir.join("attribdb_schema.vlt"))], None, f)
}

pub fn ge_attribdb_vault(big_root: &Path) -> Option<PathBuf> {
    crate::data_roots::find(big_root, "data/xenon/attribdb/ge_attribdb.vlt")
}

pub fn dlc_delta_vaults(big_root: &Path) -> Vec<PathBuf> {
    delta_vaults_of(&crate::data_roots::overlays(), big_root)
}

pub fn delta_vaults_of(roots: &[PathBuf], big_root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Some(name) = mount_name(root) else { continue };
        let Some(path) = crate::data_roots::find_in(roots, big_root, &format!("data/xenon/attribdb/{name}.vlt")) else {
            continue;
        };
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

fn mount_name(root: &Path) -> Option<String> {
    let cap = ssx_formats::dlc::MAX_INFO_BYTES as u64;
    let bytes = crate::read::read_file_at_most(&root.join("info.dlc"), cap).ok()?;
    let name = ssx_formats::dlc::DlcInfo::parse(&bytes).ok()?.name;
    (!name.is_empty() && !name.contains(['/', '\\'])).then_some(name)
}

pub fn with_track_db<R>(big_root: &Path, track: &str, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    track_db(big_root, track, true, f)
}

pub fn with_track_db_unrouted<R>(big_root: &Path, track: &str, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    track_db(big_root, track, false, f)
}

fn track_db<R>(big_root: &Path, track: &str, route: bool, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    let track_vlt = crate::data_roots::find(big_root, &format!("data/xenon/attribdb/{track}_track.vlt"))
        .with_context(|| format!("{track}: no track vault"))?;
    let mut pairs = vec![Pair::File(track_vlt)];
    pairs.extend(tuner_pair());
    let dlc = !crate::data_roots::overlays().is_empty();
    if dlc {
        pairs.extend(dlc_delta_vaults(big_root).into_iter().map(Pair::File));
    }
    let ge = ge_attribdb_vault(big_root).with_context(|| format!("{}: no ge_attribdb vault", big_root.display()))?;
    pairs.push(Pair::File(ge));
    pairs.push(Pair::File(schema_path(big_root)));
    let key = CacheKey::new(big_root, 1, track);
    with_vaults_maybe_cached(big_root, &pairs, key, dlc || crate::data_roots::tuner().is_some(), route, f)
}

pub fn with_level_db<R>(big_root: &Path, track: Option<&str>, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    match track {
        Some(t) => with_track_db(big_root, t, f),
        None => with_attribdb(big_root, f),
    }
}

pub fn with_attribdb<R>(big_root: &Path, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    attribdb(big_root, true, false, f)
}

pub fn with_attribdb_kept<R>(big_root: &Path, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    attribdb(big_root, true, true, f)
}

pub fn with_attribdb_unrouted<R>(big_root: &Path, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    attribdb(big_root, false, false, f)
}

fn attribdb<R>(big_root: &Path, route: bool, kept: bool, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    let mut pairs = Vec::new();
    pairs.extend(tuner_pair());
    let dlc = !crate::data_roots::overlays().is_empty();
    if dlc {
        pairs.extend(dlc_delta_vaults(big_root).into_iter().map(Pair::File));
    }
    let ge = ge_attribdb_vault(big_root).with_context(|| format!("{}: no ge_attribdb vault", big_root.display()))?;
    pairs.push(Pair::File(ge));
    pairs.push(Pair::File(schema_path(big_root)));
    let key = CacheKey::new(big_root, 2, "");
    let cached = kept || dlc || crate::data_roots::tuner().is_some();
    with_vaults_maybe_cached(big_root, &pairs, key, cached, route, f)
}

pub fn with_all_db<R>(big_root: &Path, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    let route = true;
    let mut pairs = Vec::new();
    pairs.extend(tuner_pair());
    let dlc = !crate::data_roots::overlays().is_empty();
    if dlc {
        pairs.extend(dlc_delta_vaults(big_root).into_iter().map(Pair::File));
    }
    pairs.push(Pair::File(
        crate::data_roots::find(big_root, "data/xenon/attribdb/attribdb.vlt")
            .unwrap_or_else(|| disc_attribdb(big_root).join("attribdb.vlt")),
    ));
    let ge = ge_attribdb_vault(big_root).with_context(|| format!("{}: no ge_attribdb vault", big_root.display()))?;
    pairs.push(Pair::File(ge));
    pairs.push(Pair::File(schema_path(big_root)));
    let key = CacheKey::new(big_root, 3, "");
    with_vaults_maybe_cached(big_root, &pairs, key, dlc || crate::data_roots::tuner().is_some(), route, f)
}

pub fn with_career_db<R>(big_root: &Path, f: impl FnOnce(&Db) -> Result<R>) -> Result<R> {
    let route = true;
    let mut pairs = Vec::new();
    pairs.extend(tuner_pair());
    let dlc = !crate::data_roots::overlays().is_empty();
    if dlc {
        pairs.extend(dlc_delta_vaults(big_root).into_iter().map(Pair::File));
    }
    pairs.push(Pair::File(disc_attribdb(big_root).join("attribdb.vlt")));
    pairs.push(Pair::File(schema_path(big_root)));
    let key = CacheKey::new(big_root, 4, "");
    with_vaults_maybe_cached(big_root, &pairs, key, dlc || crate::data_roots::tuner().is_some(), route, f)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CacheKey {
    big_root: PathBuf,
    kind: u8,
    track: String,
    generation: u64,
    routed: Option<u64>,
}

impl CacheKey {
    fn new(big_root: &Path, kind: u8, track: &str) -> Self {
        CacheKey {
            big_root: std::fs::canonicalize(big_root).unwrap_or_else(|_| big_root.to_path_buf()),
            kind,
            track: track.to_string(),
            generation: crate::data_roots::generation(),
            routed: None,
        }
    }
}

struct Slot {
    db: Arc<Db>,
    bytes: usize,
    used: u64,
}

#[derive(Default)]
struct Cache {
    slots: BTreeMap<CacheKey, Slot>,
    tick: u64,
}

impl Cache {
    fn get(&mut self, key: &CacheKey) -> Option<Arc<Db>> {
        self.tick += 1;
        let slot = self.slots.get_mut(key)?;
        slot.used = self.tick;
        Some(slot.db.clone())
    }

    fn insert(&mut self, key: CacheKey, db: Arc<Db>, bytes: usize, now: u64) {
        self.slots.retain(|k, _| k.generation == now);
        if key.generation != now || bytes > MAX_CACHED_BYTES {
            return;
        }
        self.slots.remove(&key);
        loop {
            let used: usize = self.slots.values().map(|s| s.bytes).sum();
            if self.slots.len() < MAX_CACHED_DBS && used.saturating_add(bytes) <= MAX_CACHED_BYTES {
                break;
            }
            let Some(oldest) = self.slots.iter().min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break };
            self.slots.remove(&oldest);
        }
        self.tick += 1;
        self.slots.insert(key, Slot { db, bytes, used: self.tick });
    }
}

static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();

fn with_vaults_maybe_cached<R>(
    big_root: &Path,
    pairs: &[Pair],
    mut key: CacheKey,
    cached: bool,
    route: bool,
    f: impl FnOnce(&Db) -> Result<R>,
) -> Result<R> {
    let routed = if route { routed(big_root) } else { None };
    key.routed = routed.as_ref().map(|r| r.generation);
    if !cached && routed.is_none() {
        return with_vaults(big_root, pairs, None, f);
    }
    let cache = CACHE.get_or_init(|| Mutex::new(Cache::default()));
    let hit = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key);
    if let Some(db) = hit {
        return f(&db);
    }
    let files: Vec<Files> = pairs.iter().map(read_pair).collect::<Result<_>>()?;
    let bytes: usize = files.iter().map(|f| f.vlt.len().saturating_add(f.bin.len())).sum();
    let db = Arc::new(build_db(big_root, files, routed.as_deref())?);
    cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(
        key,
        db.clone(),
        bytes,
        crate::data_roots::generation(),
    );
    f(&db)
}

fn with_vaults<R>(
    big_root: &Path,
    pairs: &[Pair],
    routed: Option<&Routed>,
    f: impl FnOnce(&Db) -> Result<R>,
) -> Result<R> {
    let files: Vec<Files> = pairs.iter().map(read_pair).collect::<Result<_>>()?;
    let db = build_db(big_root, files, routed)?;
    f(&db)
}

fn build_db(big_root: &Path, files: Vec<Files>, routed: Option<&Routed>) -> Result<Db> {
    let vaults: Vec<Vault> = files.iter().map(|f| Vault::parse(&f.vlt, &f.bin)).collect::<ssx_formats::Result<_>>()?;
    let schema = Schema::from_vault(vaults.last().context("no schema vault")?).context("reading the schema")?;
    let known: HashSet<u32> = schema.classes.iter().map(|c| c.key).collect();

    let mut dict = NameDict::new();
    for f in &files {
        dict.add_strings_from(&f.vlt);
        dict.add_strings_from(&f.bin);
    }
    let (mut files_read, mut bytes_read) = (0usize, 0u64);
    for path in crate::data_roots::files_in(big_root, "data/xenon/shaders", "fxo") {
        if files_read == MAX_SHADER_FILES {
            bail!("{}: more than {MAX_SHADER_FILES} shader files", big_root.display());
        }
        if let Ok(data) = crate::read::read_file(&path) {
            files_read += 1;
            bytes_read += data.len() as u64;
            if bytes_read > MAX_SHADER_BYTES {
                bail!("{}: shader files of more than {MAX_SHADER_BYTES} bytes", big_root.display());
            }
            dict.add_strings_from(&data);
        }
    }
    for t in &schema.types {
        dict.insert(&t.name);
    }

    let mut tables = Vec::with_capacity(vaults.len());
    let mut unknown: BTreeMap<u32, usize> = BTreeMap::new();
    for v in &vaults {
        let (kept, decoded) = decode_vault(v, &schema, &known, &mut unknown)?;
        let local = collection::index(&kept);
        tables.push((kept, decoded, local));
    }
    drop(vaults);
    let mut loaded: Vec<Loaded> = tables
        .into_iter()
        .zip(files)
        .map(|((cols, decoded, local), files)| Loaded { cols, decoded, local, files })
        .collect();
    if let Some(r) = routed {
        apply_routed(&mut loaded, r);
    }
    let kinds = schema.types.iter().map(|t| (t.hash, t.kind)).collect();
    let routed_starts = routed.map(|r| r.starts.clone()).unwrap_or_default();
    Ok(Db { dict, vaults: loaded, unknown, kinds, routed_starts })
}

fn decode_vault(
    v: &Vault,
    schema: &Schema,
    known: &HashSet<u32>,
    unknown: &mut BTreeMap<u32, usize>,
) -> Result<(Vec<Collection>, Vec<DecodedCollection>)> {
    let cols = collection::collections(v)?;
    let mut kept = Vec::with_capacity(cols.len());
    let mut decoded = Vec::with_capacity(cols.len());
    for c in cols {
        if !known.contains(&c.class) {
            *unknown.entry(c.class).or_default() += 1;
            continue;
        }
        decoded.push(c.decode(v, schema).with_context(|| format!("collection {:#010x}", c.key))?);
        kept.push(c);
    }
    Ok((kept, decoded))
}

pub const MAX_PACKAGE_VAULTS: usize = 64;

pub fn check_package_vaults(root: &Path) -> Result<BTreeMap<u32, usize>> {
    let decode_root = root.join("bootcache/data/xenon/attribdb");
    let mut paths = Vec::new();
    for dir in [root.join("data/xenon/attribdb"), decode_root.clone()] {
        let read = match std::fs::read_dir(&dir) {
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| dir.display().to_string()),
        };
        for entry in read {
            let path = entry.with_context(|| dir.display().to_string())?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
            if !name.ends_with(".vlt") || (dir == decode_root && name == "attribdb_schema.vlt") {
                continue;
            }
            if paths.len() == MAX_PACKAGE_VAULTS {
                bail!("{}: more than {MAX_PACKAGE_VAULTS} vault files", root.display());
            }
            paths.push(path);
        }
    }
    let mut unknown = BTreeMap::new();
    if paths.is_empty() {
        return Ok(unknown);
    }
    paths.sort();
    let schema_files = read_pair(&Pair::File(decode_root.join("attribdb_schema.vlt")))
        .context("the decode root's attribdb_schema (install the package again)")?;
    let schema_vault = Vault::parse(&schema_files.vlt, &schema_files.bin).context("parsing attribdb_schema")?;
    let schema = Schema::from_vault(&schema_vault).context("reading the schema")?;
    let known: HashSet<u32> = schema.classes.iter().map(|c| c.key).collect();
    for path in paths {
        let shown = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        let files = read_pair(&Pair::File(path)).with_context(|| shown.clone())?;
        let vault = Vault::parse(&files.vlt, &files.bin).with_context(|| format!("parsing {shown}"))?;
        decode_vault(&vault, &schema, &known, &mut unknown).with_context(|| shown.clone())?;
    }
    Ok(unknown)
}

impl Db {
    pub fn find(&self, class: u32, key: u32) -> Option<(usize, usize)> {
        self.vaults.iter().enumerate().find_map(|(v, l)| l.local.get(&(class, key)).map(|&i| (v, i)))
    }

    pub fn fields(&self, class: u32, key: u32) -> Result<Vec<&Field>> {
        Ok(self.fields_with_source(class, key)?.into_iter().map(|(_, f)| f).collect())
    }

    pub fn fields_with_source(&self, class: u32, key: u32) -> Result<Vec<(u32, &Field)>> {
        let (v, i) =
            self.find(class, key).with_context(|| format!("collection {class:#010x}/{key:#010x} not found"))?;
        self.with_inherited(v, i)
    }

    fn with_inherited(&self, v: usize, i: usize) -> Result<Vec<(u32, &Field)>> {
        let l = &self.vaults[v];
        let mut out: Vec<(u32, &Field)> = l.decoded[i].fields.iter().map(|f| (l.cols[i].key, f)).collect();
        let mut cur = (l.cols[i].class, l.cols[i].parent);
        let total: usize = self.vaults.iter().map(|l| l.cols.len()).sum();
        for _ in 0..total {
            if cur.1 == 0 {
                return Ok(out);
            }
            let (pv, pi) = self.find(cur.0, cur.1).with_context(|| {
                format!("collection {:#010x}: parent {:#010x} not in any vault", l.cols[i].key, cur.1)
            })?;
            let pl = &self.vaults[pv];
            for f in pl.decoded[pi].fields.iter().filter(|f| f.source != FieldSource::Layout) {
                if !out.iter().any(|(_, o)| o.key == f.key) {
                    out.push((pl.cols[pi].key, f));
                }
            }
            cur = (pl.cols[pi].class, pl.cols[pi].parent);
        }
        anyhow::bail!("collection {:#010x}: parent chain loops", l.cols[i].key)
    }

    pub fn parent(&self, class: u32, key: u32) -> u32 {
        self.find(class, key).map_or(0, |(v, i)| self.vaults[v].cols[i].parent)
    }

    pub fn own_field(&self, class: u32, key: u32, field: u32) -> Option<&Field> {
        let (v, i) = self.find(class, key)?;
        self.vaults[v].decoded[i].fields.iter().find(|f| f.key == field)
    }

    pub fn value_text(&self, class: u32, key: u32, v: &Value, offset: u32) -> Result<Option<String>> {
        let (vi, _) =
            self.find(class, key).with_context(|| format!("collection {class:#010x}/{key:#010x} not found"))?;
        let Value::Raw { pointers, .. } = v else { bail!("not a raw value") };
        match pointers.iter().find(|p| p.offset == offset) {
            Some(p) => {
                let files = &self.vaults[vi].files;
                Ok(Some(cstr_in(&files.vlt, &files.bin, p.target)?))
            }
            None => Ok(None),
        }
    }

    pub fn kind(&self, type_hash: u32) -> Option<ValueKind> {
        self.kinds.get(&type_hash).copied()
    }

    pub fn field(&self, class: u32, coll: u32, key: u32) -> Result<Option<&Field>> {
        Ok(self.fields(class, coll)?.into_iter().find(|f| f.key == key))
    }

    pub fn collections_of(&self, vault: usize, class: u32) -> impl Iterator<Item = (u32, usize)> + '_ {
        self.vaults[vault].cols.iter().enumerate().filter(move |(_, c)| c.class == class).map(|(i, c)| (c.key, i))
    }

    pub fn collections_of_all(&self, class: u32) -> Vec<(u32, usize)> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (v, loaded) in self.vaults.iter().enumerate() {
            for c in loaded.cols.iter().filter(|c| c.class == class) {
                if seen.insert(c.key) {
                    out.push((c.key, v));
                }
            }
        }
        out
    }

    pub fn class_name(&self, class: u32) -> String {
        self.dict.get(class).map_or_else(|| format!("{class:#010x}"), str::to_string)
    }

    pub fn field_name(&self, key: u32) -> String {
        self.dict.get(key).map_or_else(|| format!("{key:#010x}"), str::to_string)
    }

    pub fn collection_name(&self, key: u32) -> String {
        self.dict.get(key).map_or_else(|| format!("{key:#010x}"), str::to_string)
    }

    pub fn text_of(&self, class: u32, key: u32) -> Result<Option<String>> {
        Ok(self.fields(class, key)?.iter().find_map(|f| single_text(&f.data)))
    }

    pub fn material(&self, class: u32, key: u32) -> Result<Material> {
        self.material_with(class, key, FieldOverrides::none())
    }

    pub fn material_with(&self, class: u32, key: u32, overrides: &FieldOverrides) -> Result<Material> {
        if class != CLASS_MATERIAL {
            bail!("material reference to class {} instead of ge_material", self.class_name(class));
        }
        let mut m = Material { name: self.collection_name(key), key, ..Default::default() };
        let mut queue = vec![(class, key)];
        let mut seen = HashSet::new();
        while let Some((c, k)) = queue.pop() {
            if !seen.insert((c, k)) || self.find(c, k).is_none() {
                continue;
            }
            let is_params = self.class_name(c).starts_with("ge_materialtype_default");
            for f in self.fields(c, k)? {
                match overrides.single(c, k, f) {
                    Some(Value::Ref(r)) if r.collection != 0 => match r.class {
                        CLASS_EFFECT if f.key == FIELD_EFFECT => m.effect = self.text_of(r.class, r.collection)?,
                        CLASS_TEXTURE if is_params => {
                            if let Some(path) = self.text_of(r.class, r.collection)? {
                                m.textures.insert(self.field_name(f.key), path);
                            }
                        }
                        CLASS_TEXTURE | CLASS_EFFECT => {}
                        _ => queue.push((r.class, r.collection)),
                    },
                    Some(Value::Text(Some(t))) if f.key == FIELD_TECHNIQUE => m.technique = Some(t.clone()),
                    Some(Value::Float(x)) if is_params => {
                        m.floats.insert(self.field_name(f.key), *x);
                    }
                    Some(Value::Vector2(v)) if is_params => {
                        m.vectors.insert(self.field_name(f.key), v.to_vec());
                    }
                    Some(Value::Vector3(v)) if is_params => {
                        m.vectors.insert(self.field_name(f.key), v.to_vec());
                    }
                    Some(Value::Vector4(v)) if is_params => {
                        m.vectors.insert(self.field_name(f.key), v.to_vec());
                    }
                    _ => {}
                }
            }
        }
        Ok(m)
    }
}

pub fn single(d: &FieldData) -> Option<&Value> {
    match d {
        FieldData::Single(v) => Some(v),
        FieldData::Array(_) => None,
    }
}

pub fn single_text(d: &FieldData) -> Option<String> {
    match single(d) {
        Some(Value::Text(Some(t))) => Some(t.clone()),
        _ => None,
    }
}

pub fn refs(d: &FieldData) -> Vec<ssx_formats::attrib::RefSpec> {
    let vals: Vec<&Value> = match d {
        FieldData::Single(v) => vec![v],
        FieldData::Array(vs) => vs.iter().collect(),
    };
    vals.into_iter().filter_map(|v| if let Value::Ref(r) = v { Some(*r) } else { None }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(track: &str, generation: u64) -> CacheKey {
        CacheKey { big_root: PathBuf::from("/big"), kind: 1, track: track.into(), generation, routed: None }
    }

    fn db() -> Arc<Db> {
        Arc::new(Db {
            dict: NameDict::new(),
            vaults: Vec::new(),
            unknown: BTreeMap::new(),
            kinds: HashMap::new(),
            routed_starts: BTreeMap::new(),
        })
    }

    #[test]
    fn an_override_is_read_in_place_of_the_stored_element() {
        let r = |collection: u32| Value::Ref(ssx_formats::attrib::RefSpec { class: 7, collection });
        let one = Field { key: 1, type_hash: 0, source: FieldSource::Layout, data: FieldData::Single(r(10)) };
        let many =
            Field { key: 2, type_hash: 0, source: FieldSource::OutOfLine, data: FieldData::Array(vec![r(20), r(21)]) };
        let mut o = FieldOverrides::new();
        assert_eq!(o.single(3, 4, &one), Some(&r(10)));
        assert_eq!(o.element(3, 4, &one, 1), None);
        assert_eq!(o.element(3, 4, &many, 1), Some(&r(21)));
        assert_eq!(o.element(3, 4, &many, 2), None);
        o.set(3, 4, 1, 0, r(11));
        o.set(3, 4, 2, 1, r(22));
        assert_eq!(o.single(3, 4, &one), Some(&r(11)));
        assert_eq!(o.single(3, 4, &many), None);
        assert_eq!(o.element(3, 4, &many, 1), Some(&r(22)));
        assert_eq!(o.refs(3, 4, &many).iter().map(|r| r.collection).collect::<Vec<_>>(), vec![20, 22]);
        assert_eq!(o.single(3, 5, &one), Some(&r(10)));
        assert_eq!(FieldOverrides::none().single(3, 4, &one), Some(&r(10)));
    }

    #[test]
    fn the_cache_drops_older_generations_and_the_least_recently_used() {
        let mut cache = Cache::default();
        for t in ["a", "b", "c", "d"] {
            cache.insert(key(t, 1), db(), 1, 1);
        }
        assert!(cache.get(&key("a", 1)).is_some());
        cache.insert(key("e", 1), db(), 1, 1);
        assert_eq!(cache.slots.len(), MAX_CACHED_DBS);
        assert!(cache.get(&key("b", 1)).is_none());
        assert!(cache.get(&key("a", 1)).is_some());
        cache.insert(key("a", 2), db(), 1, 2);
        assert_eq!(cache.slots.keys().cloned().collect::<Vec<_>>(), vec![key("a", 2)]);
        cache.insert(key("b", 1), db(), 1, 2);
        assert_eq!(cache.slots.len(), 1);
        cache.insert(key("big", 2), db(), MAX_CACHED_BYTES + 1, 2);
        assert!(cache.get(&key("big", 2)).is_none());
        cache.insert(key("half", 2), db(), MAX_CACHED_BYTES / 2 + 1, 2);
        cache.insert(key("other half", 2), db(), MAX_CACHED_BYTES / 2 + 1, 2);
        assert!(cache.get(&key("half", 2)).is_none());
        assert!(cache.get(&key("other half", 2)).is_some());
    }

    fn vault(collections: Vec<(u32, u32, Vec<Field>)>) -> Loaded {
        let mut out = Loaded {
            cols: Vec::new(),
            decoded: Vec::new(),
            local: HashMap::new(),
            files: Files { vlt: Vec::new(), bin: Vec::new() },
        };
        for (i, (class, key, fields)) in collections.into_iter().enumerate() {
            out.cols.push(Collection {
                key,
                export_key: 0,
                class,
                parent: 0,
                table_reserve: 0,
                unk_table_param: 0,
                types: Vec::new(),
                types_capacity: 0,
                layout: None,
                entries: Vec::new(),
                offset: 0,
            });
            out.decoded.push(DecodedCollection { fields, pointer_slots: Vec::new() });
            out.local.insert((class, key), i);
        }
        out
    }

    #[test]
    fn a_drop_without_terrain_is_one_the_first_vault_holding_it_leaves_without() {
        use crate::locators::{CLASS_DROP, CLASS_MESHSUBD, FIELD_DROP_MESHES, drops_without_terrain};
        use ssx_formats::attrib::RefSpec;
        let meshes = |keys: &[u32]| Field {
            key: FIELD_DROP_MESHES,
            type_hash: 0,
            source: FieldSource::OutOfLine,
            data: FieldData::Array(
                keys.iter().map(|&k| Value::Ref(RefSpec { class: CLASS_MESHSUBD, collection: k })).collect(),
            ),
        };
        let head = vault(vec![(CLASS_DROP, 1, vec![meshes(&[0x10])]), (CLASS_DROP, 6, vec![])]);
        let base = vault(vec![
            (CLASS_DROP, 1, vec![]),
            (CLASS_DROP, 2, vec![]),
            (CLASS_DROP, 3, vec![meshes(&[])]),
            (CLASS_DROP, 4, vec![meshes(&[0])]),
            (CLASS_DROP, 5, vec![meshes(&[0x11, 0x12])]),
            (CLASS_DROP, 6, vec![meshes(&[0x13])]),
        ]);
        let db = Db {
            dict: NameDict::new(),
            vaults: vec![head, base],
            unknown: BTreeMap::new(),
            kinds: HashMap::new(),
            routed_starts: BTreeMap::new(),
        };
        let set = drops_without_terrain(&db).expect("read");
        assert_eq!(set.into_iter().collect::<Vec<_>>(), vec![2, 3, 4, 6]);
    }

    #[test]
    fn a_drop_starts_from_the_one_start_instance_it_reaches_or_at_the_origin() {
        use crate::locators::{
            CLASS_DROP, CLASS_SCENE_INSTANCE, CLASS_TRACK, FIELD_DROP_SCENE_INSTANCES, FIELD_GAMEOBJECT,
            FIELD_INSTANCE_DATA, FIELD_TERRAIN_INSTANCES, FIELD_TRACK, FIELD_TRACK_TERRAIN, MAX_START_SLOTS,
            ORIGIN_SLOT, START_LOCATOR_OBJECT, drop_starts, drops_at_origin,
        };
        use ssx_formats::attrib::RefSpec;
        const DATA: u32 = 0x83A6_7DA7;
        const TERRAIN: u32 = 0xD474_57E3;
        const COLLECTION: u32 = 0xF1BA_5239;
        let field = |key: u32, values: Vec<Value>| Field {
            key,
            type_hash: 0,
            source: FieldSource::OutOfLine,
            data: FieldData::Array(values),
        };
        let r = |class: u32, collection: u32| Value::Ref(RefSpec { class, collection });
        let record = |z: f32| {
            let mut bytes = Vec::new();
            for w in [1.0f32, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, z, 1.0, 1.0, 0.0, 0.0, 0.0] {
                bytes.extend(w.to_be_bytes());
            }
            Value::Raw { bytes, pointers: Vec::new() }
        };
        let instance = |key: u32, object: u32| {
            (
                CLASS_SCENE_INSTANCE,
                key,
                vec![
                    field(FIELD_GAMEOBJECT, vec![r(0, object)]),
                    field(FIELD_INSTANCE_DATA, vec![r(DATA, key + 0x100)]),
                ],
            )
        };
        let data = |key: u32, n: usize| {
            (DATA, key + 0x100, vec![field(FIELD_INSTANCE_DATA, (0..n).map(|i| record(i as f32)).collect())])
        };
        let track = |name: &str, collection: u32| {
            let key = fnv1(&format!("{name}_track"));
            vec![
                (CLASS_TRACK, key, vec![field(FIELD_TRACK_TERRAIN, vec![r(TERRAIN, key ^ 1)])]),
                (TERRAIN, key ^ 1, vec![field(FIELD_TERRAIN_INSTANCES, vec![r(COLLECTION, collection)])]),
            ]
        };
        let drop = |key: u32, name: &str, own: &[u32]| {
            let track = Field {
                key: FIELD_TRACK,
                type_hash: 0,
                source: FieldSource::Layout,
                data: FieldData::Single(r(CLASS_TRACK, fnv1(&format!("{name}_track")))),
            };
            let own = field(FIELD_DROP_SCENE_INSTANCES, own.iter().map(|&k| r(CLASS_SCENE_INSTANCE, k)).collect());
            (CLASS_DROP, key, vec![track, own])
        };
        let mut cols = Vec::new();
        cols.extend(track("own", 0x50));
        cols.extend(track("trk", 0x51));
        cols.extend(track("bare", 0x52));
        cols.extend(track("both", 0x53));
        cols.extend(track("long", 0x54));
        cols.push((COLLECTION, 0x54, vec![]));
        cols.push((COLLECTION, 0x50, vec![field(FIELD_DROP_SCENE_INSTANCES, vec![r(CLASS_SCENE_INSTANCE, 0x21)])]));
        cols.push((COLLECTION, 0x51, vec![field(FIELD_DROP_SCENE_INSTANCES, vec![r(CLASS_SCENE_INSTANCE, 0x22)])]));
        cols.push((COLLECTION, 0x52, vec![field(FIELD_DROP_SCENE_INSTANCES, vec![r(CLASS_SCENE_INSTANCE, 0x21)])]));
        cols.push((COLLECTION, 0x53, vec![field(FIELD_DROP_SCENE_INSTANCES, vec![r(CLASS_SCENE_INSTANCE, 0x22)])]));
        cols.extend([instance(0x20, START_LOCATOR_OBJECT), data(0x20, 2)]);
        cols.extend([instance(0x21, 0x9297_7821), data(0x21, 1)]);
        cols.extend([instance(0x22, START_LOCATOR_OBJECT), data(0x22, 5)]);
        cols.extend([instance(0x23, START_LOCATOR_OBJECT), data(0x23, MAX_START_SLOTS + 1)]);
        cols.extend([
            drop(1, "own", &[0x21, 0x20]),
            drop(2, "trk", &[]),
            drop(3, "bare", &[]),
            drop(4, "both", &[0x20]),
        ]);
        cols.push(drop(5, "long", &[0x23]));
        let db = Db {
            dict: NameDict::new(),
            vaults: vec![vault(cols.clone())],
            unknown: BTreeMap::new(),
            kinds: HashMap::new(),
            routed_starts: BTreeMap::new(),
        };
        let zs = |track: &str| -> Vec<f32> {
            drop_starts(&db, track).expect("read")[0].slots.iter().map(|p| p.position[2]).collect()
        };
        assert_eq!(zs("own"), vec![0.0, 1.0]);
        assert_eq!(zs("trk"), vec![0.0, 1.0, 2.0, 3.0, 4.0]);
        let bare = drop_starts(&db, "bare").expect("read");
        assert_eq!((bare.len(), bare[0].drop_key, &bare[0].slots), (1, 3, &vec![ORIGIN_SLOT]));
        assert_eq!(drops_at_origin(&db, "bare").expect("read").into_iter().collect::<Vec<_>>(), vec![3]);
        assert!(drops_at_origin(&db, "trk").expect("read").is_empty());
        assert!(drop_starts(&db, "both").is_err());
        assert!(drop_starts(&db, "long").is_err());
        let p = crate::placement::Placement { position: [1.0, 2.0, 3.0], ..ORIGIN_SLOT };
        let routed = Db {
            dict: NameDict::new(),
            vaults: vec![vault(cols)],
            unknown: BTreeMap::new(),
            kinds: HashMap::new(),
            routed_starts: BTreeMap::from([(3, p), (2, p)]),
        };
        assert_eq!(drop_starts(&routed, "bare").expect("read")[0].slots, vec![p]);
        assert_eq!(drop_starts(&routed, "trk").expect("read")[0].slots.len(), 5);
        assert_eq!(drops_at_origin(&routed, "bare").expect("read").into_iter().collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn a_routed_drop_field_lands_on_the_first_vault_holding_the_drop() {
        use crate::locators::{CLASS_DROP, CLASS_MESHSUBD, FIELD_DROP_MESHES};
        use ssx_formats::attrib::RefSpec;
        let meshes = |keys: &[u32]| Field {
            key: FIELD_DROP_MESHES,
            type_hash: 0,
            source: FieldSource::OutOfLine,
            data: FieldData::Array(
                keys.iter().map(|&k| Value::Ref(RefSpec { class: CLASS_MESHSUBD, collection: k })).collect(),
            ),
        };
        let mut vaults = [
            vault(vec![(CLASS_DROP, 7, vec![meshes(&[1])])]),
            vault(vec![(CLASS_DROP, 7, vec![meshes(&[1])]), (CLASS_DROP, 8, vec![])]),
        ];
        let routed = Routed {
            generation: 1,
            drop_fields: BTreeMap::from([(7, vec![meshes(&[2, 3])]), (8, vec![meshes(&[4])]), (9, vec![meshes(&[5])])]),
            starts: BTreeMap::new(),
            records: BTreeMap::new(),
        };
        apply_routed(&mut vaults, &routed);
        let of = |v: usize, key: u32| vaults[v].decoded[vaults[v].local[&(CLASS_DROP, key)]].fields.clone();
        assert_eq!(of(0, 7), vec![meshes(&[2, 3])]);
        assert_eq!(of(1, 7), vec![meshes(&[1])]);
        assert_eq!(of(1, 8), vec![meshes(&[4])]);
        assert!(vaults.iter().all(|v| !v.local.contains_key(&(CLASS_DROP, 9))));
    }
    #[test]
    fn routed_records_land_on_the_first_collection_and_nothing_else_moves() {
        const CLASS: u32 = 0x479D_9D89;
        let text = |key: u32, s: &str| Field {
            key,
            type_hash: 0x1111_2222,
            source: FieldSource::OutOfLine,
            data: FieldData::Single(Value::Text(Some(s.into()))),
        };
        let cols_of = |v: &Loaded| v.cols.clone();
        let mut vaults = [
            vault(vec![(CLASS, 7, vec![text(1, "disc"), text(2, "kept")])]),
            vault(vec![(CLASS, 7, vec![text(1, "second")]), (CLASS, 8, vec![])]),
        ];
        let before: Vec<Vec<DecodedCollection>> = vaults.iter().map(|v| v.decoded.clone()).collect();
        let none = Routed::default();
        apply_routed(&mut vaults, &none);
        let (cols, mut decoded) = (cols_of(&vaults[0]), vaults[0].decoded.clone());
        route_records(&none, &cols, &mut decoded);
        route_decoded(Path::new("/nonexistent-modrecords1"), &cols, &mut decoded);
        let same = |a: &[DecodedCollection], b: &[DecodedCollection]| {
            a.len() == b.len()
                && a.iter().zip(b).all(|(x, y)| x.fields == y.fields && x.pointer_slots == y.pointer_slots)
        };
        assert!(same(&decoded, &before[0]));
        assert!(vaults.iter().zip(&before).all(|(v, b)| same(&v.decoded, b)));
        let routed = Routed {
            records: BTreeMap::from([((CLASS, 7), vec![text(1, "mod"), text(3, "added")]), ((CLASS, 9), vec![])]),
            ..Routed::default()
        };
        apply_routed(&mut vaults, &routed);
        let of = |v: &Loaded, key: u32| v.decoded[v.local[&(CLASS, key)]].fields.clone();
        assert_eq!(of(&vaults[0], 7), vec![text(1, "mod"), text(2, "kept"), text(3, "added")]);
        assert_eq!(of(&vaults[1], 7), vec![text(1, "second")]);
        assert!(of(&vaults[1], 8).is_empty());
        route_records(&routed, &cols, &mut decoded);
        assert_eq!(decoded[0].fields, vec![text(1, "mod"), text(2, "kept"), text(3, "added")]);
    }
}
