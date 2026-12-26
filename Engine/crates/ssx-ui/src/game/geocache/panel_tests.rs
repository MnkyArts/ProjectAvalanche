use ssx_assets::career::random::Source;
use ssx_assets::career::{CareerDb, DropType, Event, Profile};
use ssx_ridernet_proto::ConnectionState;
use ssx_ridernet_proto::geocache::{
    FriendsGeoCacheList, GeoCacheData, GeoCacheId, GeoCacheList, GetFriendsGeoCacheData, GetGeoCacheData,
};
use ssx_ridernet_proto::testkit::Scripted;

use super::tests::{config, record};
use super::*;
use crate::game::fe::globe::panel::{self, DROP_PANEL};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::{Language, Localization};

const UI_DROP: u32 = 0x0053_5D34;
const SAME_GE_DROP: u32 = 0x0053_5D35;
const OTHER_UI_DROP: u32 = 0x0053_5D36;
const GE_DROP: u32 = 0x77;
const OTHER_GE_DROP: u32 = 0x78;
const TRACK: &str = "alps0101";

fn event(key: u32, drop: u32) -> Event {
    let s = String::new;
    Event {
        key,
        name: s(),
        drop,
        event_type: 0,
        drop_type: DropType::Explore,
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

fn front_end() -> FrontEnd {
    let ge_drop = |key| ssx_assets::career::data::Drop {
        key,
        track: TRACK.into(),
        track_key: track_key(TRACK),
        peak: String::new(),
        title: String::new(),
        selectable: true,
        difficulty: 0,
    };
    let events = vec![event(UI_DROP, GE_DROP), event(SAME_GE_DROP, GE_DROP), event(OTHER_UI_DROP, OTHER_GE_DROP)];
    FrontEnd::without_data(CareerDb {
        events,
        drops: vec![ge_drop(GE_DROP), ge_drop(OTHER_GE_DROP)],
        ..Default::default()
    })
}

fn panel(fe: &FrontEnd, g: &GeoCache, drop: u32) -> (i32, String) {
    let (mut values, mut loc, mut nav) = (UiValues::new(), Localization::empty(Language::English), Vec::new());
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let mut env = FeEnv {
        values: &mut values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (&mut Default::default(), 0),
        geocache: g,
    };
    panel::write(fe, &mut env, drop);
    let p = values.panel(DROP_PANEL).expect("the panel");
    (p.friends_geotags, p.friends_geotags_text.clone())
}

fn parts<'a>(online: &'a mut Scripted, profile: &'a mut Profile, values: &'a mut UiValues) -> Parts<'a> {
    Parts { online, values, profile, connected: true }
}

fn manager(online: &mut Scripted) -> GeoCache {
    online.set_state(ConnectionState::Online);
    let mut g = GeoCache::new(15);
    g.config = Some(Config::accept(config(), 15).expect("kept"));
    g.dirty = false;
    g
}

fn tag(id: u64, drop: u32) -> GeoCacheData {
    let mut r = record(id, id + 100, 2, 0, [id as f32 * 200.0, 0.0, 0.0]);
    (r.group.track_key, r.group.drop_id) = (track_key(TRACK), drop);
    r
}

fn answered(online: &mut Scripted, records: Vec<GeoCacheData>) {
    online.answer::<GetFriendsGeoCacheData>(&FriendsGeoCacheList { records }, 0).expect("scripted");
}

