use ssx_assets::career::data::{Drop, Peak, Range};
use ssx_assets::career::{CareerDb, DropType};
use ssx_formats::attrib::fnv1;
use ssx_ridernet_proto::liveevents::{EventId, EventSetting, EventSettings, ScoreId, SubscribeBrackets};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{AccountName, Endpoint, EntityId};

use super::super::cache::Entry;
use super::super::drops::{DropHandle, Records, STATUS_CUSTOM, STATUS_FROM_TEMPLATE, record};
use super::super::screen::{Screen, Selection, sums};
use super::super::{LiveEvents, ui};
use super::manager::record as event_data;
use crate::game::friends::Friends;
use crate::game::loc::{Language, Localization};
use crate::game::notifications::Notifications;
use crate::game::values::UiValues;

const CUSTOM: u32 = 0xC0;
const EXPLORE: u32 = 0x10;
const GEN_A: u32 = 0x9001;
const GEN_B: u32 = 0x9002;
const GE_CUSTOM: u32 = 0x1C0;
const GE_EXPLORE: u32 = 0x110;
const RANGE: u32 = 0x77;

fn id(v: u64) -> EntityId {
    EntityId::new(v).expect("an id")
}

fn peak_key() -> u32 {
    fnv1(b"peak_a")
}

struct Fixture {
    m: LiveEvents,
    values: UiValues,
    loc: Localization,
    drops: Records,
    career: CareerDb,
    online: Scripted,
    notes: Notifications,
    friends: Friends,
    mask: u32,
    level: i64,
}

impl Fixture {
    fn new() -> Self {
        let mut drops = Records {
            events: vec![
                record(CUSTOM, GE_CUSTOM, DropType::Custom, 2, STATUS_CUSTOM),
                record(EXPLORE, GE_EXPLORE, DropType::Explore, 2, 0),
            ],
            runtime: vec![
                record(GEN_A, GE_CUSTOM, DropType::Custom, 2, STATUS_FROM_TEMPLATE),
                record(GEN_B, GE_CUSTOM, DropType::Custom, 2, STATUS_FROM_TEMPLATE),
            ],
            ..Records::default()
        };
        drops.titles.extend([(GE_CUSTOM, "TXT_NM_DRP_C".to_string()), (GE_EXPLORE, "TXT_NM_DRP_E".to_string())]);
        let ge = |key, title: &str| Drop {
            key,
            track: String::new(),
            track_key: 0,
            peak: "peak_a".into(),
            title: title.into(),
            selectable: true,
            difficulty: 0,
        };
        let career = CareerDb {
            drops: vec![ge(GE_CUSTOM, "TXT_NM_DRP_C"), ge(GE_EXPLORE, "TXT_NM_DRP_E")],
            peaks: vec![Peak {
                key: peak_key(),
                name: "peak_a".into(),
                range: RANGE,
                title: "TXT_NM_PEA_A".into(),
                info: String::new(),
                image: String::new(),
                selectable: true,
                campaign_type: 1,
                unk_flag: false,
                unk_floats: [0.0; 3],
            }],
            ranges: vec![Range {
                key: RANGE,
                name: "range_a".into(),
                title: String::new(),
                movie: String::new(),
                unk_index: 1,
                selectable: true,
            }],
            ..CareerDb::default()
        };
        let mut f = Fixture {
            m: LiveEvents::default(),
            values: UiValues::new(),
            loc: Localization::empty(Language::English),
            drops,
            career,
            online: Scripted::new(),
            notes: Notifications::default(),
            friends: Friends::default(),
            mask: 0,
            level: -1,
        };
        let member = |v: u64, name: &str| ssx_ridernet_proto::association::ListMember {
            entity: id(v),
            name: AccountName::try_from(name.to_owned()).expect("a name"),
        };
        let lists = vec![member(31, "ann"), member(32, "bob")];
        f.friends.lists.file(ssx_ridernet_proto::association::FriendLists { friends: lists, pending: Vec::new() });
        f.friends.names.rebuild(&f.friends.lists);
        f.values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 1);
        f.m.cache.answered = true;
        f.m.cache.entries = vec![entry(21, GEN_A, 3, 500, true, &[31, 32]), entry(22, GEN_B, 4, 700, false, &[32, 33])];
        f.m.cache.generated.parent.extend([(GEN_A, CUSTOM), (GEN_B, CUSTOM)]);
        f
    }

    fn screen<R>(&mut self, f: impl FnOnce(&mut LiveEvents, &mut Screen<'_>) -> R) -> R {
        let mut s = Screen {
            values: &mut self.values,
            loc: &mut self.loc,
            drops: &self.drops,
            career: &self.career,
            online: &mut self.online,
            notifications: &self.notes,
            names: &self.friends.names,
            gear_mask: &mut self.mask,
            level_limit: &mut self.level,
        };
        f(&mut self.m, &mut s)
    }

    fn subscribed(&self) -> usize {
        self.online.sent().iter().filter(|s| s.path == SubscribeBrackets::PATH).count()
    }
}

