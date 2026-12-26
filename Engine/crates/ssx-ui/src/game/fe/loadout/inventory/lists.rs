use super::*;

pub(super) const PORTRAIT_LOCKED: &str = "assets/riderPortraitsLarge/locked/";
pub(super) const PORTRAIT_JACKET: &str = "assets/riderPortraitsLarge/jacket/";
pub(super) const PORTRAIT_PANTS: &str = "assets/riderPortraitsLarge/pants/";
pub(super) const ICON_NONE: &str = "assets/equipmentIcons/none.dds";
pub(super) const ICON_MISSING: &str = "assets/equipmentIcons/missingIcon.dds";
pub(super) const MYSTERY_ICON: &str = "assets/equipmentIcons/mystery.dds";

#[derive(Clone, Copy)]
pub(super) struct ListInputs<'a> {
    pub db: &'a CareerDb,
    pub profile: &'a Profile,
    pub drop: Option<&'a DropInfo>,
    pub ctx: &'a StoreContext,
}

pub fn level_purchase_description(loc: &mut Localization, rows: &[[u8; 5]], level: i64) -> String {
    use crate::game::loc::{FormatArg, format_positional};
    let Some((from, to)) = usize::try_from(level).ok().and_then(|l| Some((rows.get(l)?, rows.get(l.checked_add(1)?)?)))
    else {
        return String::new();
    };
    let mut texts = Vec::new();
    for (column, (&a, &b)) in to.iter().zip(from.iter()).enumerate() {
        let growth = i64::from(a) - i64::from(b);
        if growth <= 0 {
            continue;
        }
        let key = match column {
            2 => "TXT_EQUIP_BUY_LVL_GEAR",
            3 => "TXT_EQUIP_BUY_LVL_BOOST",
            4 => "TXT_EQUIP_BUY_LVL_GEOTAG",
            _ => "",
        };
        let text = if key.is_empty() { String::new() } else { loc.text(key) };
        texts.push(format_positional(&text, &[FormatArg::Int(growth)]));
    }
    // PORT(choice): four or five growing columns (no disc or tuner row pair has more than two) give an empty
    // description, as 0x8248C580's count check (`< 4`) leaves it; the executable formats every growing column's text
    // into a three-string array on its stack first, so a fourth or fifth one is written past the array, over the
    // frame's saved registers — a tuner or package row pair is a save's or a mod's data, and the port does not.
    if texts.len() > 3 {
        return String::new();
    }
    let shown = FormatArg::Int(level.saturating_add(2));
    let mut args = vec![shown];
    args.extend(texts.iter().map(|t| FormatArg::Str(t)));
    let text = loc.text(&format!("TXT_EQUIP_BUY_LVL_{}", texts.len()));
    format_positional(&text, &args)
}

impl Inventory {
    pub fn record_images(&self, db: &CareerDb, profile: &Profile, rec: &Record) -> (String, String) {
        if rec.mystery {
            return (MYSTERY_ICON.into(), String::new());
        }
        let empty = Self::is_empty_item(rec.kind, rec.key, rec.src);
        let icon = |k: u32| db.descriptions.iter().find(|d| d.key == k).map(|d| d.icon.clone()).unwrap_or_default();
        let mut asset = icon(rec.descriptions[0]);
        let mut secondary = icon(rec.descriptions[1]);
        let package_portrait = db
            .riders
            .iter()
            .find(|r| r.key == rec.descriptions[0])
            .and_then(|r| r.content.as_ref())
            .and_then(|c| c.portrait.as_ref())
            .filter(|p| p.namespace() != ssx_content::BASE_NAMESPACE)
            .and_then(ssx_assets::content::textures::ui_path_of);
        // PORT(choice): a package's rider shows its one portrait (a package has no per-suit pictures, and no record
        // field names them yet); the disc composes the locked picture or the rider in its last suit (jacket + pants
        // pictures by the suit's look ids, 0x8248D2D0…0x8248D5D0).
        if let Some(path) = package_portrait {
            asset = path;
            secondary.clear();
        } else if let Some(r) = db.riders.iter().find(|r| r.key == rec.descriptions[0]) {
            if !rec.owned {
                asset = format!("{PORTRAIT_LOCKED}{}.dds", r.portrait);
            } else {
                let descs = match self.rider_suit(db, profile, r.key) {
                    Some((suit, 0)) => {
                        db.items.iter().find(|i| i.key == suit).map(|i| i.descriptions.clone()).unwrap_or_default()
                    }
                    Some((suit, _)) => {
                        profile.generated.get(&suit).map(|g| g.descriptions.to_vec()).unwrap_or_default()
                    }
                    None => Vec::new(),
                };
                let id =
                    |k: Option<&u32>| k.and_then(|k| db.descriptions.iter().find(|d| d.key == *k)).map_or(0, |d| d.id);
                asset = format!("{PORTRAIT_JACKET}{}_top{}.dds", r.portrait, id(descs.first()));
                secondary = format!("{PORTRAIT_PANTS}{}_bottom{}.dds", r.portrait, id(descs.get(1)));
            }
        }
        if empty {
            asset = ICON_NONE.into();
            secondary.clear();
        } else if asset.is_empty() {
            asset = ICON_MISSING.into();
            secondary.clear();
        }
        (asset, secondary)
    }

