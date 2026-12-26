pub mod codec;
pub mod fields;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};
use ssx_content::data::{Mode, RecordSchema, check_table, spans};
use ssx_content::{Asset, ContentId, Kind, Layer, LoadError, Source};
use ssx_formats::attrib::collection::{self, Collection, DecodedCollection};
use ssx_formats::attrib::{RefSpec, Schema, Vault};

use self::codec::StoreField;
use self::fields::{FIELDS, Part, Range, Target};
use super::super::store::GameContent;
use crate::career::data::{CLASS_EQUIPMENT, INFO};

pub const KINDS: [Kind; 1] = [Kind::Store];
const ATTRIBDB: &str = "bootcache/data/xenon/attribdb/attribdb.vlt";
const SCHEMA: &str = "bootcache/data/xenon/attribdb/attribdb_schema.vlt";
const CLASS_DESCRIPTION: u32 = crate::career::data::CLASS_EQUIPMENT_DESCRIPTION;
const MEMBERS: u32 = 0x95DA_EEAD;
const GROUPS: u32 = 0x1A3F_D5C3;
const KIND_NAMES: [&str; 5] = ["suits", "boards", "gear", "boosts", "geotags"];

pub struct DiscStore {
    pub by_path: BTreeMap<String, (u32, Part)>,
    pub fields: Vec<(Part, StoreField)>,
    targets: BTreeMap<Target, Vec<String>>,
    cols: Vec<Collection>,
    decoded: Vec<DecodedCollection>,
    index: std::collections::HashMap<(u32, u32), usize>,
    ref_names: BTreeMap<(u32, u32), String>,
    ref_keys: BTreeMap<String, RefSpec>,
}

impl DiscStore {
    pub fn load(big: &Path) -> Result<DiscStore> {
        let read = |rel: &str| -> Result<(Vec<u8>, Vec<u8>)> {
            let p = big.join(rel);
            Ok((ssx_rules::read::read_file(&p)?, ssx_rules::read::read_file(&p.with_extension("bin"))?))
        };
        let (svlt, sbin) = read(SCHEMA)?;
        let schema = Schema::from_vault(&Vault::parse(&svlt, &sbin)?).context("reading the schema")?;
        let (vlt, bin) = read(ATTRIBDB)?;
        let vault = Vault::parse(&vlt, &bin).context("parsing attribdb.vlt")?;
        let cols = collection::collections(&vault)?;
        let decoded = cols.iter().map(|c| c.decode(&vault, &schema)).collect::<ssx_formats::Result<Vec<_>>>()?;
        let index = collection::index(&cols);
        let keys: Vec<u32> = FIELDS.iter().map(|d| d.key).collect();
        let (paths, names) = crate::content::records::store_records(big, &keys)?;
        let fields = store_fields(&schema, &names.fields)?;
        let mut by_path = BTreeMap::new();
        for (path, key) in paths {
            let Some(&i) = index.get(&(CLASS_EQUIPMENT, key)) else { continue };
            let part = if key == INFO {
                Part::Info
            } else if decoded[i].fields.iter().any(|f| f.key == MEMBERS) {
                Part::Group
            } else {
                Part::Template
            };
            by_path.insert(path, (key, part));
        }
        let ref_names = names.refs;
        let ref_keys =
            ref_names.iter().map(|(&(class, collection), n)| (n.clone(), RefSpec { class, collection })).collect();
        let text = |class: u32, key: u32| ref_names.get(&(class, key)).cloned();
        let children = |group: Option<bool>| -> Vec<String> {
            by_path
                .values()
                .filter(|(_, p)| *p != Part::Info && group.is_none_or(|g| (*p == Part::Group) == g))
                .filter_map(|&(k, _)| text(CLASS_EQUIPMENT, k))
                .collect()
        };
        let descriptions = cols.iter().filter(|c| c.class == CLASS_DESCRIPTION).filter_map(|c| text(c.class, c.key));
        let targets = BTreeMap::from([
            (Target::StoreChildren, children(None)),
            (Target::Templates, children(Some(false))),
            (Target::Descriptions, descriptions.collect::<BTreeSet<_>>().into_iter().collect()),
        ]);
        Ok(DiscStore { by_path, fields, targets, cols, decoded, index, ref_names, ref_keys })
    }
}

