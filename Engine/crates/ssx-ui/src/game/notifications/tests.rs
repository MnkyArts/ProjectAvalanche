use std::time::{Duration, Instant};

use ssx_ridernet_proto::activityfeed::{PeekWhileOut, WhileOut};
use ssx_ridernet_proto::gamereporting::ResultNotification;
use ssx_ridernet_proto::liveevents::EventId;
use ssx_ridernet_proto::notifications::{
    EventRef, Frame, Notification, PATH, Poll, PollAnswer, PollRequest, Pushed, Queued,
};
use ssx_ridernet_proto::online::{self, Status};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::{Empty, OnlineError};

use super::{Lane, MAX_HELD, Notifications, Poller};

fn result(error: i32) -> Notification {
    Notification::ReportResult(ResultNotification { error })
}

fn answer(items: &[(u64, Notification)], next_poll_ms: u32) -> PollAnswer {
    on(5, items, next_poll_ms)
}

fn on(connection: u64, items: &[(u64, Notification)], next_poll_ms: u32) -> PollAnswer {
    let items = items.iter().map(|(seq, n)| Queued { seq: *seq, notification: n.clone() }).collect();
    PollAnswer { items, next_poll_ms, connection }
}

fn request(online: &Scripted, n: usize) -> PollRequest {
    online.sent_request::<Poll>(n).expect("sent").expect("read")
}

fn ack(online: &Scripted, n: usize) -> u64 {
    request(online, n).ack
}

#[test]
fn a_lane_has_one_subscription_the_last_and_nobodys_lane_is_dropped() {
    let notifications = Notifications::default();
    assert!(!notifications.dispatch(result(0)), "nobody holds GameReporting 114");
    let mut first = notifications.subscribe(Lane::REPORT_RESULT);
    assert!(notifications.dispatch(result(1)));
    assert_eq!(first.take(), Some(result(1)));
    assert_eq!(first.take(), None);
    let mut second = notifications.subscribe(Lane::REPORT_RESULT);
    assert!(notifications.dispatch(result(2)));
    assert!(!first.holds() && second.holds());
    assert_eq!(first.take(), None);
    drop(first);
    assert_eq!(second.take(), Some(result(2)), "the old one's drop leaves the new one's lane");
    drop(second);
    assert!(!notifications.dispatch(result(3)), "given up (0x82C22D48)");
    let mut lists = notifications.subscribe(Lane::LIST_MEMBERS_UPDATED);
    assert!(!notifications.dispatch(result(4)));
    assert_eq!(lists.take(), None);
}

#[test]
fn subscriptions_of_several_lanes_name_the_order_their_notifications_came_in() {
    let notifications = Notifications::default();
    let mut results = notifications.subscribe(Lane::REPORT_RESULT);
    let mut calls = notifications.subscribe(Lane { component: ssx_ridernet_proto::Component::LiveEvents, id: 202 });
    let call = |n: u32| Notification::EventLastCall(EventRef { event: EventId::new(n).expect("an event") });
    assert_eq!((results.next_arrival(), calls.next_arrival()), (None, None), "nothing held");
    assert!(!notifications.dispatch(Notification::EventOver(ssx_ridernet_proto::notifications::EventBrackets {
        event: EventId::new(1).expect("an event"),
        brackets: Vec::new(),
    })));
    for n in [result(1), call(1), call(2), result(2)] {
        assert!(notifications.dispatch(n));
    }
    let mut order = Vec::new();
    while let Some(first) = [&results, &calls].iter().filter_map(|s| s.next_arrival()).min() {
        let from = if results.next_arrival() == Some(first) { &mut results } else { &mut calls };
        order.extend(from.take());
    }
    assert_eq!(order, [result(1), call(1), call(2), result(2)], "in the order they came, a dropped one not counted");
    let mut again = notifications.subscribe(Lane::REPORT_RESULT);
    assert!(notifications.dispatch(result(3)));
    assert_eq!(results.next_arrival(), None, "the lane is another's");
    assert!(again.next_arrival().is_some());
    assert_eq!(again.take(), Some(result(3)));
}

