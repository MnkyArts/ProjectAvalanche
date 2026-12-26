use ssx_assets::career::Profile;
use ssx_assets::career::random::Source;
use ssx_ridernet_proto::Endpoint;
use ssx_ridernet_proto::geocache::{
    Constants, Flag, GeoCacheConfig, GeoCacheData, GeoCacheGroup, GeoCacheId, GeoCacheList, GeoCacheType,
    GeoCacheUpdates, GetGeoCacheConfig, GetGeoCacheData, GetGeoCacheUpdates, Quality, RewardLevel, SetGeoCacheData,
    TypeData,
};
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{AccountName, ConnectionState, Empty, EntityId};

use super::thin::{DropRecord, first_wins};
use super::*;
use ssx_physics::Vec3;
use ssx_physics::session::geotags::placing::{Item, Request};

pub(super) fn config() -> GeoCacheConfig {
    let constants = Constants {
        max_flags: 20,
        max_drop_tags: 20,
        max_shown_tags: 25,
        spacing_m: 100,
        priority_window_ms: 3_600_000,
        min_rider_level: 3,
    };
    let types = [86_400_000, 86_400_000, 259_200_000].map(|lifetime_ms| TypeData { lifetime_ms }).to_vec();
    let level = |l: u32| RewardLevel {
        qualities: (0..8)
            .map(|r| {
                let b = (l + 1) * (r + 1);
                Quality {
                    placement_bonus: 500 * b,
                    price: 2500 * b,
                    finder_per_hour: 100 * b,
                    owner_per_hour: 100 * b,
                    expiry_bonus: 1000 * b,
                }
            })
            .collect(),
    };
    GeoCacheConfig { constants, types, sponsors: Vec::new(), reward_levels: (0..16).map(level).collect() }
}

pub(super) fn record(id: u64, owner: u64, level: u32, rarity: u32, at: [f32; 3]) -> GeoCacheData {
    GeoCacheData {
        id: GeoCacheId::new(id).expect("id"),
        owner: EntityId::new(owner).expect("owner"),
        owner_name: AccountName::try_from(format!("rider{owner}")).expect("name"),
        collector: None,
        collector_name: None,
        group: GeoCacheGroup {
            kind: GeoCacheType::Normal,
            track_key: 7,
            drop_id: 70,
            option_1: level,
            option_2: rarity,
            flags: vec![Flag { x: at[0], y: at[1], z: at[2] }],
            equipment: Some(1),
        },
        displayed: 0,
        created_at: 1_000,
        collected_at: None,
        age_s: 60,
    }
}

fn updates() -> GeoCacheUpdates {
    GeoCacheUpdates {
        collected: Vec::new(),
        expired: Vec::new(),
        active: Vec::new(),
        tombstones: Vec::new(),
        items: Vec::new(),
    }
}

macro_rules! parts {
    ($online:expr, $profile:expr, $values:expr) => {
        &mut Parts { online: &mut $online, values: &mut $values, profile: &mut $profile, connected: true }
    };
}

#[test]
fn the_values_follow_the_formula() {
    let c = Config::accept(config(), 15).expect("kept");
    let r = record(1, 2, 3, 1, [0.0; 3]);
    assert_eq!(c.value(Mode::Placement, &r, 0), Some(4_000));
    assert_eq!(c.value(Mode::Finder, &r, 5), Some(1_200 * 24));
    assert_eq!(c.value(Mode::Owner, &r, 0), Some(800 * 24 + 8_000));
    let collected = GeoCacheData { collected_at: Some(1_000 + 5_400), ..r.clone() };
    assert_eq!(c.value(Mode::Owner, &collected, 0), Some(1_600));
    assert_eq!(c.projected(&r.group), Some(800 * 24 + 8_000));
    assert!(!c.fits(&record(1, 2, 16, 0, [0.0; 3]).group) && !c.fits(&record(1, 2, 0, 8, [0.0; 3]).group));
    assert!(Config::accept(config(), 17).is_err(), "fewer levels than the riders");
}

