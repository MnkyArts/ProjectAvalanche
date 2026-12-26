use ssx_assets::career::Profile;
use ssx_assets::career::random::Source;
use ssx_physics::session::geotags::placing::PREVIEW_SCALE;
use ssx_ridernet_proto::Endpoint;
use ssx_ridernet_proto::geocache::{
    GeoCacheCollected, GeoCacheData, GeoCacheId, GeoCacheList, GeoCacheUpdates, GetGeoCacheData, GetGeoCacheUpdates,
};
use ssx_ridernet_proto::testkit::Scripted;

use super::tests::{connected, record};
use super::*;

macro_rules! parts {
    ($online:expr, $profile:expr, $values:expr) => {
        &mut Parts { online: &mut $online, values: &mut $values, profile: &mut $profile, connected: true }
    };
}

fn with_active(active: Vec<GeoCacheData>) -> GeoCacheUpdates {
    GeoCacheUpdates { collected: Vec::new(), expired: Vec::new(), active, tombstones: Vec::new(), items: Vec::new() }
}

fn ids(list: &[GeoCacheData]) -> Vec<u64> {
    list.iter().map(|r| r.id.get()).collect()
}

#[test]
fn the_updates_append_their_active_tags() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let (a, b, c) = (record(31, 5, 1, 0, [0.0; 3]), record(32, 5, 1, 0, [0.0; 3]), record(33, 5, 1, 0, [0.0; 3]));
    for answer in [vec![a.clone(), b.clone()], vec![b, c]] {
        online.answer::<GetGeoCacheUpdates>(&with_active(answer), 0).expect("scripted");
        g.dirty = true;
        g.frame(parts!(online, profile, values), 0.04);
        assert_eq!(values.int(ui::ACTIVE_NUMBER), 0);
        g.frame(parts!(online, profile, values), 0.04);
    }
    assert_eq!(ids(&g.active), [31, 32, 32, 33]);
    assert_eq!(values.int(ui::ACTIVE_NUMBER), 4);
    online.answer::<GetGeoCacheUpdates>(&with_active(Vec::new()), 0).expect("scripted");
    g.dirty = true;
    g.frame(parts!(online, profile, values), 0.04);
    g.frame(parts!(online, profile, values), 0.04);
    assert_eq!((g.active.len(), values.int(ui::ACTIVE_NUMBER)), (4, 4));
    let _ = a;
}

#[test]
fn the_active_list_stops_at_its_bound() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let full = |base: u64| (0..32).map(|k| record(base + k, 5, 1, 0, [0.0; 3])).collect::<Vec<_>>();
    for n in 0..(MAX_ACTIVE / 32) as u64 {
        g.updates(parts!(online, profile, values), with_active(full(1 + 32 * n)));
    }
    assert_eq!((g.active.len(), values.int(ui::ACTIVE_NUMBER)), (MAX_ACTIVE, MAX_ACTIVE as i32));
    let mut last = full(1_000_000);
    last[31].age_s = 3_600;
    g.updates(parts!(online, profile, values), with_active(last));
    assert_eq!((g.active.len(), values.int(ui::ACTIVE_NUMBER)), (MAX_ACTIVE, MAX_ACTIVE as i32));
    assert_eq!(g.active.last().map(|r| r.id.get()), Some(MAX_ACTIVE as u64));
    assert_eq!((g.time_left, values.str(ui::TIME_REMAINING)), (82_800, "23:00:00"));
}

#[test]
fn the_drops_end_empties_the_active_list_and_forgets_the_unannounced_pickup() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let two = vec![record(21, 5, 1, 0, [0.0; 3]), record(22, 5, 1, 0, [0.0; 3])];
    g.updates(parts!(online, profile, values), with_active(two));
    assert_eq!(values.int(ui::ACTIVE_NUMBER), 2);
    let list = GeoCacheList { records: vec![record(12, 3, 2, 0, [50.0, 0.0, 0.0])] };
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&list, 0).expect("scripted");
    g.drop_load(parts!(online, profile, values), 7, 70, Vec::new(), Box::new(Source::seeded(Some(1))));
    g.frame(parts!(online, profile, values), 1.0 / 30.0);
    assert!(g.pickup(parts!(online, profile, values), GeoCacheId::new(12).expect("id"), 4).is_some());
    (g.place.growing, g.place.scale) = (true, 0.55);
    assert!(!g.dirty);
    g.drop_end(parts!(online, profile, values));
    assert!(g.active.is_empty() && g.drop.is_none() && g.friends.is_empty() && !g.in_drop);
    assert_eq!(values.int(ui::ACTIVE_NUMBER), 2, "UI 0xAA as the last answer left it");
    assert_eq!((g.place.growing, g.place.scale), (false, PREVIEW_SCALE));
    g.frame(parts!(online, profile, values), 1.0 / 30.0);
    assert!(!online.sent().iter().any(|s| s.path == GeoCacheCollected::PATH), "never announced");
    g.updates(parts!(online, profile, values), with_active(vec![record(23, 5, 1, 0, [0.0; 3])]));
    g.dirty = true;
    online.answer::<GetGeoCacheUpdates>(&with_active(vec![record(24, 5, 1, 0, [0.0; 3])]), 0).expect("scripted");
    g.drop_end(parts!(online, profile, values));
    assert!(g.active.is_empty() && !g.dirty);
    assert_eq!(values.int(ui::ACTIVE_NUMBER), 0);
    g.frame(parts!(online, profile, values), 1.0 / 30.0);
    assert_eq!((ids(&g.active), values.int(ui::ACTIVE_NUMBER)), (vec![24], 1));
}
