use super::samples::{event, event_data};
use crate::error::ERR_SYSTEM;
use crate::liveevents::{EventRequest, QueryEvent, TimingPing, TimingPingResponse};
use crate::online::{self, ConnectionState, Offline, Online, OnlineError, Status};
use crate::testkit::Scripted;
use crate::util::{FetchClientConfig, Setting, SettingKey, SettingsLoadRequest, UserSettingsLoad};
use crate::{EncodeError, Endpoint, ErrorAnswer, LiveEventsError, Refusal};

fn ping() -> EventRequest {
    EventRequest { event: event(7) }
}

#[test]
fn offline_ends_every_request_at_once() {
    let mut transport: Box<dyn Online> = Box::new(Offline::default());
    assert_eq!(transport.state(), ConnectionState::NotSignedIn);
    let first = online::send::<TimingPing>(transport.as_mut(), &ping()).expect("valid request");
    let second = online::send::<QueryEvent>(transport.as_mut(), &ping()).expect("valid request");
    assert_ne!(first.id(), second.id());
    assert_eq!(second.poll(transport.as_mut()), Status::Ready(Err(OnlineError::Offline)));
    assert_eq!(first.poll(transport.as_mut()), Status::Ready(Err(OnlineError::Offline)));
    assert_eq!(
        first.poll(transport.as_mut()),
        Status::Ready(Err(OnlineError::UnknownRequest)),
        "an end is reported once"
    );
    let third = online::send::<TimingPing>(transport.as_mut(), &ping()).expect("valid request");
    third.cancel(transport.as_mut());
    assert_eq!(third.poll(transport.as_mut()), Status::Ready(Err(OnlineError::UnknownRequest)));
}

#[test]
fn an_invalid_request_is_never_sent() {
    let mut transport = Scripted::new();
    let valid = SettingsLoadRequest { key: SettingKey::DlcKey };
    assert!(online::send::<UserSettingsLoad>(&mut transport, &valid).is_ok());
    let invalid = crate::liveevents::QueryPublicEventsRequest { tracks: Vec::new() };
    let refused = online::send::<crate::liveevents::QueryPublicEvents>(&mut transport, &invalid);
    assert!(matches!(refused, Err(EncodeError::Invalid(_))));
    assert_eq!(transport.sent().len(), 1, "only the valid request went out");
    let sent = transport.sent_request::<UserSettingsLoad>(0).and_then(Result::ok);
    assert_eq!(sent, Some(valid));
    assert_eq!(transport.sent()[0].timeout_ms, UserSettingsLoad::TIMEOUT_MS);
    assert_eq!(transport.sent()[0].path, "/v1/util/userSettingsLoad");
    assert!(transport.sent_request::<FetchClientConfig>(0).is_none(), "another path");
}

#[test]
fn scripted_answers_come_after_their_polls() {
    let mut transport = Scripted::new();
    transport.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 1_234 }, 2).expect("valid answer");
    let request = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    assert_eq!(request.poll(&mut transport), Status::Pending);
    assert_eq!(request.poll(&mut transport), Status::Pending);
    assert_eq!(request.poll(&mut transport), Status::Ready(Ok(TimingPingResponse { remaining_ms: 1_234 })));
    assert_eq!(request.poll(&mut transport), Status::Ready(Err(OnlineError::UnknownRequest)));
    assert_eq!(transport.in_flight(), 0);

    let unscripted = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    for _ in 0..100 {
        assert_eq!(unscripted.poll(&mut transport), Status::Pending, "no script: a service that never answers");
    }
    unscripted.cancel(&mut transport);
    assert_eq!(transport.in_flight(), 0);
}

