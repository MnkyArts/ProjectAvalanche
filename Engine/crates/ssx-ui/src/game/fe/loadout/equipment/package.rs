use std::fmt;

use ssx_assets::career::profile::ops::{CareerError, Granted, ItemRef, KeyName, key_shown};
use ssx_assets::career::save::packages::RecordError;

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageError {
    Career(CareerError),
    InRide,
    NotOffered(u32),
    NotEnoughCredits { cost: i64, credits: i64 },
    InventoryFull { size: i32 },
    Equipped(u32),
    OtherRider { item: u32, rider: u32 },
    NotSellable(u32),
    NoSlot { kind: i64, slot: i64 },
    NoLevelToBuy(u32),
    RiderNotOffered(u32),
    Record(RecordError),
    Made(String),
    NotABase { key: u32, kind: i64 },
}

impl PackageError {
    pub fn named(&self, name: KeyName) -> String {
        let n = |k: u32| key_shown(name, k);
        match self {
            Self::Career(e) => e.named(name),
            Self::InRide => "the profile cannot be changed during a ride".into(),
            Self::NotOffered(k) => format!("the store does not offer {} now", n(*k)),
            Self::NotEnoughCredits { cost, credits } => format!("it costs {cost} credits, the bank holds {credits}"),
            Self::InventoryFull { size } => format!("the inventory is full ({size} of {INVENTORY_LIMIT})"),
            Self::Equipped(k) => format!("{} is equipped", n(*k)),
            Self::OtherRider { item, rider } => {
                format!("{} is locked to the rider {}, not the equipped one", n(*item), n(*rider))
            }
            Self::NotSellable(k) => format!("{} cannot be sold", n(*k)),
            Self::NoSlot { kind, slot } => format!("no slot {slot} for items of kind {kind}"),
            Self::NoLevelToBuy(r) => format!("the rider {} has no level to buy now", n(*r)),
            Self::RiderNotOffered(r) => {
                format!("the rider {} is not offered: locked, and neither owned nor unlocked in the profile", n(*r))
            }
            Self::Record(e) => e.to_string(),
            Self::Made(why) => why.clone(),
            Self::NotABase { key, kind } => {
                format!("{} is of kind {kind}: an item is made from a suit, a board or gear", n(*key))
            }
        }
    }
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.named(&|_| None))
    }
}

impl std::error::Error for PackageError {}

impl From<CareerError> for PackageError {
    fn from(e: CareerError) -> Self {
        Self::Career(e)
    }
}

// PORT(choice): a package writes the profile only in the menus; during a ride every write is refused. The game's own
// writes are the menus' but the geotag pick-up's payment (0x82440238 from 0x82447CB8), and the results read the
// ride's start values (`money_previous`), so a write during a ride would be undone or doubled by them.
fn in_menus(fe: &FrontEnd) -> Result<(), PackageError> {
    if fe.in_drop { Err(PackageError::InRide) } else { Ok(()) }
}

pub(super) fn may_write(fe: &FrontEnd, by: &str) -> Result<(), PackageError> {
    in_menus(fe)?;
    fe.profile.package_record.can_add(by).map_err(PackageError::Record)
}

pub(super) fn wrote(fe: &mut FrontEnd, by: &str) {
    if fe.profile.package_record.add(by).is_ok() {
        fe.profile.package_wrote = true;
        fe.savemgr.package_wrote();
    }
}

// PORT(choice): a package's credits are shown at once: the FE manager's +0xA0 (0x82402000) not animated, so
// `USER_bank` (0x228) = `BILL`; animated it would add to `FE_BankAmount` (0x93), which only the results' and the
// store's bank animations count down. The money pack's pay-out (0x82527758) takes the flag from its caller.
fn credits_shown(fe: &FrontEnd, env: &mut FeEnv) {
    env.values.set_int(0x228, i32::try_from(fe.profile.credits()).unwrap_or(i32::MAX));
}

pub fn set_credits(fe: &mut FrontEnd, env: &mut FeEnv, value: i64, by: &str) -> Result<i64, PackageError> {
    may_write(fe, by)?;
    let delta = fe.profile.package_set_credits(value)?;
    credits_shown(fe, env);
    fe.note(format!("package: credits set to {value} ({delta:+}, the FE manager's +0xA0 not earned)"));
    wrote(fe, by);
    Ok(delta)
}

pub fn add_credits(fe: &mut FrontEnd, env: &mut FeEnv, amount: i64, by: &str) -> Result<i64, PackageError> {
    may_write(fe, by)?;
    let bank = fe.profile.package_add_credits(amount)?;
    credits_shown(fe, env);
    fe.note(format!("package: credits {amount:+} → {bank}"));
    wrote(fe, by);
    Ok(bank)
}

pub fn add_rider_xp(fe: &mut FrontEnd, rider: u32, amount: i64, by: &str) -> Result<i64, PackageError> {
    may_write(fe, by)?;
    let xp = fe.profile.package_add_rider_xp(&fe.career, rider, amount)?;
    fe.note(format!("package: rider {rider:#010x} XP {amount:+} → {xp} (+0x98 → 0x824A9A00)"));
    wrote(fe, by);
    Ok(xp)
}

pub fn set_rider_xp(fe: &mut FrontEnd, rider: u32, value: i64, by: &str) -> Result<i64, PackageError> {
    may_write(fe, by)?;
    let xp = fe.profile.package_set_rider_xp(&fe.career, &fe.rules, rider, value)?;
    fe.note(format!("package: rider {rider:#010x} XP set to {xp}"));
    wrote(fe, by);
    Ok(xp)
}

pub fn set_rider_level(fe: &mut FrontEnd, rider: u32, level: i64, by: &str) -> Result<i64, PackageError> {
    may_write(fe, by)?;
    let xp = fe.profile.package_set_rider_level(&fe.career, &fe.rules, rider, level)?;
    fe.note(format!("package: rider {rider:#010x} at level {level} ({xp} XP)"));
    wrote(fe, by);
    Ok(xp)
}

pub fn grant(fe: &mut FrontEnd, key: u32, by: &str) -> Result<Granted, PackageError> {
    may_write(fe, by)?;
    let g = fe.profile.package_grant(&fe.career, key)?;
    let mut inv = inv(fe);
    inv.mark_new(usize::try_from(g.kind).unwrap_or(usize::MAX), (g.key, 0));
    fe.equipment.inv = Some(inv);
    fe.note(format!("package: granted {key:#010x} (kind {}, Inventory_Add 0x824916F0)", g.kind));
    wrote(fe, by);
    Ok(g)
}

mod items;
mod screen;
pub use items::*;
pub use screen::*;
