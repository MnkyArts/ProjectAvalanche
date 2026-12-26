use std::collections::BTreeMap;

use ssx_assets::career::DropType;
use ssx_assets::career::quick_select::{self, Counter, QuickSelectDrop};
use ssx_formats::attrib::fnv1;

use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::inventory::UiItem;
use crate::game::fe::{FeEnv, FrontEnd, equipment, flow, screens};

pub const LOADING_QUICK_SELECT: u16 = 0x1AD;
const HUD_EVENT_TIMER_ACTIVE: u16 = 0xEE;
const EARTH: u32 = ssx_assets::career::globe::EARTH;
pub const SCREEN_BACK: &str = crate::game::fe::revived::SCREEN_BACK;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub key: u32,
    pub drop_type: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub item: String,
    pub enabled: bool,
    pub focusable: bool,
    pub back: Option<&'static str>,
    pub highlight: &'static str,
    pub param: i64,
    pub advance: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct QuickTrack {
    pub active: bool,
    pub index: i32,
    pub tracks: Vec<Track>,
    pub entries: Vec<UiItem>,
    pub first: i32,
    pub rows: Vec<Row>,
    pub highlighted: u32,
    pub track: u32,
    pub made: BTreeMap<u32, QuickSelectDrop>,
    pub counter: Counter,
}

pub fn activate(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.set_game_mode(env, 0);
    fe.quick_track.active = true;
    fe.note("quicktrack: game mode 0 (0x825CCBB0)");
}

pub fn deactivate(fe: &mut FrontEnd) {
    fe.quick_track.active = false;
}

fn quick_select_drop(fe: &mut FrontEnd, ge_drop: u32) -> Option<u32> {
    if let Some(q) = fe.quick_track.made.get(&ge_drop) {
        return Some(q.key);
    }
    if fe.quick_track.made.len() >= quick_select::POOL {
        return None;
    }
    let title = fe.career.drop(ge_drop).map(|d| d.title.clone()).unwrap_or_default();
    let career = &fe.career;
    let key = fe.quick_track.counter.key(&quick_select::name(title.as_bytes()), |k| career.event(k).is_some());
    let qs = QuickSelectDrop { key, ge_drop };
    let event = fe.career.quick_select_event(qs)?;
    let rule = fe.career.event_rule(&event);
    fe.rules.events.insert(key, rule);
    fe.career.runtime_events.push(event);
    fe.quick_track.made.insert(ge_drop, qs);
    fe.note(format!("quick-select drop {key:#010x} for ge_drop {ge_drop:#010x} ({title})"));
    Some(key)
}

pub fn tracks(fe: &mut FrontEnd) -> Vec<Track> {
    let mut explore: Vec<u32> =
        fe.career.events.iter().filter(|e| e.drop_type == DropType::Explore).map(|e| e.key).collect();
    explore.sort_unstable();
    let explore: Vec<(u32, String)> = (explore.into_iter())
        .map(|key| (key, fe.career.event(key).and_then(|e| fe.career.title_of(e)).unwrap_or_default().to_string()))
        .collect();
    let order = {
        let career = &fe.career;
        quick_select::ge_drop_order(&career.drop_order, |k| {
            career.drop(k).map(|d| d.title.clone().into_bytes()).unwrap_or_default()
        })
    };
    let mut quick = Vec::with_capacity(order.len());
    for ge_drop in order {
        let Some(key) = quick_select_drop(fe, ge_drop) else { continue };
        quick.push((key, fe.career.drop(ge_drop).map(|d| d.title.clone()).unwrap_or_default()));
    }
    listed(explore, quick)
}

pub fn listed(explore: Vec<(u32, String)>, quick: Vec<(u32, String)>) -> Vec<Track> {
    let explore = explore.into_iter().map(|(key, title)| Track { title, key, drop_type: 0 });
    let quick =
        quick.into_iter().map(|(key, title)| Track { title, key, drop_type: i64::from(quick_select::DROP_TYPE) });
    let mut out: Vec<Track> = Vec::new();
    for t in explore.chain(quick) {
        if !out.iter().any(|o| o.title == t.title) {
            out.push(t);
        }
    }
    out.sort_by(|a, b| b.drop_type.cmp(&a.drop_type).then_with(|| a.title.as_bytes().cmp(b.title.as_bytes())));
    out
}

