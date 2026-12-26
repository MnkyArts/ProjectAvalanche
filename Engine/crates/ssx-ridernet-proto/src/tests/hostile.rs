use crate::activityfeed::GetWallPosts;
use crate::geocache::SetGeoCacheData;
use crate::liveevents::{EventData, QueryEvent, TimingPingResponse};
use crate::stats::GetStatsByGroupAsync;
use crate::{DecodeError, Endpoint, Reason, decode_request, decode_response};

fn json_error<T: std::fmt::Debug>(result: Result<T, DecodeError>) -> String {
    match result {
        Err(DecodeError::Json(error)) => error.to_string(),
        other => panic!("not refused by serde_json: {other:?}"),
    }
}

fn invalid<T: std::fmt::Debug>(result: Result<T, DecodeError>) -> Reason {
    match result {
        Err(DecodeError::Invalid(invalid)) => invalid.reason,
        other => panic!("not refused by the checks: {other:?}"),
    }
}

const BOARD: &str = r#"{"entities":[1,2],"track":16909060}"#;

#[test]
fn a_valid_body_reads() {
    assert!(decode_request::<GetStatsByGroupAsync>(BOARD.as_bytes()).is_ok());
}

#[test]
fn wrong_types_are_refused() {
    for body in [
        r#"{"entities":["1"],"track":16909060}"#,
        r#"{"entities":[1.0],"track":16909060}"#,
        r#"{"entities":1,"track":16909060}"#,
        r#"{"entities":[1],"track":"16909060"}"#,
        r#"{"entities":[1],"track":null}"#,
        r#"{"entities":[1],"track":true}"#,
        r#"{"entities":[1]}"#,
        r#"[1,16909060]"#,
        r#""a string""#,
        r#"null"#,
    ] {
        let message = json_error(decode_request::<GetStatsByGroupAsync>(body.as_bytes()));
        assert!(!message.is_empty(), "{body}");
    }
}

#[test]
fn numbers_out_of_range_are_refused() {
    for body in [
        r#"{"entities":[1],"track":4294967296}"#,
        r#"{"entities":[1],"track":-1}"#,
        r#"{"entities":[18446744073709551616],"track":1}"#,
        r#"{"entities":[1e400],"track":1}"#,
        r#"{"entities":[1],"track":1e3}"#,
        r#"{"entities":[NaN],"track":1}"#,
        r#"{"entities":[Infinity],"track":1}"#,
        r#"{"entities":[0],"track":1}"#,
        r#"{"entities":[9223372036854775808],"track":1}"#,
    ] {
        json_error(decode_request::<GetStatsByGroupAsync>(body.as_bytes()));
    }
    let place = |x: &str| {
        format!(
            r#"{{"group":{{"kind":"normal","track_key":1,"drop_id":1,"option_1":0,"option_2":0,"flags":[{{"x":{x},"y":0,"z":0}}],"equipment":null}}}}"#
        )
    };
    assert!(decode_request::<SetGeoCacheData>(place("1.5").as_bytes()).is_ok());
    assert_eq!(invalid(decode_request::<SetGeoCacheData>(place("1e39").as_bytes())), Reason::NotFinite);
    assert_eq!(invalid(decode_request::<SetGeoCacheData>(place("-3.5e38").as_bytes())), Reason::NotFinite);
    json_error(decode_request::<SetGeoCacheData>(place("1e400").as_bytes()));
}

