use super::*;
use crate::game::fe::ActionParam;
use crate::game::fe::hint::INPUT_LOCK_COUNT;
use crate::game::liveevents::screen::{DropRecords, FeRecords, Selection, custom_events};
use crate::game::liveevents::ui;

pub const DP_ENABLED: &str = "dp_custom_events_list_enabled";
pub const DP_DATA: &str = "dp_custom_events_list_data";
pub const DP_INDEX: &str = "dp_custom_events_list_index";
pub const HIGHLIGHTED: &str = "A_TrackCustomEventHighlighted";
pub const CREATE_ROW: i32 = -1;
pub const H2H_ROW: i32 = -2;

pub fn input_lock(values: &mut UiValues, release: bool) {
    let n = values.int(INPUT_LOCK_COUNT);
    let n = if release { n.saturating_sub(1).max(0) } else { n.saturating_add(1) };
    values.set_int(INPUT_LOCK_COUNT, n);
}

pub fn set_open(fe: &mut FrontEnd, values: &mut UiValues, open: bool) {
    fe.globe.custom_list_open = open;
    input_lock(values, !open);
    if open {
        fe.publish.push(DP_DATA.into());
    }
    fe.publish.push(DP_ENABLED.into());
}

fn publish_index(fe: &mut FrontEnd, index: i32) {
    fe.globe.custom_list_index = index;
    fe.publish.push(DP_INDEX.into());
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, values: &UiValues, loc: &mut Localization, dp: &str) -> Option<Value> {
    match dp {
        DP_ENABLED => Some(Value::Bool(fe.globe.custom_list_open)),
        DP_INDEX => Some(Value::Number(f64::from(fe.globe.custom_list_index))),
        DP_DATA => {
            let mut rows = Vec::new();
            for (i, name) in values.list(ui::CUSTOM_EVENT_NAMES).iter().enumerate() {
                let o = Value::Object(cx.new_object());
                let _ = cx.set_member(&o, "strItem", Value::str(name));
                let _ = cx.set_member(&o, "bEnabled", Value::Bool(true));
                let _ = cx.set_member(&o, "eventHighlight", Value::str(HIGHLIGHTED));
                let _ = cx.set_member(&o, "eventHighlightParam", Value::Number(i as f64));
                rows.push(o);
            }
            let tu302 = fe.executable.runs_head_to_head();
            let mut create_row = |key: &str, param: f64| {
                let o = Value::Object(cx.new_object());
                let text = loc.text(key);
                let _ = cx.set_member(&o, "strItem", Value::str(&text));
                let _ = cx.set_member(&o, "bEnabled", Value::Bool(true));
                let _ = cx.set_member(&o, "bUseBlueTint", Value::Bool(true));
                let _ = cx.set_member(&o, "eventHighlight", Value::str(HIGHLIGHTED));
                let _ = cx.set_member(&o, "eventHighlightParam", Value::Number(param));
                o
            };
            if tu302 && values.int(ui::IS_HEAD_TO_HEAD_ENABLED) != 0 {
                rows.push(create_row("TXT_LIVEEVENT_CREATE_H2H_EVENT", f64::from(H2H_ROW)));
            }
            let key = if tu302 { "TXT_LIVEEVENT_CREATE_GLOBAL_EVENT" } else { "TXT_LIVEEVENT_CREATE_EVENT" };
            rows.push(create_row(key, f64::from(CREATE_ROW)));
            Some(Value::Object(cx.new_array(rows)))
        }
        _ => None,
    }
}

fn records(fe: &FrontEnd) -> FeRecords<'_> {
    FeRecords { career: &fe.career, quick: &fe.quick_track.made, class: &fe.ui_drops }
}

pub fn select_node(fe: &mut FrontEnd, env: &mut FeEnv, key: u32) {
    fe.note(format!("FEGlobeNodeSelection {{{key:#010x}, 3}}; message 0x14649424 {{{key:#010x}}}"));
    super::drop_chosen(fe, env, key);
    crate::game::fe::progression::go_to_node(fe, key, 2);
    if let Some(s) = fe.globe_scene.as_mut() {
        s.select_drop(key);
    }
}

