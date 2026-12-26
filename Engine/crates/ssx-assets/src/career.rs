pub mod data;
pub mod geotag_rows;
pub mod geotags;
pub mod globe;
pub mod new_game;
pub mod profile;
pub mod random;
pub mod save;
pub mod store;
pub mod switches;
#[cfg(test)]
mod tests;
pub mod world_tour;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use ssx_formats::attrib::fnv1;
use ssx_formats::csvdb::{Geotag, GhostRow};
use ssx_formats::rnf::{CampaignGraph, DropPositions};

pub use data::{
    Description, DropType, Event, ExploreRewards, Item, ItemContent, Peak, Progression, Range, Rider, RiderContent,
    StoreTables, StoreTemplate, UnlockKind, Unlockable,
};
pub use profile::{EventOutcome, EventRule, Medal, Notice, Profile, ResultReport, Rules};
pub use ssx_rules::events::UiDropRecord;
pub use ssx_rules::generated;
pub use ssx_rules::quick_select;

pub fn event_records(big_root: &Path) -> Result<Vec<ssx_rules::events::UiDropRecord>> {
    data::ui_drop_records(&data::Vaults::load(big_root)?)
}

#[derive(Clone, Debug, Default)]
pub struct CareerDb {
    pub ranges: Vec<Range>,
    pub peaks: Vec<Peak>,
    pub drops: Vec<data::Drop>,
    pub events: Vec<Event>,
    pub drop_parents: BTreeMap<u32, u32>,
    pub event_titles: BTreeMap<u32, String>,
    pub riders: Vec<Rider>,
    pub rider_order: Vec<u32>,
    pub drop_order: Vec<u32>,
    pub items: Vec<Item>,
    pub templates: Vec<StoreTemplate>,
    pub store: StoreTables,
    pub descriptions: Vec<Description>,
    pub description_order: Vec<u32>,
    pub progression: Progression,
    pub explore_rewards: Vec<ExploreRewards>,
    pub graph: CampaignGraph,
    pub drop_positions: DropPositions,
    pub ghosts: Vec<GhostRow>,
    pub geotags: BTreeMap<String, Vec<Geotag>>,
    pub track_bonuses: Vec<(String, i64)>,
    pub badges: Vec<(String, i32)>,
    pub boost_max: Vec<u8>,
    pub default_equipment: Vec<u32>,
    pub unlockables: Vec<Unlockable>,
    pub unlock_problems: Vec<String>,
    pub unknown_classes: Vec<(u32, usize)>,
    pub table_caps: profile::ops::TableCaps,
    pub runtime_events: Vec<Event>,
    pub records: Vec<UiDropRecord>,
}

pub fn profile_table_caps(big_root: &Path) -> Result<profile::ops::TableCaps> {
    let rel = "bootcache/data/xenon/database/ssxv-meta.xml";
    let text = std::fs::read_to_string(big_root.join(rel)).with_context(|| format!("reading {rel}"))?;
    let meta = ssx_formats::t3db::MetaSchema::parse(&text)?;
    let cap = |name: &str| -> Result<usize> {
        meta.tables
            .iter()
            .find(|t| t.name == name && t.save_groups.as_deref() == Some(save::PROFILE_GROUP))
            .and_then(|t| t.max_insert)
            .and_then(|m| usize::try_from(m).ok())
            .with_context(|| format!("{rel}: no profile table {name} with a maxinsert"))
    };
    Ok(profile::ops::TableCaps {
        equipment: cap("equipment")?,
        generated: cap("equip_generated")?,
        character_stats: cap("character_stats")?,
    })
}

pub type BadgeDefinitions = (Vec<(String, i32)>, Vec<(String, i64)>);

pub fn badge_definitions(script: &ssx_lua::game::batch::BatchScript) -> BadgeDefinitions {
    use ssx_lua::game::Binder;
    let g = crate::content::script_overrides::run_scripts(Binder::Badges, std::slice::from_ref(script));
    let (mut badges, mut bonuses) = (Vec::new(), Vec::new());
    for c in &g.calls {
        let text = |i: usize| c.arg(i).str().unwrap_or_default().to_string();
        let int = |i: usize| ssx_lua::number::to_int(c.arg(i).num().unwrap_or(0.0));
        match c.name() {
            "InitBadge" => badges.push((text(1), int(2))),
            "InitTrackBonus" => bonuses.push((text(1), i64::from(int(5)))),
            _ => {}
        }
    }
    (badges, bonuses)
}

