use ssx_assets::career::Profile;
use ssx_assets::career::geotags::geotag_key;
use ssx_assets::career::random::Source;
use ssx_formats::csvdb::Geotag;
use ssx_physics::session::geotags::{GeotagSource, records};
use ssx_ridernet_proto::geocache::{
    FriendsGeoCacheList, GeoCacheConfig, GeoCacheId, GeoCacheList, GeoCacheType, GetFriendsGeoCacheData,
    GetGeoCacheData, Quality, RewardLevel, Sponsor, TypeData,
};
use ssx_ridernet_proto::testkit::Scripted;

use super::tests::{config, connected, record};
use super::*;

const MOST: u32 = i32::MAX as u32;

const EDGE: Quality = Quality {
    placement_bonus: 2_147_483_583,
    price: 0,
    finder_per_hour: 89_478_484,
    owner_per_hour: 89_478_484,
    expiry_bonus: 63,
};

fn sponsor(id: u32, reward: f32) -> Sponsor {
    Sponsor { id, banner: "b".into(), banner_width: 1, banner_height: 1, lifetime_ms: 0, reward }
}

fn table(q: Quality, reward: f32) -> GeoCacheConfig {
    let mut c = config();
    c.reward_levels.iter_mut().flat_map(|level| level.qualities.iter_mut()).for_each(|x| *x = q);
    c.sponsors = vec![sponsor(77, reward)];
    c
}

#[test]
fn a_table_whose_values_round_to_2_31_is_refused() {
    assert!(89_478_485u64 * 24 < u64::from(MOST));
    let base = config().reward_levels[15].qualities[7];
    for q in [Quality { placement_bonus: 2_147_483_647, ..base }, Quality { finder_per_hour: 89_478_485, ..base }] {
        let mut c = config();
        c.reward_levels[15].qualities[7] = q;
        assert!(Config::accept(c, 15).is_err(), "{q:?}");
    }
    assert!(Config::accept(table(EDGE, 1.0), 15).is_ok());
    let over = [
        Quality { placement_bonus: EDGE.placement_bonus + 1, ..EDGE },
        Quality { finder_per_hour: EDGE.finder_per_hour + 1, ..EDGE },
        Quality { owner_per_hour: EDGE.owner_per_hour + 1, ..EDGE },
        Quality { expiry_bonus: EDGE.expiry_bonus + 1, ..EDGE },
    ];
    for q in over {
        assert!(Config::accept(table(q, 1.0), 15).is_err(), "{q:?}");
    }
    assert!(Config::accept(table(EDGE, f32::from_bits(1.0f32.to_bits() + 1)), 15).is_err());
}

fn every_value(c: &Config, levels: u32, extra: &[u32]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut r = record(1, 2, 0, 0, [0.0; 3]);
    let options: Vec<u32> = (0..=levels.max(8)).chain(extra.iter().copied()).collect();
    for kind in [GeoCacheType::Normal, GeoCacheType::Sponsored, GeoCacheType::Tombstone] {
        for (&o1, &o2) in options.iter().flat_map(|a| options.iter().map(move |b| (a, b))) {
            (r.group.kind, r.group.option_1, r.group.option_2, r.collected_at) = (kind, o1, o2, None);
            out.extend(c.value(Mode::Placement, &r, 0));
            out.extend((0..=levels as usize).filter_map(|rider| c.value(Mode::Finder, &r, rider)));
            out.extend(c.projected(&r.group));
            for h in 0..=26 {
                r.collected_at = Some(r.created_at + h * 3_600 - 1_800);
                out.extend(c.value(Mode::Owner, &r, 0));
            }
            r.collected_at = None;
            out.extend(c.value(Mode::Owner, &r, 0));
        }
    }
    out
}

#[test]
fn the_kept_edge_tables_values_stay_below_2_31_everywhere() {
    let c = Config::accept(table(EDGE, 1.0), 15).expect("kept");
    let values = every_value(&c, 16, &[77]);
    assert!(values.len() > 1000, "{}", values.len());
    assert_eq!(values.iter().max(), Some(&(MOST - 64)));
    assert!(values.contains(&(MOST - 127)));
}