#[test]
fn a_subscription_holds_at_most_max_held_the_oldest_dropped() {
    let notifications = Notifications::default();
    let mut held = notifications.subscribe(Lane::REPORT_RESULT);
    for n in 0..=MAX_HELD as i32 {
        assert!(notifications.dispatch(result(n)));
    }
    assert_eq!(held.take(), Some(result(1)), "the first of {} dropped", MAX_HELD + 1);
    assert_eq!(std::iter::from_fn(|| held.take()).count(), MAX_HELD - 1);
}

#[test]
fn the_poll_goes_when_connected_hands_each_notification_once_and_waits_as_asked() {
    let notifications = Notifications::default();
    let mut held = notifications.subscribe(Lane::REPORT_RESULT);
    let mut online = Scripted::new();
    let mut poller = Poller::default();
    let t0 = Instant::now();
    assert_eq!(poller.update(&mut online, false, t0, &notifications), None);
    assert_eq!(online.sent().len(), 0, "no poll while not connected");
    let event = EventRef { event: EventId::new(7).expect("an event") };
    online
        .answer::<Poll>(&answer(&[(3, result(0)), (9, Notification::EventLastCall(event))], 30_000), 0)
        .expect("scripted");
    assert_eq!(poller.update(&mut online, true, t0, &notifications), None);
    assert_eq!((online.sent().len(), ack(&online, 0)), (1, 0), "at once on connecting");
    assert_eq!(poller.update(&mut online, true, t0, &notifications), None);
    assert_eq!(held.take(), Some(result(0)));
    assert_eq!(held.take(), None, "the last call had no subscription");
    assert_eq!(poller.taken(), 9);
    poller.update(&mut online, true, t0 + Duration::from_millis(29_999), &notifications);
    assert_eq!(online.sent().len(), 1);
    online.answer::<Poll>(&answer(&[(9, result(5)), (10, result(6))], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, t0 + Duration::from_secs(30), &notifications);
    assert_eq!((online.sent().len(), ack(&online, 1)), (2, 9));
    let t1 = t0 + Duration::from_secs(30);
    assert!(matches!(poller.update(&mut online, true, t1, &notifications), Some(OnlineError::InvalidAnswer(_))));
    assert_eq!((held.take(), poller.taken(), poller.failures()), (None, 9, 1));
}

#[test]
fn a_feature_asks_for_a_poll_and_a_failed_poll_waits_doubling() {
    let notifications = Notifications::default();
    let held = notifications.subscribe(Lane::REPORT_RESULT);
    let mut online = Scripted::new();
    let mut poller = Poller::default();
    let t0 = Instant::now();
    online.answer::<Poll>(&answer(&[], 300_000), 1).expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    held.poll_soon();
    online.answer::<Poll>(&answer(&[], 300_000), 0).expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!(online.sent().len(), 1);
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!(online.sent().len(), 2, "polled again in the update that took the answer");
    poller.update(&mut online, true, t0, &notifications);
    poller.update(&mut online, true, t0 + Duration::from_secs(299), &notifications);
    assert_eq!(online.sent().len(), 2, "then the 5 min the service asked for");
    let mut now = t0 + Duration::from_secs(300);
    for (n, wait) in [(3, 1_000), (4, 2_000), (5, 4_000)] {
        online.fail(PATH, OnlineError::Offline, 0);
        assert_eq!(poller.update(&mut online, true, now, &notifications), None);
        assert_eq!(poller.update(&mut online, true, now, &notifications), Some(OnlineError::Offline));
        poller.update(&mut online, true, now + Duration::from_millis(wait - 1), &notifications);
        assert_eq!(online.sent().len(), n, "within the wait after failure {}", n - 2);
        now += Duration::from_millis(wait);
    }
    online.fail(PATH, OnlineError::Offline, 0);
    poller.update(&mut online, true, now, &notifications);
    poller.update(&mut online, true, now, &notifications);
    assert_eq!((online.sent().len(), poller.failures()), (6, 4));
    poller.update(&mut online, false, now + Duration::from_secs(1), &notifications);
    assert_eq!(online.sent().len(), 6);
    online.answer::<Poll>(&answer(&[], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, now + Duration::from_secs(2), &notifications);
    assert_eq!(online.sent().len(), 7);
    poller.update(&mut online, true, now + Duration::from_secs(2), &notifications);
    assert_eq!(poller.failures(), 0);
    poller.update(&mut online, true, now + Duration::from_secs(3), &notifications);
    assert_eq!(online.in_flight(), 1);
    poller.restart(&mut online);
    assert_eq!((poller.taken(), online.in_flight()), (0, 0));
}

#[test]
fn each_poll_names_the_connection_the_last_answer_named_and_a_new_link_starts_a_new_one() {
    let notifications = Notifications::default();
    let mut online = Scripted::new();
    let mut poller = Poller::default();
    let t0 = Instant::now();
    let connection = |online: &Scripted, n: usize| request(online, n).connection;
    online.answer::<Poll>(&on(5, &[(2, result(0))], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!(connection(&online, 0), 0, "a sign-in's first poll asks for a new connection");
    online.answer::<Poll>(&on(8, &[], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, t0 + Duration::from_secs(1), &notifications);
    assert_eq!((request(&online, 1).ack, connection(&online, 1)), (2, 5));
    poller.update(&mut online, true, t0 + Duration::from_secs(1), &notifications);
    online.answer::<Poll>(&on(8, &[], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, t0 + Duration::from_secs(2), &notifications);
    assert_eq!(connection(&online, 2), 8);
    poller.update(&mut online, true, t0 + Duration::from_secs(2), &notifications);
    poller.update(&mut online, false, t0 + Duration::from_secs(3), &notifications);
    online.answer::<Poll>(&on(9, &[], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, t0 + Duration::from_secs(4), &notifications);
    assert_eq!((request(&online, 3).ack, connection(&online, 3)), (2, 0));
    poller.update(&mut online, true, t0 + Duration::from_secs(4), &notifications);
    poller.restart(&mut online);
    poller.update(&mut online, true, t0 + Duration::from_secs(5), &notifications);
    assert_eq!((request(&online, 4).ack, connection(&online, 4)), (0, 0));
}

#[test]
fn what_was_pushed_with_an_answer_reaches_the_dispatcher_before_the_answer_and_commands_name_the_connection() {
    let notifications = Notifications::default();
    let mut held = notifications.subscribe(Lane::REPORT_RESULT);
    let mut online = Scripted::new();
    let mut poller = Poller::default();
    let t0 = Instant::now();
    let queued = |seq: u64, error: i32| Queued { seq, notification: result(error) };
    poller.update(&mut online, false, t0, &notifications);
    assert_eq!(online.frame(), Frame::default(), "no connection: commands name none");
    online.answer::<Poll>(&on(5, &[(2, result(0))], 30_000), 0).expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!(held.take(), Some(result(0)));
    assert_eq!(online.frame(), Frame { connection: 5, ack: 2 });
    let pushed = Pushed { items: vec![queued(2, 0), queued(4, 1), queued(6, 2)] };
    online.answer_pushed::<PeekWhileOut>(&WhileOut::default(), &pushed, 0).expect("scripted");
    let peek = online::send::<PeekWhileOut>(&mut online, &Empty {}).expect("sent");
    assert_eq!(online.sent()[1].frame, Frame { connection: 5, ack: 2 });
    assert!(matches!(peek.poll(&mut online), Status::Pending), "not before the frame took its part");
    assert_eq!(poller.update(&mut online, true, t0 + Duration::from_secs(1), &notifications), None);
    assert_eq!((held.take(), held.take(), held.take()), (Some(result(1)), Some(result(2)), None));
    assert!(matches!(peek.poll(&mut online), Status::Ready(Ok(_))));
    assert_eq!((poller.taken(), online.frame()), (6, Frame { connection: 5, ack: 6 }));
    online.answer::<Poll>(&on(5, &[(7, result(3))], 1_000), 0).expect("scripted");
    poller.update(&mut online, true, t0 + Duration::from_secs(30), &notifications);
    assert_eq!(ack(&online, 2), 6);
    poller.update(&mut online, true, t0 + Duration::from_secs(30), &notifications);
    assert_eq!((held.take(), held.take()), (Some(result(3)), None));
    let t1 = t0 + Duration::from_secs(31);
    online.answer::<Poll>(&on(5, &[(8, result(4)), (9, result(5))], 1_000), 2).expect("scripted");
    poller.update(&mut online, true, t1, &notifications);
    let pushed = Pushed { items: vec![queued(8, 4)] };
    online.answer_pushed::<PeekWhileOut>(&WhileOut::default(), &pushed, 0).expect("scripted");
    let peek = online::send::<PeekWhileOut>(&mut online, &Empty {}).expect("sent");
    for _ in 0..3 {
        assert_eq!(poller.update(&mut online, true, t1, &notifications), None);
    }
    assert_eq!((held.take(), held.take(), held.take()), (Some(result(4)), Some(result(5)), None));
    assert!(matches!(peek.poll(&mut online), Status::Ready(Ok(_))));
    let bad = b"{\"items\":[{\"seq\":10}]}".to_vec();
    online.answer_raw_pushed::<PeekWhileOut>(&WhileOut::default(), bad, 0).expect("scripted");
    let peek = online::send::<PeekWhileOut>(&mut online, &Empty {}).expect("sent");
    assert!(matches!(poller.update(&mut online, true, t1, &notifications), Some(OnlineError::InvalidAnswer(_))));
    assert_eq!((held.take(), poller.taken(), poller.failures()), (None, 9, 1));
    assert!(matches!(peek.poll(&mut online), Status::Ready(Ok(_))));
    poller.update(&mut online, false, t1, &notifications);
    assert_eq!(online.frame(), Frame { connection: 0, ack: 9 });
    poller.restart(&mut online);
    assert_eq!(online.frame(), Frame::default());
}

#[test]
fn a_held_poller_asks_the_service_to_hold_and_goes_again_at_once_but_not_sooner_than_a_second_after_an_empty_one() {
    use ssx_ridernet_proto::notifications::{MAX_WAIT_MS, MIN_NEXT_POLL_MS};
    let notifications = Notifications::default();
    let mut held = notifications.subscribe(Lane::REPORT_RESULT);
    let mut online = Scripted::new();
    let mut plain = Poller::default();
    let t0 = Instant::now();
    plain.update(&mut online, true, t0, &notifications);
    assert_eq!(request(&online, 0).wait_ms, 0, "a poller of the commands' lane asks for no hold");
    let mut online = Scripted::new();
    let mut poller = Poller::held();
    online.answer::<Poll>(&answer(&[(1, result(1))], 0), 0).expect("scripted");
    online.answer::<Poll>(&answer(&[], 0), 0).expect("scripted");
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!((request(&online, 0).wait_ms, request(&online, 0).ack), (MAX_WAIT_MS, 0));
    poller.update(&mut online, true, t0, &notifications);
    assert_eq!((held.take(), online.sent().len()), (Some(result(1)), 2));
    assert_eq!((request(&online, 1).wait_ms, request(&online, 1).ack), (MAX_WAIT_MS, 1));
    poller.update(&mut online, true, t0 + Duration::from_millis(100), &notifications);
    assert_eq!(online.sent().len(), 2, "taken, the next not yet due");
    let second = t0 + Duration::from_millis(MIN_NEXT_POLL_MS.into());
    poller.update(&mut online, true, second - Duration::from_millis(1), &notifications);
    assert_eq!(online.sent().len(), 2);
    online.answer::<Poll>(&answer(&[], 0), 0).expect("scripted");
    poller.update(&mut online, true, second, &notifications);
    assert_eq!(online.sent().len(), 3, "a second after the one before");
    online.answer::<Poll>(&answer(&[], 30_000), 0).expect("scripted");
    let t2 = second + Duration::from_millis(MAX_WAIT_MS.into());
    poller.update(&mut online, true, t2, &notifications);
    assert_eq!(online.sent().len(), 4);
    poller.update(&mut online, true, t2, &notifications);
    poller.update(&mut online, true, t2 + Duration::from_millis(29_999), &notifications);
    assert_eq!(online.sent().len(), 4);
    poller.update(&mut online, true, t2 + Duration::from_secs(30), &notifications);
    assert_eq!((online.sent().len(), request(&online, 4).wait_ms), (5, MAX_WAIT_MS));
    poller.restart(&mut online);
    poller.update(&mut online, true, t2 + Duration::from_secs(30), &notifications);
    assert_eq!((request(&online, 5).wait_ms, request(&online, 5).ack), (MAX_WAIT_MS, 0));
}
