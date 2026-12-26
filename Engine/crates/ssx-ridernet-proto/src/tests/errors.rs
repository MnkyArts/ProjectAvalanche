use crate::error::{
    AssociationListsError, AuthenticationError, BigWorldError, COMPONENT_ERROR_STATUS, ERR_SYSTEM, ERR_TIMEOUT,
    ErrorAnswer, ErrorCode, LiveEventsError, MAX_CODE, MAX_ERROR_BODY, MAX_MESSAGE, MAX_REASON, Refusal, Suspension,
    UserSessionsError, UtilError, code,
};
use crate::{Component, DecodeError};

fn every_code() -> Vec<ErrorCode> {
    let refusals = Refusal::ALL.iter().map(|r| ErrorCode::from(*r));
    let live = LiveEventsError::ALL.iter().map(|e| ErrorCode::from(*e));
    let util = UtilError::ALL.iter().map(|e| ErrorCode::from(*e));
    let lists = AssociationListsError::ALL.iter().map(|e| ErrorCode::from(*e));
    let users = UserSessionsError::ALL.iter().map(|e| ErrorCode::from(*e));
    let auth = AuthenticationError::ALL.iter().map(|e| ErrorCode::from(*e));
    let bigworld = BigWorldError::ALL.iter().map(|e| ErrorCode::from(*e));
    refusals.chain(live).chain(util).chain(lists).chain(users).chain(auth).chain(bigworld).collect()
}

#[test]
fn every_code_has_one_name_and_reads_back() {
    let codes = every_code();
    assert_eq!(codes.len(), 11 + 16 + 1 + 17 + 1 + 1 + 5);
    let mut names: Vec<&str> = codes.iter().map(|c| c.name()).collect();
    for name in &names {
        assert!(!name.is_empty() && name.len() <= MAX_CODE, "{name}");
        assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'), "{name}");
    }
    for code in &codes {
        assert_eq!(ErrorCode::from_name(code.name()), Some(*code));
        let json = serde_json::to_string(code).expect("writes");
        assert_eq!(json, format!("\"{}\"", code.name()));
        assert_eq!(serde_json::from_str::<ErrorCode>(&json).ok(), Some(*code));
    }
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), codes.len(), "every name once");
    for unknown in ["teapot", "", "Bad_Request", "bad_request ", "liveevents_err_"] {
        assert_eq!(ErrorCode::from_name(unknown), None, "{unknown:?}");
        assert!(serde_json::from_str::<ErrorCode>(&format!("{unknown:?}")).is_err(), "{unknown:?}");
    }
    assert!(serde_json::from_str::<ErrorCode>("7").is_err());
    assert_eq!(code::FORBIDDEN, "forbidden");
    assert_eq!(ErrorCode::from_name(code::BAD_REQUEST), Some(ErrorCode::Refused(Refusal::BadRequest)));
}

#[test]
fn decoded_errors_carry_their_blaze_codes_and_refusals_err_system() {
    assert_eq!(UtilError::UssRecordNotFound.blaze_code(), 0x00C8_0009);
    assert_eq!(UtilError::UssRecordNotFound.name(), "util_uss_record_not_found");
    assert_eq!(LiveEventsError::EventFull.blaze_code(), 0x000B_0800);
    assert_eq!(LiveEventsError::PermissionDenied.blaze_code(), 0x001E_0800);
    assert_eq!(LiveEventsError::InvalidPlayerStateAction.name(), "liveevents_err_invalid_player_state_action");
    for error in LiveEventsError::ALL {
        assert_eq!(error.blaze_code() & 0xFFFF, u32::from(Component::LiveEvents.key()), "{error:?}");
        assert_eq!(ErrorCode::from(*error).component(), Some(Component::LiveEvents));
    }
    assert_eq!(UtilError::UssRecordNotFound.blaze_code() & 0xFFFF, u32::from(Component::Util.key()));
    for (k, error) in AssociationListsError::ALL.iter().enumerate() {
        assert_eq!(error.blaze_code(), ((k as u32 + 1) << 16) | 0x19, "{error:?}");
        assert_eq!(ErrorCode::from(*error).component(), Some(Component::AssociationLists));
        assert!(error.name().starts_with("associationlist_err_"), "{error:?}");
    }
    assert_eq!(AssociationListsError::UserNotFound.name(), "associationlist_err_user_not_found");
    assert_eq!(AssociationListsError::PairedListIsFullOrTooManyUsers.blaze_code(), 0x0011_0019);
    assert_eq!(UserSessionsError::UserNotFound.blaze_code(), 0x0001_7802);
    assert_eq!(UserSessionsError::UserNotFound.name(), "user_err_user_not_found");
    assert_eq!(ErrorCode::from(UserSessionsError::UserNotFound).component(), Some(Component::UserSessions));
    assert_eq!(AuthenticationError::Banned.blaze_code(), 0x002B_0001);
    assert_eq!(AuthenticationError::Banned.name(), "auth_err_banned");
    assert_eq!(ErrorCode::from(AuthenticationError::Banned).component(), Some(Component::Authentication));
    assert_eq!(ErrorCode::from(AuthenticationError::Banned).status(), COMPONENT_ERROR_STATUS);
    for refusal in Refusal::ALL {
        assert_eq!(ErrorCode::from(refusal).blaze_code(), ERR_SYSTEM, "{refusal:?}");
        assert_eq!(ErrorCode::from(refusal).component(), None);
    }
    assert!(every_code().iter().all(|c| c.blaze_code() != 0), "0 is success");
    assert_eq!((ERR_SYSTEM, ERR_TIMEOUT), (0x4001_0000, 0x4005_0000));
}

