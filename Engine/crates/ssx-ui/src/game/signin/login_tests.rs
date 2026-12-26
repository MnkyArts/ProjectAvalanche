use ssx_ridernet_proto::authentication::Logout;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{Empty, Endpoint};

use super::login::{self, AccountPopup, ConnectJob, Controller, Ctx, EntitlementJob, Event, Hub, Start, refusal};
use super::online::{ERR_NETWORK_INIT, OnlineManager, StateChanged, StateQueue, Transition, hub, mapped};
use crate::game::ridernet::Link;

fn t(old: u32, new: u32, error: u32) -> Transition {
    Transition { old, new, error }
}

#[test]
fn the_mapping_gives_1_to_6_for_6_to_11() {
    let got: Vec<i32> = (0..13).map(mapped).collect();
    assert_eq!(got, [0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 0]);
}

#[test]
fn the_ring_keeps_ten_and_drops_the_oldest() {
    let mut q = StateQueue::default();
    for n in 0..11 {
        q.push(t(n, n + 1, 0));
    }
    assert_eq!(q.len(), 10, "the eleventh dropped the oldest (0x828A7E78)");
    let posted = q.drain();
    assert_eq!(posted.first().map(|m| (m.previous, m.new)), Some((mapped(1), mapped(2))));
    assert_eq!(posted.last().map(|m| (m.previous, m.new)), Some((mapped(10), mapped(11))));
    assert!(q.is_empty());
    q.push(t(9, 3, ERR_NETWORK_INIT));
    let m = q.drain();
    assert_eq!(m, [StateChanged { new: 0, previous: 4, error_flag: true, error: ERR_NETWORK_INIT }]);
}

#[test]
fn the_hub_starts_initialized_and_posts_nothing_at_boot() {
    let mut m = OnlineManager::default();
    assert_eq!((m.hub(), m.state()), (hub::INITIALIZED, 0));
    assert!(m.post().is_empty(), "no change before the logger listens (0x82FA6D54)");
    assert!(m.set_hub(3, 0).is_none(), "the setter ignores the same state (0x82BF4470)");
}

#[test]
fn the_post_keeps_the_last_state_and_asks_the_resets() {
    let mut m = OnlineManager::default();
    let changes = m.pump(Link::Connected);
    assert_eq!(changes.iter().map(|t| t.new).collect::<Vec<_>>(), [6, 7, 8, 9]);
    assert_eq!(m.state(), 0, "+0x6B0 moves only at the next update's post");
    let posted = m.post();
    let words: Vec<(i32, i32, bool)> = posted.iter().map(|(p, r)| (p.previous, p.new, r.reset_config)).collect();
    assert_eq!(words, [(0, 1, true), (1, 2, true), (2, 3, true), (3, 4, false)]);
    assert_eq!(posted.iter().filter(|(_, r)| r.crossed_2).count(), 1, "0 → 1 → 2 crosses 2 once");
    assert_eq!(m.state(), 4);
    let fall = m.pump(Link::Unreachable);
    assert_eq!(fall, [t(9, 3, ERR_NETWORK_INIT)]);
    let posted = m.post();
    assert_eq!(posted.len(), 1);
    assert!(posted[0].1.reset_config && posted[0].1.crossed_2 && posted[0].0.error_flag);
    assert_eq!(m.state(), 0);
}

#[test]
fn the_pump_falls_through_9_from_a_login() {
    let mut m = OnlineManager::default();
    m.pump(Link::Connected);
    m.set_hub(hub::AUTHENTICATED, 0);
    assert_eq!(m.pump(Link::Connecting), [], "a check under way keeps a connection");
    assert_eq!(m.pump(Link::SignedOut), [t(11, 9, 0), t(9, 3, ERR_NETWORK_INIT)]);
}

#[test]
fn the_online_state_check_is_the_service_at_9_or_more() {
    let mut h = Hub::default();
    assert!(!h.manager.service_connected(), "INITIALIZED from the service's constructor (0x82C5C2D4)");
    h.pump(Link::Connecting);
    assert_eq!(h.state(), hub::CONNECT_TRANSITION);
    assert!(!h.manager.service_connected());
    h.pump(Link::Connected);
    assert!(h.manager.service_connected(), "CONNECTED (0x82C59D90, 0x82C5AAE4)");
    assert_eq!(h.manager.state(), 0, "+0x6B0 is still the constructor's 0");
    for state in [hub::AUTHENTICATE_TRANSITION, hub::AUTHENTICATED, hub::AUTHENTICATE_TRANSITION, hub::CONNECTED] {
        h.set(state, 0);
        assert!(h.manager.service_connected(), "user 0's own {state}");
    }
    h.pump(Link::Unreachable);
    assert_eq!(h.state(), hub::INITIALIZED);
    assert!(!h.manager.service_connected());
}