impl CareerDb {
    pub fn load(big_root: &Path) -> Result<Self> {
        let mut db = Self::read(big_root, true)?;
        crate::content::characters::career::apply(big_root, &mut db);
        Ok(db)
    }

    pub fn load_disc(big_root: &Path) -> Result<Self> {
        Self::read(big_root, false)
    }

    fn read(big_root: &Path, routed: bool) -> Result<Self> {
        let mut v = if routed { data::Vaults::load(big_root)? } else { data::Vaults::load_disc(big_root)? };
        let read = |rel: &str| std::fs::read(big_root.join(rel)).with_context(|| format!("reading {rel}"));
        let graph = CampaignGraph::parse(&read("bootcache/data/common/fe/campaign.rnf")?)?;
        for a in graph.nodes.iter().flat_map(|n| &n.attribs) {
            v.dict.insert(a);
        }
        let drop_positions = DropPositions::parse(&read("fecache/data/common/fe/droppos.rnf")?)?;
        let ghost_text = if routed {
            crate::content::data::events::ghost_db_text(big_root)
        } else {
            std::fs::read_to_string(big_root.join(crate::content::data::events::GHOST_DB))
        };
        let ghosts = ssx_formats::csvdb::parse_ghosts(&ghost_text.context("reading ghostdb.csv")?)?;
        let mut geotags = BTreeMap::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for path in crate::data_roots::files_in(big_root, "data/common/geocaches", "csv") {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Some(track) = name.strip_suffix("_track_geotagdb.csv") else { continue };
            let track = track.to_string();
            if !seen.insert(name) {
                continue;
            }
            let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            geotags.insert(track, ssx_formats::csvdb::parse_geotags(&text)?);
        }
        let src = std::sync::Arc::from(read("memresident/data/common/scripts/init_badges.lua")?);
        let script = crate::content::script_overrides::common_script(
            big_root,
            routed,
            "scripts/init_badges.lua",
            "init_badges.lua",
            src,
        );
        let (badges, track_bonuses) = badge_definitions(&script);
        let (unlockables, unlock_problems) = if routed {
            data::unlockables(&v, crate::content::dlc::unlockables_from_roots(&crate::content::dlc::active_roots()))
        } else {
            (Vec::new(), Vec::new())
        };
        let unknown_classes = v.unknown.iter().map(|(&k, &n)| (k, n)).collect();
        let character_capacity =
            globe::schema_class(big_root, data::CLASS_CHARACTER)?.map_or(0, |c| c.unk_collection_capacity);
        let drop_capacity =
            globe::schema_class(big_root, data::CLASS_GE_DROP)?.map_or(0, |c| c.unk_collection_capacity);
        let description_capacity =
            globe::schema_class(big_root, data::CLASS_EQUIPMENT_DESCRIPTION)?.map_or(0, |c| c.unk_collection_capacity);
        Ok(CareerDb {
            ranges: data::ranges(&v)?,
            peaks: data::peaks(&v)?,
            drops: data::drops(&v)?,
            events: data::events(&v)?,
            records: data::ui_drop_records(&v)?,
            drop_parents: data::drop_parents(&v),
            event_titles: v.titles.clone(),
            riders: data::riders(&v)?,
            rider_order: globe::focus::class_order(&v.keys_of(data::CLASS_CHARACTER), character_capacity),
            drop_order: globe::focus::class_order(&v.keys_of(data::CLASS_GE_DROP), drop_capacity),
            items: data::items(&v)?,
            templates: data::templates(&v)?,
            store: data::store_tables(&v)?,
            descriptions: data::descriptions(&v)?,
            description_order: globe::focus::class_order(
                &v.keys_of(data::CLASS_EQUIPMENT_DESCRIPTION),
                description_capacity,
            ),
            progression: data::progression(&v)?,
            explore_rewards: data::explore_rewards(&v)?,
            graph,
            drop_positions,
            ghosts,
            geotags,
            track_bonuses,
            badges,
            boost_max: data::boost_max(&v)?,
            default_equipment: data::default_equipment(&v)?,
            unlockables,
            unlock_problems,
            unknown_classes,
            table_caps: profile_table_caps(big_root)?,
            runtime_events: Vec::new(),
        })
    }

    pub fn event(&self, key: u32) -> Option<&Event> {
        self.events.iter().chain(&self.runtime_events).find(|e| e.key == key)
    }

