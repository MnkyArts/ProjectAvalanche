use ssx_ridernet_proto::liveevents::{EventId, GetPresentationInformation, Presentation};
use ssx_ridernet_proto::testkit::Scripted;

use super::sponsored::{Kind, MAX_ENTRIES, Sponsored};
use crate::game::economy::mainmenu::Summary;
use crate::game::liveevents::cache::{Entry, EventCache, presentation};

const TEXT: &str = "SPONSORED EVENT";

fn id(n: u32) -> EventId {
    EventId::new(n).expect("an id")
}

fn cache(events: &[(u32, &str)]) -> EventCache {
    let mut cache = EventCache::default();
    let mut online = Scripted::new();
    for &(n, pres) in events {
        let mut e = Entry::new(id(n));
        e.presentation = pres.into();
        cache.entries.push(e);
        if pres != presentation::DEFAULT && cache.presentations.get(pres).is_none() {
            let answer =
                Presentation { id: pres.into(), icon: format!("{pres}.icon"), billboard: format!("{pres}.bb") };
            online.answer::<GetPresentationInformation>(&answer, 0).expect("scripted");
            cache.presentations.ask(&mut online, pres);
            assert!(cache.presentations.poll(&mut online, std::iter::empty()));
        }
    }
    cache.answered = true;
    cache
}

fn event(kind: Kind) -> Option<u32> {
    match kind {
        Kind::Event(e) => Some(e.get()),
        Kind::Offer(_) => None,
    }
}

fn kinds(s: &Sponsored) -> Vec<(u32, u64)> {
    let of = |k: Kind| match k {
        Kind::Event(e) => u64::from(e.get()),
        Kind::Offer(c) => u64::from(c) | 1 << 63,
    };
    s.entries().iter().map(|e| (e.id, of(e.kind))).collect()
}

fn events(s: &Sponsored) -> Vec<(u32, u32)> {
    s.entries().iter().filter_map(|e| Some((e.id, event(e.kind)?))).collect()
}

#[test]
fn the_cache_s_sponsored_events_are_listed_in_its_order() {
    let mut s = Sponsored::default();
    s.data_changed(&cache(&[(7, "red"), (3, presentation::DEFAULT), (5, "blue")]), TEXT);
    assert_eq!(events(&s), [(0, 7), (1, 5)]);
    let e = &s.entries()[1];
    assert_eq!((e.image.as_str(), e.description.as_str()), ("blue.bb", TEXT));
    assert!(s.take_dirty());
    assert!(!s.take_dirty(), "Q slot +0x10 clears it");
}

#[test]
fn an_element_stays_while_its_event_does_and_new_ones_take_the_next_id() {
    let mut s = Sponsored::default();
    s.data_changed(&cache(&[(7, "red"), (5, "blue")]), TEXT);
    s.take_dirty();
    s.data_changed(&cache(&[(7, "red"), (5, "blue")]), TEXT);
    assert!(!s.take_dirty(), "nothing left, nothing added");
    s.data_changed(&cache(&[(9, "green"), (5, "blue")]), TEXT);
    assert_eq!(events(&s), [(1, 5), (2, 9)]);
    assert!(s.take_dirty());
}

#[test]
fn an_unanswered_cache_empties_the_list() {
    let mut s = Sponsored::default();
    let mut c = cache(&[(7, "red")]);
    s.data_changed(&c, TEXT);
    s.take_dirty();
    c.answered = false;
    s.data_changed(&c, TEXT);
    assert!(s.entries().is_empty() && s.take_dirty());
}

#[test]
fn the_list_holds_25_and_the_counter_counts_the_refused() {
    let names: Vec<String> = (0..27).map(|i| format!("p{i}")).collect();
    let list: Vec<(u32, &str)> = (0..27u32).map(|i| (100 + i, names[i as usize].as_str())).collect();
    let mut s = Sponsored::default();
    s.data_changed(&cache(&list), TEXT);
    assert_eq!(s.entries().len(), MAX_ENTRIES);
    assert_eq!(s.entries().last().and_then(|e| Some((e.id, event(e.kind)?))), Some((24, 124)));
    s.data_changed(&cache(&list[1..]), TEXT);
    assert_eq!(s.entries().len(), MAX_ENTRIES);
    assert_eq!(s.entries().last().and_then(|e| Some((e.id, event(e.kind)?))), Some((27, 125)));
}

