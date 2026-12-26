use std::collections::BTreeSet;

use super::*;
use crate::game::fe::notify::Notification;
use crate::game::liveevents::cache::Entry;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::NoRiderNet;
use crate::game::values::UiValues;

fn record(kind: u32, data: Data) -> Record {
    Record { head: Notification { kind, ..Notification::default() }, data, ..Record::default() }
}

fn gate<'a>(flags: &'a mut BTreeSet<u32>, cache: &'a EventCache) -> Gate<'a> {
    Gate { ground_done: true, pass: false, hub_status: 0, front_end: true, named_flags: flags, events: (cache, 0) }
}

#[test]
fn the_ground_tutorial_gate() {
    let (mut flags, cache) = (BTreeSet::new(), EventCache::default());
    let mut g = Gate { ground_done: false, ..gate(&mut flags, &cache) };
    let like = record(3, Data::Drop { drop: 0x51, mode: 0 });
    assert_eq!(passes(&like, &mut g), Ok(false), "before the ground tutorial");
    for kind in [1, 2, 4, 8, 0xB, 0xD, 0xE, 0x10, 0x11, 0x13, 0x16, 0x17] {
        assert_eq!(passes(&record(kind, Data::None), &mut g), Ok(false), "{kind:#x}");
    }
    for kind in [0, 0x12, 0x14, 0x15] {
        assert_eq!(passes(&record(kind, Data::None), &mut g), Ok(true), "{kind:#x}");
    }
    assert_eq!(passes(&record(KIND_PORT, Data::None), &mut g), Ok(true), "the port's notice");
    g.ground_done = true;
    assert_eq!(passes(&like, &mut g), Ok(true));
    assert_eq!(passes(&record(0xF, Data::GeotagPlaced { drop: 0x51 }), &mut g), Ok(true), "the byte +0x348 is 0");
}

#[test]
fn the_disconnect_records_by_the_hub_state() {
    let (mut flags, cache) = (BTreeSet::new(), EventCache::default());
    let mut g = Gate { ground_done: false, ..gate(&mut flags, &cache) };
    for (state, kept) in [(0, true), (5, true), (6, false), (9, false), (i32::MAX, false), (-1, true), (i32::MIN, true)]
    {
        g.hub_status = state;
        for kind in [6, 7] {
            assert_eq!(passes(&record(kind, Data::None), &mut g), Ok(kept), "{kind} at {state}");
        }
    }
}

#[test]
fn the_pass_notice_by_the_pass_byte() {
    let (mut flags, cache) = (BTreeSet::new(), EventCache::default());
    let mut g = gate(&mut flags, &cache);
    let notice = record(0xD, Data::None);
    assert_eq!(passes(&notice, &mut g), Ok(true));
    g.pass = true;
    assert_eq!(passes(&notice, &mut g), Ok(false), "the pass manager's byte set");
    g.pass = false;
    g.ground_done = false;
    assert_eq!(passes(&notice, &mut g), Ok(false), "the gate first");
}

#[test]
fn the_hint_out_of_the_front_end_clears_its_flag() {
    let (mut flags, cache) = (BTreeSet::from([0x11, 0x22]), EventCache::default());
    let hint = record(0x18, Data::Hint { flag: 0x22 });
    let mut g = Gate { ground_done: false, ..gate(&mut flags, &cache) };
    assert_eq!(passes(&hint, &mut g), Ok(true));
    assert!(g.named_flags.contains(&0x22), "untouched in the front end");
    g.front_end = false;
    assert_eq!(passes(&hint, &mut g), Ok(false));
    assert_eq!(*g.named_flags, BTreeSet::from([0x11]), "its flag erased, the others kept");
    assert_eq!(passes(&hint, &mut g), Ok(false), "a flag not set: refused all the same");
    assert!(passes(&record(0x18, Data::None), &mut g).is_err(), "no builder makes one without its flag");
}

