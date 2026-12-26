use std::collections::BTreeMap;

use ssx_assets::career::CareerDb;
use ssx_assets::career::profile::ops::ItemRef;
use ssx_assets::career::quick_select::QuickSelectDrop;
use ssx_ridernet_proto::liveevents::EventId;
use ssx_ridernet_proto::{DropKey, Online};

use super::{Call, GeoCache, Notice, Parts};
use crate::game::activity::wall::Wall;
use crate::game::fe::FrontEnd;
use crate::game::fe::notify::{GEOTAG_ICON, KIND_GEOTAG, MESSAGE_MAX, Notification, Record, TITLE_MAX, record_text};
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::drops::fe_lookup;
use crate::game::loc::Localization;
use crate::game::records::feed_list;
use crate::game::ridernet::{Link, RiderNet};
use crate::game::values::UiValues;

pub const KIND_GEOTAG_PLACED: u32 = 0x10;
pub const KIND_GEOTAG_OWNER: u32 = 0x11;
const GEOTAG_ITEMS: usize = ssx_assets::career::store::KIND_GEOTAG as usize;

pub fn frame(
    g: &mut GeoCache,
    fe: Option<&mut FrontEnd>,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    loc: &mut Localization,
    dt: f32,
    events: &EventCache,
) {
    let Some(fe) = fe else { return };
    if g.rider_levels == 0 {
        g.rider_levels = fe.rules.level_thresholds.len();
    }
    let connected = fe.hub_status == crate::game::signin::LOGGED_IN;
    g.user = rn.me().cloned();
    let p = &mut Parts { online: rn.online(), values, profile: &mut fe.profile, connected };
    g.frame(p, dt);
    if g.config.is_some() != fe.geotag_prices.is_some() {
        fe.geotag_prices = g.config.as_ref().map(super::Config::store_prices);
    }
    g.delete_tombstones(p, |eid| EventId::new(eid).is_some_and(|e| events.get(e).is_some()));
    if let Some(records) = g.recount.take() {
        crate::game::fe::globe::recount_friends(fe, &records);
    }
    fe.load_latches.drop_asked = g.drop_asked();
    for (item, xp) in std::mem::take(&mut g.spent) {
        spend(fe, item, xp);
    }
    if std::mem::take(&mut g.answered) {
        g.item = super::ride::equipped_item(fe, g.item);
    }
    for notice in std::mem::take(&mut g.notices) {
        post(fe, rn.online(), loc, notice);
    }
    for line in std::mem::take(&mut g.notes) {
        fe.note(line);
    }
}

fn spend(fe: &mut FrontEnd, item: Option<u32>, xp: u32) {
    if let Some(key) = item
        && let Some(inv) = fe.equipment.inv.as_mut()
    {
        let src = inv.equipped[GEOTAG_ITEMS].iter().find(|(k, _)| *k == key).map(|&(_, s)| s);
        inv.equipped[GEOTAG_ITEMS].retain(|(k, _)| *k != key);
        match src {
            Some(1) => inv.remove_generated(&mut fe.profile, GEOTAG_ITEMS, key),
            Some(_) => {
                if let Err(e) = fe.profile.package_remove(&fe.career, ItemRef { key, src: 0 }) {
                    fe.note(format!("geocache: the placed item {key:#010x} not removed: {e}"));
                }
            }
            None => fe.note(format!("geocache: the placed item {key:#010x} is not equipped any more")),
        }
    }
    add_xp(fe, xp);
}

fn add_xp(fe: &mut FrontEnd, xp: u32) {
    if xp > 0
        && let Err(e) = fe.profile.package_add_rider_xp(&fe.career, 0, i64::from(xp))
    {
        fe.note(format!("geocache: the placement's XP not added: {e}"));
    }
}

