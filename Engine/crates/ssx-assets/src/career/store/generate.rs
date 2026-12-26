use super::{
    KIND_BOOST, KIND_GEAR, KIND_GEOTAG, KIND_SUIT, Request, SLOT_ANY, SLOT_SUIT_BOTTOM, SLOT_SUIT_TOP, Store,
    StoreContext, StoreData, StoreDraws, StoreItem, fits_rider, stat_gear_type,
};
use crate::career::data::StoreTemplate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Roll<'a> {
    pub rarity: i64,
    pub stats: Option<&'a [(i64, u8)]>,
}

static ZERO_TEMPLATE: StoreTemplate = StoreTemplate {
    key: 0,
    title: String::new(),
    slot: 0,
    kind: 0,
    stats: Vec::new(),
    price_scale: 0.0,
    charlock_chance: 0,
    bonus_chance: 0,
    min_level: 0,
    max_level: 0,
    min_rarity: 0,
    max_rarity: 0,
    fixed_points: 0,
    bonus_stats: Vec::new(),
    descriptions: Vec::new(),
    members: Vec::new(),
};

#[derive(Clone, Copy, Debug)]
enum Rows<'g> {
    All,
    Design(Option<&'g [(i64, u8)]>),
}

struct Fill<'a> {
    req: &'a Request,
    t: &'a StoreTemplate,
    given: Option<([(i64, u8); 6], bool)>,
    now_ms: i64,
}

fn scale(value: i64, factor: f32) -> i64 {
    ((value as f32) * factor).floor() as i64
}

fn geotag_bounds(gcpc: u32, spread: i64) -> (i64, i64) {
    let (price, spread) = (gcpc as i32, spread as i32);
    let low = price.wrapping_sub(spread).max(0);
    let high = price.wrapping_add(spread).max(low);
    (i64::from(low), i64::from(high))
}

pub(super) fn template_fits(t: &StoreTemplate, slot: i64, level: i64, rarity: i64) -> bool {
    t.min_level <= level
        && level <= t.max_level
        && (slot == SLOT_ANY || t.slot == slot)
        && t.min_rarity <= rarity
        && rarity <= t.max_rarity
}

pub fn score(data: &StoreData, item: &StoreItem) -> i64 {
    let s = match item.kind {
        KIND_SUIT => data.tables.suit_score,
        KIND_GEOTAG => 5 * (item.level + 1) + item.rarity,
        _ => {
            let used: Vec<i64> = item.stats[..3].iter().filter(|s| s.0 != -1).map(|s| i64::from(s.1)).collect();
            if used.is_empty() {
                return 0;
            }
            (used.iter().sum::<i64>() as f32 / used.len() as f32).floor() as i64
        }
    };
    s.clamp(0, 100)
}

