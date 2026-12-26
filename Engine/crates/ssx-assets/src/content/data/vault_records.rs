use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use ssx_content::data::schema::{Class, FieldSchema, FieldType, RecordSchema, Scalar};
use ssx_content::data::vault::{self as vrec, FieldSpec};
use ssx_content::data::vault_kinds::{
    Elem, Read, Row, StructType, VaultClass, VaultFile, VaultKind, bound, distinct, struct_type,
};
use ssx_content::{Asset, ContentId, Kind, LoadError, Source};
use ssx_formats::attrib::collection::{self, Collection, DecodedCollection, Field, FieldData, FieldSource};
use ssx_formats::attrib::value::{RefSpec, Value, ValueKind};
use ssx_formats::attrib::{Schema, Vault};

use crate::content::GameContent;

const SCHEMA: &str = "bootcache/data/xenon/attribdb/attribdb_schema.vlt";
// PORT(choice): a package's vault text at most 256 bytes (MAX_SHORT_TEXT, the manifest's cap on a title); the longest
// text of the nine classes on the disc is 54 bytes (loading_tip 0x1D9E5936, field 0x838A6D86); the console's readers
// copy a C string of any length from vaults no package changes.
const MAX_TEXT: usize = ssx_content::limits::MAX_SHORT_TEXT;

#[derive(Clone, Debug)]
struct Spec {
    field: FieldSpec,
    row: Row,
    strukt: Option<&'static StructType>,
}

impl Spec {
    fn kept(&self) -> Option<String> {
        match self.row.read {
            Read::NotPorted(at) => Some(format!("the game reads it ({at}); no reader of the port does")),
            Read::Unread => Some("no function of the executable reads it".into()),
            _ => None,
        }
    }
}

struct DiscVault {
    cols: Vec<Collection>,
    decoded: Vec<DecodedCollection>,
    index: std::collections::HashMap<(u32, u32), usize>,
}

struct KindRecords {
    class: &'static VaultClass,
    by_path: BTreeMap<String, (u32, usize)>,
    fields: Vec<Spec>,
    untyped: Vec<(u32, String)>,
}

pub struct DiscVaultRecords {
    vaults: [DiscVault; 2],
    kinds: BTreeMap<VaultKind, KindRecords>,
    ref_names: BTreeMap<(u32, u32), String>,
    ref_keys: BTreeMap<String, RefSpec>,
}

fn read_pair(big: &Path, rel: &str) -> Result<(Vec<u8>, Vec<u8>)> {
    let p = big.join(rel);
    Ok((ssx_rules::read::read_file(&p)?, ssx_rules::read::read_file(&p.with_extension("bin"))?))
}

