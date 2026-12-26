use ssx_assets::career::{CareerDb, DropType};

use super::super::brackets::Next;
use super::super::cache::{EventCache, Generated};
use super::super::drops::{DropHandle, STATUS_CUSTOM};
use super::super::run::set_pot;
use super::super::{Leader, LiveEvents, ui};
use super::{DropRecords, Screen, TOP_FRIENDS, sums};
use crate::game::values::{UiValue, UiValues};

pub(super) const RACE_ICON: &str = "assets\\drop_selector_icons\\race_icon.dds";

impl LiveEvents {
    pub fn show_drop(&mut self, s: &mut Screen<'_>, key: u32) {
        self.ready = false;
        self.charge = false;
        self.record = None;
        self.leader = Leader::default();
        self.next = Next::default();
        let handle = s.drops.lookup(key);
        self.selected = if handle.valid() { handle } else { s.drops.lookup(0) };
        s.values.set(TOP_FRIENDS, UiValue::Friends(Vec::new()));
        self.shown = false;
        let record = s.drops.record(key);
        let status = record.map_or(0, |e| e.custom_status);
        let follow = if status == STATUS_CUSTOM {
            self.pending(s, key);
            None
        } else {
            let drop_type = record.map_or(DropType::None, |e| e.drop_type);
            match self.cache.copy_generated(&handle, drop_type) {
                Generated::Found(e) => {
                    let entry = e.clone();
                    Some(self.active(s, &handle, status, entry))
                }
                Generated::Last(e) => {
                    self.record = Some(e.clone());
                    self.no_event(s, &handle);
                    None
                }
                Generated::Untouched => {
                    self.no_event(s, &handle);
                    None
                }
            }
        };
        self.cache.follow(s.online, s.notifications, follow);
    }

    fn pending(&mut self, s: &mut Screen<'_>, key: u32) {
        custom_events(s.values, &self.cache, s.drops, key);
        let sums = sums::drop_sums(&self.cache, key, self.executable.runs_head_to_head());
        let v = &mut *s.values;
        v.set_str(ui::DROP_NAME, drop_title(s.drops, key));
        v.set_int(ui::NUM_USERS, sums.players as i32);
        set_pot(v, sums.pool);
        v.set_int(ui::NUM_USER_ACTIVE_EVENTS, sums.joined as i32);
        v.set_int(ui::NUM_LIVE_EVENTS, sums.events as i32);
        v.set_int(ui::NUM_FRIENDS_COMPETING, sums.friends_competing as i32);
        v.set_bool(ui::DROP_IS_MEMBER, false);
        v.set_bool(ui::IS_CUSTOM_EVENT, false);
        v.set_bool(ui::IS_CUSTOM_SEED, true);
        v.set_int(ui::DROP_COST, 0);
        v.set_bool(ui::HUD_EVENT_TIMER_ACTIVE, false);
        if self.executable.runs_head_to_head() {
            v.set_bool(ui::IS_HEAD_TO_HEAD_EVENT, false);
        }
    }

    fn no_event(&mut self, s: &mut Screen<'_>, handle: &DropHandle) {
        self.shown = false;
        let title = drop_title(s.drops, handle.key());
        let name = if title.is_empty() { String::new() } else { s.loc.text(title) };
        let v = &mut *s.values;
        v.set_str(ui::EVENT_NAME, name);
        v.set_str(ui::PEAK_NAME, peak_title(s.drops, s.career, handle));
        v.set_str(ui::DROP_NAME, title);
        v.set_bool(ui::DROP_DATA_ENABLED, false);
        v.set_int(ui::SCORE_ID, 0);
        for id in [ui::DURATION, ui::REMAINING_TIME_TEXT, ui::DURATION_TIME_TEXT] {
            v.set_str(id, "");
        }
        v.set_int(ui::REMAINING_TIME_STATE, 4);
        v.set_int(ui::RESET_COST, 0);
        v.set_int(ui::NEXT_BRACKET_SCORE, 0);
        v.set_int(ui::USER_BRACKET, -1);
        for id in [ui::USER_BRACKET_STRING, ui::BEST_RESULT_LABEL, ui::USER_BRACKET_ICON, ui::USER_BEST_STRING] {
            v.set_str(id, "");
        }
        v.set_bool(ui::SHOW_LEADER_GHOST, false);
        v.set_bool(ui::SHOW_LEADERBOARD, false);
        for id in ui::DISALLOW_WINGSUIT..=ui::DISALLOW_REWIND {
            v.set_bool(id, false);
        }
        v.set_int(ui::GEAR_LEVEL_RESTRICTION, 0);
        set_pot(v, 0);
        v.set_str(ui::GOAL_HEADING_ICON, RACE_ICON);
        v.set_int(ui::NUM_FRIENDS_COMPETING, 0);
        v.set_int(ui::NUM_USERS, 0);
        v.set_int(ui::USER_POT_SHARE, 0);
        v.set_str(ui::USER_POT_SHARE_LOCALIZED, "");
        v.set_int(ui::REMAINING_MS, 0);
        v.set_int(ui::DROP_COST, 0);
        v.set_bool(ui::DROP_IS_MEMBER, false);
        let free = s.loc.currency32(0, true);
        s.values.set_str(ui::DROP_COST_LOCALIZED, free);
    }
}

pub fn custom_events(values: &mut UiValues, cache: &EventCache, drops: &dyn DropRecords, drop: u32) {
    let mut keys = Vec::new();
    let mut names = Vec::new();
    for key in drops.order() {
        if cache.generated.parent(key) != drop {
            continue;
        }
        let drop_type = drops.record(key).map_or(DropType::None, |e| e.drop_type);
        if let Some(e) = cache.generated_entry(&drops.lookup(key), drop_type) {
            keys.push(i64::from(key));
            names.push(e.name.clone());
        }
    }
    values.set(ui::CUSTOM_EVENT_KEYS, UiValue::Ints(keys));
    values.set(ui::CUSTOM_EVENT_NAMES, UiValue::List(names));
}

pub(super) fn drop_title(drops: &dyn DropRecords, key: u32) -> &str {
    // PORT(choice): a drop without a `ge_drop` record (no `ui_drop` of the key, or none of its word) has an empty title
    // key, and its localised title is empty too: the console read the key from the zeroed default record (0x82365400
    // → 0x82EAA0D8), a null pointer that the string setter 0x823A1958 (strlen) and the localisation 0x8256A878 read
    // through; the selected key comes from the screens, so it is checked here.
    drops.title(key).unwrap_or("")
}

pub(super) fn peak_title<'c>(drops: &dyn DropRecords, career: &'c CareerDb, handle: &DropHandle) -> &'c str {
    // PORT(choice): a drop whose peak has no record shows an empty peak title: the console's lookup 0x8236D1A8 gives a
    // zeroed block there, whose title (+0x10) is a null pointer that the string setter 0x823A1958 (strlen) reads
    // through.
    career.peak(sums::peak_of(drops, career, handle)).map_or("", |p| p.title.as_str())
}