#[test]
fn the_panel_counts_the_friends_tags_on_the_drop() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let fe = front_end();
    let mut g = manager(&mut online);
    assert_eq!(panel(&fe, &g, UI_DROP), (0, "0".into()), "no friends' tags");
    let mut elsewhere = tag(34, GE_DROP);
    elsewhere.group.track_key = track_key("alps0102");
    answered(&mut online, vec![tag(31, GE_DROP), tag(32, GE_DROP), tag(33, OTHER_GE_DROP), elsewhere]);
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values));
    assert_eq!(panel(&fe, &g, UI_DROP).0, 0, "the ask emptied the list, the answer has not come");
    g.poll(&mut parts(&mut online, &mut profile, &mut values));
    assert_eq!(panel(&fe, &g, UI_DROP), (2, "2".into()));
    assert_eq!(panel(&fe, &g, SAME_GE_DROP).0, 2, "the same ge_drop: the same DRID");
    assert_eq!(panel(&fe, &g, OTHER_UI_DROP).0, 1);
}

#[test]
fn a_new_answer_shows_at_the_next_write() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let fe = front_end();
    let mut g = manager(&mut online);
    answered(&mut online, vec![tag(31, GE_DROP)]);
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values));
    g.poll(&mut parts(&mut online, &mut profile, &mut values));
    let mut shown = UiValues::new();
    let write = |g: &GeoCache, shown: &mut UiValues| {
        let (mut loc, mut nav, mut rn) = (Localization::empty(Language::English), Vec::new(), Default::default());
        let rn: &mut crate::game::ridernet::NoRiderNet = &mut rn;
        let env = &mut FeEnv {
            values: shown,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: rn,
            live_events: (&mut Default::default(), 0),
            geocache: g,
        };
        panel::write(&fe, env, UI_DROP);
    };
    write(&g, &mut shown);
    assert_eq!(shown.panel(DROP_PANEL).map(|p| p.friends_geotags), Some(1));
    answered(&mut online, vec![tag(31, GE_DROP), tag(32, GE_DROP)]);
    answered(&mut online, vec![tag(32, GE_DROP)]);
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values));
    g.ask_friends(&mut parts(&mut online, &mut profile, &mut values));
    g.poll(&mut parts(&mut online, &mut profile, &mut values));
    assert_eq!(shown.panel(DROP_PANEL).map(|p| p.friends_geotags), Some(1), "not written again");
    write(&g, &mut shown);
    let p = shown.panel(DROP_PANEL).expect("the panel");
    assert_eq!((p.friends_geotags, p.friends_geotags_text.as_str()), (3, "3"), "32 in both answers");
}

#[test]
fn after_collecting_the_panel_counts_what_is_left() {
    let (mut online, mut profile, mut values) = (Scripted::new(), Profile::new(), UiValues::new());
    let fe = front_end();
    let mut g = manager(&mut online);
    answered(&mut online, vec![tag(31, GE_DROP), tag(32, GE_DROP)]);
    g.frame(&mut parts(&mut online, &mut profile, &mut values), 0.5);
    g.poll(&mut parts(&mut online, &mut profile, &mut values));
    assert_eq!(panel(&fe, &g, UI_DROP).0, 2);
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    online.answer::<GetGeoCacheData>(&GeoCacheList { records: Vec::new() }, 0).expect("scripted");
    let rng = Box::new(Source::seeded(Some(1)));
    g.drop_load(&mut parts(&mut online, &mut profile, &mut values), track_key(TRACK), GE_DROP, Vec::new(), rng);
    g.frame(&mut parts(&mut online, &mut profile, &mut values), 1.0 / 30.0);
    let id = GeoCacheId::new(31).expect("id");
    assert!(g.pickup(&mut parts(&mut online, &mut profile, &mut values), id, 4).is_some(), "collected");
    assert!(profile.online_geotags.contains(31));
    g.drop_end(&mut parts(&mut online, &mut profile, &mut values));
    assert_eq!(panel(&fe, &g, UI_DROP), (0, "0".into()), "the drop's end emptied the list");
    answered(&mut online, vec![tag(31, GE_DROP), tag(32, GE_DROP)]);
    g.frame(&mut parts(&mut online, &mut profile, &mut values), 31.0);
    g.poll(&mut parts(&mut online, &mut profile, &mut values));
    assert_eq!(panel(&fe, &g, UI_DROP), (1, "1".into()));
}
