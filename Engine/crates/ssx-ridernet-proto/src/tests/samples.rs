use super::{id, name};
use crate::DropKey;
use crate::activityfeed::{OutgoingPost, PostId, PostRequest, PostType, WallContent, WallPost, WallQuery};
use crate::geocache::{
    Constants, Flag, GeoCacheConfig, GeoCacheData, GeoCacheGroup, GeoCacheId, GeoCacheType, Quality, RewardLevel,
    Sponsor, TypeData,
};
use crate::liveevents::{
    BracketInfo, BracketPlayer, CompetingState, CreateEventRequest, EventData, EventId, EventSetting, EventSettings,
    EventUserData, Network, ScoreId, SortOrder, WinCondition,
};
use crate::locker::ContentId;
use crate::wall::{
    EquipmentStat, EquipmentUpdate, ExploreRecord, FeInfo, GenericDrop, LiveEventFinished, LiveEventJoined, NameInfo,
};

pub(super) fn event(n: u32) -> EventId {
    EventId::new(n).expect("test event id")
}

pub(super) fn content(n: i32) -> ContentId {
    ContentId::new(n).expect("test content id")
}

pub(super) fn post_id(n: u32) -> PostId {
    PostId::new(n).expect("test post id")
}

pub(super) fn geo_id(n: u64) -> GeoCacheId {
    GeoCacheId::new(n).expect("test geotag id")
}

pub(super) fn create_event() -> CreateEventRequest {
    CreateEventRequest {
        settings: EventSettings(vec![
            EventSetting::Unk0080,
            EventSetting::Unk0100,
            EventSetting::DisallowRewind,
            EventSetting::WinnerTakeAll,
        ]),
        win: WinCondition { score: ScoreId::Time, sort: SortOrder::Ascending },
        track: DropKey(0x1234_5678),
        duration_ms: 3_600_000,
        entry_fee: 500,
        max_gear_level: 4,
        network: Network::FriendsOfFriends,
        countdown_speed: None,
    }
}

pub(super) fn event_data(n: u32) -> EventData {
    EventData {
        event: event(n),
        name: format!("Event {n}"),
        settings: EventSettings(vec![EventSetting::Unk0080, EventSetting::Unk0200, EventSetting::HideLeaderGhost]),
        win: WinCondition { score: ScoreId::Descended, sort: SortOrder::Descending },
        track: DropKey(0x0A0B_0C0D),
        duration_ms: 86_400_000,
        ride_cost: 100,
        entry_fee: 0,
        unk_matt: 0x7FFF,
        presentation: "default".to_owned(),
        max_gear_level: 0,
        network: Network::Everyone,
        countdown_speed: None,
        pool: 12_345,
        players: 7,
        ends_at: 1_700_000_000,
        h2h_members: None,
    }
}

pub(super) fn bracket(pot: u32) -> BracketInfo {
    BracketInfo {
        pot,
        top: BracketPlayer {
            name: Some(name("Top Rider")),
            ghost: Some(content(17)),
            score: Some(99_000),
            account: crate::EntityId::new(42),
        },
        bottom: BracketPlayer { name: None, ghost: None, score: None, account: None },
    }
}

pub(super) fn competing() -> CompetingState {
    CompetingState {
        pool: 5_000,
        players: 3,
        brackets: vec![bracket(3_000), bracket(2_000)],
        ends_at: 1_700_000_500,
        user: EventUserData { best_score: Some(41_000), share: 2_000, bracket: Some(1), joined: true, unk_natt: 3 },
        h2h_members: None,
    }
}

pub(super) fn group() -> GeoCacheGroup {
    GeoCacheGroup {
        kind: GeoCacheType::Normal,
        track_key: 0x1111_2222,
        drop_id: 7,
        option_1: 3,
        option_2: 1,
        flags: vec![Flag { x: 1.5, y: -2.25, z: 100.0 }, Flag { x: 2.0, y: -3.0, z: 98.5 }],
        equipment: Some(0xABCD),
    }
}

pub(super) fn record(n: u64) -> GeoCacheData {
    GeoCacheData {
        id: geo_id(n),
        owner: id(10 + n),
        owner_name: name("Owner"),
        collector: Some(id(99)),
        collector_name: Some(name("Finder")),
        group: group(),
        displayed: 4,
        created_at: 1_700_000_000,
        collected_at: Some(1_700_003_600),
        age_s: 3_600,
    }
}

