//! The Custom Event Menus mod's shop: every design of a kind the rider can have, at a chosen rarity, to buy as made
//! (`Store::design`): suits every jacket with every pair of pants (glowing or not), boards, gear and mods each design.

use ssx_assets::career::StoreTemplate;
use ssx_assets::career::store::{SLOT_SUIT_BOTTOM, SLOT_SUIT_TOP};

use super::*;

/// The shop's items' keys: past the store's offers' (never in the store, never owned): the item at `SHOP_KEY + i`.
pub const SHOP_KEY: u32 = 0xF000_0000;

/// The shop's suits as listed (the Custom Event Menus mod): every jacket with every pair of pants; each jacket (with
/// the rider's first pants), its pants picked after; or one jacket (its description's key) with each pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuitPick {
    All,
    Tops,
    Pants(u32),
}

/// The legendary rarity (the only one the shop's suits glow at).
pub const SHOP_LEGENDARY: i64 = 4;

/// The rarities the shop goes through (as the store numbers them: 0, named and coloured as 1, left out).
pub const SHOP_RARITIES: [i64; 4] = [1, 2, 3, 4];

/// The shop's suits have no perk (for now): their perk stats (the last three) taken off.
fn no_perk(s: &mut StoreItem) {
    for st in &mut s.stats[3..] {
        *st = (-1, 0);
    }
}

impl Inventory {
    /// The templates of a kind the store makes at a rarity (the store's own group of them).
    fn shop_templates(&self, kind: i64, rarity: i64) -> Vec<&StoreTemplate> {
        self.data
            .group(kind)
            .iter()
            .filter_map(|k| self.data.templates.get(k))
            .filter(|t| t.kind == kind && t.min_rarity <= rarity && rarity <= t.max_rarity)
            .collect()
    }

    /// The rarities the shop has designs of for a kind (lowest first): suits, those with glowing ones (or ones not
    /// glowing) as asked.
    pub fn shop_rarities(
        &self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        kind: i64,
        glow: bool,
    ) -> Vec<i64> {
        let level = Self::rider_level(db, profile, self.rider).0;
        SHOP_RARITIES
            .into_iter()
            .filter(|&r| {
                if kind == ssx_assets::career::store::KIND_SUIT {
                    // (suits: glowing ones legendary only; the others not glowing)
                    let glow = glow && r == SHOP_LEGENDARY;
                    self.shop_suit_template(db, loc, r, level, glow).is_some()
                        || (r == SHOP_LEGENDARY && self.shop_suit_template(db, loc, r, level, !glow).is_some())
                } else {
                    !self.shop_templates(kind, r).is_empty()
                }
            })
            .collect()
    }

    /// The templates the shop makes a kind's designs of at a rarity: those made at the rider's level, if any are.
    fn shop_made(&self, kind: i64, rarity: i64, level: i64) -> Vec<&StoreTemplate> {
        let all = self.shop_templates(kind, rarity);
        let at_level: Vec<&StoreTemplate> =
            all.iter().copied().filter(|t| t.min_level <= level && level <= t.max_level).collect();
        if at_level.is_empty() { all } else { at_level }
    }

    /// The rider's suit jackets or pants (the shop's suits are each jacket with each pair).
    fn suit_pieces(&self, slot: i64) -> Vec<&ssx_assets::career::data::Description> {
        let mut v: Vec<&ssx_assets::career::data::Description> =
            self.data.descriptions.iter().filter(|d| d.slot == slot && !d.excluded && d.rider == self.rider).collect();
        if v.is_empty() {
            v = self.data.descriptions.iter().filter(|d| d.slot == slot && !d.excluded && d.rider == 0).collect();
        }
        v.sort_by_key(|d| d.id);
        v
    }

