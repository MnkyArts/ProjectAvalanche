use super::samples::{geo_config, geo_id, group, record};
use super::{fits, id, reason, refuses_unknown_field, round_trip, worst_name, worst_text};
use crate::geocache::*;
use crate::{Empty, Endpoint, Reason, Validate};

fn list(n: u64) -> GeoCacheList {
    GeoCacheList { records: (1..=n).map(record).collect() }
}

fn updates() -> GeoCacheUpdates {
    GeoCacheUpdates {
        collected: vec![record(1)],
        expired: vec![record(2)],
        active: vec![record(3), record(4)],
        tombstones: vec![GeoCacheData {
            group: GeoCacheGroup { kind: GeoCacheType::Tombstone, equipment: None, ..group() },
            collector: None,
            collector_name: None,
            collected_at: None,
            ..record(5)
        }],
        items: vec![1, 2, 3],
    }
}

#[test]
fn every_command_round_trips() {
    round_trip::<SetGeoCacheData>(&PlaceRequest { group: group() }, &Empty {});
    round_trip::<AddGeoCacheRecord>(&ItemsRequest { items: vec![7] }, &Empty {});
    round_trip::<DeleteGeoCacheRecord>(&ItemsRequest { items: vec![7, 8] }, &Empty {});
    for request in [
        DropTagsRequest::Normal { track_key: 1, count: 10 },
        DropTagsRequest::Sponsored { track_key: 1, count: 0 },
        DropTagsRequest::Tombstone { track_key: 1, item: 5, min_distance: 100, max_distance: 200, exclude_self: true },
    ] {
        round_trip::<GetGeoCacheData>(&request, &list(2));
    }
    round_trip::<GetFriendsGeoCacheData>(&Empty {}, &FriendsGeoCacheList { records: vec![record(1)] });
    let user = UserTagsRequest { track_key: 1, item: 5, min_distance: 0, max_distance: 300 };
    round_trip::<GetUserGeoCacheData>(&user, &list(1));
    let ids = GeoCacheIds { ids: vec![geo_id(1), geo_id(2)] };
    let records = RecordIds { ids: vec![geo_id(1), geo_id(2), geo_id(1)] };
    round_trip::<GeoCacheDisplayed>(&records, &Empty {});
    round_trip::<GetGeoCacheUpdates>(&Empty {}, &updates());
    round_trip::<DeleteGeoCache>(&ids, &ids);
    round_trip::<GeoCacheCollected>(&records, &ids);
    round_trip::<GetGeoCacheConfig>(&Empty {}, &geo_config());
}

#[test]
fn unknown_fields_are_refused() {
    refuses_unknown_field(&PlaceRequest { group: group() }, &[]);
    refuses_unknown_field(&PlaceRequest { group: group() }, &["group"]);
    refuses_unknown_field(&PlaceRequest { group: group() }, &["group", "flags", "0"]);
    refuses_unknown_field(&ItemsRequest { items: vec![1] }, &[]);
    refuses_unknown_field(&DropTagsRequest::Normal { track_key: 1, count: 1 }, &["normal"]);
    let tombstone =
        DropTagsRequest::Tombstone { track_key: 1, item: 5, min_distance: 1, max_distance: 2, exclude_self: false };
    refuses_unknown_field(&tombstone, &["tombstone"]);
    refuses_unknown_field(&UserTagsRequest { track_key: 1, item: 5, min_distance: 0, max_distance: 1 }, &[]);
    refuses_unknown_field(&GeoCacheIds { ids: vec![geo_id(1)] }, &[]);
    refuses_unknown_field(&RecordIds { ids: vec![geo_id(1), geo_id(1)] }, &[]);
    refuses_unknown_field(&list(1), &[]);
    refuses_unknown_field(&list(1), &["records", "0"]);
    refuses_unknown_field(&FriendsGeoCacheList { records: vec![record(1)] }, &["records", "0", "group"]);
    refuses_unknown_field(&updates(), &[]);
    for path in [&["constants"][..], &["types", "0"], &["sponsors", "0"], &["reward_levels", "0"]] {
        refuses_unknown_field(&geo_config(), path);
    }
    refuses_unknown_field(&geo_config(), &["reward_levels", "0", "qualities", "0"]);
}

