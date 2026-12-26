use ssx_assets::career::globe::{DropView, GlobeData, PeakView, RangeView};
use ssx_assets::career::{CareerDb, DropType, Profile};
use ssx_ridernet_proto::ConnectionState;
use ssx_ridernet_proto::geocache::{FriendsGeoCacheList, GeoCacheData, GetFriendsGeoCacheData};
use ssx_ridernet_proto::testkit::Scripted;

use super::tests::{config, record};
use super::*;
use crate::game::fe::globe::scene::GlobeScene;
use crate::game::fe::globe::scene::friends::Row;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::{Link, NoRiderNet, RiderNet, Session, SignInFailure};

const RANGE: u32 = 0x70;
const PEAK: u32 = 0x60;
const EXPLORE: u32 = 0x51;
const EXPLORE_2: u32 = 0x52;
const TOUR: u32 = 0x53;
const GE_DROP: u32 = 0x77;
const GE_DROP_2: u32 = 0x78;
const TRACK: &str = "alps0101";

fn front_end() -> FrontEnd {
    let event = |key, drop, drop_type| {
        let mut e = crate::game::fe::globe::event_record(0, drop_type, 0);
        (e.key, e.drop) = (key, drop);
        e
    };
    let ge_drop = |key| ssx_assets::career::data::Drop {
        key,
        track: TRACK.into(),
        track_key: track_key(TRACK),
        peak: String::new(),
        title: String::new(),
        selectable: true,
        difficulty: 0,
    };
    let mut fe = FrontEnd::without_data(CareerDb {
        events: vec![
            event(EXPLORE, GE_DROP, DropType::Explore),
            event(EXPLORE_2, GE_DROP_2, DropType::Explore),
            event(TOUR, GE_DROP, DropType::Campaign),
        ],
        drops: vec![ge_drop(GE_DROP), ge_drop(GE_DROP_2)],
        ..Default::default()
    });
    let view = |key, drop_type| DropView { key, peak: PEAK, drop_type, ..Default::default() };
    let mut scene = GlobeScene::new(GlobeData {
        ranges: vec![RangeView { key: RANGE, ..Default::default() }],
        peaks: vec![PeakView { key: PEAK, range: RANGE, ..Default::default() }],
        drops: vec![view(EXPLORE, 0), view(EXPLORE_2, 0), view(TOUR, 1)],
        ..Default::default()
    });
    scene.rows = vec![Row { key: PEAK, kind: 2, count: 0 }, Row { key: EXPLORE, kind: 3, count: 0 }];
    fe.globe_scene = Some(scene);
    fe.hub_status = crate::game::signin::LOGGED_IN;
    fe
}

fn counts(fe: &FrontEnd) -> Vec<i32> {
    fe.globe_scene.as_ref().map(|s| s.rows.iter().map(|r| r.count).collect()).unwrap_or_default()
}

fn tag(id: u64, drop: u32) -> GeoCacheData {
    let mut r = record(id, id + 100, 2, 0, [id as f32 * 200.0, 0.0, 0.0]);
    (r.group.track_key, r.group.drop_id) = (track_key(TRACK), drop);
    r
}

pub(super) struct Net {
    pub(super) online: Scripted,
    pub(super) inner: NoRiderNet,
}

impl RiderNet for Net {
    fn online(&mut self) -> &mut dyn ssx_ridernet_proto::Online {
        &mut self.online
    }
    fn entered(&mut self) -> Session {
        self.inner.entered()
    }
    fn can_sign_in(&self) -> bool {
        false
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        self.inner.begin_sign_in()
    }
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        None
    }
    fn cancel_sign_in(&mut self) {}
    fn link(&self) -> Link {
        Link::Connected
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
}

#[test]
fn the_answer_recounts_the_list_it_filled() {
    let mut fe = front_end();
    let mut net = Net { online: Scripted::new(), inner: NoRiderNet::default() };
    net.online.set_state(ConnectionState::Online);
    let mut g = GeoCache::new(15);
    g.config = Some(Config::accept(config(), 15).expect("kept"));
    g.dirty = false;
    let mut elsewhere = tag(34, GE_DROP);
    elsewhere.group.track_key = track_key("alps0102");
    let records = vec![tag(31, GE_DROP), tag(32, GE_DROP), tag(33, GE_DROP_2), elsewhere];
    net.online.answer::<GetFriendsGeoCacheData>(&FriendsGeoCacheList { records }, 0).expect("scripted");
    let (mut values, mut profile) = (UiValues::new(), Profile::new());
    g.ask_friends(&mut Parts { online: &mut net.online, values: &mut values, profile: &mut profile, connected: true });
    let (mut loc, events) = (Localization::empty(Language::English), Default::default());
    let dt = FRIENDS_REFRESH_S as f32 + 1.0;
    glue::frame(&mut g, Some(&mut fe), &mut net, &mut values, &mut loc, dt, &events);
    assert!(g.friends.is_empty(), "the refresh's ask emptied the list");
    assert_eq!(counts(&fe), [3, 0]);
    assert!(fe.publish.iter().any(|p| p == "dp_globe_data"));
    assert!(g.recount.is_none(), "taken");
}

#[test]
fn the_node_handler_recounts_and_the_emptier_leaves_no_rows() {
    let mut fe = front_end();
    fe.screen = crate::game::fe::screens::id::EXPLORE_PEAK;
    let mut g = GeoCache::new(15);
    g.friends = vec![tag(31, GE_DROP), tag(33, GE_DROP_2), tag(33, GE_DROP_2)];
    let (mut values, mut loc, mut nav) = (UiValues::new(), Localization::empty(Language::English), Vec::new());
    let mut ridernet = NoRiderNet::default();
    let mut live = Default::default();
    {
        let mut env = FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut ridernet,
            live_events: (&mut live, 0),
            geocache: &g,
        };
        crate::game::fe::globe::write_panels(&mut fe, &mut env);
        assert_eq!(counts(&fe), [3, 0], "every copy");
    }
    g.friends.clear();
    let mut env = FeEnv {
        values: &mut values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (&mut live, 0),
        geocache: &g,
    };
    crate::game::fe::globe::write_panels(&mut fe, &mut env);
    assert_eq!(counts(&fe), [0, 0]);
    crate::game::fe::flow::drop_message(&mut fe, &mut env, crate::game::fe::flow::DropScreen::Explore, EXPLORE);
    assert_eq!(counts(&fe), Vec::<i32>::new());
}
