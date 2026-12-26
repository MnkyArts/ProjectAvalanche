use ssx_assets::career::{CareerDb, DropType, Peak, Range};
use ssx_ridernet_proto::activityfeed::PostId;
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::*;
use crate::game::activity::wall::{Item, List, Payload, SenderType};
use crate::game::fe::screens::id;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::{Link, NoRiderNet, RiderNet, Session, SignInFailure};

mod card;
mod ge_publish;

const ALICE: u64 = 200;
const EXP: u32 = 0x51;

fn career() -> CareerDb {
    let mut c = CareerDb::default();
    let mut e = crate::game::fe::globe::event_record(2, DropType::Explore, 0);
    (e.key, e.drop, e.peak_ref) = (EXP, 7, 0x60);
    c.events.push(e);
    c.peaks.push(Peak {
        key: 0x60,
        name: String::new(),
        range: 0x70,
        title: "TXT_PEAK".into(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 0,
        unk_flag: false,
        unk_floats: [0.0; 3],
    });
    c.ranges.push(Range {
        key: 0x70,
        name: String::new(),
        title: "TXT_RANGE".into(),
        movie: String::new(),
        unk_index: 0,
        selectable: true,
    });
    c
}

#[derive(Default)]
struct Net {
    inner: NoRiderNet,
    me: Option<ssx_ridernet_proto::session::SessionUser>,
}

impl RiderNet for Net {
    fn online(&mut self) -> &mut dyn ssx_ridernet_proto::Online {
        self.inner.online()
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
        self.inner.link()
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
    fn me(&self) -> Option<&ssx_ridernet_proto::session::SessionUser> {
        self.me.as_ref()
    }
}

struct Screen {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
    net: Net,
}

impl Screen {
    fn new() -> Self {
        let mut fe = FrontEnd::without_data(career());
        fe.game_mode = 0;
        fe.screen = id::EXPLORE_WALL_MENU;
        let alice = ListMember {
            entity: EntityId::new(ALICE).expect("an id"),
            name: AccountName::try_from("alice".to_owned()).expect("a name"),
        };
        fe.friends.lists.file(FriendLists { friends: vec![alice], pending: Vec::new() });
        fe.friends.names.rebuild(&fe.friends.lists);
        let mut values = UiValues::new();
        values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 0);
        values.set_int(ONLINE_STATUS, 2);
        values.set_int(BYPASS_SCREEN, id::EXPLORE_RANGE as i32);
        let loc = Localization::empty(Language::English);
        Screen { fe, values, loc, nav: Vec::new(), net: Net::default() }
    }

    fn with_posts(n: u32) -> Self {
        let mut s = Screen::new();
        for k in 0..n {
            s.post(100 + k, Payload::Text { body: format!("text {k}") });
        }
        s.post(1, Payload::LikeIt { drop: DropKey(EXP), mode: 0 });
        s
    }

    fn post(&mut self, time: u32, payload: Payload) {
        self.post_from(List::Feed, ALICE, time, payload);
    }

    fn post_from(&mut self, list: List, sender: u64, time: u32, payload: Payload) {
        let post = PostId::new(1).expect("an id");
        self.fe.feed.insert(list, Item { post, sender, sender_type: SenderType::USER, time, flag: 0, payload });
    }

    fn call<R>(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> R {
        let mut cache = crate::game::liveevents::cache::EventCache::default();
        let geocache = crate::game::geocache::GeoCache::new(0);
        f(
            &mut self.fe,
            &mut FeEnv {
                values: &mut self.values,
                loc: &mut self.loc,
                nav_events: &mut self.nav,
                nav_idle: true,
                ridernet: &mut self.net,
                live_events: (&mut cache, 1_000),
                geocache: &geocache,
            },
        )
    }

    fn act(&mut self, action: &str) {
        self.call(|fe, env| data_action(fe, env, action));
    }

    fn states(&self) -> Vec<i32> {
        self.fe.wall_menu.rows.iter().map(|r| r.state).collect()
    }

    fn logged(&self, what: &str) -> bool {
        self.fe.log.iter().any(|l| l.contains(what))
    }
}

#[test]
fn an_empty_wall_goes_on_to_the_bypass_screen() {
    let mut s = Screen::new();
    s.call(activate);
    assert!(!s.fe.wall_menu.active);
    assert_eq!(s.fe.screen, id::EXPLORE_RANGE);
    assert!(s.logged("wall menu bypassed to screen 0xc"));
}

#[test]
fn offline_or_another_mode_goes_on_to_the_bypass_screen() {
    for (status, mode) in [(0, 0), (1, 0), (2, 1), (2, 2)] {
        let mut s = Screen::with_posts(3);
        s.values.set_int(ONLINE_STATUS, status);
        s.fe.game_mode = mode;
        s.call(activate);
        assert!(!s.fe.wall_menu.active, "status {status}, mode {mode}");
        assert_eq!(s.fe.screen, id::EXPLORE_RANGE);
    }
}

#[test]
fn online_with_entries_the_screen_stays_with_its_rows() {
    let mut s = Screen::with_posts(2);
    s.call(activate);
    let w = &s.fe.wall_menu;
    assert!(w.active);
    assert_eq!((w.entries.len(), w.selected, w.start, w.mode), (3, 0, 0, 0));
    assert_eq!(s.states(), [7, 0, 3, 3, 3, 7, 7]);
    assert_eq!(w.rows[1].advance, Some(true));
    assert_eq!(w.rows[2].body.as_deref(), Some("text 1"));
    assert_eq!(s.fe.screen, id::EXPLORE_WALL_MENU);
    for dp in [DP_TYPE, DP_BILLBOARDS, DP_ROWS] {
        assert!(s.fe.publish.iter().any(|p| p == dp), "{dp}");
    }
}

#[test]
fn the_moves_keep_the_selection_in_the_window() {
    let mut s = Screen::with_posts(6);
    s.call(activate);
    for _ in 0..6 {
        s.act("A_ToggleNextItem");
    }
    assert_eq!((s.fe.wall_menu.selected, s.fe.wall_menu.start), (6, 2));
    assert_eq!(s.states(), [4, 3, 3, 3, 3, 2, 5]);
    s.act("A_ToggleNextItem");
    assert_eq!((s.fe.wall_menu.selected, s.fe.wall_menu.start), (7, 3));
    assert_eq!(s.states(), [4, 3, 3, 3, 3, 2, 7]);
    s.act("A_ToggleNextItem");
    assert_eq!(s.fe.wall_menu.selected, 7);
    assert!(s.fe.wall_menu.force_refresh);
    for _ in 0..6 {
        s.act("A_TogglePreviousItem");
    }
    assert_eq!((s.fe.wall_menu.selected, s.fe.wall_menu.start), (1, 1));
    assert_eq!(s.states(), [6, 2, 3, 3, 3, 3, 5]);
    s.act("A_TogglePreviousItem");
    assert_eq!(s.states(), [7, 0, 3, 3, 3, 3, 5]);
    s.act("A_TogglePreviousItem");
    assert_eq!(s.fe.ui_sounds, [[0; 7].as_slice(), &[1], &[0; 7], &[1]].concat());
}

#[test]
fn the_selected_row_offers_the_profile_and_the_advance() {
    let mut s = Screen::with_posts(1);
    s.call(activate);
    s.act("A_ToggleNextItem");
    let row = &s.fe.wall_menu.rows[2];
    assert_eq!((row.state, row.gamertag.as_deref(), row.advance), (2, Some("TXT_VIEW_PROFILE"), Some(false)));
    assert_eq!(s.fe.wall_menu.gamertag, "alice");
    s.act("A_ToggleNextItem");
    assert_eq!(s.fe.wall_menu.rows[3].advance, Some(true));
    assert!(s.logged("message 0x945FF5CC {0, 0x00000051}, 0x37CFCBBC {0x00000070}"));
    s.values.set_int(ONLINE_STATUS, 0);
    s.call(publish_rows);
    assert_eq!(s.fe.wall_menu.rows[3].gamertag, None);
    assert!(s.fe.wall_menu.gamertag.is_empty());
}

#[test]
fn the_advance_goes_to_the_drop_or_the_globe() {
    let mut s = Screen::with_posts(1);
    s.call(activate);
    s.act("A_ToggleNextItem");
    let sounds = s.fe.ui_sounds.len();
    s.act("A_GameAdvanceScreen");
    assert_eq!((s.fe.ui_sounds.len(), s.fe.screen), (sounds, id::EXPLORE_WALL_MENU), "a text: nothing");
    s.act("A_ToggleNextItem");
    s.act("A_GameAdvanceScreen");
    assert!(s.logged("wall menu: message 0x8983A20F {0xe, 0x00000051}"));
    assert_eq!(s.fe.screen, id::EXPLORE_DROP);
    let mut s = Screen::with_posts(1);
    s.call(activate);
    s.act("A_GameAdvanceScreen");
    assert_eq!(s.fe.screen, id::EXPLORE_RANGE);
    assert_eq!(s.fe.ui_sounds.first(), Some(&2));
}

#[test]
fn the_back_and_the_profile() {
    let mut s = Screen::with_posts(1);
    s.call(activate);
    s.act("A_OnlineViewProfile");
    assert!(!s.logged("0x6E033C40"), "no name on Browse Globe");
    s.act("A_ToggleNextItem");
    s.act("A_OnlineViewProfile");
    assert!(s.logged("message 0x6E033C40 {alice}"));
    s.act("A_GamePreviousScreen");
    assert_eq!(s.nav.last().map(String::as_str), Some("previous"));
    assert_eq!(s.fe.ui_sounds.last(), Some(&4));
}

#[test]
fn the_refresh_fills_again() {
    let mut s = Screen::with_posts(1);
    s.call(|fe, env| action(fe, env, REFRESH));
    assert!(s.fe.wall_menu.entries.is_empty(), "no screen yet");
    s.call(activate);
    s.post(500, Payload::Text { body: "new".into() });
    s.fe.publish.clear();
    s.call(|fe, env| action(fe, env, REFRESH));
    assert_eq!(s.fe.wall_menu.entries.len(), 3);
    assert_eq!(s.fe.wall_menu.rows[2].body.as_deref(), Some("new"));
    assert!(s.fe.publish.iter().any(|p| p == DP_ROWS));
}

#[test]
fn hiding_a_friend_refreshes_the_wall_without_their_posts() {
    let mut s = Screen::with_posts(2);
    let member = |id, name: &str| ListMember {
        entity: EntityId::new(id).expect("an id"),
        name: AccountName::try_from(name.to_owned()).expect("a name"),
    };
    let friends = vec![member(ALICE, "alice"), member(300, "bob")];
    s.fe.friends.lists.file(FriendLists { friends, pending: Vec::new() });
    s.fe.friends.names.rebuild(&s.fe.friends.lists);
    s.post_from(List::Feed, 300, 50, Payload::Text { body: "bob's".into() });
    s.call(activate);
    assert_eq!(s.fe.wall_menu.entries.len(), 4);
    s.fe.friends.build_records();
    s.fe.friend_screen.active = true;
    let hide_show = |s: &mut Screen| {
        let param = crate::game::fe::ActionParam::default();
        s.call(|fe, env| super::super::ridernet::friends::action(fe, env, "A_ActivityFeedFriendHideShowItem", &param));
        s.fe.publish.clear();
        for (name, param) in std::mem::take(&mut s.fe.game_actions) {
            s.call(|fe, env| fe.action(env, PROVIDER, &name, &param));
        }
        s.fe.wall_menu.entries.iter().map(|e| e.body.clone()).collect::<Vec<_>>()
    };
    assert_eq!(hide_show(&mut s), ["bob's"], "alice (the first record) hidden");
    assert!(s.fe.friends.hidden.contains(&ALICE));
    assert!(s.fe.publish.iter().any(|p| p == DP_ROWS));
    assert!(s.logged(&format!("wall menu: {REFRESH}: 1 entries")));
    assert_eq!(s.fe.wall_menu.rows[2].body.as_deref(), Some("bob's"));
    assert_eq!(hide_show(&mut s).len(), 4, "shown again");
}

#[test]
fn the_update_republishes() {
    let mut s = Screen::with_posts(1);
    s.call(activate);
    s.values.clear_dirty();
    s.fe.publish.clear();
    s.call(update);
    assert_eq!(s.fe.publish, [DP_BILLBOARDS]);
    s.values.set_int(ONLINE_STATUS, 2);
    s.fe.publish.clear();
    s.call(update);
    assert_eq!(s.fe.publish, [DP_ROWS, DP_BILLBOARDS]);
}

#[test]
fn the_published_objects() {
    let mut s = Screen::with_posts(1);
    s.call(activate);
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let mode = build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_TYPE).expect("the type");
    assert_eq!(cx.to_number(&mode), 0.0);
    let rows = build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_ROWS).expect("the rows");
    let n = cx.get_member(&rows, "length").unwrap_or_default();
    assert_eq!(cx.to_number(&n), 7.0);
    let members = |cx: &mut Ctx, k: usize| {
        let o = cx.get_member(&rows, &k.to_string()).unwrap_or_default();
        cx.enumerate(&o).iter().map(|m| m.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(members(&mut cx, 0), ["state"]);
    assert_eq!(members(&mut cx, 1), ["bodyStr", "timeAgoStr", "state", "showAdvanceCallout"]);
    assert_eq!(members(&mut cx, 2), ["iconStr", "bodyStr", "timeAgoStr", "state"]);
    let empty = build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_BILLBOARDS).expect("the billboards");
    let n = cx.get_member(&empty, "length").unwrap_or_default();
    assert_eq!(cx.to_number(&n), 0.0);
    s.fe.wall_menu.selected = 1;
    s.fe.wall_menu.force_refresh = true;
    s.values.set_int(GLOBE_LIST_TYPE, 1);
    build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_BILLBOARDS).expect("the billboards");
    assert!(s.fe.wall_menu.force_refresh, "not the main menu's level");
    s.values.set_int(GLOBE_LIST_TYPE, 0);
    build(&mut s.fe, &mut cx, &s.values, &mut s.loc, DP_BILLBOARDS).expect("the billboards");
    assert!(!s.fe.wall_menu.force_refresh);
}