pub(super) fn geo_config() -> GeoCacheConfig {
    let quality =
        Quality { placement_bonus: 50, price: 1_000, finder_per_hour: 10, owner_per_hour: 5, expiry_bonus: 25 };
    GeoCacheConfig {
        constants: Constants {
            max_flags: 20,
            max_drop_tags: 10,
            max_shown_tags: 25,
            spacing_m: 100,
            priority_window_ms: 60_000,
            min_rider_level: 0,
        },
        types: vec![TypeData { lifetime_ms: 86_400_000 }; 3],
        sponsors: vec![Sponsor {
            id: 1,
            banner: "banner_1.dds".to_owned(),
            banner_width: 256,
            banner_height: 64,
            lifetime_ms: 172_800_000,
            reward: 1.5,
        }],
        reward_levels: vec![RewardLevel { qualities: vec![quality; 3] }; 10],
    }
}

pub(super) fn generic_drop() -> GenericDrop {
    GenericDrop { drop: DropKey(0x0102_0304), mode: 3 }
}

pub(super) fn explore_record() -> ExploreRecord {
    ExploreRecord {
        drop: DropKey(0x0102_0304),
        unk_pscr: 10_000,
        unk_scr: 12_500,
        unk_ghst: -1,
        unk_past: vec![id(5), id(6)],
        unk_ewid: 0,
    }
}

pub(super) fn joined() -> LiveEventJoined {
    LiveEventJoined {
        drop: DropKey(0x0102_0304),
        event: event(42),
        unk_bscr: None,
        unk_expr: 1_700_000_000,
        unk_efee: 500,
        unk_sprt: 0,
    }
}

pub(super) fn equipment_update() -> EquipmentUpdate {
    EquipmentUpdate {
        unk_ewid: Some(12),
        unk_type: 4,
        unk_grtp: 1,
        unk_stat: vec![EquipmentStat { unk_type: 1, unk_valu: 9 }],
        unk_name: NameInfo { unk_name: 100, unk_desc: 101, unk_stat: 0, unk_equp: -1 },
        unk_fein: FeInfo { unk_cost: 10_000, unk_lvl: 3, unk_rare: 0 },
        unk_lock: 0,
        unk_dky1: 0x0102_0304,
        unk_dky2: 0,
        unk_etim: 1_700_000_000,
    }
}

pub(super) fn finished() -> LiveEventFinished {
    LiveEventFinished { drop: DropKey(0x0102_0304), event: event(42), score: ScoreId::Views, earned: 750, bracket: 2 }
}

pub(super) fn outgoing_posts() -> Vec<PostRequest> {
    vec![
        OutgoingPost::LikeIt(generic_drop()),
        OutgoingPost::ExploreRecord(explore_record()),
        OutgoingPost::GeotagPlaced(generic_drop()),
        OutgoingPost::LiveEventJoined(joined()),
        OutgoingPost::EquipmentUpdate(equipment_update()),
    ]
    .into_iter()
    .map(|post| PostRequest { post, targets: vec![id(7), id(3)] })
    .collect()
}

pub(super) fn wall_contents() -> Vec<WallContent> {
    vec![
        WallContent::Message,
        WallContent::Unk03F6(generic_drop()),
        WallContent::LikeIt(generic_drop()),
        WallContent::ExploreRecord(explore_record()),
        WallContent::Unk03FE,
        WallContent::Unk03FF(generic_drop()),
        WallContent::GeotagPlaced(generic_drop()),
        WallContent::LiveEventStartedCompeting(crate::wall::LiveEventStartedCompeting {
            event: event(42),
            character: 9,
        }),
        WallContent::LiveEventJoined(joined()),
        WallContent::LiveEventFinished(finished()),
        WallContent::EquipmentUpdate(equipment_update()),
    ]
}

pub(super) fn wall_post(n: u32, content: WallContent) -> WallPost {
    WallPost {
        sender: id(77),
        name: None,
        post: post_id(n),
        time: 1_700_000_000,
        title: "Title".to_owned(),
        body: "Body text".to_owned(),
        unk_stat: 2,
        content,
    }
}

pub(super) fn wall_query() -> WallQuery {
    WallQuery {
        wall: id(77),
        types: vec![PostType::ExploreRecord, PostType::LikeIt, PostType::EquipmentUpdate],
        unk_stat: 0,
        page_size: 50,
        page: 0,
    }
}
