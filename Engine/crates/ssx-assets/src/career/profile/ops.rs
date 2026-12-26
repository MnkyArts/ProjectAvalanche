use std::fmt;

use super::{Profile, RIDER_UNLOCK_STATS, RiderStats};
use crate::career::CareerDb;

mod levels;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CareerError {
    NotAnInteger(String),
    CreditsOutOfRange(i64),
    UnknownRider(u32),
    XpOverflow { rider: u32, xp: i64, amount: i64 },
    XpNotRaised { rider: u32, xp: i64, wanted: i64 },
    XpOutOfRange(i64),
    LevelOutOfRange { level: i64, top: i64 },
    LevelUnreachable { level: i64, reached: i64 },
    UnknownItem(u32),
    AlreadyOwned(u32),
    NotOwned(u32),
    NotAnItem(u32),
    TableFull { table: &'static str, capacity: usize },
}

pub type KeyName<'a> = &'a dyn Fn(u32) -> Option<String>;

pub fn key_shown(name: KeyName, key: u32) -> String {
    name(key).unwrap_or_else(|| format!("{key:#010x}"))
}

impl CareerError {
    pub fn named(&self, name: KeyName) -> String {
        let n = |k: u32| key_shown(name, k);
        match self {
            Self::NotAnInteger(v) => format!("{v} is not a whole number from -2147483648 to 2147483647"),
            Self::CreditsOutOfRange(v) => format!("credits {v} are below 0 (a balance is 0 or more)"),
            Self::UnknownRider(k) => match name(*k) {
                Some(id) => format!("{id} is not a rider"),
                None => format!("no rider has the key {k:#010x}"),
            },
            Self::XpOverflow { rider, xp, amount } => {
                format!("rider {}: {xp} + {amount} XP would pass 2147483647", n(*rider))
            }
            Self::XpNotRaised { rider, xp, wanted } => {
                format!(
                    "rider {}: an add of XP is 0 or more ({xp} now, {wanted} asked; setRiderXp lowers it)",
                    n(*rider)
                )
            }
            Self::XpOutOfRange(v) => format!("XP {v} is outside 0 to 2147483647"),
            Self::LevelOutOfRange { level, top } => format!("level {level} is outside 1 to {top}"),
            Self::LevelUnreachable { level, reached } => {
                format!("level {level} cannot be reached: the levels end at {reached}")
            }
            Self::UnknownItem(k) => match name(*k) {
                Some(id) => format!("{id} is not an item or a rider of the career"),
                None => format!("no item or rider has the key {k:#010x}"),
            },
            Self::AlreadyOwned(k) => format!("{} is owned already", n(*k)),
            Self::NotOwned(k) => format!("{} is not owned", n(*k)),
            Self::NotAnItem(k) => format!("{} is a rider, not an item", n(*k)),
            Self::TableFull { table, capacity } => format!("the profile's {table} table is full ({capacity} rows)"),
        }
    }
}

impl fmt::Display for CareerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.named(&|_| None))
    }
}

impl std::error::Error for CareerError {}