impl DiscVaultRecords {
    pub fn load(big: &Path) -> Result<DiscVaultRecords> {
        let (svlt, sbin) = read_pair(big, SCHEMA)?;
        let schema = Schema::from_vault(&Vault::parse(&svlt, &sbin)?).context("reading the schema")?;
        let read = |file: VaultFile| -> Result<DiscVault> {
            let (vlt, bin) = read_pair(big, file.path())?;
            let vault = Vault::parse(&vlt, &bin).with_context(|| format!("parsing {}", file.path()))?;
            let cols = collection::collections(&vault)?;
            let decoded = cols.iter().map(|c| c.decode(&vault, &schema)).collect::<ssx_formats::Result<Vec<_>>>()?;
            let index = collection::index(&cols);
            Ok(DiscVault { cols, decoded, index })
        };
        let vaults = [read(VaultFile::Attribdb)?, read(VaultFile::GeAttribdb)?];
        let classes: Vec<(u32, Kind)> = VaultKind::ALL.iter().map(|&k| (k.spec().class, Kind::Vault(k))).collect();
        let keys: Vec<u32> = VaultKind::ALL.iter().flat_map(|k| k.spec().fields.iter().map(|r| r.key)).collect();
        let (ids, names) = super::super::records::ids_and_names(big, &classes, &keys)?;
        let ref_names = names.refs.clone();
        let ref_keys =
            ref_names.iter().map(|(&(class, collection), n)| (n.clone(), RefSpec { class, collection })).collect();
        let mut kinds = BTreeMap::new();
        for k in VaultKind::ALL {
            let class = k.spec();
            let v = &vaults[class.vault as usize];
            let def = schema.class(class.class).with_context(|| format!("the schema has no class {}", k.as_str()))?;
            let mut by_path = BTreeMap::new();
            for (i, c) in v.cols.iter().enumerate().filter(|(_, c)| c.class == class.class) {
                if let Some(id) = ids.get(&(c.class, c.key)) {
                    by_path.insert(id.path().to_string(), (c.key, i));
                }
            }
            let values: Vec<Vec<(u32, &Field)>> = v
                .cols
                .iter()
                .enumerate()
                .filter(|(_, c)| c.class == class.class)
                .map(|(i, _)| collection::with_inherited(&v.cols, &v.decoded, &v.index, i))
                .collect::<ssx_formats::Result<_>>()?;
            let (mut fields, mut untyped) = (Vec::new(), Vec::new());
            for d in &def.definitions {
                let row = class.row(d.key).copied().with_context(|| {
                    format!("{}: field 0x{:08x} is in no row of the table (vault_kinds)", k.as_str(), d.key)
                })?;
                let t = schema.type_info(d.type_hash).with_context(|| format!("type of 0x{:08x}", d.key))?;
                let name = vrec::field_name(d.key, names.fields.get(&d.key).map(String::as_str));
                let seen: Vec<&FieldData> = values
                    .iter()
                    .filter_map(|v| v.iter().find(|(_, f)| f.key == d.key))
                    .map(|(_, f)| &f.data)
                    .collect();
                let strukt = (t.kind == ValueKind::Raw).then(|| struct_type(&t.name)).flatten();
                if t.kind == ValueKind::Raw && strukt.is_none() {
                    untyped.push((d.key, format!("{name}: a {} struct (its members are not typed yet)", t.name)));
                    continue;
                }
                let targets = |c: u32| -> Vec<String> {
                    ref_names.iter().filter(|((cc, _), _)| *cc == c).map(|(_, n)| n.clone()).collect()
                };
                let (elem, source) = elem_type(t.kind, strukt, &seen, &|r| ref_text(&ref_names, r), &targets);
                let (elem, source) = match bound(k, d.key) {
                    Some(b) if matches!(elem, FieldType::Scalar(Scalar::Int { .. })) => {
                        (FieldType::Scalar(Scalar::Int { min: b.min, max: b.max }), b.source.to_string())
                    }
                    Some(_) => bail!("{}: field 0x{:08x} has a bound but is no integer", k.as_str(), d.key),
                    None => (elem, source),
                };
                let array = d.is_array();
                let ty = if array {
                    // PORT(choice): a list at most its field's capacity and at most 1 024 items (MAX_LIST); the
                    // nine classes' lists are dynamic (capacity 65 535 in attribdb_schema.vlt), the longest on the
                    // disc has 22 items (loading_tip_choosers chapter_10_drop_dd, field 0xA6586CCF); the console
                    // reads the count a vault's array header holds (16 bits, at most the capacity), and no package
                    // changes its vaults.
                    let cap = usize::from(d.max_count).min(ssx_content::limits::MAX_LIST);
                    FieldType::List { elem: Box::new(elem), min: 0, max: cap, ascending: false }
                } else {
                    elem
                };
                let class = row.read.class().unwrap_or(Class::Presentation);
                let ty = with_class(ty, class);
                let field = FieldSpec {
                    key: d.key,
                    name,
                    type_hash: d.type_hash,
                    kind: t.kind,
                    array,
                    ty,
                    class,
                    source,
                    note: format!("{}{}", t.name, readers_note(row.read)),
                };
                fields.push(Spec { field, row, strukt });
            }
            kinds.insert(k, KindRecords { class, by_path, fields, untyped });
        }
        Ok(DiscVaultRecords { vaults, kinds, ref_names, ref_keys })
    }
}

fn readers_note(read: Read) -> String {
    match read {
        Read::Simulation(a) | Read::View(a) | Read::Presentation(a) => format!(": read by {a}"),
        Read::NotPorted(a) => format!(": read by {a}; kept (no reader of the port)"),
        Read::Unread => ": kept (no reader found)".into(),
    }
}

fn ref_text(names: &BTreeMap<(u32, u32), String>, r: &RefSpec) -> String {
    if r.collection == 0 {
        return String::new();
    }
    names.get(&(r.class, r.collection)).cloned().unwrap_or_else(|| format!("0x{:08x}/0x{:08x}", r.class, r.collection))
}

const STORAGE: &str = "the type's storage range (the readers check none)";