fn fctiwz(v: f64) -> i32 {
    if v.is_nan() { i32::MIN } else { v as i32 }
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    match action {
        HIGHLIGHTED => highlighted(fe, env, fctiwz(param.number)),
        "A_TrackGlobalEventInfoChanged" => info_changed(fe, env, param.number as u32),
        "A_LiveEventEnterGlobalDrop" if env.values.bool(SPONSORED_TRANSITIONING) => {
            env.values.set_bool(SPONSORED_TRANSITIONING, false);
            fe.busy.release(env, crate::game::fe::busy::LEVEL);
        }
        _ => {}
    }
}

pub const SPONSORED_TRANSITIONING: u16 = 0xBC;

fn highlighted(fe: &mut FrontEnd, env: &mut FeEnv, index: i32) {
    if !fe.globe.custom_list_open {
        return;
    }
    let tu302 = fe.executable.runs_head_to_head();
    let key = if index == CREATE_ROW || (tu302 && index == H2H_ROW) {
        if tu302 {
            env.values.set_int(ui::CREATE_H2H_EVENT, i32::from(index == H2H_ROW));
        }
        Some(fe.globe.custom_list_drop)
    } else {
        // PORT(choice): an index outside UI 0x154's keys selects nothing: the console read the vector's word at the
        // index without a bound (`0x825EBF74`…`0x825EBF80`: `slwi`, `lwzx`), memory past the keys; the index is the
        // row's `eventHighlightParam`, from a list the Flash may still show after UI 0x154 was rebuilt shorter.
        usize::try_from(index).ok().and_then(|i| env.values.ints(ui::CUSTOM_EVENT_KEYS).get(i)).map(|&k| k as u32)
    };
    if let Some(key) = key {
        select_node(fe, env, key);
    }
}

fn info_changed(fe: &mut FrontEnd, env: &mut FeEnv, key: u32) {
    if fe.game_mode != 3 || !records(fe).lookup(key).valid() {
        return;
    }
    if key == fe.globe.provider_node {
        fe.note(format!("SelectedGlobeNodeMessage {{3, {key:#010x}}} (A_TrackGlobalEventInfoChanged)"));
        node_message(fe, env, Selection::Drop(key));
    }
    let status = records(fe).record(key).map_or(0, |e| e.custom_status);
    if status == 1 && (key == fe.globe.custom_list_drop || key == fe.globe.provider_node) {
        custom_events(env.values, env.live_events.0, &records(fe), key);
        if fe.globe.custom_list_open {
            fe.publish.push(DP_DATA.into());
        }
    }
}

pub fn builder_selected(fe: &mut FrontEnd, env: &mut FeEnv, key: u32) {
    if fe.game_mode != 3 || fe.globe.custom_list_open {
        return;
    }
    if records(fe).record(key).map_or(0, |e| e.custom_status) != 2 {
        return;
    }
    let parent = env.live_events.0.generated.parent(key);
    fe.globe.custom_list_drop = parent;
    custom_events(env.values, env.live_events.0, &records(fe), parent);
    set_open(fe, env.values, true);
    if let Some(i) = env.values.ints(ui::CUSTOM_EVENT_KEYS).iter().position(|&k| k == i64::from(key)) {
        publish_index(fe, i32::try_from(i).unwrap_or(i32::MAX));
    }
}

pub fn node_message(fe: &mut FrontEnd, env: &mut FeEnv, selection: Selection) {
    if let Selection::Drop(drop) = selection
        && let Some(focus) = super::drop_focus(&fe.career, drop)
    {
        (fe.globe.range, fe.globe.peak, fe.globe.drop) = focus;
    }
    super::live::node_selected(fe, env, selection);
    super::write_panels(fe, env);
}

pub fn custom_branch(fe: &mut FrontEnd, env: &mut FeEnv, drop: u32) {
    if !fe.globe.custom_list_open {
        fe.globe.custom_list_drop = drop;
        set_open(fe, env.values, true);
        fe.play_sound(2);
    } else {
        fe.play_sound(5);
        fe.go_to_screen(env, 6);
    }
}
