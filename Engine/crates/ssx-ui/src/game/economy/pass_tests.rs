use super::dime::Scan;
use super::pass::{COUNTDOWN, DISCONNECTED_TICKS, Event, Pass, Refresh, Rest, SCAN_CONTENT, STATE_CHANGED};
use super::{EVENT_CATALOGUE, EVENT_RESCAN, EVENT_STORE};

const SCAN: Event = Event { id: STATE_CHANGED, value: SCAN_CONTENT };
const CATALOGUE: Event = Event { id: EVENT_CATALOGUE, value: 0 };
const SIGNED_IN: Event = Event { id: EVENT_RESCAN, value: 0 };
const SIGNED_OUT: Event = Event { id: EVENT_RESCAN, value: 1 };
const STORE: Event = Event { id: EVENT_STORE, value: 1 };

fn listed(listed: bool) -> Scan {
    Scan { listed, ..Scan::default() }
}

fn ticks(p: &mut Pass, n: u32, signed_in: bool) -> Vec<Event> {
    (0..n).flat_map(|_| p.tick(&mut || listed(true), signed_in)).collect()
}

#[test]
fn a_load_posts_the_three_events_in_their_order() {
    let mut p = Pass::default();
    assert_eq!(p.load(&mut || Some(listed(true)), true), [SCAN, CATALOGUE, SIGNED_IN, STORE]);
    assert_eq!(p.rest, Rest::Ready);
    let mut p = Pass::default();
    assert_eq!(p.load(&mut || Some(listed(true)), false), [SCAN, CATALOGUE, SIGNED_OUT]);
    assert_eq!(p.rest, Rest::Disconnected { ticks: 0 });
    assert_eq!(
        Pass::default().load(&mut || Some(listed(false)), true),
        [SCAN, SIGNED_IN, STORE],
        "no 0xD14DE008 (0x82900DE8)"
    );
    let mut p = Pass::default();
    assert_eq!(p.load(&mut || None, true), []);
    assert_eq!(p.rest, Rest::Initial, "no catalogue reached DIME");
    let mut p = Pass::default();
    p.load(&mut || Some(listed(true)), false);
    assert_eq!(p.load(&mut || Some(listed(true)), false), [SCAN, CATALOGUE, SIGNED_OUT]);
}

#[test]
fn a_sign_out_passes_twice_and_ends_disconnected() {
    let mut p = Pass::default();
    p.observe(true, true);
    p.load(&mut || Some(listed(true)), true);
    assert_eq!(
        p.user_changed(&mut || listed(true), false),
        [SCAN, CATALOGUE, SIGNED_IN, STORE],
        "0xA: the byte still 1"
    );
    assert_eq!(p.countdown, COUNTDOWN);
    assert_eq!(ticks(&mut p, COUNTDOWN - 1, false), []);
    assert_eq!(ticks(&mut p, 1, false), [SCAN, CATALOGUE, SIGNED_OUT], "1 → 0: DISCONNECTED_EVENT (0x82906F2C)");
    assert_eq!((p.rest, p.countdown, p.live()), (Rest::Disconnected { ticks: 0 }, 0, Some(false)));
}

#[test]
fn a_sign_in_passes_once_and_the_countdown_stops() {
    let mut p = Pass::default();
    p.load(&mut || Some(listed(true)), false);
    assert_eq!(p.user_changed(&mut || listed(true), true), [SCAN, CATALOGUE, SIGNED_IN, STORE]);
    assert_eq!(p.rest, Rest::Ready);
    assert_eq!(ticks(&mut p, COUNTDOWN + 5, true), []);
    assert_eq!(p.countdown, 0);
    let mut p = Pass::default();
    p.observe(false, false);
    assert_eq!(p.user_changed(&mut || listed(true), false), [], "state 0 ignores message 4");
    assert_eq!(ticks(&mut p, COUNTDOWN, false), []);
    assert_eq!(p.countdown, COUNTDOWN, "0 → 0: re-armed");
    assert_eq!(ticks(&mut p, COUNTDOWN, true), [], "0 → 1 in state 0: RECONNECTED_EVENT ignored");
    assert_eq!((p.countdown, p.live()), (0, Some(true)));
    assert_eq!(p.load(&mut || Some(listed(true)), true), [SCAN, CATALOGUE, SIGNED_IN, STORE]);
}