#[test]
fn group_limits() {
    let mut place = PlaceRequest { group: group() };
    place.group.flags = vec![Flag { x: 0.0, y: 0.0, z: 0.0 }; MAX_FLAGS];
    assert_eq!(place.validate(), Ok(()));
    place.group.flags.push(Flag { x: 0.0, y: 0.0, z: 0.0 });
    assert!(matches!(reason(&place), Reason::TooMany { max: MAX_FLAGS, .. }));
    place.group.flags.clear();
    assert!(matches!(reason(&place), Reason::TooFew { min: 1, got: 0 }), "the entity spawns at the last flag");
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        place.group.flags = vec![Flag { x: 0.0, y: bad, z: 0.0 }];
        assert_eq!(reason(&place), Reason::NotFinite);
    }
    place.group.flags = vec![Flag { x: 0.0, y: 0.0, z: 0.0 }];
    place.group.equipment = Some(u32::MAX);
    assert!(matches!(reason(&place), Reason::Inconsistent(_)));
    place.group.equipment = None;
    assert_eq!(place.validate(), Ok(()));

    let items = |n: u32| ItemsRequest { items: (0..n).collect() };
    assert_eq!(items(MAX_ITEMS as u32).validate(), Ok(()));
    assert!(matches!(reason(&items(MAX_ITEMS as u32 + 1)), Reason::TooMany { .. }));
    assert!(matches!(reason(&items(0)), Reason::TooFew { .. }));

    let count = |count| DropTagsRequest::Normal { track_key: 1, count };
    assert_eq!(count(MAX_RECORDS as u32).validate(), Ok(()));
    assert_eq!(reason(&count(MAX_RECORDS as u32 + 1)), Reason::OutOfRange);
    let band = |min_distance, max_distance| UserTagsRequest { track_key: 1, item: 1, min_distance, max_distance };
    assert_eq!(band(5, 5).validate(), Ok(()));
    assert!(matches!(reason(&band(6, 5)), Reason::Inconsistent(_)));

    let ids = |n: u64| GeoCacheIds { ids: (1..=n).map(geo_id).collect() };
    assert_eq!(ids(MAX_RECORDS as u64).validate(), Ok(()));
    assert!(matches!(reason(&ids(MAX_RECORDS as u64 + 1)), Reason::TooMany { .. }));
    assert!(matches!(reason(&GeoCacheIds { ids: vec![geo_id(2), geo_id(2)] }), Reason::Inconsistent(_)));
    assert!(serde_json::from_str::<GeoCacheIds>(r#"{"ids":[0]}"#).is_err(), "0 is no geotag id");
    assert!(serde_json::from_str::<RecordIds>(r#"{"ids":[0]}"#).is_err(), "0 is no geotag id");
}

#[test]
fn record_lists_may_repeat_an_id_and_the_distinct_lists_may_not() {
    let repeated = |n: usize| RecordIds { ids: (0..n).map(|k| geo_id(1 + k as u64 % 2)).collect() };
    assert_eq!(repeated(MAX_RECORDS).validate(), Ok(()));
    assert!(matches!(reason(&repeated(MAX_RECORDS + 1)), Reason::TooMany { max: MAX_RECORDS, .. }));
    assert_eq!(RecordIds { ids: Vec::new() }.validate(), Ok(()));
    let bytes = crate::encode_request::<GeoCacheCollected>(&repeated(MAX_RECORDS)).expect("encodes");
    assert_eq!(crate::decode_request::<GeoCacheCollected>(&bytes).expect("decodes"), repeated(MAX_RECORDS));
    let bytes = crate::encode_request::<GeoCacheDisplayed>(&repeated(MAX_RECORDS)).expect("encodes");
    assert_eq!(crate::decode_request::<GeoCacheDisplayed>(&bytes).expect("decodes"), repeated(MAX_RECORDS));
    let over = serde_json::to_vec(&repeated(MAX_RECORDS + 1)).expect("writes");
    assert!(crate::decode_request::<GeoCacheCollected>(&over).is_err());
    assert!(crate::decode_request::<GeoCacheDisplayed>(&over).is_err());
    let twice = serde_json::to_vec(&RecordIds { ids: vec![geo_id(4), geo_id(4)] }).expect("writes");
    assert!(crate::decode_response::<GeoCacheCollected>(&twice).is_err(), "the answer's GLST");
    assert!(crate::decode_request::<DeleteGeoCache>(&twice).is_err(), "the delete's GIDL");
    assert!(crate::decode_response::<DeleteGeoCache>(&twice).is_err(), "the delete's answer");
    let doubled = GeoCacheIds { ids: vec![geo_id(4), geo_id(4)] };
    assert!(crate::encode_response::<GeoCacheCollected>(&doubled).is_err(), "the service never writes one");
}

#[test]
fn record_and_config_limits() {
    let lists = |n: u64| list(n);
    assert_eq!(lists(MAX_RECORDS as u64).validate(), Ok(()));
    assert!(matches!(reason(&lists(MAX_RECORDS as u64 + 1)), Reason::TooMany { .. }));
    assert!(matches!(reason(&GeoCacheList { records: vec![record(3), record(3)] }), Reason::Inconsistent(_)));
    let friends = |n: u64| FriendsGeoCacheList { records: (1..=n).map(record).collect() };
    assert_eq!(friends(MAX_FRIEND_RECORDS as u64).validate(), Ok(()));
    assert!(matches!(reason(&friends(MAX_FRIEND_RECORDS as u64 + 1)), Reason::TooMany { .. }));

    let mut one = record(1);
    one.collected_at = Some(one.created_at - 1);
    assert!(matches!(reason(&one), Reason::Inconsistent(_)), "collected before it was placed");
    one.collected_at = Some(0);
    assert_eq!(reason(&one), Reason::OutOfRange, "0 is the absent value");
    one.collected_at = None;
    one.created_at = -1;
    assert_eq!(reason(&one), Reason::OutOfRange);
    let mut one = record(1);
    one.age_s = i64::MAX / 1000;
    assert_eq!(one.validate(), Ok(()));
    one.age_s += 1;
    assert_eq!(reason(&one), Reason::OutOfRange, "TMLF × 1000 would overflow");
    one.age_s = -1;
    assert_eq!(reason(&one), Reason::OutOfRange);
    let mut one = record(1);
    one.collector_name = None;
    assert!(matches!(reason(&one), Reason::Inconsistent(_)));

    let mut updates = updates();
    updates.items = (0..MAX_ITEMS as u32).collect();
    assert_eq!(updates.validate(), Ok(()));
    updates.items.push(0);
    assert!(matches!(reason(&updates), Reason::TooMany { .. }));

    let mut config = geo_config();
    config.constants.max_flags = 0;
    assert_eq!(reason(&config), Reason::OutOfRange, "MFPG divides");
    config.constants.max_flags = MAX_FLAGS as u32;
    assert_eq!(config.validate(), Ok(()));
    config.constants.max_flags += 1;
    assert_eq!(reason(&config), Reason::OutOfRange);
    let mut config = geo_config();
    config.constants.max_shown_tags = MAX_RECORDS as u32 + 1;
    assert_eq!(reason(&config), Reason::OutOfRange);
    let mut config = geo_config();
    config.constants.max_drop_tags = MAX_RECORDS as u32 + 1;
    assert_eq!(reason(&config), Reason::OutOfRange);
    for types in [2, 4] {
        let mut config = geo_config();
        config.types = vec![TypeData { lifetime_ms: 1 }; types];
        assert!(matches!(reason(&config), Reason::Inconsistent(_)), "{types} types");
    }
    let mut config = geo_config();
    config.sponsors =
        (0..MAX_SPONSORS as u32 + 1).map(|id| Sponsor { id, ..geo_config().sponsors[0].clone() }).collect();
    assert!(matches!(reason(&config), Reason::TooMany { .. }));
    config.sponsors.pop();
    assert_eq!(config.validate(), Ok(()));
    config.sponsors[1].id = config.sponsors[0].id;
    assert!(matches!(reason(&config), Reason::Inconsistent(_)), "a sponsor id twice");
    let mut config = geo_config();
    for (reward, ok) in [(0.0, true), (-0.5, false), (f32::NAN, false), (f32::INFINITY, false)] {
        config.sponsors[0].reward = reward;
        assert_eq!(config.validate().is_ok(), ok, "reward {reward}");
    }
    let mut config = geo_config();
    for (banner, ok) in [("b".repeat(MAX_BANNER_BYTES), true), ("b".repeat(MAX_BANNER_BYTES + 1), false)] {
        config.sponsors[0].banner = banner;
        assert_eq!(config.validate().is_ok(), ok);
    }
    for bad in ["", "https://elsewhere.example/b.dds", "../b", "b b"] {
        config.sponsors[0].banner = bad.to_owned();
        assert!(config.validate().is_err(), "banner {bad:?}");
    }
    let mut config = geo_config();
    config.reward_levels = vec![config.reward_levels[0].clone(); MAX_REWARD_LEVELS + 1];
    assert!(matches!(reason(&config), Reason::TooMany { .. }));
    let mut config = geo_config();
    let quality = config.reward_levels[0].qualities[0];
    config.reward_levels[0].qualities = vec![quality; MAX_QUALITIES];
    assert_eq!(config.validate(), Ok(()));
    config.reward_levels[0].qualities.push(quality);
    assert!(matches!(reason(&config), Reason::TooMany { .. }));
    config.reward_levels[0].qualities.clear();
    assert!(matches!(reason(&config), Reason::TooFew { .. }), "indexed by rarity");
}

fn worst_record(n: usize) -> GeoCacheData {
    let corner = Flag { x: -f32::MIN_POSITIVE * 1.000_000_1, y: -f32::MIN_POSITIVE * 1.000_000_1, z: f32::MIN };
    GeoCacheData {
        id: geo_id(u64::MAX - n as u64),
        owner: id(i64::MAX as u64 - n as u64),
        owner_name: worst_name(2 * n),
        collector: Some(id(i64::MAX as u64)),
        collector_name: Some(worst_name(2 * n + 1)),
        group: GeoCacheGroup {
            kind: GeoCacheType::Sponsored,
            track_key: u32::MAX,
            drop_id: u32::MAX,
            option_1: u32::MAX,
            option_2: u32::MAX,
            flags: vec![corner; MAX_FLAGS],
            equipment: Some(u32::MAX - 1),
        },
        displayed: u32::MAX,
        created_at: i64::MAX / 1000,
        collected_at: Some(i64::MAX),
        age_s: i64::MAX / 1000,
    }
}

#[test]
fn the_largest_bodies_fit_their_limits() {
    let records = |n: usize| (0..n).map(worst_record).collect::<Vec<_>>();
    let size = fits(&GeoCacheList { records: records(MAX_RECORDS) }, GetGeoCacheData::MAX_RESPONSE_BYTES);
    assert!(size > GetGeoCacheData::MAX_RESPONSE_BYTES / 2, "{size}");
    fits(&GeoCacheList { records: records(MAX_RECORDS) }, GetUserGeoCacheData::MAX_RESPONSE_BYTES);
    fits(&FriendsGeoCacheList { records: records(MAX_FRIEND_RECORDS) }, GetFriendsGeoCacheData::MAX_RESPONSE_BYTES);
    let all = GeoCacheUpdates {
        collected: records(MAX_RECORDS),
        expired: records(MAX_RECORDS),
        active: records(MAX_RECORDS),
        tombstones: records(MAX_RECORDS),
        items: vec![u32::MAX; MAX_ITEMS],
    };
    fits(&all, GetGeoCacheUpdates::MAX_RESPONSE_BYTES);
    fits(&PlaceRequest { group: worst_record(0).group }, SetGeoCacheData::MAX_REQUEST_BYTES);
    fits(&ItemsRequest { items: vec![u32::MAX; MAX_ITEMS] }, AddGeoCacheRecord::MAX_REQUEST_BYTES);
    let ids = GeoCacheIds { ids: (0..MAX_RECORDS as u64).map(|n| geo_id(u64::MAX - n)).collect() };
    fits(&RecordIds { ids: ids.ids.clone() }, GeoCacheCollected::MAX_REQUEST_BYTES);
    fits(&ids, DeleteGeoCache::MAX_RESPONSE_BYTES);
    let tombstone = DropTagsRequest::Tombstone {
        track_key: u32::MAX,
        item: u32::MAX,
        min_distance: u32::MAX,
        max_distance: u32::MAX,
        exclude_self: false,
    };
    fits(&tombstone, GetGeoCacheData::MAX_REQUEST_BYTES);
    let user = UserTagsRequest { track_key: u32::MAX, item: u32::MAX, min_distance: u32::MAX, max_distance: u32::MAX };
    fits(&user, GetUserGeoCacheData::MAX_REQUEST_BYTES);
    let mut config = geo_config();
    config.sponsors = (0..MAX_SPONSORS as u32)
        .map(|id| Sponsor {
            id: u32::MAX - id,
            banner: worst_text(MAX_BANNER_BYTES, 0).replace('"', "b"),
            banner_width: u16::MAX,
            banner_height: u16::MAX,
            lifetime_ms: u64::MAX,
            reward: f32::MAX,
        })
        .collect();
    let quality = Quality {
        placement_bonus: u32::MAX,
        price: u32::MAX,
        finder_per_hour: u32::MAX,
        owner_per_hour: u32::MAX,
        expiry_bonus: u32::MAX,
    };
    config.reward_levels = vec![RewardLevel { qualities: vec![quality; MAX_QUALITIES] }; MAX_REWARD_LEVELS];
    config.types = vec![TypeData { lifetime_ms: u64::MAX }; 3];
    fits(&config, GetGeoCacheConfig::MAX_RESPONSE_BYTES);
}
