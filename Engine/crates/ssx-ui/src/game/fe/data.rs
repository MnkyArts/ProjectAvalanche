use crate::game::hud::{DataField, DataObject};
use crate::game::liveevents::ui;

const fn f(value: u16, kind: u8, fmt: u8, name: &'static str) -> DataField {
    DataField { value, kind, name, fmt }
}

pub const FE_DATA: &[DataObject] = &[
    DataObject {
        name: "dp_busy_icon_data",
        literals: &[],
        statics: &[],
        fields: &[f(0x9A, 1, 0, "iconType"), f(0x9B, 4, 0, "message"), f(0x9C, 0, 0, "inLoadingScreen")],
    },
    DataObject { name: "dp_fedock_data", literals: &[], statics: &[], fields: &[f(0x11, 1, 0, "animationState")] },
    DataObject {
        name: "dp_fedock_busy_icon_status",
        literals: &[],
        statics: &[],
        fields: &[f(0x9A, 1, 0, "busyIconStatus")],
    },
    DataObject {
        name: "dp_bread_crumb_data",
        literals: &[],
        statics: &[],
        fields: &[f(0x32, 4, 0, "mode"), f(0x33, 4, 0, "screen")],
    },
    DataObject {
        name: "dp_background_transition",
        literals: &[],
        statics: &[],
        fields: &[f(0x2E, 1, 0, "transitionState")],
    },
    DataObject {
        name: "dp_globe_transition",
        literals: &[],
        statics: &[],
        fields: &[f(0xBB, 0, 0, "isGlobeTransitioning")],
    },
    DataObject {
        name: "dp_mode_exploredata",
        literals: &[],
        statics: &[("progressionHeading", "TXT_EXPLORE"), ("progressionText", "TXT_MAIN_MENU_EXPLORE_DESC")],
        fields: &[f(0x89, 0, 0, "isEnabled")],
    },
    DataObject {
        name: "dp_mode_campaigndata",
        literals: &[],
        statics: &[("progressionHeading", "TXT_CAMPAIGN"), ("progressionText", "TXT_MAIN_MENU_CAMPAIGN_DESC")],
        fields: &[f(0x40, 0, 0, "isEnabled"), f(0x45, 1, 0, "percentComplete")],
    },
    DataObject {
        name: "dp_range_exploredata",
        literals: &[],
        statics: &[],
        fields: &[
            f(0x8E, 0, 0, "isEnabled"),
            f(0x8D, 4, 3, "peakTitle"),
            f(0x8A, 4, 0, "peakAsset"),
            f(0x8C, 4, 3, "peakName"),
            f(0x8B, 4, 3, "peakDescription"),
        ],
    },
    DataObject {
        name: "dp_range_campaigndata",
        literals: &[],
        statics: &[],
        fields: &[
            f(0x46, 0, 0, "isEnabled"),
            f(0x44, 4, 3, "peakTitle"),
            f(0x41, 4, 0, "peakAsset"),
            f(0x43, 4, 3, "peakName"),
            f(0x42, 4, 3, "peakDescription"),
        ],
    },
    DataObject {
        name: "dp_drop_metadata",
        literals: &[],
        statics: &[],
        fields: &[
            f(0xB8, 10, 0, "dropPanel"),
            f(0xB5, 3, 0, "dropXPos"),
            f(0xB6, 3, 0, "dropYPos"),
            f(0xC6, 0, 0, "isRecommended"),
            f(0xCA, 4, 0, "recommendationTitle"),
            f(0xC7, 4, 0, "recommendationGamerpic"),
        ],
    },
    DataObject {
        name: "dp_campaign_drop_info",
        literals: &[],
        statics: &[("goalRaceHeading", "TXT_RIDERS"), ("rewardLabel", "TXT_EXPLORE_DROP_REWARD_LABEL")],
        fields: &[
            f(0x36, 0, 0, "isEnabled"),
            f(0x34, 1, 2, "bestScore"),
            f(0x35, 1, 1, "bestTime"),
            f(0x3E, 1, 0, "goalType"),
            f(0x4F, 4, 0, "dropDescription"),
            f(0x50, 0, 0, "completed"),
            f(0x53, 4, 0, "dropName"),
            f(0x48, 4, 0, "boardName"),
            f(0x4A, 4, 0, "kitName"),
            f(0x4C, 4, 0, "riderName"),
            f(0x4E, 1, 1, "requiredTime"),
            f(0x4D, 1, 2, "requiredScore"),
            f(0x54, 5, 4, "unlockItemList"),
            f(0x39, 5, 0, "goalDescTitles"),
            f(0x3A, 5, 0, "goalImages"),
            f(0x37, 4, 0, "dropDetailImage"),
            f(0x3C, 1, 2, "completionReward"),
            f(0x3B, 0, 0, "isDropH2H"),
            f(0x51, 0, 0, "isLocked"),
            f(0x71, 4, 0, "goalDescBody"),
            f(0x73, 4, 0, "goalHeading"),
        ],
    },
    DataObject {
        name: "dp_drop_exploredata",
        literals: &[],
        statics: &[],
        fields: &[
            f(0x7A, 8, 0, "leaderboard"),
            f(0x7B, 8, 0, "leaderboardGhosts"),
            f(0x90, 9, 0, "rivalPanel"),
            f(0x1C3, 0, 0, "recommendsIsRival"),
            f(0x7C, 4, 0, "leaderboardHeading"),
            f(0x80, 4, 0, "leaderboardRiderLabel"),
            f(0x81, 4, 0, "leaderboardScoreLabel"),
            f(0x7F, 0, 0, "resetLeaderboard"),
            f(0x82, 1, 0, "userRow"),
            f(0x7D, 4, 0, "leaderboardNextPage"),
            f(0x7E, 4, 0, "leaderboardPrevPage"),
            f(0xCA, 4, 0, "recommendationTitle"),
            f(0xC4, 4, 0, "recommendationBody"),
            f(0x22F, 1, 0, "onlineStatus"),
        ],
    },
    DataObject { name: "dp_live_event_feed", literals: &[], statics: &[], fields: &[f(0x1AC, 4, 0, "message")] },
    DataObject {
        name: "dp_mode_liveeventdata",
        literals: &[],
        statics: &[("progressionHeading", "TXT_GLOBAL_EVENT"), ("progressionText", "TXT_MAIN_MENU_GLOBAL_EVENTS_DESC")],
        fields: &[f(0x16F, 0, 0, "isEnabled"), f(0x176, 1, 0, "numLiveEvents"), f(0x175, 1, 0, "numFriendsCompeting")],
    },
    DataObject {
        name: "dp_range_liveeventdata",
        literals: &[],
        statics: &[
            ("numUsersLabel", "TXT_LIVEEVENT_NUM_USERS_LABEL"),
            ("potSizeLabel", "TXT_LIVE_EVENT_POT_SIZES"),
            ("friendColumnLabel", "TXT_LIVE_EVENT_TOP_FRIENDS"),
            ("statusColumnLabel", "TXT_LIVE_EVENT_STATUS"),
            ("numLiveEventsLabel", "TXT_LIVE_EVENT_EVENTS_IN_PROGRESS"),
            ("numUserActiveEventsLabel", "TXT_LIVE_EVENT_MY_ACTIVE_EVENTS"),
            ("numFriendsCompetingLabel", "TXT_LIVE_EVENT_FRIENDS_IN_EVENTS"),
        ],
        fields: &[
            f(0x17B, 0, 0, "isEnabled"),
            f(0x178, 1, 0, "numUsers"),
            f(0x179, 2, 2, "potSize"),
            f(0x176, 1, 0, "numLiveEvents"),
            f(0x177, 1, 0, "numUserActiveEvents"),
            f(0x17C, 11, 0, "topFriendsList"),
            f(0xC3, 4, 3, "rangeName"),
            f(0x175, 1, 0, "numFriendsCompeting"),
            f(0xBE, 4, 3, "peakName"),
        ],
    },
    DataObject { name: "dp_drop_liveeventdata", literals: &[], statics: DROP_LIVE_STATICS, fields: DROP_LIVE_FIELDS },
];