pub fn game_int(v: f64) -> Result<i32, CareerError> {
    if v.is_finite() && v.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&v) {
        Ok(v as i32)
    } else {
        Err(CareerError::NotAnInteger(format!("{v}")))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableCaps {
    pub equipment: usize,
    pub generated: usize,
    pub character_stats: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableRows {
    pub equipment: usize,
    pub generated: usize,
    pub character_stats: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Granted {
    pub kind: i64,
    pub key: u32,
}

pub fn gear_type_bit(slot: i64) -> i64 {
    let s = slot & 0x3F;
    if s < 32 { 1 << s } else { 0 }
}

impl Profile {
    fn package_rider(&self, db: &CareerDb, rider: u32) -> Result<u32, CareerError> {
        let rider = if rider == 0 { self.last_rider().unwrap_or(0) } else { rider };
        if db.riders.iter().any(|r| r.key == rider) { Ok(rider) } else { Err(CareerError::UnknownRider(rider)) }
    }

    fn rider_row(&mut self, db: &CareerDb, rider: u32) -> &mut RiderStats {
        self.riders
            .entry(rider)
            .or_insert_with(|| RiderStats::created_for(db, rider, |k| db.items.iter().any(|i| i.key == k)))
    }

    pub fn package_set_credits(&mut self, value: i64) -> Result<i64, CareerError> {
        if value < 0 {
            return Err(CareerError::CreditsOutOfRange(value));
        }
        let delta = value.saturating_sub(self.credits());
        self.package_pay(delta);
        Ok(delta)
    }

    pub fn package_add_credits(&mut self, amount: i64) -> Result<i64, CareerError> {
        self.package_pay(amount);
        Ok(self.credits())
    }

    // PORT(choice): a package's credits are paid not earned, as the money pack's pay-out 0x82527758 and the refunds
    // pay them: `EARN` and the stat 43 `LifetimeEarnings` (its badges) keep what the player earned riding. The console
    // has no package writes; its earned payments are the results', the skips' and the geotags'.
    fn package_pay(&mut self, amount: i64) {
        self.add_credits(amount, false);
    }

    pub fn package_add_rider_xp(&mut self, db: &CareerDb, rider: u32, amount: i64) -> Result<i64, CareerError> {
        let rider = self.package_rider(db, rider)?;
        let s = self.rider_row(db, rider);
        let xp = s.money_earned;
        if amount < 0 {
            return Err(CareerError::XpNotRaised { rider, xp, wanted: xp.saturating_add(amount) });
        }
        if xp.saturating_add(amount) > i64::from(i32::MAX) {
            return Err(CareerError::XpOverflow { rider, xp, amount });
        }
        s.money_earned = xp + amount;
        Ok(s.money_earned)
    }

    pub fn package_grant(&mut self, db: &CareerDb, key: u32) -> Result<Granted, CareerError> {
        let (kind, slot) = match db.items.iter().find(|i| i.key == key) {
            Some(i) => (i.kind, i.slot),
            None if db.riders.iter().any(|r| r.key == key) => (5, -1),
            None => return Err(CareerError::UnknownItem(key)),
        };
        if self.owned_items.contains(&key) {
            return Err(CareerError::AlreadyOwned(key));
        }
        let caps = db.table_caps;
        let room = |rows: usize, open: usize, cap: usize, table| {
            let capacity = open.saturating_add(cap);
            if rows < capacity { Ok(()) } else { Err(CareerError::TableFull { table, capacity }) }
        };
        room(self.owned_items.len(), self.rows_at_open.equipment, caps.equipment, "equipment")?;
        let new_row = kind == 5 && !self.riders.contains_key(&key);
        if new_row {
            room(self.riders.len(), self.rows_at_open.character_stats, caps.character_stats, "character_stats")?;
        }
        self.owned_items.insert(key);
        if kind == 2 {
            *self.attribs.entry(super::ATTRIB_FLAGS).or_insert(0) |= gear_type_bit(slot);
        }
        if kind == 5 {
            if new_row {
                let row = RiderStats::created_for(db, key, |k| db.items.iter().any(|i| i.key == k));
                self.riders.insert(key, row);
            }
            if let Some(r) = db.riders.iter().find(|r| r.key == key)
                && RIDER_UNLOCK_STATS.contains(&r.display_name.as_str())
            {
                self.add_persistent_stat(&format!("RiderUnlock_{}", r.display_name), 1);
            }
        }
        Ok(Granted { kind, key })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemRef {
    pub key: u32,
    pub src: u8,
}

impl Profile {
    pub fn owned_item_kind(&self, db: &CareerDb, item: ItemRef) -> Result<i64, CareerError> {
        match item.src {
            0 => {
                let Some(i) = db.items.iter().find(|i| i.key == item.key) else {
                    return Err(if db.riders.iter().any(|r| r.key == item.key) {
                        CareerError::NotAnItem(item.key)
                    } else {
                        CareerError::UnknownItem(item.key)
                    });
                };
                if self.owned_items.contains(&item.key) { Ok(i.kind) } else { Err(CareerError::NotOwned(item.key)) }
            }
            1 => self.generated.get(&item.key).map(|g| g.kind).ok_or(CareerError::NotOwned(item.key)),
            _ => Err(CareerError::UnknownItem(item.key)),
        }
    }

    pub fn package_remove(&mut self, db: &CareerDb, item: ItemRef) -> Result<i64, CareerError> {
        let kind = self.owned_item_kind(db, item)?;
        if item.src == 0 {
            self.owned_items.remove(&item.key);
        } else {
            self.remove_generated_row(item.key);
        }
        Ok(kind)
    }
}