#[test]
fn the_live_event_records_by_the_time_left() {
    assert!(!live_event_kept(9, Some(120), 100), "20 000 ms: not above");
    assert!(live_event_kept(0xA, Some(120), 100), "20 000 ms: at least");
    assert!(live_event_kept(9, Some(121), 100) && live_event_kept(0xA, Some(121), 100));
    assert!(!live_event_kept(9, Some(119), 100) && !live_event_kept(0xA, Some(119), 100));
    assert!(!live_event_kept(0xA, Some(100), 100) && !live_event_kept(0xA, Some(50), 100), "ended: 0");
    assert!(!live_event_kept(0xA, Some(4_294_968), 0), "the 32-bit product: 704 ms");
    assert!(!live_event_kept(0xA, None, 0), "not in the cache");
    let (mut flags, empty) = (BTreeSet::new(), EventCache::default());
    let fell = record(0xA, Data::LiveEvent { event: 7 });
    assert_eq!(passes(&fell, &mut gate(&mut flags, &empty)), Ok(false), "an empty cache: no entry");
    assert!(passes(&record(0xA, Data::None), &mut gate(&mut flags, &empty)).is_err(), "no builder makes one");
    let mut cache = EventCache::default();
    let mut e = Entry::new(EventId::new(7).expect("an id"));
    e.ends_at = 1_000;
    cache.entries.push(e);
    let mut g = Gate { events: (&cache, 980), ..gate(&mut flags, &cache) };
    assert_eq!(passes(&fell, &mut g), Ok(true));
    assert_eq!(
        passes(&record(9, Data::Joined { event: EventId::new(7).expect("an id"), unk_sprt: 0 }), &mut g),
        Ok(false),
        "9 needs more than 20 s"
    );
    g.events.1 = 979;
    assert_eq!(
        passes(&record(9, Data::Joined { event: EventId::new(7).expect("an id"), unk_sprt: 0 }), &mut g),
        Ok(true),
        "21 s: above 20 000 ms"
    );
    g.events.1 = 981;
    assert_eq!(passes(&fell, &mut g), Ok(false), "19 s: below 20 000 ms");
    g.events.1 = 980;
    assert_eq!(
        passes(&record(9, Data::Joined { event: EventId::new(8).expect("an id"), unk_sprt: 0 }), &mut g),
        Ok(false),
        "not cached"
    );
    assert_eq!(passes(&record(0xA, Data::LiveEvent { event: 0 }), &mut g), Ok(false), "no event 0 is cached");
    g.ground_done = false;
    assert_eq!(passes(&fell, &mut g), Ok(false), "the gate first");
}

#[test]
fn the_switch_per_type() {
    let none = EventCache::default();
    let explore = |drop| Executed::Screen { screen: screens::id::EXPLORE_DROP, drop };
    assert_eq!(switch(&record(3, Data::Drop { drop: 0x51, mode: 0 }), &none), explore(0x51));
    assert_eq!(switch(&record(2, Data::Drop { drop: 0x52, mode: 0 }), &none), explore(0x52));
    assert_eq!(switch(&record(3, Data::Drop { drop: 0x51, mode: 3 }), &none), Executed::Nothing, "no entry");
    assert_eq!(switch(&record(3, Data::Drop { drop: 0x51, mode: 1 }), &none), Executed::Nothing);
    assert_eq!(switch(&record(4, Data::None), &none), Executed::FeedOp);
    for kind in [6, 0xC, 0xD] {
        assert_eq!(switch(&record(kind, Data::None), &none), Executed::CloseFeed);
    }
    assert_eq!(switch(&record(0xF, Data::GeotagPlaced { drop: 0x53 }), &none), explore(0x53));
    let friend = Data::ExploreRecord { drop: 0x54, board_value: 5, value: 9 };
    assert_eq!(switch(&record(8, friend), &none), explore(0x54), "the friend's record: its DROP");
    assert_eq!(switch(&record(0x13, Data::None), &none), Executed::Nav("go_to_activity_feed_friends"));
    assert_eq!(switch(&record(0x15, Data::None), &none), Executed::Nav("go_to_activity_feed_badges"));
    for kind in [0, 1, 5, 7, 0xB, 0xE, 0x10, 0x11, 0x12, 0x14, 0x16, 0x17, 0x18, 0x100] {
        assert_eq!(switch(&record(kind, Data::None), &none), Executed::Nothing, "{kind:#x}");
    }
}

struct Front {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
    none: NoRiderNet,
}

impl Front {
    fn on(screen: u32) -> Self {
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        fe.screen = screen;
        let (values, loc) = (UiValues::new(), Localization::empty(Language::English));
        Front { fe, values, loc, nav: Vec::new(), none: NoRiderNet::default() }
    }

    fn call(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv)) {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        let (ridernet, live_events) = (&mut self.none, (&mut EventCache::default(), 0));
        f(
            &mut self.fe,
            &mut FeEnv {
                values,
                loc,
                nav_events,
                nav_idle: true,
                ridernet,
                live_events,
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        );
    }
}

#[test]
fn closing_the_feed_goes_to_the_main_menu() {
    let mut f = Front::on(screens::id::EXPLORE_DROP);
    f.call(close_feed);
    assert_eq!(f.nav.first().map(String::as_str), Some("close_activity_feed"));
    assert_eq!((f.fe.screen, f.nav.len()), (screens::id::MAIN_MENU, 2), "{:?}", f.nav);
    assert!(!f.fe.savemgr.listening(Listener::Flow) && f.fe.input_lock == 0, "no save");
}