fn entry(event: u32, drop: u32, players: u32, pool: i64, joined: bool, friends: &[u64]) -> Entry {
    let mut e = Entry::from_record(&event_data(event, CUSTOM, ScoreId::Views, 250, 100, 9000));
    e.name = format!("e{event}");
    e.drop = DropHandle { collection: drop, run_time: true, word: GE_CUSTOM };
    e.players = players;
    e.pool = pool;
    e.joined = joined;
    e.friends_competing = friends.len() as u32;
    e.friends.extend(friends.iter().map(|&f| (id(f), 100)));
    e
}

#[test]
fn a_drop_with_an_event_writes_the_event_s_values() {
    let mut f = Fixture::new();
    let time = 2 * 86_400_000 + 3 * 3_600_000 + 4 * 60_000 + 5_000;
    {
        let e = &mut f.m.cache.entries[0];
        e.settings = EventSettings::from_bits(0x8811).expect("settings");
        e.max_gear_level = 3;
        e.name = "Rally".into();
        e.bracket = 1;
        e.share = 40;
        e.best = 1234;
        e.degs = 1;
        e.duration_ms = time;
    }
    f.screen(|m, s| m.select_node(s, Selection::Drop(GEN_A)));
    let v = &f.values;
    assert!(f.m.shown && !f.m.ready && !f.m.charge);
    assert_eq!(f.m.event(), EventId::new(21));
    assert_eq!((f.mask, f.level), ((1 << 1) | (1 << 5), 2), "wingsuit → type 1, oxygen → type 5; GLVL − 1");
    assert_eq!(
        (v.str(ui::EVENT_NAME), v.str(ui::PEAK_NAME), v.str(ui::DROP_NAME)),
        ("Rally", "TXT_NM_PEA_A", "TXT_NM_DRP_C")
    );
    assert!(v.bool(ui::DROP_DATA_ENABLED) && v.bool(ui::HUD_EVENT_TIMER_ACTIVE) && !v.bool(ui::IS_EVENT_TIME_ZERO));
    assert_eq!(v.int(ui::SCORE_ID), 1);
    assert_eq!(v.str(ui::DURATION), "TXT_DURATION_DAYS");
    let mut loc = Localization::empty(Language::English);
    use super::super::clock::{Style, countdown, state};
    assert_eq!(v.str(ui::REMAINING_TIME_TEXT), countdown(&mut loc, 5_000, Style::Both), "TIME mod 60 000");
    assert_eq!(v.str(ui::DURATION_TIME_TEXT), countdown(&mut loc, time, Style::Short));
    assert_eq!(v.int(ui::REMAINING_TIME_STATE), state(5_000, time));
    assert_eq!((v.int(ui::RESET_COST), v.int(ui::NEXT_BRACKET_SCORE)), (250, -1));
    assert!(v.bool(ui::IS_CUSTOM_EVENT) && !v.bool(ui::IS_CUSTOM_SEED));
    let texts =
        [ui::SETTING_WINNER_TAKE_ALL, ui::SETTING_SHOW_GHOST, ui::SETTING_NETWORK_SIZE, ui::SETTING_REWIND_ENABLED]
            .map(|id| v.str(id));
    assert_eq!(texts, ["TXT_WINNER_TAKES_ALL", "TXT_NO", "TXT_FRIENDS_OF_FRIENDS", "TXT_YES"]);
    assert_eq!((v.int(ui::USER_BRACKET), v.str(ui::USER_BRACKET_STRING)), (1, "TXT_BRACKETNAME_1"));
    assert_eq!(v.str(ui::USER_BRACKET_ICON), "assets/results_Icons/GE_platinum.dds");
    assert_eq!(v.str(ui::USER_POT_SHARE_LOCALIZED), loc.currency(40, true));
    assert_eq!(v.str(ui::BEST_RESULT_LABEL), "TXT_LE_RESULTS_BEST_VIEWS");
    assert_eq!(v.str(ui::USER_BEST_STRING), crate::game::leaderboard::value_text(&mut loc, 1, 1234, false));
    let gear: Vec<bool> = (ui::DISALLOW_WINGSUIT..=ui::DISALLOW_REWIND).map(|id| v.bool(id)).collect();
    assert_eq!(gear, [true, false, false, false, true, false, false, false]);
    assert!(!v.bool(ui::SHOW_LEADER_GHOST) && v.bool(ui::SHOW_LEADERBOARD));
    assert_eq!((v.int(ui::GEAR_LEVEL_RESTRICTION), v.long(ui::POT_SIZE)), (3, 500));
    assert_eq!(v.str(ui::GOAL_HEADING_ICON), "assets\\drop_selector_icons\\trick_icon.dds");
    assert_eq!((v.int(ui::NUM_FRIENDS_COMPETING), v.int(ui::NUM_USERS), v.int(ui::USER_POT_SHARE)), (2, 3, 40));
    let names: Vec<&str> =
        v.friend_rows(super::super::top_friends::TOP_FRIENDS).iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["ann", "bob"], "0x82425F88 over the record's friends");
    assert_eq!((v.int(ui::DROP_COST), v.bool(ui::DROP_IS_MEMBER)), (100, true));
    assert_eq!(v.str(ui::DROP_COST_LOCALIZED), loc.currency(100, true));
    assert_eq!(f.m.cache.current, EventId::new(21));
    assert_eq!(f.subscribed(), 1);
    assert_eq!(f.m.cache.active, [EventId::new(21), EventId::new(22)].map(|e| e.expect("id")), "both on the peak");
    assert!(f.m.cache.listener);
}