fn random_table(next: &mut impl FnMut(usize) -> usize) -> GeoCacheConfig {
    const FIELDS: [u32; 11] = [
        0,
        1,
        1_000,
        89_478_484,
        89_478_485,
        178_956_970,
        2_147_483_583,
        2_147_483_584,
        2_147_483_647,
        3_000_000_000,
        u32::MAX,
    ];
    const BONUSES: [u32; 6] = [0, 63, 64, 1_000, 2_147_483_647, u32::MAX];
    const REWARDS: [f32; 7] = [0.0, 0.5, 1.0, 1.000_000_1, 1.5, 2.0, 7.9];
    const LIFETIMES: [u64; 6] = [0, 3_600_000, 7_200_000, 86_400_000, 360_000_000_000, u64::MAX];
    let mut c = config();
    let (levels, qualities) = (1 + next(3), 1 + next(3));
    let mut field = |pool: &[u32]| match next(8) {
        0 => pool[next(pool.len())],
        _ => [0, 1, 1_000][next(3)],
    };
    let mut quality = || Quality {
        placement_bonus: field(&FIELDS),
        price: 0,
        finder_per_hour: field(&FIELDS),
        owner_per_hour: field(&FIELDS),
        expiry_bonus: field(&BONUSES),
    };
    c.reward_levels =
        (0..levels).map(|_| RewardLevel { qualities: (0..qualities).map(|_| quality()).collect() }).collect();
    c.sponsors = (0..next(3)).map(|i| sponsor(100 + i as u32, REWARDS[next(REWARDS.len())])).collect();
    c.types = (0..3).map(|_| TypeData { lifetime_ms: LIFETIMES[next(LIFETIMES.len())] }).collect();
    c
}

#[test]
fn the_bound_is_exactly_what_the_formula_gives() {
    let mut state: u64 = 0x5EED_6E03;
    let mut next = |n: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % n
    };
    let (mut kept, mut refused) = (0, 0);
    for n in 0..600 {
        let raw = random_table(&mut next);
        let levels = raw.reward_levels.len() as u32;
        let most = every_value(&Config::unchecked(raw.clone()), levels, &[100, 101]).into_iter().max();
        let passes = most.is_some_and(|m| m > MOST);
        assert_eq!(Config::accept(raw.clone(), 0).is_ok(), !passes, "table {n}, largest value {most:?}: {raw:?}");
        if passes {
            refused += 1;
        } else {
            kept += 1;
        }
    }
    assert!(kept > 30 && refused > 30, "kept {kept}, refused {refused}");
}

fn parts<'a>(online: &'a mut Scripted, profile: &'a mut Profile, values: &'a mut UiValues, on: bool) -> Parts<'a> {
    Parts { online, values, profile, connected: on }
}

fn spawned(g: &GeoCache, profile: &Profile) -> (Vec<u64>, Vec<u64>) {
    let ride = g.online_ride(Vec::new(), &profile.online_geotags).expect("a connected drop");
    let online = ride.sources.iter().filter_map(|s| match s {
        GeotagSource::Online(o) => Some(o.key),
        GeotagSource::Disc(_) => None,
    });
    (online.collect(), ride.sources.iter().filter_map(|s| s.disc().map(|d| d.key)).collect())
}

#[test]
fn a_record_with_its_tracks_disc_key_is_not_listed_spawned_or_filed() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = connected(&mut online, &mut profile, &mut values);
    let disc = records(&[Geotag { id: 1, quality: 0, level: 2, position: [0.0; 3] }], 7, |_| false);
    let key = disc[0].key;
    assert_eq!(key, geotag_key(7, 1));
    let (hostile, normal) = (record(key, 2, 2, 0, [2_000.0, 0.0, 0.0]), record(11, 3, 2, 0, [-2_000.0, 0.0, 0.0]));
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: vec![hostile] }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: vec![normal] }, 0).expect("scripted");
    g.drop_load(
        &mut parts(&mut online, &mut profile, &mut values, true),
        7,
        70,
        disc,
        Box::new(Source::seeded(Some(1))),
    );
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert!(!g.drop_asked());
    assert_eq!(spawned(&g, &profile), (vec![11], vec![key]), "the disc geotag spawned, the online record not");
    assert!(g.notes.iter().any(|n| n.contains(&format!("tag {key} refused"))), "{:?}", g.notes);
    let p = &mut parts(&mut online, &mut profile, &mut values, true);
    assert_eq!(g.pickup(p, GeoCacheId::new(key).expect("id"), 4), None, "nothing to pick up or pay");
    assert!(g.pickup(p, GeoCacheId::new(11).expect("id"), 4).is_some());
    assert!(!profile.online_geotags.contains(key) && profile.online_geotags.contains(11), "only the normal filed");
}

