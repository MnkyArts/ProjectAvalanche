use super::*;
use ssx_formats::attrib::fnv1;

pub(super) fn fctiwz(v: f64) -> i32 {
    if v.is_nan() { i32::MIN } else { v as i32 }
}

impl Equipment {
    pub fn inventory_setup(&mut self, max: f64, unselectable: f64) {
        (self.inv_max, self.inv_unselectable) = (fctiwz(max), fctiwz(unselectable));
        (self.inv_first, self.inv_focus, self.inv_step) = (0, 0, 0);
    }

    pub fn inventory_step(&mut self, step: f64) {
        let d = fctiwz(step);
        if d < 1 {
            if self.inv_first > 0 {
                self.inv_first = self.inv_first.wrapping_add(d);
            } else {
                self.inv_focus = self.inv_focus.wrapping_add(d);
            }
        } else if self.inv_unselectable <= self.inv_focus {
            self.inv_first = self.inv_first.wrapping_add(d);
        } else {
            self.inv_focus = self.inv_focus.wrapping_add(d);
        }
        self.inv_index = self.inv_focus;
        self.inv_step = d.wrapping_abs();
    }

    pub fn inventory_sold(&mut self) {
        let shown = i32::try_from(self.inventory.len()).unwrap_or(i32::MAX);
        if shown > self.inv_focus.wrapping_add(25) {
            return;
        }
        if self.inv_first >= 1 {
            self.inv_first = self.inv_first.wrapping_sub(self.inv_step);
        } else if self.inv_focus > 0 {
            self.inv_focus = self.inv_focus.wrapping_sub(self.inv_step);
            self.inv_index = self.inv_focus;
        }
    }
}

fn entry(list: &[UiItem], index: usize) -> Option<(u32, u8)> {
    list.get(index).map(|u| (u.key, u.src))
}

fn fill(fe: &mut FrontEnd, env: &mut FeEnv, item: Option<UiItem>) {
    if let Some(u) = item {
        fill_entry(&mut fe.equipment.gear_info, env.loc, env.values, &u);
    }
}