fn elem_type(
    kind: ValueKind,
    strukt: Option<&'static StructType>,
    seen: &[&FieldData],
    refs: &dyn Fn(&RefSpec) -> String,
    targets: &dyn Fn(u32) -> Vec<String>,
) -> (FieldType, String) {
    let s = FieldType::Scalar;
    let int = |min: i64, max: i64| (s(Scalar::Int { min, max }), STORAGE.to_string());
    let float = || {
        let m = f64::from(f32::MAX);
        FieldType::Scalar(Scalar::Float { min: -m, max: m, f32: true })
    };
    let floats = |n: usize| (FieldType::Tuple(vec![float(); n]), "any finite 32-bit floats (storage)".to_string());
    match kind {
        ValueKind::Bool => (s(Scalar::Bool), String::new()),
        ValueKind::Int8 => int(i8::MIN.into(), i8::MAX.into()),
        ValueKind::UInt8 => int(0, u8::MAX.into()),
        ValueKind::Int16 => int(i16::MIN.into(), i16::MAX.into()),
        ValueKind::UInt16 => int(0, u16::MAX.into()),
        ValueKind::Int32 => int(i32::MIN.into(), i32::MAX.into()),
        ValueKind::UInt32 | ValueKind::Key => int(0, u32::MAX.into()),
        ValueKind::Int64 => int(i64::MIN, i64::MAX),
        // PORT(choice): a UInt64 at most i64::MAX, TOML's largest integer (a package's records are TOML); none of the
        // nine classes' fields is a UInt64 (attribdb_schema.vlt), the console reads the vault's 8 bytes as stored.
        ValueKind::UInt64 => int(0, i64::MAX),
        ValueKind::Float => (float(), "any finite 32-bit float (storage)".into()),
        ValueKind::Vector2 => floats(2),
        ValueKind::Vector3 => floats(3),
        ValueKind::Vector4 => floats(4),
        ValueKind::Text => (
            s(Scalar::Text { max: MAX_TEXT, one_of: Vec::new() }),
            format!("at most {MAX_TEXT} bytes (the port's cap; the readers copy a C string)"),
        ),
        ValueKind::RefSpec | ValueKind::ClassRefSpec(_) => {
            let mut classes: Vec<u32> = match kind {
                ValueKind::ClassRefSpec(c) => vec![c],
                _ => seen.iter().flat_map(|d| values(d)).filter_map(ref_class).collect(),
            };
            classes.sort_unstable();
            classes.dedup();
            let mut one_of: Vec<String> = classes.iter().flat_map(|&c| targets(c)).collect();
            let null = seen.iter().flat_map(|d| values(d)).any(|v| matches!(v, Value::Ref(r) if r.collection == 0));
            if null {
                one_of.push(String::new());
            }
            for v in seen.iter().flat_map(|d| values(d)) {
                if let Value::Ref(r) = v {
                    let t = refs(r);
                    if !one_of.contains(&t) {
                        one_of.push(t);
                    }
                }
            }
            one_of.sort();
            one_of.dedup();
            let max = one_of.iter().map(String::len).max().unwrap_or(0);
            let n = one_of.len();
            (
                s(Scalar::Text { max, one_of }),
                format!("a collection of its class ({n}){}", if null { " or none" } else { "" }),
            )
        }
        ValueKind::Raw => match strukt {
            Some(st) => (FieldType::Table(Box::new(struct_schema(st))), format!("its members: {}", st.reader)),
            None => (s(Scalar::Int { min: 0, max: u32::MAX.into() }), STORAGE.into()),
        },
    }
}

fn values(d: &FieldData) -> Vec<&Value> {
    match d {
        FieldData::Single(v) => vec![v],
        FieldData::Array(vs) => vs.iter().collect(),
    }
}

fn ref_class(v: &Value) -> Option<u32> {
    match v {
        Value::Ref(r) if r.collection != 0 => Some(r.class),
        _ => None,
    }
}

fn with_class(ty: FieldType, class: Class) -> FieldType {
    match ty {
        FieldType::Table(mut rs) => {
            for f in rs.fields.values_mut() {
                f.class = class;
            }
            FieldType::Table(rs)
        }
        t => t,
    }
}

fn struct_schema(st: &StructType) -> RecordSchema {
    let mut rs = RecordSchema::new(st.name);
    for m in st.members {
        let one = match m.elem {
            Elem::U32 => FieldType::Scalar(Scalar::Int { min: m.min, max: m.max }),
            Elem::F32 => {
                let x = f64::from(f32::MAX);
                FieldType::Scalar(Scalar::Float { min: -x, max: x, f32: true })
            }
        };
        let ty = if m.len == 1 { one } else { FieldType::Tuple(vec![one; m.len]) };
        let source = if m.source.is_empty() { "any finite 32-bit float (storage)" } else { m.source };
        let f =
            FieldSchema { ty, class: Class::Simulation, source: source.into(), note: String::new(), optional: false };
        rs.fields.insert(m.name.into(), f);
    }
    rs
}

fn struct_table(st: &StructType, bytes: &[u8]) -> Option<toml::Table> {
    if bytes.len() != st.size {
        return None;
    }
    let word = |o: usize| bytes.get(o..o + 4).map(|w| [w[0], w[1], w[2], w[3]]);
    let mut t = toml::Table::new();
    for m in st.members {
        let one = |i: usize| -> Option<toml::Value> {
            let w = word(m.offset + 4 * i)?;
            Some(match m.elem {
                Elem::U32 => toml::Value::Integer(u32::from_be_bytes(w).into()),
                Elem::F32 => toml::Value::Float(ssx_content::data::ant::float(f32::from_be_bytes(w))),
            })
        };
        let v = if m.len == 1 { one(0)? } else { toml::Value::Array((0..m.len).map(one).collect::<Option<_>>()?) };
        t.insert(m.name.into(), v);
    }
    Some(t)
}

