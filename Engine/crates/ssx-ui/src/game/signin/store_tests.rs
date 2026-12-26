use ssx_assets::career::Profile;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{DropKey, EntityId};

use super::Flags;
use super::check::Store;
use super::glue::{Creator, Parts, SignIn};
use crate::game::activity::push::ServerActivity;
use crate::game::activity::wall::Wall;
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::notifications::Notifications;
use crate::game::records::board::Boards;
use crate::game::ridernet::{Account, Link};
use crate::game::values::UiValues;

fn frames(signin: &mut SignIn, values: &mut UiValues, link: Link, frames: usize) -> Vec<Store> {
    let mut online = Scripted::new();
    let notifications = Notifications::default();
    let (mut friends, mut boards, mut wall, mut events) =
        (Friends::default(), Boards::default(), Wall::default(), EventCache::default());
    let mut activity: Option<ServerActivity> = None;
    let mut profile = Profile::new();
    let (career, mut inventory) = (ssx_assets::career::CareerDb::default(), None);
    let mut writes = Vec::new();
    for _ in 0..frames {
        let mut parts = Parts {
            online: &mut online,
            link,
            pass: true,
            head_to_head: false,
            h2h_enabled: None,
            locale: crate::game::locale::online_locale(crate::game::loc::Language::English),
            friends: &mut friends,
            boards: &mut boards,
            wall: &mut wall,
            events: &mut events,
            notifications: &notifications,
            server_activity: &mut activity,
            explore_drops: &[DropKey(1)],
            own: EntityId::new(7),
            account: Account::Known,
            port_popup: false,
            profile: &mut profile,
            known_drop: &|_| true,
            timed_drop: &|_| false,
            values: &mut *values,
            store: crate::game::activity::equipment::Store { inventory: &mut inventory, career: &career, now_ms: 0 },
        };
        signin.frame(&mut parts);
        writes.extend(signin.take_store());
    }
    writes
}

#[test]
fn the_first_check_since_the_reset_loads_and_arms() {
    for link in [Link::SignedOut, Link::Connected] {
        let (mut s, mut v) = (SignIn::default(), UiValues::new());
        s.reset_checks();
        s.start_boot_check(0, link == Link::Connected);
        assert_eq!(frames(&mut s, &mut v, link, 8), [Store::Load, Store::DlcArmed], "{link:?}");
        assert!(s.take_boot_check().is_some(), "ended");
        s.start_boot_check(0, false);
        assert_eq!(frames(&mut s, &mut v, link, 8), [], "not the first: state 0 → 9");
        assert!(s.take_boot_check().is_some());
        s.reset_checks();
        s.start_boot_check(0, false);
        assert_eq!(frames(&mut s, &mut v, link, 8), [Store::Load, Store::DlcArmed]);
    }
}

#[test]
fn the_op_s_check_loads_at_once_or_through_store_0x52() {
    let (mut s, mut v) = (SignIn::default(), UiValues::new());
    s.start_sign_in_message(&mut v);
    assert_eq!(frames(&mut s, &mut v, Link::Connected, 10), [Store::Load, Store::DlcArmed]);
    let (mut s, mut v) = (SignIn::default(), UiValues::new());
    s.start_results(0, 0, false, &mut v);
    assert_eq!(frames(&mut s, &mut v, Link::Connected, 10), [Store::LoadDue, Store::DlcArmed]);
    s.start(Creator::Results, Flags::results(0, false, true), &mut v);
    assert_eq!(frames(&mut s, &mut v, Link::Connected, 10), [], "0x824B23C0 alone does not reset the count");
}
