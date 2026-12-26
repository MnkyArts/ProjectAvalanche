use super::{fits, id, reason, refuses_unknown_field, round_trip, worst_name};
use crate::notifications::{MAX_NOTIFICATION_BYTES, Notification};
use crate::useridentification::{
    LookupUsers, LookupUsersRequest, MAX_LOOKUP_USERS, UserAdded, UserDataEntry, UserDataResponse, UserRemoved,
    UserStatus,
};
use crate::{Component, Endpoint, Reason, Validate};

fn entry(n: u64, flags: u32) -> UserDataEntry {
    UserDataEntry { entity: id(n), name: worst_name(n as usize), flags, data: Default::default() }
}

fn asked(ids: &[u64]) -> LookupUsersRequest {
    LookupUsersRequest { users: ids.iter().map(|&n| id(n)).collect() }
}

#[test]
fn the_lookup_round_trips_and_its_largest_bodies_fit() {
    let top = i64::MAX as u64;
    let request = LookupUsersRequest { users: (0..MAX_LOOKUP_USERS as u64).map(|n| id(top - n)).collect() };
    let answer = UserDataResponse {
        users: (0..MAX_LOOKUP_USERS as u64)
            .map(|n| UserDataEntry {
                entity: id(top - n),
                name: worst_name(n as usize),
                flags: u32::MAX,
                data: Default::default(),
            })
            .collect(),
    };
    round_trip::<LookupUsers>(&request, &answer);
    refuses_unknown_field::<LookupUsersRequest>(&request, &[]);
    refuses_unknown_field::<UserDataResponse>(&answer, &[]);
    refuses_unknown_field::<UserDataResponse>(&answer, &["users", "0"]);
    fits(&request, LookupUsers::MAX_REQUEST_BYTES);
    fits(&answer, LookupUsers::MAX_RESPONSE_BYTES);
    assert_eq!(answer.answers(&request), Ok(()));
    assert_eq!(LookupUsers::PATH, "/v1/useridentification/lookupUsers");
    assert_eq!(LookupUsers::TIMEOUT_MS, 10_000, "li r27,0x2710 at 0x82C0D8AC");
}

