use ssx_ridernet_proto::liveevents::{EventId, EventSetting};

use super::super::cache::Entry;
use super::super::clock::{self, Style};
use super::super::drops::{DropHandle, STATUS_FROM_TEMPLATE};
use super::super::run::{score_kind, set_pot};
use super::super::{LiveEvents, top_friends, ui};
use super::Screen;
use super::drop::{RACE_ICON, drop_title, peak_title};
use crate::game::activity::push::bracket_icon;
use crate::game::activity::welcome::bracket_name;
use crate::game::loc::{FormatArg, Localization, format_positional};

const MS_WEEK: u32 = 604_800_000;
const MS_DAY: u32 = 86_400_000;
const MS_HOUR: u32 = 3_600_000;
const MS_MINUTE: u32 = 60_000;

const DISALLOWED_GEAR: [EventSetting; 7] = [
    EventSetting::DisallowWingsuit,
    EventSetting::DisallowIceAxe,
    EventSetting::DisallowArmour,
    EventSetting::DisallowThermal,
    EventSetting::DisallowOxygen,
    EventSetting::DisallowHeadLamp,
    EventSetting::DisallowPulseGoggles,
];

fn duration(loc: &mut Localization, time: u32) -> (String, u32) {
    let weeks = time / MS_WEEK;
    let rest = time % MS_WEEK;
    let days = rest / MS_DAY;
    let rest = rest % MS_DAY;
    let hours = rest / MS_HOUR;
    let rest = rest % MS_HOUR;
    let minutes = rest / MS_MINUTE;
    let rest = rest % MS_MINUTE;
    let (key, n) = if weeks > 0 {
        ("TXT_DURATION_WEEKS", weeks)
    } else if days > 0 {
        ("TXT_DURATION_DAYS", days)
    } else if hours > 1 {
        ("TXT_DURATION_HOURS", hours)
    } else {
        ("TXT_DURATION_MINUTES", hours * 60 + minutes)
    };
    (format_positional(&loc.text(key), &[FormatArg::Int(i64::from(n))]), rest)
}

fn goal_icon(score: ssx_ridernet_proto::liveevents::ScoreId) -> &'static str {
    use ssx_ridernet_proto::liveevents::ScoreId;
    match score {
        ScoreId::Time => RACE_ICON,
        ScoreId::Views => "assets\\drop_selector_icons\\trick_icon.dds",
        ScoreId::Descended => "assets\\drop_selector_icons\\survive_icon.dds",
    }
}

impl LiveEvents {
    pub(super) fn active(&mut self, s: &mut Screen<'_>, handle: &DropHandle, status: i64, r: Entry) -> EventId {
        self.shown = true;
        let h2h = self.h2h_record(&r);
        if self.executable.runs_head_to_head() {
            s.values.set_bool(ui::IS_HEAD_TO_HEAD_EVENT, r.settings.contains(EventSetting::HeadToHead));
            let key = match r.countdown_speed {
                0 => "TXT_RELAXED",
                2 => "TXT_HYPER",
                _ => "TXT_STANDARD",
            };
            let text = s.loc.text(key);
            s.values.set_str(ui::SETTING_COUNT_DOWN_SPEED_H2H, text);
        }
        for (n, setting) in (1u32..).zip(DISALLOWED_GEAR) {
            if r.settings.contains(setting) {
                *s.gear_mask |= 1 << n;
            }
        }
        if r.max_gear_level > 0 {
            *s.level_limit = i64::from(r.max_gear_level) - 1;
        }
        let event_name = if r.name.is_empty() { "Public".to_string() } else { r.name.clone() };
        let v = &mut *s.values;
        v.set_str(ui::EVENT_NAME, event_name);
        v.set_str(ui::PEAK_NAME, peak_title(s.drops, s.career, handle));
        v.set_str(ui::DROP_NAME, drop_title(s.drops, handle.key()));
        v.set_bool(ui::DROP_DATA_ENABLED, true);
        v.set_int(ui::SCORE_ID, r.score as i32);
        v.set_bool(ui::IS_EVENT_TIME_ZERO, false);
        let (text, rest) = duration(s.loc, r.duration_ms);
        s.values.set_str(ui::DURATION, text);
        let remaining = clock::countdown(s.loc, rest, Style::Both);
        s.values.set_str(ui::REMAINING_TIME_TEXT, remaining);
        let total = clock::countdown(s.loc, r.duration_ms, Style::Short);
        s.values.set_str(ui::DURATION_TIME_TEXT, total);
        s.values.set_int(ui::REMAINING_TIME_STATE, clock::state(rest, r.duration_ms));
        s.values.set_int(ui::RESET_COST, r.ride_cost);
        s.values.set_int(ui::NEXT_BRACKET_SCORE, self.next.score as i32);
        self.settings_texts(s, status, &r);
        self.bracket_texts(s, &r);
        let v = &mut *s.values;
        v.set_bool(ui::SHOW_LEADER_GHOST, !r.settings.contains(EventSetting::HideLeaderGhost));
        v.set_bool(ui::SHOW_LEADERBOARD, !r.settings.contains(EventSetting::HideLeaderboard));
        for (id, setting) in (ui::DISALLOW_WINGSUIT..).zip(DISALLOWED_GEAR) {
            v.set_bool(id, r.settings.contains(setting));
        }
        v.set_bool(ui::DISALLOW_REWIND, r.settings.contains(EventSetting::DisallowRewind));
        v.set_int(ui::GEAR_LEVEL_RESTRICTION, i32::from(r.max_gear_level));
        set_pot(v, r.pool);
        v.set_str(ui::GOAL_HEADING_ICON, goal_icon(r.score));
        let (friends, users) = if h2h { (0, r.h2h_members) } else { (r.friends_competing, r.players) };
        v.set_int(ui::NUM_FRIENDS_COMPETING, friends as i32);
        v.set_int(ui::NUM_USERS, users as i32);
        v.set_int(ui::USER_POT_SHARE, r.share as i32);
        let held = self.held_brackets.as_ref().filter(|(event, _)| *event == r.event).map(|(_, list)| list.as_slice());
        top_friends::publish(s.values, s.loc, s.names, &r, held);
        s.values.set_int(ui::DROP_COST, r.entry_fee);
        s.values.set_bool(ui::DROP_IS_MEMBER, r.joined);
        let fee = s.loc.currency32(r.entry_fee, true);
        s.values.set_str(ui::DROP_COST_LOCALIZED, fee);
        let event = r.event;
        self.record = Some(r);
        event
    }
}

