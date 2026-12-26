use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use ssx_assets::career::generated::{self, GeneratedDrop, SetupFields};
use ssx_assets::career::quick_select::{self, Counter, QuickSelectDrop};
use ssx_assets::career::{CareerDb, DropType, Event, Rules, UiDropRecord};
use ssx_formats::attrib::{FieldSource, fnv1};
use ssx_physics::event::EventType;

pub const CLASS_UI_DROP: u32 = fnv1(b"ui_drop");

pub const NAME: &[u8] = b"generated_liveevent_drop";

pub const STATUS_CUSTOM: i64 = 1;
pub const STATUS_FROM_TEMPLATE: i64 = 2;

pub const LAYOUT_FIELDS: [u32; 18] = [
    0xB9C2_CFC5,
    0xAFD5_EF64,
    0x4375_DFCA,
    0xE5FA_2B74,
    0xC8B4_8ED3,
    0xF2C4_3D5F,
    0xAF27_A974,
    0x2A38_BB0C,
    0x6318_0FCC,
    0x146B_5937,
    0x9A4C_11BE,
    0x555E_EBD2,
    0x2318_0B90,
    0xB693_9DED,
    0x6225_684A,
    0x89D0_2FA4,
    0xF1FA_C946,
    0x12BC_CFB5,
];

