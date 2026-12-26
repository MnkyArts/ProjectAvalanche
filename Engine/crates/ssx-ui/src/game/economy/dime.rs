// PORT(choice): no marketplace on PC, no purchasable offers; the console had the Xbox LIVE marketplace behind DIME, whose
// offer enumeration (0x8290B590 → 0x82909438) set an entry's per-user byte +0xB8. Without it the ContentManager's gate
// (0x83130A60) lets only the installed packages' entries have records, never a consumable (type 3 has no installed
// state: 0x82901AF8 `li r3,0`); a purchase asked anyway of a record that is not offered is refused by the platform
// (code 1), and a consume of a missing record answers 2 as 0x83131350 does (`0x8313136C li r27,0x2`).

use std::collections::VecDeque;

use super::catalogue::{self, Catalogue, Document, Entry, Kind};
use super::content::{
    ADDED_TO_CART, CartCleared, ContentManager, FEATURED, PURCHASABLE_STATE, Record, TYPE_CONSUMABLE, Who,
};
use super::descriptions;
use super::installed;

pub const NEVER_SHOW: &str = "_never_show_";
pub const MAX_REFRESH_IDS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Purchase { code: i32, id: u32 },
    Refresh { code: i32, ids: Vec<u32> },
    Consume { result: i32 },
    CartCleared(CartCleared),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    pub id: u32,
    pub count: u32,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub info: Vec<u8>,
    pub config: Option<Result<Document, String>>,
}