pub fn object(dp: &str) -> Option<&'static DataObject> {
    FE_DATA.iter().find(|o| o.name == dp)
}

const DROP_LIVE_STATICS: &[(&str, &str)] = &[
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
];

const DROP_LIVE_FIELDS: &[DataField] = &[
    f(0x153, 0, 0, "isEnabled"),
    f(0x193, 1, 0, "dropType"),
    f(0x59, 1, 0, "dropCost"),
    f(0x18F, 1, 1, "remainingTime"),
    f(0x16A, 4, 0, "leaderGamertag"),
    f(0x166, 4, 0, "remainingTimeString"),
    f(0x165, 4, 0, "durationTimeString"),
    f(0x167, 1, 0, "remainingTimeState"),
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
    f(0x22F, 1, 0, "onlineStatus"),
];

pub const DROP_LIVE_302: DataObject = DataObject {
    name: "dp_drop_liveeventdata",
    fields: DROP_LIVE_FIELDS_302,
    literals: &[("headToHeadIconPath", HEAD_TO_HEAD_ICON)],
    statics: DROP_LIVE_STATICS_302,
};

pub const HEAD_TO_HEAD_ICON: &str = "assets/drop_selector_icons/headtohead_icon.dds";

const DROP_LIVE_STATICS_302: &[(&str, &str)] = &[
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
];