#[test]
fn scripted_errors_and_states() {
    let mut transport = Scripted::new();
    let path = TimingPing::PATH;
    let full = ErrorAnswer::new(LiveEventsError::EventFull, "the event is full");
    transport.fail(path, OnlineError::Refused(full.clone()), 0);
    transport.fail(path, OnlineError::TimedOut, 1);
    transport.fail(path, OnlineError::Refused(ErrorAnswer::new(Refusal::RateLimited, "too many requests")), 0);
    let refused = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    let timed_out = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    let limited = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    assert_eq!(refused.poll(&mut transport), Status::Ready(Err(OnlineError::Refused(full.clone()))));
    assert_eq!(timed_out.poll(&mut transport), Status::Pending);
    assert_eq!(timed_out.poll(&mut transport), Status::Ready(Err(OnlineError::TimedOut)));
    let Status::Ready(Err(OnlineError::Refused(answer))) = limited.poll(&mut transport) else {
        panic!("the rate limit was not reported");
    };
    assert_eq!(answer.blaze_code(), ERR_SYSTEM, "a refusal hands the game one non-zero error");
    assert_eq!(full.blaze_code(), 0x000B_0800, "a decoded error its own code");

    transport.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 1 }, 0).expect("valid answer");
    for state in [ConnectionState::NotSignedIn, ConnectionState::Unreachable] {
        transport.set_state(state);
        assert_eq!(transport.state(), state);
        let request = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
        assert_eq!(request.poll(&mut transport), Status::Ready(Err(OnlineError::Offline)), "{state:?}");
    }
    assert_eq!(transport.unused_scripts(), 1, "requests while offline take no script");
}

#[test]
fn connecting_requests_take_their_scripts() {
    let mut transport = Scripted::new();
    transport.set_state(ConnectionState::Connecting);
    transport.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 5 }, 0).expect("valid answer");
    let request = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    assert_eq!(request.poll(&mut transport), Status::Ready(Ok(TimingPingResponse { remaining_ms: 5 })));
}

#[test]
fn an_invalid_answer_is_an_error() {
    let mut transport = Scripted::new();
    let path = QueryEvent::PATH;
    let mut bad_event = serde_json::to_value(event_data(1)).expect("serialises");
    bad_event["max_gear_level"] = serde_json::Value::from(11);
    transport.answer_bytes(path, serde_json::to_vec(&bad_event).expect("writes"), 0);
    transport.answer_bytes(path, b"not json".to_vec(), 0);
    let mut extra = serde_json::to_value(event_data(1)).expect("serialises");
    extra["unk_extra"] = serde_json::Value::from(1);
    transport.answer_bytes(path, serde_json::to_vec(&extra).expect("writes"), 0);
    transport.answer_bytes(path, vec![b' '; QueryEvent::MAX_RESPONSE_BYTES + 1], 0);
    transport.answer_bytes(path, b"{}".to_vec(), 0);
    for case in ["a failed check", "not JSON", "an unknown field", "over the limit", "missing fields"] {
        let request = online::send::<QueryEvent>(&mut transport, &ping()).expect("valid request");
        match request.poll(&mut transport) {
            Status::Ready(Err(OnlineError::InvalidAnswer(why))) => assert!(!why.is_empty(), "{case}"),
            other => panic!("{case}: {other:?}"),
        }
    }
    let encode =
        transport.answer::<QueryEvent>(&crate::liveevents::EventData { max_gear_level: 11, ..event_data(1) }, 0);
    assert!(matches!(encode, Err(EncodeError::Invalid(_))), "the kit refuses to script an invalid answer as valid");
}