#[test]
fn state_6_refreshes_after_100_ticks() {
    let mut p = Pass::default();
    p.load(&mut || Some(listed(true)), false);
    assert_eq!(ticks(&mut p, DISCONNECTED_TICKS, true), []);
    assert_eq!(p.rest, Rest::Disconnected { ticks: DISCONNECTED_TICKS });
    assert_eq!(ticks(&mut p, 1, true), [SCAN, CATALOGUE, SIGNED_IN, STORE]);
    assert_eq!(p.rest, Rest::Ready);
    let mut p = Pass::default();
    p.load(&mut || Some(listed(true)), false);
    assert_eq!(ticks(&mut p, DISCONNECTED_TICKS + 1, false), []);
    assert_eq!(p.rest, Rest::Disconnected { ticks: 0 }, "still 0: no message, the counter zeroed (0x829064D4)");
}

#[test]
fn the_first_sight_refreshes_and_a_connection_change_arms() {
    let mut p = Pass::default();
    p.observe(true, false);
    assert_eq!((p.live(), p.countdown), (Some(true), 0));
    p.observe(false, false);
    assert_eq!((p.live(), p.countdown), (Some(true), 0), "only the first sight refreshes");
    p.observe(false, true);
    assert_eq!(p.countdown, COUNTDOWN);
    let mut q = Pass::default();
    q.connection_changed();
    let mut left = Vec::new();
    for _ in 0..6 {
        q.update(&mut || listed(true), false);
        left.push(q.countdown);
    }
    let c = COUNTDOWN;
    assert_eq!(left, [c, c - 1, c - 2, c - 2, c - 3, c - 4]);
}

#[test]
fn the_loader_s_request_rescans_in_state_5() {
    let mut p = Pass::default();
    assert_eq!(p.refresh_request(), Refresh::Pending, "the constructor's 1 (0x829103EC)");
    assert_eq!(p.load(&mut || Some(listed(false)), true), [SCAN, SIGNED_IN, STORE]);
    assert_eq!(ticks(&mut p, 3, true), [], "the byte cleared: state 5's tests all fail");
    assert_eq!(p.refresh_request(), Refresh::Set);
    assert_eq!(p.refresh_request(), Refresh::Pending, "set already: slot +0x6C not called");
    assert_eq!(ticks(&mut p, 1, true), [SCAN, CATALOGUE, SIGNED_IN, STORE]);
    assert_eq!(p.rest, Rest::Ready);
    assert_eq!(ticks(&mut p, 3, true), []);
    assert_eq!(p.refresh_request(), Refresh::Set, "the pass cleared it");
}

#[test]
fn the_request_in_state_6_and_while_looping() {
    let mut p = Pass::default();
    p.load(&mut || Some(listed(false)), false);
    assert_eq!(p.refresh_request(), Refresh::Set);
    assert_eq!(ticks(&mut p, DISCONNECTED_TICKS, true), []);
    assert_eq!(ticks(&mut p, 1, true), [SCAN, CATALOGUE, SIGNED_IN, STORE], "the counter's refresh");
    assert_eq!(ticks(&mut p, 3, true), [], "that pass cleared the byte");
    let mut p = Pass::default();
    p.load(&mut || Some(listed(true)), true);
    p.load(&mut || Some(Scan { listed: true, loads: 1, looping: true }), true);
    assert_eq!(p.rest, Rest::Looping);
    assert_eq!(p.refresh_request(), Refresh::Kept);
    assert_eq!(ticks(&mut p, 3, true), []);
}
