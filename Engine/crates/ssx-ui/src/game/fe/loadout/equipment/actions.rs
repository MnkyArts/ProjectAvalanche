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
        compare_with_slot(fe);
    }
}

/// What's equipped in the option highlighted (its kind and slot); none in a locked slot.
pub(super) fn slot_item(fe: &FrontEnd) -> Option<UiItem> {
    let k = usize::try_from(kind_of(fe.equipment.category)).unwrap_or(0);
    let slot = usize::try_from(fe.equipment.slot).unwrap_or(0);
    // (a locked slot (the Custom Event Menus mod's slots past the rider's own): no gear in it)
    let locked = super::data::slot_locked(fe);
    fe.equipment.inv.as_ref().filter(|_| !locked).and_then(|i| {
        let n = |&n: &i64| usize::try_from(n).unwrap_or(0);
        let before = i.category_slots.iter().take(k).map(n).fold(0usize, usize::saturating_add);
        i.selected_gear.get(before.saturating_add(slot).saturating_add(1)).cloned()
    })
}

/// The item information's stat differences: from what's equipped in the option highlighted (as the menus compare
/// them: `render::relayout_stat_numbers`).
pub(super) fn compare_with_slot(fe: &FrontEnd) {
    // (the mods' menus only: the game's information shows no differences)
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    crate::render::set_compared_stat_numbers(slot_item(fe).map(|u| shown_stats(&u)).unwrap_or_default());
}

fn live(fe: &FrontEnd, list: List, index: usize) -> Option<UiItem> {
    let inv = fe.equipment.inv.as_ref()?;
    match list {
        // (the list as shown: the suit window's eight, or all of them)
        List::Items if ssx_core::rider_showcase::enabled() => fe.equipment.list.get(index),
        List::Items => inv.owned_list.get(index),
        List::Store => inv.store_list.get(index),
        List::Inventory => inv.inventory_list.get(index),
    }
    .cloned()
}

/// The item information for the option highlighted (its kind and slot): what's equipped there (not an item last
/// hovered in a list).
pub(super) fn show_selected(fe: &mut FrontEnd, env: &mut FeEnv) {
    let gear = slot_item(fe);
    fill(fe, env, gear);
    fe.publish.push("dp_selected_gear_info".into());
}