#[test]
fn the_lookup_keeps_its_limits() {
    let empty = LookupUsersRequest { users: Vec::new() };
    assert_eq!(reason(&empty), Reason::TooFew { min: 1, got: 0 });
    let over = LookupUsersRequest { users: (1..=MAX_LOOKUP_USERS as u64 + 1).map(id).collect() };
    assert_eq!(reason(&over), Reason::TooMany { max: MAX_LOOKUP_USERS, got: MAX_LOOKUP_USERS + 1 });
    assert_eq!(reason(&asked(&[4, 5, 4])), Reason::Inconsistent("a value is listed twice"));
    assert!(serde_json::from_str::<LookupUsersRequest>(r#"{"users":[0]}"#).is_err(), "ids from 1");
    assert!(serde_json::from_str::<LookupUsersRequest>(r#"{"users":[9223372036854775808]}"#).is_err());
    assert!(serde_json::from_str::<LookupUsersRequest>(r#"{"type":2,"users":[1]}"#).is_err(), "no LTYP");
    let over = UserDataResponse { users: (1..=MAX_LOOKUP_USERS as u64 + 1).map(|n| entry(n, 3)).collect() };
    assert_eq!(reason(&over), Reason::TooMany { max: MAX_LOOKUP_USERS, got: MAX_LOOKUP_USERS + 1 });
    let twice = UserDataResponse { users: vec![entry(2, 3), entry(2, 0)] };
    assert_eq!(reason(&twice), Reason::Inconsistent("a value is listed twice"));
    let none = UserDataResponse { users: Vec::new() };
    assert_eq!(none.validate(), Ok(()));
    let bad = |json: &str| serde_json::from_str::<UserDataResponse>(json).is_err();
    assert!(bad(r#"{"users":[{"entity":1,"name":"","flags":3}]}"#), "a name is never empty");
    assert!(bad(r#"{"users":[{"entity":1,"name":"seventeen_bytes_x","flags":3}]}"#));
    assert!(bad(r#"{"users":[{"entity":1,"name":"a\u0007","flags":3}]}"#), "no control characters");
    assert!(bad(r#"{"users":[{"entity":1,"name":"ann","flags":4294967296}]}"#), "FLGS is 32 bits");
    assert!(bad(r#"{"users":[{"entity":1,"name":"ann","flags":-1}]}"#));
    assert!(bad(r#"{"users":[{"entity":1,"name":"ann"}]}"#), "FLGS is named");
}

#[test]
fn an_answer_names_only_users_the_request_named() {
    let request = asked(&[2, 3, 4]);
    assert_eq!(UserDataResponse { users: vec![entry(4, 3), entry(2, 0)] }.answers(&request), Ok(()));
    assert_eq!(UserDataResponse { users: Vec::new() }.answers(&request), Ok(()), "a user may be missing");
    let stray = UserDataResponse { users: vec![entry(2, 3), entry(9, 3)] };
    let refused = stray.answers(&request).expect_err("a user not asked for");
    assert_eq!(refused.reason, Reason::Inconsistent("a user the request did not name"));
    let more = UserDataResponse { users: vec![entry(2, 3), entry(3, 3), entry(4, 3), entry(5, 3)] };
    let refused = more.answers(&request).expect_err("more entries than asked");
    assert_eq!(refused.reason, Reason::TooMany { max: 3, got: 4 });
}

#[test]
fn the_three_notifications_round_trip_on_their_lanes() {
    let all = [
        (
            Notification::UserAdded(UserAdded {
                entity: id(i64::MAX as u64),
                name: worst_name(1),
                data: Default::default(),
            }),
            2,
            "user_added",
        ),
        (Notification::UserRemoved(UserRemoved { entity: id(i64::MAX as u64) }), 3, "user_removed"),
        (Notification::UserUpdated(UserStatus { entity: id(i64::MAX as u64), flags: u32::MAX }), 5, "user_updated"),
    ];
    for (notification, lane, kind) in &all {
        assert_eq!(notification.component(), Component::UserSessions);
        assert_eq!(notification.id(), *lane);
        assert_eq!(notification.kind(), *kind);
        let bytes = notification.to_json().expect("writes");
        assert!(bytes.len() <= MAX_NOTIFICATION_BYTES);
        assert_eq!(Notification::from_json(&bytes).ok().as_ref(), Some(notification));
        let json = serde_json::to_value(notification).expect("writes");
        assert_eq!(json.as_object().and_then(|o| o.keys().next().cloned()).as_deref(), Some(*kind));
    }
    refuses_unknown_field::<UserAdded>(
        &UserAdded { entity: id(1), name: worst_name(1), data: Default::default() },
        &[],
    );
    refuses_unknown_field::<UserRemoved>(&UserRemoved { entity: id(1) }, &[]);
    refuses_unknown_field::<UserStatus>(&UserStatus { entity: id(1), flags: 3 }, &[]);
    let bad = |json: &str| Notification::from_json(json.as_bytes()).is_err();
    assert!(bad(r#"{"user_added":{"entity":1,"name":""}}"#), "a name is never empty");
    assert!(bad(r#"{"user_added":{"entity":0,"name":"ann"}}"#), "ids from 1");
    assert!(bad(r#"{"user_removed":{"entity":1,"name":"ann"}}"#), "BUID alone");
    assert!(bad(r#"{"user_updated":{"entity":1}}"#), "FLGS is named");
    assert!(bad(r#"{"user_updated":{"entity":1,"flags":4294967296}}"#));
    assert!(bad(r#"{"user_session_disconnected":{"reason":0}}"#), "not carried");
}