#[test]
fn a_hidden_leaderboard_hides_the_bracket_and_status_0_writes_no_settings() {
    let mut f = Fixture::new();
    f.loc.add_port_string("TXT_DURATION_MINUTES", "%1d min").expect("a test string");
    f.drops.runtime[0].custom_status = 0;
    f.m.cache.entries[0].settings = EventSettings::from_bits(EventSetting::HideLeaderboard.bit()).expect("settings");
    f.screen(|m, s| m.show_drop(s, GEN_A));
    let v = &f.values;
    assert_eq!((v.int(ui::USER_BRACKET), v.str(ui::USER_BRACKET_ICON)), (5, "assets/results_Icons/GE_dnp.dds"));
    assert_eq!((v.str(ui::USER_BRACKET_STRING), v.str(ui::USER_POT_SHARE_LOCALIZED)), ("TXT_HIDDEN", "TXT_HIDDEN"));
    assert!(!v.bool(ui::SHOW_LEADERBOARD) && !v.bool(ui::IS_CUSTOM_EVENT));
    assert!(!v.written(ui::SETTING_WINNER_TAKE_ALL) && !v.written(ui::SETTING_REWIND_ENABLED));
    assert_eq!(v.str(ui::DURATION), "60 min", "1 h is not above 1 hour: minutes, 1 · 60 + 0");
}