    pub fn ui_item(
        &self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        drop: Option<&DropInfo>,
        rec: &Record,
    ) -> UiItem {
        let empty = Self::is_empty_item(rec.kind, rec.key, rec.src);
        let mut u = UiItem { key: rec.key, src: rec.src, slot: rec.slot, rarity: rec.rarity, ..Default::default() };
        if rec.mystery {
            u.name = loc.text("TXT_MYSTERY_ITEM_NAME");
            u.description = loc.text("TXT_MYSTERY_ITEM_DESC");
        } else {
            u.name = rec.name.clone();
            u.description = self.perk_description(loc, rec);
            if matches!(rec.kind, 0 | 1) {
                u.perk = (3..6).rev().map(|i| rec.stats[i].0).find(|&t| t != -1);
            }
        }
        (u.asset, u.secondary) = self.record_images(db, profile, rec);
        u.cost = if rec.owned {
            ssx_assets::career::store::purchase::sell_price(rec.cost, self.data.tables.sell_percent)
        } else {
            rec.cost
        };
        u.sort = self.sort_value(db, profile, drop, rec);
        u.quality = self.record_score(db, rec);
        for (k, &(t, v)) in rec.stats[..3].iter().enumerate() {
            u.stats[k] = (t, i64::from(v));
        }
        let kind_ok = (0..KINDS as i64).contains(&rec.kind);
        let equipped = kind_ok && self.equipped[rec.kind as usize].contains(&(rec.key, rec.src));
        if rec.recommended {
            u.flags |= flag::RECOMMENDED;
        }
        let boost_blocked =
            drop.is_some_and(|d| rec.kind == 3 && !d.survive() && rec.stats[..3].iter().any(|s| s.0 == 0x20));
        let masked = rec.slot >= 0 && self.gear_mask & (1u64 << (rec.slot & 0x3F)) as u32 != 0;
        let level_ok = rec.kind == RIDER || self.level_limit == -1 || self.level_limit >= rec.level;
        let available = empty || (rec.owned && !masked && level_ok);
        if available && !boost_blocked {
            u.flags |= flag::AVAILABLE;
        }
        if rec.cost > 0 {
            if !rec.owned {
                u.flags |= flag::PURCHASEABLE;
            } else if !equipped {
                u.flags |= flag::SELLABLE;
            }
        }
        if rec.kind != 4 && rec.kind != 0 && !rec.mystery && !empty {
            u.flags |= flag::SHOW_STATS;
        }
        if rec.special {
            u.flags |= flag::SPECIAL;
        }
        if kind_ok && self.new_items[rec.kind as usize].contains(&(rec.key, rec.src)) {
            u.flags |= flag::NEW;
        }
        if empty {
            u.flags |= flag::EMPTY;
        }
        if rec.kind != 0 {
            u.flags |= flag::SHOW_LEVEL;
        }
        if rec.kind == RIDER {
            let (level, percent) = Self::rider_level(db, profile, rec.key);
            u.level = level + 1;
            u.level_progress = percent;
            if rec.owned {
                let stats = profile.riders.get(&rec.key).cloned().unwrap_or_default();
                if let Some((_, price)) = ssx_assets::career::profile::level_purchase_tables(
                    &stats,
                    &db.progression.level_thresholds,
                    &db.progression.level_prices,
                ) {
                    u.cost = price;
                    u.flags |= flag::LEVEL_PURCHASEABLE;
                    u.description = level_purchase_description(loc, &db.progression.level_slots, level);
                    return u;
                }
            }
            u.description =
                db.riders.iter().find(|r| r.key == rec.key).map(|r| loc.text(&r.description)).unwrap_or_default();
        } else {
            u.level = rec.level + 1;
        }
        u
    }