fn store_fields(schema: &Schema, names: &BTreeMap<u32, String>) -> Result<Vec<(Part, StoreField)>> {
    let class = schema.class(CLASS_EQUIPMENT).context("the schema has no equipment class")?;
    let mut out = Vec::with_capacity(FIELDS.len());
    for d in &FIELDS {
        let def = class.definitions.iter().find(|x| x.key == d.key).with_context(|| {
            format!("equipment has no field 0x{:08x} ({}): the store's decoders do not fit this disc", d.key, d.note)
        })?;
        let t = schema.type_info(def.type_hash).with_context(|| format!("field 0x{:08x}: no such type", d.key))?;
        if !fields::layout_fits(d.layout, t.kind, &t.name, t.size) || def.is_array() != d.count.is_some() {
            anyhow::bail!(
                "field 0x{:08x} is a {} (array {}), not the {:?} the decoder reads",
                d.key,
                t.name,
                def.is_array(),
                d.layout
            );
        }
        let name = ssx_content::data::vault::field_name(d.key, names.get(&d.key).map(String::as_str));
        let f = StoreField {
            key: d.key,
            name,
            type_hash: def.type_hash,
            kind: t.kind,
            layout: d.layout,
            array: d.count.is_some(),
        };
        out.push((d.part, f));
    }
    Ok(out)
}

fn ref_text(names: &BTreeMap<(u32, u32), String>, r: &RefSpec) -> String {
    if r.collection == 0 {
        return String::new();
    }
    names.get(&(r.class, r.collection)).cloned().unwrap_or_else(|| format!("0x{:08x}/0x{:08x}", r.class, r.collection))
}

impl DiscStore {
    fn fields_of(&self, part: Part) -> Vec<StoreField> {
        self.fields.iter().filter(|(p, _)| *p == part).map(|(_, f)| f.clone()).collect()
    }

    fn found(&self, id: &ContentId) -> Result<(u32, Part, usize), String> {
        let &(key, part) = self.by_path.get(id.path()).ok_or_else(|| format!("{id}: no such store record"))?;
        let &i = self.index.get(&(CLASS_EQUIPMENT, key)).ok_or_else(|| format!("{id}: no collection {key:#010x}"))?;
        Ok((key, part, i))
    }

    pub fn schema_of(&self, id: &ContentId) -> Option<RecordSchema> {
        let (_, part, _) = self.found(id).ok()?;
        let own = self.record(id).ok()?;
        let name = match part {
            Part::Info => "store info (equipment/info)",
            Part::Template => "store template (a child of equipment/5013a9ce)",
            Part::Group => "store template group (a child of equipment/5013a9ce)",
        };
        let mut rs = RecordSchema::new(name);
        for d in FIELDS.iter().filter(|d| d.part == part) {
            let Some((_, f)) = self.fields.iter().find(|(_, f)| f.key == d.key) else { continue };
            let targets = match d.range {
                Range::Ref(t) => self.targets.get(&t).map_or(&[][..], Vec::as_slice),
                _ => &[],
            };
            let fs = ssx_content::data::FieldSchema {
                ty: fields::field_type(d, targets),
                class: fields::CLASS,
                source: d.read_by.to_string(),
                note: d.note.to_string(),
                optional: !own.contains_key(&f.name),
            };
            rs.fields.insert(f.name.clone(), fs);
        }
        Some(rs)
    }

    pub fn record(&self, id: &ContentId) -> Result<toml::Table, String> {
        let (_, part, i) = self.found(id)?;
        let values =
            collection::with_inherited(&self.cols, &self.decoded, &self.index, i).map_err(|e| e.to_string())?;
        let mut t = toml::Table::new();
        for f in self.fields_of(part) {
            let Some((_, v)) = values.iter().find(|(_, v)| v.key == f.key) else { continue };
            let value = codec::data_to_toml(&f, &v.data, &|r| ref_text(&self.ref_names, r))
                .ok_or_else(|| format!("{id}: {} does not read as its layout", f.name))?;
            t.insert(f.name.clone(), value);
        }
        Ok(t)
    }

    pub fn ref_of(&self, class: u32, s: &str) -> Option<RefSpec> {
        self.ref_keys.get(s).copied().filter(|r| class == 0 || r.class == class)
    }

    pub fn checked(&self, id: &ContentId, table: &toml::Table) -> Result<(), String> {
        let schema = self.schema_of(id).ok_or_else(|| format!("{id}: no such store record"))?;
        let mut problems: Vec<String> = check_table(&schema, table, &Default::default(), Mode::Whole)
            .iter()
            .map(|p| format!("{}: {}", p.path, p.message))
            .collect();
        if problems.is_empty() {
            problems = self.rules(id, table).into_iter().map(|(at, why)| format!("{at}: {why}")).collect();
        }
        if problems.is_empty() {
            return Ok(());
        }
        Err(problems.into_iter().take(8).collect::<Vec<_>>().join("; "))
    }