#[test]
fn every_op_clears_the_gate_and_a_logout_or_a_fall_sets_it() {
    let mut hub = Hub::default();
    assert!(hub.component.gate(), "1 from the constructor (0x82C505C4, 0x82C4F76C)");
    hub.component.slot_b0(false);
    assert!(!hub.component.gate());
    hub.pump(Link::Connected);
    hub.set(hub::AUTHENTICATED, 0);
    hub.set(hub::AUTHENTICATE_TRANSITION, 0);
    assert!(!hub.component.gate(), "11 → 10 is no fall below 9");
    hub.pump(Link::Unreachable);
    assert!(hub.component.gate(), "the fall below 9 resets the login data (0x82C4ADC0 → 0x82C55F00)");
    hub.component.slot_b0(false);
    let mut online = Scripted::new();
    hub.component.send_logout(&mut online, false);
    assert!(!hub.component.gate());
    assert_eq!(hub.component.poll_logouts(&mut online), 1, "a logout not written completes with 0x80060000");
    assert!(hub.component.gate(), "every completed logout sets the gate (0x82C4BD50)");
    assert_eq!(hub.component.logouts_sent, 0);
    assert!(online.sent().is_empty());
}

#[test]
fn the_sender_checks_the_privilege_only_while_the_gate_is_set() {
    let mut hub = Hub::default();
    assert_eq!(hub.component.login(hub::INITIALIZED, true), login::Login::Refused(refusal::USER_STATE));
    assert_eq!(hub.component.login(hub::CONNECTED, false), login::Login::Refused(refusal::PRIVILEGE));
    hub.component.slot_b0(false);
    assert_eq!(hub.component.login(hub::CONNECTED, false), login::Login::Sending);
    let published = hub.component.take_published();
    assert_eq!(published, [Event::Refusal(refusal::USER_STATE), Event::Refusal(refusal::PRIVILEGE)]);
}

#[test]
fn a_second_logout_cancels_the_first_and_each_is_answered() {
    let mut hub = Hub::default();
    let mut online = Scripted::new();
    online.answer::<Logout>(&Empty::default(), 3).expect("scripted");
    online.answer::<Logout>(&Empty::default(), 0).expect("scripted");
    hub.component.send_logout(&mut online, true);
    hub.component.cancel_logouts(&mut online);
    hub.component.send_logout(&mut online, true);
    let paths: Vec<&str> = online.sent().iter().map(|s| s.path).collect();
    assert_eq!(paths, [Logout::PATH, Logout::PATH]);
    assert_eq!(online.in_flight(), 1, "the first cancelled (0x82BF15D0)");
    hub.component.slot_b0(false);
    assert_eq!(hub.component.poll_logouts(&mut online), 1, "only the second's completion runs");
    assert!(hub.component.gate());
}

#[test]
fn the_connect_job_connects_below_8_waits_at_8_and_fetches_above() {
    assert_eq!(ConnectJob::start(hub::INITIALIZED).1, Start::Connect);
    assert_eq!(ConnectJob::start(hub::CONNECT_TRANSITION).1, Start::Wait);
    assert_eq!(ConnectJob::start(hub::AUTHENTICATED).1, Start::Fetch);
    let (mut job, _) = ConnectJob::start(hub::INITIALIZED);
    job.notify(t(8, 9, 0));
    assert_eq!(job.end(), Some(0));
    let (mut job, _) = ConnectJob::start(hub::INITIALIZED);
    job.notify(t(8, 3, ERR_NETWORK_INIT));
    assert_eq!(job.end(), Some(1), "the network-init timeout's reason (0x828A8E38)");
    let (mut job, _) = ConnectJob::start(hub::INITIALIZED);
    job.notify(t(8, 3, 0x8001_0000));
    assert_eq!(job.end(), Some(2));
    let (mut job, _) = ConnectJob::start(hub::CONNECTED);
    job.poll(Link::Connecting);
    assert_eq!(job.end(), None);
    job.poll(Link::Connected);
    assert_eq!(job.end(), Some(0), "the answer's status 0 (0x828A8B80)");
}

struct World {
    hub: Hub,
    online: Scripted,
    link: Link,
    known: bool,
    not_answered: bool,
    suspended: bool,
    port_popup: bool,
    privilege: bool,
}