const DROP_LIVE_FIELDS_302: &[DataField] = &[
    f(0x153, 0, 0, "isEnabled"),
    f(0x193, 1, 0, "dropType"),
    f(0x59, 1, 0, "dropCost"),
    f(0x18F, 1, 1, "remainingTime"),
    f(0x16A, 4, 0, "leaderGamertag"),
    f(0x166, 4, 0, "remainingTimeString"),
    f(0x165, 4, 0, "durationTimeString"),
    f(0x167, 1, 0, "remainingTimeState"),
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
    f(0x22F, 1, 0, "onlineStatus"),
];

#[cfg(test)]
mod tests {
    use super::object;

    fn fmt(name: &str) -> u8 {
        match name {
            "time" => 1,
            "currency" => 2,
            "loc" => 3,
            "billions" => 5,
            _ => 0,
        }
    }

    fn check(dp: &str, fields: &[(&str, u16, &str)], statics: &[(&str, &str)]) {
        let o = object(dp).expect("the object");
        let got: Vec<(&str, u16, u8)> = o.fields.iter().map(|f| (f.name, f.value, f.fmt)).collect();
        let want: Vec<(&str, u16, u8)> = fields.iter().map(|&(n, id, f)| (n, id, fmt(f))).collect();
        assert_eq!(got, want, "{dp}: the UI fields");
        let mut got_statics = o.statics.to_vec();
        let mut want_statics = statics.to_vec();
        got_statics.sort_unstable();
        want_statics.sort_unstable();
        assert_eq!(got_statics, want_statics, "{dp}: the constants");
    }

    #[test]
    fn the_mode_and_range_live_event_objects_follow_the_constructor() {
        let mode = [("isEnabled", 0x16F, ""), ("numLiveEvents", 0x176, ""), ("numFriendsCompeting", 0x175, "")];
        let mode_k =
            [("progressionHeading", "TXT_GLOBAL_EVENT"), ("progressionText", "TXT_MAIN_MENU_GLOBAL_EVENTS_DESC")];
        check("dp_mode_liveeventdata", &mode, &mode_k);
        let range = [
            ("isEnabled", 0x17B, ""),
            ("numUsers", 0x178, ""),
            ("potSize", 0x179, "currency"),
            ("numLiveEvents", 0x176, ""),
            ("numUserActiveEvents", 0x177, ""),
            ("topFriendsList", 0x17C, ""),
            ("rangeName", 0xC3, "loc"),
            ("numFriendsCompeting", 0x175, ""),
            ("peakName", 0xBE, "loc"),
        ];
        let range_k = [
            ("numUsersLabel", "TXT_LIVEEVENT_NUM_USERS_LABEL"),
            ("potSizeLabel", "TXT_LIVE_EVENT_POT_SIZES"),
            ("friendColumnLabel", "TXT_LIVE_EVENT_TOP_FRIENDS"),
            ("statusColumnLabel", "TXT_LIVE_EVENT_STATUS"),
            ("numLiveEventsLabel", "TXT_LIVE_EVENT_EVENTS_IN_PROGRESS"),
            ("numUserActiveEventsLabel", "TXT_LIVE_EVENT_MY_ACTIVE_EVENTS"),
            ("numFriendsCompetingLabel", "TXT_LIVE_EVENT_FRIENDS_IN_EVENTS"),
        ];
        check("dp_range_liveeventdata", &range, &range_k);
    }

