use super::catalogue::{Catalogue, Dependency, Entry, Kind};

pub const TYPE_PULC: u32 = 0;
pub const TYPE_LINKED: u32 = 1;
pub const TYPE_DLC: u32 = 2;
pub const TYPE_CONSUMABLE: u32 = 3;

pub const OFFERED: u32 = 1 << 1;
pub const OWNED: u32 = 1 << 2;
pub const AUTHORIZED: u32 = 1 << 3;
pub const INSTALLED: u32 = 1 << 4;
pub const UPDATE: u32 = 1 << 5;
pub const ADDED_TO_CART: u32 = 1 << 6;
pub const REPLENISHABLE: u32 = 1 << 7;
pub const DISABLED: u32 = 1 << 9;
pub const FEATURED: u32 = 1 << 10;
pub const PURCHASABLE_STATE: u32 = 0x60;
pub const REQUIRE_DISCLAIMER: u32 = 1 << 11;

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub kind: u32,
    pub id: u32,
    pub entry: Option<usize>,
    pub name: String,
    pub meta: String,
    pub group: Vec<u8>,
    pub description: String,
    pub image: Vec<u8>,
    pub game_area: Vec<u8>,
    pub flags: u32,
    pub state: u32,
    pub count: u32,
    pub content_version: u32,
    pub installed_version: u32,
    pub price: f32,
    pub multiplier: f32,
}

impl Record {
    pub fn current(&self) -> bool {
        match self.kind {
            TYPE_LINKED | TYPE_DLC => self.flags & INSTALLED != 0 && self.installed_version >= self.content_version,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    pub kind: u32,
    pub entry: &'a Entry,
    pub pulc: Option<&'a Entry>,
}

pub fn items(c: &Catalogue) -> Vec<Item<'_>> {
    let of = |kind: Kind| c.entries.iter().filter(move |e| e.kind == kind);
    let pulc = |id: u32| c.entries.iter().rev().find(|e| e.kind == Kind::Pulc && e.id == id);
    let mut out: Vec<Item<'_>> = of(Kind::Pulc).filter(|e| e.link == 0).map(|e| item(TYPE_PULC, e, None)).collect();
    out.extend(of(Kind::Dlc).filter(|e| e.link != 0).filter_map(|e| Some(item(TYPE_LINKED, e, Some(pulc(e.link)?)))));
    out.extend(of(Kind::Dlc).filter(|e| e.link == 0).map(|e| item(TYPE_DLC, e, None)));
    out.extend(of(Kind::Consumable).map(|e| item(TYPE_CONSUMABLE, e, None)));
    out
}

fn item<'a>(kind: u32, entry: &'a Entry, pulc: Option<&'a Entry>) -> Item<'a> {
    Item { kind, entry, pulc }
}

pub struct Who<'a> {
    pub persona: &'a str,
    pub offered: &'a dyn Fn(&Entry) -> bool,
}

