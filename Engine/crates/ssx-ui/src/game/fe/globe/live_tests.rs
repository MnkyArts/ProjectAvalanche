use ssx_assets::career::DropType;
use ssx_ridernet_proto::liveevents::{EventId, GetPresentationInformation, Presentation};
use ssx_ridernet_proto::testkit::Scripted;

use super::live::{self, GlobalDrop, global_drop};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::hud::eventtimer::{SHOW_SPONSOR, SPONSOR_IMAGE};
use crate::game::liveevents::cache::{Entry, EventCache};
use crate::game::liveevents::drops::{DropHandle, record};
use crate::game::liveevents::front::Call;
use crate::game::liveevents::ui;
use crate::game::loc::{Language, Localization};
use crate::game::values::{UiValue, UiValues};

const DROP: u32 = 0x0062_0001;
const SEED: u32 = 0x0062_0002;

fn front_end() -> FrontEnd {
    let events = vec![record(DROP, 0x77, DropType::Custom, 2, 2), record(SEED, 0x78, DropType::Custom, 2, 1)];
    let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb { events, ..Default::default() });
    fe.profile.add_credits(5000, true);
    fe
}

fn with_env<R>(
    fe: &mut FrontEnd,
    values: &mut UiValues,
    cache: &mut EventCache,
    f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R,
) -> (R, Vec<String>) {
    let mut loc = Localization::empty(Language::English);
    let mut nav = Vec::new();
    let mut ridernet = crate::game::ridernet::NoRiderNet::default();
    let geocache = crate::game::geocache::GeoCache::new(0);
    let mut env = FeEnv {
        values,
        loc: &mut loc,
        nav_events: &mut nav,
        nav_idle: true,
        ridernet: &mut ridernet,
        live_events: (cache, 0),
        geocache: &geocache,
    };
    let r = f(fe, &mut env);
    (r, nav)
}

#[test]
fn the_global_drop_rule_follows_0x825ec100() {
    assert_eq!(global_drop(false, 600, 500, false, 2, 2), GlobalDrop::NotEnoughMoney);
    assert_eq!(global_drop(true, 600, 500, false, 2, 2), GlobalDrop::Equip { fee: 0 }, "a member pays nothing");
    assert_eq!(global_drop(false, 600, 500, true, 2, 2), GlobalDrop::Equip { fee: 600 }, "the switches let it pass");
    assert_eq!(global_drop(false, 400, 500, true, 1, 2), GlobalDrop::CustomPending);
    for state in [0, 4, -1] {
        assert_eq!(global_drop(false, 400, 500, true, 2, state), GlobalDrop::Stays, "time state {state}");
    }
    for state in 1..=3 {
        assert_eq!(global_drop(false, 400, 500, true, 2, state), GlobalDrop::Equip { fee: 400 });
    }
}

#[test]
fn the_drop_screen_takes_the_fee_or_shows_the_popup() {
    let mut fe = front_end();
    let mut v = UiValues::new();
    let mut cache = EventCache::default();
    v.set_int(ui::DROP_COST, 1200);
    v.set_bool(ui::DROP_IS_MEMBER, false);
    v.set_int(ui::REMAINING_TIME_STATE, 2);
    let bank = fe.profile.credits();
    let (taken, nav) = with_env(&mut fe, &mut v, &mut cache, |fe, env| live::select_global_drop(fe, env, DROP));
    assert!(taken && nav.is_empty());
    assert_eq!(fe.profile.credits(), bank - 1200);
    assert_eq!((v.int(live::RESERVED_DROP_COST), crate::game::bank::adjustment(&v)), (1200, -1200));
    v.set_int(ui::DROP_COST, i32::try_from(bank).expect("a bank") + 1);
    let (taken, nav) = with_env(&mut fe, &mut v, &mut cache, |fe, env| live::select_global_drop(fe, env, DROP));
    assert!(!taken);
    assert_eq!(nav, ["go_to_drop_cost_not_enough_money_popup"]);
    assert_eq!(fe.profile.credits(), bank - 1200, "nothing taken");
}

#[test]
fn a_selection_reaches_the_manager_only_in_game_mode_3() {
    let mut fe = front_end();
    let mut v = UiValues::new();
    let mut cache = EventCache::default();
    v.set_bool(live::EVENT_TIMER_ACTIVE, true);
    with_env(&mut fe, &mut v, &mut cache, |fe, env| live::node_selected(fe, env, live::selection(3, DROP)));
    assert!(!v.bool(live::EVENT_TIMER_ACTIVE));
    assert!(fe.live_calls.is_empty(), "game mode 0");
    with_env(&mut fe, &mut v, &mut cache, live::init_liveevents_mode);
    assert_eq!((fe.game_mode, fe.fe_mode), (3, 3));
    with_env(&mut fe, &mut v, &mut cache, |fe, env| live::node_selected(fe, env, live::selection(3, DROP)));
    assert!(matches!(fe.live_calls.as_slice(), [Call::Select(_)]));
    with_env(&mut fe, &mut v, &mut cache, live::init_explore_mode);
    assert_eq!((fe.game_mode, fe.fe_mode), (0, 0));
}

