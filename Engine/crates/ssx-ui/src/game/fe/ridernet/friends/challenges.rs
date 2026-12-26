use std::collections::BTreeMap;

use ssx_assets::career::DropType;
use ssx_ridernet_proto::DropKey;

use super::DP_CHALLENGES;
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::challenges::entries::{self, DropFacts, EventReads, KIND_CUSTOM, Reads, Start};
use crate::game::challenges::{BoardDrop, CountSource, CustomDrop, custom_drops};
use crate::game::fe::flow::{DropScreen, drop_message};
use crate::game::fe::{FeEnv, FrontEnd, globe};
use crate::game::friends::Friends;
use crate::game::friends::screen::STATE_FRIEND;
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::drops::fe_lookup;
use crate::game::loc::Localization;
use crate::game::records::rows::FriendSource;
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

const FLOW_EXPLORE_MENU_ENABLED: u16 = ui_key("FLOW_ExploreMenuEnabled");
const FLOW_GLOBAL_EVENTS_MENU_ENABLED: u16 = ui_key("FLOW_GlobalEventsMenuEnabled");
const USER_RESERVED_DROP_COST: u16 = ui_key("USER_reserved_drop_cost");

fn board_drops(fe: &FrontEnd, values: &UiValues) -> Vec<BoardDrop> {
    let mut events: Vec<_> = fe.career.events.iter().filter(|e| e.drop_type == DropType::Explore).collect();
    events.sort_unstable_by_key(|e| e.key);
    events
        .into_iter()
        .map(|e| BoardDrop { key: DropKey(e.key), event_type: e.event_type, own: globe::own_best(fe, values, e.key) })
        .collect()
}

fn customs<'c>(fe: &FrontEnd, events: &'c EventCache) -> Vec<CustomDrop<'c>> {
    let keys = fe.drop_db.query_career(&fe.career, 3);
    let lookup = |key: u32| {
        let drop_type = fe.career.event(key).map_or(DropType::None, |e| e.drop_type);
        (fe_lookup(&fe.career, &fe.quick_track.made, key), drop_type)
    };
    custom_drops(&keys, events, &lookup)
}

pub(super) fn counted(
    fe: &mut FrontEnd,
    values: &UiValues,
    events: &EventCache,
    fill: impl FnOnce(&mut Friends, &CountSource) -> bool,
) -> bool {
    let drops = board_drops(fe, values);
    let customs = customs(fe, events);
    let now = crate::game::signin::glue::hub_clock();
    let mut since = fe.recommend.since;
    let src = CountSource { boards: &fe.boards, drops: &drops, since: since.counting(now), customs: &customs };
    let ran = fill(&mut fe.friends, &src);
    if ran && fe.friends.records.iter().any(|r| r.state == STATE_FRIEND) {
        fe.recommend.since.counting(now);
    }
    ran
}

fn drop_facts(fe: &FrontEnd, loc: &mut Localization, key: u32) -> DropFacts {
    let e = fe.career.event(key);
    let name = loc.text(e.and_then(|e| fe.career.title_of(e)).unwrap_or(""));
    let difficulty = e.map_or(0, |e| e.difficulty as u32);
    let requirements = globe::panel::requirements_text(fe, loc, key);
    DropFacts { name, difficulty, requirements }
}

pub(super) fn build(fe: &mut FrontEnd, env: &mut FeEnv, friend: u64) {
    let drops = board_drops(fe, env.values);
    let customs = customs(fe, env.live_events.0);
    let keys = drops.iter().map(|d| d.key.0).chain(customs.iter().map(|c| c.key));
    let facts: BTreeMap<u32, DropFacts> = keys.map(|k| (k, drop_facts(fe, env.loc, k))).collect();
    let empty = DropFacts { name: String::new(), difficulty: 0, requirements: String::new() };
    let facts = |key: u32| facts.get(&key).cloned().unwrap_or_else(|| empty.clone());
    let reward = |d: &BoardDrop, value: u32| fe.career.event(d.key.0).map_or(0, |e| globe::rival_reward(fe, e, value));
    let f = &fe.friends;
    let friends =
        FriendSource { lists: &f.lists, names: &f.names, hidden: &f.hidden, controller: f.controller, own: f.own };
    let src = CountSource { boards: &fe.boards, drops: &drops, since: fe.recommend.since.0, customs: &customs };
    let reads = Reads {
        explore_menu: env.values.bool(FLOW_EXPLORE_MENU_ENABLED),
        events: EventReads { now: env.live_events.1, events_menu: env.values.bool(FLOW_GLOBAL_EVENTS_MENU_ENABLED) },
        facts: &facts,
        reward: &reward,
    };
    let table = entries::build(&src, &friends, friend, &reads, env.loc);
    let events = table.iter().filter(|e| e.kind == KIND_CUSTOM).count();
    fe.note(format!(
        "friends: message 0x5D655787 {{{friend:#x}}} — {} challenges (UI 0xB), {events} of them custom events",
        table.len()
    ));
    fe.friend_screen.challenges = table;
    fe.friend_screen.challenges_dirty = true;
}

