use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ssx_assets::career::profile::{BadgeText, Profile, Rules};
use ssx_formats::save::chunks::StatRecord;
use ssx_lua::game::objectives::StatValue;
use ssx_physics::stats::{PERSISTENT, Record, StatsStore};

use super::GameUi;
use super::fe::FrontEnd;

fn word(v: StatValue) -> (u32, u32) {
    match v {
        StatValue::Int(i) => (i, 0),
        StatValue::Float(f) => (f.to_bits(), 1),
    }
}

fn value(word: u32, kind: u32) -> StatValue {
    if kind == 1 { StatValue::Float(f32::from_bits(word)) } else { StatValue::Int(word) }
}

pub fn register(profile: &mut Profile, executable: ssx_physics::executable::Executable) {
    for (&key, r) in &StatsStore::registered(executable).maps[PERSISTENT] {
        let (v, kind) = word(r.value);
        let (initial, _) = word(r.initial);
        profile.stats.records.entry(key).or_insert(StatRecord {
            key,
            value: v,
            key_again: key,
            scope: 2,
            kind,
            initial,
        });
    }
}

pub fn into_session(store: &mut StatsStore, profile: &Profile, names: &BTreeMap<u32, String>) {
    for r in profile.persistent_records() {
        let rec = Record { value: value(r.value, r.kind), initial: value(r.initial, r.kind) };
        store.maps[PERSISTENT].insert(r.key, rec);
        if let Some(n) = names.get(&r.key) {
            store.names.entry(r.key).or_insert_with(|| n.clone());
        }
    }
    for (&k, &w) in &profile.stats.awards {
        store.awards[2].insert(k, (w >> 24) as u8);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Held {
    value: u32,
    kind: u32,
    initial: u32,
}

impl Held {
    fn of(r: &Record) -> Self {
        let (value, kind) = word(r.value);
        Held { value, kind, initial: word(r.initial).0 }
    }

    fn saved(r: &StatRecord) -> Self {
        Held { value: r.value, kind: r.kind, initial: r.initial }
    }

    fn stat(self, key: u32) -> StatRecord {
        StatRecord { key, value: self.value, key_again: key, scope: 2, kind: self.kind, initial: self.initial }
    }

    fn record(self) -> Record {
        Record { value: value(self.value, self.kind), initial: value(self.initial, self.kind) }
    }

    fn add_over(self, base: Option<Held>) -> Option<u32> {
        let b = base.unwrap_or(Held { value: 0, kind: 0, initial: 0 });
        (self.kind == 0 && b.kind == 0).then(|| self.value.checked_sub(b.value)).flatten()
    }
}

// PORT(choice): the port's front end and ride keep a store each (the level's simulation runs on its own store); the
// link is the port's mechanics to make them act as the console's single store, written in place by both.
#[derive(Clone, Debug, Default)]
pub struct StatsLink {
    modelled: Arc<BTreeMap<u32, String>>,
    agreed: BTreeMap<u32, Held>,
    medals: BTreeMap<u32, [u32; 3]>,
    movies: BTreeSet<String>,
    tricks: BTreeMap<Arc<str>, [u32; 3]>,
    badge_awards: u32,
    badges_taken: u64,
    achievements_taken: u64,
}

impl StatsLink {
    pub fn begin(store: &mut StatsStore, profile: &mut Profile, modelled: Arc<BTreeMap<u32, String>>) -> Self {
        into_session(store, profile, &modelled);
        profile.stats.writeable = store.writeable;
        StatsLink {
            modelled,
            agreed: store.maps[PERSISTENT].iter().map(|(&k, r)| (k, Held::of(r))).collect(),
            medals: profile.medals.clone(),
            movies: profile.movies.clone(),
            tricks: store.added_tricks.clone(),
            badge_awards: store.badge_awards,
            badges_taken: store.badge_log.end(),
            achievements_taken: store.achievement_log.end(),
        }
    }

    pub fn take_badge_awards(&mut self, store: &StatsStore) -> u32 {
        let new = store.badge_awards.wrapping_sub(self.badge_awards);
        self.badge_awards = store.badge_awards;
        new
    }

    pub fn exchange<'a>(
        &mut self,
        store: &mut StatsStore,
        profile: &mut Profile,
        rules: &'a Rules,
    ) -> Vec<&'a BadgeText> {
        profile.stats.writeable = store.writeable;
        self.push(store, profile);
        self.take(store, profile, rules)
    }

    pub fn push(&mut self, store: &mut StatsStore, profile: &mut Profile) {
        let changed: Vec<(u32, Held)> = (profile.stats.records.iter())
            .map(|(&k, r)| (k, Held::saved(r)))
            .filter(|(k, h)| self.agreed.get(k) != Some(h))
            .collect();
        for (key, held) in changed {
            let base = self.agreed.get(&key).copied();
            if !store.writeable {
                match base {
                    Some(b) => _ = profile.stats.records.insert(key, b.stat(key)),
                    None => _ = profile.stats.records.remove(&key),
                }
                continue;
            }
            match held.add_over(base) {
                Some(n) => store.add_int_key(key, PERSISTENT, n, true),
                None => _ = store.maps[PERSISTENT].insert(key, held.record()),
            }
            let now = store.maps[PERSISTENT].get(&key).map_or(held, Held::of);
            self.agreed.insert(key, now);
            profile.stats.records.insert(key, now.stat(key));
        }
        if store.writeable && (profile.medals != self.medals || profile.movies != self.movies) {
            for r in profile.persistent_records().iter().filter(|r| self.modelled.contains_key(&r.key)) {
                let held = Held::saved(r);
                if self.agreed.insert(r.key, held) != Some(held) {
                    store.maps[PERSISTENT].insert(r.key, held.record());
                }
            }
            self.medals = profile.medals.clone();
            self.movies = profile.movies.clone();
        }
    }

    pub fn take<'a>(&mut self, store: &StatsStore, profile: &mut Profile, rules: &'a Rules) -> Vec<&'a BadgeText> {
        for (&key, r) in &store.maps[PERSISTENT] {
            let now = Held::of(r);
            if self.agreed.get(&key) == Some(&now) {
                continue;
            }
            let base = self.agreed.insert(key, now);
            if self.modelled.contains_key(&key) {
                continue;
            }
            let held = match profile.stats.records.get(&key).map(Held::saved) {
                Some(p) if Some(p) != base => match p.add_over(base) {
                    Some(n) if now.kind == 0 => Held { value: now.value.saturating_add(n), ..now },
                    _ => p,
                },
                _ => now,
            };
            profile.stats.records.insert(key, held.stat(key));
        }
        take_added_tricks(profile, store, &mut self.tricks);
        let mut new = Vec::new();
        for k in store.badge_log.since(self.badges_taken) {
            if let Some(b) = rules.badge_texts.get(&k)
                && profile.award_badge(k)
            {
                new.push(b);
            }
        }
        self.badges_taken = store.badge_log.end();
        new
    }
}