#[test]
fn closing_the_feed_on_the_equipment_screen_saves_first() {
    let mut f = Front::on(screens::id::EQUIPMENT);
    f.call(close_feed);
    assert_eq!(f.nav, ["close_activity_feed"]);
    assert!(f.fe.savemgr.listening(Listener::Flow));
    assert_eq!((f.fe.input_lock, f.fe.screen), (1, screens::id::EQUIPMENT), "the FE manager's save locks the input");
    f.call(close_feed);
    assert_eq!(f.nav, ["close_activity_feed"], "the flow's map holds only the save's end");
    for _ in 0..600 {
        f.call(savemgr::update);
        if f.fe.savemgr.take_write().is_some() {
            f.fe.savemgr.written(true);
        }
        if f.fe.screen == screens::id::MAIN_MENU {
            break;
        }
    }
    assert_eq!((f.fe.screen, f.fe.input_lock), (screens::id::MAIN_MENU, 0), "{:#?}", f.fe.log);
    assert!(!f.fe.savemgr.listening(Listener::Flow), "the flow's table again");
    assert!(f.fe.log.iter().any(|l| l.contains("FEGlobeUiTransRequestMessage {2, 0}")));
}

#[test]
fn the_live_event_branches_post_the_generated_drop() {
    use crate::game::liveevents::drops::DropHandle;
    let mut cache = EventCache::default();
    for (event, key, word) in [(7, 0xD0D0, 0x51), (8, 0xE0E0, 0)] {
        let mut e = Entry::new(EventId::new(event).expect("an id"));
        e.drop = DropHandle { collection: key, run_time: true, word };
        cache.entries.push(e);
    }
    let global = |drop| Executed::Screen { screen: screens::id::GLOBAL_DROP, drop };
    assert_eq!(switch(&record(0xA, Data::LiveEvent { event: 7 }), &cache), global(0xD0D0));
    let joined = Data::Joined { event: EventId::new(7).expect("an id"), unk_sprt: 0 };
    assert_eq!(switch(&record(9, joined), &cache), global(0xD0D0));
    assert_eq!(switch(&record(3, Data::Drop { drop: 7, mode: 3 }), &cache), global(0xD0D0));
    assert_eq!(switch(&record(0xA, Data::LiveEvent { event: 8 }), &cache), Executed::Nothing, "word +0x10 is 0");
    assert_eq!(switch(&record(0xA, Data::LiveEvent { event: 99 }), &cache), Executed::Nothing, "the last entry's");
    cache.entries.swap(0, 1);
    assert_eq!(switch(&record(0xA, Data::LiveEvent { event: 99 }), &cache), global(0xD0D0), "the last entry's");
}

#[test]
fn executing_a_live_event_record_without_a_drop_posts_nothing() {
    let mut f = Front::on(screens::id::EXPLORE_DROP);
    f.fe.profile
        .drop_states
        .insert(crate::game::fe::menu::GROUND_TUTORIAL, ssx_assets::career::profile::DropState::Completed);
    let mut cache = EventCache::default();
    for (event, ends_at) in [(7, 1_000), (8, 900)] {
        let mut e = Entry::new(EventId::new(event).expect("an id"));
        e.ends_at = ends_at;
        cache.entries.push(e);
    }
    let (values, loc, nav_events) = (&mut f.values, &mut f.loc, &mut f.nav);
    let env = &mut FeEnv {
        values,
        loc,
        nav_events,
        nav_idle: true,
        ridernet: &mut f.none,
        live_events: (&mut cache, 950),
        geocache: &crate::game::geocache::GeoCache::new(0),
    };
    for event in [0, u32::MAX, 9, 8] {
        let r = record(0xA, Data::LiveEvent { event });
        assert_eq!(execute(&mut f.fe, env, &r), Executed::Refused, "0xA of {event}");
        if let Some(id) = EventId::new(event) {
            let r = record(9, Data::Joined { event: id, unk_sprt: 0 });
            assert_eq!(execute(&mut f.fe, env, &r), Executed::Refused, "9 of {event}");
        }
    }
    let ran = execute(&mut f.fe, env, &record(0xA, Data::LiveEvent { event: 7 }));
    assert_eq!(ran, Executed::Nothing);
    assert!(env.nav_events.is_empty() && f.fe.screen == screens::id::EXPLORE_DROP, "nothing posted");
    assert!(!f.fe.log.iter().any(|l| l.contains("0x8983A20F")), "{:#?}", f.fe.log);
}