    pub(super) fn perk_description(&self, loc: &mut Localization, rec: &Record) -> String {
        if rec.kind == 4 {
            return String::new();
        }
        let Some(i) = (3..6).rev().find(|&i| rec.stats[i].0 != -1) else { return String::new() };
        let (t, v) = rec.stats[i];
        loc.format(&format!("TXT_PERK_DESC_{t}"), &[&v.to_string()])
    }
}

// PORT(choice): a package's added rider (pushed after the disc's riders, not in the `character` class's hash table)
// follows the class's riders in the packages' order; the console lists only the class's own riders.
fn riders_in_class_order(db: &CareerDb) -> Vec<&ssx_assets::career::Rider> {
    let mut riders: Vec<&ssx_assets::career::Rider> = db.riders.iter().collect();
    riders.sort_by_key(|r| db.rider_order.iter().position(|&k| k == r.key).unwrap_or(usize::MAX));
    riders
}

fn rider_shown(key: u32, listed: bool, drop: Option<&DropInfo>) -> bool {
    let forced = drop.and_then(|d| d.forced(RIDER));
    let mut shown = match forced {
        Some(f) => f == key,
        None => listed,
    };
    if listed && drop.is_some_and(|d| d.campaign) {
        shown = !drop.is_some_and(|d| d.rider_forced) || forced == Some(key);
    }
    shown
}

impl Inventory {
    pub fn fixed_shown(&self, db: &CareerDb, profile: &Profile, drop: Option<&DropInfo>, kind: i64) -> Vec<u32> {
        let owned = |k: u32| self.catalog.entries.get(&k).is_some_and(|e| profile.offered(k, e));
        let forced = drop.and_then(|d| d.forced(kind));
        if kind == RIDER {
            return riders_in_class_order(db)
                .into_iter()
                .filter(|r| rider_shown(r.key, r.default || owned(r.key), drop))
                .map(|r| r.key)
                .collect();
        }
        let level = Self::rider_level(db, profile, self.rider).0;
        db.items
            .iter()
            .filter(|i| i.kind == kind)
            .filter(|i| {
                let own = owned(i.key);
                let mut shown = i.default || own;
                if i.rider != 0 && self.rider != 0 {
                    shown &= i.rider == self.rider;
                }
                if !own {
                    shown &= level >= i.level;
                }
                match forced {
                    Some(f) => f == i.key,
                    None => shown,
                }
            })
            .map(|i| i.key)
            .collect()
    }

    pub fn generated_shown(&self, db: &CareerDb, profile: &Profile, kind: i64, ctx: &StoreContext) -> Vec<u32> {
        let _ = db;
        let mut out: Vec<u32> = profile
            .generated
            .values()
            .filter(|g| g.kind == kind && (g.charlock == 0 || g.charlock == self.rider))
            .map(|g| g.equip_id)
            .collect();
        if (0..KINDS as i64).contains(&kind) {
            out.extend(self.store.offers(&self.data, ctx, kind as usize).iter().map(|o| o.id));
        }
        out
    }

    pub fn build_lists(
        &mut self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        drop: Option<&DropInfo>,
        ctx: &StoreContext,
        kind: i64,
    ) {
        self.category_lists(ListInputs { db, profile, drop, ctx }, loc, kind, false);
    }

    pub fn refresh_lists(
        &mut self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        drop: Option<&DropInfo>,
        ctx: &StoreContext,
        kind: i64,
    ) {
        self.category_lists(ListInputs { db, profile, drop, ctx }, loc, kind, kind != RIDER);
    }

    pub fn put_bought_first(
        &mut self,
        db: &CareerDb,
        profile: &Profile,
        loc: &mut Localization,
        drop: Option<&DropInfo>,
        kind: i64,
        bought: (u32, u8),
    ) {
        if !(0..KINDS as i64).contains(&kind) {
            return;
        }
        let Some(rec) = self.record(db, profile, loc, bought.0, bought.1) else { return };
        let bit = |t: i64| if (0..32).contains(&t) { 1u32 << t } else { 0 };
        if (self.worn_gear | self.gear_mask) & bit(rec.slot) != 0 {
            return;
        }
        let item = self.ui_item(db, profile, loc, drop, &rec);
        self.owned_list.insert(0, item);
    }