pub fn results_into_session(
    link: &mut StatsLink,
    store: &mut StatsStore,
    profile: &mut Profile,
    results: &ssx_physics::stats::CareerResultsStats,
) {
    link.push(store, profile);
    store.career_results(results);
}

pub fn level_exchange(ui: &mut GameUi, store: &mut StatsStore) -> Vec<BadgeText> {
    let Some(fe) = ui.fe.as_mut() else { return Vec::new() };
    let Some(link) = fe.ride_stats.as_mut() else { return Vec::new() };
    let new = link.exchange(store, &mut fe.profile, &fe.rules).into_iter().cloned().collect();
    announce(ui, new, store)
}

pub fn level_take(ui: &mut GameUi, store: &StatsStore) -> Vec<BadgeText> {
    let Some(fe) = ui.fe.as_mut() else { return Vec::new() };
    let Some(link) = fe.ride_stats.as_mut() else { return Vec::new() };
    let new = link.take(store, &mut fe.profile, &fe.rules).into_iter().cloned().collect();
    announce(ui, new, store)
}

fn announce(ui: &mut GameUi, new: Vec<BadgeText>, store: &StatsStore) -> Vec<BadgeText> {
    let controller = ui.values.int(crate::game::fe::pads::USER_CONTROLLER_ID);
    let signin = crate::game::signin::status::xam_state(ui.ridernet.get().link());
    if let Some(fe) = ui.fe.as_mut() {
        if let Some(link) = fe.ride_stats.as_mut() {
            fe.badge_awards = fe.badge_awards.wrapping_add_unsigned(link.take_badge_awards(store));
            let log = &store.achievement_log;
            let from = link.achievements_taken;
            link.achievements_taken =
                crate::game::achievements::take_calls(&mut fe.achievements, log, from, controller, signin);
        }
        for b in &new {
            crate::game::fe::notify::post_badge(fe, &mut ui.loc, b);
        }
        fe.badge_progress.extend(store.badge_progress.iter().map(|(&k, &v)| (k, v)));
    }
    new
}

