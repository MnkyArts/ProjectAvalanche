use ssx_physics::session::geotags::placing::{Item, Link, Request};
use ssx_ridernet_proto::geocache::{Flag, GeoCacheGroup, GeoCacheType, PlaceRequest, SetGeoCacheData};
use ssx_ridernet_proto::online::{self, Status};

use super::drop::OwnTag;
use super::value::Mode;
use super::{GeoCache, Notice, Parts, STAT_NUM_PLACED, STAT_NUM_PLACED_AT_DROP};

pub(super) fn pay_credits(p: &mut Parts<'_>, value: u32) {
    p.profile.pay_geotag(value as i32);
}

impl GeoCache {
    pub fn link(&self, connected: bool, paused: bool, rider_level: i64) -> Link {
        let constants = self.config.as_ref().map(|c| &c.raw.constants);
        let min_level = constants.map_or(0, |c| c.min_rider_level);
        Link {
            connected,
            can_send: connected,
            suppressed: paused,
            item: self.item,
            level_ok: super::level_reaches(rider_level, min_level),
            max_flags: constants.map_or(0, |c| c.max_flags),
        }
    }

    pub fn place(&mut self, p: &mut Parts<'_>, request: &Request) -> bool {
        let Some(d) = self.drop.as_ref() else { return false };
        let kind = if request.sponsored { GeoCacheType::Sponsored } else { GeoCacheType::Normal };
        let flags = request.flags.iter().map(|f| Flag { x: f.x, y: f.y, z: f.z }).collect();
        let group = GeoCacheGroup {
            kind,
            track_key: d.track_key,
            drop_id: d.drop_id,
            option_1: request.option_1,
            option_2: request.option_2,
            flags,
            equipment: Some(request.item),
        };
        self.send_group(p, group)
    }

    pub(super) fn send_group(&mut self, p: &mut Parts<'_>, group: GeoCacheGroup) -> bool {
        if !p.connected {
            return false;
        }
        self.place.joining = true;
        self.dirty = true;
        self.updated = false;
        match online::send::<SetGeoCacheData>(p.online, &PlaceRequest { group: group.clone() }) {
            Ok(sent) => {
                if group.kind != GeoCacheType::Tombstone
                    && let Some(mut d) = self.drop.take()
                {
                    self.own_entry(&mut d, OwnTag { id: 0, group: group.clone() });
                    self.drop = Some(d);
                }
                self.placements.push((sent, group));
                true
            }
            Err(e) => {
                // PORT(choice): a request the game's RiderNet cannot hand to its client (signed out, the client
                // stopped, the request not encodable) ends the join at once, as an answer with an error does, and
                // leaves the own list as it was; the console's send (0x82448AE0 → the online client) had no such
                // refusal in the game's code.
                self.place.joining = false;
                self.notes.push(format!("geocache: the placement was not sent: {e}"));
                false
            }
        }
    }

    pub(super) fn poll_place(&mut self, p: &mut Parts<'_>) {
        let mut i = 0;
        while i < self.placements.len() {
            let Status::Ready(end) = self.placements[i].0.poll(p.online) else {
                i += 1;
                continue;
            };
            let (_, group) = self.placements.remove(i);
            self.place.joining = false;
            if let Err(e) = end {
                self.notes.push(format!("geocache: the placement was refused: {e}"));
                continue;
            }
            if group.kind == GeoCacheType::Tombstone {
                continue;
            }
            let config = self.config.as_ref();
            let probe = |mode| {
                config.and_then(|c| {
                    let r = probe_record(&group)?;
                    if mode == Mode::Placement { c.value(mode, &r, 0) } else { c.projected(&group) }
                })
            };
            let (value, projected) = (probe(Mode::Placement).unwrap_or(0), probe(Mode::Owner).unwrap_or(0));
            pay_credits(p, value);
            p.profile.add_persistent_stat(STAT_NUM_PLACED, 1);
            if let Some(key) = self.last_drop {
                p.profile.add_persistent_stat(&format!("{STAT_NUM_PLACED_AT_DROP}{key}"), 1);
            }
            self.answered = true;
            self.spent.push((self.item.equipped().then_some(self.item.key), value));
            self.notices.push(Notice::Placed { drop: self.ui_drop, xp: value, projected });
            self.notes.push(format!("geocache: placed: {value} credits and XP, projected {projected}"));
        }
    }

    pub fn equipped(&self) -> Item {
        self.item
    }
}

fn probe_record(group: &GeoCacheGroup) -> Option<ssx_ridernet_proto::geocache::GeoCacheData> {
    Some(ssx_ridernet_proto::geocache::GeoCacheData {
        id: ssx_ridernet_proto::geocache::GeoCacheId::new(1)?,
        owner: ssx_ridernet_proto::EntityId::new(1)?,
        owner_name: ssx_ridernet_proto::AccountName::try_from(String::from("-")).ok()?,
        collector: None,
        collector_name: None,
        group: group.clone(),
        displayed: 0,
        created_at: 0,
        collected_at: None,
        age_s: 0,
    })
}