#[test]
fn ids_are_never_confused() {
    let mut transport = Scripted::new();
    transport.answer::<QueryEvent>(&event_data(1), 3).expect("valid answer");
    transport.answer::<QueryEvent>(&event_data(2), 0).expect("valid answer");
    transport.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 9 }, 1).expect("valid answer");
    transport.answer::<UserSettingsLoad>(&Setting::FirstTimeFlag, 0).expect("valid answer");
    let first = online::send::<QueryEvent>(&mut transport, &ping()).expect("valid request");
    let second = online::send::<QueryEvent>(&mut transport, &ping()).expect("valid request");
    let timing = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    let cancelled =
        online::send::<UserSettingsLoad>(&mut transport, &SettingsLoadRequest { key: SettingKey::FirstTimeFlag })
            .expect("valid request");
    let ids = [first.id(), second.id(), timing.id(), cancelled.id()];
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "every request its own id");
    cancelled.cancel(&mut transport);

    let mut first_answer = None;
    let mut timing_answer = None;
    assert_eq!(second.poll(&mut transport), Status::Ready(Ok(event_data(2))), "the second request, its own answer");
    for _ in 0..4 {
        if let Status::Ready(answer) = first.poll(&mut transport) {
            first_answer.get_or_insert(answer);
        }
        if let Status::Ready(answer) = timing.poll(&mut transport) {
            timing_answer.get_or_insert(answer);
        }
    }
    assert_eq!(first_answer, Some(Ok(event_data(1))));
    assert_eq!(timing_answer, Some(Ok(TimingPingResponse { remaining_ms: 9 })));
    assert_eq!(transport.in_flight(), 0, "the cancelled request is gone, its answer never read");
    let later = online::send::<TimingPing>(&mut transport, &ping()).expect("valid request");
    assert!(ids.iter().all(|id| *id != later.id()), "ids are not reused");
}

fn content(n: i32) -> crate::online::BytesPath {
    crate::online::BytesPath::locker_content(crate::locker::ContentId::new(n).expect("test id in range"))
}

fn bytes_request(method: crate::BytesMethod, n: i32, body: Option<Vec<u8>>, max: usize) -> crate::BytesRequest {
    crate::BytesRequest { method, path: content(n), body, max_answer: max, idle_ms: 30_000 }
}

