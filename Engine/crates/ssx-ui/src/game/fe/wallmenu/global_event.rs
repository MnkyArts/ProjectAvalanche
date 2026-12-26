use crate::game::activity::push::bracket_icon;
use crate::game::activity::wall_menu::Entry;
use crate::game::activity::welcome::bracket_name;
use crate::game::fe::FrontEnd;
use crate::game::hud::{DataField, DataObject};
use crate::game::liveevents::ui;
use crate::game::loc::Localization;
use crate::game::plain::Plain;
use crate::game::values::UiValues;

pub const GE_PUBLISH: &str = "ge_publish_items_id";
pub const GLOBAL_EVENT_DATA: &str = "globalEventData";

const fn f(value: u16, kind: u8, fmt: u8, name: &'static str) -> DataField {
    DataField { value, kind, name, fmt }
}

pub const GE_PUBLISH_ITEMS: DataObject = DataObject {
    name: GE_PUBLISH,
    fields: &[
        f(0x153, 0, 0, "isEnabled"),
        f(0x193, 1, 0, "dropType"),
        f(0x59, 1, 0, "dropCost"),
        f(0x16A, 4, 0, "leaderGamertag"),
        f(0x16B, 1, 0, "leaderScore"),
        f(0x16B, 1, 1, "leaderTime"),
        f(0x16B, 1, 0, "leaderDistance"),
        f(0x18B, 4, 3, "peakName"),
        f(0x187, 4, 3, "dropName"),
        f(0x189, 4, 0, "eventName"),
        f(0x178, 1, 0, "numUsers"),
        f(0x179, 2, 2, "userPotShareLocalized"),
        f(0x5A, 4, 0, "dropCostLocalized"),
        f(0x15C, 4, 0, "goalIcon"),
        f(0x190, 4, 0, "duration"),
        f(0x156, 0, 0, "isCustomEvent"),
        f(0x157, 0, 0, "isCustomSeed"),
        f(0x158, 4, 0, "customEventPayoutValue"),
        f(0x159, 4, 0, "customEventGhostValue"),
        f(0x15A, 4, 0, "customEventOpenToValue"),
        f(0x15B, 4, 0, "customEventRewindValue"),
        f(0x176, 1, 5, "numLiveEvents"),
        f(0x177, 1, 5, "numUserActiveEvents"),
        f(0x175, 1, 0, "numFriendsCompeting"),
        f(0x17C, 11, 0, "topFriendsList"),
        f(0x5B, 0, 0, "isUserAMember"),
        f(0x17F, 1, 0, "currentBracketValue"),
        f(0x182, 4, 0, "currentBracketString"),
        f(0x17E, 4, 0, "bracketBestResultValue"),
        f(0x180, 4, 0, "bracketBestResultLabel"),
        f(0x184, 4, 0, "projectedEarnings"),
        f(0x181, 4, 0, "currentBracketIcon"),
    ],
    literals: &[],
    statics: &[
        ("numUsersLabel", "TXT_LIVEEVENT_NUM_USERS_LABEL"),
        ("rewardLabel", "TXT_LIVEEVENT_DROP_REWARD_LABEL"),
        ("entryFeeLabel", "TXT_LIVEEVENT_DROP_ENTRY_FEE_LABEL"),
        ("eventDurationLabel", "TXT_LIVEEVENT_EVENTDURATION"),
        ("timeRemainingLabel", "TXT_TIME_REMAINING_COLON"),
        ("eventOverLabel", "TXT_LIVEEVENT_EVENT_OVER"),
        ("eventsInProgressLabel", "TXT_LIVE_EVENT_EVENTS_IN_PROGRESS"),
        ("activeEventsLabel", "TXT_LIVE_EVENT_MY_ACTIVE_EVENTS"),
        ("customEventPayoutLabel", "TXT_LIVEEVENT_EVENT_PAYOUT"),
        ("customEventGhostLabel", "TXT_LIVEEVENT_EVENT_GHOST_LEADER_VISIBLE"),
        ("customEventOpenToLabel", "TXT_LIVEEVENT_EVENT_OPEN_TO"),
        ("customEventRewindLabel", "TXT_LIVEEVENT_EVENT_REWIND_ENABLED"),
        ("numFriendsCompetingLabel", "TXT_LIVE_EVENT_FRIENDS_IN_EVENTS"),
        ("leaderboardHeading", "TXT_LIVE_EVENT_BRACKET_STANDINGS"),
        ("topFriendsHeading", "TXT_LIVE_EVENT_TOP_FRIENDS"),
        ("currentBracketLabel", "TXT_LE_RESULTS_CURRENT_BRACKET"),
        ("projectedEarningsLabel", "TXT_LE_LEADERBOARD_HDR_EARNINGS"),
    ],
};