impl Store {
    fn choose_template<'d>(
        &mut self,
        data: &'d StoreData,
        ctx: &StoreContext,
        kind: i64,
        slot: i64,
        (level, rarity): (i64, i64),
        rows: Rows<'_>,
    ) -> Option<(u32, &'d StoreTemplate)> {
        let mut slot = slot;
        if kind == KIND_GEAR && slot == SLOT_ANY {
            let blocked = ctx.equipped_gear | ctx.unk_gear_mask;
            let have = ctx.gear_types | ctx.required_gear;
            let free: Vec<i64> = (0..15).filter(|&s| blocked & (1 << s) == 0 && have & (1 << s) != 0).collect();
            slot = free.get(self.rng.pick(free.len())).copied().unwrap_or(3);
        }
        let mut candidates: Vec<(u32, &StoreTemplate)> = Vec::new();
        for &key in data.group(kind) {
            let t = match (data.templates.get(&key), rows) {
                (Some(t), _) => t,
                (None, Rows::All) => &ZERO_TEMPLATE,
                // PORT(choice): a design (a package's run-time item or restock design, `made`) draws only the rows that
                // name a template: it is made from a template of its base's kind and takes that template's stats; the
                // console's search had no designs and drew every passing row, one whose key names no equipment
                // collection too (it then writes that key at 0x82520B84 and the generator makes the zero-template
                // record from the empty container 0x8313F3E0 gives it).
                (None, Rows::Design(_)) => continue,
            };
            let fits = template_fits(t, slot, level, rarity);
            let gear_ok = kind != KIND_BOOST
                || t.stats.iter().find_map(|&s| stat_gear_type(s)).is_none_or(|g| ctx.equipped_gear & (1 << g) != 0);
            let takes = match rows {
                Rows::Design(Some(g)) => super::made::given_stats(data, t, level, rarity, g).is_ok(),
                Rows::Design(None) | Rows::All => true,
            };
            if fits && gear_ok && takes {
                candidates.push((key, t));
            }
        }
        candidates.get(self.rng.pick(candidates.len())).copied()
    }

    fn choose_descriptions(&mut self, data: &StoreData, ctx: &StoreContext, t: &StoreTemplate, item: &mut StoreItem) {
        if !t.descriptions.is_empty() {
            for (i, &d) in t.descriptions.iter().take(2).enumerate() {
                item.descriptions[i] = d;
            }
            if let Some(rider) = data.description(item.descriptions[0]).map(|d| d.rider).filter(|&r| r != 0) {
                item.charlock = rider;
            }
            fits_rider(data, item, ctx.rider);
            return;
        }
        let (mut tops, mut bottoms) = (Vec::new(), Vec::new());
        for d in &data.descriptions {
            if (d.rider == item.charlock || d.rider == 0) && !d.excluded {
                if d.slot == item.slot {
                    tops.push(d.key);
                }
                if item.slot == SLOT_SUIT_TOP && d.slot == SLOT_SUIT_BOTTOM {
                    bottoms.push(d.key);
                }
            }
        }
        if !tops.is_empty() {
            item.descriptions[0] = tops[self.rng.pick(tops.len())];
        }
        if item.slot == SLOT_SUIT_TOP && !bottoms.is_empty() {
            if self.rng.below_i(100) < data.tables.suit_match_chance {
                let id = data.description(item.descriptions[0]).map(|d| d.id);
                if let Some(b) = bottoms.iter().find(|&&b| data.description(b).map(|d| d.id) == id) {
                    item.descriptions[1] = *b;
                }
            } else {
                item.descriptions[1] = bottoms[self.rng.range(0, bottoms.len() as i64 - 1) as usize];
            }
        }
    }

    pub fn generate(
        &mut self,
        data: &StoreData,
        ctx: &StoreContext,
        kind: usize,
        req: &Request,
        now_ms: i64,
    ) -> Option<u32> {
        let list = self.stock.get_mut(kind)?;
        let at = list.len();
        list.push(StoreItem { id: u32::MAX, wall_id: -1, ..Default::default() });
        let level = if req.level < 0 { ctx.level } else { req.level };
        let rarity = self.rarity(data, ctx, req);
        if let Some(record) = self.stock[kind].get_mut(at) {
            (record.level, record.rarity) = (level, rarity);
        }
        let Some((key, t)) = self.choose_template(data, ctx, kind as i64, req.slot, (level, rarity), Rows::All) else {
            // PORT(choice): a search that finds no row makes nothing: the record the push above stocked is taken out
            // again, the counter +0xE0 and the shown list stay as they were, the draws made before the search (the
            // rarity's at 0x825230E8, a gear request's slot pick at 0x825207D0) stay made. So every stock record has an
            // id and its template's values, the shown list names only those, and the save meets none of it (only the
            // purchase inserts a row, 0x825245E4). The console has no such path: the search 0x82520650 reads address 0
            // at 0x82520B60 (the empty candidate vector's begin pointer; unmapped, the image's first section starts at
            // 0x82000400, and nothing in the image handles the fault) with the record in the stock, its id the
            // constructor's −1 (0x8239F4E4) and its source 2 (0x8239F4F0), its level and rarity written, no id from
            // the counter (0x825231AC comes later) and no shown entry (0x82523FB8 comes later); kept, such a record
            // would reach the shown list as {−1, 2} by `Store_Refresh`'s count (0x8252435C reads +0x54 / +0x58 of a
            // stock record at the rider's level, 0x82524334, that passes the rider check 0x82521478).
            self.stock[kind].truncate(at);
            return None;
        };
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        let mut item = self.stock[kind].get_mut(at).map(std::mem::take).unwrap_or_default();
        (item.id, item.template) = (id, key);
        self.fill(data, ctx, Fill { req, t, given: None, now_ms }, &mut item);
        if kind as i64 == KIND_SUIT {
            item.level = 0;
        }
        if let Some(record) = self.stock[kind].get_mut(at) {
            *record = item;
        }
        self.offered[kind].push(id);
        Some(id)
    }

    fn rarity(&mut self, data: &StoreData, ctx: &StoreContext, req: &Request) -> i64 {
        let tb = &data.tables;
        let roll = self.rng.below_i(1000);
        let mut rarity = 0;
        let mut cum = 0;
        for (i, w) in tb.rarity_weights.iter().enumerate() {
            cum += w;
            if roll < cum {
                rarity = i as i64;
                break;
            }
        }
        // PORT(choice): a package's rarity floor raises the request's +0xC (`min_rarity`), which 0x82522FB8 already
        // applies after its draw, so the draw and every later one stay the game's; the console's requests carry a
        // normal offer's 0 or a special's `info` 0x48D83C1E = 4.
        rarity.max(req.min_rarity.max(ctx.rarity_floor))
    }

    pub(super) fn made_with(
        &mut self,
        data: &StoreData,
        ctx: &StoreContext,
        kind: usize,
        req: &Request,
        roll: Roll<'_>,
        now_ms: i64,
    ) -> Option<StoreItem> {
        let level = if req.level < 0 { ctx.level } else { req.level };
        let rows = Rows::Design(roll.stats);
        let (key, t) = self.choose_template(data, ctx, kind as i64, req.slot, (level, roll.rarity), rows)?;
        let given = match roll.stats {
            Some(g) => Some(super::made::given_stats(data, t, level, roll.rarity, g).ok()?),
            None => None,
        };
        let mut item = StoreItem { template: key, level, rarity: roll.rarity, wall_id: -1, ..Default::default() };
        self.fill(data, ctx, Fill { req, t, given, now_ms }, &mut item);
        if kind as i64 == KIND_SUIT {
            item.level = 0;
        }
        Some(item)
    }

    fn fill(&mut self, data: &StoreData, ctx: &StoreContext, f: Fill<'_>, item: &mut StoreItem) {
        let (tb, t, req, now_ms) = (&data.tables, f.t, f.req, f.now_ms);
        item.kind = t.kind;
        item.special = req.special;
        item.slot = t.slot;
        item.charlock = req.charlock;
        if req.charlock == 0 && self.rng.below_i(100) < t.charlock_chance && ctx.rider != 0 {
            item.charlock = ctx.rider;
        }
        item.mystery = req.special && self.rng.below_i(100) < tb.mystery_chance;
        let n = tb.durations.len();
        let d = if req.special { self.rng.pick(n) } else { n.saturating_sub(1) };
        item.duration_ms = tb.durations.get(d).copied().unwrap_or(0) * 60_000;
        item.expires_ms = now_ms + item.duration_ms;
        let li = (item.level.max(0) as usize).min(tb.stat_points.len().saturating_sub(1));
        let (min, max) = tb.stat_points.get(li).copied().unwrap_or((0, 0));
        let (mut lo, mut hi) = (min, min);
        for (i, &b) in tb.rarity_bands.iter().enumerate().take(5) {
            let part = b * (max - min + 1) / 100;
            hi += part;
            if i as i64 == item.rarity {
                break;
            }
            lo += part;
        }
        let lo = lo.max(min).min(max);
        let hi = hi.max(lo).min(max);
        let fixed = t.fixed_points > 0;
        let mut points = if fixed { t.fixed_points } else { self.rng.range(lo, hi) };
        let n = t.stats.len().min(6);
        item.stats = [(-1, 0); 6];
        for (i, &s) in t.stats.iter().take(6).enumerate() {
            item.stats[i] = (s, 0);
        }
        let cap = tb.stat_cap.min(100);
        if n >= 1 {
            let fav = self.rng.below_i(n as i64 + 1) as usize;
            let bump = if fav != n { 5 } else { 0 };
            let per = (100 / n as i64 - bump).max(0);
            let mut w: Vec<i64> = (0..n).map(|i| if i == fav { per + n as i64 * bump } else { per }).collect();
            let total: i64 = w.iter().sum();
            if total < 100 {
                w[fav.min(n - 1)] += 100 - total;
            }
            if !fixed {
                points = n as i64 * points / 3;
            }
            let mut range = 99;
            let mut full = 0;
            while points > 0 && full < n {
                full = 0;
                let r = if range > 0 { self.rng.below_i(range + 1) } else { 0 };
                let mut acc = 0;
                for (wi, stat) in w.iter_mut().zip(item.stats.iter_mut()) {
                    acc += *wi;
                    if i64::from(stat.1) < cap {
                        if r < acc {
                            stat.1 += 1;
                            points -= 1;
                            if i64::from(stat.1) >= cap {
                                range = (range - *wi).max(0);
                                *wi = 0;
                            }
                            break;
                        }
                    } else {
                        full += 1;
                    }
                }
            }
        }
        let mut bonus = false;
        if item.rarity >= tb.bonus_min_rarity && self.rng.below_i(100) < t.bonus_chance {
            if !t.bonus_stats.is_empty() {
                item.stats[5].0 = t.bonus_stats[self.rng.pick(t.bonus_stats.len())];
            }
            if item.stats[5].0 != -1 {
                let (bmin, bmax) = tb.bonus_points.get(li).copied().unwrap_or((0, 0));
                item.stats[5].1 = self.rng.range(bmin, bmax) as u8;
                bonus = item.stats[5].1 != 0;
                if !bonus {
                    item.stats[5].0 = -1;
                }
            }
        }
        if let Some(given) = f.given {
            (item.stats, bonus) = given;
        }
        let sc = score(data, item);
        if item.kind < 5 {
            self.choose_descriptions(data, ctx, t, item);
        }
        item.cost = self.price(data, ctx, item, t, (sc, li), bonus);
        for (i, &c) in tb.name_variants.iter().enumerate() {
            item.name_format[i] = self.rng.pick(c.max(0) as usize) as i64;
        }
    }

    fn price(
        &mut self,
        data: &StoreData,
        ctx: &StoreContext,
        item: &StoreItem,
        t: &StoreTemplate,
        (score, level_index): (i64, usize),
        bonus: bool,
    ) -> i64 {
        let tb = &data.tables;
        let n = tb.prices.len().max(1) as i64;
        let idx = (n * score / 100).min(n - 1);
        let lo_pct = (100 / n) * idx;
        let hi_pct = ((idx + 1) * (100 / n)).min(100);
        let (pmin, pmax) = tb.prices.get(idx as usize).copied().unwrap_or((0, 0));
        let base = (pmax - pmin) * (score - lo_pct) / (hi_pct - lo_pct).max(1) + pmin;
        let si = if item.kind == KIND_SUIT { 5 } else { level_index };
        let spread = tb.price_spread.get(si.min(tb.price_spread.len().saturating_sub(1))).copied().unwrap_or(0);
        let configured = ctx.geotags.as_ref().filter(|_| item.kind == KIND_GEOTAG);
        let (lo, hi) = match configured.and_then(|prices| prices.price(item.level, item.rarity)) {
            Some(gcpc) => geotag_bounds(gcpc, spread),
            // PORT(choice): a geotag offer whose level or rarity the configuration's table does not have is priced as
            // without a configuration (the bucket's clamps, 0x82523C6C…0x82523CB0): the table is the service's answer,
            // kept when it covers every rider level (`Config::accept` in ssx-ui), and an offer's rarity can pass its
            // qualities. The console indexed the table with no bound and took whatever word lay past its end
            // (0x824408F0…0x8244090C).
            None => {
                let lo = (base - spread).max(pmin).min(pmax);
                (lo, (base + spread).max(lo).min(pmax))
            }
        };
        let mut price = self.rng.range(lo, hi).max(100);
        if item.kind != KIND_GEOTAG {
            price = scale(price, t.price_scale);
            if item.kind != KIND_SUIT {
                price = scale(price, tb.rarity_price.get(item.rarity as usize).copied().unwrap_or(0.0));
            }
            if bonus {
                price = scale(price, tb.bonus_price);
            }
        }
        (price / 100 * 100).max(100)
    }
}

#[cfg(test)]
mod geotag_tests;
#[cfg(test)]
mod tests;
