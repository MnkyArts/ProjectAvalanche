use super::samples::{bracket, competing, content, create_event, event, event_data};
use super::{fits, reason, refuses_unknown_field, round_trip, worst_name, worst_text};
use crate::liveevents::*;
use crate::notifications::{self, EventBrackets, EventInfo, EventRef, Notification, Poll, PollAnswer, PollRequest};
use crate::{DropKey, Empty, Endpoint, Reason, Validate};

#[test]
fn every_command_round_trips() {
    let request = EventRequest { event: event(9) };
    round_trip::<CreateEvent>(&create_event(), &CreateEventResponse { event: event_data(9), joined: true });
    round_trip::<JoinEvent>(&request, &Empty {});
    round_trip::<StartCompeting>(&StartCompetingRequest { event: event(9), unk_res: true }, &competing());
    round_trip::<EndCompeting>(&request, &Empty {});
    let post = PostResultRequest { event: event(9), score: 41_000, unk_flag: true, ghost: -1 };
    round_trip::<PostResult>(&post, &competing());
    round_trip::<SubscribeBrackets>(&request, &Empty {});
    round_trip::<UnsubscribeBrackets>(&request, &Empty {});
    round_trip::<SubscribeEventInfo>(&request, &Empty {});
    round_trip::<UnsubscribeEventInfo>(&request, &Empty {});
    round_trip::<TimingPing>(&request, &TimingPingResponse { remaining_ms: 59_000 });
    let query = QueryPublicEventsRequest { tracks: vec![DropKey(1), DropKey(2)] };
    round_trip::<QueryPublicEvents>(&query, &PublicEvents { events: vec![event_data(1), event_data(2)] });
    round_trip::<QueryEvent>(&request, &event_data(9));
    let presentation = Presentation {
        id: "default".to_owned(),
        icon: "icon_default".to_owned(),
        billboard: "billboard_default".to_owned(),
    };
    round_trip::<GetPresentationInformation>(&PresentationRequest { id: "default".to_owned() }, &presentation);
}

#[test]
fn unknown_fields_are_refused() {
    refuses_unknown_field(&create_event(), &[]);
    refuses_unknown_field(&create_event(), &["win"]);
    refuses_unknown_field(&CreateEventResponse { event: event_data(9), joined: false }, &["event"]);
    refuses_unknown_field(&EventRequest { event: event(1) }, &[]);
    refuses_unknown_field(&StartCompetingRequest { event: event(1), unk_res: false }, &[]);
    refuses_unknown_field(&competing(), &[]);
    refuses_unknown_field(&competing(), &["user"]);
    refuses_unknown_field(&competing(), &["brackets", "0"]);
    refuses_unknown_field(&competing(), &["brackets", "0", "top"]);
    refuses_unknown_field(&PostResultRequest { event: event(1), score: 1, unk_flag: false, ghost: 3 }, &[]);
    refuses_unknown_field(&TimingPingResponse { remaining_ms: 1 }, &[]);
    refuses_unknown_field(&QueryPublicEventsRequest { tracks: vec![DropKey(1)] }, &[]);
    refuses_unknown_field(&PublicEvents { events: vec![event_data(1)] }, &["events", "0"]);
    refuses_unknown_field(&PresentationRequest { id: "a".to_owned() }, &[]);
    let presentation = Presentation { id: "a".to_owned(), icon: "b".to_owned(), billboard: "c".to_owned() };
    refuses_unknown_field(&presentation, &[]);
}

#[test]
fn the_creator_sends_only_its_pairings() {
    assert_eq!(create_event().validate(), Ok(()));
    assert_eq!(create_event().billing(), CREATE_BILLING_WINNER_TAKES_ALL);
    for (score, sort, group) in [
        (ScoreId::Time, SortOrder::Ascending, EventSetting::Unk0100),
        (ScoreId::Views, SortOrder::Descending, EventSetting::Unk0100),
        (ScoreId::Descended, SortOrder::Descending, EventSetting::Unk0200),
    ] {
        let mut request = create_event();
        request.win = WinCondition { score, sort };
        request.settings = EventSettings(vec![EventSetting::Unk0080, group]);
        assert_eq!(request.validate(), Ok(()), "{score:?}");
        assert_eq!(request.billing(), CREATE_BILLING_DEFAULT);
        request.win.sort = if sort == SortOrder::Ascending { SortOrder::Descending } else { SortOrder::Ascending };
        assert!(matches!(reason(&request), Reason::Inconsistent(_)), "{score:?} with the other sort");
    }
    let mut request = create_event();
    request.settings.0.retain(|setting| *setting != EventSetting::Unk0080);
    assert!(matches!(reason(&request), Reason::Inconsistent(_)), "without 0x80");
    let mut request = create_event();
    request.settings.0.push(EventSetting::Unk0200);
    assert!(matches!(reason(&request), Reason::Inconsistent(_)), "0x100 and 0x200");
    let mut request = create_event();
    request.settings.0.push(EventSetting::DisallowIceAxe);
    assert!(matches!(reason(&request), Reason::Inconsistent(_)), "a bit the creator does not write");
    let mut request = create_event();
    request.settings.0.push(EventSetting::WinnerTakeAll);
    assert!(matches!(reason(&request), Reason::Inconsistent(_)), "a setting twice");
}