#[test]
fn a_bytes_path_is_a_prefix_and_one_typed_id_in_the_services_shape() {
    assert_eq!(content(42).as_str(), "/v1/locker/content/42");
    let largest = content(i32::MAX);
    let id = largest.as_str().strip_prefix(crate::locker::CONTENT_PATH).expect("the prefix");
    assert!((1..=128).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
}

#[test]
fn requests_with_bytes_end_offline_without_ridernet() {
    use crate::BytesMethod::{Get, Put};
    let mut offline = Offline::default();
    let put = online::send_bytes(&mut offline, bytes_request(Put, 1, Some(vec![1, 2, 3]), 16));
    let get = online::send_bytes(&mut offline, bytes_request(Get, 1, None, 16));
    assert_ne!(put.id(), get.id());
    assert_eq!(get.poll(&mut offline), Status::Ready(Err(OnlineError::Offline)));
    assert_eq!(put.poll(&mut offline), Status::Ready(Err(OnlineError::Offline)));
    assert_eq!(put.poll(&mut offline), Status::Ready(Err(OnlineError::UnknownRequest)));
    let mut signed_out = Scripted::new();
    signed_out.set_state(ConnectionState::NotSignedIn);
    signed_out.reply_bytes(Get, &content(1), vec![9], 0);
    let get = online::send_bytes(&mut signed_out, bytes_request(Get, 1, None, 16));
    assert_eq!(get.poll(&mut signed_out), Status::Ready(Err(OnlineError::Offline)));
    assert_eq!(signed_out.unused_scripts(), 1, "an offline request takes no script");
}

#[test]
fn requests_with_bytes_are_scripted_per_method_and_path() {
    use crate::BytesMethod::{Get, Put};
    let mut transport = Scripted::new();
    transport.reply_bytes(Put, &content(5), Vec::new(), 1);
    transport.reply_bytes(Get, &content(5), vec![7; 32], 0);
    transport.reply_bytes(Get, &content(6), vec![7; 33], 0);
    transport.fail_bytes(Get, &content(8), OnlineError::TimedOut, 0);
    let put = online::send_bytes(&mut transport, bytes_request(Put, 5, Some(vec![1; 10]), 0));
    let other = online::send_bytes(&mut transport, bytes_request(Put, 7, Some(vec![2]), 0));
    let get = online::send_bytes(&mut transport, bytes_request(Get, 5, None, 32));
    let long = online::send_bytes(&mut transport, bytes_request(Get, 6, None, 32));
    let failed = online::send_bytes(&mut transport, bytes_request(Get, 8, None, 32));
    assert_eq!(put.poll(&mut transport), Status::Pending);
    assert_eq!(put.poll(&mut transport), Status::Ready(Ok(Vec::new())));
    assert_eq!(get.poll(&mut transport), Status::Ready(Ok(vec![7; 32])));
    assert!(matches!(long.poll(&mut transport), Status::Ready(Err(OnlineError::InvalidAnswer(_)))));
    assert_eq!(failed.poll(&mut transport), Status::Ready(Err(OnlineError::TimedOut)));
    assert_eq!(other.poll(&mut transport), Status::Pending, "no script for its path: it waits");
    other.cancel(&mut transport);
    assert_eq!(transport.in_flight(), 0);
    let sent: Vec<_> = transport.sent_bytes().iter().map(|s| (s.request.method, s.request.path.to_string())).collect();
    assert_eq!(sent[0], (Put, "/v1/locker/content/5".to_string()));
    assert_eq!(transport.sent_bytes()[0].request.body.as_deref(), Some(&[1u8; 10][..]));
    assert_eq!(sent.len(), 5);
    assert!(transport.sent().is_empty(), "no command was sent");
}

struct Answers(Vec<u8>, u64);

impl Online for Answers {
    fn state(&self) -> ConnectionState {
        ConnectionState::Online
    }
    fn send(&mut self, _: &'static str, _: Vec<u8>, _: u32) -> crate::RequestId {
        self.1 += 1;
        crate::RequestId::new(self.1)
    }
    fn send_bytes(&mut self, _: crate::BytesRequest) -> crate::RequestId {
        self.send("", Vec::new(), 0)
    }
    fn poll(&mut self, _: crate::RequestId) -> Status<Vec<u8>> {
        Status::Ready(Ok(self.0.clone()))
    }
    fn cancel(&mut self, _: crate::RequestId) {}
    fn set_frame(&mut self, _: crate::online::Frame) {}
    fn take_pushed(&mut self) -> Vec<Vec<u8>> {
        Vec::new()
    }
}

#[test]
fn an_answer_longer_than_the_request_takes_is_refused_whatever_the_transport() {
    let mut transport = Answers(vec![0; 17], 0);
    let request = online::send_bytes(&mut transport, bytes_request(crate::BytesMethod::Get, 1, None, 16));
    assert!(matches!(request.poll(&mut transport), Status::Ready(Err(OnlineError::InvalidAnswer(_)))));
    let request = online::send_bytes(&mut transport, bytes_request(crate::BytesMethod::Get, 1, None, 17));
    assert_eq!(request.poll(&mut transport), Status::Ready(Ok(vec![0; 17])));
}

#[test]
fn a_switch_keeps_each_request_on_the_transport_that_took_it() {
    use crate::Switch;
    let mut switch = Switch::default();
    assert_eq!(switch.state(), ConnectionState::NotSignedIn);
    let before = online::send::<TimingPing>(&mut switch, &ping()).expect("valid request");
    let mut client = Scripted::new();
    client.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 5 }, 0).expect("valid answer");
    switch.replace(Box::new(client));
    assert_eq!((switch.state(), switch.retired(), switch.in_flight()), (ConnectionState::Online, 1, 1));
    let after = online::send::<TimingPing>(&mut switch, &ping()).expect("valid request");
    assert_ne!(before.id(), after.id(), "the switch numbers the requests of both transports");
    assert_eq!(after.poll(&mut switch), Status::Ready(Ok(TimingPingResponse { remaining_ms: 5 })));
    assert_eq!(before.poll(&mut switch), Status::Ready(Err(OnlineError::Offline)));
    assert_eq!((switch.retired(), switch.in_flight()), (0, 0), "an old transport without requests is dropped");
    assert_eq!(before.poll(&mut switch), Status::Ready(Err(OnlineError::UnknownRequest)), "an end is reported once");
    let waiting = online::send::<QueryEvent>(&mut switch, &ping()).expect("valid request");
    switch.replace(Box::new(Offline::default()));
    assert_eq!((switch.state(), switch.retired()), (ConnectionState::NotSignedIn, 1));
    assert_eq!(waiting.poll(&mut switch), Status::Pending);
    let offline = online::send::<TimingPing>(&mut switch, &ping()).expect("valid request");
    assert_eq!(offline.poll(&mut switch), Status::Ready(Err(OnlineError::Offline)));
    waiting.cancel(&mut switch);
    assert_eq!((switch.retired(), switch.in_flight()), (0, 0));
    switch.replace(Box::new(Scripted::new()));
    assert_eq!(switch.retired(), 0);
}

