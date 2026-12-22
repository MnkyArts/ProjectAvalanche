use std::collections::BTreeMap;

pub const RARITIES: i64 = 5;

pub const REWIND_HISTORY_GAME_S: i64 = 15;
pub const REWIND_SNAPSHOTS_PER_S: u64 = 30;
// PORT(choice): 600 s (18 000 snapshots). The console's snapshot is 0x3B30 = 15 152 bytes (rider 0x2400, camera
// 0xD73, helicopter 0x9B4), so 600 s would be 272.7 MB of its 512 MB; the port's slot is 8 464 bytes in place, 152.4 MB
// at 600 s (8 448 and 152.1 MB before the rider's pointer to its state on foot), and a ride_sim run at 600 s measured
// +145 MiB resident against the game's ring (at 8 448 bytes a slot). Single player rides one rider; the longest runs
// of the scripted sweep (every event of the disc) are a trick event's 391 s, a survive event's 367 s and a race's
// 273 s, so 600 s holds every event's run from its start; a free ride has no end and keeps its last 600 s. The console
// keeps 15 s.
pub const REWIND_HISTORY_MAX_S: i64 = 600;
// PORT(choice): 0.25 to 40. 40 rewinds the cap's 600 s (18 000 snapshots) in the 450 executions (15 s) the game
// takes for its own 450; the loop walks back at most 40 snapshots an execution. 0.25 is a quarter of the game's step,
// near the slowest the game plays a rewind backwards itself (the enter curve's 0.2034 at its start,
// `curve_rewind_enter_time_dilation`). The console always steps 2 ticks.
pub const HELD_SPEED_MIN: f32 = 0.25;
pub const HELD_SPEED_MAX: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct HeldSpeed(f32);

impl Eq for HeldSpeed {}

impl HeldSpeed {
    pub const GAME: HeldSpeed = HeldSpeed(1.0);

    pub fn new(x: f64) -> Result<Self, SwitchError> {
        if !(f64::from(HELD_SPEED_MIN)..=f64::from(HELD_SPEED_MAX)).contains(&x) {
            return Err(SwitchError::HeldSpeedOutOfRange(x));
        }
        Ok(HeldSpeed(x as f32))
    }

    pub fn get(self) -> f32 {
        self.0
    }