#[test]
fn the_priority_keeps_the_own_tombstone_online_and_older_tags() {
    let c = Config::accept(config(), 15).expect("kept");
    let a = DropRecord::Online(record(1, 2, 0, 0, [0.0; 3]));
    let mut older = record(2, 3, 0, 0, [0.0; 3]);
    older.age_s = 600;
    let b = DropRecord::Online(older);
    assert!(!first_wins(&a, &b, None, Some(&c)), "the older one stays");
    assert!(first_wins(&b, &a, None, Some(&c)));
    let mut ending = record(3, 3, 0, 0, [0.0; 3]);
    ending.age_s = 84_600;
    assert!(first_wins(&DropRecord::Online(ending), &b, None, Some(&c)));
    let disc = DropRecord::Disc(
        ssx_physics::session::geotags::records(
            &[ssx_formats::csvdb::Geotag { id: 1, quality: 0, level: 0, position: [0.0; 3] }],
            7,
            |_| false,
        )[0]
        .clone(),
    );
    assert!(!first_wins(&disc, &a, None, Some(&c)) && first_wins(&a, &disc, None, Some(&c)));
    let mut tomb = record(4, 9, 0, 0, [0.0; 3]);
    tomb.group.kind = GeoCacheType::Tombstone;
    let tomb = DropRecord::Online(tomb);
    assert!(!first_wins(&a, &tomb, EntityId::new(9), Some(&c)), "the player's own tombstone stays");
}

pub(super) fn connected(online: &mut Scripted, profile: &mut Profile, values: &mut UiValues) -> GeoCache {
    online.set_state(ConnectionState::Online);
    online.answer::<GetGeoCacheConfig>(&config(), 0).expect("scripted");
    online.answer::<GetGeoCacheUpdates>(&updates(), 0).expect("scripted");
    let mut g = GeoCache::new(15);
    g.user = Some(SessionUser {
        id: EntityId::new(5).expect("id"),
        name: AccountName::try_from(String::from("me")).expect("n"),
    });
    for _ in 0..3 {
        g.frame(
            &mut Parts { online: &mut *online, values: &mut *values, profile: &mut *profile, connected: true },
            1.0 / 30.0,
        );
    }
    assert!(g.config.is_some() && g.user.is_some() && !g.dirty, "{:?}", g.notes);
    g
}

#[test]
fn a_drop_takes_the_answers_and_a_pickup_pays_once() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let near = record(11, 2, 2, 0, [0.0, 0.0, 0.0]);
    let close = record(12, 3, 2, 0, [50.0, 0.0, 0.0]);
    let own = record(13, 5, 2, 0, [900.0, 0.0, 0.0]);
    let list = GeoCacheList { records: vec![near.clone(), close, own] };
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&list, 0).expect("scripted");
    g.drop_load(parts!(online, profile, values), 7, 70, Vec::new(), Box::new(Source::seeded(Some(1))));
    assert!(g.drop_asked() && g.in_drop);
    g.frame(parts!(online, profile, values), 1.0 / 30.0);
    assert!(!g.drop_asked());
    let d = g.drop.as_ref().expect("a drop");
    let ids: Vec<u64> = d.list.iter().filter_map(|r| r.online().map(|r| r.id.get())).collect();
    assert_eq!((ids, d.own.len()), (vec![12], 1));
    let credits = profile.credits();
    let value = g.pickup(parts!(online, profile, values), GeoCacheId::new(12).expect("id"), 4).expect("paid");
    assert_eq!(value, 100 * 5 * 24);
    assert_eq!(profile.credits(), credits + i64::from(value));
    assert!(profile.online_geotags.contains(12));
    assert_eq!(values.ints(ui::RESULT_LIST), &[i64::from(value)]);
    assert_eq!(g.pickup(parts!(online, profile, values), GeoCacheId::new(12).expect("id"), 4), None, "once");
    g.frame(parts!(online, profile, values), 1.0 / 30.0);
    let sent = online.sent().iter().filter(|s| s.path == ssx_ridernet_proto::geocache::GeoCacheCollected::PATH);
    assert_eq!(sent.count(), 1, "announced");
    let _ = near;
    g.restart();
    assert!(g.drop.is_some() && g.in_drop);
    g.dirty = true;
    let before = online.sent().len();
    g.drop_end(parts!(online, profile, values));
    assert!(g.drop.is_none() && !g.in_drop && !g.dirty);
    assert!(online.sent()[before..].iter().any(|s| s.path == GetGeoCacheUpdates::PATH), "the updates asked");
}