#[test]
fn an_unmapped_presentation_drops_the_element_and_ids_are_looked_up() {
    let mut c = cache(&[(7, "red"), (5, "blue")]);
    let mut e = Entry::new(id(8));
    e.presentation = "never_mapped".into();
    c.entries.push(e);
    let mut s = Sponsored::default();
    s.data_changed(&c, TEXT);
    assert_eq!(events(&s), [(0, 7), (1, 5)], "event 8's element was made and dropped");
    assert_eq!(s.find(1).and_then(|e| event(e.kind)), Some(5));
    assert!(s.find(2).is_none() && s.find(u32::MAX).is_none());
}

fn row(id: u32, text: &str, image: &str) -> Summary {
    Summary { id, text: text.into(), image: image.as_bytes().to_vec() }
}

#[test]
fn the_store_rows_are_made_again_after_the_events() {
    let mut s = Sponsored::default();
    s.data_changed(&cache(&[(7, "red")]), TEXT);
    s.take_dirty();
    s.offers(&[row(0x1001, "TXT_A", "dlc_japan.dds"), row(0x1005, "", "")], "");
    assert_eq!(kinds(&s), [(0, 7), (1, 0x1001 | 1 << 63), (2, 0x1005 | 1 << 63)]);
    let e = &s.entries()[1];
    assert_eq!((e.image.as_str(), e.description.as_str()), ("dlc_japan.dds", "TXT_A"));
    assert!(s.take_dirty());
    s.offers(&[row(0x1005, "", "x.dds")], "base/");
    assert_eq!(kinds(&s), [(0, 7), (3, 0x1005 | 1 << 63)], "the kind-1 elements all made again");
    assert_eq!(s.entries()[1].image, "base/x.dds");
    s.take_dirty();
    s.offers(&[], "");
    assert_eq!(kinds(&s), [(0, 7)]);
    assert!(s.take_dirty(), "set before the removal, with nothing to remove too");
    s.offers(&[], "");
    assert!(s.take_dirty());
}

#[test]
fn the_cache_s_walks_leave_the_store_rows() {
    let mut s = Sponsored::default();
    s.offers(&[row(0x1001, "TXT_A", "a.dds")], "");
    s.take_dirty();
    s.data_changed(&cache(&[(7, "red")]), TEXT);
    assert_eq!(kinds(&s), [(0, 0x1001 | 1 << 63), (1, 7)]);
    assert_eq!(s.entries()[0].description, "TXT_A");
    s.take_dirty();
    s.data_changed(&cache(&[]), TEXT);
    assert_eq!(kinds(&s), [(0, 0x1001 | 1 << 63)], "the event left; the row stays");
    assert_eq!(s.find(0).map(|e| e.kind), Some(Kind::Offer(0x1001)));
}

#[test]
fn the_cap_counts_both_kinds() {
    let names: Vec<String> = (0..24).map(|i| format!("p{i}")).collect();
    let list: Vec<(u32, &str)> = (0..24u32).map(|i| (100 + i, names[i as usize].as_str())).collect();
    let mut s = Sponsored::default();
    s.data_changed(&cache(&list), TEXT);
    s.offers(&[row(1, "", ""), row(2, "", ""), row(3, "", "")], "");
    assert_eq!(s.entries().len(), MAX_ENTRIES);
    assert_eq!(s.entries().last().map(|e| (e.id, e.kind)), Some((24, Kind::Offer(1))));
    s.offers(&[row(4, "", "")], "");
    assert_eq!(s.entries().last().map(|e| (e.id, e.kind)), Some((27, Kind::Offer(4))), "ids 25 and 26 were refused");
}