#[test]
fn statuses_follow_from_the_codes() {
    let statuses: Vec<(Refusal, u16)> = Refusal::ALL.iter().map(|r| (*r, r.status())).collect();
    use Refusal::*;
    assert_eq!(
        statuses,
        [
            (BadRequest, 400),
            (TooLarge, 413),
            (UnsupportedType, 415),
            (Unauthorized, 401),
            (Forbidden, 403),
            (NotFound, 404),
            (MethodNotAllowed, 405),
            (RateLimited, 429),
            (Busy, 503),
            (Forwarded, 400),
            (Internal, 500),
        ]
    );
    assert_eq!(ErrorCode::from(LiveEventsError::EventFull).status(), COMPONENT_ERROR_STATUS);
    assert_eq!(ErrorCode::from(UtilError::UssRecordNotFound).status(), 422);
    assert_eq!(ErrorCode::from(AssociationListsError::InvalidUser).status(), 422);
    assert_eq!(ErrorCode::from(UserSessionsError::UserNotFound).status(), 422);
    for status in [401, 502, 503, 504] {
        assert_ne!(COMPONENT_ERROR_STATUS, status);
    }
}

#[test]
fn answers_are_read_strictly() {
    let ok = ErrorAnswer::from_json(br#"{"code":"rate_limited","message":"too many requests"}"#).expect("reads");
    assert_eq!((ok.code, ok.message.as_str()), (ErrorCode::Refused(Refusal::RateLimited), "too many requests"));
    let game = ErrorAnswer::from_json(br#"{"code":"liveevents_err_event_full","message":""}"#).expect("reads");
    assert_eq!(game.blaze_code(), 0x000B_0800);
    for bad in [
        &br#"{"code":"Rate","message":""}"#[..],
        br#"{"code":"","message":""}"#,
        br#"{"code":"teapot","message":""}"#,
        br#"{"code":"x","message":"a\nb"}"#,
        br#"{"code":"busy","message":"a\nb"}"#,
        br#"{"code":"busy","message":"\u0085"}"#,
        br#"{"code":"busy","message":"","more":1}"#,
        br#"{"code":"busy","message":"","code":"busy"}"#,
        br#"{"code":"busy"}"#,
        br#"{"message":""}"#,
        br#"{"code":7,"message":""}"#,
        br#"{"code":"busy","message":""} {}"#,
        b"not json",
        b"",
    ] {
        assert!(ErrorAnswer::from_json(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
    let long = format!(r#"{{"code":"busy","message":"{}"}}"#, "a".repeat(MAX_MESSAGE + 1));
    assert!(matches!(ErrorAnswer::from_json(long.as_bytes()), Err(DecodeError::Invalid(_))));
    let most = format!(r#"{{"code":"busy","message":"{}"}}"#, "a".repeat(MAX_MESSAGE));
    assert!(ErrorAnswer::from_json(most.as_bytes()).is_ok());
    let padded = format!(r#"{{"code":"busy","message":""}}{}"#, " ".repeat(MAX_ERROR_BODY));
    assert!(matches!(ErrorAnswer::from_json(padded.as_bytes()), Err(DecodeError::TooLarge { .. })));
}

#[test]
fn any_text_makes_a_valid_answer_that_fits() {
    let answer = ErrorAnswer::new(Refusal::BadRequest, "line one\nline two\u{7}");
    assert_eq!(answer.message, "line one line two ");
    let ugly = "\"".repeat(MAX_MESSAGE + 10);
    let longest = every_code().iter().map(|c| c.name().len()).max().unwrap_or(0);
    assert_eq!(longest, 58, "associationlist_err_paired_list_modification_not_supported, the PORT(choice) at MAX_CODE");
    let worst = every_code().into_iter().find(|c| c.name().len() == longest);
    let answer = ErrorAnswer::new(worst.unwrap_or(ErrorCode::Refused(Refusal::Internal)), &ugly);
    assert_eq!(answer.message.len(), MAX_MESSAGE);
    let bytes = answer.to_json().expect("the largest answer fits");
    assert!(bytes.len() <= MAX_ERROR_BODY, "{}", bytes.len());
    assert_eq!(ErrorAnswer::from_json(&bytes).ok(), Some(answer));
    let wide = "é".repeat(MAX_MESSAGE);
    let answer = ErrorAnswer::new(Refusal::Internal, &wide);
    assert_eq!(answer.message.len(), MAX_MESSAGE);
    assert!(answer.message.chars().all(|c| c == 'é'));
    let odd = format!("x{wide}");
    assert_eq!(ErrorAnswer::new(Refusal::Internal, &odd).message.len(), MAX_MESSAGE - 1);
    let raw = ErrorAnswer { code: ErrorCode::Refused(Refusal::Busy), message: "a\tb".into(), suspension: None };
    assert!(raw.to_json().is_err());
    assert_eq!(ErrorAnswer::new(Refusal::Busy, "x").to_string(), "busy: x");
}

#[test]
fn only_a_ban_carries_its_suspension() {
    let timed = Suspension { reason: "spam on walls".into(), until: Some(1_900_000_000) };
    let answer = ErrorAnswer::suspended(timed.clone(), "the account is suspended");
    let bytes = answer.to_json().expect("written");
    assert_eq!(ErrorAnswer::from_json(&bytes).ok(), Some(answer));
    let forever = ErrorAnswer::suspended(Suspension { reason: "cheating".into(), until: None }, "x");
    let text = String::from_utf8(forever.to_json().expect("written")).unwrap_or_default();
    assert!(text.contains(r#""until":null"#), "{text}");
    assert_eq!(ErrorAnswer::from_json(text.as_bytes()).ok(), Some(forever));
    let bare = br#"{"code":"auth_err_banned","message":"x"}"#;
    assert!(ErrorAnswer::from_json(bare).is_err());
    let other = br#"{"code":"busy","message":"x","suspension":{"reason":"r","until":null}}"#;
    assert!(ErrorAnswer::from_json(other).is_err());
    for bad in [
        r#"{"code":"auth_err_banned","message":"x","suspension":{"reason":"","until":null}}"#,
        r#"{"code":"auth_err_banned","message":"x","suspension":{"reason":"a\u0007","until":null}}"#,
        r#"{"code":"auth_err_banned","message":"x","suspension":{"reason":"r","until":0}}"#,
        r#"{"code":"auth_err_banned","message":"x","suspension":{"reason":"r","until":null,"by":"x"}}"#,
    ] {
        assert!(ErrorAnswer::from_json(bad.as_bytes()).is_err(), "{bad}");
    }
    let raw = ErrorAnswer { suspension: Some(timed), ..ErrorAnswer::new(Refusal::Busy, "x") };
    assert!(raw.to_json().is_err());
    let reason = "\"".repeat(MAX_REASON);
    let largest = ErrorAnswer::suspended(Suspension { reason, until: Some(i64::MAX) }, &"\"".repeat(MAX_MESSAGE));
    let bytes = largest.to_json().expect("the largest ban fits");
    assert!(bytes.len() <= MAX_ERROR_BODY, "{}", bytes.len());
}