pub fn placed_post(
    wall: &mut Wall,
    online: &mut dyn Online,
    friends: &Friends,
    career: &CareerDb,
    quick: &BTreeMap<u32, QuickSelectDrop>,
    drop: u32,
) -> bool {
    let handle = fe_lookup(career, quick, drop);
    let Some(event) = career.event(drop).filter(|_| handle.valid()) else { return false };
    wall.geotag_placed(online, friends, DropKey(drop), event.drop_type);
    true
}

fn post(fe: &mut FrontEnd, online: &mut dyn Online, loc: &mut Localization, notice: Notice) {
    let n: Record = match notice {
        Notice::Collected { value, owner } => {
            let money = loc.currency32(value.cast_signed(), true);
            let message = loc.format("TXT_NOTIFY_GEOTAG_COLLECTED_BODY", &[&money, &owner]);
            let title = loc.text("TXT_NOTIFY_GEOTAG_COLLECTED_TITLE");
            // PORT(choice): the online pickup's notification shows the geotag icon; the console showed the signed-in
            // player's gamer picture (`img://gamerpic://%u_%s_%u.dds`, 0x82022FD0, at 0x824552F4), which only Xbox
            // Live had.
            Record::keyed(Notification { kind: KIND_GEOTAG, id: 0, title, message, icon: GEOTAG_ICON.into() }, 0)
        }
        Notice::Placed { drop, xp, projected } => {
            if !placed_post(&mut fe.feed, online, &fe.friends, &fe.career, &fe.quick_track.made, drop) {
                fe.note(format!("geocache: the placement's drop {drop:#010x} is no drop of the game: no post"));
                return;
            }
            let (xp, projected) = (loc.int32(xp.cast_signed()), loc.currency32(projected.cast_signed(), true));
            let message = loc.format("TXT_NOTIFY_GEOTAG_PLACED_BODY", &[&xp, &projected]);
            let title = loc.text("TXT_NOTIFY_GEOTAG_PLACED_TITLE");
            Record::keyed(Notification { kind: KIND_GEOTAG_PLACED, id: 0, title, message, icon: GEOTAG_ICON.into() }, 0)
        }
        Notice::CollectedByOthers { count, sum, collector, collector_id } => {
            let title = match count {
                1 => loc.format("TXT_GEOTAG_COLLECTED_SINGLE", &[&collector]),
                _ => loc.text("TXT_GEOTAG_COLLECTED_MULTIPLE"),
            };
            let n = owner_notice(loc, title, count, sum);
            let now = crate::game::signin::glue::hub_clock();
            wall_item(&mut fe.feed, loc, count, &collector, collector_id, now);
            n
        }
        Notice::Expired { count, sum } => {
            let title = match count {
                1 => loc.text("TXT_GEOTAG_EXPIRED_SINGLE"),
                _ => loc.text("TXT_GEOTAG_EXPIRED_MULTIPLE"),
            };
            owner_notice(loc, title, count, sum)
        }
    };
    let mut n = n;
    n.head.title = record_text(&n.head.title, TITLE_MAX);
    n.head.message = record_text(&n.head.message, MESSAGE_MAX);
    fe.note(format!("notification: {} (money {:?}, numGeotags {})", n.head.message, n.money, n.count));
    crate::game::fe::notify::add(fe, n);
}

fn owner_notice(loc: &mut Localization, title: String, count: usize, sum: u32) -> Record {
    let money = loc.currency32(sum.cast_signed(), true);
    let message = loc.text("TXT_TOTAL_VALUE");
    let head = Notification { kind: KIND_GEOTAG_OWNER, id: 0, title, message, icon: GEOTAG_ICON.into() };
    let count = if count == 1 { 0 } else { u32::try_from(count).unwrap_or(u32::MAX) };
    Record { head, money, count, time: u32::MAX, ..Record::default() }
}