/// The suit window shut (back): the options again.
pub(super) fn close_window(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.equipment.set_expanded(false);
    let (k, slot) = (kind_of(fe.equipment.category), usize::try_from(fe.equipment.slot).unwrap_or(0));
    let mut inv = inv(fe);
    inv.close_category(&fe.career, &fe.profile, k, slot);
    fe.equipment.inv = Some(inv);
    set_category(fe, env, fe.equipment.category);
    fe.equipment.state = state::READY;
    fe.equipment.score = env.values.int(0x6C);
    // (the Custom Event Menus mod: the item last hovered in the window forgotten: the option's information what's
    // equipped there, the rider not wearing the hovered item)
    if ssx_core::rider_showcase::enabled() {
        hover(fe, None);
        show_selected(fe, env);
    }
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

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    let index = usize::try_from(fctiwz(param.number)).unwrap_or(usize::MAX);
    if action == "A_EquipmentCategoryHighlight" {
        super::gear_steps_moved();
    }
    match action {
        "A_GameAdvanceFlow" => advance(fe, env),
        // (the Custom Event Menus mod: back in the shop's window: the shop shut)
        "A_EquipmentBackCategory" if fe.equipment.state == state::GEAR && fe.equipment.shop.is_some() => {
            super::shop_back(fe, env);
        }
        "A_EquipmentBackCategory" => match fe.equipment.state {
            state::RIDER => {
                fe.play_sound(4);
                back_out(fe, env);
            }
            state::GEAR => close_window(fe, env),
            // (the Custom Event Menus mod: the options up already, the menus still waiting to be taken back to them
            // (the shop shut from under them): told again)
            state::READY | state::READY_CATEGORY if ssx_core::rider_showcase::enabled() => {
                fe.publish.push("dp_screen_state".into());
            }
            _ => {}
        },
        "A_EquipmentCategoryHighlight" if matches!(fe.equipment.state, state::READY | state::READY_CATEGORY) => {
            fe.equipment.focus = None;
            fe.equipment.category = fctiwz(param.field("category")).wrapping_add(1);
            fe.equipment.slot = fctiwz(param.field("slot"));
            publish_list(fe, "dp_equipment_items");
            publish_list(fe, "dp_store_items");
            show_selected(fe, env);
        }
        "A_EquipmentCategorySelect" => {
            fe.equipment.state = state::GEAR;
            // (the Custom Event Menus mod: the suit window opens with all its items shown (no eight and View More))
            fe.equipment.set_expanded(ssx_core::rider_showcase::enabled() && fe.equipment.category != 0);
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
            fe.equipment.highlight = None;
            fe.publish.push("dp_screen_state".into());
        }
        // (the Custom Event Menus mod: A on an item in the shop's window: bought)
        "A_EquipmentItemSelected" if fe.equipment.shop.is_some() && fe.equipment.state == state::GEAR => {
            super::shop_buy(fe, env, index);
        }
        "A_EquipmentItemSelected" => {
            let Some(item) = fe.equipment.list.get(index).cloned() else { return };
            // (the Custom Event Menus mod: the suit or board worn (first, shaded): already on, nothing to do)
            if ssx_core::rider_showcase::enabled() && fe.equipment.category != 0 && item.has(flag::EQUIPPED) {
                fe.play_sound(3);
                return;
            }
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
            super::gear_steps_entered();
            select(fe, env, List::Items, index);
        }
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
    // (the Custom Event Menus mod: a list's item highlighted after its window's shut (the menu highlights its list's
    // last item again as it goes): not shown, the option's own item stays in the information)
    if ssx_core::rider_showcase::enabled()
        && matches!(action, "A_EquipmentItemHighlighted" | "A_EquipmentStoreItemHighlighted")
        && matches!(fe.equipment.state, state::READY | state::READY_CATEGORY)
    {
        return;
    }
    match action {
        "A_EquipmentItemHighlighted" => {
            let Some(e) = entry(&fe.equipment.list, index) else { return };
            fe.equipment.focus = Some((List::Items, index));
            hover(fe, Some((List::Items, index)));
            preview(fe, env, Some(e));
            fe.equipment.score = env.values.int(0x6C);
            let item = live(fe, List::Items, index);
            fill(fe, env, item);
            fe.publish.extend(["dp_equipment_score", "dp_selected_gear_info", "dp_selected_rider"].map(String::from));
        }
        "A_EquipmentRiderHighlighted" if fe.equipment.category == 0 => {
            let Some(e) = entry(&fe.equipment.list, index) else { return };
            fe.equipment.focus = Some((List::Items, index));
            fe.equipment.highlight = Some(index);
            preview(fe, env, Some(e));
            let item = live(fe, List::Items, index);
            fill(fe, env, item);
            fe.publish.extend(["dp_selected_gear_info", "dp_selected_rider_info"].map(String::from));
        }
        // (the Custom Event Menus mod: no Optimize (its button's gone from the Survival box), X does nothing)
        "A_EquipmentOptimizeGear" if ssx_core::rider_showcase::enabled() => {}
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
            hover(fe, Some((List::Store, index)));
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
        // (the Custom Event Menus mod: the suit window's items all shown in it, six wide, not the full list's screen)
        "A_EquipmentViewMoreSelected"
            if ssx_core::rider_showcase::enabled()
                && fe.equipment.state == state::GEAR
                && fe.equipment.category != 0 =>
        {
            fe.equipment.set_expanded(true);
            hover(fe, None);
            publish_list(fe, "dp_equipment_items");
        }
        "A_EquipmentViewMoreSelected" => {
            fe.equipment.state = state::INVENTORY;
            fe.equipment.focus = None;
            save_state(fe, env);
            fe.go_to_screen(env, screens::id::EQUIPMENT_INVENTORY);
        }
        "A_EquipmentViewMoreHighlighted" if fe.equipment.state == state::GEAR => {
            fe.equipment.focus = None;
            hover(fe, None);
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
            hover(fe, at.map(|a| (List::Inventory, a)));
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
        // (the 3D Rider Select mod: no attribute descriptions (Y), Y is a suit's favourite there)
        "A_EquipmentShowHelp" if ssx_core::rider_showcase::enabled() => {}
        "A_EquipmentShowHelp" => crate::game::fe::hint::gear_help(fe, env, param.number, true),
        _ => {}
    }
}

/// The Custom Event Menus mod: X on the suit window's hovered item, its items all shown: a first X asks (its prompt
/// reads "Confirm Sell"), a second on the same item within a moment sells it (as the full list's Sell does); the list
/// made again, the hovered place kept.
pub(super) fn sell_hovered(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some((List::Items, at)) = fe.equipment.hovered else { return };
    let Some(item) = live(fe, List::Items, at) else { return };
    if !item.has(flag::SELLABLE) || item.has(flag::EMPTY) || inventory::is_mystery(&item) {
        fe.play_sound(3);
        return;
    }
    let id = (item.key, item.src);
    let armed = fe.equipment.sell_armed.is_some_and(|(k, t)| k == id && fe.time - t <= super::SELL_CONFIRM_SECS);
    if !armed {
        fe.equipment.sell_armed = Some((id, fe.time));
        fe.play_sound(0);
        return;
    }
    fe.equipment.sell_armed = None;
    let survival = fe.equipment.inv.as_ref().map(|i| i.survival);
    if super::sell_entry(fe, env, (item.key, item.src)).is_none() {
        fe.play_sound(3);
        return;
    }
    fe.play_sound(2);
    set_category(fe, env, fe.equipment.category);
    super::wear_another(fe, env, (item.key, item.src));
    if let Some(s) = survival {
        if let Some(inv) = fe.equipment.inv.as_mut() {
            inv.survival = s;
        }
        env.values.set_int(0x6C, s);
    }
    publish_list(fe, "dp_equipment_items");
    let at = at.min(fe.equipment.list.len().saturating_sub(1));
    hover(fe, Some((List::Items, at)));
    // (the menu's own highlight moved there too: the last item sold, it was left past the list's end, and B (back)
    // did nothing till it was moved)
    crate::render::gear_goto(at);
    let item = live(fe, List::Items, at);
    fill(fe, env, item);
    fe.publish.push("dp_selected_gear_info".into());
}

/// The 3D Rider Select mod: the gear list's hovered item; a hovered suit or board is what the 3-D rider wears
/// meanwhile.
fn hover(fe: &mut FrontEnd, at: Option<(List, usize)>) {
    fe.equipment.hovered = at;
    fe.equipment.preview = None;
    if super::preview_kinds(fe.equipment.category)
        && let Some((list, i)) = at
        && let Some(item) = live(fe, list, i)
        && !item.has(flag::EMPTY)
        && !inventory::is_mystery(&item)
        && let Ok(kind) = usize::try_from(kind_of(fe.equipment.category))
    {
        let slot = usize::try_from(fe.equipment.slot).unwrap_or(0);
        fe.equipment.preview = Some((kind, slot, (item.key, item.src)));
    }
}

/// Y on a suit (see `take_suit_press`): an owned one marked favourite, or not.
pub(super) fn toggle_favourite(fe: &mut FrontEnd, env: &mut FeEnv) {
    let Some((list, at)) = fe.equipment.hovered.filter(|h| h.0 != List::Store) else { return };
    let Some(item) = live(fe, list, at) else { return };
    if item.has(flag::EMPTY) || inventory::is_mystery(&item) {
        return;
    }
    let on = inventory::favorites::toggle(&item);
    fe.note(format!(
        "equipment: suit {:#010x}/{} {}",
        item.key,
        item.src,
        if on { "a favourite" } else { "no favourite" }
    ));
    // (the lists again, favourites first; the score as it was)
    let survival = fe.equipment.inv.as_ref().map(|i| i.survival);
    set_category(fe, env, fe.equipment.category);
    if let Some(s) = survival {
        if let Some(inv) = fe.equipment.inv.as_mut() {
            inv.survival = s;
        }
        env.values.set_int(0x6C, s);
    }
    if fe.equipment.state == state::INVENTORY {
        publish_list(fe, "dp_inventory_items");
        fe.publish.push("dp_inventory_items_index".into());
    } else {
        publish_list(fe, "dp_equipment_items");
        publish_list(fe, "dp_store_items");
    }
    // (the highlight with the item, where the list (favourites first) has put it now: its information, and the rider
    // in it, as they were)
    let len = match list {
        List::Items => fe.equipment.list.len(),
        List::Store => fe.equipment.inv.as_ref().map_or(0, |i| i.store_list.len()),
        List::Inventory => fe.equipment.inv.as_ref().map_or(0, |i| i.inventory_list.len()),
    };
    let now =
        (0..len).find(|&i| live(fe, list, i).is_some_and(|u| u.key == item.key && u.src == item.src)).unwrap_or(at);
    hover(fe, Some((list, now)));
    if now != at && list == List::Items && fe.equipment.state == state::GEAR {
        crate::render::gear_goto(now);
    }
    let item = live(fe, list, now);
    fill(fe, env, item);
    fe.publish.push("dp_selected_gear_info".into());
}