#[test]
fn a_drop_without_the_configuration_asks_nothing() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    online.set_state(ConnectionState::Online);
    let mut g = GeoCache::new(15);
    g.drop_load(parts!(online, profile, values), 7, 70, Vec::new(), Box::new(Source::seeded(Some(1))));
    assert!(!g.drop_asked() && g.in_drop);
    assert!(!online.sent().iter().any(|s| s.path == GetGeoCacheData::PATH));
}

#[test]
fn the_updates_set_the_values_and_stats() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let mut found = record(21, 5, 1, 0, [0.0; 3]);
    found.collector = EntityId::new(8);
    found.collector_name = Some(AccountName::try_from(String::from("finder")).expect("n"));
    found.collected_at = Some(1_000 + 3_600);
    let expired = record(22, 5, 1, 0, [0.0; 3]);
    let u = GeoCacheUpdates { collected: vec![found], expired: vec![expired], ..updates() };
    online.answer::<GetGeoCacheUpdates>(&u, 0).expect("scripted");
    g.dirty = true;
    g.frame(parts!(online, profile, values), 0.04);
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!((values.int(ui::NUM_COLLECTED), values.str(ui::COLLECTED_BY)), (1, "finder"));
    assert_eq!((values.str(ui::COLLECTED_EARNINGS), values.str(ui::SURVIVED_EARNINGS)), ("$400", "$6800"));
    assert_eq!(profile.persistent_stat(STAT_NUM_SURVIVED), 1);
    assert_eq!(profile.persistent_stat(STAT_PLACEMENT_EARNINGS), 7_200);
    assert_eq!(g.notices.len(), 2);
}

#[test]
fn the_active_tags_write_the_time_left() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let (other, mut longest) = (record(31, 5, 1, 0, [0.0; 3]), record(32, 5, 1, 0, [0.0; 3]));
    longest.age_s = 600;
    let u = GeoCacheUpdates { active: vec![other, longest], ..updates() };
    online.answer::<GetGeoCacheUpdates>(&u, 0).expect("scripted");
    g.dirty = true;
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!(values.str(ui::TIME_REMAINING), "--:--:--");
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!((values.int(ui::ACTIVE_NUMBER), values.str(ui::TIME_REMAINING)), (2, "23:50:00"));
    assert_eq!((g.time_left, g.timer.is_some()), (85_800, true));
    for _ in 0..3 {
        g.frame(parts!(online, profile, values), 1.0);
    }
    assert_eq!(values.str(ui::TIME_REMAINING), "23:50:00");
    if let Some(c) = g.config.as_mut() {
        c.raw.types[0].lifetime_ms = 3_600_060_000;
    }
    let u = GeoCacheUpdates { active: vec![record(33, 5, 1, 0, [0.0; 3])], ..updates() };
    online.answer::<GetGeoCacheUpdates>(&u, 0).expect("scripted");
    g.dirty = true;
    g.frame(parts!(online, profile, values), 0.04);
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!((values.int(ui::ACTIVE_NUMBER), values.str(ui::TIME_REMAINING)), (3, "1000:00:0"));
    assert_eq!(g.time_left, 3_600_000);
}

