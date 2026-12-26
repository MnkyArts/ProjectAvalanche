use ssx_ridernet_proto::association::ListMember;
use ssx_ridernet_proto::stats::{BoardValues, EntityStats, StatColumn, StatGroup};
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::{RIVAL_PANEL, run_challenge, write_rival_panel};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::friends::lists::Lists;
use crate::game::loc::{Language, Localization};
use crate::game::records::board::Columns;
use crate::game::records::rows::KIND_FRIEND;
use crate::game::values::UiValues;

const DROP: u32 = 0x0053_5D34;
const ANNA: u64 = 11;

fn event() -> ssx_assets::career::Event {
    let s = String::new;
    ssx_assets::career::Event {
        key: DROP,
        name: s(),
        drop: 0x77,
        event_type: 0,
        drop_type: ssx_assets::career::DropType::Explore,
        mode: s(),
        slot: s(),
        peak_short: s(),
        hud_title: s(),
        hud_body: s(),
        goal_body: s(),
        results_title: s(),
        results_body: s(),
        unlock_text: s(),
        deadly_descent: false,
        warning: 0,
        time_of_day: 0,
        cost: 0,
        difficulty: 0,
        reward: 0,
        places: None,
        targets: Vec::new(),
        required: Vec::new(),
        unk_b683b553: Vec::new(),
        rivals: Vec::new(),
        forced: Vec::new(),
        ghost_drop: false,
        unk_89d02fa4: false,
        unk_12bccfb5: 0,
        unk_0b03fc19: None,
        unk_98e9ebcc: Vec::new(),
        custom_status: 0,
        unk_links: [0; 3],
        peak_ref: 0,
        helicopter: 0,
        map_point: [0.0; 2],
        point: [0.0; 3],
    }
}

fn front_end(anna: u32) -> FrontEnd {
    let career = ssx_assets::career::CareerDb { events: vec![event()], ..Default::default() };
    let mut fe = FrontEnd::without_data(career);
    fe.profile
        .explore_scores
        .insert(DROP, ssx_assets::career::profile::ExploreScore { score: 500, ..Default::default() });
    let member = ListMember {
        entity: EntityId::new(ANNA).expect("an id"),
        name: AccountName::from_username("anna").expect("a name"),
    };
    fe.friends.lists = Lists { friends: Some(vec![member].into()), pending: Some(Vec::new().into()) };
    fe.friends.names.rebuild(&fe.friends.lists.clone());
    fe.friends.controller = 0;
    let group = StatGroup {
        columns: ["score", "score_modified_time", "equip_wall_id", "ghostid"]
            .iter()
            .map(|n| StatColumn { name: (*n).into() })
            .collect(),
    };
    let rows = vec![EntityStats {
        entity: EntityId::new(ANNA).expect("an id"),
        values: vec![anna.to_string(), "9".into(), u32::MAX.to_string(), "4".into()],
    }];
    assert_eq!(fe.boards.keep(DropKey(DROP), &Columns::new(&group), &BoardValues { rows }), Ok(true));
    fe
}

fn panel(fe: &mut FrontEnd, values: &mut UiValues) {
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let mut env = FeEnv {
        values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (&mut Default::default(), 0),
        geocache: &crate::game::geocache::GeoCache::new(0),
    };
    write_rival_panel(fe, &mut env, DROP);
}

#[test]
fn a_friend_ahead_is_the_rival_and_the_run_s_challenge() {
    let mut fe = front_end(800);
    let mut v = UiValues::new();
    v.set_str(0x22B, "me");
    v.set_long(0x12, 77);
    panel(&mut fe, &mut v);
    let p = v.rival(RIVAL_PANEL).expect("the panel");
    assert_eq!((p.target, p.visible, p.personal_best), (800, true, false));
    assert_eq!(p.title, "TXT_EXPLORE_RIVAL_COLON_NAME");
    assert_eq!(p.reward_heading, "TXT_EXPLORE_RIVAL_BOUNTY_COLON");
    assert_eq!((p.rival_name.as_str(), p.gamertag_icon.as_str()), ("anna", "img://gamerpic://0_anna_1.dds"));
    assert_eq!((v.str(0x85), v.int(0x91), v.long(0x12)), ("anna", 800, 0));
    let row = fe.explore_list.friend(DROP).expect("the friend's row");
    assert_eq!((row.kind, row.entity, row.value, fe.explore_list.own_best(DROP)), (KIND_FRIEND, ANNA, 800, None));
    let beaten = run_challenge(&fe, &v, DROP, 900).expect("a challenge");
    assert_eq!((beaten.id, beaten.beaten), (ANNA as i64, true));
    assert!(!run_challenge(&fe, &v, DROP, 700).expect("a challenge").beaten);
    let mut fe = front_end(300);
    let mut v = UiValues::new();
    panel(&mut fe, &mut v);
    let p = v.rival(RIVAL_PANEL).expect("the panel");
    assert!(p.personal_best && p.target == 500);
    assert_eq!((fe.explore_list.own_best(DROP), fe.explore_list.friend(DROP)), (Some(500), None));
    assert_eq!(run_challenge(&fe, &v, DROP, 900), None, "no friend's row: no challenge");
}

#[test]
fn the_own_best_shows_the_players_local_gamer_picture() {
    let mut fe = front_end(300);
    let mut v = UiValues::new();
    v.set_str(0x22B, "me");
    v.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 3);
    panel(&mut fe, &mut v);
    let p = v.rival(RIVAL_PANEL).expect("the panel");
    assert!(p.personal_best);
    assert_eq!(
        (p.title.as_str(), p.gamertag_icon.as_str()),
        ("TXT_EXPLORE_RIVAL_TARGETPERSONALBEST", "img://gamerpic://3_me_1@local.dds")
    );
}

#[test]
fn the_own_best_row_is_pictured_by_the_local_picture_of_size_0() {
    let fe = front_end(300);
    let mut v = UiValues::new();
    v.set_str(0x22B, "me");
    v.set_str(crate::game::gamerpic::USER_IMAGEURL, "img://gamerpic://3_me_1@local.dds");
    v.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 3);
    let own = super::own_best(&fe, &v, DROP).expect("the player's best");
    assert_eq!((own.value, own.name.as_str()), (500, "me"));
    assert_eq!(own.picture, "img://gamerpic://3_me_0@local.dds");
}
