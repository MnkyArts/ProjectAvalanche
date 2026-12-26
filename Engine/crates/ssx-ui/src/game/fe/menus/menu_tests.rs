use ssx_assets::career::profile::DropState;
use ssx_ridernet_proto::liveevents::{EventId, GetPresentationInformation, Presentation};
use ssx_ridernet_proto::testkit::Scripted;

use super::menu::{self, DP_SPONSORED, GROUND_TUTORIAL, SPONSORED_EVENT};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{FeEnv, FrontEnd, screens};
use crate::game::liveevents::cache::{Entry, EventCache};
use crate::game::liveevents::drops::DropHandle;
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

const EVENT: u32 = 31;
const DROP: u32 = 0x0062_0001;

fn cache() -> EventCache {
    let mut cache = EventCache::default();
    let mut e = Entry::new(EventId::new(EVENT).expect("an id"));
    e.drop = DropHandle { collection: DROP, run_time: false, word: 0x77 };
    e.presentation = "pres".into();
    cache.entries.push(e);
    cache.answered = true;
    let mut online = Scripted::new();
    let answer = Presentation { id: "pres".into(), icon: "icon.png".into(), billboard: "bb.png".into() };
    online.answer::<GetPresentationInformation>(&answer, 0).expect("scripted");
    cache.presentations.ask(&mut online, "pres");
    assert!(cache.presentations.poll(&mut online, std::iter::empty()));
    cache
}

fn front_end(tutorial_done: bool) -> FrontEnd {
    let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
    if tutorial_done {
        fe.profile.drop_states.insert(GROUND_TUTORIAL, DropState::Completed);
    }
    fe
}

fn with_env<R>(
    fe: &mut FrontEnd,
    v: &mut UiValues,
    c: &mut EventCache,
    f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R,
) -> R {
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let mut env = FeEnv {
        values: v,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (c, 0),
        geocache: &crate::game::geocache::GeoCache::new(0),
    };
    f(fe, &mut env)
}

fn words(cx: &mut Ctx, o: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for k in cx.enumerate(o) {
        let k = k.to_string();
        let v = cx.get_member(o, &k).unwrap_or_default();
        if k == "arrEventsList" {
            let n = cx.get_member(&v, "length").unwrap_or_default();
            let n = cx.to_number(&n) as usize;
            for i in 0..n {
                let item = cx.get_member(&v, &i.to_string()).unwrap_or_default();
                out.push(format!("[{i}] {}", words(cx, &item).join(" ")));
            }
            out.push(format!("arrEventsList.length={n}"));
        } else {
            let v = cx.to_string(&v).map(|s| s.to_string()).unwrap_or_default();
            out.push(format!("{k}={v}"));
        }
    }
    out.sort();
    out
}

fn object(fe: &FrontEnd) -> Vec<String> {
    let mut lib = crate::display::tests::empty_lib();
    let (mut vm, mut player) = (crate::avm1::Vm::new(), crate::display::Player::new());
    let mut cx = vm.ctx(&mut lib, &mut player);
    let o = menu::build(fe, &mut cx, DP_SPONSORED).expect("the object");
    words(&mut cx, &o)
}

#[test]
fn the_offline_object_and_the_shut_gate_publish_an_empty_list() {
    let empty = ["arrEventsList.length=0", "bIsMenuItemList=false"];
    assert_eq!(object(&front_end(true)), empty);
    let mut fe = front_end(false);
    fe.feed.sponsored.data_changed(&cache(), "TEXT");
    assert_eq!(fe.feed.sponsored.entries().len(), 1);
    assert_eq!(object(&fe), empty, "the ground tutorial not complete");
}

#[test]
fn an_element_is_a_row_with_its_four_members() {
    let mut fe = front_end(true);
    fe.feed.sponsored.data_changed(&cache(), "TEXT");
    let row = "[0] eventAdvance=A_MenuSponsoredEvent eventAdvanceParam=0 strDescription=TEXT strImage=bb.png";
    assert_eq!(object(&fe), [row, "arrEventsList.length=1", "bIsMenuItemList=true"]);
}