fn wall_item(wall: &mut Wall, loc: &mut Localization, count: usize, collector: &str, collector_id: u64, now: u32) {
    let key = if count == 1 { "TXT_GEOTAG_COLLECTED_SINGLE" } else { "TXT_GEOTAG_COLLECTED_MULTI_WALL" };
    // PORT(choice): the copy keeps whole characters within 0x7F bytes (a Rust string holds no partial one; a name is at
    // most 16 bytes, so only the text can be cut); the console's 0x82FEE5E0 cut at the byte.
    let text = record_text(&loc.format(key, &[collector]), 0x7F);
    let item = feed_list::geotag_item(collector_id, now, text, collector.to_owned());
    feed_list::insert_geotag(wall, item);
}

pub fn race_start(g: &mut GeoCache, fe: &mut FrontEnd, rn: &mut dyn RiderNet, values: &mut UiValues) {
    let connected = rn.link() == Link::Connected;
    let item = super::ride::equipped_item(fe, g.item);
    g.race_start(&mut Parts { online: rn.online(), values, profile: &mut fe.profile, connected }, item);
}

pub fn ride_step(
    g: &mut GeoCache,
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    run: &mut ssx_physics::session::geotags::GeotagRun,
    paused: bool,
) {
    let connected = rn.link() == Link::Connected;
    let level = rider_level(fe);
    let p = &mut Parts { online: rn.online(), values, profile: &mut fe.profile, connected };
    g.ride_step(p, run, usize::try_from(level).unwrap_or(0));
    run.set_link(g.link(connected, paused, level));
}

pub fn online_ride(
    g: &mut GeoCache,
    fe: &FrontEnd,
    rn: &mut dyn RiderNet,
) -> Option<ssx_physics::session::geotags::OnlineRide> {
    if rn.link() != Link::Connected {
        return None;
    }
    let mut ride = g.online_ride(super::ride::preview_levels(fe), &fe.profile.online_geotags)?;
    ride.link = g.link(true, false, rider_level(fe));
    ride.tombstones = g.tombstones_start();
    Some(ride)
}

pub fn tombstone_step(
    g: &mut GeoCache,
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    t: &mut ssx_physics::session::tombstones::Tombstones,
    course: Option<ssx_physics::event::Course>,
) {
    let connected = rn.link() == Link::Connected;
    g.tombstone_step(&mut Parts { online: rn.online(), values, profile: &mut fe.profile, connected }, t, course);
}

impl crate::game::GameUi {
    pub fn geotag_online_ride(&mut self) -> Option<ssx_physics::session::geotags::OnlineRide> {
        let fe = self.fe.as_ref()?;
        online_ride(&mut self.geocache, fe, self.ridernet.get())
    }

    pub fn geotag_tombstone_step(
        &mut self,
        t: &mut ssx_physics::session::tombstones::Tombstones,
        course: Option<ssx_physics::event::Course>,
    ) {
        let Some(fe) = self.fe.as_mut() else { return };
        tombstone_step(&mut self.geocache, fe, self.ridernet.get(), &mut self.values, t, course);
    }

    pub fn geotag_ride_step(&mut self, run: &mut ssx_physics::session::geotags::GeotagRun, paused: bool) {
        let Some(fe) = self.fe.as_mut() else { return };
        ride_step(&mut self.geocache, fe, self.ridernet.get(), &mut self.values, run, paused);
    }

    pub fn geotag_race_start(&mut self) {
        let Some(fe) = self.fe.as_mut() else { return };
        race_start(&mut self.geocache, fe, self.ridernet.get(), &mut self.values);
    }
}

fn rider_level(fe: &FrontEnd) -> i64 {
    let rider = fe.equipment.inv.as_deref().map_or(0, |i| i.rider);
    crate::game::fe::inventory::Inventory::rider_level(&fe.career, &fe.profile, rider).0
}