fn refresh(fe: &mut FrontEnd, env: &mut FeEnv) {
    let mut table = std::mem::take(&mut fe.friend_screen.challenges);
    let cache = &*env.live_events.0;
    let find = |key: u32| {
        let drop_type = fe.career.event(key).map_or(DropType::None, |e| e.drop_type);
        cache.generated_entry(&fe_lookup(&fe.career, &fe.quick_track.made, key), drop_type)
    };
    let loc = &mut *env.loc;
    let keys: Vec<u32> = table.iter().filter(|e| e.kind == KIND_CUSTOM).map(|e| e.drop).collect();
    let facts: BTreeMap<u32, DropFacts> = keys.into_iter().map(|k| (k, drop_facts(fe, loc, k))).collect();
    let empty = DropFacts { name: String::new(), difficulty: 0, requirements: String::new() };
    let facts = |key: u32| facts.get(&key).cloned().unwrap_or_else(|| empty.clone());
    let reads = EventReads { now: env.live_events.1, events_menu: env.values.bool(FLOW_GLOBAL_EVENTS_MENU_ENABLED) };
    entries::refresh(&mut table, &find, &facts, reads, loc);
    fe.friend_screen.challenges = table;
    fe.friend_screen.challenges_dirty = true;
}

pub(super) fn clear(fe: &mut FrontEnd) {
    fe.friend_screen.challenges.clear();
    fe.friend_screen.challenges_dirty = true;
}

pub(super) fn select(fe: &mut FrontEnd, env: &mut FeEnv, clicked: i32) {
    let s = &fe.friend_screen;
    let reserved = env.values.int(USER_RESERVED_DROP_COST);
    let Some(picked) = entries::select(&s.challenges, s.challenge_selected, clicked, s.challenge_start, reserved)
    else {
        return;
    };
    if let Some(fee) = picked.refund {
        fe.profile.add_credits(i64::from(fee), false);
        crate::game::bank::adjust(env.values, i64::from(fee));
    }
    env.values.set_int(USER_RESERVED_DROP_COST, 0);
    fe.friend_screen.challenge_selected = picked.selected;
    fe.note(format!("friends: challenge {} selected", picked.selected));
    super::save(fe, env, 1);
}

pub(super) fn start(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some(start) = entries::start(&fe.friend_screen.challenges, fe.friend_screen.challenge_selected) else { return };
    fe.note("friends: the save ended (0x826187F8): a challenge, close_activity_feed");
    env.nav_events.push("close_activity_feed".into());
    let (screen, drop) = match start {
        Start::Explore { drop, friend } => {
            env.values.set_int(globe::CHALLENGE_DROP, drop as i32);
            env.values.set_long(crate::game::hud::results::ACTIVITYFEED_CHALLENGE_FRIEND_BLAZE_ID, friend as i64);
            (DropScreen::Explore, drop)
        }
        Start::Custom { drop } => (DropScreen::GlobalEvents, drop),
    };
    fe.note(format!("friends: message 0x8983A20F {{{:#x}, {drop:#010x}}}", screen.id()));
    drop_message(fe, env, screen, drop);
}

pub(super) fn items(fe: &FrontEnd, cx: &mut Ctx) -> Value {
    let s = &fe.friend_screen;
    let mut out = Vec::new();
    for k in 0..s.challenge_max.max(0) {
        let at = usize::try_from(s.challenge_start.wrapping_add(k)).ok();
        let Some(e) = at.and_then(|i| s.challenges.get(i)) else { break };
        let o = Value::Object(cx.new_object());
        let n = |v: i32| Value::Number(f64::from(v));
        let fields = [
            ("strTitle", Value::str(&e.heading)),
            ("strBody1", Value::str(&e.to_beat)),
            ("strBody2", Value::str(&e.your_best)),
            ("strTimer", Value::str(&e.timer)),
            ("strReward", Value::str(&e.reward_text)),
            ("isExecutable", Value::Bool(e.valid)),
            ("isNew", Value::Bool(e.new)),
            ("strExecute", Value::str(&e.label)),
            ("isGlobalEvent", Value::Bool(e.kind == KIND_CUSTOM)),
            ("strDifficulty", Value::str(&e.difficulty)),
            ("strEquipment", Value::str(&e.description)),
            ("strDropCost", Value::str(&e.value_text)),
            ("itemId", n(k)),
            ("eventAdvance", Value::str("A_ActivityFeedFriendChallengeSelectItem")),
            ("eventAdvanceParam", n(k)),
            ("eventBack", Value::str("A_ActivityFeedFriendChallengeBack")),
        ];
        for (key, v) in fields {
            let _ = cx.set_member(&o, key, v);
        }
        out.push(o);
    }
    Value::Object(cx.new_array(out))
}

pub(super) fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.friend_screen.challenges.is_empty() {
        refresh(fe, env);
        if fe.friend_screen.challenges_dirty {
            fe.publish.push(DP_CHALLENGES.into());
        }
    }
    fe.friend_screen.challenges_dirty = false;
}