fn struct_bytes(st: &StructType, bytes: &[u8], table: &toml::Table) -> Result<Vec<u8>, String> {
    if bytes.len() != st.size {
        return Err(format!("a {} value of {} bytes (the type has {})", st.name, bytes.len(), st.size));
    }
    let mut out = bytes.to_vec();
    for (k, v) in table {
        let m = st.members.iter().find(|m| m.name == k).ok_or_else(|| format!("{k}: no member of {}", st.name))?;
        let items: Vec<&toml::Value> = match (m.len, v) {
            (1, v) => vec![v],
            (n, toml::Value::Array(a)) if a.len() == n => a.iter().collect(),
            (n, _) => return Err(format!("{k}: {n} values expected")),
        };
        for (i, x) in items.into_iter().enumerate() {
            let w = match m.elem {
                Elem::U32 => {
                    let n = x.as_integer().filter(|n| (m.min..=m.max).contains(n));
                    let n = n.ok_or_else(|| format!("{k}: an integer {} … {} expected", m.min, m.max))?;
                    u32::try_from(n).map_err(|e| format!("{k}: {e}"))?.to_be_bytes()
                }
                Elem::F32 => {
                    let f = ssx_content::data::check::number(x).filter(|f| f.is_finite());
                    let f =
                        f.and_then(ssx_content::data::check::narrow).ok_or_else(|| format!("{k}: a finite number"))?;
                    f.to_be_bytes()
                }
            };
            let at = m.offset + 4 * i;
            out[at..at + 4].copy_from_slice(&w);
        }
    }
    if st.name == CATCHUP_CURVE_TYPE {
        check_catchup_points(&catchup_points(&out)).map_err(|e| format!("the curve: {e}"))?;
    }
    Ok(out)
}

const CATCHUP_CURVE_TYPE: &str = "FN::TCBSpline8Variable";

// PORT(choice): a package's catch-up curve is refused (`mod check`, and the record at its load) when a point's x lies
// beyond ±f32::MAX/2 = ±1.7014117e38 (the bound under which `FUN_82ACE7B0`'s differences of xs cannot overflow); the
// disc's six curves have xs −50 … 100. The console evaluated whatever the vault held: the differences overflow to ±∞
// and t to NaN or ±∞, and a NaN factor far from the end ran into the race clock (rnhostile10, finding 2).
pub const MAX_CATCHUP_X: f32 = f32::MAX / 2.0;

// PORT(choice): a package's catch-up curve is refused when a point's y lies beyond ±f32::MAX/3 = ±1.1342745e38 (the
// bound under which `FUN_82ACE7B0` cannot overflow); the disc's six curves have ys 0.3 … 2.0. The console evaluated
// whatever the vault held (rnhostile10, finding 2: ys of ±f32::MAX gave a NaN factor at a lead of 0).
pub const MAX_CATCHUP_Y: f32 = f32::MAX / 3.0;

fn catchup_points(bytes: &[u8]) -> Vec<(f32, f32)> {
    let word = |o: usize| bytes.get(o..o + 4).and_then(|w| w.try_into().ok());
    let n = word(0x10).map_or(0, u32::from_be_bytes) as usize;
    if n > 8 {
        return Vec::new();
    }
    (0..n)
        .filter_map(|k| Some((f32::from_be_bytes(word(0x14 + 4 * k)?), f32::from_be_bytes(word(0x34 + 4 * k)?))))
        .collect()
}

// PORT(choice): the xs must rise strictly: `FUN_82ACE5B8` walks back from the point it found last (+0x54) while x is
// below it and forward to the first point above x, so for xs out of order its segment (and a `t` outside [0, 1], an
// overflow) depends on the race's history; every disc curve's xs rise (six curves, 5 or 7 points). The console took
// any order.
pub fn check_catchup_points(points: &[(f32, f32)]) -> Result<(), String> {
    for (k, &(x, y)) in points.iter().enumerate() {
        if !(x.is_finite() && x.abs() <= MAX_CATCHUP_X) {
            return Err(format!("point {k}'s x {x} is not within ±{MAX_CATCHUP_X:e}"));
        }
        if !(y.is_finite() && y.abs() <= MAX_CATCHUP_Y) {
            return Err(format!("point {k}'s y {y} is not within ±{MAX_CATCHUP_Y:e}"));
        }
        if k > 0 && x <= points[k - 1].0 {
            return Err(format!("point {k}'s x {x} does not rise above point {}'s {}", k - 1, points[k - 1].0));
        }
    }
    Ok(())
}

impl DiscVaultRecords {
    fn kind_of(&self, id: &ContentId) -> Option<&KindRecords> {
        let Kind::Vault(k) = id.kind() else { return None };
        self.kinds.get(&k)
    }

    fn vault(&self, file: VaultFile) -> &DiscVault {
        &self.vaults[file as usize]
    }