fn live(fe: &FrontEnd, list: List, index: usize) -> Option<UiItem> {
    let inv = fe.equipment.inv.as_ref()?;
    match list {
        List::Items => inv.owned_list.get(index),
        List::Store => inv.store_list.get(index),
        List::Inventory => inv.inventory_list.get(index),
    }
    .cloned()
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    let index = usize::try_from(fctiwz(param.number)).unwrap_or(usize::MAX);
    match action {
        "A_GameAdvanceFlow" => match live_event_gate(fe.fe_mode, env.values.int(0x18F) as u32, env.values.bool(0x5B)) {
            Some(event) => env.nav_events.push(event.into()),
            None => advance(fe, env),
        },
        "A_LiveEventJoinResult" => join_result(fe, env, fctiwz(param.number)),
        "A_EquipmentBackCategory" => match fe.equipment.state {
            state::RIDER => {
                fe.play_sound(4);
                back_out(fe, env);
            }
            state::GEAR => {
                let (k, slot) = (kind_of(fe.equipment.category), usize::try_from(fe.equipment.slot).unwrap_or(0));
                let mut inv = inv(fe);
                inv.close_category(&fe.career, &fe.profile, k, slot);
                fe.equipment.inv = Some(inv);
                set_category(fe, env, fe.equipment.category);
                fe.equipment.state = state::READY;
                fe.equipment.score = env.values.int(0x6C);
                fe.publish.extend(
                    [
                        "dp_screen_state",
                        "dp_selected_rider",
                        "dp_equipment_categories",
                        "dp_equipment_categories_index",
                        "dp_equipment_score",
                    ]
                    .map(String::from),
                );
            }
            _ => {}
        },
        "A_EquipmentCategoryHighlight" if matches!(fe.equipment.state, state::READY | state::READY_CATEGORY) => {
            fe.equipment.focus = None;
            fe.equipment.category = fctiwz(param.field("category")).wrapping_add(1);
            fe.equipment.slot = fctiwz(param.field("slot"));
            publish_list(fe, "dp_equipment_items");
            publish_list(fe, "dp_store_items");
            let k = usize::try_from(kind_of(fe.equipment.category)).unwrap_or(0);
            let slot = usize::try_from(fe.equipment.slot).unwrap_or(0);
            let gear = fe.equipment.inv.as_ref().and_then(|i| {
                let n = |&n: &i64| usize::try_from(n).unwrap_or(0);
                let before = i.category_slots.iter().take(k).map(n).fold(0usize, usize::saturating_add);
                i.selected_gear.get(before.saturating_add(slot).saturating_add(1)).cloned()
            });
            fill(fe, env, gear);
            fe.publish.push("dp_selected_gear_info".into());
        }
        "A_EquipmentCategorySelect" => {
            fe.equipment.state = state::GEAR;
            let (k, slot) = (kind_of(fe.equipment.category), usize::try_from(fe.equipment.slot).unwrap_or(0));
            let mut inv = inv(fe);
            inv.open_category(&fe.career, &fe.profile, k, slot);
            let survival = inv.survival;
            fe.equipment.inv = Some(inv);
            set_category(fe, env, fe.equipment.category);
            if let Some(inv) = fe.equipment.inv.as_mut() {
                inv.survival = survival;
            }
            env.values.set_int(0x6C, survival);
            fe.publish.push("dp_screen_state".into());
        }
        "A_EquipmentBackReady" => {
            if fe.equipment.rider_count == 1 {
                back_out(fe, env);
                return;
            }
            fe.equipment.slot = 0;
            fe.equipment.category = 0;
            set_category(fe, env, 0);
            publish_list(fe, "dp_playable_characters");
            fe.publish.push("dp_playable_characters_index".into());
            fe.equipment.state = state::RIDER;
            fe.publish.push("dp_screen_state".into());
        }
        "A_EquipmentItemSelected" => {
            let Some(item) = fe.equipment.list.get(index).cloned() else { return };
            if fe.equipment.category != 0 {
                if item.has(flag::AVAILABLE) {
                    select(fe, env, List::Items, index);
                }
                return;
            }
            fe.equipment.rider_index = i32::try_from(index).unwrap_or(0);
            fe.equipment.last_rider = item.key;
            env.values.set_int(0x65, item.key as i32);
            if !item.has(flag::AVAILABLE) {
                fe.equipment.pending = Some((List::Items, index));
                purchase(fe, env, List::Items, index);
                return;
            }
            let drop = fe.current_drop;
            if crate::game::fe::globe::TUTORIAL_DROPS.contains(&drop) || drop == crate::game::fe::globe::FINAL_DROP {
                scripted_drop_rider(fe, env, &item, drop);
                return;
            }
            select(fe, env, List::Items, index);
        }
        "Loaded" => {}
        _ => highlight_action(fe, env, action, param, index),
    }
}

fn scripted_drop_rider(fe: &mut FrontEnd, env: &mut FeEnv, item: &UiItem, drop: u32) {
    fe.note("equipment: a scripted drop's rider (0x825FDC78): message 0x17D251BE, the rider and the drop's items");
    fe.messages.push(crate::game::fe::FeMessage::LoadoutRefresh);
    loadout_refresh(fe, env);
    equip_entry(fe, env, item);
    scripted_drop_items(fe, env, item.key, drop);
    fe.equipment.state = state::ADVANCE;
    advance_confirmed(fe, env);
}