pub const GE_PUBLISH_ITEMS_302: DataObject = DataObject {
    name: GE_PUBLISH,
    fields: &[
        f(0x153, 0, 0, "isEnabled"),
        f(0x193, 1, 0, "dropType"),
        f(0x59, 1, 0, "dropCost"),
        f(0x16A, 4, 0, "leaderGamertag"),
        f(0x16B, 1, 0, "leaderScore"),
        f(0x16B, 1, 1, "leaderTime"),
        f(0x16B, 1, 0, "leaderDistance"),
        f(0x18B, 4, 3, "peakName"),
        f(0x187, 4, 3, "dropName"),
        f(0x189, 4, 0, "eventName"),
        f(0x178, 1, 0, "numUsers"),
        f(0x179, 2, 2, "userPotShareLocalized"),
        f(0x5A, 4, 0, "dropCostLocalized"),
        f(0x15C, 4, 0, "goalIcon"),
        f(0x190, 4, 0, "duration"),
        f(0x156, 0, 0, "isCustomEvent"),
        f(0x157, 0, 0, "isCustomSeed"),
        f(0x158, 4, 0, "customEventPayoutValue"),
        f(0x159, 4, 0, "customEventGhostValue"),
        f(0x15A, 4, 0, "customEventOpenToValue"),
        f(0x15B, 4, 0, "customEventRewindValue"),
        f(0x176, 1, 5, "numLiveEvents"),
        f(0x177, 1, 5, "numUserActiveEvents"),
        f(ui::IS_HEAD_TO_HEAD_EVENT, 0, 0, "isHeadToHeadEvent"),
        f(ui::SETTING_COUNT_DOWN_SPEED_H2H, 4, 0, "headToHeadCountDownSpeed"),
        f(0x175, 1, 0, "numFriendsCompeting"),
        f(0x17C, 11, 0, "topFriendsList"),
        f(0x5B, 0, 0, "isUserAMember"),
        f(0x17F, 1, 0, "currentBracketValue"),
        f(0x182, 4, 0, "currentBracketString"),
        f(0x17E, 4, 0, "bracketBestResultValue"),
        f(0x180, 4, 0, "bracketBestResultLabel"),
        f(0x184, 4, 0, "projectedEarnings"),
        f(0x181, 4, 0, "currentBracketIcon"),
    ],
    literals: &[("headToHeadIconPath", crate::game::fe::data::HEAD_TO_HEAD_ICON)],
    statics: &[
        ("numUsersLabel", "TXT_LIVEEVENT_NUM_USERS_LABEL"),
        ("rewardLabel", "TXT_LIVEEVENT_DROP_REWARD_LABEL"),
        ("entryFeeLabel", "TXT_LIVEEVENT_DROP_ENTRY_FEE_LABEL"),
        ("eventDurationLabel", "TXT_LIVEEVENT_EVENTDURATION"),
        ("timeRemainingLabel", "TXT_TIME_REMAINING_COLON"),
        ("eventOverLabel", "TXT_LIVEEVENT_EVENT_OVER"),
        ("eventsInProgressLabel", "TXT_LIVE_EVENT_EVENTS_IN_PROGRESS"),
        ("activeEventsLabel", "TXT_LIVE_EVENT_MY_ACTIVE_EVENTS"),
        ("customEventPayoutLabel", "TXT_LIVEEVENT_EVENT_PAYOUT"),
        ("customEventGhostLabel", "TXT_LIVEEVENT_EVENT_GHOST_LEADER_VISIBLE"),
        ("customEventOpenToLabel", "TXT_LIVEEVENT_EVENT_OPEN_TO"),
        ("customEventRewindLabel", "TXT_LIVEEVENT_EVENT_REWIND_ENABLED"),
        ("heatCostLabel", "TXT_LIVEEVENT_EVENT_HEAT_COST"),
        ("heatPaceLabel", "TXT_LIVEEVENT_EVENT_HEAT_TIMER"),
        ("headToHeadDescription", "TXT_H2H_EVENT_DESCRIPTION"),
        ("numFriendsCompetingLabel", "TXT_LIVE_EVENT_FRIENDS_IN_EVENTS"),
        ("leaderboardHeading", "TXT_LIVE_EVENT_BRACKET_STANDINGS"),
        ("topFriendsHeading", "TXT_LIVE_EVENT_TOP_FRIENDS"),
        ("currentBracketLabel", "TXT_LE_RESULTS_CURRENT_BRACKET"),
        ("projectedEarningsLabel", "TXT_LE_LEADERBOARD_HDR_EARNINGS"),
    ],
};

pub fn items(fe: &FrontEnd) -> &'static DataObject {
    if fe.executable.runs_head_to_head() { &GE_PUBLISH_ITEMS_302 } else { &GE_PUBLISH_ITEMS }
}

pub fn registered(fe: &FrontEnd) -> bool {
    fe.wall_menu.active && fe.wall_menu.mode == 3
}

pub fn build(fe: &mut FrontEnd, values: &UiValues, loc: &mut Localization) -> Plain {
    let built = items(fe).plain(values, loc);
    fe.wall_menu.kept = Some(built.clone());
    fe.wall_menu.kept_new = true;
    built
}

pub fn check(fe: &mut FrontEnd, values: &UiValues, loc: &mut Localization) -> Option<Plain> {
    (registered(fe) && items(fe).dirty(values)).then(|| build(fe, values, loc))
}

fn set(o: &mut Plain, name: &'static str, v: Plain) {
    if let Plain::Record(fields) = o {
        match fields.iter_mut().find(|(k, _)| *k == name) {
            Some(f) => f.1 = v,
            None => fields.push((name, v)),
        }
    }
}

pub fn finished_members(kept: &mut Plain, e: &Entry, loc: &mut Localization) {
    set(kept, "isPastGlobalEvent", Plain::Bool(true));
    set(kept, "isUserAMember", Plain::Bool(true));
    set(kept, "currentBracketValue", Plain::int(e.bracket.cast_signed()));
    set(kept, "currentBracketIcon", Plain::Str(bracket_icon(e.bracket)));
    set(kept, "currentBracketLabel", Plain::Str(loc.text("TXT_LE_RESULTS_TITLE1")));
    set(kept, "currentBracketString", Plain::Str(String::new()));
    set(kept, "bracketBestResultLabel", Plain::Str(loc.text("TXT_LE_LEADERBOARD_HDR_BRACKET")));
    set(kept, "bracketBestResultValue", Plain::Str(loc.text(bracket_name(e.bracket))));
    set(kept, "projectedEarningsLabel", Plain::Str(loc.text("TXT_LE_RESULTS_FINAL_EARNINGS")));
    set(kept, "projectedEarnings", Plain::Str(loc.currency32(e.earned.cast_signed(), true)));
}