#[test]
fn a_switch_carries_requests_with_bytes() {
    use crate::BytesMethod::Get;
    let mut client = Scripted::new();
    client.reply_bytes(Get, &content(3), vec![1, 2], 1);
    let mut switch = crate::Switch::new(Box::new(client));
    let get = online::send_bytes(&mut switch, bytes_request(Get, 3, None, 8));
    switch.replace(Box::new(Offline::default()));
    assert_eq!(get.poll(&mut switch), Status::Pending);
    assert_eq!(get.poll(&mut switch), Status::Ready(Ok(vec![1, 2])));
    assert_eq!(switch.retired(), 0);
}

#[test]
fn an_answer_with_a_pushed_part_waits_until_the_part_is_taken_and_a_switch_takes_only_its_session_s() {
    use crate::notifications::{Frame, Notification, Pushed, Queued};
    let told = |seq| Queued {
        seq,
        notification: Notification::ReportResult(crate::gamereporting::ResultNotification { error: 0 }),
    };
    let pushed = Pushed { items: vec![told(4), told(6)] };
    let mut client = Scripted::new();
    client.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 1 }, 0).expect("valid answer");
    client.answer_pushed::<TimingPing>(&TimingPingResponse { remaining_ms: 2 }, &pushed, 1).expect("valid answer");
    let frame = Frame { connection: 3, ack: 2 };
    client.set_frame(frame);
    let plain = online::send::<TimingPing>(&mut client, &ping()).expect("valid request");
    let framed = online::send::<TimingPing>(&mut client, &ping()).expect("valid request");
    assert_eq!(client.sent()[1].frame, frame, "a command names the frame set");
    assert_eq!(plain.poll(&mut client), Status::Ready(Ok(TimingPingResponse { remaining_ms: 1 })));
    assert!(client.take_pushed().is_empty(), "not come yet: one pending poll left");
    assert_eq!(framed.poll(&mut client), Status::Pending);
    assert_eq!(framed.poll(&mut client), Status::Pending, "came, its part not taken");
    let parts = client.take_pushed();
    assert_eq!(parts.len(), 1);
    assert_eq!(Pushed::from_json(&parts[0]).ok().as_ref(), Some(&pushed));
    assert_eq!(framed.poll(&mut client), Status::Ready(Ok(TimingPingResponse { remaining_ms: 2 })));
    assert!(client.take_pushed().is_empty(), "each part once");

    let mut old = Scripted::new();
    old.answer_pushed::<TimingPing>(&TimingPingResponse { remaining_ms: 3 }, &pushed, 0).expect("valid answer");
    let mut switch = crate::Switch::new(Box::new(old));
    let before = online::send::<TimingPing>(&mut switch, &ping()).expect("valid request");
    let mut current = Scripted::new();
    current.answer_pushed::<TimingPing>(&TimingPingResponse { remaining_ms: 4 }, &pushed, 0).expect("valid answer");
    switch.replace(Box::new(current));
    switch.set_frame(frame);
    let after = online::send::<TimingPing>(&mut switch, &ping()).expect("valid request");
    assert_eq!((before.poll(&mut switch), after.poll(&mut switch)), (Status::Pending, Status::Pending));
    let parts = switch.take_pushed();
    assert_eq!(parts.len(), 1, "only the current session's");
    assert_eq!(before.poll(&mut switch), Status::Ready(Ok(TimingPingResponse { remaining_ms: 3 })));
    assert_eq!(after.poll(&mut switch), Status::Ready(Ok(TimingPingResponse { remaining_ms: 4 })));
    assert_eq!(switch.retired(), 0);
    assert!(Offline::default().take_pushed().is_empty());
}