pub(super) fn scripted_drop_items(fe: &mut FrontEnd, env: &mut FeEnv, rider: u32, drop: u32) {
    let name = fe.career.riders.iter().find(|r| r.key == rider).map(|r| r.display_name.to_ascii_lowercase());
    if let Some(name) = name {
        flow_equip(fe, env, fnv1(format!("suit_default_{name}").as_bytes()), 0);
    }
    if drop == SKYBOARDING_DROP {
        for key in TUTORIAL_ITEMS {
            flow_equip(fe, env, key, 0);
        }
    } else if drop == GROUND_TUTORIAL_DROP {
        flow_equip(fe, env, GROUND_TUTORIAL_BOARD, 0);
    } else if drop == crate::game::fe::globe::FINAL_DROP {
        fe.messages.push(crate::game::fe::FeMessage::LoadoutRefresh);
        loadout_refresh(fe, env);
        for &(key, slot) in &crate::game::fe::progression::FINAL_DROP_ITEMS[2..] {
            flow_equip(fe, env, key, i64::from(slot));
        }
    }
}

fn highlight_action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam, index: usize) {
    match action {
        "A_EquipmentItemHighlighted" => {
            let Some(e) = entry(&fe.equipment.list, index) else { return };
            fe.equipment.focus = Some((List::Items, index));
            preview(fe, env, Some(e));
            fe.equipment.score = env.values.int(0x6C);
            let item = live(fe, List::Items, index);
            fill(fe, env, item);
            fe.publish.extend(["dp_equipment_score", "dp_selected_gear_info", "dp_selected_rider"].map(String::from));
        }
        "A_EquipmentRiderHighlighted" if fe.equipment.category == 0 => {
            let Some(e) = entry(&fe.equipment.list, index) else { return };
            fe.equipment.focus = Some((List::Items, index));
            preview(fe, env, Some(e));
            let item = live(fe, List::Items, index);
            fill(fe, env, item);
            fe.publish.extend(["dp_selected_gear_info", "dp_selected_rider_info"].map(String::from));
        }
        "A_EquipmentOptimizeGear" if matches!(fe.equipment.state, state::READY | state::READY_CATEGORY) => {
            let mut inv = inv(fe);
            let drop = drop_info(fe);
            inv.optimize(&fe.career, &fe.profile, env.loc, drop.as_ref());
            inv.save_loadout(&fe.career, &mut fe.profile);
            env.values.set_int(0x6C, inv.survival);
            env.values.set_int(0x64, inv.inventory_size);
            write_boosts(&mut inv, env.values);
            fe.equipment.inv = Some(inv);
            fe.equipment.score = env.values.int(0x6C);
            fe.publish.extend(["dp_equipment_score", "dp_equipment_categories"].map(String::from));
        }
        "A_EquipmentStoreItemSelected" => {
            fe.equipment.pending = Some((List::Store, index));
            purchase(fe, env, List::Store, index);
        }
        "A_EquipmentStoreItemHighlighted" => {
            let Some(e) = entry(&fe.equipment.store, index) else { return };
            fe.equipment.focus = Some((List::Store, index));
            preview(fe, env, Some(e));
            fe.equipment.score = env.values.int(0x6C);
            let item = live(fe, List::Store, index);
            fill(fe, env, item);
            fe.publish.extend(["dp_equipment_score", "dp_selected_gear_info", "dp_selected_rider"].map(String::from));
        }
        "A_EquipmentRefreshStore" => {
            publish_list(fe, "dp_equipment_items");
            publish_list(fe, "dp_store_items");
        }
        "A_EquipmentViewMoreSelected" => {
            fe.equipment.state = state::INVENTORY;
            fe.equipment.focus = None;
            save_state(fe, env);
            fe.go_to_screen(env, screens::id::EQUIPMENT_INVENTORY);
        }
        "A_EquipmentViewMoreHighlighted" if fe.equipment.state == state::GEAR => {
            fe.equipment.focus = None;
            preview(fe, env, None);
            fe.equipment.score = env.values.int(0x6C);
            fill_view_more(&mut fe.equipment.gear_info, env.loc, env.values, fe.equipment.category);
            fe.publish.extend(["dp_equipment_score", "dp_selected_gear_info"].map(String::from));
        }
        "A_EquipmentInventorySetup" => {
            fe.equipment.inventory_setup(param.field("maxData"), param.field("unselectableData"));
        }
        "A_EquipmentInventoryRequestData" => {
            fe.equipment.inventory_step(param.number);
            publish_list(fe, "dp_inventory_items");
            fe.publish.push("dp_inventory_items_index".into());
        }
        "A_EquipmentInventoryItemSelected" => select(fe, env, List::Inventory, index),
        "A_EquipmentInventoryItemHighlighted" => {
            let Some(e) = entry(&fe.equipment.inventory, index) else { return };
            fe.equipment.focus = Some((List::Inventory, index));
            preview(fe, env, Some(e));
            let at = usize::try_from(fe.equipment.inv_first).ok().and_then(|f| f.checked_add(index));
            let item = at.and_then(|a| live(fe, List::Inventory, a));
            fill(fe, env, item);
            fe.publish.push("dp_selected_gear_info".into());
        }
        "A_EquipmentInventoryItemBack" => {
            fe.equipment.state = state::GEAR;
            fe.equipment.focus = None;
            save_state(fe, env);
            fe.go_to_screen(env, screens::id::EQUIPMENT);
        }
        "A_EquipmentSellGear" => {
            fe.equipment.pending = Some((List::Inventory, index));
            env.nav_events.push("equip_sell_confirm_popup".into());
        }
        "A_EquipmentPurchaseRiderLevel" => purchase_rider_level(fe, env, fctiwz(param.number)),
        "A_EquipmentShowHelp" => crate::game::fe::hint::gear_help(fe, env, param.number, true),
        _ => {}
    }
}

