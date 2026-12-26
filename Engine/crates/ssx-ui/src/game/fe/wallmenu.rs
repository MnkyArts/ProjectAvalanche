use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::activity::wall_menu::{self, Entry, Sources};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::Localization;
use crate::game::plain::Plain;
use crate::game::values::UiValues;

pub mod global_event;
#[cfg(test)]
mod tests;

pub const PROVIDER: &str = "wallmenu";
pub const DP_TYPE: &str = "dp_billboard_type";
pub const DP_BILLBOARDS: &str = "dp_billboard_data";
pub const DP_ROWS: &str = "dp_wall_menu_data";
pub const REFRESH: &str = "A_WallRefreshWallMenuUI";
const ONLINE_STATUS: u16 = 0x22F;
const BYPASS_SCREEN: u16 = 0x232;
const GLOBE_LIST_TYPE: u16 = 0xB3;
const LEADERBOARD: u16 = 0x7A;
const WINDOW: u32 = 5;
const LEADERBOARD_ROWS: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub icon: Option<String>,
    pub body: Option<String>,
    pub time_ago: Option<String>,
    pub state: i32,
    pub gamertag: Option<String>,
    pub advance: Option<bool>,
}

impl Row {
    fn state(state: i32) -> Self {
        Row { icon: None, body: None, time_ago: None, state, gamertag: None, advance: None }
    }

    fn entry(e: &Entry, state: i32) -> Self {
        Row {
            icon: Some(e.icon.clone()),
            body: Some(e.body.clone()),
            time_ago: Some(e.time_ago.clone()),
            ..Row::state(state)
        }
    }