pub fn calls(
    g: &mut GeoCache,
    fe: &mut FrontEnd,
    rn: &mut dyn RiderNet,
    values: &mut UiValues,
    live: &crate::game::liveevents::cache::EventCache,
) {
    let connected = rn.link() == Link::Connected;
    g.user = rn.me().cloned();
    for call in std::mem::take(&mut fe.geocache_calls) {
        let p = &mut Parts { online: rn.online(), values, profile: &mut fe.profile, connected };
        match call {
            Call::DropLoad { drop, track } => {
                let track_key = super::track_key(&track);
                let (disc, seed) = disc_records(g, p, &track, track_key);
                let rng = Box::new(ssx_assets::career::random::Source::seeded(seed));
                g.ui_drop = drop;
                g.drop_load(p, track_key, super::drop_key(&fe.career, drop), disc, rng);
                let handle = crate::game::liveevents::drops::fe_lookup(&fe.career, &fe.quick_track.made, drop);
                let rule = fe.rules.event(drop);
                let row = rule.and_then(|r| live.generated_entry(&handle, r.drop_type));
                g.drop_record(rule, row);
            }
            Call::DropEnd => g.drop_end(p),
            Call::Restart => g.restart(),
        }
    }
    fe.load_latches.drop_asked = g.drop_asked();
}

fn disc_records(
    g: &mut GeoCache,
    p: &Parts<'_>,
    track: &str,
    track_key: u32,
) -> (Vec<ssx_physics::session::geotags::GeotagRecord>, Option<u32>) {
    let Some(disc) = g.disc.clone() else { return (Vec::new(), None) };
    // PORT(choice): offline the manager's list takes no disc rows: the ride places them at its load
    // (`ssx_physics::session::geotags::place`, the same records and thinning), as the port did before the online
    // manager; connected they join the online tags here. The console's drop load put them in the manager's list in
    // every mode (0x82444268 type 3) and its spawn took them from there (0x8244B520).
    if !p.connected {
        return (Vec::new(), disc.seed);
    }
    match ssx_assets::track_objects::geotags::load_rows(&disc.big_root, track) {
        Ok(rows) => {
            let rows = rows.unwrap_or_default();
            let collected = &p.profile.collected_geotags;
            let records = ssx_physics::session::geotags::records(&rows, track_key, |k| collected.contains(&k));
            (records, disc.seed)
        }
        Err(e) => {
            g.notes.push(format!("geocache: the disc's rows of {track} did not load: {e:#}"));
            (Vec::new(), disc.seed)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::activity::wall::{List, Payload};
    use crate::game::loc::Language;

    #[test]
    fn the_owner_notice_carries_its_money_and_count_and_its_wall_item() {
        let mut loc = Localization::empty(Language::English);
        loc.add_port_string("TXT_GEOTAG_COLLECTED_MULTI_WALL", "Geotags found by %1s, others").expect("a string");
        let one = owner_notice(&mut loc, "t".into(), 1, 400);
        assert_eq!(
            (one.money.clone(), one.count, one.time, one.head.kind),
            (loc.currency32(400, true), 0, u32::MAX, 0x11)
        );
        let three = owner_notice(&mut loc, "t".into(), 3, 1_200);
        assert_eq!((three.money.clone(), three.count), (loc.currency32(1_200, true), 3));
        let mut wall = Wall::default();
        wall_item(&mut wall, &mut loc, 3, "finder", 8, 5_000);
        let item = wall.items(List::Geotags)[0].clone();
        assert_eq!((item.sender, item.time, item.flag), (8, 5_000, 0));
        let text = "Geotags found by finder, others".to_owned();
        assert_eq!(item.payload, Payload::GeotagCollected { text, collector: "finder".into() });
        assert!(wall.items(List::Feed).is_empty(), "its own list, not the feed's");
        for t in 0..120 {
            wall_item(&mut wall, &mut loc, 1, "finder", 8, 6_000 + t);
        }
        let items = wall.items(List::Geotags);
        assert_eq!((items.len(), items[0].time), (99, 6_119));
    }
}
