use ssx_assets::career::CareerDb;
use ssx_assets::career::profile::Profile;
use ssx_assets::career::store::StoreItem;
use ssx_ridernet_proto::EntityId;
use ssx_ridernet_proto::wall::{EquipmentStat, EquipmentUpdate, FeInfo, NameInfo};

use crate::game::fe::inventory::Inventory;

pub const MAX_UPDATES: usize = 25;
pub const NO_TIME_MS: u32 = 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub sender: EntityId,
    pub grant: StoreItem,
}

pub struct Store<'a> {
    pub inventory: &'a mut Option<Box<Inventory>>,
    pub career: &'a CareerDb,
    pub now_ms: i64,
}

pub fn grant(u: &EquipmentUpdate, now: u32, store_now_ms: i64) -> Option<StoreItem> {
    let run_out = u.unk_etim != 0 && now >= u.unk_etim;
    if run_out {
        return None;
    }
    let left = u.unk_etim.wrapping_sub(now);
    let ms = if (left as i32) > 0 { left.wrapping_mul(1000) } else { NO_TIME_MS };
    let mut stats = [(-1, 0); 6];
    for (slot, s) in stats.iter_mut().zip(&u.unk_stat) {
        *slot = (i64::from(s.unk_type), s.unk_valu);
    }
    let n = &u.unk_name;
    let word = |w: u32| i64::from(w as i32);
    Some(StoreItem {
        id: u32::MAX,
        template: 0,
        kind: i64::from(u.unk_type),
        slot: i64::from(u.unk_grtp),
        level: word(u.unk_fein.unk_lvl),
        rarity: word(u.unk_fein.unk_rare),
        charlock: u.unk_lock,
        descriptions: [u.unk_dky1, u.unk_dky2],
        cost: word(u.unk_fein.unk_cost),
        stats,
        name_format: [n.unk_name, n.unk_desc, n.unk_stat, n.unk_equp].map(i64::from),
        special: false,
        mystery: false,
        wall_id: u.unk_ewid.map_or(-1, i64::from),
        sponsor: 0,
        duration_ms: i64::from(ms),
        expires_ms: store_now_ms.saturating_add(i64::from(ms)),
        made: None,
    })
}

pub fn update_of(item: &StoreItem) -> Option<EquipmentUpdate> {
    let wall = item.wall_id as u32;
    if wall == 0 || wall == u32::MAX {
        return None;
    }
    let unk_stat = item
        .stats
        .iter()
        .filter(|&&(kind, _)| kind as i32 != -1)
        .map(|&(kind, value)| EquipmentStat { unk_type: kind as u8, unk_valu: value })
        .collect();
    let [name, desc, stat, equp] = item.name_format.map(|w| w as i32);
    Some(EquipmentUpdate {
        unk_ewid: Some(wall),
        unk_type: item.kind as u8,
        unk_grtp: item.slot as u8,
        unk_stat,
        unk_name: NameInfo { unk_name: name, unk_desc: desc, unk_stat: stat, unk_equp: equp },
        unk_fein: FeInfo { unk_cost: item.cost as u32, unk_lvl: item.level as u32, unk_rare: item.rarity as u32 },
        unk_lock: item.charlock,
        unk_dky1: item.descriptions[0],
        unk_dky2: item.descriptions[1],
        unk_etim: 0,
    })
}

pub fn keep(list: &mut Vec<Slot>, sender: EntityId, grant: StoreItem) -> bool {
    if grant.wall_id as u32 == u32::MAX || list.len() >= MAX_UPDATES {
        return false;
    }
    list.push(Slot { sender, grant });
    true
}

pub fn grant_to_store(profile: &Profile, store: &mut Store<'_>, grant: &StoreItem) -> String {
    let wall = grant.wall_id as u32;
    if profile.generated.values().any(|g| g.wall_id as u32 == wall) {
        return format!("0x824A7400: the wall id {wall:#x} is owned");
    }
    let career = store.career;
    let inv = &mut **store.inventory.get_or_insert_with(|| Box::new(Inventory::new(career)));
    match inv.store.grant(&inv.data, grant, inv.rider) {
        Ok(id) => format!("0x8248B708: granted as stock item {id} (wall id {wall:#x})"),
        Err(e) => format!("0x8248B708: no stock item ({e:?})"),
    }
}