pub const TABLE_FIELDS: [u32; 22] = [
    0x10C3_85C4,
    0x8DEC_513D,
    0x76C7_D93D,
    0x2BAB_24B9,
    0xC7B7_41BF,
    0x3767_2E94,
    0xD4D5_8427,
    0xB683_B553,
    0xC211_FF58,
    0x7E5E_ED53,
    0x0B03_FC19,
    0x98E9_EBCC,
    0xB29D_587A,
    0x6CA1_C684,
    0xE8F3_D9AF,
    0xEBFB_2039,
    0x8296_DA5A,
    0x2101_12EA,
    0x5A0B_DB1E,
    0x45B5_F74A,
    0x0E24_143E,
    0xB1C0_1F64,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DropHandle {
    pub collection: u32,
    pub run_time: bool,
    pub word: u32,
}

impl DropHandle {
    pub fn valid(&self) -> bool {
        self.collection != 0 && self.word != 0
    }

    pub fn key(&self) -> u32 {
        self.collection
    }
}

pub trait UiDrops {
    fn record(&self, key: u32) -> Option<&Event>;
    fn order(&self) -> Vec<u32>;
    fn map1(&self, key: u32) -> u32;
    fn own(&self, key: u32) -> BTreeSet<u32>;
    fn ride_record(&self, key: u32) -> Option<UiDropRecord>;
    fn counter(&mut self) -> &mut Counter;
    fn put(&mut self, event: Event);
    fn free(&mut self, key: u32);

    fn lookup(&self, key: u32) -> DropHandle {
        let Some(e) = self.record(key) else { return DropHandle::default() };
        let word = if e.drop != 0 { e.drop } else { self.map1(key) };
        DropHandle { collection: key, run_time: self.is_run_time(key), word }
    }

    fn title(&self, key: u32) -> Option<&str>;

    fn is_run_time(&self, key: u32) -> bool;

    fn peak(&self, key: u32) -> u32;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GeneratedDrops {
    pub refs: BTreeMap<u32, u32>,
    pub own: BTreeMap<u32, BTreeSet<u32>>,
    pub parent: BTreeMap<u32, u32>,
    pub records: BTreeMap<u32, UiDropRecord>,
}

impl GeneratedDrops {
    pub fn acquire(&mut self, key: u32) {
        if let Some(n) = self.refs.get_mut(&key) {
            *n = n.saturating_add(1);
        }
    }

    pub fn parent(&self, key: u32) -> u32 {
        self.parent.get(&key).copied().unwrap_or(0)
    }

    pub fn release(&mut self, key: u32, class: &mut dyn UiDrops) {
        let Some(n) = self.refs.get_mut(&key) else { return };
        *n = n.saturating_sub(1);
        if *n == 0 {
            self.refs.remove(&key);
            self.own.remove(&key);
            self.parent.remove(&key);
            self.records.remove(&key);
            class.free(key);
        }
    }

    pub fn launch(&self, key: u32, career: &CareerDb) -> Option<GeneratedDrop> {
        let record = self.records.get(&key)?.clone();
        let e = career.event(key)?;
        Some(GeneratedDrop { record, setup: SetupFields { helicopter: e.helicopter, peak: e.peak_ref } })
    }
}

fn kind_texts(kind: u32) -> Option<(&'static str, &'static str, usize)> {
    match kind {
        2 => Some(("TXT_DROP_GOAL_TITLE_EXP_149", "TXT_DROP_GOAL_BODY_EXP_149", 1)),
        4 => Some(("TXT_DROP_GOAL_TITLE_EXP_150", "TXT_DROP_GOAL_BODY_EXP_150", 0)),
        6 => Some(("TXT_DROP_GOAL_TITLE_EXP_148", "TXT_DROP_GOAL_BODY_EXP_148", 2)),
        _ => None,
    }
}

pub fn make(
    class: &mut dyn UiDrops,
    store: &mut GeneratedDrops,
    out: &mut DropHandle,
    name: &[u8],
    source: &DropHandle,
    kind: u32,
) -> Option<u32> {
    let src = class.record(source.collection).cloned();
    let custom = src.as_ref().is_some_and(|e| e.custom_status == STATUS_CUSTOM);
    let texts = kind_texts(kind);
    let template_key = match (custom, texts) {
        (true, Some((_, _, i))) => src.as_ref().and_then(|e| e.unk_links.get(i).copied()).unwrap_or(0),
        _ => source.collection,
    };
    let template = class.record(template_key).cloned();
    let ride_of = |k: u32| store.records.get(&k).cloned().or_else(|| class.ride_record(k));
    let (src_ride, template_ride) = (ride_of(source.collection), ride_of(template_key));
    let layout_word = template.as_ref().or(src.as_ref()).map_or(0, |e| e.drop);
    let word = if layout_word != 0 { layout_word } else { class.map1(template_key) };
    let mut counter = *class.counter();
    let key = counter.key(name, |k| class.record(k).is_some());
    *class.counter() = counter;
    let mut released = None;
    let (prev, prev_ride) = if out.run_time {
        (class.record(out.collection).cloned(), store.records.get(&out.collection).cloned())
    } else {
        released = (out.collection != 0).then_some(out.collection);
        *out = DropHandle { collection: key, run_time: true, word: 0 };
        store.refs.insert(key, 1);
        (None, None)
    };
    let gkey = out.collection;
    let mut own = store.own.get(&gkey).cloned().unwrap_or_default();
    let mut e = match (&template, &prev) {
        (Some(t), _) => layout_copy(gkey, Some(t)),
        (None, Some(p)) => p.clone(),
        (None, None) => layout_copy(gkey, None),
    };
    let mut r = match (&template, &prev_ride) {
        (Some(_), _) => generated::layout_copy(gkey, template_ride.as_ref()),
        (None, Some(p)) => p.clone(),
        (None, None) => generated::layout_copy(gkey, None),
    };
    if template.is_some() {
        for &f in &own {
            if let Some(p) = &prev {
                copy_table_field(&mut e, p, f);
            }
            if let Some(p) = &prev_ride {
                generated::copy_table_field(&mut r, p, f);
            }
        }
    }
    if let Some(t) = &template {
        let t_own = store.own.get(&template_key).cloned().unwrap_or_else(|| class.own(template_key));
        for &f in &t_own {
            copy_table_field(&mut e, t, f);
            if let Some(t) = &template_ride {
                generated::copy_table_field(&mut r, t, f);
            }
        }
        own.extend(t_own);
    }
    for f in TABLE_FIELDS.into_iter().filter(|f| !own.contains(f)) {
        if let Some(s) = &src {
            copy_table_field(&mut e, s, f);
        }
        if let Some(s) = &src_ride {
            generated::copy_table_field(&mut r, s, f);
        }
    }
    e.drop_type = DropType::Custom;
    e.event_type = i64::from(kind);
    e.custom_status = if custom { STATUS_FROM_TEMPLATE } else { 0 };
    own.insert(0xB29D_587A);
    (r.kind, r.event_type) = (generated::DROP_TYPE, EventType::from_raw(kind));
    if let Some((title, body, _)) = texts {
        (e.hud_title, e.hud_body) = (title.to_string(), body.to_string());
        (r.title, r.body) = (Some(title.to_string()), Some(body.to_string()));
    }
    class.put(e);
    store.own.insert(gkey, own);
    store.parent.insert(gkey, source.collection);
    store.records.insert(gkey, r);
    out.word = word;
    released
}

pub fn set_event_type(class: &mut dyn UiDrops, store: &mut GeneratedDrops, handle: &DropHandle, kind: u32) {
    if !handle.run_time {
        return;
    }
    if let Some(mut e) = class.record(handle.collection).cloned() {
        e.event_type = i64::from(kind);
        class.put(e);
    }
    if let Some(r) = store.records.get_mut(&handle.collection) {
        r.event_type = EventType::from_raw(kind);
    }
}

fn hex(key: u32) -> String {
    format!("{key:08x}")
}

fn blank(key: u32) -> Event {
    Event {
        key,
        name: hex(key),
        drop: 0,
        event_type: 0,
        drop_type: DropType::from_raw(0),
        mode: String::new(),
        slot: String::new(),
        peak_short: String::new(),
        hud_title: String::new(),
        hud_body: String::new(),
        goal_body: String::new(),
        results_title: String::new(),
        results_body: String::new(),
        unlock_text: String::new(),
        deadly_descent: false,
        warning: 0,
        time_of_day: 0,
        cost: 0,
        difficulty: 0,
        reward: 0,
        places: None,
        targets: Vec::new(),
        required: Vec::new(),
        unk_b683b553: Vec::new(),
        rivals: Vec::new(),
        forced: Vec::new(),
        ghost_drop: false,
        unk_89d02fa4: false,
        unk_12bccfb5: 0,
        unk_0b03fc19: None,
        unk_98e9ebcc: Vec::new(),
        custom_status: 0,
        unk_links: [0; 3],
        peak_ref: 0,
        helicopter: 0,
        map_point: [0.0; 2],
        point: [0.0; 3],
    }
}

fn layout_copy(key: u32, template: Option<&Event>) -> Event {
    let empty = blank(key);
    let Some(t) = template else { return empty };
    let mut e = t.clone();
    e.key = key;
    if t.name == hex(t.key) {
        e.name = hex(key);
    }
    for f in TABLE_FIELDS {
        copy_table_field(&mut e, &empty, f);
    }
    e
}

fn copy_table_field(dst: &mut Event, src: &Event, field: u32) {
    match field {
        0x10C3_85C4 => dst.goal_body.clone_from(&src.goal_body),
        0x8DEC_513D => dst.results_title.clone_from(&src.results_title),
        0x76C7_D93D => dst.results_body.clone_from(&src.results_body),
        0x2BAB_24B9 => dst.unlock_text.clone_from(&src.unlock_text),
        0xC7B7_41BF => dst.places = src.places,
        0x3767_2E94 => dst.targets.clone_from(&src.targets),
        0xD4D5_8427 => dst.required.clone_from(&src.required),
        0xB683_B553 => dst.unk_b683b553.clone_from(&src.unk_b683b553),
        0xC211_FF58 => dst.rivals.clone_from(&src.rivals),
        0x7E5E_ED53 => dst.forced.clone_from(&src.forced),
        0x0B03_FC19 => dst.unk_0b03fc19 = src.unk_0b03fc19,
        0x98E9_EBCC => dst.unk_98e9ebcc.clone_from(&src.unk_98e9ebcc),
        0xB29D_587A => dst.custom_status = src.custom_status,
        0x6CA1_C684 => dst.unk_links[0] = src.unk_links[0],
        0xE8F3_D9AF => dst.unk_links[1] = src.unk_links[1],
        0xEBFB_2039 => dst.unk_links[2] = src.unk_links[2],
        0x8296_DA5A => dst.peak_ref = src.peak_ref,
        0x2101_12EA => dst.helicopter = src.helicopter,
        0x5A0B_DB1E => dst.map_point = src.map_point,
        0x45B5_F74A => dst.point = src.point,
        _ => {}
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiDropClass {
    pub capacity: u32,
    pub own: BTreeMap<u32, BTreeSet<u32>>,
}

impl UiDropClass {
    pub fn load(big_root: &Path, career: &CareerDb) -> Result<Self> {
        let dir = big_root.join("bootcache/data/xenon/attribdb");
        let read = |n: &str| std::fs::read(dir.join(n)).with_context(|| format!("reading {n}"));
        let (vlt, bin) = (read("attribdb_schema.vlt")?, read("attribdb_schema.bin")?);
        let schema = ssx_formats::attrib::Schema::from_vault(&ssx_formats::attrib::Vault::parse(&vlt, &bin)?)?;
        let capacity = schema.class(CLASS_UI_DROP).map_or(0, |c| c.unk_collection_capacity);
        let own = ssx_assets::vault_db::with_all_db(big_root, |db| {
            let holds = |key: u32, f: u32| {
                db.own_field(CLASS_UI_DROP, key, f).is_some_and(|field| field.source != FieldSource::Layout)
            };
            Ok(career
                .events
                .iter()
                .map(|e| (e.key, TABLE_FIELDS.into_iter().filter(|&f| holds(e.key, f)).collect()))
                .collect())
        })?;
        Ok(UiDropClass { capacity, own })
    }
}

pub struct FeDrops<'a> {
    pub career: &'a mut CareerDb,
    pub rules: &'a mut Rules,
    pub counter: &'a mut Counter,
    pub quick: &'a BTreeMap<u32, QuickSelectDrop>,
    pub class: &'a UiDropClass,
}

pub fn fe_lookup(career: &CareerDb, quick: &BTreeMap<u32, QuickSelectDrop>, key: u32) -> DropHandle {
    let Some(e) = career.event(key) else { return DropHandle::default() };
    let word = if e.drop != 0 { e.drop } else { quick.values().find(|q| q.key == key).map_or(0, |q| q.ge_drop) };
    DropHandle { collection: key, run_time: career.runtime_events.iter().any(|r| r.key == key), word }
}

pub fn fe_title<'c>(career: &'c CareerDb, handle: &DropHandle) -> Option<&'c str> {
    match career.event_titles.get(&handle.collection) {
        Some(t) => Some(t),
        None => career.drop(handle.word).map(|d| d.title.as_str()),
    }
}

impl<'a> FeDrops<'a> {
    pub fn of(fe: &'a mut crate::game::fe::FrontEnd) -> Self {
        let qt = &mut fe.quick_track;
        FeDrops {
            career: &mut fe.career,
            rules: &mut fe.rules,
            counter: &mut qt.counter,
            quick: &qt.made,
            class: &fe.ui_drops,
        }
    }
}

impl UiDrops for FeDrops<'_> {
    fn record(&self, key: u32) -> Option<&Event> {
        self.career.event(key)
    }

    fn order(&self) -> Vec<u32> {
        let keys: Vec<u32> = self.career.events.iter().chain(&self.career.runtime_events).map(|e| e.key).collect();
        ssx_assets::career::globe::focus::class_order(&keys, self.class.capacity)
    }

    fn map1(&self, key: u32) -> u32 {
        self.quick.values().find(|q| q.key == key).map_or(0, |q| q.ge_drop)
    }

    fn own(&self, key: u32) -> BTreeSet<u32> {
        let holder = if self.quick.values().any(|q| q.key == key) { quick_select::TEMPLATE } else { key };
        self.class.own.get(&holder).cloned().unwrap_or_default()
    }

    fn ride_record(&self, key: u32) -> Option<UiDropRecord> {
        if let Some(r) = self.career.record(key) {
            return Some(r.clone());
        }
        let qs = self.quick.values().find(|q| q.key == key)?;
        self.career.record(quick_select::TEMPLATE).map(|t| qs.record(t))
    }

    fn counter(&mut self) -> &mut Counter {
        self.counter
    }

    fn put(&mut self, event: Event) {
        let rule = self.career.event_rule(&event);
        self.rules.events.insert(event.key, rule);
        match self.career.runtime_events.iter_mut().find(|e| e.key == event.key) {
            Some(e) => *e = event,
            None => self.career.runtime_events.push(event),
        }
    }

    fn free(&mut self, key: u32) {
        self.career.runtime_events.retain(|e| e.key != key);
        self.rules.events.remove(&key);
    }

    fn is_run_time(&self, key: u32) -> bool {
        self.career.runtime_events.iter().any(|e| e.key == key)
    }

    fn title(&self, key: u32) -> Option<&str> {
        fe_title(self.career, &self.lookup(key))
    }

    fn peak(&self, key: u32) -> u32 {
        self.career.event(key).map_or(0, |e| self.career.peak_and_range(e).0)
    }
}