    fn category_lists(&mut self, s: ListInputs, loc: &mut Localization, kind: i64, refresh: bool) {
        let ListInputs { db, profile, drop, ctx } = s;
        if !refresh {
            self.owned_list.clear();
            self.store_list.clear();
        }
        self.inventory_list.clear();
        self.store.clear_shown_special();
        if !refresh && let Some(k) = usize::try_from(kind).ok().filter(|&k| k < KINDS) {
            self.store.drop_expired_specials(k, self.now_ms);
        }
        let mut keys: Vec<(u32, u8)> = self.fixed_shown(db, profile, drop, kind).into_iter().map(|k| (k, 0)).collect();
        if kind != RIDER {
            keys.extend(self.generated_shown(db, profile, kind, ctx).into_iter().map(|k| (k, 1)));
        }
        let bit = |t: i64| if (0..32).contains(&t) { 1u32 << t } else { 0 };
        for (k, src) in keys {
            let Some(rec) = self.record(db, profile, loc, k, src) else { continue };
            if Self::is_empty_item(rec.kind, rec.key, rec.src) {
                continue;
            }
            let item = self.ui_item(db, profile, loc, drop, &rec);
            let worn = (self.worn_gear | self.gear_mask) & bit(rec.slot) != 0;
            let over_level = rec.kind != RIDER && self.level_limit != -1 && self.level_limit < rec.level;
            let equipped =
                (0..KINDS as i64).contains(&kind) && self.equipped[kind as usize].contains(&(rec.key, rec.src));
            if !refresh && !worn && !over_level {
                if !rec.owned {
                    let gear_ok = rec.kind != 2 || (ctx.gear_types | ctx.required_gear) & bit(rec.slot) != 0;
                    let boost_ok = rec.kind != 3 || item.sort >= 1;
                    if kind == RIDER {
                        self.owned_list.push(item.clone());
                    } else if gear_ok && boost_ok {
                        self.store_list.push(item.clone());
                    }
                } else if !equipped || kind == RIDER {
                    self.owned_list.push(item.clone());
                }
            }
            if rec.owned && kind != RIDER {
                let mut it = item;
                if equipped || worn {
                    it.flags &= !flag::AVAILABLE;
                }
                self.inventory_list.push(it);
            }
        }
        if kind != RIDER {
            let mut owned = std::mem::take(&mut self.owned_list);
            if refresh {
                self.reread(s, loc, kind, &mut owned, true);
            } else {
                self.order_list(db, profile, loc, drop, kind, &mut owned);
            }
            self.owned_list = owned;
            self.inventory_list.sort_by(super::order::by_value);
            if self.gear_by_perk && matches!(kind, 0 | 1) {
                super::order::group_by_perk(&mut self.inventory_list);
            }
            let with_empty = matches!(kind, 2..=4);
            self.owned_list.truncate(if with_empty { 6 } else { 7 });
            if with_empty && let Some(rec) = self.record(db, profile, loc, fnv1(EMPTY[kind as usize].as_bytes()), 0) {
                let e = self.ui_item(db, profile, loc, drop, &rec);
                self.owned_list.push(e.clone());
                self.inventory_list.push(e);
            }
            let mut store = std::mem::take(&mut self.store_list);
            if refresh {
                self.reread(s, loc, kind, &mut store, false);
            } else {
                self.order_list(db, profile, loc, drop, kind, &mut store);
            }
            self.store_list = store;
            self.build_store_front(s, loc, kind, refresh);
            if let Some(k) = usize::try_from(kind).ok().filter(|&k| k < KINDS)
                && let Some(front) = self.store_list.first().filter(|u| u.has(flag::SPECIAL))
            {
                self.store.show_special(k, front.key);
            }
            self.store_list.truncate(4);
            let equipped = self.equipped[kind as usize].clone();
            for it in &mut self.inventory_list {
                if equipped.contains(&(it.key, it.src)) {
                    it.flags |= flag::EQUIPPED;
                }
            }
        } else {
            self.owned_list.sort_by(super::order::by_value);
        }
        self.survival = self.survival_score(db, profile, drop);
        self.inventory_size = Self::inventory_size(db, profile);
    }

    fn reread(&self, s: ListInputs, loc: &mut Localization, kind: i64, list: &mut Vec<UiItem>, owned: bool) {
        let ListInputs { db, profile, drop, .. } = s;
        let old = std::mem::take(list);
        for u in old {
            let Some(rec) = self.record(db, profile, loc, u.key, u.src) else { continue };
            let keep = if owned { rec.owned && !Self::is_empty_item(kind, rec.key, rec.src) } else { !rec.owned };
            if keep {
                list.push(self.ui_item(db, profile, loc, drop, &rec));
            }
        }
    }