fn clear(fe: &mut FrontEnd) {
    let q = &mut fe.quick_track;
    q.rows.clear();
    q.tracks.clear();
    q.index = 0;
}

fn port_back(fe: &FrontEnd) -> Option<&'static str> {
    crate::game::fe::revived::back_action(fe, crate::game::fe::revived::Flow::QuickTrack)
}

pub fn populate_tracks(fe: &mut FrontEnd) {
    clear(fe);
    let tracks = tracks(fe);
    let back = port_back(fe);
    let rows = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| Row {
            item: t.title.clone(),
            enabled: true,
            focusable: true,
            back,
            highlight: "A_MenuHighlight",
            param: i as i64,
            advance: Some("A_TrackQuickBoarder"),
        })
        .collect();
    fe.note(format!("quicktrack: {} tracks (0x8240DD48)", tracks.len()));
    let q = &mut fe.quick_track;
    q.tracks = tracks;
    q.rows = rows;
    publish(fe);
}

fn populate_entries(fe: &mut FrontEnd, env: &mut FeEnv, category: i32) {
    equipment::quick_category(fe, env, category);
    clear(fe);
    let mut entries = equipment::owned_list(fe).to_vec();
    if category == 2 {
        entries.extend(fe.snowboards.iter().map(|(key, name)| UiItem {
            name: name.clone(),
            key: *key,
            src: 0,
            flags: crate::game::fe::inventory::flag::AVAILABLE,
            ..UiItem::default()
        }));
    }
    let q = &mut fe.quick_track;
    q.first = 0;
    q.entries = entries;
}

pub fn populate_boarders(fe: &mut FrontEnd, env: &mut FeEnv) {
    populate_entries(fe, env, 0);
    let rows = (fe.quick_track.entries.iter().enumerate())
        .map(|(i, e)| Row {
            item: e.name.clone(),
            enabled: true,
            focusable: true,
            back: Some("A_GamePreviousScreen"),
            highlight: "A_MenuHighlight",
            param: i as i64,
            advance: Some("A_TrackQuickBoard"),
        })
        .collect();
    fe.quick_track.rows = rows;
    publish(fe);
}

pub fn populate_boards(fe: &mut FrontEnd, env: &mut FeEnv) {
    populate_entries(fe, env, 2);
    let rows = (fe.quick_track.entries.iter().enumerate())
        .map(|(i, e)| {
            let on = e.flags & 1 != 0;
            Row {
                item: e.name.clone(),
                enabled: on,
                focusable: on,
                back: Some("A_GamePreviousScreen"),
                highlight: "A_MenuHighlight",
                param: i as i64,
                advance: on.then_some("A_TrackQuickStart"),
            }
        })
        .collect();
    fe.quick_track.rows = rows;
    publish(fe);
}

fn publish(fe: &mut FrontEnd) {
    fe.publish.extend(["dp_debug_menu".into(), "dp_debug_menu_index".into()]);
}

fn node_level(fe: &FrontEnd, key: u32) -> i32 {
    if fe.career.events.iter().any(|e| e.key == key) {
        3
    } else if fe.career.peaks.iter().any(|p| p.key == key) {
        2
    } else if fe.career.ranges.iter().any(|r| r.key == key) {
        1
    } else {
        -1
    }
}

pub fn highlight(fe: &mut FrontEnd, env: &mut FeEnv, row: i32) {
    fe.quick_track.index = row;
    let key = match usize::try_from(row).ok().and_then(|i| fe.quick_track.tracks.get(i)) {
        Some(t) => t.key,
        None if fe.quick_track.tracks.is_empty() => EARTH,
        None => return,
    };
    if key == fe.quick_track.highlighted {
        return;
    }
    fe.quick_track.highlighted = key;
    let level = node_level(fe, key);
    fe.note(format!("SelectedGlobeNodeMessage {{{level}, {key:#010x}}} (0x824103E0)"));
    env.values.set_bool(HUD_EVENT_TIMER_ACTIVE, false);
    if level == 3 {
        crate::game::fe::globe::drop_node_selected(fe, env, key);
    }
}

