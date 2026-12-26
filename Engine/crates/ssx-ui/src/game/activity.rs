pub mod equipment;
#[cfg(test)]
mod feed_tests;
pub mod game_updates;
#[cfg(test)]
mod game_updates_tests;
pub mod joined;
pub mod push;
pub mod sponsored;
#[cfg(test)]
mod sponsored_tests;
pub mod sync;
#[cfg(test)]
mod tests;
pub mod wall;
pub mod wall_menu;
pub mod welcome;
pub mod while_out;

use ssx_assets::career::profile::Profile;
use ssx_ridernet_proto::util::ClientConfig;

use super::values::UiValues;

pub mod ui {
    use crate::game::value_names::ui_key;

    pub const GEOCACHE: u16 = ui_key("ACTIVITYFEED_whileoutgeocacheearnings");
    pub const GHOST: u16 = ui_key("ACTIVITYFEED_whileoutghostearnings");
    pub const GHOST_WINS: u16 = ui_key("ACTIVITYFEED_whileoutghostwins");
    pub const EVENTS: u16 = ui_key("ACTIVITYFEED_whileoutglobaleventearnings");
    pub const EVENTS_PAID: u16 = ui_key("ACTIVITYFEED_whileoutglobaleventearningsCached");
    pub const GEOCACHE_PAID: u16 = ui_key("ACTIVITYFEED_whileoutgeocacheearningsCached");
    pub const GHOST_PAID: u16 = ui_key("ACTIVITYFEED_whileoutghostearningsCached");
    pub const GHOST_CHALLENGES: u16 = ui_key("ACTIVITYFEED_whileoutghostchallenges");
    pub const BANK_ADJUSTMENT: u16 = ui_key("FE_BankAmount");
}

pub mod stat {
    pub const GHOST_NUM_EARNINGS: &str = "GhostNumEarnings";
    pub const GHOST_NUM_WINS: &str = "GhostNumWins";
    pub const NUM_EARNINGS_FROM_GLOBAL_EVENTS: &str = "NumEarningsFromGlobalEvents";
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub geocache: u32,
    pub ghost: u32,
    pub events: u32,
}

impl Counters {
    pub const fn from_words([geocache, ghost, events]: [u32; 3]) -> Self {
        Self { geocache, ghost, events }
    }

    pub const fn words(&self) -> [u32; 3] {
        [self.geocache, self.ghost, self.events]
    }

    pub const fn get(&self, which: u32) -> u32 {
        match which {
            0 => self.ghost,
            1 => self.geocache,
            2 => self.events,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Credit {
    pub category: u32,
    pub unk_word1: u32,
    pub amount: u32,
}

pub fn credit(values: &mut UiValues, counters: &mut Counters, profile: Option<&mut Profile>, credit: Credit) {
    let read = |id: u16| values.int(id) as u32;
    let (mut geocache, mut ghost, mut events) = (read(ui::GEOCACHE), read(ui::GHOST), read(ui::EVENTS));
    let amount = credit.amount;
    match credit.category {
        0 => {
            counters.ghost = counters.ghost.wrapping_add(amount);
            ghost = ghost.wrapping_add(amount);
        }
        1 => {
            counters.geocache = counters.geocache.wrapping_add(amount);
            geocache = geocache.wrapping_add(amount);
        }
        2 => {
            counters.events = counters.events.wrapping_add(amount);
            events = events.wrapping_add(amount);
        }
        _ => {}
    }
    values.set_int(ui::GEOCACHE, geocache as i32);
    values.set_int(ui::GHOST, ghost as i32);
    values.set_int(ui::EVENTS, events as i32);
    let Some(profile) = profile else { return };
    let amount = i64::from(amount.cast_signed());
    profile.add_credits(amount, true);
    crate::game::bank::adjust(values, amount);
}

// PORT(choice): of 0x824B3428's other inputs the port has none: the Xbox profile records 0x10000001 / 0x10000000 (bits
// 4 and 2 of +0x28, read through FUN_8249BD78) belong to the console's user profile, which a PC does not have, and the
// local map's `onlinepass` entry comes with the console's pass redemption (go_to_getonlinepass), which the port does
// not ship; the service sends the key clear (util.rs), so a signed-in player has the pass. The console had both.
pub fn online_pass(config: Option<&ClientConfig>) -> bool {
    config.and_then(|c| c.onlinepass_enabled) == Some(false)
}

pub fn store_changed(
    list: &mut sponsored::Sponsored,
    content: &crate::game::economy::content::ContentManager,
    loc: &mut crate::game::loc::Localization,
    licensed: &mut bool,
) -> String {
    use crate::game::economy::mainmenu;
    let summaries = mainmenu::summaries(content, loc);
    list.offers(&summaries, mainmenu::IMAGE_BASE);
    // PORT(choice): the check takes the branch of a valid pass, +0x0C = 1 and no `TXT_DAMAGED_ONLINEPASS_TITLE` popup:
    // the project owner left the Online Pass out together with EA's sign-in screens (decision of 2026-12-23, every
    // player holds the pass, `fe::ridernet::onlinepass::HELD`). The console read the ContentManager's records of the
    // pass offers 0x10000001 and 0x10000000 (bits 4 and 2 of each record's +0x28, 0x824B3558 / 0x824B35F4), the DIME
    // registry's `onlinepass` entry and the configuration's `onlinepass_enabled` (+0x66C): a bit 4 set +0x0C = 1
    // (0x824B369C) and, with the hub's own user (0x825050B0) and no request in flight (+4), asked Blaze Authentication
    // listEntitlements (0x824B4148, callback 0x824B2E80); without bit 4, the entry or a clear key gave +0x0C = 1
    // (0x824B3654); else a bit 2 opened the damaged-pass popup (0x82454768), and nothing set the byte.
    *licensed = true;
    format!(
        "{} store rows (0x8249CA60) of kind 1; 0x824B3428 at 0x82457FAC: a valid pass, the online pass byte +0x0C 1",
        summaries.len()
    )
}