#[test]
fn deep_nesting_is_refused() {
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    let message = serde_json::from_str::<serde_json::Value>(&deep).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(message.contains("recursion limit"), "serde_json stops at 128 levels: {message}");
    let body = format!(r#"{{"entities":{deep},"track":1}}"#);
    json_error(decode_request::<GetStatsByGroupAsync>(body.as_bytes()));
    let body = format!(r#"{{"remaining_ms":{deep}}}"#);
    json_error(crate::command::decode::<TimingPingResponse>(body.as_bytes(), usize::MAX));
    let body = format!(r#"{{"unknown":{deep}}}"#);
    json_error(crate::command::decode::<TimingPingResponse>(body.as_bytes(), usize::MAX));
}

#[test]
fn bad_text_is_refused() {
    let event = |name: &str| {
        format!(
            r#"{{"event":1,"name":"{name}","settings":[],"win":{{"score":"time","sort":"ascending"}},"track":1,"duration_ms":1,"ride_cost":0,"entry_fee":0,"unk_matt":0,"presentation":"default","max_gear_level":0,"network":"everyone","pool":0,"players":0,"ends_at":0}}"#
        )
    };
    assert!(decode_response::<QueryEvent>(event("Ok").as_bytes()).is_ok());
    let message = json_error(decode_response::<QueryEvent>(event(r"\ud800").as_bytes()));
    assert!(message.contains("escape"), "a lone high surrogate: {message}");
    json_error(decode_response::<QueryEvent>(event(r"\udc00x").as_bytes()));
    json_error(decode_response::<QueryEvent>(event(r"\x41").as_bytes()));
    let mut raw = event("AB").into_bytes();
    let at = raw.windows(2).position(|pair| pair == b"AB").unwrap_or_default();
    raw[at] = 0xFF;
    raw[at + 1] = 0xFE;
    json_error(decode_response::<QueryEvent>(&raw));
    assert_eq!(invalid(decode_response::<QueryEvent>(event(r"\u0007").as_bytes())), Reason::ControlCharacter);
    assert_eq!(invalid(decode_response::<QueryEvent>(event(r"\u009b").as_bytes())), Reason::ControlCharacter);
    let parsed: Result<EventData, _> = serde_json::from_str(&event(r"\u00e9t\u00e9"));
    assert_eq!(parsed.map(|event| event.name).ok().as_deref(), Some("été"), "valid escapes read");
}

#[test]
fn duplicates_and_trailing_bytes_are_refused() {
    let message = json_error(decode_request::<GetStatsByGroupAsync>(br#"{"entities":[1],"track":1,"track":2}"#));
    assert!(message.contains("duplicate field"), "a struct field twice: {message}");
    let valid = r#"{"wall":1,"types":["like_it"],"unk_stat":0,"page_size":10,"page":0}"#;
    assert!(decode_request::<GetWallPosts>(valid.as_bytes()).is_ok());
    let two_variants = r#"{"post":{"like_it":{"drop":1,"mode":3},"geotag_placed":{"drop":1,"mode":3}},"targets":[]}"#;
    json_error(decode_request::<crate::activityfeed::PostToWall>(two_variants.as_bytes()));
    let message = json_error(decode_request::<GetStatsByGroupAsync>(format!("{BOARD} {{}}").as_bytes()));
    assert!(message.contains("trailing"), "{message}");
    json_error(decode_request::<GetStatsByGroupAsync>(b""));
    json_error(decode_request::<GetStatsByGroupAsync>(&BOARD.as_bytes()[..BOARD.len() - 1]));
    assert!(decode_request::<GetStatsByGroupAsync>(format!(" \n{BOARD}\t ").as_bytes()).is_ok(), "whitespace");
}

#[test]
fn oversized_bodies_are_not_parsed() {
    let mut body = BOARD.as_bytes().to_vec();
    body.resize(GetStatsByGroupAsync::MAX_REQUEST_BYTES, b' ');
    assert!(decode_request::<GetStatsByGroupAsync>(&body).is_ok(), "at the limit");
    body.push(b' ');
    match decode_request::<GetStatsByGroupAsync>(&body) {
        Err(DecodeError::TooLarge { max, got }) => {
            assert_eq!(
                (max, got),
                (GetStatsByGroupAsync::MAX_REQUEST_BYTES, GetStatsByGroupAsync::MAX_REQUEST_BYTES + 1)
            );
        }
        other => panic!("{other:?}"),
    }
    let huge = vec![b'['; 16 << 20];
    assert!(matches!(decode_response::<QueryEvent>(&huge), Err(DecodeError::TooLarge { .. })));
}