    pub fn schema_of(&self, id: &ContentId) -> Option<RecordSchema> {
        let k = self.kind_of(id)?;
        k.by_path.get(id.path())?;
        let specs: Vec<FieldSpec> = k.fields.iter().map(|s| s.field.clone()).collect();
        let mut rs = vrec::schema(id.kind().as_str(), &specs);
        for s in &k.fields {
            if let Some(f) = rs.fields.get_mut(&s.field.name) {
                f.optional = true;
                if let Some(why) = s.kept() {
                    f.source = format!("kept: {why}; the disc's value stays (an override repeats it)");
                }
            }
        }
        Some(rs)
    }

    pub fn record(&self, id: &ContentId) -> Result<toml::Table, String> {
        let k = self.kind_of(id).ok_or_else(|| format!("{id}: not a vault record"))?;
        let &(_, i) = k.by_path.get(id.path()).ok_or_else(|| format!("{id}: no such record"))?;
        let v = self.vault(k.class.vault);
        let values = collection::with_inherited(&v.cols, &v.decoded, &v.index, i).map_err(|e| e.to_string())?;
        let plain: Vec<FieldSpec> = k.fields.iter().filter(|s| s.strukt.is_none()).map(|s| s.field.clone()).collect();
        let mut t = vrec::to_table(&plain, &values, &|r| ref_text(&self.ref_names, r));
        for s in k.fields.iter() {
            let Some(st) = s.strukt else { continue };
            let Some((_, f)) = values.iter().find(|(_, f)| f.key == s.field.key) else { continue };
            if let FieldData::Single(Value::Raw { bytes, .. }) = &f.data
                && let Some(st_t) = struct_table(st, bytes)
            {
                t.insert(s.field.name.clone(), toml::Value::Table(st_t));
            }
        }
        Ok(t)
    }

    pub fn rules(&self, id: &ContentId, table: &toml::Table) -> Vec<(String, String)> {
        let Some(k) = self.kind_of(id) else { return Vec::new() };
        let Ok(disc) = self.record(id) else { return Vec::new() };
        let mut out = Vec::new();
        for s in &k.fields {
            let (Some(why), Some(v)) = (s.kept(), table.get(&s.field.name)) else { continue };
            if disc.get(&s.field.name) != Some(v) {
                out.push((
                    s.field.name.clone(),
                    format!("kept: {why}; the disc's value stays (an override repeats it)"),
                ));
            }
        }
        out
    }

    pub fn ties(&self, changed: &BTreeMap<ContentId, toml::Table>) -> Vec<(ContentId, String)> {
        let mut out = Vec::new();
        for kind in VaultKind::ALL {
            let Some((key, why)) = distinct(kind) else { continue };
            let Some(name) = self.field_name(kind, key) else { continue };
            let number = |v: Option<&toml::Value>| match v {
                Some(toml::Value::Float(f)) => Some(*f),
                Some(toml::Value::Integer(i)) => Some(*i as f64),
                _ => None,
            };
            let values: Vec<(ContentId, Option<f64>)> = self
                .ids(kind)
                .into_iter()
                .map(|id| {
                    let v = match changed.get(&id).and_then(|t| t.get(name)) {
                        Some(v) => number(Some(v)),
                        None => number(self.record(&id).ok().as_ref().and_then(|t| t.get(name))),
                    };
                    (id, v)
                })
                .collect();
            for (id, v) in values.iter().filter(|(id, _)| changed.contains_key(id)) {
                let Some(v) = v else { continue };
                let same: Vec<String> =
                    values.iter().filter(|(o, w)| o != id && *w == Some(*v)).map(|(o, _)| o.to_string()).collect();
                if !same.is_empty() {
                    out.push((id.clone(), format!("{name}: {v} as {} ({why})", same.join(", "))));
                }
            }
        }
        out
    }

    pub fn key_of(&self, id: &ContentId) -> Option<(u32, u32)> {
        let k = self.kind_of(id)?;
        k.by_path.get(id.path()).map(|&(key, _)| (k.class.class, key))
    }

    pub fn ids(&self, kind: VaultKind) -> Vec<ContentId> {
        let Some(k) = self.kinds.get(&kind) else { return Vec::new() };
        let ns = ssx_content::BASE_NAMESPACE;
        k.by_path.keys().filter_map(|p| ContentId::new(ns, Kind::Vault(kind), p).ok()).collect()
    }

    pub fn id_of(&self, kind: VaultKind, key: u32) -> Option<ContentId> {
        let k = self.kinds.get(&kind)?;
        let path = k.by_path.iter().find(|(_, (c, _))| *c == key).map(|(p, _)| p)?;
        ContentId::new(ssx_content::BASE_NAMESPACE, Kind::Vault(kind), path).ok()
    }

    pub fn field_name(&self, kind: VaultKind, key: u32) -> Option<&str> {
        self.kinds.get(&kind)?.fields.iter().find(|s| s.field.key == key).map(|s| s.field.name.as_str())
    }