pub fn level_end(fe: &mut FrontEnd) {
    fe.ride_stats = None;
    fe.profile.stats.writeable = true;
}

pub const ADDED_TRICK_FIELDS: [&str; 3] = ["performed", "uber_performed", "super_uber_performed"];

fn take_added_tricks(profile: &mut Profile, store: &StatsStore, taken: &mut BTreeMap<Arc<str>, [u32; 3]>) {
    for (key, counts) in &store.added_tricks {
        let before = taken.insert(key.clone(), *counts).unwrap_or_default();
        let Ok(id) = key.parse::<ssx_content::ContentId>() else { continue };
        let gained = std::array::from_fn::<u32, 3, _>(|i| counts[i].saturating_sub(before[i]));
        for (field, &n) in ADDED_TRICK_FIELDS.iter().zip(&gained).filter(|(_, n)| **n > 0) {
            let had = profile.mod_state.int(&id, field).unwrap_or(0);
            let value = ssx_content::profile_state::StateValue::Int(had.saturating_add(i64::from(n)));
            profile.mod_state.set(&id, field, value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx_physics::executable::Executable;

    #[test]
    fn the_registration_keeps_a_loaded_profiles_values() {
        let mut p = Profile::new();
        let air = ssx_formats::attrib::fnv1(b"NumAirTime");
        let grind = ssx_formats::attrib::fnv1(b"TrickNumPerformed_Grind_1");
        let rider = ssx_formats::attrib::fnv1(b"TrickSignaturePerformed_Zoe");
        let saved = StatRecord { key: air, value: 12.5f32.to_bits(), key_again: air, scope: 2, kind: 1, initial: 0 };
        p.stats.records.insert(air, saved);
        p.stats
            .records
            .insert(rider, StatRecord { key: rider, value: 3, key_again: rider, scope: 2, kind: 0, initial: 0 });
        register(&mut p, Executable::DISC);
        assert_eq!(p.stats.records[&air], saved, "the saved value wins");
        assert_eq!(p.stats.records[&rider].value, 3);
        assert_eq!(p.stats.records[&grind].value, 0, "a stat the save did not hold joins at 0");
        let n = p.stats.records.len();
        register(&mut p, Executable::DISC);
        assert_eq!(p.stats.records.len(), n);
    }

    #[test]
    fn a_new_profile_saves_the_163_registered_records() {
        let mut p = Profile::new();
        register(&mut p, Executable::DISC);
        let records = p.persistent_records();
        assert_eq!(records.len(), 163);
        assert_eq!(records.iter().filter(|r| r.kind == 1).count(), 19);
        assert!(records.iter().all(|r| r.value == 0 && r.initial == 0 && r.scope == 2 && r.key_again == r.key));
        assert!(records.windows(2).all(|w| w[0].key < w[1].key), "ascending keys");
        let chunk = ssx_formats::save::chunks::StatsChunk { awards: Vec::new(), persistent: records };
        assert_eq!(chunk.write().len(), 3_920);
        for name in ["NumEarningsFromGlobalEvents", "TrickNumSuperUberPerformed_None", "GeoCacheNumCollectedFromFriend"]
        {
            assert!(p.stats.records.contains_key(&key(name)), "{name}");
        }
    }

    #[test]
    fn a_3_02_profile_saves_the_game_update_time_stamp() {
        let stamp = key("GameUpdateTimeStamp");
        assert_eq!(stamp, 0xABEB_316C);
        for (exe, n) in
            [(Executable::DISC, 163), (Executable::TITLE_UPDATE_1_02, 163), (Executable::TITLE_UPDATE_3_02, 164)]
        {
            let mut p = Profile::new();
            register(&mut p, exe);
            let records = p.persistent_records();
            assert_eq!(records.len(), n, "{exe:?}");
            assert_eq!(p.stats.records.contains_key(&stamp), n == 164, "{exe:?}");
            let chunk = ssx_formats::save::chunks::StatsChunk { awards: Vec::new(), persistent: records };
            assert_eq!(chunk.write().len(), 8 + n * 24, "{exe:?}");
        }
        let mut p = Profile::new();
        register(&mut p, Executable::TITLE_UPDATE_3_02);
        let r = p.stats.records[&stamp];
        assert_eq!((r.value, r.initial, r.scope, r.kind, r.key_again), (0, 0, 2, 0, stamp));
    }

    #[test]
    fn saves_cross_between_the_disc_and_3_02_by_key() {
        let stamp = key("GameUpdateTimeStamp");
        let funds = key("CurrentFunds");
        let mut disc = Profile::new();
        register(&mut disc, Executable::DISC);
        disc.stats.records.get_mut(&funds).unwrap().value = 900;
        let mut under_302 = disc.clone();
        register(&mut under_302, Executable::TITLE_UPDATE_3_02);
        assert_eq!(under_302.stats.records[&funds].value, 900);
        assert_eq!(under_302.stats.records[&stamp].value, 0);
        under_302.stats.records.get_mut(&stamp).unwrap().value = 7;
        let mut back = under_302.clone();
        register(&mut back, Executable::DISC);
        assert_eq!(back.stats.records[&stamp].value, 7, "the disc keeps 3.02's record");
        assert_eq!(back.persistent_records().len(), 164);
    }

    fn key(name: &str) -> u32 {
        ssx_formats::attrib::fnv1(name.as_bytes())
    }

    #[test]
    fn a_ride_stat_and_badge_reach_the_profile_and_come_back() {
        let mut p = Profile::new();
        register(&mut p, Executable::DISC);
        let n = p.stats.records.len();
        assert!(n > 40, "the registered persistent stats ({n})");
        let mut rules = Rules::default();
        let badge = key("Badge_1");
        rules.badge_texts.insert(badge, BadgeText { name: "Badge_1".into(), ..Default::default() });
        let none = Arc::new(BTreeMap::new());
        let mut store = StatsStore::default();
        store.badge_definitions = Arc::new([badge].into());
        let mut link = StatsLink::begin(&mut store, &mut p, none.clone());
        store.add_int_key(key("NumWipeouts"), PERSISTENT, 3, false);
        store.award_badge("Badge_1");
        store.award_badge("Undefined");
        let new = link.take(&store, &mut p, &rules);
        assert_eq!(new.len(), 1);
        assert_eq!(p.recent_badges, vec![badge]);
        assert_eq!(p.stats.awards.get(&badge), Some(&(1 << 24)));
        assert_eq!(p.stats.records[&key("NumWipeouts")].value, 3);
        assert_eq!(link.take_badge_awards(&store), 2, "both `DO_AwardBadge` calls, the undefined one too (0x824889C0)");
        assert_eq!(link.take_badge_awards(&store), 0, "taken");
        let mut again = StatsStore::default();
        let mut link = StatsLink::begin(&mut again, &mut p, none);
        assert!(again.awarded(badge, 2));
        assert!(link.take(&again, &mut p, &rules).is_empty());
        assert_eq!(p.stats.records.len(), n);
    }

    #[test]
    fn the_badges_of_one_frame_keep_their_order() {
        let mut p = Profile::new();
        let mut rules = Rules::default();
        let names = ["Badge_z", "TrackBonus_4", "Badge_a"];
        for n in names {
            rules.badge_texts.insert(key(n), BadgeText { name: n.into(), ..Default::default() });
        }
        let defs = names.iter().map(|n| key(n)).collect();
        let mut store = StatsStore::default();
        store.badge_definitions = Arc::new(defs);
        let mut link = StatsLink::begin(&mut store, &mut p, Arc::new(BTreeMap::new()));
        for n in names {
            store.award_badge(n);
        }
        let new: Vec<&str> = link.take(&store, &mut p, &rules).iter().map(|b| b.name.as_str()).collect();
        assert_eq!(new, names);
        assert_eq!(p.recent_badges, names.iter().rev().map(|n| key(n)).collect::<Vec<_>>(), "newest first");
        assert!(link.take(&store, &mut p, &rules).is_empty(), "taken once");
    }

    #[test]
    fn the_profiles_writes_in_a_level_reach_the_store_and_survive_the_take() {
        let (rules, none) = (Rules::default(), Arc::new(BTreeMap::new()));
        let mut p = Profile::new();
        register(&mut p, Executable::DISC);
        let mut store = StatsStore::default();
        let mut link = StatsLink::begin(&mut store, &mut p, none);
        let funds = |p: &Profile| p.persistent_stat("CurrentFunds");
        let (had, store_had) = (funds(&p), store.value("CurrentFunds", PERSISTENT));
        assert_eq!(store_had, Some(StatValue::Int(had)));
        p.add_credits(1000, false);
        let added = funds(&p) - had;
        assert_eq!(added, 5500);
        store.add_int_key(key("NumWipeouts"), PERSISTENT, 2, false);
        link.take(&store, &mut p, &rules);
        assert_eq!((funds(&p), p.persistent_stat("NumWipeouts")), (had + added, 2));
        store.add_int_key(key("CurrentFunds"), PERSISTENT, 7, false);
        link.take(&store, &mut p, &rules);
        assert_eq!(funds(&p), had + added + 7);
        link.exchange(&mut store, &mut p, &rules);
        assert_eq!(store.value("CurrentFunds", PERSISTENT), Some(StatValue::Int(had + added + 7)));
        assert_eq!(funds(&p), had + added + 7);
        let (q, s) = (p.clone(), store.maps[PERSISTENT].clone());
        link.exchange(&mut store, &mut p, &rules);
        assert_eq!((p, store.maps[PERSISTENT].clone()), (q, s));
    }

    #[test]
    fn a_store_that_is_not_writeable_takes_no_write_of_the_profile() {
        use ssx_assets::career::profile::{EventOutcome, EventRule};
        use ssx_assets::career::save::medal_stat_name;
        let drop = key("exp_drop");
        let mut rules = Rules { explore_rewards: vec![[5000, 10000, 20000, 2500]], ..Default::default() };
        rules.events.insert(
            drop,
            EventRule {
                key: drop,
                name: "exp_drop".into(),
                drop_type: ssx_assets::career::data::DropType::Explore,
                event_type: 0,
                reward: 0,
                places: None,
                goal: None,
                cost: 0,
                peak: 0,
                range: 0,
                ghost_drop: false,
                deadly_descent: false,
                rivals: Vec::new(),
            },
        );
        let modelled: BTreeMap<u32, String> =
            (0..3).map(|m| (key(&medal_stat_name(m, drop)), medal_stat_name(m, drop))).collect();
        let mut p = Profile::new();
        register(&mut p, Executable::DISC);
        let mut store = StatsStore::default();
        let mut link = StatsLink::begin(&mut store, &mut p, Arc::new(modelled));
        let had = p.persistent_stat("CurrentFunds");
        store.writeable = false;
        p.add_persistent_stat("CurrentFunds", 5);
        link.exchange(&mut store, &mut p, &rules);
        assert!(!p.stats.writeable);
        assert_eq!(p.persistent_stat("CurrentFunds"), had);
        let won = EventOutcome { event: drop, value: 9, leaderboard: vec![5, 3, 1], ..Default::default() };
        let report = p.apply_result(&rules, &won);
        assert_eq!(report.reward, 20000);
        assert_eq!(p.credits(), 4500 + report.total);
        assert!(p.medals.is_empty());
        link.exchange(&mut store, &mut p, &rules);
        assert_eq!(p.persistent_stat("CurrentFunds"), had);
        assert_eq!(store.value(&medal_stat_name(2, drop), PERSISTENT), None);
        store.writeable = true;
        link.exchange(&mut store, &mut p, &rules);
        p.apply_result(&rules, &won);
        link.exchange(&mut store, &mut p, &rules);
        assert_eq!(p.medals[&drop], [1, 1, 1]);
        assert_eq!(store.value(&medal_stat_name(2, drop), PERSISTENT), Some(StatValue::Int(1)));
    }

    #[test]
    fn the_griff_stats_are_the_badges_location_unique_stats() {
        use ssx_assets::career::profile::{EventOutcome, EventRule, GRIFF};
        use ssx_lua::game::objectives::{Name, StatKey};
        let none = Arc::new(BTreeMap::new());
        let drop = key("chapter_9_drop_gen_2");
        let mut rules = Rules::default();
        rules.rider_names.insert(key("mac"), "Mac".into());
        rules.events.insert(
            drop,
            EventRule {
                key: drop,
                name: "chapter_9_drop_gen_2".into(),
                drop_type: ssx_assets::career::data::DropType::Campaign,
                event_type: 3,
                reward: 26000,
                places: None,
                goal: None,
                cost: 0,
                peak: key("africa_peak_3"),
                range: key("africa"),
                ghost_drop: false,
                deadly_descent: false,
                rivals: vec![GRIFF],
            },
        );
        let mut p = Profile::new();
        register(&mut p, Executable::DISC);
        let mut store = StatsStore::default();
        let mut link = StatsLink::begin(&mut store, &mut p, none);
        p.apply_result(&rules, &EventOutcome { event: drop, rider: key("mac"), ..Default::default() });
        link.exchange(&mut store, &mut p, &rules);
        let unique = StatKey {
            name: Name::new("NumUniqueCharactersBeatGriff"),
            scope: PERSISTENT as i32,
            location: Some(Name::new("africa")),
        };
        assert_eq!(store.get(&unique), Some(StatValue::Int(1)));
        let rider = StatKey { location: None, ..unique.clone() };
        assert_eq!(store.get(&rider), None, "the plain name is no record");
    }

    #[test]
    fn a_rides_added_tricks_are_added_to_the_profiles_mod_state() {
        let mut p = Profile::new();
        let id: ssx_content::ContentId = "p:trick/air_walk".parse().expect("an id");
        let mut store = StatsStore::default();
        store.added_tricks.insert(id.to_string().into(), [2, 1, 0]);
        let mut taken = BTreeMap::new();
        take_added_tricks(&mut p, &store, &mut taken);
        take_added_tricks(&mut p, &store, &mut taken);
        let counts: Vec<Option<i64>> = ADDED_TRICK_FIELDS.iter().map(|f| p.mod_state.int(&id, f)).collect();
        assert_eq!(counts, [Some(2), Some(1), None], "the same ride taken twice");
        store.added_tricks.insert(id.to_string().into(), [3, 1, 0]);
        take_added_tricks(&mut p, &store, &mut taken);
        take_added_tricks(&mut p, &store, &mut BTreeMap::new());
        let counts: Vec<Option<i64>> = ADDED_TRICK_FIELDS.iter().map(|f| p.mod_state.int(&id, f)).collect();
        assert_eq!(counts, [Some(6), Some(2), None], "the ride's third, then a second ride");
        p.mod_state.set(&id, "performed", ssx_content::profile_state::StateValue::Int(i64::MAX - 1));
        take_added_tricks(&mut p, &store, &mut BTreeMap::new());
        assert_eq!(p.mod_state.int(&id, "performed"), Some(i64::MAX), "saturating");
    }
}
