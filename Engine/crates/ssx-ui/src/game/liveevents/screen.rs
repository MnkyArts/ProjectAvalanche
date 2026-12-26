mod active;
mod area;
mod drop;
pub mod sums;

pub use area::friend_rows;
pub use drop::custom_events;

use std::collections::BTreeMap;

use ssx_assets::career::quick_select::QuickSelectDrop;
use ssx_assets::career::{CareerDb, Event};
use ssx_ridernet_proto::online::Online;

use super::drops::{DropHandle, UiDropClass, UiDrops, fe_lookup, fe_title};
use super::top_friends::TOP_FRIENDS;
use super::{LiveEvents, ui};
use crate::game::friends::lists::Names;
use crate::game::loc::Localization;
use crate::game::notifications::Notifications;
use crate::game::values::UiValues;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Range(u32),
    Peak(u32),
    Drop(u32),
    Other(i32),
}

pub trait DropRecords {
    fn record(&self, key: u32) -> Option<&Event>;
    fn order(&self) -> Vec<u32>;
    fn lookup(&self, key: u32) -> DropHandle;
    fn title(&self, key: u32) -> Option<&str>;
}

impl<T: UiDrops + ?Sized> DropRecords for T {
    fn record(&self, key: u32) -> Option<&Event> {
        UiDrops::record(self, key)
    }

    fn order(&self) -> Vec<u32> {
        UiDrops::order(self)
    }

    fn lookup(&self, key: u32) -> DropHandle {
        UiDrops::lookup(self, key)
    }

    fn title(&self, key: u32) -> Option<&str> {
        UiDrops::title(self, key)
    }
}

pub struct FeRecords<'a> {
    pub career: &'a CareerDb,
    pub quick: &'a BTreeMap<u32, QuickSelectDrop>,
    pub class: &'a UiDropClass,
}

impl DropRecords for FeRecords<'_> {
    fn record(&self, key: u32) -> Option<&Event> {
        self.career.event(key)
    }

    fn order(&self) -> Vec<u32> {
        let keys: Vec<u32> = self.career.events.iter().chain(&self.career.runtime_events).map(|e| e.key).collect();
        ssx_assets::career::globe::focus::class_order(&keys, self.class.capacity)
    }

    fn lookup(&self, key: u32) -> DropHandle {
        fe_lookup(self.career, self.quick, key)
    }

    fn title(&self, key: u32) -> Option<&str> {
        fe_title(self.career, &self.lookup(key))
    }
}

pub struct Screen<'a> {
    pub values: &'a mut UiValues,
    pub loc: &'a mut Localization,
    pub drops: &'a dyn DropRecords,
    pub career: &'a CareerDb,
    pub online: &'a mut dyn Online,
    pub notifications: &'a Notifications,
    pub names: &'a Names,
    pub gear_mask: &'a mut u32,
    pub level_limit: &'a mut i64,
}

impl LiveEvents {
    pub fn select_node(&mut self, s: &mut Screen<'_>, selection: Selection) {
        s.values.set_bool(ui::MODE_DATA_ENABLED, false);
        s.values.set_bool(ui::RANGE_DATA_ENABLED, false);
        s.values.set_bool(ui::DROP_DATA_ENABLED, false);
        self.cache.listener = true;
        let (drops, career) = (s.drops, s.career);
        match selection {
            Selection::Drop(key) => {
                s.values.set_bool(ui::HUD_EVENT_TIMER_ACTIVE, true);
                self.show_drop(s, key);
                let handle = drops.lookup(key);
                if handle.valid() {
                    let peak = sums::peak_of(drops, career, &handle);
                    self.cache.follow_matching(|e| sums::peak_of(drops, career, &e.drop) == peak);
                }
            }
            Selection::Range(key) => {
                self.show_range(s, key);
                self.cache.follow_matching(|e| sums::in_range(drops, career, e, key));
            }
            Selection::Peak(key) => {
                self.show_peak(s, key);
                self.cache.follow_matching(|e| sums::peak_of(drops, career, &e.drop) == key);
            }
            Selection::Other(_) => {}
        }
    }
}