    pub fn collections(&self, kind: VaultKind) -> usize {
        let class = kind.spec();
        self.vault(class.vault).cols.iter().filter(|c| c.class == class.class).count()
    }

    pub fn changeable(&self, kind: VaultKind) -> Vec<&str> {
        let Some(k) = self.kinds.get(&kind) else { return Vec::new() };
        k.fields.iter().filter(|s| s.kept().is_none()).map(|s| s.field.name.as_str()).collect()
    }

    pub fn untyped(&self, kind: VaultKind) -> &[(u32, String)] {
        self.kinds.get(&kind).map_or(&[], |k| &k.untyped)
    }

    pub fn ref_of(&self, class: u32, s: &str) -> Option<RefSpec> {
        if s.is_empty() {
            return Some(RefSpec { class, collection: 0 });
        }
        self.ref_keys.get(s).copied().filter(|r| class == 0 || r.class == class)
    }
}

impl DiscVaultRecords {
    pub fn fields_of(&self, id: &ContentId, table: &toml::Table) -> Result<Vec<Field>, String> {
        let k = self.kind_of(id).ok_or_else(|| format!("{id}: not a vault record"))?;
        let &(_, i) = k.by_path.get(id.path()).ok_or_else(|| format!("{id}: no such record"))?;
        let disc = self.record(id)?;
        let v = self.vault(k.class.vault);
        let values = collection::with_inherited(&v.cols, &v.decoded, &v.index, i).map_err(|e| e.to_string())?;
        let mut out: Vec<Field> = Vec::new();
        for s in &k.fields {
            let Some(want) = table.get(&s.field.name) else { continue };
            if disc.get(&s.field.name) == Some(want) || s.kept().is_some() {
                continue;
            }
            if let Some(st) = s.strukt {
                let have = values.iter().find(|(_, f)| f.key == s.field.key).map(|(_, f)| &f.data);
                let Some(FieldData::Single(Value::Raw { bytes, .. })) = have else {
                    return Err(format!("{}: the disc has no {} value to change", s.field.name, st.name));
                };
                let t = want.as_table().ok_or_else(|| format!("{}: a table expected", s.field.name))?;
                let bytes = struct_bytes(st, bytes, t).map_err(|e| format!("{}: {e}", s.field.name))?;
                let data = FieldData::Single(Value::Raw { bytes, pointers: Vec::new() });
                out.push(Field { key: s.field.key, type_hash: s.field.type_hash, source: FieldSource::Inline, data });
                continue;
            }
            let one: toml::Table = [(s.field.name.clone(), want.clone())].into_iter().collect();
            vrec::apply(std::slice::from_ref(&s.field), &mut out, &one, &|c, t| self.ref_of(c, t))?;
        }
        Ok(out)
    }
}

impl Source for DiscVaultRecords {
    fn name(&self) -> &str {
        ssx_content::BASE_NAMESPACE
    }

    fn has(&self, id: &ContentId) -> bool {
        id.namespace() == ssx_content::BASE_NAMESPACE
            && self.kind_of(id).is_some_and(|k| k.by_path.contains_key(id.path()))
    }

    fn load(&self, id: &ContentId) -> Result<Asset, LoadError> {
        self.record(id).map(Asset::Record).map_err(|message| LoadError::Failed { id: id.clone(), message })
    }

    fn list(&self, kind: Kind) -> Vec<ContentId> {
        match kind {
            Kind::Vault(k) => self.ids(k),
            _ => Vec::new(),
        }
    }
}

pub fn kinds() -> Vec<Kind> {
    VaultKind::ALL.iter().map(|&k| Kind::Vault(k)).collect()
}

#[derive(Clone, Debug)]
pub struct RoutedVaultRecord {
    pub id: ContentId,
    pub table: toml::Table,
    pub fields: Vec<Field>,
}

pub type RoutedVaultRecords = BTreeMap<(u32, u32), RoutedVaultRecord>;

#[derive(Default)]
pub struct VaultRecordsCache {
    pub(in crate::content) disc: OnceLock<Option<Arc<DiscVaultRecords>>>,
    pub(in crate::content) mounted: std::sync::atomic::AtomicBool,
    pub(in crate::content) routed: Mutex<Option<(super::events::Generation, Arc<RoutedVaultRecords>)>>,
}

impl GameContent {
    pub fn disc_vault_records(&self) -> Option<Arc<DiscVaultRecords>> {
        self.data
            .vault_records
            .disc
            .get_or_init(|| match DiscVaultRecords::load(self.big_root()) {
                Ok(d) => Some(Arc::new(d)),
                Err(e) => {
                    self.notice(format!("content: the disc's vault records: {e:#}"));
                    None
                }
            })
            .clone()
    }

    pub fn packages_provide_vault(&self) -> bool {
        VaultKind::ALL.iter().any(|&k| self.packages_provide(Kind::Vault(k)))
    }

