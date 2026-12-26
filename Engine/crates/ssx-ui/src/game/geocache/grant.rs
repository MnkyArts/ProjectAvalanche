use ssx_assets::career::Profile;
use ssx_assets::career::store::purchase::OfferPurchase;
use ssx_assets::career::store::{KIND_GEOTAG, Request};

use super::{GeoCache, Parts};
use crate::game::fe::FrontEnd;
use crate::game::fe::inventory::DropInfo;
use crate::game::loc::Localization;
use crate::game::ridernet::{Link, RiderNet};
use crate::game::values::UiValues;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Levels {
    pub before: i64,
    pub after: i64,
}

pub fn grants(levels: Levels, min_rider_level: Option<u32>) -> bool {
    let (old, new) = (levels.before as i32, levels.after as i32);
    min_rider_level.is_some_and(|mlvl| new > old && super::level_reaches(levels.after, mlvl))
}

pub struct Grant<'a> {
    pub fe: &'a mut FrontEnd,
    pub profile: &'a mut Profile,
    pub geocache: &'a mut GeoCache,
    pub ridernet: &'a mut dyn RiderNet,
    pub values: &'a mut UiValues,
    pub loc: &'a mut Localization,
}

impl Grant<'_> {
    pub fn level_up(self, levels: Levels) -> Option<u32> {
        let Grant { fe, profile, geocache: g, ridernet, values, loc } = self;
        let mlvl = g.config.as_ref().map(|c| c.raw.constants.min_rider_level);
        if !grants(levels, mlvl) {
            return None;
        }
        let kind = KIND_GEOTAG as usize;
        let mut inv = crate::game::fe::equipment::inv(fe);
        inv.now_ms = (fe.time * 1000.0) as i64;
        let now_ms = inv.now_ms;
        let info = DropInfo::of(&fe.career, profile, fe.equipment.drop);
        let ctx = ssx_assets::career::store::StoreContext {
            geotags: g.config.as_ref().map(super::Config::store_prices),
            ..inv.store_context(&fe.career, profile, info.as_ref())
        };
        let data = inv.data.clone();
        let Some(id) = inv.store.generate(&data, &ctx, kind, &Request::NORMAL, now_ms) else {
            // PORT(choice): when no row of the geotag group passes the template search for the rider's level and the
            // drawn rarity (`Store::generate` then makes nothing), the grant adds no item, tells the geotag manager
            // nothing and queues no notice; the console has no such case: its generator call (0x82491990 →
            // 0x82524030 → 0x82522FB8) reads address 0 at 0x82520B60 in the template search (unmapped, no handler in
            // the image), before `Inventory_Add` (0x824919B4) and the notice (0x8238DE94…0x8238DFB0).
            fe.note("Results_AddRiderXp (0x8238DC18): no row of the store's geotag group fits: nothing granted");
            fe.equipment.inv = Some(inv);
            return None;
        };
        let clock_s = crate::game::signin::glue::hub_clock();
        let insert = OfferPurchase { kind, id, clock_s, now_ms };
        let equip_id = match profile.insert_offer(&mut inv.store, &data, &ctx, insert, &mut fe.equipment.last_wall_id) {
            Ok(equip_id) => {
                inv.mark_new(kind, (equip_id, 1));
                Some(equip_id)
            }
            Err(e) => {
                fe.note(format!("Results_AddRiderXp (0x8238DC18): the geotag offer {id} not added: {e:?}"));
                None
            }
        };
        fe.equipment.inv = Some(inv);
        if let Some(item) = equip_id {
            let connected = ridernet.link() == Link::Connected;
            g.add_record(&mut Parts { online: ridernet.online(), values, profile, connected }, item);
            fe.note(format!(
                "Results_AddRiderXp (0x8238DC18): level {} → {}, the geotag item {item:#010x} granted",
                levels.before + 1,
                levels.after + 1
            ));
        }
        fe.unlocks.push(crate::game::fe::unlocks::geotag_earned(loc));
        equip_id
    }
}