    /// The template the shop makes its suits of at a rarity (and the stat it makes the most, if one is): one whose
    /// suits are glowing ones, or not, as asked (by their names: "Glowing" goes by their stats). Those made at the
    /// rider's level first, then any of the rarity.
    fn shop_suit_template(
        &self,
        db: &CareerDb,
        loc: &mut Localization,
        rarity: i64,
        level: i64,
        glow: bool,
    ) -> Option<(u32, Option<usize>, [i64; 4], bool)> {
        let tops = self.suit_pieces(SLOT_SUIT_TOP);
        let bottoms = self.suit_pieces(SLOT_SUIT_BOTTOM);
        let (top, bottom) = (tops.first()?.key, bottoms.first()?.key);
        let kind = ssx_assets::career::store::KIND_SUIT;
        let mut templates: Vec<u32> = self.shop_made(kind, rarity, level).into_iter().map(|t| t.key).collect();
        for t in self.shop_templates(kind, rarity) {
            if !templates.contains(&t.key) {
                templates.push(t.key);
            }
        }
        // (its name's words too: the store picks them, some of them "Glowing")
        let formats = (0..4i64).flat_map(|w| (0..4i64).map(move |d| [0, d, w, 0]));
        // (and with no stats at all: a suit's stat names it ("Glowing"); the legendary suits not glowing have none,
        // their perk alone)
        let formats: Vec<[i64; 4]> = formats.collect();
        for bare in [false, true] {
            for &format in &formats {
                for lead in std::iter::once(None).chain((0..6).map(Some)) {
                    for &t in &templates {
                        let Some(mut s) = Store::design(&self.data, t, rarity, level, [top, bottom], self.rider, lead)
                        else {
                            continue;
                        };
                        s.name_format = format;
                        if bare {
                            s.stats = [(-1, 0); 6];
                        }
                        no_perk(&mut s);
                        let name = generated_name(db, loc, &GenLook::of_offer(&s)).to_lowercase();
                        if name.contains("glowing") == glow && !name.contains("txt_") {
                            return Some((t, lead, format, bare));
                        }
                    }
                }
            }
        }
        None
    }

    /// The shop's list for a kind at a rarity (suits: glowing ones or not, every jacket with every pair of pants),
    /// each item as made and as listed.
    pub fn shop_list(
        &self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        kind: i64,
        rarity: i64,
        glow: bool,
    ) -> Vec<(StoreItem, UiItem, Record)> {
        self.shop_list_with(db, profile, loc, kind, rarity, glow, SuitPick::All)
    }