    fn browse(text: String, state: i32) -> Self {
        Row { body: Some(text), time_ago: Some(String::new()), ..Row::state(state) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct WallMenu {
    pub active: bool,
    pub entries: Vec<Entry>,
    pub selected: u32,
    pub start: u32,
    pub gamertag: String,
    pub mode: i64,
    pub force_refresh: bool,
    pub rows: Vec<Row>,
    pub kept: Option<Plain>,
    pub kept_new: bool,
}

fn fill(fe: &FrontEnd, env: &mut FeEnv, mode: i64) -> Vec<Entry> {
    let (events, now) = (&*env.live_events.0, env.live_events.1);
    let own = env.ridernet.me().map_or(0, |u| u.id.get());
    let sources = Sources {
        wall: &fe.feed,
        friends: &fe.friends,
        profile: &fe.profile,
        career: &fe.career,
        drops: &fe.drop_db,
        values: &*env.values,
        own,
        now,
        events,
    };
    wall_menu::fill(mode, &sources, env.loc)
}

pub fn activate(fe: &mut FrontEnd, env: &mut FeEnv) {
    let mode = fe.game_mode;
    let entries = fill(fe, env, mode);
    if entries.is_empty() || env.values.int(ONLINE_STATUS) != 2 {
        let dest = env.values.int(BYPASS_SCREEN) as u32;
        fe.note(format!("wall menu bypassed to screen {dest:#x}"));
        fe.go_to_screen(env, dest);
        return;
    }
    fe.note(format!("wall menu: {} entries (game mode {mode})", entries.len()));
    fe.wall_menu = WallMenu { active: true, entries, mode, ..WallMenu::default() };
    fe.publish.extend([DP_TYPE, DP_BILLBOARDS].map(String::from));
    publish_rows(fe, env);
}

pub fn deactivate(fe: &mut FrontEnd, env: &mut FeEnv) {
    super::ridernet::friend_card::abandon_wall(fe, env);
    fe.wall_menu = WallMenu::default();
}

pub fn publish_rows(fe: &mut FrontEnd, env: &mut FeEnv) {
    let w = &mut fe.wall_menu;
    w.gamertag.clear();
    let count = w.entries.len() as u32;
    w.selected = w.selected.min(count);
    if w.selected < w.start {
        w.start = w.selected;
    } else if w.selected >= w.start + WINDOW {
        w.start = w.selected - (WINDOW - 1);
    }
    let online = env.values.int(ONLINE_STATUS);
    let browse = env.loc.text("TXT_BROWSE_GLOBE");
    let mut rows = Vec::with_capacity(WINDOW as usize + 2);
    rows.push(match w.start {
        0 => Row::state(7),
        1 => Row::browse(browse.clone(), 6),
        s => Row::entry(&w.entries[s as usize - 2], 4),
    });
    for i in w.start..w.start + WINDOW {
        if i == 0 {
            rows.push(Row { advance: Some(true), ..Row::browse(browse.clone(), i32::from(w.selected != 0)) });
        } else if i > count {
            rows.push(Row::state(7));
        } else {
            let e = &w.entries[i as usize - 1];
            let mut row = Row::entry(e, if i == w.selected { 2 } else { 3 });
            if i == w.selected {
                if !e.name.is_empty() && online == 2 {
                    row.gamertag = Some(env.loc.text("TXT_VIEW_PROFILE"));
                    w.gamertag = e.name.clone();
                }
                row.advance = Some(matches!(e.drop_type, 0 | 3) && game_drop(&fe.career, e.drop));
            }
            rows.push(row);
        }
    }
    let footer = w.start + WINDOW;
    rows.push(if footer > count { Row::state(7) } else { Row::entry(&w.entries[footer as usize - 1], 5) });
    w.rows = rows;
    fe.publish.push(DP_ROWS.into());
    let focus = match w.selected.checked_sub(1).map(|i| w.entries[i as usize].drop) {
        Some(drop) if game_drop(&fe.career, drop) => range_of(&fe.career, drop).map(|range| (drop, range)),
        _ => None,
    };
    match focus {
        Some((drop, range)) => {
            let mode = fe.wall_menu.mode;
            fe.note(format!("wall menu: message 0x945FF5CC {{{mode}, {drop:#010x}}}, 0x37CFCBBC {{{range:#010x}}}"));
            super::postrace::select_drop(fe, env, mode, drop);
            set_focus(fe, range);
        }
        None => set_focus(fe, super::globe_scene::MENU_FOCUS),
    }
}

fn game_drop(career: &ssx_assets::career::CareerDb, drop: u32) -> bool {
    career.event(drop).is_some_and(|e| e.drop != 0)
}

fn range_of(career: &ssx_assets::career::CareerDb, drop: u32) -> Option<u32> {
    let e = career.event(drop)?;
    let (_, range) = career.peak_and_range(e);
    career.range(range).map(|_| range)
}

fn set_focus(fe: &mut FrontEnd, node: u32) {
    if let Some(s) = fe.globe_scene.as_mut() {
        s.set_focus(node, false);
    }
}

pub fn refresh(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.wall_menu.active {
        return;
    }
    let entries = fill(fe, env, fe.wall_menu.mode);
    fe.note(format!("wall menu: {REFRESH}: {} entries", entries.len()));
    fe.wall_menu.entries = entries;
    publish_rows(fe, env);
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str) {
    if action == REFRESH {
        refresh(fe, env);
    }
}

pub fn data_action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str) {
    if !fe.wall_menu.active {
        return;
    }
    let w = &fe.wall_menu;
    let count = w.entries.len() as u32;
    match action {
        "A_GameAdvanceScreen" => match w.selected.checked_sub(1).map(|i| &w.entries[i as usize]) {
            Some(e) => {
                let (drop_type, drop) = (e.drop_type, e.drop);
                if !matches!(drop_type, 0 | 3) || !game_drop(&fe.career, drop) {
                    return;
                }
                fe.play_sound(2);
                let screen = if drop_type == 0 {
                    super::flow::DropScreen::Explore
                } else {
                    super::flow::DropScreen::GlobalEvents
                };
                fe.note(format!("wall menu: message 0x8983A20F {{{:#x}, {drop:#010x}}}", screen.id()));
                super::flow::drop_message(fe, env, screen, drop);
            }
            None => {
                let screen = match w.mode {
                    0 => super::screens::id::EXPLORE_RANGE,
                    3 => super::screens::id::GLOBAL_RANGE,
                    _ => return,
                };
                fe.play_sound(2);
                fe.go_to_screen(env, screen);
            }
        },
        "A_GamePreviousScreen" => {
            fe.play_sound(4);
            env.nav_events.push("previous".into());
        }
        "A_OnlineViewProfile" => {
            if w.gamertag.is_empty() {
                return;
            }
            // PORT(choice): the selected entry's named player gets the port's stand-in for the gamer card, the friends
            // page's card (`ridernet::friend_card::open_by_id`) of the account whose name the entry shows (the entry's
            // `account`: a post's sender, as its +0x268; 0x8245B600's friend, where +0x268 is the player's own id): a
            // friend's (remove), a request received (accept, decline), a request sent (withdraw), else a request to
            // that account; the name is only the card's text, as the service's names are not one account each (only
            // the account's id is unique). The player's own
            // entry (its sender the session's account) opens none, as every card acts on another player. The console
            // posted 0x6E033C40 {name, ""} (`FEShowGamerCardByTagMessage`, 0x82385650): the Xbox guide's gamer card
            // of that gamertag, one account each, the player's own included.
            let own = env.ridernet.me().map(|u| u.id);
            let sender = w.selected.checked_sub(1).and_then(|i| w.entries.get(i as usize)).map(|e| e.account);
            let name = w.gamertag.clone();
            fe.note(format!("wall menu: message 0x6E033C40 {{{}}}", ssx_core::text::shown_max(&name, 32)));
            match sender.and_then(ssx_ridernet_proto::EntityId::new) {
                Some(id) if Some(id) == own => fe.note("wall menu: the player's own entry: no card"),
                Some(id) => super::ridernet::friend_card::open_by_id(fe, env, id, &name),
                None => fe.note("wall menu: the entry has no account: no card"),
            }
        }
        "A_TogglePreviousItem" | "A_ToggleNextItem" => {
            let next = if action == "A_ToggleNextItem" {
                (w.selected < count).then(|| w.selected + 1)
            } else {
                w.selected.checked_sub(1)
            };
            let Some(selected) = next else {
                fe.play_sound(1);
                return;
            };
            fe.play_sound(0);
            fe.wall_menu.force_refresh = true;
            fe.wall_menu.selected = selected;
            publish_rows(fe, env);
        }
        _ => {}
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.wall_menu.active {
        return;
    }
    if env.values.is_dirty(ONLINE_STATUS) {
        publish_rows(fe, env);
    }
    fe.publish.push(DP_BILLBOARDS.into());
}

pub fn build(fe: &mut FrontEnd, cx: &mut Ctx, values: &UiValues, loc: &mut Localization, dp: &str) -> Option<Value> {
    match dp {
        DP_TYPE => Some(Value::Number(fe.wall_menu.mode as f64)),
        DP_BILLBOARDS => Some(billboards(fe, cx, values, loc)),
        DP_ROWS => Some(rows(cx, &fe.wall_menu.rows)),
        global_event::GE_PUBLISH if global_event::registered(fe) => {
            Some(global_event::build(fe, values, loc).to_value(cx))
        }
        _ => None,
    }
}

fn billboards(fe: &mut FrontEnd, cx: &mut Ctx, values: &UiValues, loc: &mut Localization) -> Value {
    let w = &fe.wall_menu;
    let selected = w.selected.checked_sub(1).and_then(|i| w.entries.get(i as usize));
    let Some(title) = selected.map(|e| e.title.clone()).filter(|_| values.int(GLOBE_LIST_TYPE) == 0) else {
        return Value::Object(cx.new_array(Vec::new()));
    };
    let (force, mode) = (w.force_refresh, w.mode);
    let mut items = Vec::new();
    for record in super::globe::entries(fe) {
        let o = Value::Object(cx.new_object());
        let _ = cx.set_member(&o, "x", Value::Number(f64::from(fctiwz(record.x))));
        let _ = cx.set_member(&o, "y", Value::Number(f64::from(fctiwz(record.y))));
        let _ = cx.set_member(&o, "title", Value::str(&title));
        let _ = cx.set_member(&o, "forceRefresh", Value::Bool(force));
        if mode == 0 {
            let rows: Vec<Value> =
                values.rows(LEADERBOARD).iter().take(LEADERBOARD_ROWS).map(|r| leaderboard_row(cx, r)).collect();
            let board = Value::Object(cx.new_array(rows));
            let _ = cx.set_member(&o, "leaderboard", board);
        } else if mode == 3 && fe.wall_menu.kept_new {
            let w = &mut fe.wall_menu;
            let entry = w.selected.checked_sub(1).and_then(|i| w.entries.get(i as usize));
            if let (Some(kept), Some(e)) = (w.kept.as_mut(), entry.filter(|e| e.finished)) {
                global_event::finished_members(kept, e, loc);
            }
            if let Some(kept) = &w.kept {
                let data = kept.to_value(cx);
                let _ = cx.set_member(&o, global_event::GLOBAL_EVENT_DATA, data);
            }
            w.kept_new = false;
        }
        items.push(o);
    }
    fe.wall_menu.force_refresh = false;
    Value::Object(cx.new_array(items))
}

fn leaderboard_row(cx: &mut Ctx, r: &crate::game::values::LeaderboardRow) -> Value {
    let o = Value::Object(cx.new_object());
    let _ = cx.set_member(&o, "strGamertag", Value::str(&r.name));
    let _ = cx.set_member(&o, "strGamertagIcon", Value::str(&r.icon));
    let _ = cx.set_member(&o, "strScore", Value::str(&r.score));
    let _ = cx.set_member(&o, "iMedal", Value::Number(f64::from(r.medal)));
    let _ = cx.set_member(&o, "iRank", Value::Number(f64::from(r.rank)));
    let _ = cx.set_member(&o, "bIsPlayer", Value::Bool(r.is_player));
    let _ = cx.set_member(&o, "bScoreIsIcon", Value::Bool(r.score_is_icon));
    o
}

fn fctiwz(v: f32) -> i32 {
    if v.is_nan() { i32::MIN } else { v as i32 }
}

fn rows(cx: &mut Ctx, rows: &[Row]) -> Value {
    let items = rows
        .iter()
        .map(|r| {
            let o = Value::Object(cx.new_object());
            let texts = [("iconStr", &r.icon), ("bodyStr", &r.body), ("timeAgoStr", &r.time_ago)];
            for (name, text) in texts {
                if let Some(t) = text {
                    let _ = cx.set_member(&o, name, Value::str(t));
                }
            }
            let _ = cx.set_member(&o, "state", Value::Number(f64::from(r.state)));
            if let Some(t) = &r.gamertag {
                let _ = cx.set_member(&o, "gamertagStr", Value::str(t));
            }
            if let Some(b) = r.advance {
                let _ = cx.set_member(&o, "showAdvanceCallout", Value::Bool(b));
            }
            o
        })
        .collect();
    Value::Object(cx.new_array(items))
}