    pub fn as_f64(self) -> f64 {
        self.0.to_string().parse().unwrap_or(f64::from(self.0))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GearKept {
    pub wingsuit: bool,
    pub ice_axe: bool,
    pub armour: bool,
    pub solar: bool,
    pub oxygen: bool,
    pub head_lamp: bool,
    pub pulse_goggles: bool,
}

impl GearKept {
    pub const NONE: GearKept = GearKept {
        wingsuit: false,
        ice_axe: false,
        armour: false,
        solar: false,
        oxygen: false,
        head_lamp: false,
        pulse_goggles: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleSwitches {
    pub credits_never_spent: bool,
    pub mods_kept: bool,
    pub store_rarity_floor: i64,
    pub gear_never_wears: bool,
    pub gear: GearKept,
    pub unlimited_rewinds: bool,
    pub rewind_history_s: i64,
    pub rewind_held_speed: HeldSpeed,
    pub on_foot: bool,
}

impl Default for RuleSwitches {
    fn default() -> Self {
        RuleSwitches::OFF
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RuleValue {
    Bool(bool),
    Int(i64),
    Number(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleKind {
    Flag,
    Whole,
    Real,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub name: &'static str,
    pub kind: RuleKind,
    pub wanted: &'static str,
    pub sim: bool,
}

pub const NAMES: [&str; 15] = [
    "credits.neverSpent",
    "mods.kept",
    "store.rarityFloor",
    "gear.neverWears",
    "rewinds.unlimited",
    "rewinds.history",
    "rewinds.heldSpeed",
    "rider.onFoot",
    "gear.neverWears.wingsuit",
    "gear.neverWears.iceAxe",
    "gear.neverWears.armor",
    "gear.neverWears.solar",
    "gear.neverWears.oxygen",
    "gear.neverWears.headlamp",
    "gear.neverWears.pulseGoggles",
];

const FLAG: &str = "true or false";

pub const RULES: [Rule; 15] = [
    Rule { name: NAMES[0], kind: RuleKind::Flag, wanted: FLAG, sim: false },
    Rule { name: NAMES[1], kind: RuleKind::Flag, wanted: FLAG, sim: false },
    Rule { name: NAMES[2], kind: RuleKind::Whole, wanted: "an integer from 0 to 4", sim: false },
    Rule { name: NAMES[3], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[4], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[5], kind: RuleKind::Whole, wanted: "a whole number of seconds from 15 to 600", sim: true },
    Rule { name: NAMES[6], kind: RuleKind::Real, wanted: "a number from 0.25 to 40", sim: true },
    Rule { name: NAMES[7], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[8], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[9], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[10], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[11], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[12], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[13], kind: RuleKind::Flag, wanted: FLAG, sim: true },
    Rule { name: NAMES[14], kind: RuleKind::Flag, wanted: FLAG, sim: true },
];

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SwitchError {
    #[error("rarity {0} is outside 0 to {max}", max = RARITIES - 1)]
    RarityOutOfRange(i64),
    #[error("a rewind history of {0} s is outside {REWIND_HISTORY_GAME_S} to {REWIND_HISTORY_MAX_S}")]
    HistoryOutOfRange(i64),
    #[error("a held rewind speed of {0} is outside {HELD_SPEED_MIN} to {HELD_SPEED_MAX}")]
    HeldSpeedOutOfRange(f64),
    #[error("no rule is named {0:?}")]
    Unknown(String),
    #[error("{name} takes {wanted}")]
    WrongValue { name: &'static str, wanted: &'static str },
}

impl RuleSwitches {
    pub const OFF: RuleSwitches = RuleSwitches {
        credits_never_spent: false,
        mods_kept: false,
        store_rarity_floor: 0,
        gear_never_wears: false,
        gear: GearKept::NONE,
        unlimited_rewinds: false,
        rewind_history_s: REWIND_HISTORY_GAME_S,
        rewind_held_speed: HeldSpeed::GAME,
        on_foot: false,
    };

    pub fn with_rarity_floor(self, floor: i64) -> Result<Self, SwitchError> {
        if !(0..RARITIES).contains(&floor) {
            return Err(SwitchError::RarityOutOfRange(floor));
        }
        Ok(RuleSwitches { store_rarity_floor: floor, ..self })
    }

    pub fn with_rewind_history(self, seconds: i64) -> Result<Self, SwitchError> {
        if !(REWIND_HISTORY_GAME_S..=REWIND_HISTORY_MAX_S).contains(&seconds) {
            return Err(SwitchError::HistoryOutOfRange(seconds));
        }
        Ok(RuleSwitches { rewind_history_s: seconds, ..self })
    }

    pub fn rewind_snapshots(&self) -> usize {
        let s = self.rewind_history_s.clamp(REWIND_HISTORY_GAME_S, REWIND_HISTORY_MAX_S);
        (s.unsigned_abs() * REWIND_SNAPSHOTS_PER_S) as usize
    }

    pub fn gear_kept(&self) -> GearKept {
        let all = self.gear_never_wears;
        GearKept {
            wingsuit: all || self.gear.wingsuit,
            ice_axe: all || self.gear.ice_axe,
            armour: all || self.gear.armour,
            solar: self.gear.solar,
            oxygen: all || self.gear.oxygen,
            head_lamp: all || self.gear.head_lamp,
            pulse_goggles: all || self.gear.pulse_goggles,
        }
    }

    pub fn spent(&self, cost: i64) -> i64 {
        if self.credits_never_spent { 0 } else { cost }
    }

    pub fn affords(&self, cost: i64, credits: i64) -> bool {
        // PORT(choice): under `credits_never_spent` every balance check before the three spends passes (the equipment
        // screen's money check 0x825F6FC0 for an item and a level, `Inventory_Purchase` 0x82498648,
        // `Rider_PurchaseLevel` 0x824993D0, Explore's drop price in `Globe_SelectDrop` 0x825EC100), since nothing is
        // taken from the bank; the console always checks `cost` against `BILL` and spends it.
        self.credits_never_spent || cost <= credits
    }

    pub fn sim_names(&self) -> Vec<&'static str> {
        RULES.iter().filter(|r| r.sim && self.is_on(r.name)).map(|r| r.name).collect()
    }

    pub fn sim_rows(&self) -> Vec<(&'static str, String)> {
        let text = |name: &str| match name {
            "rewinds.history" => format!("{name}={}", self.rewind_history_s),
            "rewinds.heldSpeed" => format!("{name}={}", self.rewind_held_speed.get()),
            _ => format!("{name}=true"),
        };
        self.sim_names().into_iter().map(|n| (n, text(n))).collect()
    }

    pub fn changes_sim(&self) -> bool {
        RULES.iter().any(|r| r.sim && self.is_on(r.name))
    }

    pub fn get(&self, name: &str) -> Option<RuleValue> {
        Some(match name {
            "credits.neverSpent" => RuleValue::Bool(self.credits_never_spent),
            "mods.kept" => RuleValue::Bool(self.mods_kept),
            "store.rarityFloor" => RuleValue::Int(self.store_rarity_floor),
            "gear.neverWears" => RuleValue::Bool(self.gear_never_wears),
            "rewinds.unlimited" => RuleValue::Bool(self.unlimited_rewinds),
            "rewinds.history" => RuleValue::Int(self.rewind_history_s),
            "rewinds.heldSpeed" => RuleValue::Number(self.rewind_held_speed.as_f64()),
            "rider.onFoot" => RuleValue::Bool(self.on_foot),
            "gear.neverWears.wingsuit" => RuleValue::Bool(self.gear.wingsuit),
            "gear.neverWears.iceAxe" => RuleValue::Bool(self.gear.ice_axe),
            "gear.neverWears.armor" => RuleValue::Bool(self.gear.armour),
            "gear.neverWears.solar" => RuleValue::Bool(self.gear.solar),
            "gear.neverWears.oxygen" => RuleValue::Bool(self.gear.oxygen),
            "gear.neverWears.headlamp" => RuleValue::Bool(self.gear.head_lamp),
            "gear.neverWears.pulseGoggles" => RuleValue::Bool(self.gear.pulse_goggles),
            _ => return None,
        })
    }

    pub fn is_on(&self, name: &str) -> bool {
        self.get(name).is_some_and(|v| Some(v) != RuleSwitches::OFF.get(name))
    }

    pub fn with(self, name: &str, value: RuleValue) -> Result<Self, SwitchError> {
        let rule = RULES.iter().find(|r| r.name == name).ok_or_else(|| SwitchError::Unknown(name.to_string()))?;
        let wrong = || SwitchError::WrongValue { name: rule.name, wanted: rule.wanted };
        let mut s = self;
        match (rule.name, value) {
            ("store.rarityFloor", RuleValue::Int(v)) => return s.with_rarity_floor(v),
            ("rewinds.history", RuleValue::Int(v)) => return s.with_rewind_history(v),
            ("rewinds.heldSpeed", RuleValue::Int(v)) => s.rewind_held_speed = HeldSpeed::new(v as f64)?,
            ("rewinds.heldSpeed", RuleValue::Number(v)) => s.rewind_held_speed = HeldSpeed::new(v)?,
            ("credits.neverSpent", RuleValue::Bool(b)) => s.credits_never_spent = b,
            ("mods.kept", RuleValue::Bool(b)) => s.mods_kept = b,
            ("gear.neverWears", RuleValue::Bool(b)) => s.gear_never_wears = b,
            ("rewinds.unlimited", RuleValue::Bool(b)) => s.unlimited_rewinds = b,
            ("rider.onFoot", RuleValue::Bool(b)) => s.on_foot = b,
            ("gear.neverWears.wingsuit", RuleValue::Bool(b)) => s.gear.wingsuit = b,
            ("gear.neverWears.iceAxe", RuleValue::Bool(b)) => s.gear.ice_axe = b,
            ("gear.neverWears.armor", RuleValue::Bool(b)) => s.gear.armour = b,
            ("gear.neverWears.solar", RuleValue::Bool(b)) => s.gear.solar = b,
            ("gear.neverWears.oxygen", RuleValue::Bool(b)) => s.gear.oxygen = b,
            ("gear.neverWears.headlamp", RuleValue::Bool(b)) => s.gear.head_lamp = b,
            ("gear.neverWears.pulseGoggles", RuleValue::Bool(b)) => s.gear.pulse_goggles = b,
            _ => return Err(wrong()),
        }
        Ok(s)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionRules {
    pub switches: RuleSwitches,
    pub by: BTreeMap<String, String>,
}

impl SessionRules {
    pub const OFF: SessionRules = SessionRules { switches: RuleSwitches::OFF, by: BTreeMap::new() };

    pub fn all_by(switches: RuleSwitches, package: &str) -> SessionRules {
        let by = RULES.iter().filter(|r| switches.is_on(r.name)).map(|r| (r.name.into(), package.into())).collect();
        SessionRules { switches, by }
    }

    pub fn set(&mut self, name: &str, value: RuleValue, package: &str) -> Result<(), SwitchError> {
        self.switches = self.switches.with(name, value)?;
        if self.switches.is_on(name) {
            self.by.insert(name.to_string(), package.to_string());
        } else {
            self.by.remove(name);
        }
        Ok(())
    }

    pub fn drop_package(&mut self, package: &str) -> bool {
        let mine: Vec<String> = self.by.iter().filter(|(_, p)| *p == package).map(|(n, _)| n.clone()).collect();
        for name in &mine {
            if let Some(off) = RuleSwitches::OFF.get(name) {
                self.switches = self.switches.with(name, off).unwrap_or(self.switches);
            }
            self.by.remove(name);
        }
        !mine.is_empty()
    }

    pub fn without_history(&mut self) {
        self.switches.rewind_history_s = REWIND_HISTORY_GAME_S;
        self.by.remove("rewinds.history");
    }

    pub fn by(&self, name: &str) -> Option<&str> {
        self.by.get(name).map(String::as_str)
    }
}

#[cfg(test)]
mod tests;