    /// The shop's list as `shop_list`, its suits as picked: every one, each jacket (with the first pants), or a jacket
    /// with each pair of pants.
    #[allow(clippy::too_many_arguments)]
    pub fn shop_list_with(
        &self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        kind: i64,
        rarity: i64,
        glow: bool,
        pick: SuitPick,
    ) -> Vec<(StoreItem, UiItem, Record)> {
        let level = Self::rider_level(db, profile, self.rider).0;
        let templates = self.shop_made(kind, rarity, level);
        let mine = |d: &&ssx_assets::career::data::Description| !d.excluded && (d.rider == self.rider || d.rider == 0);
        let mut designs: Vec<StoreItem> = Vec::new();
        if kind == ssx_assets::career::store::KIND_SUIT {
            let (tops, bottoms) = (self.suit_pieces(SLOT_SUIT_TOP), self.suit_pieces(SLOT_SUIT_BOTTOM));
            let glow = glow && rarity == SHOP_LEGENDARY;
            let Some((template, lead, format, bare)) = self.shop_suit_template(db, loc, rarity, level, glow) else {
                return Vec::new();
            };
            // (the jackets alone (each with the first pants), or one jacket with each pair)
            let tops: Vec<_> = match pick {
                SuitPick::Pants(top) => tops.into_iter().filter(|t| t.key == top).collect(),
                _ => tops,
            };
            let bottoms: Vec<_> = match pick {
                SuitPick::Tops => bottoms.into_iter().take(1).collect(),
                _ => bottoms,
            };
            for top in &tops {
                for bottom in &bottoms {
                    if let Some(mut s) =
                        Store::design(&self.data, template, rarity, level, [top.key, bottom.key], self.rider, lead)
                    {
                        s.name_format = format;
                        if bare {
                            s.stats = [(-1, 0); 6];
                        }
                        no_perk(&mut s);
                        designs.push(s);
                    }
                }
            }
        } else {
            // (each design once: a template's own pictures, or each picture made for its slot)
            let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
            // (boards: one with the same picture as one listed is the same board again (a rider's signature board
            // made ten times over): left out)
            let mut seen_icons: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut found: Vec<(i64, i64, usize, u32, u32)> = Vec::new();
            for (ti, t) in templates.iter().enumerate() {
                let pictures: Vec<(i64, u32, u32)> = if t.descriptions.is_empty() {
                    let mut v: Vec<&ssx_assets::career::data::Description> =
                        self.data.descriptions.iter().filter(|d| d.slot == t.slot).filter(mine).collect();
                    v.sort_by_key(|d| d.id);
                    v.into_iter().map(|d| (d.id, d.key, d.rider)).collect()
                } else {
                    t.descriptions
                        .iter()
                        .take(1)
                        .map(|&k| {
                            let d = super::described(&self.data.descriptions, k);
                            (d.map_or(0, |d| d.id), k, d.map_or(0, |d| d.rider))
                        })
                        .collect()
                };
                for (id, key, rider) in pictures {
                    if seen.contains(&key) || (rider != 0 && rider != self.rider) {
                        continue;
                    }
                    if kind == 1 {
                        let icon = super::described(&self.data.descriptions, key)
                            .map(|d| ssx_core::icon_studio::icon_name(&d.icon))
                            .unwrap_or_default();
                        // (the same picture, or a picture drawn the same (its baked icon's the same, byte for byte: Travis'
                        // signature board's ten looks are one))
                        if !icon.is_empty() {
                            let look = baked_look(&icon).map(|h| format!("#{h:016x}"));
                            if seen_icons.contains(&icon) || look.as_ref().is_some_and(|l| seen_icons.contains(l)) {
                                continue;
                            }
                            seen_icons.insert(icon);
                            seen_icons.extend(look);
                        }
                    }
                    seen.insert(key);
                    found.push((t.slot, id, ti, t.key, key));
                    let _ = rider;
                }
            }
            // (gear by its type; boards by their pictures' order; mods as the store lists their designs)
            if kind == ssx_assets::career::store::KIND_GEAR {
                found.sort_by_key(|f| (f.0, f.1));
            } else if kind == 1 {
                // (boards: the same order for every rider. The boards every rider has first, in their pictures'
                // order (by name, its number counted as one: board_2 before board_10), so each is where it is for any
                // rider; the rider's own (his signature boards) after them, in the same order)
                let order = |f: &(i64, i64, usize, u32, u32)| {
                    let d = super::described(&self.data.descriptions, f.4);
                    let own = d.is_some_and(|d| d.rider != 0);
                    let (stem, number) = d.map_or((String::new(), 0), |d| board_name(&d.icon, own));
                    (own, stem, number, f.1, f.4)
                };
                found.sort_by_cached_key(order);
                // (the boards made favourites at the top, in the same order; the rest where they always are (one no
                // longer a favourite back in its place))
                found.sort_by_key(|f| !super::favorites::is_shop_board(f.4));
            }
            // (the gear's pictures that are the same piece again dropped: one headlamp (they all look alike), and the
            // sixth pulse goggles (the first's blue again))
            let mut kept = GearKept::default();
            found.retain(|f| {
                let icon = super::described(&self.data.descriptions, f.4).map_or("", |d| d.icon.as_str());
                kept.keep(icon)
            });
            for (_, _, _, template, picture) in found {
                let rider = super::described(&self.data.descriptions, picture).map_or(0, |d| d.rider);
                if let Some(s) = Store::design(&self.data, template, rarity, level, [picture, 0], rider, None) {
                    designs.push(s);
                }
            }
        }
        // (mods: in the order they're thought of: tricks first, then speed, then each piece of gear's, rewinds last
        // (by their names; one not named so, after them))
        if kind == 3 {
            let mut named: Vec<(usize, StoreItem)> =
                designs.into_iter().map(|s| (mod_rank(&generated_name(db, loc, &GenLook::of_offer(&s))), s)).collect();
            named.sort_by_key(|(rank, _)| *rank);
            designs = named.into_iter().map(|(_, s)| s).collect();
        }
        // (boards and gear: no type yet, as listed (their stats alike; their type picked as they're bought, and their
        // names without one till then))
        let untyped = kind == 1 || kind == ssx_assets::career::store::KIND_GEAR;
        if untyped {
            let cap = self.data.tables.stat_cap.clamp(1, 100);
            // (every board's types alike: worked out once)
            let mut boards: Option<Vec<i64>> = None;
            designs = designs
                .into_iter()
                .map(|s| {
                    let mut types = || type_stats(db, loc, &s).into_iter().map(|t| t.1).collect::<Vec<i64>>();
                    let all = if kind == 1 { boards.get_or_insert_with(types).clone() } else { types() };
                    typed(&s, None, &all, cap)
                })
                .collect();
        }
        designs
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let (s, mut u, mut r) = self.shop_entry(db, profile, loc, i, s);
                // (the jackets being picked: each one's picture its pants faint (the HD Icons mod renders it so))
                if pick == SuitPick::Tops
                    && u.asset.contains("~with-")
                    && let Some(base) = u.asset.strip_suffix(".dds")
                {
                    u.asset = format!("{base}~fadepants3.dds");
                }
                if untyped {
                    let mut name = untyped_name(loc, &s, &r.name);
                    // (a board: its design's name before it ("Caravan Legendary Board"); kept when it's bought, its
                    // glow and type put in before its "Board")
                    if kind == 1
                        && let Some(design) = super::described(&self.data.descriptions, s.descriptions[0])
                            .and_then(|d| super::board_designs::design_name(&d.icon))
                        && !name.starts_with(design)
                    {
                        name = format!("{design} {name}");
                    }
                    if name != r.name {
                        r.name = name;
                        u = self.ui_item(db, profile, loc, None, &r);
                    }
                }
                // (a board's or gear's stats not shown till its type's picked: they're its type's)
                if kind == 1 || kind == ssx_assets::career::store::KIND_GEAR {
                    u.stats = [(-1, 0); 3];
                }
                (s, u, r)
            })
            .collect()
    }

    /// The types a shop's board or piece of gear can be bought as (the Custom Event Menus mod): each of its kind's
    /// (a board: Speed, Trick, Boost; a wingsuit: Speed, Glide; and so on), then All-around; each the item made so
    /// (the stat its type names made the most, by more than the name's margin; all-around, its stats alike), its
    /// price as listed. None for anything else.
    pub fn shop_types(&self, db: &CareerDb, loc: &mut Localization, base: &StoreItem) -> Vec<(String, StoreItem)> {
        if base.kind != 1 && base.kind != ssx_assets::career::store::KIND_GEAR {
            return Vec::new();
        }
        let cap = self.data.tables.stat_cap.clamp(1, 100);
        let types = type_stats(db, loc, base);
        if types.is_empty() {
            return Vec::new();
        }
        let all: Vec<i64> = types.iter().map(|t| t.1).collect();
        // (a board or a piece of gear: each type's stats as the store makes one of it, at the rider's level and the
        // item's rarity)
        let made = |lead: Option<i64>| self.board_as(base, lead);
        let mut out: Vec<(String, StoreItem)> = types
            .iter()
            .map(|(name, stat)| {
                (name.to_string(), made(Some(*stat)).unwrap_or_else(|| typed(base, Some(*stat), &all, cap)))
            })
            .collect();
        out.push(("All-around".to_string(), made(None).unwrap_or_else(|| typed(base, None, &all, cap))));
        if let Ok(mut n) = TYPE_NOTES.lock() {
            let line: Vec<String> = out
                .iter()
                .map(|(name, s)| {
                    let st: Vec<String> =
                        s.stats[..3].iter().filter(|x| x.0 >= 0).map(|x| format!("{}={}", x.0, x.1)).collect();
                    format!("{name} [{}]", st.join(" "))
                })
                .collect();
            n.push(format!(
                "shop: types of kind {} at level {} rarity {}: {}",
                base.kind,
                base.level,
                base.rarity,
                line.join(", ")
            ));
        }
        for (_, s) in &mut out {
            s.cost = base.cost;
            s.id = base.id;
        }
        out
    }

    /// A shop's board or piece of gear made a type (`lead`, the stat its type names; none, all-around): its stats as the
    /// store makes one whose favourite stat that is (`store::typed_stats`), at the item's level (the rider's) and
    /// rarity: of its own design if that has the stat, else of the first of the shop's designs of its kind at that
    /// level and rarity that has (then any design of its kind that has). Its picture, perk and price the item's. None
    /// if no design has it.
    fn board_as(&self, base: &StoreItem, lead: Option<i64>) -> Option<StoreItem> {
        let made = |t: u32| ssx_assets::career::store::typed_stats(&self.data, t, base.rarity, base.level, lead);
        let kind = base.kind;
        let stats = made(base.template)
            .or_else(|| self.shop_made(kind, base.rarity, base.level).iter().find_map(|t| made(t.key)))
            .or_else(|| {
                self.data
                    .group(kind)
                    .iter()
                    .filter(|k| self.data.templates.get(*k).is_some_and(|t| t.kind == kind))
                    .find_map(|&k| made(k))
            })?;
        let mut s = base.clone();
        for (i, stat) in s.stats.iter_mut().enumerate().take(3) {
            *stat = stats.get(i).copied().unwrap_or((-1, 0));
        }
        Some(s)
    }

    /// One of the shop's items (the list's `i`th): as made, as listed and as a record.
    fn shop_entry(
        &self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        i: usize,
        mut s: StoreItem,
    ) -> (StoreItem, UiItem, Record) {
        s.id = SHOP_KEY + i as u32;
        let rec = Record {
            owned: false,
            cost: s.cost,
            level: s.level,
            rarity: s.rarity,
            rider: s.charlock,
            descriptions: s.descriptions,
            key: s.id,
            src: 1,
            kind: s.kind,
            name: generated_name(db, loc, &GenLook::of_offer(&s)),
            slot: s.slot,
            stats: s.stats,
            ..Default::default()
        };
        let u = self.ui_item(db, profile, loc, None, &rec);
        (s, u, rec)
    }

    /// The perks a shop's suit or board can be bought with: those the store's templates of its kind can give it (as
    /// the store gives an offer its perk: its last stat, its value the middle of the store's perk points at the
    /// rider's level), each the suit or board with that perk, after it with none. A perk costs more
    /// (`SHOP_PERK_PRICE`), none nothing more. Its perks' order: as the game numbers them.
    pub fn shop_perks(
        &self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        base: &StoreItem,
    ) -> Vec<(StoreItem, UiItem, Record)> {
        let level = Self::rider_level(db, profile, self.rider).0;
        let (bmin, bmax) = ssx_assets::career::store::level_row(&self.data.tables.bonus_points, level);
        let value = ((bmin.clamp(0, 100) + bmax.clamp(0, 100)) / 2).clamp(1, 100) as u8;
        let mut perks: Vec<(i64, u8)> = Vec::new();
        for t in self.data.group(base.kind).iter().filter_map(|k| self.data.templates.get(k)) {
            if t.kind != base.kind {
                continue;
            }
            for &id in &t.bonus_stats {
                if id >= 0 && !perks.iter().any(|p| p.0 == id) {
                    perks.push((id, value));
                }
            }
        }
        perks.sort_by_key(|p| p.0);
        // (the Custom Event Menus mod: a board's last perk, Better Tricks (a suit's, else whichever perk the game's
        // text calls that), if it hasn't it)
        if base.kind == 1
            && let Some(id) = self.better_tricks(loc)
            && !perks.iter().any(|p| p.0 == id)
        {
            perks.push((id, value));
        }
        let mut plain = base.clone();
        no_perk(&mut plain);
        let mut out = Vec::with_capacity(perks.len() + 1);
        let (s, mut u, r) = self.shop_entry(db, profile, loc, 0, plain.clone());
        if u.description.trim().is_empty() {
            u.description = "No perk".to_string();
        }
        out.push((s, u, r));
        for (i, (id, value)) in perks.into_iter().enumerate() {
            let mut s = plain.clone();
            s.stats[5] = (id, value);
            s.cost = s.cost.saturating_add(SHOP_PERK_PRICE);
            out.push(self.shop_entry(db, profile, loc, i + 1, s));
        }
        out
    }

    /// The Better Tricks perk (its stat): the store's perk whose text (`TXT_PERK_DESC_<id>`) says "better trick";
    /// else any perk's text the game has that does. Logged once, found or not.
    fn better_tricks(&self, loc: &mut Localization) -> Option<i64> {
        static FOUND: std::sync::Mutex<Option<Option<i64>>> = std::sync::Mutex::new(None);
        if let Some(f) = FOUND.lock().ok().and_then(|f| *f) {
            return f;
        }
        let says = |loc: &mut Localization, id: i64| {
            let t = loc.format(&format!("TXT_PERK_DESC_{id}"), &["1"]).to_lowercase();
            !t.starts_with("txt_") && (t.contains("better trick") || t.contains("better-trick"))
        };
        let mut ids: Vec<i64> = Vec::new();
        for t in self.data.templates.values() {
            for &id in &t.bonus_stats {
                if id >= 0 && !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        ids.sort_unstable();
        let found = ids.iter().copied().find(|&id| says(loc, id)).or_else(|| (0..200).find(|&id| says(loc, id)));
        let all: Vec<String> =
            ids.iter().map(|&id| format!("{id}={}", loc.format(&format!("TXT_PERK_DESC_{id}"), &["1"]))).collect();
        if let Ok(mut n) = TYPE_NOTES.lock() {
            n.push(format!("shop: better tricks perk: {found:?} (the store's perks: {})", all.join("; ")));
        }
        if let Ok(mut f) = FOUND.lock() {
            *f = Some(found);
        }
        found
    }
}

/// A perk's price on top of a suit's or board's (credits).
const SHOP_PERK_PRICE: i64 = 50_000;

/// What a perk adds to a suit's or board's price at the rider's level: its share of the most (a level's worth of
/// the top level's), in hundreds.
/// The gear listed so far (its pictures' names): which pieces are the same as one already listed, to leave out (the
/// shop's and the gear window's lists alike).
#[derive(Default)]
pub(crate) struct GearKept {
    headlamp: bool,
}

impl GearKept {
    /// Whether the piece with this picture (its file's path or name) is listed: not a headlamp after the first (the
    /// headlamps alike, whatever their names' colours), not the sixth pulse goggles (`pulsegoggles5`: the first's
    /// blue again).
    pub(crate) fn keep(&mut self, icon: &str) -> bool {
        let file = icon.rsplit(['/', '\\']).next().unwrap_or(icon);
        let stem = file.split('.').next().unwrap_or(file).to_lowercase();
        if stem == "pulsegoggles5" {
            return false;
        }
        if stem.starts_with("headlamp") {
            return !std::mem::replace(&mut self.headlamp, true);
        }
        true
    }
}

/// The shop's mods' order (by what their names say: the more particular names looked for first, "Trick Multiplier"
/// before "Tricks"): Tricks, Trick Multiplier, Extra Tricky Time, Speed, Rocket, Wingsuit, Armor, Ice Axe, Oxygen,
/// Solar, Headlamp, Pulse Goggles, Rewinds; one named none of them, last.
fn mod_rank(name: &str) -> usize {
    let n = name.to_lowercase();
    // (looked for in this order; each its place in the shop's)
    const LOOKS: [(&str, usize); 14] = [
        ("multiplier", 1),
        ("tricky", 2),
        ("trick", 0),
        ("speed", 3),
        ("rocket", 4),
        ("wingsuit", 5),
        ("armor", 6),
        ("armour", 6),
        ("axe", 7),
        ("oxygen", 8),
        ("solar", 9),
        ("headlamp", 10),
        ("goggle", 11),
        ("rewind", 12),
    ];
    LOOKS.iter().find(|(w, _)| n.contains(w)).map_or(13, |&(_, r)| r)
}

/// A board's picture's name as the shop orders it: its file's name (no folder, no extension, lower case), a rider's own
/// board's without its rider's name before it; and the number it ends with, apart (counted, not spelled: 2 before 10).
fn board_name(icon: &str, own: bool) -> (String, u64) {
    let file = icon.rsplit(['/', '\\']).next().unwrap_or(icon);
    let file = file.split('.').next().unwrap_or(file).to_lowercase();
    let file = match file.split_once('_') {
        Some((_, rest)) if own && !rest.is_empty() => rest.to_string(),
        _ => file,
    };
    let digits = file.len() - file.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (stem, number) = file.split_at(file.len() - digits);
    (stem.trim_end_matches('_').to_string(), number.parse().unwrap_or(0))
}

/// The types of boards and of each piece of gear (by the gear its stats are of: 1 wingsuit, 2 ice axe, 3 armor, 4 solar,
/// 5 oxygen, 6 headlamp, 7 pulse goggles), and the stats they'd be if the game's names for them don't say (boards' and
/// wingsuits' as the game numbers its stats; the others', their gear's stats in order).
const TYPES: [(i64, &[(&str, i64)]); 8] = [
    (0, &[("Speed", 0), ("Trick", 2), ("Boost", 1)]),
    (1, &[("Speed", 5), ("Glide", 6)]),
    (2, &[("Serrated", 8), ("Titanium", 9)]),
    (3, &[("Protective", 11), ("Regenerative", 12)]),
    (4, &[("Insulated", 14), ("Efficient", 15)]),
    (5, &[("Expanded", 17), ("Pure", 18)]),
    (6, &[("Panoramic", 20), ("Telescopic", 21), ("Lasting", 22)]),
    (7, &[("Focused", 23), ("Bright", 24), ("Energized", 25)]),
];

/// A board's or a piece of gear's types (their names, and the stat each makes the most): the stat whose name in the
/// game's item names (`TXT_GEN_STAT<stat>_<word>`) is the type's, else as `TYPES` has it. Logged once a kind.
fn type_stats(db: &CareerDb, loc: &mut Localization, s: &StoreItem) -> Vec<(&'static str, i64)> {
    let _ = db;
    let gear = if s.kind == 1 {
        0
    } else {
        match s.stats[..3].iter().find_map(|st| ssx_assets::career::store::stat_gear_type(st.0)) {
            Some(g) => g,
            None => return Vec::new(),
        }
    };
    let Some(&(_, list)) = TYPES.iter().find(|t| t.0 == gear) else { return Vec::new() };
    let range: Vec<i64> = if gear == 0 { (0..5).collect() } else { (5 + 3 * (gear - 1)..8 + 3 * (gear - 1)).collect() };
    // (each stat's words in the game's names)
    let words: Vec<(i64, Vec<String>)> = range
        .iter()
        .map(|&st| {
            let w = (0..4)
                .map(|i| loc.text(&format!("TXT_GEN_STAT{st}_{i}")).to_lowercase())
                .filter(|w| !w.trim().is_empty() && !w.starts_with("txt_"))
                .collect();
            (st, w)
        })
        .collect();
    let mut taken: Vec<i64> = Vec::new();
    let mut out: Vec<(&'static str, Option<i64>)> = list
        .iter()
        .map(|&(name, _)| {
            let n = name.to_lowercase();
            let found = words
                .iter()
                .find(|(st, w)| !taken.contains(st) && w.iter().any(|w| w.contains(&n) || n.contains(w.as_str())))
                .map(|(st, _)| *st);
            if let Some(st) = found {
                taken.push(st);
            }
            (name, found)
        })
        .collect();
    // (one the game's names don't say: as `TYPES` has it, if that stat's not another's)
    for (i, o) in out.iter_mut().enumerate() {
        if o.1.is_none() {
            let fallback = list[i].1;
            let st = if taken.contains(&fallback) {
                range.iter().copied().find(|r| !taken.contains(r)).unwrap_or(fallback)
            } else {
                fallback
            };
            taken.push(st);
            o.1 = Some(st);
        }
    }
    static NOTED: std::sync::Mutex<Vec<i64>> = std::sync::Mutex::new(Vec::new());
    if let Ok(mut noted) = NOTED.lock()
        && !noted.contains(&gear)
    {
        noted.push(gear);
        let said: Vec<String> = words.iter().map(|(st, w)| format!("{st}={}", w.join("/"))).collect();
        let types: Vec<String> = out.iter().map(|(n, st)| format!("{n}={}", st.unwrap_or(-1))).collect();
        if let Ok(mut n) = TYPE_NOTES.lock() {
            n.push(format!("shop: types of gear {gear}: {} (the game's words: {})", types.join(", "), said.join("; ")));
        }
    }
    out.into_iter().map(|(n, st)| (n, st.unwrap_or(-1))).collect()
}

/// A board's or piece of gear's name with no type in it (as the shop lists them, their type not picked yet): the
/// game's word for "several stats" (`TXT_GEN_MULTI_STAT<word>`) taken out of its name.
fn untyped_name(loc: &mut Localization, s: &StoreItem, name: &str) -> String {
    let word = loc.text(&format!("TXT_GEN_MULTI_STAT{}", s.name_format[2]));
    let word = word.trim();
    if word.is_empty() || word.starts_with("TXT_") {
        return name.to_string();
    }
    let out = match name.find(word) {
        Some(at) => format!("{}{}", &name[..at], &name[at + word.len()..]),
        None => {
            // (another case in the name than in its word)
            let lower = name.to_lowercase();
            match lower.find(&word.to_lowercase()).filter(|_| lower.len() == name.len()) {
                Some(at) => format!("{}{}", &name[..at], &name[at + word.len()..]),
                None => return name.to_string(),
            }
        }
    };
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let out = out.trim_matches(|c: char| c == '-' || c == ',' || c.is_whitespace()).to_string();
    if out.is_empty() { name.to_string() } else { out }
}

/// A board's baked icon's contents (a hash of its file), if it's baked: boards whose icons are the same byte for byte
/// look the same. Kept once read.
fn baked_look(icon: &str) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    static LOOKS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, u64>>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Some(&h) = LOOKS.lock().ok()?.get(icon) {
        return Some(h);
    }
    let bytes = std::fs::read(ssx_core::icon_studio::baked_file(icon)?).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let h = hasher.finish();
    if let Ok(mut l) = LOOKS.lock() {
        l.insert(icon.to_string(), h);
    }
    Some(h)
}

/// The boards' baked icons read ahead, on a thread of its own, once a run of the game: the shop's list of boards tells
/// them apart by all of them (hundreds of files: read as it first opened, they held the menus up).
pub fn warm_board_looks(icons: impl Iterator<Item = String>) {
    static BEGUN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if BEGUN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let icons: Vec<String> = icons.collect();
    let read = move || {
        for icon in icons {
            baked_look(&icon);
        }
    };
    let _ = std::thread::Builder::new().name("board icons".into()).spawn(read);
}

/// What the types were found to be, for the log (once a kind).
static TYPE_NOTES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn take_type_notes() -> Vec<String> {
    TYPE_NOTES.lock().map(|mut n| std::mem::take(&mut *n)).unwrap_or_default()
}

/// A board or piece of gear made a type: its stats' points (the first three, its perk's apart) shared again, the same
/// total: `lead` made the most by more than the name's margin (put in for one of the others if it hasn't the stat);
/// none, all-around (alike, at least two of its type's stats).
fn typed(base: &StoreItem, lead: Option<i64>, all: &[i64], cap: i64) -> StoreItem {
    let mut s = base.clone();
    let used: Vec<(i64, u8)> = s.stats[..3].iter().copied().filter(|x| x.0 >= 0).collect();
    let total: i64 = used.iter().map(|x| i64::from(x.1)).sum();
    let mut ids: Vec<i64> = used.iter().map(|x| x.0).collect();
    match lead {
        Some(t) if !ids.contains(&t) => {
            if ids.len() < 3 {
                ids.push(t);
            } else if let Some(last) = ids.last_mut() {
                *last = t;
            }
        }
        Some(_) => {}
        None => {
            for &a in all {
                if ids.len() >= 2 {
                    break;
                }
                if !ids.contains(&a) {
                    ids.push(a);
                }
            }
        }
    }
    if ids.is_empty() {
        return s;
    }
    let n = ids.len() as i64;
    let mut shares: Vec<i64> = (0..n).map(|i| total / n + i64::from(i < total % n)).collect();
    if let Some(t) = lead
        && let Some(at) = ids.iter().position(|&x| x == t)
        && n > 1
    {
        // (the name's margin is 6 points (3 under level 3): 8 over the next)
        for _ in 0..200 {
            let (j, &most) =
                shares.iter().enumerate().filter(|(j, _)| *j != at).max_by_key(|(_, v)| **v).unwrap_or((at, &0));
            if j == at || shares[at] > most + 8 || most <= 0 || shares[at] >= cap {
                break;
            }
            shares[j] -= 1;
            shares[at] += 1;
        }
    }
    for i in 0..3 {
        s.stats[i] = match ids.get(i) {
            Some(&id) => (id, shares[i].clamp(0, cap) as u8),
            None => (-1, 0),
        };
    }
    s
}
