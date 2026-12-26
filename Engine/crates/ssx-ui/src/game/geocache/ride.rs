use ssx_assets::career::geotags::OnlineGeotags;
use ssx_physics::Vec3;
use ssx_physics::session::geotags::online_tier;
use ssx_physics::session::geotags::placing::{Item, Ui};
use ssx_physics::session::geotags::{GeotagEvent, GeotagRun, GeotagSource, OnlineRide, OnlineSpawn, SELF_SCHEMA};
use ssx_ridernet_proto::geocache::{GeoCacheGroup, GeoCacheId};

use super::thin::DropRecord;
use super::{GeoCache, Parts, ui};
use crate::game::fe::FrontEnd;
use crate::game::fe::inventory::Inventory;

const GEOTAGS: usize = ssx_assets::career::store::KIND_GEOTAG as usize;

fn entry_item(fe: &FrontEnd, inv: &Inventory, (key, src): (u32, u8)) -> Option<(Item, u8)> {
    let r = inv.record_unnamed(&fe.career, &fe.profile, key, src)?;
    let sponsor = match src {
        1 => fe.profile.generated.get(&key).map_or(0, |g| g.sponsor),
        _ => fe.career.items.iter().find(|i| i.key == key).map_or(0, |i| i.unk_b6ef00c6),
    };
    let item = Item { key: r.key, level: r.level as u32, rarity: r.rarity as u32, sponsor: sponsor as u32 };
    Some((item, r.src))
}

pub fn equipped_item(fe: &FrontEnd, last: Item) -> Item {
    let Some(inv) = fe.equipment.inv.as_deref() else { return Item { key: Item::NONE, ..last } };
    let found = inv.equipped[GEOTAGS]
        .iter()
        .filter_map(|&e| entry_item(fe, inv, e))
        .find(|(item, src)| !Inventory::is_empty_item(GEOTAGS as i64, item.key, *src));
    found.map_or(Item { key: Item::NONE, ..last }, |(item, _)| item)
}

pub fn preview_levels(fe: &FrontEnd) -> Vec<u32> {
    let Some(inv) = fe.equipment.inv.as_deref() else { return Vec::new() };
    let list = &inv.equipped[GEOTAGS];
    let count = list.iter().filter(|&&(k, s)| !Inventory::is_empty_item(GEOTAGS as i64, k, s)).count();
    list.iter().take(count).map(|&e| entry_item(fe, inv, e).map_or(0, |(item, _)| item.level)).collect()
}

fn spawn_of(id: u64, group: &GeoCacheGroup, schema: usize) -> Option<OnlineSpawn> {
    let f = group.flags.last()?;
    Some(OnlineSpawn { schema, kind: group.kind as u32, key: id, position: Vec3::new(f.x, f.y, f.z) })
}

impl GeoCache {
    pub fn online_ride(&self, preview_levels: Vec<u32>, collected: &OnlineGeotags) -> Option<OnlineRide> {
        let d = self.drop.as_ref()?;
        let room = self.cap.saturating_sub(preview_levels.len());
        let own = d.own.iter().take(room).filter_map(|r| spawn_of(r.id, &r.group, SELF_SCHEMA)).collect();
        let sources = self
            .spawned()
            .into_iter()
            .filter_map(|r| match r {
                DropRecord::Online(o) => {
                    let g = &o.group;
                    spawn_of(o.id.get(), g, online_tier(g.kind as u32, g.option_1, g.option_2))
                        .map(GeotagSource::Online)
                }
                DropRecord::Disc(d) => Some(GeotagSource::Disc(d)),
            })
            .collect();
        let (state, online_collected) = (self.place.clone(), collected.keys().into_iter().collect());
        let link = Default::default();
        Some(OnlineRide { own, preview_levels, sources, state, online_collected, link, tombstones: None })
    }

    pub fn race_start(&mut self, p: &mut Parts<'_>, fe_item: Item) {
        self.drop_setup(p);
        self.item = fe_item;
    }

    pub fn ride_step(&mut self, p: &mut Parts<'_>, run: &mut GeotagRun, rider_level: usize) {
        let Some(placing) = run.placing.as_mut() else { return };
        for request in std::mem::take(&mut placing.requests) {
            self.place(p, &request);
        }
        match placing.ui.take() {
            Some(Ui::Set(on)) => p.values.set_bool(ui::REWIND_IS_ACTIVE, on),
            Some(Ui::ClearIfSet) if p.values.bool(ui::REWIND_IS_ACTIVE) => {
                p.values.set_bool(ui::REWIND_IS_ACTIVE, false)
            }
            _ => {}
        }
        if self.drop.is_some() {
            let joining = self.place.joining;
            self.place = placing.state.clone();
            (self.place.joining, placing.state.joining) = (joining, joining);
        }
        let collected: Vec<u64> = run
            .events
            .iter()
            .filter_map(|e| match e {
                GeotagEvent::CollectedOnline { key, .. } => Some(*key),
                _ => None,
            })
            .collect();
        for key in collected {
            let Some(id) = GeoCacheId::new(key) else { continue };
            if let Some(value) = self.pickup(p, id, rider_level) {
                let kept = p.profile.online_geotags.contains(key).then_some(key);
                run.paid_online(i64::from(value), kept);
            }
        }
    }
}
