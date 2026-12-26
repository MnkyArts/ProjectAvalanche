use ssx_assets::career::geotags::STAT_GEOCACHE_TOTAL_EARNINGS;
use ssx_ridernet_proto::geocache::{GeoCacheData, GeoCacheType, GeoCacheUpdates};

use super::value::Mode;
use super::{
    GeoCache, MAX_ACTIVE, Notice, Parts, STAT_COLLECTED_BY_OTHER_EARNINGS, STAT_EXPIRY_EARNINGS, STAT_NUM_SURVIVED,
    STAT_PLACEMENT_EARNINGS, clock, keeps, ui,
};

fn earnings(sum: u32) -> String {
    format!("${}", sum as i32)
}

impl GeoCache {
    pub(super) fn updates(&mut self, p: &mut Parts<'_>, u: GeoCacheUpdates) {
        self.tomb_check = u
            .tombstones
            .iter()
            .filter(|r| r.group.kind == GeoCacheType::Tombstone && r.group.option_1 != 0)
            .map(|r| (r.id, r.group.option_1))
            .collect();
        let config = self.config.as_ref();
        let kept = |list: Vec<GeoCacheData>| -> Vec<GeoCacheData> {
            list.into_iter().filter(|r| keeps(config, &r.group)).collect()
        };
        let (expired, collected, active) = (kept(u.expired), kept(u.collected), kept(u.active));
        let owner_value = |r: &GeoCacheData| config.and_then(|c| c.value(Mode::Owner, r, 0)).unwrap_or(0);
        let expired_sum = expired.iter().map(owner_value).fold(0u32, u32::wrapping_add);
        p.profile.add_persistent_stat(STAT_NUM_SURVIVED, expired.len() as u32);
        p.values.set_int(ui::NUM_SURVIVED, expired.len() as i32);
        if !expired.is_empty() {
            p.values.set_str(ui::SURVIVED_EARNINGS, earnings(expired_sum));
            self.notices.push(Notice::Expired { count: expired.len(), sum: expired_sum });
        }
        let collected_sum = collected.iter().map(owner_value).fold(0u32, u32::wrapping_add);
        if let Some(first) = collected.first() {
            let collector = first.collector_name.as_ref().map_or_else(String::new, |n| n.as_str().to_owned());
            let collector_id = first.collector.map_or(0, ssx_ridernet_proto::EntityId::get);
            p.values.set_str(ui::COLLECTED_BY, collector.clone());
            p.values.set_int(ui::NUM_COLLECTED, collected.len() as i32);
            p.values.set_str(ui::COLLECTED_EARNINGS, earnings(collected_sum));
            let (count, sum) = (collected.len(), collected_sum);
            self.notices.push(Notice::CollectedByOthers { count, sum, collector, collector_id });
        } else {
            p.values.set_int(ui::NUM_COLLECTED, 0);
        }
        let total = collected_sum.wrapping_add(expired_sum);
        if total.cast_signed() > 0 {
            p.profile.add_persistent_stat(STAT_GEOCACHE_TOTAL_EARNINGS, total);
            p.profile.add_persistent_stat(STAT_PLACEMENT_EARNINGS, total);
            p.profile.add_persistent_stat(STAT_COLLECTED_BY_OTHER_EARNINGS, collected_sum);
            p.profile.add_persistent_stat(STAT_EXPIRY_EARNINGS, expired_sum);
        }
        let lifetime_s = |r: &GeoCacheData| {
            let ms = match r.group.kind {
                GeoCacheType::Sponsored => config
                    .and_then(|c| c.raw.sponsors.iter().find(|s| s.id == r.group.option_1))
                    .map_or(0, |s| s.lifetime_ms),
                kind => config.map_or(0, |c| c.lifetime_ms(kind)),
            };
            (ms / 1000) as i64
        };
        let mut greatest = 0i64;
        for r in &active {
            let left = lifetime_s(r).wrapping_sub(r.age_s);
            if r.age_s > greatest && left != 0 {
                greatest = r.age_s;
                self.time_left = left;
            }
        }
        if greatest != 0 && self.time_left > 0 {
            if self.timer.is_none() {
                self.timer = Some(self.clock);
            }
            p.values.set_str(ui::TIME_REMAINING, clock::countdown(self.time_left));
        }
        let answered = active.len();
        let room = MAX_ACTIVE.saturating_sub(self.active.len());
        self.active.extend(active.into_iter().take(room));
        p.values.set_int(ui::ACTIVE_NUMBER, self.active.len() as i32);
        self.items = u.items;
        self.updated = true;
        self.notes.push(format!(
            "geocache: updates: {} collected by others ({collected_sum}), {} expired ({expired_sum}), {answered} \
             active, {} in the list",
            collected.len(),
            expired.len(),
            self.active.len()
        ));
    }
}