fn entry(fe: &FrontEnd) -> Option<&UiItem> {
    let at = fe.quick_track.index.checked_sub(fe.quick_track.first)?;
    fe.quick_track.entries.get(usize::try_from(at).ok()?)
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, number: f64) {
    match action {
        "A_GamePreviousScreen" => env.nav_events.push("previous".into()),
        "A_MenuHighlight" => highlight(fe, env, number as i32),
        "A_TrackQuickBoarder" => {
            let key = usize::try_from(fe.quick_track.index).ok().and_then(|i| fe.quick_track.tracks.get(i));
            let Some(key) = key.map(|t| t.key) else { return };
            fe.quick_track.track = key;
            fe.go_to_screen(env, screens::id::QUICKBOARDER);
        }
        "A_TrackQuickBoard" => {
            if let Some((key, src)) = entry(fe).map(|e| (e.key, e.src)) {
                equipment::game_equip(fe, env, key, src, 0);
                if let Some(name) = fe.career.riders.iter().find(|r| r.key == key).map(|r| r.display_name.clone()) {
                    let suit = fnv1(format!("suit_default_{}", name.to_ascii_lowercase()).as_bytes());
                    equipment::game_equip(fe, env, suit, 0, 0);
                }
            }
            fe.go_to_screen(env, screens::id::QUICKBOARD);
        }
        "A_TrackQuickStart" => {
            let Some((key, src)) = entry(fe).map(|e| (e.key, e.src)) else { return };
            equipment::game_equip(fe, env, key, src, 0);
            env.values.set_bool(LOADING_QUICK_SELECT, true);
            let track = fe.quick_track.track;
            fe.note(format!("ForceStartTrackMessage {{{track:#010x}}} (A_TrackQuickStart)"));
            flow::launch(fe, env, track, true);
        }
        _ => {}
    }
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, dp: &str) -> Option<Value> {
    match dp {
        "dp_debug_menu" => Some(rows_value(cx, &fe.quick_track.rows)),
        "dp_debug_menu_index" => Some(Value::Number(f64::from(fe.quick_track.index))),
        _ => None,
    }
}

pub fn rows_value(cx: &mut Ctx, rows: &[Row]) -> Value {
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let o = Value::Object(cx.new_object());
        let _ = cx.set_member(&o, "strItem", Value::str(&r.item));
        let _ = cx.set_member(&o, "bEnabled", Value::Bool(r.enabled));
        let _ = cx.set_member(&o, "bFocusable", Value::Bool(r.focusable));
        if let Some(b) = r.back {
            let _ = cx.set_member(&o, "eventBack", Value::str(b));
        }
        if !r.highlight.is_empty() {
            let _ = cx.set_member(&o, "eventHighlight", Value::str(r.highlight));
            let _ = cx.set_member(&o, "eventHighlightParam", Value::Number(r.param as f64));
        }
        if let Some(a) = r.advance {
            let _ = cx.set_member(&o, "eventAdvance", Value::str(a));
        }
        out.push(o);
    }
    Value::Object(cx.new_array(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tracks_are_listed_once_quick_select_first() {
        let s = |k: u32, t: &str| (k, t.to_string());
        let explore = vec![s(1, "TXT_NM_DRP_B"), s(2, "TXT_NM_DRP_A"), s(3, "TXT_NM_DRP_B")];
        let quick = vec![s(10, "TXT_NM_DRP_A"), s(11, "TXT_NM_DRP_a"), s(12, "TXT_NM_DRP_C"), s(13, "TXT_NM_DRP_a")];
        let got: Vec<(u32, String, i64)> =
            listed(explore, quick).into_iter().map(|t| (t.key, t.title, t.drop_type)).collect();
        let want = [(12, "TXT_NM_DRP_C", 2), (11, "TXT_NM_DRP_a", 2), (2, "TXT_NM_DRP_A", 0), (1, "TXT_NM_DRP_B", 0)];
        assert_eq!(got, want.map(|(k, t, d)| (k, t.to_string(), d)));
        assert!(listed(Vec::new(), Vec::new()).is_empty());
    }
}