impl World {
    fn new(link: Link) -> Self {
        let mut w = World {
            hub: Hub::default(),
            online: Scripted::new(),
            link,
            known: true,
            not_answered: false,
            suspended: false,
            port_popup: false,
            privilege: true,
        };
        w.hub.pump(link);
        w.hub.manager.post();
        w
    }

    fn frame<T>(&mut self, step: impl FnOnce(&mut Ctx<'_>, &[Event]) -> T) -> T {
        self.hub.manager.post();
        let events = self.hub.component.take_published();
        self.hub.component.poll_logouts(&mut self.online);
        self.hub.pump(self.link);
        let mut cx = Ctx {
            online: &mut self.online,
            hub: &mut self.hub,
            link: self.link,
            account_known: self.known,
            account_not_answered: self.not_answered,
            account_suspended: self.suspended,
            port_popup: self.port_popup,
            privilege: self.privilege,
        };
        step(&mut cx, &events)
    }

    fn logouts(&self) -> usize {
        self.online.sent().iter().filter(|s| s.path == Logout::PATH).count()
    }
}

fn until_end(frames: usize, mut step: impl FnMut() -> Option<u32>) -> Vec<Option<u32>> {
    let mut ended = false;
    (0..frames)
        .map(|_| {
            if ended {
                return None;
            }
            let end = step();
            ended = end.is_some();
            end
        })
        .collect()
}

fn run_controller(w: &mut World, frames: usize) -> Vec<Option<u32>> {
    let mut c = Controller::default();
    until_end(frames, || w.frame(|cx, ev| c.update(cx, ev)))
}

#[test]
fn the_controller_logs_in_and_ends_with_status_0() {
    let mut w = World::new(Link::Connected);
    let ends = run_controller(&mut w, 3);
    assert_eq!(ends, [None, Some(0), None], "the login sent, then the account known: AUTHENTICATED");
    assert_eq!(w.hub.state(), hub::AUTHENTICATED);
    assert_eq!(w.logouts(), 0);
}

#[test]
fn below_connected_the_controller_ends_with_3_and_one_logout() {
    let mut w = World::new(Link::Unreachable);
    let ends = run_controller(&mut w, 3);
    assert_eq!(ends, [None, None, Some(3)], "state 0 → 0xC → 0xD (0x8252CDD0, 0x8252EDC0)");
    assert_eq!(w.logouts(), 0, "the connection is down: the logout is not written");
    assert!(w.hub.component.logout_waiting(), "its job completes at the next tick");
}

#[test]
fn a_failed_login_waits_in_state_9_then_exits_with_two_logouts() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    w.not_answered = true;
    let ends = run_controller(&mut w, 20);
    let end = ends.iter().position(Option::is_some);
    assert_eq!((end, ends.iter().flatten().next()), (Some(15), Some(&1)), "{ends:?}");
    assert_eq!(w.logouts(), 2, "at the exit (0x8252CFE0) and in state 0xD (0x8252EE24)");
    assert_eq!(w.hub.state(), hub::CONNECTED, "the failed login leaves the user connected");
}

#[test]
fn a_refusal_of_kind_5_exits_at_once() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    let mut c = Controller::default();
    assert_eq!(w.frame(|cx, ev| c.update(cx, ev)), None, "the login sent");
    w.hub.component.publish_event(Event::Refusal(0x800B_0000));
    let ends = until_end(5, || w.frame(|cx, ev| c.update(cx, ev)));
    assert_eq!(ends, [None, None, Some(5), None, None], "the exit, 0xC, 0xD");
    assert_eq!(w.logouts(), 2);
}

#[test]
fn a_suspended_account_is_refused_with_auth_err_banned() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    w.suspended = true;
    let mut c = Controller::default();
    let mut seen = Vec::new();
    let ends = until_end(6, || {
        w.frame(|cx, ev| {
            seen.extend_from_slice(ev);
            c.update(cx, ev)
        })
    });
    assert_eq!(seen, [Event::Refusal(refusal::AUTH_BANNED)]);
    assert_eq!(login::selector_kind(refusal::AUTH_BANNED), 4);
    assert_eq!(ends, [None, None, None, None, Some(4), None], "{ends:?}");
    assert_eq!(w.logouts(), 2);
    assert_eq!(w.hub.state(), hub::CONNECTED, "the refused login leaves the user connected");
    assert_eq!(w.hub.component.account_popup, AccountPopup::None, "no popup without the port's layer");
}