#[test]
fn a_store_row_is_a_row_like_any_other() {
    let mut fe = front_end(true);
    let row = crate::game::economy::mainmenu::Summary { id: 0x1001, text: "T".into(), image: b"a.dds".to_vec() };
    fe.feed.sponsored.offers(&[row], "");
    let row = "[0] eventAdvance=A_MenuSponsoredEvent eventAdvanceParam=0 strDescription=T strImage=a.dds";
    assert_eq!(object(&fe), [row, "arrEventsList.length=1", "bIsMenuItemList=true"]);
}

#[test]
fn the_update_republishes_on_the_list_the_status_and_the_lock() {
    let mut fe = front_end(true);
    let mut v = UiValues::new();
    let mut c = cache();
    with_env(&mut fe, &mut v, &mut c, menu::activate);
    let step = |fe: &mut FrontEnd, v: &mut UiValues, c: &mut EventCache| {
        fe.publish.clear();
        with_env(fe, v, c, menu::update);
        v.clear_dirty();
        std::mem::take(&mut fe.publish)
    };
    v.clear_dirty();
    assert!(step(&mut fe, &mut v, &mut c).is_empty(), "nothing changed");
    fe.feed.sponsored.data_changed(&c, "TEXT");
    assert_eq!(step(&mut fe, &mut v, &mut c), [DP_SPONSORED]);
    assert!(step(&mut fe, &mut v, &mut c).is_empty(), "the byte was cleared");
    v.set_int(crate::game::signin::status::ONLINE_STATUS, 0);
    assert_eq!(step(&mut fe, &mut v, &mut c), ["dp_debug_menu", DP_SPONSORED]);
    v.set_int(crate::game::signin::status::ONLINE_STATUS, 2);
    assert!(step(&mut fe, &mut v, &mut c).is_empty(), "online (2): no rebuild");
    v.set_bool(0x1B4, true);
    assert!(step(&mut fe, &mut v, &mut c).is_empty(), "+0xA8 still the update before's");
    assert_eq!(step(&mut fe, &mut v, &mut c), ["dp_debug_menu", DP_SPONSORED]);
    assert!(fe.menu.items.iter().all(|it| !it.enabled || it.advance == "A_MenuRiderNet"), "the rows locked");
    v.set_bool(0x1B4, false);
    assert_eq!(step(&mut fe, &mut v, &mut c), ["dp_debug_menu", DP_SPONSORED], "lifted: once more");
    assert!(step(&mut fe, &mut v, &mut c).is_empty());
}

#[test]
fn a_selected_sponsored_event_opens_its_drop() {
    let mut fe = front_end(true);
    let mut v = UiValues::new();
    let mut c = cache();
    fe.feed.sponsored.data_changed(&c, "TEXT");
    let transitioning = crate::game::fe::globe::custom_list::SPONSORED_TRANSITIONING;
    with_env(&mut fe, &mut v, &mut c, |fe, env| fe.action(env, "menuhub", SPONSORED_EVENT, &param(7.0)));
    assert!(!v.bool(transitioning) && fe.busy.counts[0] == 0, "no element of id 7");
    let mut lost = EventCache::default();
    with_env(&mut fe, &mut v, &mut lost, |fe, env| fe.action(env, "menuhub", SPONSORED_EVENT, &param(0.0)));
    assert!(!v.bool(transitioning), "the cache lost the event");
    with_env(&mut fe, &mut v, &mut c, |fe, env| fe.action(env, "menuhub", SPONSORED_EVENT, &param(0.0)));
    assert!(v.bool(transitioning));
    assert_eq!(fe.busy.counts[0], 1);
    assert_eq!((fe.game_mode, fe.screen), (3, screens::id::GLOBAL_DROP));
    assert_eq!(v.int(0xB3), 3);
}

#[test]
fn the_payload_s_double_is_taken_as_fctidz_does() {
    let low = |x: f64| x as i64 as u32;
    assert_eq!(
        [low(f64::NAN), low(f64::NEG_INFINITY), low(-1.0), low(f64::INFINITY), low(3.9)],
        [0, 0, u32::MAX, u32::MAX, 3]
    );
}

fn param(number: f64) -> crate::game::fe::ActionParam {
    crate::game::fe::ActionParam { number, ..Default::default() }
}