impl LiveEvents {
    fn settings_texts(&self, s: &mut Screen<'_>, status: i64, r: &Entry) {
        let from_template = status == STATUS_FROM_TEMPLATE;
        s.values.set_bool(ui::IS_CUSTOM_EVENT, from_template);
        s.values.set_bool(ui::IS_CUSTOM_SEED, false);
        if !from_template {
            return;
        }
        let yes_no = |hidden: bool| if hidden { "TXT_NO" } else { "TXT_YES" };
        let take_all = if r.settings.contains(EventSetting::WinnerTakeAll) {
            "TXT_WINNER_TAKES_ALL"
        } else {
            "TXT_STANDARD_BRACKET"
        };
        let network = match r.degs {
            0 => "TXT_FRIENDS_ONLY",
            1 => "TXT_FRIENDS_OF_FRIENDS",
            _ => "TXT_EVERYONE",
        };
        for (id, key) in [
            (ui::SETTING_WINNER_TAKE_ALL, take_all),
            (ui::SETTING_SHOW_GHOST, yes_no(r.settings.contains(EventSetting::HideLeaderGhost))),
            (ui::SETTING_NETWORK_SIZE, network),
            (ui::SETTING_REWIND_ENABLED, yes_no(r.settings.contains(EventSetting::DisallowRewind))),
        ] {
            let text = s.loc.text(key);
            s.values.set_str(id, text);
        }
    }

    fn bracket_texts(&self, s: &mut Screen<'_>, r: &Entry) {
        if r.settings.contains(EventSetting::HideLeaderboard) {
            s.values.set_int(ui::USER_BRACKET, 5);
            s.values.set_str(ui::USER_BRACKET_ICON, bracket_icon(5));
            let hidden = s.loc.text("TXT_HIDDEN");
            s.values.set_str(ui::USER_BRACKET_STRING, hidden.clone());
            s.values.set_str(ui::USER_POT_SHARE_LOCALIZED, hidden);
        } else {
            s.values.set_int(ui::USER_BRACKET, r.bracket as i32);
            s.values.set_str(ui::USER_BRACKET_ICON, bracket_icon(r.bracket));
            let name = s.loc.text(bracket_name(r.bracket));
            s.values.set_str(ui::USER_BRACKET_STRING, name);
            let share = s.loc.currency32(r.share as i32, true);
            s.values.set_str(ui::USER_POT_SHARE_LOCALIZED, share);
        }
        let kind = score_kind(r.score);
        let label = match kind {
            1 => "TXT_LE_RESULTS_BEST_VIEWS",
            2 => "TXT_LE_RESULTS_BEST_DISTANCE",
            _ => "TXT_LE_RESULTS_BEST_TIME",
        };
        let label = s.loc.text(label);
        s.values.set_str(ui::BEST_RESULT_LABEL, label);
        let best = crate::game::leaderboard::value_text(s.loc, kind as u8, r.best as i32, false);
        s.values.set_str(ui::USER_BEST_STRING, best);
    }
}