    pub(in crate::content) fn mount_vault_records(&self, registry: &mut ssx_content::Registry) -> bool {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        let wanted = VaultKind::ALL.iter().any(|&k| crate::content::store::provides_kind(registry, Kind::Vault(k)));
        if !wanted || self.data.vault_records.mounted.load(Acquire) {
            return false;
        }
        let Some(d) = self.disc_vault_records() else { return false };
        if self.data.vault_records.mounted.swap(true, AcqRel) {
            return false;
        }
        registry.mount(ssx_content::Layer::Base, 0, Box::new(crate::content::store::Shared(d)));
        true
    }

    pub fn routed_vault_records(&self) -> Arc<RoutedVaultRecords> {
        let key = (self.generation(), self.sim_policy() as u8);
        let lock = || self.data.vault_records.routed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((k, r)) = lock().as_ref()
            && *k == key
        {
            return r.clone();
        }
        let r = Arc::new(self.build_routed_vault_records());
        *lock() = Some((key, r.clone()));
        r
    }

    fn build_routed_vault_records(&self) -> RoutedVaultRecords {
        let mut out = RoutedVaultRecords::new();
        if !self.packages_provide_vault() {
            return out;
        }
        let Some(disc) = self.disc_vault_records() else { return out };
        for id in self.changed_ids(&kinds()) {
            let Some(at) = disc.key_of(&id).filter(|_| id.namespace() == ssx_content::BASE_NAMESPACE) else {
                self.notice(format!(
                    "content: {id} not added ({}); a package changes the disc's records",
                    added_why(&id)
                ));
                continue;
            };
            match self.vault_record(&disc, &id) {
                Ok(None) => {}
                Ok(Some((table, source))) => match disc.fields_of(&id, &table) {
                    Ok(fields) if fields.is_empty() => {}
                    Ok(fields) => {
                        self.info(format!("content: {id}: from {source}"));
                        out.insert(at, RoutedVaultRecord { id, table, fields });
                    }
                    Err(why) => self.notice(format!("content: {id} not used ({why}); the disc's values are")),
                },
                Err(why) => self.notice(format!("content: {id} not used ({why}); the disc's values are")),
            }
        }
        loop {
            let changed: BTreeMap<ContentId, toml::Table> =
                out.values().map(|r| (r.id.clone(), r.table.clone())).collect();
            let ties = disc.ties(&changed);
            if ties.is_empty() {
                break;
            }
            for (id, why) in ties {
                self.notice(format!("content: {id} not used ({why}); the disc's values are"));
                out.retain(|_, r| r.id != id);
            }
        }
        out
    }

    fn vault_record(&self, disc: &DiscVaultRecords, id: &ContentId) -> Result<Option<(toml::Table, String)>, String> {
        use ssx_content::policy::ClientMods;
        let base = disc.record(id)?;
        let (all, source, _) = self.routed_record(id, base.clone())?;
        let (sim, _, _) = self.sim_record(id, base.clone())?;
        let schema = disc.schema_of(id).ok_or_else(|| format!("{id}: no such record"))?;
        let mut t = toml::Table::new();
        for (name, f) in &schema.fields {
            let from =
                if f.class == Class::Presentation && self.sim_policy() != ClientMods::None { &all } else { &sim };
            if let Some(v) = from.get(name) {
                t.insert(name.clone(), v.clone());
            }
        }
        for (k, v) in all.iter().filter(|(k, _)| !schema.fields.contains_key(*k)) {
            t.insert(k.clone(), v.clone());
        }
        let spans = ssx_content::data::spans::Spans::default();
        let mode = ssx_content::data::Mode::Whole;
        let mut why: Vec<String> = ssx_content::data::check_table(&schema, &t, &spans, mode)
            .iter()
            .take(8)
            .map(|p| format!("{}: {}", p.path, p.message))
            .collect();
        why.extend(disc.rules(id, &t).into_iter().map(|(p, w)| format!("{p}: {w}")));
        if !why.is_empty() {
            return Err(why.join("; "));
        }
        Ok((t != base).then_some((t, source)))
    }
}