pub fn live_event_gate(fe_mode: i32, remaining_ms: u32, member: bool) -> Option<&'static str> {
    if fe_mode != 3 {
        return None;
    }
    match (member, remaining_ms) {
        (true, 0) => Some("equipment_open_liveevent_ended"),
        (true, _) => None,
        (false, 0..=60_000) => Some("equipment_open_liveevent_ended"),
        (false, 60_001..=180_000) => Some("equipment_open_liveevent_warning"),
        (false, _) => None,
    }
}

pub fn join_failure_text(code: i32) -> Option<&'static str> {
    match code {
        0 => None,
        1 => Some("TXT_LE_JOIN_FAIL_EVENT_FULL"),
        2 => Some("TXT_LE_JOIN_FAIL_INVALID_EVENT"),
        3 => Some("TXT_LE_JOIN_FAIL_PERMISSION_DENIED"),
        _ => Some("TXT_LE_JOIN_FAIL_GENERIC"),
    }
}

pub const JOIN_FAILURE_EVENT: &str = "go_to_live_event_join_failure_popup";
pub const JOIN_FAILURE_CLOSE: &str = "close_live_event_join_failure_popup";

fn join_result(fe: &mut FrontEnd, env: &mut FeEnv, code: i32) {
    let Some(text) = join_failure_text(code) else {
        fe.note("equipment: A_LiveEventJoinResult 0: game setup, save (FE manager +0xC4)");
        game_setup(fe);
        crate::game::fe::savemgr::fe_manager_save(fe, env);
        return;
    };
    fe.note(format!("equipment: A_LiveEventJoinResult {code}: {text}"));
    fe.equipment.state = state::READY;
    fe.publish.push("dp_screen_state".into());
    use crate::game::fe::saveload;
    let body = env.loc.text(text);
    env.values.set_str(saveload::MESSAGE, body);
    env.values.set_int(saveload::DEFAULT_BUTTON, 0);
    env.values.set_int(saveload::TYPE, 0);
    env.values.set_str(saveload::IMAGE, "");
    let label = env.loc.text("TXT_OK");
    let ok = crate::game::values::PopupButton { label, event: JOIN_FAILURE_CLOSE.into(), event_data: 0 };
    env.values.set(saveload::BUTTONS, crate::game::values::UiValue::Buttons(vec![ok]));
    env.nav_events.push(JOIN_FAILURE_EVENT.into());
}