    pub fn rules(&self, id: &ContentId, table: &toml::Table) -> Vec<(String, String)> {
        let Ok((_, part, _)) = self.found(id) else { return Vec::new() };
        let mut out = Vec::new();
        let pair = |v: &toml::Value| -> Option<(i64, i64)> {
            let a = v.as_array().filter(|a| a.len() == 2)?;
            Some((a[0].as_integer()?, a[1].as_integer()?))
        };
        for d in FIELDS.iter().filter(|d| d.part == part && matches!(d.range, Range::MinMax(_))) {
            let Some((_, f)) = self.fields.iter().find(|(_, f)| f.key == d.key) else { continue };
            let Some(v) = table.get(&f.name) else { continue };
            let items: Vec<(usize, &toml::Value)> = match (d.count, v.as_array()) {
                (Some(_), Some(a)) => a.iter().enumerate().collect(),
                _ => vec![(0, v)],
            };
            for (i, item) in items {
                if let Some((min, max)) = pair(item).filter(|(a, b)| a > b) {
                    let field = spans::child("", &f.name);
                    let at = if d.count.is_some() { spans::item(&field, i) } else { field };
                    out.push((at, format!("the min {min} is above the max {max}")));
                }
            }
        }
        out.extend(self.row_rules(part, table));
        out
    }

    // PORT(choice): a package's store record that empties a group's `members` (0x95DAEEAD) or names a template as one
    // of `info`'s five groups (0x1A3FD5C3) is refused with the reason, at the mod check and at load (the disc's record
    // stays): the template search 0x82520650 over a group of no rows has no candidate (count 0 at 0x82520858 →
    // 0x82520B24) and reads address 0 at 0x82520B60, and every generator call for that kind reaches it
    // (`Store_Refresh`'s top-up 0x8252440C, the purchase's replacement 0x825246E0, the level-up grant's 0x82491990);
    // the console read the vault's groups as they were (no packages).
    fn row_rules(&self, part: Part, table: &toml::Table) -> Vec<(String, String)> {
        let name_of = |key: u32| self.fields.iter().find(|(_, f)| f.key == key).map(|(_, f)| f.name.as_str());
        let mut out = Vec::new();
        match part {
            Part::Group => {
                let Some(name) = name_of(MEMBERS) else { return out };
                if table.get(name).and_then(toml::Value::as_array).is_some_and(Vec::is_empty) {
                    let why = "a template group of no templates: the store draws its kind's offers from a group's \
                               templates, and the game cannot generate one from an empty group";
                    out.push((spans::child("", name), why.to_string()));
                }
            }
            Part::Info => {
                let Some(name) = name_of(GROUPS) else { return out };
                let Some(groups) = table.get(name).and_then(toml::Value::as_array) else { return out };
                let field = spans::child("", name);
                for (k, text) in groups.iter().enumerate().filter_map(|(k, v)| Some((k, v.as_str()?))) {
                    let named = self.ref_of(CLASS_EQUIPMENT, text);
                    let part = named.and_then(|r| self.by_path.values().find(|&&(key, _)| key == r.collection));
                    if part.is_some_and(|&(_, p)| p != Part::Group) {
                        let kind = KIND_NAMES.get(k).copied().unwrap_or("?");
                        let why = format!(
                            "{} is a store template, not a template group: the store would have no templates to draw \
                             its {kind} from",
                            ssx_core::text::shown_max(text, ssx_core::text::PATH_CHARS)
                        );
                        out.push((spans::item(&field, k), why));
                    }
                }
            }
            Part::Template => {}
        }
        out
    }

    pub fn round_trips(&self, id: &ContentId, table: &toml::Table) -> Result<bool, String> {
        let (_, part, i) = self.found(id)?;
        let mut decoded = self.decoded.clone();
        let d = decoded.get_mut(i).ok_or_else(|| format!("{id}: no collection {i}"))?;
        codec::apply(&self.fields_of(part), &mut d.fields, table, &|c, s| self.ref_of(c, s))?;
        let values = collection::with_inherited(&self.cols, &decoded, &self.index, i).map_err(|e| e.to_string())?;
        let mut back = toml::Table::new();
        for f in self.fields_of(part) {
            if let Some((_, v)) = values.iter().find(|(_, v)| v.key == f.key)
                && let Some(x) = codec::data_to_toml(&f, &v.data, &|r| ref_text(&self.ref_names, r))
            {
                back.insert(f.name.clone(), x);
            }
        }
        Ok(back == *table)
    }

    pub fn apply_onto(
        &self,
        id: &ContentId,
        own: &mut Vec<collection::Field>,
        table: &toml::Table,
    ) -> Result<(), String> {
        let (_, part, _) = self.found(id)?;
        codec::apply(&self.fields_of(part), own, table, &|c, s| self.ref_of(c, s))
    }

    pub fn key_of(&self, id: &ContentId) -> Option<u32> {
        self.by_path.get(id.path()).map(|&(k, _)| k)
    }
}

impl Source for DiscStore {
    fn name(&self) -> &str {
        ssx_content::BASE_NAMESPACE
    }