#[test]
fn a_custom_drop_writes_the_pending_sums_and_its_events() {
    let mut f = Fixture::new();
    f.screen(|m, s| m.select_node(s, Selection::Drop(CUSTOM)));
    let v = &f.values;
    let order: Vec<i64> =
        super::super::screen::DropRecords::order(&f.drops).into_iter().filter(|&k| k > 0x9000).map(i64::from).collect();
    assert_eq!(v.ints(ui::CUSTOM_EVENT_KEYS), order, "the class's order");
    let names: Vec<String> = order.iter().map(|&k| if k == i64::from(GEN_A) { "e21" } else { "e22" }.into()).collect();
    assert_eq!(v.list(ui::CUSTOM_EVENT_NAMES), names);
    assert_eq!((v.int(ui::NUM_USERS), v.long(ui::POT_SIZE)), (7, 1200));
    assert_eq!(
        (v.int(ui::NUM_USER_ACTIVE_EVENTS), v.int(ui::NUM_LIVE_EVENTS), v.int(ui::NUM_FRIENDS_COMPETING)),
        (1, 2, 4)
    );
    assert_eq!(v.str(ui::DROP_NAME), "TXT_NM_DRP_C");
    assert!(!v.bool(ui::DROP_IS_MEMBER) && !v.bool(ui::IS_CUSTOM_EVENT) && v.bool(ui::IS_CUSTOM_SEED));
    assert!(!v.bool(ui::HUD_EVENT_TIMER_ACTIVE), "0xEE: set by the selection, cleared by the pending branch");
    assert_eq!(v.int(ui::DROP_COST), 0);
    assert!(!v.written(ui::DURATION) && !v.written(ui::EVENT_NAME));
    assert!(f.m.record.is_none() && !f.m.shown);
    assert_eq!((f.m.cache.current, f.subscribed()), (None, 0));
}

#[test]
fn a_drop_without_an_event_writes_the_constants() {
    let mut f = Fixture::new();
    f.m.cache.current = EventId::new(21);
    f.screen(|m, s| m.select_node(s, Selection::Drop(EXPLORE)));
    let v = &f.values;
    assert_eq!(
        (v.str(ui::EVENT_NAME), v.str(ui::PEAK_NAME), v.str(ui::DROP_NAME)),
        ("TXT_NM_DRP_E", "TXT_NM_PEA_A", "TXT_NM_DRP_E")
    );
    assert_eq!(
        (v.int(ui::REMAINING_TIME_STATE), v.int(ui::USER_BRACKET), v.int(ui::GEAR_LEVEL_RESTRICTION)),
        (4, -1, 0)
    );
    assert_eq!((v.str(ui::DURATION), v.str(ui::USER_BEST_STRING), v.long(ui::POT_SIZE)), ("", "", 0));
    assert_eq!(v.str(ui::GOAL_HEADING_ICON), "assets\\drop_selector_icons\\race_icon.dds");
    assert!(!v.bool(ui::DROP_DATA_ENABLED) && !v.bool(ui::SHOW_LEADERBOARD) && !v.bool(ui::DROP_IS_MEMBER));
    assert_eq!(v.str(ui::DROP_COST_LOCALIZED), Localization::empty(Language::English).currency(0, true));
    assert!(f.m.record.is_none());
    assert_eq!(f.m.cache.current, None, "the followed event dropped (0x82417920 with 0)");
    assert_eq!((f.mask, f.level), (0, -1), "no gear rules");

    f.drops.runtime.push(record(0x9003, GE_CUSTOM, DropType::Custom, 2, STATUS_FROM_TEMPLATE));
    f.screen(|m, s| m.show_drop(s, 0x9003));
    assert_eq!(f.m.event(), EventId::new(22), "the last entry's copy stays in the record");
    assert!(!f.m.shown);

    f.screen(|m, s| m.show_drop(s, 0xBAD));
    assert_eq!((f.values.str(ui::EVENT_NAME), f.values.str(ui::PEAK_NAME), f.values.str(ui::DROP_NAME)), ("", "", ""));
    assert!(f.m.record.is_none(), "no handle: the walk is not reached");
}

