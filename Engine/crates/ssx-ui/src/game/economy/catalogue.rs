use std::collections::{BTreeMap, BTreeSet};

use super::fifastore::{self, Base, Store};
use super::reader::{self, Node, Tok};
use crate::fonts::text::c_strtod;

pub const PATH: &str = "data/common/config/dimecfg.xml";
pub const PACKAGE_FILE: &str = "dimecfg.xml";

// PORT(choice): the reader's bounds: 256 KiB, 16 levels, 8 192 elements, 4 KiB in one text node or attribute, 256
// entries, 64 categories of 64 items, 256 dependency records of 64 ids per list (the disc's file: 35 750 bytes, 24
// entries, 7 categories of at most 4 items, no dependency); a package's catalogue replaces it, so it is read as
// hostile. The console's DIME parser had no such bounds.
pub const MAX_BYTES: usize = 256 * 1024;
pub(super) const MAX_DEPTH: usize = 16;
pub(super) const MAX_ELEMENTS: usize = 8192;
pub(super) const MAX_TEXT: usize = 4096;
const MAX_ENTRIES: usize = 256;
pub(super) const MAX_CATEGORIES: usize = 64;
pub(super) const MAX_ITEMS: usize = 64;
pub(super) const MAX_DEPENDENCIES: usize = 256;
pub(super) const MAX_LIST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Dlc,
    Pulc,
    Consumable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub id: u32,
    pub name: String,
    pub meta: String,
    pub description: String,
    pub content_id: Vec<u8>,
    pub image_url: Vec<u8>,
    pub game_area: Vec<u8>,
    pub group: Vec<u8>,
    pub link: u32,
    pub content_version: u32,
    pub replenishable: bool,
    pub multiplier: f32,
    pub license_bits: u32,
    pub purchaseable: bool,
    pub licenses: [u32; 4],
    pub installed: bool,
    pub installed_version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub name: String,
    pub items: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dependency {
    pub id: u32,
    pub and: Vec<u32>,
    pub or: Vec<u32>,
    pub preclusions: Vec<u32>,
    pub discounts: Vec<u32>,
    pub show: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Availability {
    pub gamertags: BTreeSet<String>,
    pub promocodes: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalogue {
    pub entries: Vec<Entry>,
    pub categories: Vec<Category>,
    pub file_version: u32,
    pub availability: BTreeMap<u32, Availability>,
    pub dependencies: Vec<Dependency>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub entries: Vec<Entry>,
    pub file_version: u32,
    pub availability: BTreeMap<u32, Availability>,
    stores: Vec<(Store, bool)>,
    pub gate: Option<Versions>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Versions {
    pub config_format: u32,
    pub file_version: u32,
}

impl Catalogue {
    pub fn parse(doc: &[u8]) -> Result<Self, String> {
        Document::parse(doc)?.apply(&Catalogue::default())
    }
    pub fn category(&self, name: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.name == name)
    }

    pub fn entry(&self, id: u32) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }
}

impl Document {
    pub fn parse(doc: &[u8]) -> Result<Self, String> {
        let toks = reader::read(doc)?;
        let nodes: Vec<Node<'_>> = toks.iter().map(Tok::node).collect();
        let mut first = Walk::new(&nodes, None);
        first.document()?;
        if first.counts.iter().sum::<usize>() > MAX_ENTRIES {
            return Err(format!("more than {MAX_ENTRIES} entries"));
        }
        let lists =
            [Kind::Dlc, Kind::Pulc, Kind::Consumable].map(|kind| vec![Entry::fresh(kind); first.counts[k(kind)]]);
        let mut second = Walk::new(&nodes, Some(lists));
        second.document()?;
        let Walk { lists, file_version, availability, stores, .. } = second;
        Ok(Document {
            entries: lists.into_iter().flatten().flatten().collect(),
            file_version,
            availability,
            stores,
            gate: Some(versions(&nodes)),
        })
    }

    pub fn apply(&self, prev: &Catalogue) -> Result<Catalogue, String> {
        let mut out = Catalogue {
            entries: self.entries.clone(),
            categories: prev.categories.clone(),
            file_version: self.file_version,
            availability: prev.availability.clone(),
            dependencies: prev.dependencies.clone(),
        };
        for (id, a) in &self.availability {
            let kept = out.availability.entry(*id).or_default();
            kept.gamertags.extend(a.gamertags.iter().cloned());
            kept.promocodes.extend(a.promocodes.iter().cloned());
        }
        let stale = !super::content::items(prev).is_empty();
        let mut last = None;
        {
            let lists = super::content::items(&out);
            for (store, content_ended) in &self.stores {
                let base = match (*content_ended, stale) {
                    (true, _) => Base::Items(&lists),
                    (false, false) => Base::Empty,
                    (false, true) => Base::Stale,
                };
                last = Some(store.resolve(base)?);
            }
        }
        if let Some((categories, dependencies)) = last {
            out.categories = categories;
            out.dependencies = dependencies;
        }
        Ok(out)
    }
}

pub fn strtoul(text: &str, base: u32) -> u32 {
    let b = text.as_bytes();
    let mut i = b.iter().take_while(|&&c| matches!(c, 0x09..=0x0D | 0x20 | 0xA0)).count();
    let negative = b.get(i) == Some(&b'-');
    if matches!(b.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    if base == 16 && b.get(i) == Some(&b'0') && matches!(b.get(i + 1), Some(b'x' | b'X')) {
        i += 2;
    }
    let (mut value, mut over) = (0u64, false);
    for &c in &b[i.min(b.len())..] {
        let digit = match c {
            b'0'..=b'9' => u32::from(c - b'0'),
            b'A'..=b'Z' => u32::from(c - b'A') + 10,
            b'a'..=b'z' => u32::from(c - b'a') + 10,
            _ => break,
        };
        if digit >= base {
            break;
        }
        match value.checked_mul(u64::from(base)).and_then(|v| v.checked_add(u64::from(digit))) {
            Some(v) if !over => value = v,
            _ => over = true,
        }
    }
    if over {
        value = u64::MAX;
    }
    if negative {
        value = value.wrapping_neg();
    }
    value as u32
}

fn lcpy(text: &str, field: usize) -> Vec<u8> {
    text.as_bytes()[..text.len().min(field - 1)].to_vec()
}

fn k(kind: Kind) -> usize {
    match kind {
        Kind::Dlc => 0,
        Kind::Pulc => 1,
        Kind::Consumable => 2,
    }
}

fn take(marks: &mut [bool]) -> Option<usize> {
    let at = marks.iter().position(|&m| m)?;
    marks[at] = false;
    Some(at)
}

impl Entry {
    fn fresh(kind: Kind) -> Self {
        Entry {
            kind,
            id: 0,
            name: String::new(),
            meta: String::new(),
            description: String::new(),
            content_id: Vec::new(),
            image_url: Vec::new(),
            game_area: Vec::new(),
            group: Vec::new(),
            link: 0,
            content_version: 0,
            replenishable: false,
            multiplier: 0.0,
            license_bits: 0,
            purchaseable: false,
            // PORT(choice): all four per-user licence words are set for every entry, so every pulc's `licenseBits` is
            // held and bit 3 (Authorized) is set for every pulc and every type 0 / 1 record over one: the PC has no
            // platform licence, and the port grants every entitlement (the user's decision of 2026-12-25, as the
            // service's `onlinepass_enabled` clear does for 0x824B3428). The console's entry constructor zeroed them
            // (memset at 0x8290031C), the content scan cleared them (0x82908710 / 0x82908774 / 0x829087D8), and
            // FUN_8290AA68 wrote the scan user's word (0x8290AE10 / 0x8290AEAC: entry + (user + 0x53) * 4) only for an
            // entry a package's dimeContentInfo.xml marks, from the licence mask XamContentCreateEx returned for that
            // package (0x82904D94 `addi r8,r31,0x4` → 0x833C6958 → 0x833C6818); the retail packages mark dlc ids only,
            // so no pulc's word.
            licenses: [u32::MAX; 4],
            installed: false,
            installed_version: 0,
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    Id,
    Name,
    Meta,
    Link,
    ContentVersion,
    Purchaseable,
    LicenseBits,
    ContentId,
    ImageUrl,
    GameArea,
    Group,
    Replenishable,
    Multiplier,
    Unread,
}

struct Walk<'n, 'a> {
    nodes: &'n [Node<'a>],
    at: usize,
    lists: Option<[Vec<Entry>; 3]>,
    counts: [usize; 3],
    file_version: u32,
    availability: BTreeMap<u32, Availability>,
    stores: Vec<(Store, bool)>,
    content_ended: bool,
}

impl<'n, 'a> Walk<'n, 'a> {
    fn new(nodes: &'n [Node<'a>], lists: Option<[Vec<Entry>; 3]>) -> Self {
        Walk {
            nodes,
            at: 0,
            lists,
            counts: [0; 3],
            file_version: 0,
            availability: BTreeMap::new(),
            stores: Vec::new(),
            content_ended: false,
        }
    }

    fn next(&mut self) -> Option<Node<'a>> {
        let node = self.nodes.get(self.at).copied()?;
        self.at += 1;
        Some(node)
    }

    fn entry(&mut self, kind: Kind) -> Option<&mut Entry> {
        let at = self.counts[k(kind)].checked_sub(1)?;
        self.lists.as_mut()?[k(kind)].get_mut(at)
    }

    fn skip(&mut self, close: &str) {
        while let Some(node) = self.next() {
            if node == Node::End(close) {
                return;
            }
        }
    }

    fn document(&mut self) -> Result<(), String> {
        while let Some(node) = self.next() {
            if let Node::Start { empty: false, .. } = node {
                self.main()?;
            }
        }
        Ok(())
    }

    fn main(&mut self) -> Result<(), String> {
        let mut marks = [false; 2];
        while let Some(node) = self.next() {
            match node {
                Node::Text(t) => {
                    if take(&mut marks) == Some(1) {
                        self.file_version = strtoul(t, 10);
                    }
                }
                Node::End("dime") => return Ok(()),
                Node::End(_) => marks = [false; 2],
                Node::Start { empty: true, .. } => {}
                Node::Start { name: "configFormatVersion", .. } => marks[0] = true,
                Node::Start { name: "fileVersion", .. } => marks[1] = true,
                Node::Start { name: "games", .. } => self.games(),
                Node::Start { name: "content", .. } => self.content(),
                Node::Start { name: "extensions", .. } => self.root_extensions()?,
                Node::Start { .. } => {}
            }
        }
        Ok(())
    }

    fn games(&mut self) {
        while let Some(node) = self.next() {
            match node {
                Node::End("games") => return,
                Node::Start { name: "game", empty: false, .. } => {
                    while let Some(node) = self.next() {
                        match node {
                            Node::End("game") => break,
                            Node::Start { name: "xenon", empty: false, .. } => {
                                while let Some(node) = self.next() {
                                    match node {
                                        Node::End("xenon") => break,
                                        Node::Start { name: "titleid", empty: false, .. } => self.skip("titleid"),
                                        _ => {}
                                    }
                                }
                            }
                            Node::Start { name: name @ ("ps3" | "pc"), empty: false, .. } => self.skip(name),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn content(&mut self) {
        while let Some(node) = self.next() {
            match node {
                Node::End("content") => {
                    self.content_ended = true;
                    return;
                }
                Node::Start { empty: true, .. } => {}
                Node::Start { name: "dlcs", .. } => self.list(Kind::Dlc),
                Node::Start { name: "pulcs", .. } => self.list(Kind::Pulc),
                Node::Start { name: "consumables", .. } => self.list(Kind::Consumable),
                _ => {}
            }
        }
    }

    fn list(&mut self, kind: Kind) {
        let (close, item) = match kind {
            Kind::Dlc => ("dlcs", "dlc"),
            Kind::Pulc => ("pulcs", "pulc"),
            Kind::Consumable => ("consumables", "consumable"),
        };
        while let Some(node) = self.next() {
            match node {
                Node::End(n) if n == close => return,
                Node::Start { name, empty: false, .. } if name == item => {
                    self.counts[k(kind)] += 1;
                    self.parse_entry(kind);
                }
                _ => {}
            }
        }
    }

    fn write(&mut self, kind: Kind, field: Field, t: &str) {
        let Some(e) = self.entry(kind) else { return };
        match field {
            Field::Id => e.id = strtoul(t, 16),
            Field::Name => e.name = t.to_string(),
            Field::Meta => e.meta = t.to_string(),
            Field::Link => e.link = strtoul(t, 16),
            Field::ContentVersion => e.content_version = strtoul(t, 16),
            Field::Purchaseable => e.purchaseable = t.starts_with("true"),
            Field::LicenseBits => e.license_bits = strtoul(t, 16),
            Field::ContentId => e.content_id = lcpy(t, 0x20),
            Field::ImageUrl => e.image_url = lcpy(t, 0x20),
            Field::GameArea => e.game_area = lcpy(t, 10),
            Field::Group if kind == Kind::Pulc => e.group = t.as_bytes()[..t.len().min(10)].to_vec(),
            Field::Group => e.group = lcpy(t, 10),
            Field::Replenishable => e.replenishable = t.starts_with("true"),
            Field::Multiplier => e.multiplier = c_strtod(t) as f32,
            Field::Unread => {}
        }
    }

    fn parse_entry(&mut self, kind: Kind) {
        use Field::{Id, Link, Meta, Name, Unread};
        let (close, tags): (&str, &[(&str, Field)]) = match kind {
            Kind::Dlc => (
                "dlc",
                &[
                    ("uniqueId", Id),
                    ("name", Name),
                    ("contentType", Unread),
                    ("gameIndex", Unread),
                    ("metaData", Meta),
                    ("dimeVersion", Unread),
                    ("dimeVersion1Index", Unread),
                    ("pulcLink", Link),
                ],
            ),
            Kind::Pulc => (
                "pulc",
                &[
                    ("uniqueId", Id),
                    ("name", Name),
                    ("gameIndex", Unread),
                    ("metaData", Meta),
                    ("dimeVersion", Unread),
                    ("dimeVersion1Index", Unread),
                    ("dlcLink", Link),
                ],
            ),
            Kind::Consumable => (
                "consumable",
                &[("uniqueId", Id), ("name", Name), ("gameIndex", Unread), ("metaData", Meta), ("dimeVersion", Unread)],
            ),
        };
        let mut marks = [false; 8];
        while let Some(node) = self.next() {
            match node {
                Node::Text(t) => {
                    if let Some(at) = take(&mut marks[..tags.len()]) {
                        self.write(kind, tags[at].1, t);
                    }
                }
                Node::End(n) if n == close => return,
                Node::End(_) => marks = [false; 8],
                Node::Start { empty: true, .. } => {}
                Node::Start { name, .. } => match tags.iter().position(|(tag, _)| *tag == name) {
                    Some(at) => marks[at] = true,
                    None => match name {
                        "xenon" => self.xenon(kind),
                        "ps3" | "pc" => self.skip(name),
                        "extensions" => self.extensions(kind),
                        _ => {}
                    },
                },
            }
        }
    }

    fn xenon(&mut self, kind: Kind) {
        use Field::{ContentVersion, LicenseBits, Purchaseable, Unread};
        let tags: &[(&str, Field)] = match kind {
            Kind::Dlc => &[
                ("offerId", Unread),
                ("downloadable", Unread),
                ("advertise", Unread),
                ("category", Unread),
                ("mountDrive", Unread),
                ("contentVersion", ContentVersion),
            ],
            Kind::Pulc => &[
                ("offerId", Unread),
                ("purchaseable", Purchaseable),
                ("advertise", Unread),
                ("category", Unread),
                ("licenseBits", LicenseBits),
            ],
            Kind::Consumable => &[
                ("offerId", Unread),
                ("purchaseable", Purchaseable),
                ("advertise", Unread),
                ("category", Unread),
                ("assetId", Unread),
            ],
        };
        let mut marks = [false; 6];
        while let Some(node) = self.next() {
            match node {
                Node::Text(t) => {
                    if let Some(at) = take(&mut marks[..tags.len()]) {
                        self.write(kind, tags[at].1, t);
                    }
                }
                Node::End("xenon") => return,
                Node::End(_) => marks = [false; 6],
                Node::Start { empty: true, .. } => {}
                Node::Start { name, .. } => match tags.iter().position(|(tag, _)| *tag == name) {
                    Some(at) => marks[at] = true,
                    None if name == "extensions" => self.extensions(kind),
                    None => {}
                },
            }
        }
    }

    fn extensions(&mut self, kind: Kind) {
        while let Some(node) = self.next() {
            match node {
                Node::End("extensions") => return,
                Node::Start { name: "fifaStore", .. } if self.lists.is_some() => self.fifa_store(kind),
                Node::Start { name: "voucherOption", .. } if self.lists.is_some() => self.skip("voucherOption"),
                _ => {}
            }
        }
    }

    fn fifa_store(&mut self, kind: Kind) {
        use Field::{ContentId, GameArea, Group, ImageUrl, Multiplier, Replenishable, Unread};
        let tags: &[(&str, Field)] = match kind {
            Kind::Dlc | Kind::Pulc => &[
                ("contentId", ContentId),
                ("imageUrl", ImageUrl),
                ("gameArea", GameArea),
                ("partition", Unread),
                ("group", Group),
            ],
            Kind::Consumable => &[
                ("contentId", ContentId),
                ("imageUrl", ImageUrl),
                ("gameArea", GameArea),
                ("partition", Unread),
                ("group", Group),
                ("replenishable", Replenishable),
                ("multiplier", Multiplier),
            ],
        };
        let n = tags.len();
        let mut marks = [false; 9];
        while let Some(node) = self.next() {
            match node {
                Node::Text(t) => match take(&mut marks[..n + 2]) {
                    Some(at) if at < n => self.write(kind, tags[at].1, t),
                    Some(at) if at == n => {
                        if let Some(id) = self.entry(kind).map(|e| e.id) {
                            self.availability(id);
                        }
                    }
                    _ => {}
                },
                Node::End("fifaStore") => return,
                Node::End(_) => marks = [false; 9],
                Node::Start { name, .. } => match tags.iter().position(|(tag, _)| *tag == name) {
                    Some(at) => marks[at] = true,
                    None if name.eq_ignore_ascii_case("availability") => marks[n] = true,
                    None if name.eq_ignore_ascii_case("discountedOfferId") => marks[n + 1] = true,
                    None => {}
                },
            }
        }
    }

    fn availability(&mut self, id: u32) {
        self.availability.entry(id).or_default();
        let mut marks = [false; 3];
        while let Some(node) = self.next() {
            match node {
                Node::Text(t) => {
                    let set = match take(&mut marks) {
                        Some(1) => &mut self.availability.entry(id).or_default().gamertags,
                        Some(2) => &mut self.availability.entry(id).or_default().promocodes,
                        _ => continue,
                    };
                    set.insert(t.to_string());
                }
                Node::End(n) if n.eq_ignore_ascii_case("availability") => return,
                Node::End(_) => marks = [false; 3],
                Node::Start { name, .. } if name.eq_ignore_ascii_case("region") => marks[0] = true,
                Node::Start { name, .. } if name.eq_ignore_ascii_case("gamertag") => marks[1] = true,
                Node::Start { name, .. } if name.eq_ignore_ascii_case("promocode") => marks[2] = true,
                Node::Start { .. } => {}
            }
        }
    }

    fn root_extensions(&mut self) -> Result<(), String> {
        if self.lists.is_none() {
            self.skip("extensions");
            return Ok(());
        }
        let from = self.at - 1;
        let mut depth = 0usize;
        let mut end = None;
        for (at, node) in self.nodes.iter().enumerate().skip(from) {
            match node {
                Node::Start { empty: false, .. } => depth += 1,
                Node::End(_) => depth = depth.checked_sub(1).ok_or("an end tag without its start")?,
                _ => {}
            }
            if depth == 0 {
                end = Some(at);
                break;
            }
        }
        let end = end.ok_or("an <extensions> without its end")?;
        let ended = self.content_ended;
        self.stores.extend(fifastore::extensions(&self.nodes[from..=end])?.into_iter().map(|s| (s, ended)));
        self.at = end + 1;
        Ok(())
    }
}

fn versions(nodes: &[Node<'_>]) -> Versions {
    let (mut out, mut marks) = (Versions::default(), [false; 2]);
    for node in nodes {
        match *node {
            Node::Text(t) => match take(&mut marks) {
                Some(0) => out.config_format = strtoul(t, 10),
                Some(_) => out.file_version = strtoul(t, 10),
                None => {}
            },
            Node::End(_) => marks = [false; 2],
            Node::Start { name: "configFormatVersion", .. } => marks[0] = true,
            Node::Start { name: "fileVersion", .. } => marks[1] = true,
            Node::Start { .. } => {}
        }
        if out.config_format != 0 && out.file_version != 0 {
            break;
        }
    }
    out
}