impl Package {
    pub fn new(name: String, info: Vec<u8>, config: Option<&[u8]>) -> Self {
        Package { name, info, config: config.map(Document::parse) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub listed: bool,
    pub loads: usize,
    pub looping: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Dime {
    pub catalogue: Catalogue,
    pub file: bool,
    document: Document,
    pub answer: Option<u32>,
    descriptions: [Option<Vec<u8>>; 6],
    packages: Vec<Package>,
    first: Option<Scan>,
    pub content: ContentManager,
    last: (i32, String),
    offers: Vec<Offer>,
    counts: Vec<(u32, u32)>,
    slots: [u8; 4],
    pub answers: VecDeque<Answer>,
    pub notes: Vec<String>,
}

impl Dime {
    pub fn new(document: Document, packages: Vec<Package>) -> Self {
        Self::from_file(Some(Ok(document)), packages)
    }

    pub fn from_file(file: Option<Result<Document, String>>, packages: Vec<Package>) -> Self {
        let mut dime = Dime { file: file.is_some(), packages, ..Default::default() };
        match file {
            Some(Ok(document)) => dime.document = document,
            Some(Err(reason)) => {
                dime.notes.push(format!("DIME: the catalogue {} was refused: {reason}", catalogue::PATH))
            }
            None => return dime,
        }
        if let Some(v) = dime.document.gate.filter(|v| v.config_format != 1) {
            dime.notes.push(format!(
                "DIME slot +4 (0x82901450): {} has configFormatVersion {}, not 1: every load answers 1",
                catalogue::PATH,
                v.config_format
            ));
            return dime;
        }
        match dime.document.apply(&Catalogue::default()) {
            Ok(c) => dime.catalogue = c,
            Err(reason) => {
                dime.notes.push(format!("DIME: the catalogue {} was refused: {reason}", catalogue::PATH));
                let gate = dime.document.gate;
                dime.document = Document::default();
                dime.document.gate = gate;
            }
        }
        dime.first = Some(dime.scan());
        dime
    }

    // PORT(choice): a file the catalogue reader refused has no walk ([`Document::gate`] none): it loads as the empty
    // catalogue its refusal makes, as before the gate. The console's walk read any bytes, with no bounds.
    pub fn load(&mut self, ready: bool) -> Option<Scan> {
        if !self.file {
            return None;
        }
        if let Some(v) = self.document.gate {
            let answer = if v.config_format != 1 {
                1
            } else if ready && v.file_version == self.catalogue.file_version {
                2
            } else if ready && v.file_version < self.catalogue.file_version {
                3
            } else {
                0
            };
            self.answer = Some(answer);
            if answer != 0 {
                self.notes.push(format!("DIME slot +4 (0x82901450): 0xD14DE001 {{{answer}}}, no catalogue load"));
                return None;
            }
        } else {
            self.answer = Some(0);
        }
        if let Some(scan) = self.first.take() {
            return Some(scan);
        }
        match self.document.apply(&self.catalogue) {
            Ok(c) => self.replace(c),
            // PORT(choice): a load of the loader's file whose lookups are refused (`fifastore::lookup`: a root
            // `fifaStore` before its `<content>` ends, over the previous catalogue's lists) keeps the catalogue as it
            // was, and the pass runs over it. The console's parse has no failure path (0x82913870 reads to the reader's
            // end, resets the container, posts CONFIGURATION_FILE_LOADED_EVENT and 0xD14DE001: 0x82913930…0x829139DC),
            // and those lookups read ids through pointers into the container it reset.
            Err(reason) => {
                self.notes.push(format!("DIME: the catalogue {} was refused on its load: {reason}", catalogue::PATH))
            }
        }
        Some(self.scan())
    }

    pub fn with_descriptions(mut self, files: [Option<Vec<u8>>; 6]) -> Self {
        self.descriptions = files;
        self
    }

    pub fn describe(&mut self, b: usize) -> bool {
        let Some(locale) = descriptions::LOCALES.get(b) else { return false };
        let path = descriptions::path(locale);
        let Some(doc) = self.descriptions.get(b).and_then(Option::as_deref) else {
            self.notes.push(format!("0x82528368 state 7: no {path}: the loader ends in its state 10 with +0x60 1"));
            return false;
        };
        match descriptions::apply(&mut self.catalogue, doc) {
            Ok(n) => self.notes.push(format!("DIME slot +0xC0 (0x829102A0): {path} wrote {n} entries")),
            Err(reason) => self.notes.push(format!("DIME: the descriptions {path} were refused: {reason}")),
        }
        let refreshed = self.content.refresh_texts(&self.catalogue);
        self.notes.push(format!("0xDEA10001 → 0x83130780: {refreshed} records' name and description again"));
        true
    }

    pub fn scan(&mut self) -> Scan {
        let mut loaded: Vec<usize> = Vec::new();
        loop {
            let mut queued: Option<(usize, Catalogue)> = None;
            for (i, p) in self.packages.iter().enumerate() {
                let outcome = installed::mark(&mut self.catalogue, &p.info);
                self.notes.push(format!("DIME: {}'s {}: {outcome:?} (FUN_8290AA68)", p.name, installed::FILE));
                let installed::Outcome::NewerCatalogue { version, .. } = outcome else { continue };
                let shown = format!("{} names dimeConfigFileVersion {version}", p.name);
                if queued.is_some() {
                    self.notes.push(format!("DIME: {shown}: its catalogue load is dropped in state 1"));
                    continue;
                }
                // PORT(choice): a package's `dimecfg.xml` the reader refuses (over its bounds, not well-formed, a
                // missing attribute, a lookup over the previous catalogue's lists) queues nothing, as when the package
                // has none, and the scan goes on to the next package. The console's 0x82909A08 read any file it could
                // open (no size bound, 0x82909B48), its parse 0x82913870 loaded what its reader read before a fault,
                // and a missing attribute or such a lookup read address 0 or freed memory.
                let refused = match &p.config {
                    None => Some("it has no dimecfg.xml: 0x82909A08 answered -1".to_string()),
                    Some(Err(reason)) => Some(format!("its {} was refused: {reason}", catalogue::PACKAGE_FILE)),
                    Some(Ok(doc)) => match doc.apply(&self.catalogue) {
                        Ok(c) => {
                            queued = Some((i, c));
                            None
                        }
                        Err(reason) => Some(format!("its {} was refused: {reason}", catalogue::PACKAGE_FILE)),
                    },
                };
                match refused {
                    Some(why) => self.notes.push(format!("DIME: {shown}: {why}; nothing queued")),
                    None => self.notes.push(format!("DIME: {shown}: its {} queued", catalogue::PACKAGE_FILE)),
                }
            }
            let Some((i, c)) = queued else {
                return Scan { listed: self.listed(), loads: loaded.len(), looping: false };
            };
            // PORT(choice): the second load of one package's catalogue in a pass ends the pass there, the catalogue as
            // the loads before left it and no event posted: from there the scans would queue the same packages in the
            // same order without end (whether a package queues depends only on the last loaded file: its
            // `<fileVersion>` and whether it lists an item). The console's DIME went round states 1 and 2 for ever,
            // each state 2 enter posting status 2 (0xD14DE002, → ClearCart at 0x83136534), and never reached state 4, 5
            // or 6.
            if loaded.contains(&i) {
                self.notes.push(format!(
                    "DIME: {}'s catalogue would load a second time in one pass: the scans would never end; DIME stops \
                     there",
                    self.packages[i].name
                ));
                return Scan { listed: self.listed(), loads: loaded.len(), looping: true };
            }
            loaded.push(i);
            self.replace(c);
        }
    }

    fn replace(&mut self, c: Catalogue) {
        self.catalogue = c;
        self.slots = [0; 4];
        for r in &mut self.content.records {
            r.entry = None;
        }
    }

    pub fn listed(&self) -> bool {
        self.catalogue.entries.iter().any(|e| matches!(e.kind, Kind::Dlc | Kind::Pulc))
    }

    pub fn update_content(&mut self, user: i32, persona: &str) {
        let offered = |e: &Entry| e.kind == Kind::Consumable && self.offers.iter().any(|o| o.id == e.id);
        let count = |e: &Entry| self.counts.iter().find(|c| c.0 == e.id).map_or(0, |c| c.1);
        let who = Who { persona, offered: &offered };
        let mut content = std::mem::take(&mut self.content);
        content.update(&self.catalogue, user, &who, &count);
        self.content = content;
        self.last = (user, persona.to_string());
    }

    pub fn record(&self, id: u32) -> Option<&Record> {
        self.content.record(id)
    }

    pub fn offer(&mut self, offer: Offer) -> bool {
        if !self.catalogue.entries.iter().any(|e| e.kind == Kind::Consumable && e.id == offer.id) {
            return false;
        }
        self.offers.retain(|o| o.id != offer.id);
        self.offers.push(offer);
        self.counts.retain(|c| c.0 != offer.id);
        self.counts.push((offer.id, 0));
        let (user, persona) = self.last.clone();
        self.update_content(user, &persona);
        true
    }

    pub fn category_records(&self, name: &str) -> Vec<&Record> {
        let Some(k) = self.content.category(name) else { return Vec::new() };
        k.records.iter().filter_map(|&id| self.content.record(id)).collect()
    }

    pub fn clear_cart(&mut self, user: i32) -> CartCleared {
        let cleared = self.content.clear_cart(user);
        if let Some(slots) = usize::try_from(user).ok().and_then(|u| self.slots.get_mut(u)) {
            *slots = 0;
        }
        self.answers.push_back(Answer::CartCleared(cleared));
        cleared
    }

    pub fn purchase(&mut self, id: u32, user: i32) {
        let code = match self.content.record(id).map(|r| (r.kind, r.state, r.flags)) {
            None => 2,
            Some(_) if self.content.in_cart(id) => 4,
            Some((kind, state, flags)) => {
                let answer = if kind == TYPE_CONSUMABLE && state & PURCHASABLE_STATE != 0 {
                    self.consumable(id, flags, user)
                } else {
                    -1
                };
                match answer {
                    0.. => 0,
                    -2 => 2,
                    -5 => 3,
                    _ => 1,
                }
            }
        };
        if code == 0 {
            if let Some(count) = self.offers.iter().find(|o| o.id == id).map(|o| o.count) {
                self.set_count(id, count);
            }
            if let Some(r) = self.content.records.iter_mut().find(|r| r.id == id) {
                r.flags |= ADDED_TO_CART;
            }
            self.content.cart_insert(id);
        }
        self.answers.push_back(Answer::Purchase { code, id });
    }

    fn consumable(&mut self, id: u32, flags: u32, user: i32) -> i32 {
        let alternate = flags & FEATURED != 0;
        let Some(entry) = self.catalogue.entries.iter().find(|e| e.kind == Kind::Consumable && e.id == id) else {
            return -1;
        };
        let offered = !alternate && self.offers.iter().any(|o| o.id == id);
        if !entry.purchaseable || !offered {
            return -1;
        }
        let Some(slots) = usize::try_from(user).ok().and_then(|u| self.slots.get_mut(u)) else { return -1 };
        if *slots >= 6 {
            return -5;
        }
        *slots += 1;
        i32::from(*slots)
    }

    pub fn refresh(&mut self) {
        if self.content.cart.is_empty() {
            self.content.added();
            self.answers.push_back(Answer::Refresh { code: 3, ids: Vec::new() });
            return;
        }
        let listed = self.content.cart.clone();
        self.content.cart_remove(&listed);
        let ids = listed.into_iter().take(MAX_REFRESH_IDS).collect();
        self.answers.push_back(Answer::Refresh { code: 0, ids });
    }

    pub fn consume(&mut self, id: u32, count: u32) {
        let result = match self.content.record(id).map(|r| r.count) {
            None => 2,
            Some(left) if self.offers.iter().any(|o| o.id == id) => {
                self.set_count(id, left.saturating_sub(count));
                1
            }
            Some(_) => 3,
        };
        self.answers.push_back(Answer::Consume { result });
    }

    fn set_count(&mut self, id: u32, count: u32) {
        if let Some(c) = self.counts.iter_mut().find(|c| c.0 == id) {
            c.1 = count;
        }
        if let Some(r) = self.content.records.iter_mut().find(|r| r.id == id) {
            r.count = count;
        }
    }
}