    fn has(&self, id: &ContentId) -> bool {
        id.kind() == Kind::Store
            && id.namespace() == ssx_content::BASE_NAMESPACE
            && self.by_path.contains_key(id.path())
    }

    fn load(&self, id: &ContentId) -> Result<Asset, LoadError> {
        self.record(id).map(Asset::Record).map_err(|message| LoadError::Failed { id: id.clone(), message })
    }

    fn list(&self, kind: Kind) -> Vec<ContentId> {
        if kind != Kind::Store {
            return Vec::new();
        }
        self.by_path.keys().filter_map(|p| ContentId::new(ssx_content::BASE_NAMESPACE, kind, p).ok()).collect()
    }
}

pub struct RoutedStore {
    pub changes: BTreeMap<u32, (ContentId, toml::Table)>,
}

#[derive(Default)]
pub struct StoreCache {
    pub(in crate::content) disc: OnceLock<Option<Arc<DiscStore>>>,
    pub(in crate::content) mounted: std::sync::atomic::AtomicBool,
    routed: Mutex<Option<(super::events::Generation, Arc<RoutedStore>)>>,
}

impl GameContent {
    pub fn disc_store(&self) -> Option<Arc<DiscStore>> {
        self.data
            .store
            .disc
            .get_or_init(|| match DiscStore::load(self.big_root()) {
                Ok(d) => Some(Arc::new(d)),
                Err(e) => {
                    self.notice(format!("content: the disc's store records: {e:#}"));
                    None
                }
            })
            .clone()
    }

    pub(in crate::content) fn mount_store(&self, registry: &mut ssx_content::Registry) -> bool {
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        if !KINDS.iter().any(|&k| super::super::store::provides_kind(registry, k))
            || self.data.store.mounted.load(Acquire)
        {
            return false;
        }
        let Some(d) = self.disc_store() else { return false };
        if self.data.store.mounted.swap(true, AcqRel) {
            return false;
        }
        registry.mount(Layer::Base, 0, Box::new(super::super::store::Shared(d)));
        true
    }

    pub fn routed_store(&self) -> Arc<RoutedStore> {
        let key = (self.generation(), self.sim_policy() as u8);
        let mut slot = self.data.store.routed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((k, r)) = slot.as_ref()
            && *k == key
        {
            return r.clone();
        }
        let r = Arc::new(self.route_store_records());
        *slot = Some((key, r.clone()));
        r
    }

    fn route_store_records(&self) -> RoutedStore {
        let mut changes = BTreeMap::new();
        let Some(disc) = self.disc_store() else { return RoutedStore { changes } };
        for id in self.changed_ids(&KINDS) {
            let Some(key) = disc.key_of(&id).filter(|_| id.namespace() == ssx_content::BASE_NAMESPACE) else {
                self.notice(format!(
                    "content: {id}: no disc store record of that name (a package changes the store, not adds)"
                ));
                continue;
            };
            let routed = disc.record(&id).and_then(|base| {
                let (t, source, _) = self.record_for(&id, base.clone(), fields::CLASS)?;
                disc.checked(&id, &t)?;
                let changed: toml::Table = t.into_iter().filter(|(k, v)| base.get(k) != Some(v)).collect();
                Ok((changed, source))
            });
            match routed {
                Ok((changed, _)) if changed.is_empty() => {}
                Ok((changed, source)) => {
                    let names: Vec<&str> = changed.keys().map(String::as_str).collect();
                    self.info(format!("content: {id}: {} from {source}", names.join(", ")));
                    changes.insert(key, (id, changed));
                }
                Err(why) => self.notice(format!("content: {id} not used ({why}); the disc's values are")),
            }
        }
        RoutedStore { changes }
    }
}

// PORT(choice): a package's store record changes the fields whose values differ from the disc's record, written onto
// the copy of the collection the career reads (the player's tuner pack holds its own `equipment/info`, 15 levels): the
// tuner's other fields stay; the console registered the tuner pack above the disc's vaults and had no packages.
pub fn route_store(big_root: &Path, cols: &[Collection], decoded: &mut [DecodedCollection]) {
    let content = GameContent::of(big_root);
    if !KINDS.iter().any(|&k| content.packages_provide(k)) {
        return;
    }
    let routed = content.routed_store();
    let Some(disc) = content.disc_store() else { return };
    for (key, (id, changed)) in &routed.changes {
        let Some(i) = cols.iter().position(|c| c.class == CLASS_EQUIPMENT && c.key == *key) else { continue };
        let Some(d) = decoded.get_mut(i) else { continue };
        let mut own = d.fields.clone();
        match disc.apply_onto(id, &mut own, changed) {
            Ok(()) => d.fields = own,
            Err(e) => content.notice(format!("content: {id}: {e}; the vault's values are")),
        }
    }
}

#[cfg(test)]
mod tests;