#[test]
fn a_suspension_waits_for_the_port_popup_then_exits() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    w.suspended = true;
    w.port_popup = true;
    let mut c = Controller::default();
    let mut step = |w: &mut World| w.frame(|cx, ev| c.update(cx, ev));
    for frame in 0..3 {
        assert_eq!(step(&mut w), None, "frame {frame}");
    }
    assert_eq!(w.hub.component.account_popup, AccountPopup::Wanted, "asked of the port's layer");
    w.hub.component.account_popup = AccountPopup::Up;
    for frame in 0..5 {
        assert_eq!(step(&mut w), None, "the popup up: state 10 (frame {frame})");
    }
    assert_eq!(w.logouts(), 0, "no exit before the OK");
    w.hub.component.account_popup = AccountPopup::Closed;
    let ends: Vec<_> = (0..3).map(|_| step(&mut w)).collect();
    assert_eq!(ends, [None, None, Some(4)], "the exit, 0xC, 0xD");
    assert_eq!(w.logouts(), 2);
    assert_eq!(w.hub.component.account_popup, AccountPopup::None);
}

#[test]
fn a_suspension_without_the_session_asks_no_popup() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    w.suspended = true;
    w.port_popup = true;
    let mut c = Controller::default();
    assert_eq!(w.frame(|cx, ev| c.update(cx, ev)), None, "the login sent");
    assert_eq!(w.frame(|cx, ev| c.update(cx, ev)), None, "the refusal published");
    w.link = Link::SignedOut;
    let ends = until_end(5, || w.frame(|cx, ev| c.update(cx, ev)));
    assert_eq!(ends, [None, None, Some(2), None, None], "{ends:?}");
    assert_eq!(w.hub.component.account_popup, AccountPopup::None);
}

#[test]
fn a_refusal_without_the_session_ends_with_2_and_no_exit() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    let mut c = Controller::default();
    assert_eq!(w.frame(|cx, ev| c.update(cx, ev)), None, "the login sent");
    w.link = Link::SignedOut;
    let ends = until_end(5, || w.frame(|cx, ev| c.update(cx, ev)));
    assert_eq!(ends, [None, None, None, Some(2), None], "{ends:?}");
    assert_eq!(w.logouts(), 0, "0xD's logout not written: the connection is down");
}

#[test]
fn a_privilege_refusal_clears_the_gate_and_logs_in_again() {
    let mut w = World::new(Link::Connected);
    w.privilege = false;
    let ends = run_controller(&mut w, 3);
    assert_eq!(ends, [None, Some(0), None], "refused, then the login again without the check (0x82532A58)");
    assert!(!w.hub.component.gate(), "slot +0xB0 with 0");
    assert_eq!(w.hub.state(), hub::AUTHENTICATED);
    assert_eq!(w.logouts(), 0);
}

#[test]
fn the_entitlement_job_connects_below_4_then_logs_in() {
    let mut w = World::new(Link::Unreachable);
    let mut job = EntitlementJob::default();
    let (end, asks) = w.frame(|cx, ev| job.update(cx, ev));
    assert_eq!((end, asks.connect), (None, true), "state 0 below 4: the connect job (0x828A947C)");
    w.link = Link::Connecting;
    let mut n = 0;
    let ends = until_end(6, || {
        n += 1;
        if n == 2 {
            w.link = Link::Connected;
        }
        w.frame(|cx, ev| job.update(cx, ev).0)
    });
    assert_eq!(ends.iter().flatten().collect::<Vec<_>>(), [&0], "{ends:?}");
    assert_eq!(w.hub.state(), hub::AUTHENTICATED);
    assert_eq!(w.logouts(), 0);
}

#[test]
fn a_privilege_refusal_ends_the_entitlement_job_with_1_and_one_logout() {
    let mut w = World::new(Link::Connected);
    w.privilege = false;
    let mut job = EntitlementJob::default();
    let ends = until_end(3, || w.frame(|cx, ev| job.update(cx, ev).0));
    assert_eq!(ends, [None, Some(1), None]);
    assert_eq!(w.logouts(), 1, "state 4 for a non-zero result (0x828A9350)");
}

#[test]
fn a_lost_connection_ends_the_entitlement_job_with_2() {
    let mut w = World::new(Link::Connected);
    w.known = false;
    let mut job = EntitlementJob::default();
    assert_eq!(w.frame(|cx, ev| job.update(cx, ev).0), None);
    w.link = Link::Unreachable;
    assert_eq!(
        w.frame(|cx, ev| job.update(cx, ev).0),
        Some(2),
        "the pump's fall: the notify's 0x800D0000 (0x828A9138)"
    );
    assert_eq!(w.logouts(), 0, "not written while down");
}