#[test]
fn a_placement_sends_the_rides_request_and_pays_its_bonus() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let link = g.link(true, false, 2);
    assert_eq!((link.connected, link.can_send, link.level_ok, link.max_flags), (true, true, false, 20));
    assert!(g.link(true, true, 3).level_ok && g.link(true, true, 3).suppressed);
    assert!(!g.link(false, false, 3).can_send);
    let flags: Vec<Vec3> = (0..5).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
    let request = Request { sponsored: false, option_1: 3, option_2: 0, flags, item: 0x1234 };
    assert!(!g.place(parts!(online, profile, values), &request));
    g.drop_load(parts!(online, profile, values), 7, 70, Vec::new(), Box::new(Source::seeded(Some(1))));
    g.item = Item { key: 0x1234, level: 3, rarity: 0, sponsor: 0 };
    online.answer::<SetGeoCacheData>(&Empty {}, 0).expect("scripted");
    assert!(g.place(parts!(online, profile, values), &request));
    assert!(g.place.joining && g.dirty && !g.updated);
    let sent = online.sent_request::<SetGeoCacheData>(online.sent().len() - 1).expect("sent").expect("decoded");
    let group = &sent.group;
    assert_eq!(
        (group.kind, group.option_1, group.option_2, group.equipment),
        (GeoCacheType::Normal, 3, 0, Some(0x1234))
    );
    assert_eq!((group.track_key, group.drop_id, group.flags.len()), (7, 70, 5));
    let credits = profile.credits();
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!(profile.credits(), credits + 500 * 4);
    assert_eq!(g.spent, vec![(Some(0x1234), 2_000)]);
    assert!(!g.place.joining, "the answer ends the join");
    let sponsored = Request { sponsored: true, option_1: 77, option_2: 3, ..request };
    online.answer::<SetGeoCacheData>(&Empty {}, 0).expect("scripted");
    assert!(g.place(parts!(online, profile, values), &sponsored));
    let sent = online.sent_request::<SetGeoCacheData>(online.sent().len() - 1).expect("sent").expect("decoded");
    assert_eq!((sent.group.kind, sent.group.option_1, sent.group.option_2), (GeoCacheType::Sponsored, 77, 3));
}

#[test]
fn the_first_collected_record_names_the_collector_even_without_a_name() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    values.set_str(ui::COLLECTED_BY, "earlier");
    let unnamed = record(41, 5, 1, 0, [0.0; 3]);
    let mut named = record(42, 5, 1, 0, [0.0; 3]);
    named.collector = EntityId::new(8);
    named.collector_name = Some(AccountName::try_from(String::from("finder")).expect("n"));
    let u = GeoCacheUpdates { collected: vec![unnamed, named.clone()], ..updates() };
    online.answer::<GetGeoCacheUpdates>(&u, 0).expect("scripted");
    g.dirty = true;
    g.frame(parts!(online, profile, values), 0.04);
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!((values.int(ui::NUM_COLLECTED), values.str(ui::COLLECTED_BY)), (2, ""));
    let first = g.notices.iter().find_map(|n| match n {
        Notice::CollectedByOthers { count, collector, collector_id, .. } => {
            Some((*count, collector.clone(), *collector_id))
        }
        _ => None,
    });
    assert_eq!(first, Some((2, String::new(), 0)));
    let u = GeoCacheUpdates { collected: vec![named], ..updates() };
    online.answer::<GetGeoCacheUpdates>(&u, 0).expect("scripted");
    g.notices.clear();
    g.dirty = true;
    g.frame(parts!(online, profile, values), 0.04);
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!(values.str(ui::COLLECTED_BY), "finder");
    let named = g.notices.iter().find_map(|n| match n {
        Notice::CollectedByOthers { collector, collector_id, .. } => Some((collector.clone(), *collector_id)),
        _ => None,
    });
    assert_eq!(named, Some(("finder".into(), 8)));
}