#[test]
fn range_and_peak_screens_sum_their_events_and_list_friends() {
    let mut f = Fixture::new();
    f.m.cache.current = EventId::new(22);
    f.screen(|m, s| m.select_node(s, Selection::Range(RANGE)));
    let v = &f.values;
    assert!(v.bool(ui::RANGE_DATA_ENABLED) && !v.bool(ui::MODE_DATA_ENABLED) && !v.bool(ui::DROP_DATA_ENABLED));
    assert_eq!((v.int(ui::NUM_USERS), v.long(ui::POT_SIZE), v.int(ui::NUM_LIVE_EVENTS)), (7, 1200, 2));
    let rows = v.friend_rows(super::super::top_friends::TOP_FRIENDS);
    let seen: Vec<(&str, &str, u32, i32)> =
        rows.iter().map(|r| (r.name.as_str(), r.icon.as_str(), r.value, r.bracket)).collect();
    assert_eq!(
        seen,
        [
            ("ann", "img://gamerpic://1_ann_0.dds", u32::MAX, 5),
            ("bob", "img://gamerpic://1_bob_0.dds", u32::MAX, 5),
            ("", "img://gamerpic://1__0.dds", u32::MAX, 5)
        ]
    );
    assert_eq!(f.m.cache.current, None);
    assert_eq!(f.m.cache.active.len(), 2, "0x82414140: both events on the range");

    f.screen(|m, s| m.select_node(s, Selection::Range(0x55)));
    assert!(!f.values.bool(ui::RANGE_DATA_ENABLED));
    assert_eq!((f.values.int(ui::NUM_USERS), f.values.long(ui::POT_SIZE)), (0, 0));
    assert!(f.values.friend_rows(super::super::top_friends::TOP_FRIENDS).is_empty());
    assert!(f.m.cache.active.is_empty());

    f.screen(|m, s| m.select_node(s, Selection::Peak(peak_key())));
    assert!(f.values.bool(ui::RANGE_DATA_ENABLED), "0x82428468 sets 0x17B");
    assert_eq!(f.values.int(ui::NUM_USER_ACTIVE_EVENTS), 1);
    f.m.cache.answered = false;
    f.screen(|m, s| m.select_node(s, Selection::Peak(peak_key())));
    assert_eq!(f.values.int(ui::NUM_LIVE_EVENTS), 0, "no public answer yet: no sums");
    assert!(f.m.cache.active.is_empty());
    f.screen(|m, s| m.select_node(s, Selection::Other(7)));
    assert!(!f.values.bool(ui::RANGE_DATA_ENABLED));
}

#[test]
fn the_mode_switch_counts_the_joined_entries() {
    let mut f = Fixture::new();
    f.m.mode_changed(&mut f.values, 3);
    assert!(f.values.bool(ui::MODE_DATA_ENABLED) && !f.values.bool(ui::RANGE_DATA_ENABLED));
    assert_eq!(f.m.joined_count, 1);
    f.m.cache.entries[1].joined = true;
    f.m.mode_changed(&mut f.values, 2);
    assert!(!f.values.bool(ui::MODE_DATA_ENABLED));
    assert_eq!(f.m.joined_count, 1, "another mode leaves +0x404");
    assert_eq!(sums::joined_entries(&f.m.cache), 2);
    f.m.cache.answered = false;
    assert_eq!(sums::joined_entries(&f.m.cache), 0);
}