fn cache_with_event(drop: u32, friends: u32) -> EventCache {
    let mut cache = EventCache::default();
    let mut e = Entry::new(EventId::new(31).expect("an id"));
    e.drop = DropHandle { collection: drop, run_time: false, word: 0x77 };
    e.presentation = "pres".into();
    e.friends_competing = friends;
    cache.entries.push(e);
    cache.answered = true;
    let mut online = Scripted::new();
    let answer = Presentation { id: "pres".into(), icon: "icon.png".into(), billboard: "bb.png".into() };
    online.answer::<GetPresentationInformation>(&answer, 0).expect("scripted");
    cache.presentations.ask(&mut online, "pres");
    assert!(cache.presentations.poll(&mut online, std::iter::empty()));
    cache
}

#[test]
fn the_panel_of_an_event_s_drop_shows_its_presentation() {
    let mut fe = front_end();
    let mut v = UiValues::new();
    let mut cache = cache_with_event(DROP, 3);
    v.set_bool(SHOW_SPONSOR, true);
    with_env(&mut fe, &mut v, &mut cache, |fe, env| super::panel::write(fe, env, DROP));
    assert_eq!(v.str(SPONSOR_IMAGE), "icon.png");
    assert!(!v.bool(SHOW_SPONSOR));
    let Some(UiValue::Panel(p)) = v.get(super::panel::DROP_PANEL) else { panic!("the panel") };
    assert_eq!((p.icon.as_str(), p.panel_type, p.friends_in_event), ("icon.png", 1, 3));
    assert_eq!(p.friends_in_event_text, "3");
    assert!(!p.custom_seed);
}

#[test]
fn the_panel_of_a_seed_counts_its_events_and_keeps_the_sponsor_flag() {
    let mut fe = front_end();
    let mut v = UiValues::new();
    let mut cache = EventCache::default();
    cache.answered = true;
    v.set_bool(SHOW_SPONSOR, true);
    with_env(&mut fe, &mut v, &mut cache, |fe, env| super::panel::write(fe, env, SEED));
    assert!(v.bool(SHOW_SPONSOR));
    assert_eq!(v.str(SPONSOR_IMAGE), "");
    let Some(UiValue::Panel(p)) = v.get(super::panel::DROP_PANEL) else { panic!("the panel") };
    assert!(p.custom_seed);
    assert_eq!(
        (p.custom_events_title.as_str(), p.active_custom_events.as_str()),
        ("TXT_LIVE_EVENT_CUSTOM_EVENTS", "TXT_NUM_ACTIVE_CUSTOM_EVENTS")
    );
    assert_eq!(p.friends_in_event, -1, "no event: the constructor's");
}

#[test]
fn the_race_start_takes_a_custom_drops_fee_once() {
    let mut fe = front_end();
    let mut v = UiValues::new();
    v.set_int(ui::DROP_COST, 300);
    v.set_bool(ui::DROP_IS_MEMBER, false);
    let bank = fe.profile.credits();
    super::panel::race_start_fee(Some(&mut fe), &mut v, DROP);
    assert_eq!((fe.profile.credits(), crate::game::bank::adjustment(&v)), (bank - 300, -300));
    assert!(v.bool(ui::DROP_IS_MEMBER));
    super::panel::race_start_fee(Some(&mut fe), &mut v, DROP);
    assert_eq!(fe.profile.credits(), bank - 300, "a member pays nothing");
    let mut explore = FrontEnd::without_data(ssx_assets::career::CareerDb {
        events: vec![record(DROP, 0x77, DropType::Explore, 2, 0)],
        ..Default::default()
    });
    let mut w = UiValues::new();
    w.set_int(ui::DROP_COST, 300);
    let had = explore.profile.credits();
    super::panel::race_start_fee(Some(&mut explore), &mut w, DROP);
    assert_eq!(explore.profile.credits(), had, "not a custom drop");
    assert!(w.bool(ui::DROP_IS_MEMBER), "UI 0x5B set for every drop");
    let mut x = UiValues::new();
    super::panel::race_start_fee(None, &mut x, DROP);
    assert!(x.bool(ui::DROP_IS_MEMBER));
}