#[test]
fn the_creator_limits() {
    for duration in CREATE_DURATIONS_MS {
        assert_eq!(CreateEventRequest { duration_ms: duration, ..create_event() }.validate(), Ok(()));
    }
    assert_eq!(reason(&CreateEventRequest { duration_ms: 3_600_001, ..create_event() }), Reason::OutOfRange);
    assert_eq!(CreateEventRequest { entry_fee: MAX_CREATE_FEE, ..create_event() }.validate(), Ok(()));
    assert_eq!(reason(&CreateEventRequest { entry_fee: MAX_CREATE_FEE + 1, ..create_event() }), Reason::OutOfRange);
    assert_eq!(reason(&CreateEventRequest { entry_fee: -1, ..create_event() }), Reason::OutOfRange);
    assert_eq!(CreateEventRequest { max_gear_level: MAX_GEAR_LEVEL, ..create_event() }.validate(), Ok(()));
    let over = CreateEventRequest { max_gear_level: MAX_GEAR_LEVEL + 1, ..create_event() };
    assert_eq!(reason(&over), Reason::OutOfRange);
}

#[test]
fn the_creator_of_3_02() {
    let retail = create_event();
    assert!(!retail.of_tu302());
    assert_eq!(retail.validate(), Ok(()));
    let tu302 = CreateEventRequest { countdown_speed: Some(1), ..create_event() };
    assert!(tu302.of_tu302());
    assert_eq!(tu302.validate(), Ok(()));
    let with = |extra: &[EventSetting], speed: Option<u8>| {
        let mut settings = create_event().settings;
        settings.0.extend_from_slice(extra);
        CreateEventRequest { settings, countdown_speed: speed, ..create_event() }
    };
    for speed in [0, 1, 2, 3, 0x7F, u8::MAX] {
        assert_eq!(with(&[EventSetting::HeadToHead], Some(speed)).validate(), Ok(()), "{speed}");
    }
    assert_eq!(with(&CREATE_DISALLOW_GEAR, Some(1)).validate(), Ok(()));
    assert!(matches!(reason(&with(&[EventSetting::HeadToHead], None)), Reason::Inconsistent(_)));
    assert!(matches!(reason(&with(&CREATE_DISALLOW_GEAR, None)), Reason::Inconsistent(_)));
    for speed in [0, 2, 3, u8::MAX] {
        assert!(matches!(reason(&with(&[], Some(speed))), Reason::Inconsistent(_)), "{speed}");
    }
    let part = with(&CREATE_DISALLOW_GEAR[..5], Some(1));
    assert!(matches!(reason(&part), Reason::Inconsistent(_)));
    let json = serde_json::to_string(&with(&[EventSetting::HeadToHead], Some(2))).expect("json");
    assert!(json.contains(r#""countdown_speed":2"#), "{json}");
    let json = serde_json::to_string(&with(&[EventSetting::HeadToHead], Some(200))).expect("json");
    assert!(json.contains(r#""countdown_speed":200"#), "{json}");
    let json = serde_json::to_string(&retail).expect("json");
    assert!(!json.contains("countdown_speed"), "the disc's request names no SPD: {json}");
}

#[test]
fn settings_are_the_decoded_bits() {
    let all = EventSettings(EventSetting::ALL.to_vec());
    assert_eq!(all.bits(), 0x2_DBFF);
    assert_eq!(EventSettings::from_bits(0x2_DBFF), Ok(all));
    assert_eq!(EventSettings::from_bits(0x0400), Err(0x0400));
    assert_eq!(EventSettings::from_bits(0x2000 | 0x1), Err(0x2000));
    assert_eq!(EventSettings::from_bits(0).map(|settings| settings.0.len()), Ok(0));
}

fn worst_event(n: usize) -> EventData {
    EventData {
        event: event(u32::MAX - n as u32),
        name: worst_text(MAX_EVENT_NAME_BYTES, n),
        settings: EventSettings(EventSetting::ALL.to_vec()),
        win: WinCondition { score: ScoreId::Descended, sort: SortOrder::Descending },
        track: DropKey(u32::MAX),
        duration_ms: u32::MAX,
        ride_cost: MAX_RIDE_COST,
        entry_fee: MAX_ENTRY_FEE,
        unk_matt: i16::MIN,
        presentation: "p".repeat(MAX_PRESENTATION_BYTES),
        max_gear_level: MAX_GEAR_LEVEL,
        network: Network::FriendsOfFriends,
        countdown_speed: Some(crate::heat::CountdownSpeed::Normal),
        pool: MAX_POOL,
        players: MAX_PLAYERS,
        ends_at: u32::MAX,
        h2h_members: Some(MAX_PLAYERS),
    }
}

#[test]
fn a_bracket_players_account_is_an_accounts_and_named() {
    use crate::{DecodeError, decode_response};
    let state = competing();
    assert_eq!(state.brackets[0].top.account, crate::EntityId::new(42));
    assert_eq!(state.validate(), Ok(()));
    let json = serde_json::to_value(&state).expect("json");
    assert_eq!(json["brackets"][0]["top"]["account"], serde_json::json!(42));
    assert!(json["brackets"][0]["bottom"].get("account").is_none(), "absent, not null: {json}");
    let mut bare = json.clone();
    bare["brackets"][0]["top"].as_object_mut().expect("an object").remove("account");
    let read: CompetingState = decode_response::<StartCompeting>(bare.to_string().as_bytes()).expect("read");
    assert_eq!(read.brackets[0].top.account, None);
    for bad in [serde_json::json!(0), serde_json::json!(u64::MAX), serde_json::json!(-1), serde_json::json!("7")] {
        let mut odd = json.clone();
        odd["brackets"][0]["top"]["account"] = bad.clone();
        let refused = decode_response::<StartCompeting>(odd.to_string().as_bytes());
        assert!(matches!(refused, Err(DecodeError::Json(_))), "{bad}: {refused:?}");
    }
    let mut unnamed = competing();
    unnamed.brackets[1].top.name = None;
    assert!(matches!(reason(&unnamed), Reason::Inconsistent(_)));
    unnamed.brackets[1].top.account = None;
    assert_eq!(unnamed.validate(), Ok(()));
}

fn worst_bracket(n: usize) -> BracketInfo {
    let player = |m: usize| BracketPlayer {
        name: Some(worst_name(m)),
        ghost: Some(content(i32::MAX)),
        score: Some(u32::MAX - 1),
        account: crate::EntityId::new(crate::EntityId::MAX),
    };
    BracketInfo { pot: u32::MAX, top: player(2 * n), bottom: player(2 * n + 1) }
}

#[test]
fn event_limits() {
    let mut data = event_data(1);
    data.name = "x".repeat(MAX_EVENT_NAME_BYTES);
    assert_eq!(data.validate(), Ok(()));
    data.name.push('x');
    assert!(matches!(reason(&data), Reason::TooLong { max: MAX_EVENT_NAME_BYTES, .. }));
    data.name = String::new();
    assert_eq!(data.validate(), Ok(()), "an empty name shows as Public");
    data.name = "tab\tname".to_owned();
    assert_eq!(reason(&data), Reason::ControlCharacter);
    let mut data = event_data(1);
    data.presentation = "p".repeat(MAX_PRESENTATION_BYTES);
    assert_eq!(data.validate(), Ok(()));
    data.presentation.push('p');
    assert!(matches!(reason(&data), Reason::TooLong { .. }));
    for bad in ["", "a/b", "a b", "a%s", "ü"] {
        data.presentation = bad.to_owned();
        assert!(data.validate().is_err(), "presentation {bad:?}");
    }

    let mut state = competing();
    state.brackets = (0..MAX_BRACKETS).map(|n| bracket(n as u32)).collect();
    assert_eq!(state.validate(), Ok(()));
    state.brackets.push(bracket(0));
    assert!(matches!(reason(&state), Reason::TooMany { max: MAX_BRACKETS, .. }));
    let mut state = competing();
    state.user.bracket = Some(2);
    assert!(matches!(reason(&state), Reason::Inconsistent(_)), "a bracket index past the list");
    state.user.bracket = None;
    assert_eq!(state.validate(), Ok(()));
    state.user.best_score = Some(u32::MAX);
    assert!(matches!(reason(&state), Reason::Inconsistent(_)), "the absent value as a value");
    let mut state = competing();
    state.brackets[0].top.score = Some(u32::MAX);
    assert!(matches!(reason(&state), Reason::Inconsistent(_)));

    let tracks = |n: u32| QueryPublicEventsRequest { tracks: (0..n).map(DropKey).collect() };
    assert_eq!(tracks(MAX_QUERY_TRACKS as u32).validate(), Ok(()));
    assert!(matches!(reason(&tracks(MAX_QUERY_TRACKS as u32 + 1)), Reason::TooMany { .. }));
    assert!(matches!(reason(&tracks(0)), Reason::TooFew { min: 1, got: 0 }));
    let twice = QueryPublicEventsRequest { tracks: vec![DropKey(3), DropKey(3)] };
    assert!(matches!(reason(&twice), Reason::Inconsistent(_)));

    let events = |n: u32| PublicEvents { events: (1..=n).map(event_data).collect() };
    assert_eq!(events(MAX_EVENTS as u32).validate(), Ok(()));
    assert!(matches!(reason(&events(MAX_EVENTS as u32 + 1)), Reason::TooMany { .. }));
    let twice = PublicEvents { events: vec![event_data(4), event_data(4)] };
    assert!(matches!(reason(&twice), Reason::Inconsistent(_)));

    let presentation = Presentation { id: "a".to_owned(), icon: "b".to_owned(), billboard: "c".to_owned() };
    assert_eq!(presentation.answers(&PresentationRequest { id: "a".to_owned() }), Ok(()));
    assert!(presentation.answers(&PresentationRequest { id: "b".to_owned() }).is_err());
}

#[test]
fn an_events_numbers_keep_their_bounds() {
    let ok = |data: EventData| assert_eq!(data.validate(), Ok(()), "{data:?}");
    let out = |data: EventData| assert_eq!(reason(&data), Reason::OutOfRange, "{data:?}");
    ok(EventData { ride_cost: 0, ..event_data(1) });
    ok(EventData { ride_cost: MAX_RIDE_COST, ..event_data(1) });
    out(EventData { ride_cost: -1, ..event_data(1) });
    out(EventData { ride_cost: i32::MIN, ..event_data(1) });
    ok(EventData { entry_fee: 0, ..event_data(1) });
    ok(EventData { entry_fee: MAX_ENTRY_FEE, ..event_data(1) });
    assert_eq!(MAX_ENTRY_FEE, 1_000_000, "the creator's cap (0x82607040)");
    out(EventData { entry_fee: MAX_ENTRY_FEE + 1, ..event_data(1) });
    out(EventData { entry_fee: -1, ..event_data(1) });
    ok(EventData { pool: 0, ..event_data(1) });
    ok(EventData { pool: MAX_POOL, ..event_data(1) });
    out(EventData { pool: MAX_POOL + 1, ..event_data(1) });
    out(EventData { pool: -1, ..event_data(1) });
    ok(EventData { players: 0, ..event_data(1) });
    ok(EventData { players: MAX_PLAYERS, ..event_data(1) });
    out(EventData { players: MAX_PLAYERS + 1, ..event_data(1) });
    assert_eq!((MAX_RIDE_COST, MAX_POOL, MAX_PLAYERS), (0x7FFF_FFFF, 0x7FFF_FFFF, 0x7FFF_FFFF));
    for (duration_ms, ends_at) in [(0, 0), (u32::MAX, u32::MAX)] {
        ok(EventData { duration_ms, ends_at, ..event_data(1) });
    }
    let answer =
        CreateEventResponse { event: EventData { entry_fee: MAX_ENTRY_FEE + 1, ..event_data(9) }, joined: true };
    assert_eq!(reason(&answer), Reason::OutOfRange);

    let state = |pool, players| CompetingState { pool, players, ..competing() };
    assert_eq!(state(MAX_POOL, MAX_PLAYERS).validate(), Ok(()));
    assert_eq!(state(0, 0).validate(), Ok(()));
    assert_eq!(reason(&state(MAX_POOL + 1, 0)), Reason::OutOfRange);
    assert_eq!(reason(&state(-1, 0)), Reason::OutOfRange);
    assert_eq!(reason(&state(0, MAX_PLAYERS + 1)), Reason::OutOfRange);
}

#[test]
fn a_public_events_answer_names_only_the_asked_drops() {
    let on = |n: u32, track: u32| EventData { track: DropKey(track), ..event_data(n) };
    let request = QueryPublicEventsRequest { tracks: vec![DropKey(5), DropKey(7)] };
    assert_eq!(PublicEvents { events: Vec::new() }.answers(&request), Ok(()));
    assert_eq!(PublicEvents { events: vec![on(1, 5), on(2, 7), on(3, 5)] }.answers(&request), Ok(()));
    let stray = PublicEvents { events: vec![on(1, 5), on(2, 6)] };
    assert!(matches!(stray.answers(&request), Err(e) if matches!(e.reason, Reason::Inconsistent(_))));
}

#[test]
fn the_largest_bodies_fit_their_limits() {
    let events = PublicEvents { events: (0..MAX_EVENTS).map(worst_event).collect() };
    let size = fits(&events, QueryPublicEvents::MAX_RESPONSE_BYTES);
    assert!(size > QueryPublicEvents::MAX_RESPONSE_BYTES / 2, "the limit stays close to the largest body: {size}");
    let tracks =
        QueryPublicEventsRequest { tracks: (0..MAX_QUERY_TRACKS as u32).map(|n| DropKey(u32::MAX - n)).collect() };
    fits(&tracks, QueryPublicEvents::MAX_REQUEST_BYTES);
    fits(&worst_event(0), QueryEvent::MAX_RESPONSE_BYTES);
    fits(&CreateEventResponse { event: worst_event(0), joined: true }, CreateEvent::MAX_RESPONSE_BYTES);
    let state = CompetingState {
        pool: MAX_POOL,
        players: MAX_PLAYERS,
        brackets: (0..MAX_BRACKETS).map(worst_bracket).collect(),
        ends_at: u32::MAX,
        user: EventUserData {
            best_score: Some(u32::MAX - 1),
            share: u32::MAX,
            bracket: Some(MAX_BRACKETS as u32 - 1),
            joined: true,
            unk_natt: i16::MIN,
        },
        h2h_members: Some(MAX_PLAYERS),
    };
    fits(&state, StartCompeting::MAX_RESPONSE_BYTES);
    fits(&state, PostResult::MAX_RESPONSE_BYTES);
    let mut create = create_event();
    create.settings = EventSettings(vec![
        EventSetting::DisallowWingsuit,
        EventSetting::Unk0080,
        EventSetting::Unk0100,
        EventSetting::HideLeaderGhost,
        EventSetting::HideLeaderboard,
        EventSetting::DisallowRewind,
        EventSetting::WinnerTakeAll,
    ]);
    create.network = Network::FriendsOfFriends;
    fits(&create, CreateEvent::MAX_REQUEST_BYTES);
    let presentation = Presentation {
        id: "p".repeat(MAX_PRESENTATION_BYTES),
        icon: "i".repeat(MAX_PRESENTATION_BYTES),
        billboard: "b".repeat(MAX_PRESENTATION_BYTES),
    };
    fits(&presentation, GetPresentationInformation::MAX_RESPONSE_BYTES);
    fits(
        &PresentationRequest { id: "p".repeat(MAX_PRESENTATION_BYTES) },
        GetPresentationInformation::MAX_REQUEST_BYTES,
    );
    let post = PostResultRequest { event: event(u32::MAX), score: u32::MAX, unk_flag: false, ghost: i32::MAX };
    fits(&post, PostResult::MAX_REQUEST_BYTES);
    fits(&StartCompetingRequest { event: event(u32::MAX), unk_res: false }, StartCompeting::MAX_REQUEST_BYTES);
    fits(&EventRequest { event: event(u32::MAX) }, JoinEvent::MAX_REQUEST_BYTES);
    fits(&TimingPingResponse { remaining_ms: u32::MAX }, TimingPing::MAX_RESPONSE_BYTES);
}

#[test]
fn the_poll_round_trips_and_limits() {
    let brackets = EventBrackets { event: event(3), brackets: vec![bracket(10)] };
    let items = vec![
        notifications::Queued { seq: 4, notification: Notification::BracketInfoUpdated(brackets.clone()) },
        notifications::Queued {
            seq: 5,
            notification: Notification::EventInfoUpdated(EventInfo {
                event: event(3),
                pool: 900,
                players: 4,
                h2h_members: None,
            }),
        },
        notifications::Queued { seq: 6, notification: Notification::EventLastCall(EventRef { event: event(3) }) },
        notifications::Queued { seq: 9, notification: Notification::EventOver(brackets) },
    ];
    let ids: Vec<u16> = items.iter().map(|item| item.notification.id()).collect();
    assert_eq!(ids, [200, 201, 202, 203]);
    let answer = PollAnswer { items, next_poll_ms: 5_000, connection: 7 };
    round_trip::<Poll>(&PollRequest { ack: 3, connection: 0, wait_ms: notifications::MAX_WAIT_MS }, &answer);
    assert_eq!(Poll::PATH, "/v1/notifications");
    assert_eq!(answer.answers(&PollRequest { ack: 3, connection: 0, wait_ms: 0 }), Ok(()));
    assert!(answer.answers(&PollRequest { ack: 4, connection: 0, wait_ms: 0 }).is_err());
    refuses_unknown_field(&answer, &[]);
    refuses_unknown_field(&answer, &["items", "1"]);
    refuses_unknown_field(&answer, &["items", "1", "notification", "event_info_updated"]);
    refuses_unknown_field(&PollRequest { ack: 0, connection: 0, wait_ms: 0 }, &[]);

    let queued = |seq: u64| notifications::Queued {
        seq,
        notification: Notification::EventOver(EventBrackets {
            event: event(u32::MAX),
            brackets: (0..MAX_BRACKETS).map(worst_bracket).collect(),
        }),
    };
    let full = PollAnswer {
        items: (1..=notifications::MAX_ITEMS as u64).map(queued).collect(),
        next_poll_ms: 1_000,
        connection: notifications::MAX_SEQ,
    };
    fits(&full, Poll::MAX_RESPONSE_BYTES);
    let mut over = full.clone();
    over.items.push(queued(u64::MAX));
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    let mut falling = full;
    falling.items.swap(0, 1);
    assert!(matches!(reason(&falling), Reason::Inconsistent(_)));
    for (delay, ok) in [(0, true), (1, false), (999, false), (1_000, true), (300_000, true), (300_001, false)] {
        let answer = PollAnswer { items: Vec::new(), next_poll_ms: delay, connection: 1 };
        assert_eq!(answer.validate().is_ok(), ok, "{delay} ms");
    }
    let zero = PollAnswer { items: vec![queued(0)], next_poll_ms: 1_000, connection: 1 };
    assert_eq!(reason(&zero), Reason::OutOfRange);
    for (connection, ok) in [(0, false), (1, true), (notifications::MAX_SEQ, true), (notifications::MAX_SEQ + 1, false)]
    {
        let answer = PollAnswer { items: Vec::new(), next_poll_ms: 1_000, connection };
        assert_eq!(answer.validate().is_ok(), ok, "connection {connection}");
    }
}

#[test]
fn notifications_have_one_set_of_limits() {
    let quotes = BracketPlayer {
        name: Some(super::name(&"\"".repeat(crate::AccountName::MAX_BYTES))),
        ghost: Some(content(i32::MAX)),
        score: Some(u32::MAX - 1),
        account: crate::EntityId::new(crate::EntityId::MAX),
    };
    let widest = BracketInfo { pot: u32::MAX, top: quotes.clone(), bottom: quotes };
    let worst = Notification::EventOver(EventBrackets { event: event(u32::MAX), brackets: vec![widest; MAX_BRACKETS] });
    let bytes = worst.to_json().expect("the largest notification is written");
    assert_eq!(bytes.len(), 4_176, "the PORT(choice) at MAX_NOTIFICATION_BYTES names this size");
    assert!(bytes.len() <= notifications::MAX_NOTIFICATION_BYTES);
    assert_eq!(Notification::from_json(&bytes).ok().as_ref(), Some(&worst));
    let empty = PollAnswer {
        items: Vec::new(),
        next_poll_ms: notifications::MAX_NEXT_POLL_MS,
        connection: notifications::MAX_SEQ,
    };
    let answer_overhead = serde_json::to_vec(&empty).expect("writes").len();
    let one = notifications::Queued { seq: notifications::MAX_SEQ, notification: worst.clone() };
    let item_overhead = serde_json::to_vec(&one).expect("writes").len() - bytes.len() + 1;
    let most = notifications::MAX_ITEMS * (notifications::MAX_NOTIFICATION_BYTES + item_overhead) + answer_overhead;
    assert!(most <= Poll::MAX_RESPONSE_BYTES, "{most}");
    let request = |ack: u64, connection: u64, wait_ms: u32| PollRequest { ack, connection, wait_ms };
    assert_eq!(request(notifications::MAX_SEQ, 0, 0).validate(), Ok(()));
    assert_eq!(reason(&request(notifications::MAX_SEQ + 1, 0, 0)), Reason::OutOfRange);
    assert_eq!(request(0, notifications::MAX_SEQ, 0).validate(), Ok(()));
    assert_eq!(reason(&request(0, notifications::MAX_SEQ + 1, 0)), Reason::OutOfRange);
    assert_eq!(request(0, 0, notifications::MAX_WAIT_MS).validate(), Ok(()));
    assert_eq!(reason(&request(0, 0, notifications::MAX_WAIT_MS + 1)), Reason::OutOfRange);
    assert_eq!(Poll::TIMEOUT_MS, notifications::MAX_WAIT_MS + 10_000, "the hold and the game's 10 s");
    let answer = |seq: u64| PollAnswer {
        items: vec![notifications::Queued { seq, notification: worst.clone() }],
        next_poll_ms: 1_000,
        connection: 1,
    };
    assert_eq!(answer(notifications::MAX_SEQ).validate(), Ok(()));
    assert_eq!(reason(&answer(notifications::MAX_SEQ + 1)), Reason::OutOfRange);
    assert!(serde_json::from_str::<PollRequest>(r#"{"ack":-1,"connection":0,"wait_ms":0}"#).is_err());
    assert!(serde_json::from_str::<PollRequest>(r#"{"ack":1,"wait_ms":0}"#).is_err(), "the connection is named");
    assert!(serde_json::from_str::<PollRequest>(r#"{"ack":1,"connection":0}"#).is_err(), "the hold is named, 0 none");
    assert!(serde_json::from_str::<PollRequest>(r#"{"ack":1,"connection":0,"wait_ms":-1}"#).is_err());
    assert!(serde_json::from_str::<PollRequest>(r#"{"after":1}"#).is_err(), "one field, one meaning");
    let all = [
        Notification::BracketInfoUpdated(EventBrackets { event: event(1), brackets: vec![bracket(1)] }),
        Notification::EventInfoUpdated(EventInfo { event: event(1), pool: 1, players: 1, h2h_members: None }),
        Notification::EventLastCall(EventRef { event: event(1) }),
        Notification::EventOver(EventBrackets { event: event(1), brackets: Vec::new() }),
    ];
    for notification in &all {
        let json = serde_json::to_value(notification).expect("writes");
        let key = json.as_object().and_then(|o| o.keys().next().cloned()).unwrap_or_default();
        assert_eq!(key, notification.kind());
        assert_eq!(notification.component(), crate::Component::LiveEvents);
    }
    let mut invalid = worst;
    if let Notification::EventOver(brackets) = &mut invalid {
        brackets.brackets.push(worst_bracket(99));
    }
    assert!(invalid.to_json().is_err());
    let raw = serde_json::to_vec(&invalid).expect("serde writes it");
    assert!(Notification::from_json(&raw).is_err());
}

#[test]
fn a_frame_names_its_connection_strictly_and_a_pushed_part_holds_a_full_queue() {
    use notifications::{Frame, MAX_PUSHED_BYTES, MAX_PUSHED_ITEMS, MAX_SEQ, Pushed, Queued};
    assert_eq!(Frame { connection: 7, ack: 0 }.header().as_deref(), Some("7 0"));
    assert_eq!(Frame { connection: 0, ack: 5 }.header(), None);
    let most = Frame { connection: MAX_SEQ, ack: MAX_SEQ };
    let header = most.header().expect("named");
    assert_eq!(Frame::parse(header.as_bytes()), Ok(most));
    assert_eq!(Frame::parse(b"1 0"), Ok(Frame { connection: 1, ack: 0 }));
    assert_eq!(Frame::parse(b"007 010"), Ok(Frame { connection: 7, ack: 10 }));
    let hostile = [
        "",
        "1",
        "1 ",
        " 1 0",
        "1  0",
        "1 0 ",
        "0 0",
        "1 -1",
        "+1 0",
        "1 0x2",
        "1\t0",
        "1,0",
        "\u{ff11} 0",
        "9223372036854775808 0",
        "1 9223372036854775808",
        "18446744073709551616 1",
        "00000000000000000001 0",
    ];
    for value in hostile {
        assert!(Frame::parse(value.as_bytes()).is_err(), "{value:?}");
    }
    for (value, length) in [("1", Some(1)), ("1536000", Some(MAX_PUSHED_BYTES)), ("0000012", Some(12))] {
        assert_eq!(Pushed::length(value.as_bytes()), length, "{value:?}");
    }
    for value in ["", "0", "1536001", "00000001", "+1", "1 ", "-1", "1e3", "99999999999999999999"] {
        assert_eq!(Pushed::length(value.as_bytes()), None, "{value:?}");
    }
    let quotes = BracketPlayer {
        name: Some(super::name(&"\"".repeat(crate::AccountName::MAX_BYTES))),
        ghost: Some(content(i32::MAX)),
        score: Some(u32::MAX - 1),
        account: crate::EntityId::new(crate::EntityId::MAX),
    };
    let widest = BracketInfo { pot: u32::MAX, top: quotes.clone(), bottom: quotes };
    let worst = Notification::EventOver(EventBrackets { event: event(u32::MAX), brackets: vec![widest; MAX_BRACKETS] });
    let queued = |seq: u64| Queued { seq, notification: worst.clone() };
    let full = Pushed { items: (MAX_SEQ - MAX_PUSHED_ITEMS as u64 + 1..=MAX_SEQ).map(queued).collect() };
    let written = full.to_json().expect("a full queue is written");
    assert!(written.len() <= MAX_PUSHED_BYTES, "{}", written.len());
    assert_eq!(Pushed::from_json(&written).ok().as_ref(), Some(&full));
    let one = serde_json::to_vec(&queued(MAX_SEQ)).expect("writes").len();
    let notification = worst.to_json().expect("writes").len();
    let most =
        MAX_PUSHED_ITEMS * (notifications::MAX_NOTIFICATION_BYTES + one - notification) + MAX_PUSHED_ITEMS - 1 + 12;
    assert_eq!(most, 1_513_211, "the PORT(choice) at MAX_PUSHED_BYTES names this size");
    assert!(most <= MAX_PUSHED_BYTES);
    let mut over = full.clone();
    over.items.insert(0, queued(1));
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    let mut falling = full.clone();
    falling.items.swap(0, 1);
    assert!(matches!(reason(&falling), Reason::Inconsistent(_)));
    assert_eq!(reason(&Pushed { items: vec![queued(0)] }), Reason::OutOfRange);
    refuses_unknown_field(&full, &[]);
    refuses_unknown_field(&full, &["items", "0"]);
    let mut long = written;
    long.extend(std::iter::repeat_n(b' ', MAX_PUSHED_BYTES));
    assert!(Pushed::from_json(&long).is_err(), "longer than the part's bound");
    assert_eq!(Pushed::from_json(b"{\"items\":[]}").ok(), Some(Pushed::default()));
}

#[test]
fn an_event_info_notification_keeps_the_records_bounds() {
    let info = |pool: i64, players: u32| {
        Notification::EventInfoUpdated(EventInfo { event: event(3), pool, players, h2h_members: None })
    };
    assert_eq!(info(MAX_POOL, MAX_PLAYERS).validate(), Ok(()));
    assert_eq!(info(0, 0).validate(), Ok(()));
    for bad in [info(-1, 1), info(MAX_POOL + 1, 1), info(1, MAX_PLAYERS + 1)] {
        assert!(bad.validate().is_err(), "{bad:?}");
        assert!(bad.to_json().is_err(), "an invalid notification is never written: {bad:?}");
    }
}

#[test]
fn the_head_to_head_riders_of_3_02() {
    let tu302 = EventInfo { event: event(3), pool: 0, players: 4, h2h_members: Some(2) };
    let disc = EventInfo { h2h_members: None, ..tu302 };
    for info in [tu302, disc] {
        let notification = Notification::EventInfoUpdated(info);
        let json = notification.to_json().expect("writes");
        assert_eq!(Notification::from_json(&json).expect("reads"), notification);
        let text = String::from_utf8(json).expect("utf-8");
        assert_eq!(text.contains(r#""h2h_members":2"#), info.h2h_members.is_some(), "{text}");
        assert_eq!(text.contains("h2h_members"), info.h2h_members.is_some(), "the disc's names no H2HM: {text}");
    }
    let read = Notification::from_json(br#"{"event_info_updated":{"event":3,"pool":0,"players":4}}"#);
    assert_eq!(read.expect("reads"), Notification::EventInfoUpdated(disc));
    use crate::build::ClientBuild;
    let queued = Notification::EventInfoUpdated(tu302);
    assert_eq!(queued.clone().in_build(ClientBuild::Tu302), queued);
    for build in [ClientBuild::Disc, ClientBuild::Tu102] {
        assert_eq!(queued.clone().in_build(build), Notification::EventInfoUpdated(disc), "{build:?}");
    }
    let other = Notification::EventLastCall(EventRef { event: event(3) });
    assert_eq!(other.clone().in_build(ClientBuild::Disc), other, "every other notification as it is");
    let request = EventRequest { event: event(9) };
    let record = EventData { h2h_members: Some(5), ..event_data(9) };
    round_trip::<QueryEvent>(&request, &record);
    round_trip::<QueryPublicEvents>(
        &QueryPublicEventsRequest { tracks: vec![record.track] },
        &PublicEvents { events: vec![record.clone(), event_data(2)] },
    );
    round_trip::<CreateEvent>(&create_event(), &CreateEventResponse { event: record.clone(), joined: true });
    let json = serde_json::to_string(&record).expect("json");
    assert!(json.contains(r#""h2h_members":5"#), "{json}");
    assert!(!serde_json::to_string(&event_data(9)).expect("json").contains("h2h_members"));
    let state = CompetingState { h2h_members: Some(1), ..competing() };
    round_trip::<StartCompeting>(&StartCompetingRequest { event: event(9), unk_res: false }, &state);
    round_trip::<PostResult>(&PostResultRequest { event: event(9), score: 1, unk_flag: true, ghost: -1 }, &state);
    assert_eq!(
        Notification::EventInfoUpdated(EventInfo { h2h_members: Some(MAX_PLAYERS), ..tu302 }).validate(),
        Ok(())
    );
    let over = Notification::EventInfoUpdated(EventInfo { h2h_members: Some(MAX_PLAYERS + 1), ..tu302 });
    assert_eq!(reason(&over), Reason::OutOfRange);
    assert!(over.to_json().is_err(), "an invalid notification is never written");
    assert_eq!(reason(&EventData { h2h_members: Some(MAX_PLAYERS + 1), ..event_data(9) }), Reason::OutOfRange);
    assert_eq!(reason(&CompetingState { h2h_members: Some(MAX_PLAYERS + 1), ..competing() }), Reason::OutOfRange);
    let bad = br#"{"event_info_updated":{"event":3,"pool":0,"players":4,"h2h_members":-1}}"#;
    assert!(Notification::from_json(bad).is_err(), "a uint32");
}