pub fn record(key: u32, ge_drop: u32, drop_type: DropType, event_type: i64, custom_status: i64) -> Event {
    Event { drop: ge_drop, drop_type, event_type, custom_status, ..blank(key) }
}

#[derive(Clone, Debug, Default)]
pub struct Records {
    pub events: Vec<Event>,
    pub runtime: Vec<Event>,
    pub rides: BTreeMap<u32, UiDropRecord>,
    pub own: BTreeMap<u32, BTreeSet<u32>>,
    pub counter: Counter,
    pub capacity: u32,
    pub titles: BTreeMap<u32, String>,
}

impl Records {
    pub fn explore(keys: impl IntoIterator<Item = u32>) -> Self {
        let events = keys.into_iter().map(|k| record(k, k, DropType::Explore, 2, 0)).collect();
        Records { events, ..Records::default() }
    }
}

impl UiDrops for Records {
    fn record(&self, key: u32) -> Option<&Event> {
        self.events.iter().chain(&self.runtime).find(|e| e.key == key)
    }

    fn order(&self) -> Vec<u32> {
        let keys: Vec<u32> = self.events.iter().chain(&self.runtime).map(|e| e.key).collect();
        ssx_assets::career::globe::focus::class_order(&keys, self.capacity)
    }

    fn map1(&self, _key: u32) -> u32 {
        0
    }

    fn own(&self, key: u32) -> BTreeSet<u32> {
        self.own.get(&key).cloned().unwrap_or_default()
    }

    fn ride_record(&self, key: u32) -> Option<UiDropRecord> {
        self.rides.get(&key).cloned()
    }

    fn counter(&mut self) -> &mut Counter {
        &mut self.counter
    }

    fn put(&mut self, event: Event) {
        match self.runtime.iter_mut().find(|e| e.key == event.key) {
            Some(e) => *e = event,
            None => self.runtime.push(event),
        }
    }

    fn free(&mut self, key: u32) {
        self.runtime.retain(|e| e.key != key);
    }

    fn is_run_time(&self, key: u32) -> bool {
        self.runtime.iter().any(|e| e.key == key)
    }

    fn title(&self, key: u32) -> Option<&str> {
        self.titles.get(&self.lookup(key).word).map(String::as_str)
    }

    fn peak(&self, key: u32) -> u32 {
        UiDrops::record(self, key).map_or(0, |e| e.peak_ref)
    }
}