    #[test]
    fn the_drop_live_event_object_follows_the_constructor() {
        let fields = [
            ("isEnabled", 0x153, ""),
            ("dropType", 0x193, ""),
            ("dropCost", 0x59, ""),
            ("remainingTime", 0x18F, "time"),
            ("leaderGamertag", 0x16A, ""),
            ("remainingTimeString", 0x166, ""),
            ("durationTimeString", 0x165, ""),
            ("remainingTimeState", 0x167, ""),
            ("leaderScore", 0x16B, ""),
            ("leaderTime", 0x16B, "time"),
            ("leaderDistance", 0x16B, ""),
            ("peakName", 0x18B, "loc"),
            ("dropName", 0x187, "loc"),
            ("eventName", 0x189, ""),
            ("numUsers", 0x178, ""),
            ("userPotShareLocalized", 0x179, "currency"),
            ("dropCostLocalized", 0x5A, ""),
            ("goalIcon", 0x15C, ""),
            ("duration", 0x190, ""),
            ("isCustomEvent", 0x156, ""),
            ("isCustomSeed", 0x157, ""),
            ("customEventPayoutValue", 0x158, ""),
            ("customEventGhostValue", 0x159, ""),
            ("customEventOpenToValue", 0x15A, ""),
            ("customEventRewindValue", 0x15B, ""),
            ("numLiveEvents", 0x176, "billions"),
            ("numUserActiveEvents", 0x177, "billions"),
            ("numFriendsCompeting", 0x175, ""),
            ("topFriendsList", 0x17C, ""),
            ("isUserAMember", 0x5B, ""),
            ("currentBracketValue", 0x17F, ""),
            ("currentBracketString", 0x182, ""),
            ("bracketBestResultValue", 0x17E, ""),
            ("bracketBestResultLabel", 0x180, ""),
            ("projectedEarnings", 0x184, ""),
            ("currentBracketIcon", 0x181, ""),
            ("onlineStatus", 0x22F, ""),
        ];
        let statics = [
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
        ];
        assert_eq!(fields.len() + statics.len(), 54);
        check("dp_drop_liveeventdata", &fields, &statics);
    }

    fn check_302(
        disc: &crate::game::hud::DataObject,
        tu: &crate::game::hud::DataObject,
        (after, added): (&str, [(&'static str, u16, u8, u8); 2]),
        (after_static, added_statics): (&str, &[(&'static str, &'static str)]),
    ) {
        let mut fields: Vec<_> = disc.fields.iter().map(|f| (f.name, f.value, f.kind, f.fmt)).collect();
        let at = fields.iter().position(|f| f.0 == after).expect("the row") + 1;
        fields.splice(at..at, added);
        assert_eq!(tu.fields.iter().map(|f| (f.name, f.value, f.kind, f.fmt)).collect::<Vec<_>>(), fields);
        let mut statics = disc.statics.to_vec();
        let at = statics.iter().position(|s| s.0 == after_static).expect("the constant") + 1;
        statics.splice(at..at, added_statics.iter().copied());
        assert_eq!(tu.statics, statics.as_slice());
        assert_eq!(tu.name, disc.name);
    }

    #[test]
    fn the_3_02_drop_live_event_object_adds_six_rows() {
        use super::{DROP_LIVE_302, HEAD_TO_HEAD_ICON};
        use crate::game::liveevents::ui;
        use crate::game::loc::{Language, Localization};
        use crate::game::plain::Plain;
        let disc = object("dp_drop_liveeventdata").expect("the disc's");
        let o = &DROP_LIVE_302;
        assert_eq!(o.fields.len() + o.statics.len() + o.literals.len(), 60);
        let added = [
            ("isHeadToHeadEvent", ui::IS_HEAD_TO_HEAD_EVENT, 0, 0),
            ("headToHeadCountDownSpeed", ui::SETTING_COUNT_DOWN_SPEED_H2H, 4, 0),
        ];
        let statics = [
            ("heatCostLabel", "TXT_LIVEEVENT_EVENT_HEAT_COST"),
            ("heatPaceLabel", "TXT_LIVEEVENT_EVENT_HEAT_TIMER"),
            ("headToHeadDescription", "TXT_H2H_EVENT_DESCRIPTION"),
        ];
        check_302(disc, o, ("numUserActiveEvents", added), ("customEventRewindLabel", &statics));
        assert_eq!(o.literals, [("headToHeadIconPath", HEAD_TO_HEAD_ICON)]);
        let mut loc = Localization::empty(Language::English);
        loc.add_port_string("TXT_H2H_EVENT_DESCRIPTION", "Race in heats").expect("a string");
        loc.add_port_string(HEAD_TO_HEAD_ICON, "not the path").expect("a string");
        let Plain::Record(rec) = o.plain(&crate::game::values::UiValues::new(), &mut loc) else { panic!("a record") };
        let get = |n: &str| rec.iter().find(|(k, _)| *k == n).map(|(_, v)| v.clone());
        assert_eq!(get("headToHeadDescription"), Some(Plain::str("Race in heats")));
        assert_eq!(get("headToHeadIconPath"), Some(Plain::str(HEAD_TO_HEAD_ICON)));
        assert_eq!(rec.len(), 60);
    }
}