pub fn added_why(id: &ContentId) -> String {
    match id.kind() {
        Kind::Vault(k) => match ssx_content::data::vault_kinds::iterated(k) {
            None => format!("the game reads {} records by fixed keys", k.as_str()),
            Some(walk) => {
                format!("the game walks {} ({walk}), but no reader of the port takes an added record of it", k.as_str())
            }
        },
        k => format!("{} records are changed, not added", k.as_str()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spline() -> (&'static StructType, Vec<u8>) {
        let st = struct_type("TCBSpline8Variable").expect("typed");
        let mut b = vec![0xA5u8; st.size];
        b[0x10..0x14].copy_from_slice(&7u32.to_be_bytes());
        for i in 0..8 {
            b[0x14 + 4 * i..0x18 + 4 * i].copy_from_slice(&(i as f32).to_be_bytes());
            b[0x34 + 4 * i..0x38 + 4 * i].copy_from_slice(&(2.0 * i as f32).to_be_bytes());
        }
        (st, b)
    }

    #[test]
    fn a_struct_value_round_trips_and_keeps_its_other_bytes() {
        let (st, b) = spline();
        let t = struct_table(st, &b).expect("members");
        assert_eq!(t["count"].as_integer(), Some(7));
        assert_eq!(struct_bytes(st, &b, &t).expect("same"), b);
        let patch: toml::Table = "count = 3\ny = [9.0, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0]".parse().unwrap();
        let out = struct_bytes(st, &b, &patch).expect("in range");
        assert_eq!(&out[..0x10], &b[..0x10]);
        assert_eq!(out[0x10..0x14], 3u32.to_be_bytes());
        assert_eq!(&out[0x14..0x34], &b[0x14..0x34]);
        assert_eq!(out[0x34..0x38], 9.0f32.to_be_bytes());
    }

    #[test]
    fn hostile_struct_members_are_refused() {
        let (st, b) = spline();
        for text in [
            "count = 9",
            "count = -1",
            "count = 4294967297",
            "count = \"7\"",
            "x = [1.0, 2.0]",
            "x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0]",
            "y = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, \"8\"]",
            "y = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 1e39]",
            "y = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, nan]",
            "closed = 1",
        ] {
            let t: toml::Table = text.parse().unwrap();
            let e = struct_bytes(st, &b, &t).expect_err(text);
            let first = text.split(' ').next().unwrap();
            assert!(e.contains(first), "{text}: {e}");
        }
        let zero: toml::Table = "count = 0".parse().unwrap();
        assert_eq!(struct_bytes(st, &b, &zero).expect("no curve")[0x10..0x14], 0u32.to_be_bytes());
        assert!(struct_bytes(st, &b[..0x50], &toml::Table::new()).is_err());
        assert!(struct_table(st, &b[..0x50]).is_none());
    }

    #[test]
    fn a_catchup_curve_that_could_overflow_is_refused() {
        assert_eq!((MAX_CATCHUP_X.to_bits(), MAX_CATCHUP_Y.to_bits()), (0x7EFF_FFFF, 0x7EAA_AAAA));
        assert_eq!((MAX_CATCHUP_X * 2.0, MAX_CATCHUP_Y * 3.0), (f32::MAX, f32::MAX));
        let (st, b) = spline();
        let four = |xs: &str, ys: &str| -> toml::Table {
            format!("count = 4\nx = [{xs}, 0.0, 0.0, 0.0, 0.0]\ny = [{ys}, 0.0, 0.0, 0.0, 0.0]").parse().unwrap()
        };
        let max = "3.4028234663852886e38";
        for (xs, ys, why) in [
            ("-30.0, -20.0, 20.0, 30.0", &*format!("-{max}, -{max}, {max}, {max}"), "point 0's y"),
            ("-30.0, -20.0, 20.0, 30.0", "1e38, -1e38, 1.2e38, -1e38", "point 2's y"),
            ("0.0, 50.0, -50.0, 10.0", "1.0, 2.0, 3.0, 4.0", "point 2's x -50 does not rise above point 1's 50"),
            ("-30.0, -30.0, 20.0, 30.0", "1.0, 2.0, 3.0, 4.0", "point 1's x -30 does not rise"),
            (&*format!("-{max}, 0.0, 1.0, 2.0"), "1.0, 2.0, 3.0, 4.0", "point 0's x"),
        ] {
            let e = struct_bytes(st, &b, &four(xs, ys)).expect_err(why);
            assert!(e.starts_with("the curve: ") && e.contains(why), "{why}: {e}");
        }
        let edge = four(
            &format!("{:?}, -1e-30, 1e-30, {:?}", -MAX_CATCHUP_X, MAX_CATCHUP_X),
            &format!("{:?}, {:?}, {:?}, {:?}", MAX_CATCHUP_Y, -MAX_CATCHUP_Y, MAX_CATCHUP_Y, -MAX_CATCHUP_Y),
        );
        assert!(struct_bytes(st, &b, &edge).is_ok());
        let none: toml::Table = format!("count = 0\ny = [{max}, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]").parse().unwrap();
        assert!(struct_bytes(st, &b, &none).is_ok());
    }

    #[test]
    fn content_schema_lists_every_vault_kind() {
        let listed: Vec<&str> = crate::content::modtool::schema::KINDS.iter().map(|k| k.name).collect();
        for k in VaultKind::ALL {
            assert!(listed.contains(&k.as_str()), "{}", k.as_str());
        }
    }

    #[test]
    fn adds_are_refused_with_the_games_reason() {
        let id = |k: VaultKind| ContentId::new("mymod", Kind::Vault(k), "new").unwrap();
        assert!(added_why(&id(VaultKind::BotCatchup)).contains("fixed keys"));
        assert!(added_why(&id(VaultKind::Tutorial)).contains("walks"));
    }
}