#[test]
fn the_board_rows_and_the_projected_bracket() {
    let mut f = Fixture::new();
    let b = super::trick_brackets();
    super::super::board::publish_rows(&mut f.values, &b, 1, 600, "me");
    let rows: Vec<&str> = f.values.bracket_rows(ui::BRACKET_PLAYER_SCORE).iter().map(|r| r.name.as_str()).collect();
    assert_eq!(rows, ["bob", "me", "eve"]);
    let ladder: Vec<u32> = f.values.bracket_rows(ui::IN_GAME_LEADERBOARD_BRACKETS).iter().map(|r| r.score).collect();
    assert_eq!(ladder, [800, 500, 100]);
    assert!(f.values.is_dirty(ui::BRACKET_PLAYER_SCORE) && f.values.is_dirty(ui::IN_GAME_LEADERBOARD_BRACKETS));
    f.m.projected_bracket(&mut f.values, 600);
    assert_eq!(f.values.int(ui::PROJECTED_BRACKET), 1);
    let mut rising = f.m.cache.entries[0].clone();
    rising.ascending = true;
    f.m.record = Some(rising);
    f.m.projected_bracket(&mut f.values, 600);
    assert_eq!(f.values.int(ui::PROJECTED_BRACKET), 0, "ascending: 800 > 600 stops at once");
    f.values.set(ui::IN_GAME_LEADERBOARD_BRACKETS, crate::game::values::UiValue::BracketRows(Vec::new()));
    f.m.projected_bracket(&mut f.values, 600);
    assert_eq!(f.values.int(ui::PROJECTED_BRACKET), 0);
}

#[test]
fn the_huds_post_counts_the_rows_by_the_run_value() {
    use crate::game::hud::{HudPosts, LiveEventPosts};
    let mut f = Fixture::new();
    super::super::board::publish_rows(&mut f.values, &super::trick_brackets(), 1, 600, "me");
    for (run, want) in [(900, 0), (600, 1), (500, 2), (50, 3)] {
        LiveEventPosts { live: &f.m, run_value: run }.update_projected_bracket(&mut f.values);
        assert_eq!(f.values.int(ui::PROJECTED_BRACKET), want, "run value {run}");
    }
}

#[test]
fn the_sums_keep_friends_once_and_pots_in_64_bits() {
    let mut f = Fixture::new();
    f.m.cache.entries[0].pool = i64::from(i32::MAX);
    f.m.cache.entries[1].pool = i64::from(i32::MAX);
    let s = sums::peak_sums(&f.m.cache, &f.drops, &f.career, peak_key(), false);
    assert_eq!(s.pool, 2 * i64::from(i32::MAX));
    assert_eq!(s.friends.iter().map(|e| e.get()).collect::<Vec<_>>(), [31, 32, 33]);
    let d = sums::drop_sums(&f.m.cache, CUSTOM, false);
    assert!(d.friends.is_empty(), "0x82413D80 lists no friends");
    assert_eq!((d.events, d.players), (2, 7));
    assert_eq!(sums::drop_sums(&f.m.cache, EXPLORE, false), sums::Sums::default());
}

#[test]
fn the_sums_of_3_02_count_a_heat_s_riders() {
    let mut f = Fixture::new();
    {
        let heat = &mut f.m.cache.entries[1];
        heat.settings = EventSettings(vec![EventSetting::HeadToHead]);
        heat.h2h_members = 2;
    }
    let tu302 = [
        sums::drop_sums(&f.m.cache, CUSTOM, true),
        sums::range_sums(&f.m.cache, &f.drops, &f.career, RANGE, true),
        sums::peak_sums(&f.m.cache, &f.drops, &f.career, peak_key(), true),
    ];
    for s in &tu302 {
        assert_eq!((s.events, s.players, s.friends_competing, s.joined, s.pool), (2, 3 + 2, 2, 1, 1200), "{s:?}");
    }
    assert_eq!(tu302[1].friends.iter().map(|e| e.get()).collect::<Vec<_>>(), [31, 32, 33], "the heat's friends listed");
    let disc = sums::drop_sums(&f.m.cache, CUSTOM, false);
    assert_eq!((disc.players, disc.friends_competing), (3 + 4, 2 + 2), "the disc's walk tests no head-to-head bit");
    f.m.executable = ssx_physics::executable::Executable::TITLE_UPDATE_3_02;
    f.screen(|m, s| m.select_node(s, Selection::Drop(CUSTOM)));
    let v = &f.values;
    assert_eq!((v.int(ui::NUM_USERS), v.int(ui::NUM_FRIENDS_COMPETING), v.long(ui::POT_SIZE)), (5, 2, 1200));
    f.screen(|m, s| m.select_node(s, Selection::Range(RANGE)));
    assert_eq!((f.values.int(ui::NUM_USERS), f.values.int(ui::NUM_LIVE_EVENTS)), (5, 2));
}

