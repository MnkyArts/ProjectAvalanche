use std::collections::BTreeMap;

use crate::value::NetValue;

pub const STEPS: &[&str] = &["rider", "gear", "inventory", "ready", "advance", "inventory_ready", "movies", "hint"];
pub const LISTS: &[&str] = &["items", "store", "inventory"];
pub const MAX_KIND: i64 = 4;

// PORT(choice): a package makes at most 64 front-end reads and 64 HUD reads a frame (the anchors' rate,
// `screen::READS_PER_FRAME`); a list read gives at most 8 192 ids (`state::MAX_PROFILE_ITEMS`: the inventory holds
// at most 450 items, `INVENTORY_LIMIT` 0x825F9758, and `equip_generated` 500 new rows an open); a string of the table
// at most 4 096 bytes and a list of it 1 024 entries (the game's longest strings are its 0x50-byte string objects and
// its popups' texts; its longest lists are the leaderboards' rows and the combo's trick names). The console had no
// packages.
pub const READS_PER_FRAME: usize = 64;
pub const MAX_LIST: usize = crate::host::game::state::MAX_PROFILE_ITEMS;
pub const MAX_TEXT: usize = 4096;
pub const MAX_ENTRIES: usize = 1024;

pub type ItemText = String;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EquipmentView {
    pub step: &'static str,
    pub rider: Option<ItemText>,
    pub kind: Option<i64>,
    pub slot: i64,
    pub items: Vec<ItemText>,
    pub store: Vec<ItemText>,
    pub inventory: Vec<ItemText>,
    pub focus: Option<(&'static str, usize, ItemText)>,
    pub event: Option<EventView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EventView {
    pub id: ItemText,
    pub drop: ItemText,
    pub mode: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WornView {
    pub kind: i64,
    pub slot: i64,
    pub id: ItemText,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoadoutView {
    pub rider: ItemText,
    pub worn: Vec<WornView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemRecordView {
    pub title: String,
    pub kind: i64,
    pub slot: i64,
    pub level: i64,
    pub rarity: i64,
    pub cost: i64,
    pub stats: Vec<(i64, u8)>,
    pub rider: Option<ItemText>,
    pub owned: bool,
    pub equipped: bool,
    pub offered: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontEndView {
    pub equipment: Option<EquipmentView>,
    pub items: std::sync::Arc<ItemsView>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemsView {
    pub loadouts: Vec<LoadoutView>,
    pub records: BTreeMap<ItemText, ItemRecordView>,
    pub offers: Vec<ssx_content::live::view::GeneratedLook>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Hud,
    FrontEnd,
    Never,
}

pub const HUD_FAMILIES: &[&str] =
    &["HUD", "HUDMESSAGE", "RESULT", "NIS", "TUTORIALTRICK", "TUTORIALHINT", "TUTORIALPOPUP", "PAUSE"];
pub const FRONT_END_FAMILIES: &[&str] = &[
    "AUDIOMUSIC",
    "AUDIOSETTING",
    "BACKGROUND",
    "BADGES",
    "BOOT",
    "BREADCRUMB",
    "CAMPAIGN",
    "DROP",
    "EQUIPMENT",
    "ERROR",
    "EXPLORE",
    "FE",
    "FLOW",
    "GAMESETUPDATA",
    "GEOCACHE",
    "GLOBE",
    "LOADING",
    "MODE",
    "NAVIGATE",
    "ONLINE",
    "RENDER",
    "SETTINGS",
    "SPONSOREDGLOBE",
    "TRACK",
    "TUTORIALGEAR",
    "WALL",
];

pub const NEVER_NAMES: &[&str] = &[
    "HUD_Ghost1Name",
    "HUD_Ghost2Name",
    "HUD_LeaderName",
    "HUDMESSAGE_RIVAL_GamerTagIcon",
    "HUDMESSAGE_RIVAL_RivalName",
    "GLOBE_RecommendationBody",
    "GLOBE_RecommendationDropBody",
    "GLOBE_RecommendationGamertagIcon",
    "GLOBE_RecommendationGamertagId",
    "GLOBE_RecommendationGamertagName",
    "GLOBE_RecommendationTitle",
    "GLOBE_TwitterFeedWallItem",
    "GLOBE_TwitterFeedWallItemId",
    "GEOCACHE_CollectedBy",
    "GEOCACHE_ResultList",
    "AUDIOMUSIC_CustomItemNameList",
    "AUDIOMUSIC_UserMusicTitlePage",
    "ERROR_lasterrormsg",
    "FE_PopupBody",
];

pub const HUD_OBJECTS: &[&str] =
    &["hud_message", "hud_message_rival", "tutorial_hud", "dp_race_results_data", "dp_race_results_campaign_data"];

pub const NEVER_OBJECTS: &[&str] = &["dp_race_results_liveevent_data"];

pub const HIDDEN_FIELDS: &[&str] = &["strGamertag", "strGamertagIcon", "strRivalName", "rivalName", "gamertagIcon"];

pub fn tier(name: &str) -> Tier {
    let family = name.split('_').next().unwrap_or("");
    if NEVER_NAMES.contains(&name) {
        Tier::Never
    } else if HUD_FAMILIES.contains(&family) {
        Tier::Hud
    } else if FRONT_END_FAMILIES.contains(&family) {
        Tier::FrontEnd
    } else {
        Tier::Never
    }
}

#[derive(Clone, Debug, Default)]
pub struct HudView {
    pub names: &'static [(u16, &'static str)],
    pub values: BTreeMap<u16, NetValue>,
    pub objects: BTreeMap<&'static str, NetValue>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadAxes {
    pub left: [f32; 2],
    pub right: [f32; 2],
    pub triggers: [f32; 2],
}

impl PadAxes {
    pub fn checked(left: [f32; 2], right: [f32; 2], triggers: [f32; 2]) -> PadAxes {
        let c = |v: f32, lo: f32| if v.is_finite() { v.clamp(lo, 1.0) } else { 0.0 };
        PadAxes {
            left: left.map(|v| c(v, -1.0)),
            right: right.map(|v| c(v, -1.0)),
            triggers: triggers.map(|v| c(v, 0.0)),
        }
    }
}

pub const TRICK_NAME: u16 = 0x142;
pub const TRICK_TIER: u16 = 0x14A;
pub const COMBO_POINTS: u16 = 0xE9;
pub const COMBO_LEVEL: u16 = 0xE5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunningTrick {
    pub name: String,
    pub tier: i64,
    pub points: f64,
    pub combo: i64,
}

impl RunningTrick {
    pub fn of(hud: &HudView) -> RunningTrick {
        let num = |id| match hud.values.get(&id) {
            Some(NetValue::Number(n)) if n.is_finite() => *n,
            _ => 0.0,
        };
        let name = match hud.values.get(&TRICK_NAME) {
            Some(NetValue::String(b)) => String::from_utf8_lossy(b).into_owned(),
            _ => String::new(),
        };
        RunningTrick {
            name,
            tier: num(TRICK_TIER).clamp(0.0, 3.0) as i64,
            points: num(COMBO_POINTS).clamp(-1.0e12, 1.0e12),
            combo: num(COMBO_LEVEL).clamp(0.0, f64::from(1 << 20)) as i64,
        }
    }
}

#[derive(Default)]
pub(crate) struct ReadsState {
    fe: BTreeMap<String, usize>,
    hud: BTreeMap<String, usize>,
    index: Option<(usize, BTreeMap<&'static str, u16>)>,
    trick: RunningTrick,
}

impl ReadsState {
    pub(crate) fn new_frame(&mut self) {
        self.fe.clear();
        self.hud.clear();
    }

    pub(crate) fn trick_changed(&mut self, hud: Option<&HudView>) -> Option<RunningTrick> {
        let now = RunningTrick::of(hud?);
        (now != self.trick).then(|| {
            self.trick = now.clone();
            now
        })
    }

    pub(crate) fn take(&mut self, package: &str, hud: bool) -> Result<(), String> {
        let (count, what) = if hud { (&mut self.hud, "HUD") } else { (&mut self.fe, "front-end") };
        let n = count.entry(package.to_string()).or_default();
        *n += 1;
        if *n > READS_PER_FRAME {
            return Err(format!("more than {READS_PER_FRAME} {what} reads in one frame"));
        }
        Ok(())
    }

    pub(crate) fn id_of(&mut self, names: &'static [(u16, &'static str)], name: &str) -> Option<u16> {
        let key = names.as_ptr() as usize;
        if self.index.as_ref().is_none_or(|(k, _)| *k != key) {
            self.index = Some((key, names.iter().map(|&(id, n)| (n, id)).collect()));
        }
        self.index.as_ref().and_then(|(_, m)| m.get(name).copied())
    }
}

#[cfg(test)]
mod tests;