    pub fn record(&self, key: u32) -> Option<&UiDropRecord> {
        self.records.iter().find(|r| r.key == key)
    }

    pub fn quick_select_event(&self, qs: quick_select::QuickSelectDrop) -> Option<Event> {
        let t = self.events.iter().find(|e| e.key == quick_select::TEMPLATE)?;
        Some(Event {
            key: qs.key,
            name: format!("{:08x}", qs.key),
            drop: qs.ge_drop,
            drop_type: DropType::from_raw(i64::from(quick_select::DROP_TYPE)),
            ..t.clone()
        })
    }

    pub fn event_named(&self, name: &str) -> Option<&Event> {
        self.event(fnv1(name.as_bytes())).filter(|e| e.name == name)
    }

    pub fn drop(&self, key: u32) -> Option<&data::Drop> {
        self.drops.iter().find(|d| d.key == key)
    }

    pub fn title_of(&self, e: &Event) -> Option<&str> {
        match self.event_titles.get(&e.key) {
            Some(t) => Some(t),
            None => self.drop(e.drop).map(|d| d.title.as_str()),
        }
    }

    pub fn peak(&self, key: u32) -> Option<&Peak> {
        self.peaks.iter().find(|p| p.key == key)
    }

    pub fn rider_description(&self, rider: u32, description: u32, slot: i64) -> u32 {
        let Some(id) = self.descriptions.iter().find(|d| d.key == description).map(|d| d.id) else { return 0 };
        let by_key: BTreeMap<u32, &Description> = self.descriptions.iter().map(|d| (d.key, d)).collect();
        self.description_order
            .iter()
            .filter_map(|k| by_key.get(k))
            .find(|d| d.rider == rider && d.id == id && d.slot == slot)
            .map_or(0, |d| d.key)
    }

    pub fn range(&self, key: u32) -> Option<&Range> {
        self.ranges.iter().find(|r| r.key == key)
    }

    pub fn peak_and_range(&self, e: &Event) -> (u32, u32) {
        let peak = if e.peak_ref != 0 { e.peak_ref } else { self.drop(e.drop).map_or(0, |d| fnv1(d.peak.as_bytes())) };
        (peak, self.peak(peak).map_or(0, |p| p.range))
    }

    pub fn rivals(&self, event: u32) -> impl Iterator<Item = &GhostRow> {
        self.ghosts.iter().filter(move |g| g.ui_drop == event)
    }

    pub fn ghost_board(&self, e: &Event) -> Vec<ssx_rules::results::GhostEntry> {
        let t = u32::try_from(e.event_type).ok().and_then(ssx_rules::events::EventType::from_raw);
        ssx_rules::results::ghost_board(self.rivals(e.key).map(|g| (g.value(), g.character)), t)
    }

    pub fn medal_targets(&self, e: &Event) -> Vec<u32> {
        self.ghost_board(e).iter().map(|g| g.value).collect()
    }

    pub fn rules(&self) -> Rules {
        let mut rules = Rules {
            graph: self.graph.clone(),
            explore_rewards: self
                .explore_rewards
                .iter()
                .map(|t| [t.bronze, t.silver, t.gold, t.per_place_passed])
                .collect(),
            level_thresholds: self.progression.level_thresholds.clone(),
            level_prices: self.progression.level_prices.clone(),
            track_bonuses: self.track_bonuses.iter().rev().cloned().collect(),
            riders: self.riders.iter().map(|r| (r.name.clone(), r.key)).collect(),
            rider_costs: self.riders.iter().map(|r| (r.key, r.cost)).collect(),
            rider_names: self.riders.iter().map(|r| (r.key, r.display_name.clone())).collect(),
            ..Default::default()
        };
        for e in self.events.iter().chain(&self.runtime_events) {
            rules.events.insert(e.key, self.event_rule(e));
        }
        rules
    }

    pub fn event_rule(&self, e: &Event) -> EventRule {
        let (peak, range) = self.peak_and_range(e);
        EventRule {
            key: e.key,
            name: e.name.clone(),
            drop_type: e.drop_type,
            event_type: e.event_type,
            reward: e.reward,
            places: e.places,
            goal: e.targets.first().copied(),
            cost: e.cost,
            peak,
            range,
            ghost_drop: e.ghost_drop,
            deadly_descent: e.deadly_descent,
            rivals: e.rivals.clone(),
        }
    }
}