#[test]
fn another_tracks_disc_key_is_refused_from_the_friends_and_the_drop() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let key = geotag_key(8, 3);
    let (friend, hostile) = (record(21, 2, 1, 0, [500.0, 0.0, 0.0]), record(key, 2, 1, 0, [-500.0, 0.0, 0.0]));
    let friends = |records| FriendsGeoCacheList { records };
    online.answer::<GetFriendsGeoCacheData>(&friends(Vec::new()), 0).expect("scripted");
    online.answer::<GetFriendsGeoCacheData>(&friends(vec![friend, hostile.clone()]), 0).expect("scripted");
    let mut g = connected(&mut online, &mut profile, &mut values);
    g.disc_keys.extend([key]);
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 31.0);
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert_eq!(g.friends.iter().map(|r| r.id.get()).collect::<Vec<_>>(), vec![21], "{:?}", g.notes);
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: vec![hostile] }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    g.drop_load(
        &mut parts(&mut online, &mut profile, &mut values, true),
        7,
        70,
        Vec::new(),
        Box::new(Source::seeded(Some(1))),
    );
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert_eq!(spawned(&g, &profile), (vec![21], Vec::new()));
}

fn data_folder(tag: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!("ssx-ui-geocache-{tag}-{}", std::process::id()));
    let dir = root.join("cache1/data/common/geocaches");
    std::fs::create_dir_all(&dir).expect("folder");
    let rows = |ids: &[u32]| {
        let lines: Vec<String> = ids.iter().map(|id| format!("{id},1,2,0.0,0.0,0.0")).collect();
        format!("Id,Quality,Level,XPos,YPos,ZPos\n{}\n", lines.join("\n"))
    };
    std::fs::write(dir.join("alps0101_track_geotagdb.csv"), rows(&[1, 2])).expect("file");
    std::fs::write(dir.join("rockies0705_track_geotagdb.csv"), rows(&[7])).expect("file");
    std::fs::write(dir.join("manifest.txt"), "alps0101_track_geotagdb.csv\n").expect("file");
    std::fs::write(dir.join("notes.csv"), "Id\n9\n").expect("file");
    root
}

#[test]
fn the_disc_keys_are_every_geotag_files_rows_and_offline_nothing_is_read() {
    let root = data_folder("keys");
    let key = |track: &str, id| geotag_key(ssx_assets::vault_db::fnv1(&format!("{track}_track")), id);
    let id = |k: u64| GeoCacheId::new(k).expect("id");
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let mut g = GeoCache::new(15);
    g.disc = Some(DiscRows { big_root: root.clone(), seed: Some(1) });
    g.frame(&mut parts(&mut online, &mut profile, &mut values, false), 1.0 / 30.0);
    g.drop_load(
        &mut parts(&mut online, &mut profile, &mut values, false),
        7,
        70,
        Vec::new(),
        Box::new(Source::seeded(Some(1))),
    );
    assert!(g.disc_keys.is_empty() && g.notes.is_empty(), "{:?}", g.notes);
    g.drop_end(&mut parts(&mut online, &mut profile, &mut values, false));
    g.frame(&mut parts(&mut online, &mut profile, &mut values, true), 1.0 / 30.0);
    assert!(g.disc_keys.is_empty());
    let rng = Box::new(Source::seeded(Some(1)));
    g.drop_load(&mut parts(&mut online, &mut profile, &mut values, true), 7, 70, Vec::new(), rng);
    assert_eq!(g.disc_keys.len(), 3, "{:?}", g.notes);
    assert!(
        [key("alps0101", 1), key("alps0101", 2), key("rockies0705", 7)].into_iter().all(|k| g.disc_keys.holds(id(k)))
    );
    std::fs::remove_file(root.join("cache1/data/common/geocaches/rockies0705_track_geotagdb.csv")).expect("rm");
    g.drop_end(&mut parts(&mut online, &mut profile, &mut values, true));
    let rng = Box::new(Source::seeded(Some(1)));
    g.drop_load(&mut parts(&mut online, &mut profile, &mut values, true), 7, 71, Vec::new(), rng);
    assert_eq!(g.disc_keys.len(), 3);
    let mut keys = disc::DiscKeys::default();
    assert!(keys.refresh(&root).is_empty());
    assert_eq!(keys.len(), 2);
    std::fs::remove_dir_all(&root).expect("clean up");
}
