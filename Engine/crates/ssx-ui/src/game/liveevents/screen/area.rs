use std::collections::BTreeSet;

use ssx_ridernet_proto::EntityId;

use super::super::run::set_pot;
use super::super::{LiveEvents, ui};
use super::sums::{self, Sums};
use super::{Screen, TOP_FRIENDS};
use crate::game::fe::pads::USER_CONTROLLER_ID;
use crate::game::friends::lists::Names;
use crate::game::values::{FriendRow, UiValue, UiValues};

impl LiveEvents {
    pub fn show_range(&mut self, s: &mut Screen<'_>, range: u32) {
        let found = s.career.range(range).is_some();
        let tu302 = self.executable.runs_head_to_head();
        self.area(s, found, |cache, s| sums::range_sums(cache, s.drops, s.career, range, tu302));
    }

    pub fn show_peak(&mut self, s: &mut Screen<'_>, peak: u32) {
        let tu302 = self.executable.runs_head_to_head();
        self.area(s, true, |cache, s| sums::peak_sums(cache, s.drops, s.career, peak, tu302));
    }

    fn area(
        &mut self,
        s: &mut Screen<'_>,
        found: bool,
        walk: impl FnOnce(&super::super::cache::EventCache, &Screen<'_>) -> Sums,
    ) {
        s.values.set_bool(ui::MODE_DATA_ENABLED, false);
        s.values.set_bool(ui::RANGE_DATA_ENABLED, found);
        s.values.set_bool(ui::DROP_DATA_ENABLED, false);
        self.cache.follow(s.online, s.notifications, None);
        let sums = walk(&self.cache, s);
        s.values.set_int(ui::NUM_USERS, sums.players as i32);
        set_pot(s.values, sums.pool);
        s.values.set_int(ui::NUM_USER_ACTIVE_EVENTS, sums.joined as i32);
        s.values.set_int(ui::NUM_LIVE_EVENTS, sums.events as i32);
        s.values.set_int(ui::NUM_FRIENDS_COMPETING, sums.friends_competing as i32);
        friend_rows(s.values, s.names, &sums.friends);
    }

    pub fn mode_changed(&mut self, values: &mut UiValues, mode: i32) {
        let events = mode == 3;
        values.set_bool(ui::MODE_DATA_ENABLED, events);
        values.set_bool(ui::RANGE_DATA_ENABLED, false);
        values.set_bool(ui::DROP_DATA_ENABLED, false);
        if events {
            self.joined_count = sums::joined_entries(&self.cache);
        }
    }
}

pub fn friend_rows(values: &mut UiValues, names: &Names, friends: &BTreeSet<EntityId>) {
    let controller = values.int(USER_CONTROLLER_ID) as u32;
    let rows = friends
        .iter()
        .map(|id| {
            let name = names.get(id.get()).unwrap_or("");
            FriendRow {
                icon: format!("img://gamerpic://{controller}_{name}_0.dds"),
                name: name.to_string(),
                ..FriendRow::default()
            }
        })
        .collect();
    values.set(TOP_FRIENDS, UiValue::Friends(rows));
}