#[test]
fn the_drop_screen_empties_the_top_friends_list_first() {
    use super::super::top_friends::TOP_FRIENDS;
    use crate::game::values::{FriendRow, UiValue};
    let mut f = Fixture::new();
    for key in [CUSTOM, EXPLORE, 0xBAD] {
        f.values.set(TOP_FRIENDS, UiValue::Friends(vec![FriendRow { name: "x".into(), ..FriendRow::default() }]));
        f.values.clear_dirty();
        f.screen(|m, s| m.show_drop(s, key));
        assert!(f.values.friend_rows(TOP_FRIENDS).is_empty() && f.values.is_dirty(TOP_FRIENDS), "{key:#x}");
    }
}

#[test]
fn the_bracket_value_is_5_under_bit_0x1000_else_the_record_s() {
    use super::super::brackets::NONE;
    for (bits, bracket, want) in [(0, 2, 2), (0x80, NONE, -1), (0x1000, 2, 5), (0x1000 | 0x80, NONE, 5)] {
        let mut f = Fixture::new();
        f.m.cache.entries[0].settings = EventSettings::from_bits(bits).expect("settings");
        f.m.cache.entries[0].bracket = bracket;
        f.screen(|m, s| m.show_drop(s, GEN_A));
        assert_eq!(f.values.int(ui::USER_BRACKET), want, "ESET {bits:#x}, UBRK {bracket:#x}");
    }
}

#[test]
fn a_heat_s_riders_reach_the_drop_screen_from_the_record_and_the_notification() {
    use ssx_ridernet_proto::notifications::EventInfo;
    let mut f = Fixture::new();
    f.m.executable = ssx_physics::executable::Executable::TITLE_UPDATE_3_02;
    let mut record = event_data(22, CUSTOM, ScoreId::Views, 250, 0, 9000);
    record.settings = EventSettings(vec![EventSetting::HeadToHead]);
    record.h2h_members = Some(4);
    let mut heat = Entry::from_record(&record);
    assert_eq!(heat.h2h_members, 4, "the record's CALC.H2HM");
    heat.drop = f.m.cache.entries[1].drop;
    heat.players = 6;
    heat.friends_competing = 2;
    f.m.cache.entries[1] = heat;
    let shown = |f: &mut Fixture| {
        f.screen(|m, s| m.select_node(s, Selection::Drop(GEN_B)));
        (f.values.int(ui::NUM_USERS), f.values.int(ui::NUM_FRIENDS_COMPETING))
    };
    assert_eq!(shown(&mut f), (4, 0));
    let event = EventId::new(22).expect("an id");
    for (h2h_members, users) in [(Some(5), 5), (None, 0), (Some(1), 1)] {
        let mut messages = Vec::new();
        f.m.cache.info_updated(EventInfo { event, pool: 900, players: 7, h2h_members }, &mut messages);
        let e = &f.m.cache.entries[1];
        assert_eq!((e.h2h_members, e.players, e.pool), (users, 7, 900), "{h2h_members:?}");
        assert!(
            messages.iter().any(|m| matches!(m, super::super::Message::EntryChanged { event: e, .. } if *e == event))
        );
        assert_eq!(shown(&mut f), (users as i32, 0), "{h2h_members:?}");
    }
    f.m.executable = ssx_physics::executable::Executable::DISC;
    assert_eq!(shown(&mut f), (7, 2));
}