    pub fn seen(&mut self, kind: i64, entry: (u32, u8)) {
        if let Some(l) = usize::try_from(kind).ok().and_then(|k| self.new_items.get_mut(k)) {
            l.retain(|&e| e != entry);
        }
        if !(0..KINDS as i64).contains(&kind) {
            return;
        }
        for list in [&mut self.owned_list, &mut self.inventory_list] {
            if let Some(u) = list.iter_mut().find(|u| (u.key, u.src) == entry) {
                u.flags &= !flag::NEW;
            }
        }
    }

    pub fn inventory_size(db: &CareerDb, profile: &Profile) -> i32 {
        let rows = |n: usize| i64::from(u16::try_from(n % 0x1_0000).unwrap_or(0));
        let riders = i64::try_from(Self::rider_count(db, profile)).unwrap_or(i64::MAX);
        let n = rows(profile.owned_items.len()) - riders + rows(profile.generated.len());
        i32::try_from(n.max(0)).unwrap_or(i32::MAX)
    }

    pub fn rider_count(db: &CareerDb, profile: &Profile) -> usize {
        db.riders.iter().filter(|r| !r.locked || profile.owned_items.contains(&r.key)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::loc::{Language, Localization};

    fn rider(key: u32) -> ssx_assets::career::Rider {
        ssx_assets::career::Rider {
            key,
            name: String::new(),
            title: String::new(),
            display_name: String::new(),
            cost: 0,
            locked: false,
            default: true,
            score: 0,
            stat_bonuses: Vec::new(),
            portrait: String::new(),
            description: String::new(),
            round_icon: String::new(),
            icon: String::new(),
            content: None,
            game_object: 0,
        }
    }

    #[test]
    fn the_riders_follow_the_class_order() {
        let db = CareerDb {
            riders: [0xA, 0xB, 0xC, 0xD].map(rider).to_vec(),
            rider_order: vec![0xC, 0xA, 0xB],
            ..Default::default()
        };
        let keys: Vec<u32> = riders_in_class_order(&db).iter().map(|r| r.key).collect();
        assert_eq!(keys, [0xC, 0xA, 0xB, 0xD]);
    }

    #[test]
    fn the_rider_list_runs_from_the_highest_score() {
        let scored = |key: u32, score: i64| ssx_assets::career::Rider { score, ..rider(key) };
        let db = CareerDb {
            riders: vec![scored(0xA, 50), scored(0xB, 95), scored(0xC, 70), scored(0xD, 95), scored(0xE, 300)],
            rider_order: vec![0xD, 0xA, 0xB, 0xC, 0xE],
            ..Default::default()
        };
        let mut inv = Inventory::new(&db);
        let mut loc = Localization::empty(Language::English);
        inv.build_lists(&db, &Profile::default(), &mut loc, None, &StoreContext::default(), RIDER);
        let keys: Vec<u32> = inv.owned_list.iter().map(|u| u.key).collect();
        assert_eq!(keys, [0xE, 0xD, 0xB, 0xC, 0xA]);
        let scores: Vec<i64> = inv.owned_list.iter().map(|u| u.quality).collect();
        assert_eq!(scores, [100, 95, 95, 70, 50], "the score clamped to 0…100");
    }

    fn drop(campaign: bool, rider_forced: bool, forced_rider: u32) -> DropInfo {
        DropInfo {
            event_type: 0,
            difficulty: 0,
            required: Vec::new(),
            weights: Vec::new(),
            forced: vec![0, 0, 0, 0, 0, forced_rider],
            campaign,
            rider_forced,
        }
    }

    #[test]
    fn a_finished_chapters_drop_lists_every_rider() {
        let zoe = 0x405D_C1D5;
        let elise = 0x1234;
        assert!(rider_shown(elise, true, None));
        assert!(!rider_shown(elise, false, None), "neither default nor owned");
        assert!(rider_shown(elise, true, Some(&drop(false, false, 0))));
        assert!(!rider_shown(elise, true, Some(&drop(false, false, zoe))), "a forced rider outside the World Tour");
        assert!(rider_shown(zoe, false, Some(&drop(false, false, zoe))), "the forced rider, listed or not");
        assert!(!rider_shown(elise, true, Some(&drop(true, true, zoe))));
        assert!(rider_shown(zoe, true, Some(&drop(true, true, zoe))));
        assert!(rider_shown(elise, true, Some(&drop(true, false, zoe))));
        assert!(rider_shown(zoe, true, Some(&drop(true, false, zoe))));
        assert!(!rider_shown(elise, false, Some(&drop(true, false, zoe))));
    }

    #[test]
    fn a_mystery_entry_publishes_no_mystery_flag() {
        let db = CareerDb::default();
        let inv = Inventory::new(&db);
        let profile = Profile::default();
        let mut loc = Localization::empty(Language::English);
        let rec =
            Record { special: true, mystery: true, cost: 9_000, level: 3, rarity: 4, kind: 1, ..Default::default() };
        let u = inv.ui_item(&db, &profile, &mut loc, None, &rec);
        assert_eq!(u.asset, MYSTERY_ICON);
        assert!(!u.has(flag::MYSTERY));
        assert!(!u.has(flag::SHOW_STATS));
        assert_eq!(u.flags & (flag::SPECIAL | flag::PURCHASEABLE), flag::SPECIAL | flag::PURCHASEABLE);
        assert_eq!(u.rarity, 4);
    }

    fn suit(key: u32, quality: i64, perk: Option<i32>, package: bool) -> ssx_assets::career::Item {
        let mut attributes = vec![(-1, 0); 3];
        attributes.extend(perk.map(|t| (t, 10)));
        let content = package.then(|| ssx_assets::career::ItemContent {
            id: format!("pack:gear/suit{key}").parse().unwrap(),
            added: true,
            disc_attributes: None,
        });
        ssx_assets::career::Item {
            key,
            group: 0,
            title: String::new(),
            kind: 0,
            slot: -1,
            rider: 0,
            locked: false,
            default: false,
            level: 0,
            quality,
            cost: 100,
            attributes,
            unk_b6ef00c6: 0,
            descriptions: Vec::new(),
            content,
        }
    }

    #[test]
    fn the_gear_by_perk_switch_groups_suits_and_keeps_each_entrys_marks() {
        let db = CareerDb {
            items: vec![
                suit(1, 5, Some(9), false),
                suit(2, 4, None, false),
                suit(3, 3, Some(7), true),
                suit(4, 2, Some(9), false),
                suit(5, 1, Some(7), false),
                suit(6, 0, None, true),
            ],
            ..Default::default()
        };
        let profile = Profile::default();
        let list = |on: bool, refresh: bool| {
            let mut loc = Localization::empty(Language::English);
            let mut inv = Inventory::new(&db);
            inv.gear_by_perk = on;
            inv.equipped[0] = vec![(4, 0)];
            inv.new_items[0] = vec![(3, 0), (5, 0)];
            let ctx = inv.store_context(&db, &profile, None);
            inv.build_lists(&db, &profile, &mut loc, None, &ctx, 0);
            if refresh {
                inv.refresh_lists(&db, &profile, &mut loc, None, &ctx, 0);
            }
            inv
        };
        let keys = |inv: &Inventory| inv.inventory_list.iter().map(|u| u.key).collect::<Vec<_>>();
        let off = list(false, false);
        assert_eq!(keys(&off), [1, 2, 3, 4, 5, 6], "off: by value (the rarity here), the console's");
        let on = list(true, false);
        assert_eq!(keys(&on), [3, 5, 1, 4, 2, 6], "perk 7, perk 9, none; each by value; the package's 3 and 6 too");
        assert_eq!(keys(&list(true, true)), keys(&on), "the refresh after a purchase keeps the grouping");
        assert_eq!(on.inventory_list.iter().map(|u| u.perk).collect::<Vec<_>>()[..2], [Some(7), Some(7)]);
        for u in &on.inventory_list {
            let o = off.inventory_list.iter().find(|o| o.key == u.key).unwrap();
            assert_eq!(u.flags, o.flags, "suit {}: the same marks", u.key);
        }
        let flags = |inv: &Inventory, i: usize| inv.inventory_list[i].flags;
        assert!(flags(&on, 3) & flag::EQUIPPED != 0 && on.inventory_list[3].key == 4, "the equipped mark on suit 4");
        assert!(flags(&on, 0) & flag::NEW != 0 && flags(&on, 1) & flag::NEW != 0, "suits 3 and 5 new");
        let mut seen = on;
        seen.seen(0, (5, 0));
        assert_eq!(flags(&seen, 1) & flag::NEW, 0, "the highlight on suit 5 clears its own mark");
        assert!(flags(&seen, 0) & flag::NEW != 0, "suit 3 stays new");
    }
}