pub fn gate(c: &Catalogue, it: &Item<'_>, who: &Who<'_>) -> bool {
    let installed = it.kind != TYPE_CONSUMABLE && it.entry.installed;
    if !((who.offered)(it.entry) || installed) {
        return false;
    }
    let Some(a) = c.availability.get(&it.entry.id) else { return true };
    (a.gamertags.is_empty() || a.gamertags.contains(who.persona)) && a.promocodes.is_empty()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContentManager {
    pub records: Vec<Record>,
    pub categories: Vec<Category>,
    pub cart: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CartCleared {
    pub result: i32,
    pub user: i32,
}

pub const CART_CLEARED: u32 = 0xDEA1_4003;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: u32,
    pub name: Vec<u8>,
    pub records: Vec<u32>,
}

impl ContentManager {
    pub fn update(&mut self, c: &Catalogue, user: i32, who: &Who<'_>, count: &dyn Fn(&Entry) -> u32) {
        self.records.clear();
        if user == -1 {
            // PORT(choice): the kept categories' rows find no record (each holds a record id, looked up in the empty
            // map); the console's rows hold pointers to the records 0x83130C88 just destroyed (use after free).
            return;
        }
        for it in items(c) {
            if !gate(c, &it, who) {
                continue;
            }
            let at = self.records.partition_point(|r| (r.id as i32) < (it.entry.id as i32));
            if self.records.get(at).is_some_and(|r| r.id == it.entry.id) {
                continue;
            }
            let entry = c.entries.iter().position(|e| std::ptr::eq(e, it.entry));
            let mut r = record(&it, (who.offered)(it.entry), entry);
            steps(&mut r, &it, count(it.entry));
            r.flags = with(r.flags, ADDED_TO_CART, self.in_cart(r.id));
            self.records.insert(at, r);
        }
        update_dependencies(&mut self.records, &c.dependencies);
        for r in &mut self.records {
            settle(r);
        }
        self.categorize(c);
    }

    // PORT(choice): a record made before a later catalogue load keeps its texts. The console's slot +0x14 read through
    // the record's item pointer +0x68, which that load left pointing into the item lists its `</content>` emptied
    // (0x8290F290: 0x82915F68 over DIME+0x124's elements, then its end = its begin, 0x8290F31C…0x8290F334, and so for
    // the other lists).
    pub fn refresh_texts(&mut self, c: &Catalogue) -> usize {
        for r in &mut self.records {
            let Some(e) = r.entry.and_then(|at| c.entries.get(at)) else { continue };
            r.name = e.name.clone();
            r.description = e.description.clone();
        }
        self.records.len()
    }

    pub fn in_cart(&self, id: u32) -> bool {
        self.cart.binary_search_by_key(&(id as i32), |&k| k as i32).is_ok()
    }

    pub fn added(&mut self) {
        for i in 0..self.records.len() {
            let on = self.in_cart(self.records[i].id);
            self.records[i].flags = with(self.records[i].flags, ADDED_TO_CART, on);
        }
    }

    pub fn cart_insert(&mut self, id: u32) {
        if let Err(at) = self.cart.binary_search_by_key(&(id as i32), |&k| k as i32) {
            self.cart.insert(at, id);
        }
    }

    pub fn cart_remove(&mut self, ids: &[u32]) {
        for &id in ids {
            if let Ok(at) = self.cart.binary_search_by_key(&(id as i32), |&k| k as i32) {
                self.cart.remove(at);
            }
        }
        self.added();
    }

    pub fn clear_cart(&mut self, user: i32) -> CartCleared {
        let result = if (user as u32) < 4 { 0 } else { -1 };
        if result >= 0 {
            self.cart.clear();
            self.added();
        }
        CartCleared { result, user }
    }

    pub fn record(&self, id: u32) -> Option<&Record> {
        let at = self.records.partition_point(|r| (r.id as i32) < (id as i32));
        self.records.get(at).filter(|r| r.id == id)
    }

    pub fn category(&self, name: &str) -> Option<&Category> {
        self.categories.iter().find(|k| k.name == name.as_bytes())
    }

    fn categorize(&mut self, c: &Catalogue) {
        let every: Vec<usize> = (0..self.records.len()).collect();
        let rows: Vec<(u32, Vec<u8>, Vec<usize>)> = if c.categories.is_empty() {
            vec![(0, b"all".to_vec(), every)]
        } else {
            let index = |id: u32| {
                let at = self.records.partition_point(|r| (r.id as i32) < (id as i32));
                self.records.get(at).filter(|r| r.id == id).map(|_| at)
            };
            let records = &self.records;
            let flagged =
                |bit: u32| -> Vec<usize> { (0..records.len()).filter(|&i| records[i].flags & bit != 0).collect() };
            c.categories
                .iter()
                .enumerate()
                .map(|(i, k)| {
                    let name = k.name.as_bytes()[..k.name.len().min(0x1F)].to_vec();
                    let list: Vec<usize> = match name.as_slice() {
                        b"all" => every.clone(),
                        b"updates" => flagged(UPDATE),
                        named => {
                            let featured = (named == b"featureditems").then(|| flagged(FEATURED)).into_iter().flatten();
                            featured.chain(k.items.iter().filter_map(|&id| index(id))).collect()
                        }
                    };
                    (i as u32, name, list)
                })
                .collect()
        };
        self.categories.clear();
        for (id, name, mut list) in rows {
            super::sort::sort(&mut list, &|&a, &b| less(&self.records[a], &self.records[b]));
            let records = list.into_iter().map(|i| self.records[i].id).collect();
            self.categories.push(Category { id, name, records });
        }
    }
}

pub fn less(a: &Record, b: &Record) -> bool {
    match (a.kind == TYPE_CONSUMABLE, b.kind == TYPE_CONSUMABLE) {
        (true, true) => b.count < a.count,
        (true, false) => false,
        (false, true) => true,
        (false, false) if a.flags & INSTALLED != 0 => b.flags & INSTALLED == 0,
        (false, false) if b.flags & INSTALLED != 0 => false,
        (false, false) => a.flags & OWNED != 0 && b.flags & OWNED == 0,
    }
}

pub fn resolve(items: &[Item<'_>], item: &str) -> Option<u32> {
    [TYPE_DLC, TYPE_PULC, TYPE_CONSUMABLE, TYPE_LINKED].into_iter().find_map(|kind| {
        items.iter().rev().find(|it| it.kind == kind && it.entry.content_id == item.as_bytes()).map(|it| it.entry.id)
    })
}

pub fn authorized(pulc: &Entry) -> bool {
    pulc.licenses.iter().any(|&w| w & pulc.license_bits == pulc.license_bits)
}

pub fn price(kind: u32) -> f32 {
    match kind {
        TYPE_DLC => -1.0,
        _ => 0.0,
    }
}

fn with(flags: u32, bit: u32, on: bool) -> u32 {
    if on { flags | bit } else { flags & !bit }
}

fn record(it: &Item<'_>, offered: bool, entry: Option<usize>) -> Record {
    let e = it.entry;
    Record {
        kind: it.kind,
        id: e.id,
        entry,
        name: e.name.clone(),
        meta: e.meta.clone(),
        group: e.group.clone(),
        description: e.description.clone(),
        image: e.image_url.clone(),
        game_area: e.game_area.clone(),
        flags: if offered { OFFERED } else { 0 },
        state: 0,
        count: 0,
        content_version: 0,
        installed_version: 0,
        price: -1.0,
        multiplier: 0.0,
    }
}

fn steps(r: &mut Record, it: &Item<'_>, count: u32) {
    let set = |flags: &mut u32, bit: u32, on: bool| *flags = with(*flags, bit, on);
    let e = it.entry;
    r.price = price(it.kind);
    r.multiplier = if it.kind == TYPE_CONSUMABLE { e.multiplier } else { 0.0 };
    match it.kind {
        TYPE_LINKED | TYPE_DLC => {
            r.content_version = e.content_version;
            r.installed_version = e.installed_version;
            set(&mut r.flags, OWNED, false);
            set(&mut r.flags, AUTHORIZED, it.kind == TYPE_LINKED && it.pulc.is_some_and(authorized));
            set(&mut r.flags, INSTALLED, e.installed);
            set(&mut r.flags, UPDATE, r.content_version > r.installed_version);
        }
        TYPE_PULC => {
            set(&mut r.flags, OWNED, false);
            set(&mut r.flags, AUTHORIZED, authorized(e));
            set(&mut r.flags, INSTALLED, e.installed);
            set(&mut r.flags, UPDATE, false);
        }
        _ => {
            r.count = count;
            set(&mut r.flags, REPLENISHABLE, e.replenishable);
            set(&mut r.flags, OWNED, e.replenishable && r.count > 0);
            set(&mut r.flags, AUTHORIZED | INSTALLED | UPDATE, false);
        }
    }
}

fn settle(r: &mut Record) {
    let (owned, installed) = (r.flags & OWNED != 0, r.flags & INSTALLED != 0);
    r.state = match r.kind {
        TYPE_LINKED | TYPE_DLC => match (installed, r.kind) {
            (true, _) => 2 | if r.flags & UPDATE != 0 { 4 } else { 0 },
            (false, TYPE_DLC) => 8,
            (false, _) => {
                if owned {
                    0x10
                } else {
                    0x20
                }
            }
        },
        TYPE_PULC => match (owned, installed) {
            (true, true) => 1,
            (true, false) => 0x10,
            (false, _) => 0x20,
        },
        _ => match (r.flags & REPLENISHABLE != 0, owned) {
            (true, _) => {
                if r.count != 0 {
                    0x40
                } else {
                    0x20
                }
            }
            (false, true) => 1,
            (false, false) => 0x20,
        },
    };
    if r.flags & DISABLED != 0 {
        r.state = (r.state & !0x78) | 1;
    }
    if r.flags & OFFERED == 0 {
        r.state = (r.state & !0x7C) | 1;
    }
}

pub fn update_dependencies(records: &mut [Record], deps: &[Dependency]) {
    let find = |records: &[Record], id: u32| {
        let at = records.partition_point(|r| (r.id as i32) < (id as i32));
        records.get(at).filter(|r| r.id == id).map(|_| at)
    };
    let owned = |records: &[Record], id: u32| find(records, id).map(|i| records[i].flags & OWNED != 0);
    for d in deps {
        let Some(at) = find(records, d.id) else { continue };
        records[at].flags &= !DISABLED;
        if !d.or.is_empty() && !d.or.iter().any(|&id| owned(records, id) == Some(true)) {
            records[at].flags |= DISABLED;
        }
        if d.and.iter().any(|&id| owned(records, id) == Some(false)) {
            records[at].flags |= DISABLED;
        }
        if d.discounts.iter().any(|&id| owned(records, id) == Some(true)) {
            records[at].flags |= FEATURED;
        }
        if records[at].flags & OWNED != 0 {
            for &id in &d.preclusions {
                if let Some(p) = find(records, id).filter(|&p| records[p].flags & OWNED == 0) {
                    records[p].flags |= DISABLED;
                }
            }
        }
    }
}
