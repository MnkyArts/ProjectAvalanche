use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::error::AuthError;
use crate::issuer::Issuer;
use crate::loopback::{Callback, Expect, Outcome, Page, judge, response};
use crate::session::Session;
use crate::token::{Failure, read_answer};
use crate::{discovery, id_token};

const ISSUER: &str = "https://account.projavalanche.com/realms/community";

#[test]
fn an_issuer_is_https_or_a_development_builds_loopback_written_as_it_reads() {
    for fine in [ISSUER, "https://a.example/realms/x", "http://127.0.0.1:8180/realms/community", "http://[::1]:9/r"] {
        assert!(Issuer::at(fine).is_ok(), "{fine}");
    }
    for bad in [
        "http://account.projavalanche.com/realms/community",
        "http://192.168.1.2:8080/realms/community",
        "ftp://a.example/r",
        "https://user@a.example/r",
        "https://a.example/r?x=1",
        "https://a.example/r#x",
        "https://a.example/r/",
        "https://A.example/r",
        "https://a.example:443/r",
        "https://a.example/r s",
        "not an address",
    ] {
        assert!(Issuer::at(bad).is_err(), "{bad}");
    }
    let issuer = Issuer::at(ISSUER).expect("the project's");
    assert!(issuer.is_official());
    assert_eq!(issuer.account_console(), format!("{ISSUER}/account"));
}

fn document(issuer: &str, edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let mut doc = serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/protocol/openid-connect/auth"),
        "token_endpoint": format!("{issuer}/protocol/openid-connect/token"),
        "revocation_endpoint": format!("{issuer}/protocol/openid-connect/revoke"),
        "response_types_supported": ["code", "id_token"],
        "code_challenge_methods_supported": ["plain", "S256"],
    });
    edit(&mut doc);
    doc.to_string().into_bytes()
}

#[test]
fn a_discovery_document_must_name_this_issuer_and_endpoints_on_its_origin() {
    let issuer = Issuer::at(ISSUER).expect("the project's");
    let e = discovery::read(&issuer, &document(ISSUER, |_| {})).expect("Keycloak's");
    assert_eq!(e.token.as_str(), format!("{ISSUER}/protocol/openid-connect/token"));
    let refused = |edit: fn(&mut serde_json::Value)| discovery::read(&issuer, &document(ISSUER, edit)).is_err();
    assert!(refused(|d| d["issuer"] = "https://account.projavalanche.com/realms/master".into()));
    assert!(refused(|d| d["token_endpoint"] = "https://evil.example/realms/community/token".into()));
    assert!(refused(|d| d["token_endpoint"] = "http://account.projavalanche.com/realms/community/token".into()));
    assert!(refused(|d| d["token_endpoint"] = "https://account.projavalanche.com:8443/token".into()));
    assert!(refused(|d| d["authorization_endpoint"] = "https://x@account.projavalanche.com/auth".into()));
    assert!(refused(|d| d["authorization_endpoint"] = "https://account.projavalanche.com/auth?a=b".into()));
    assert!(refused(|d| d["code_challenge_methods_supported"] = serde_json::json!(["plain"])));
    assert!(refused(|d| d["response_types_supported"] = serde_json::json!(["id_token"])));
    assert!(refused(|d| d["revocation_endpoint"] = serde_json::Value::Null));
    assert!(discovery::read(&issuer, b"[1, 2").is_err());
    let none = document(ISSUER, |d| {
        d.as_object_mut().map(|o| o.remove("code_challenge_methods_supported"));
    });
    assert!(discovery::read(&issuer, &none).is_ok());
}

#[test]
fn token_answers_are_read_strictly() {
    let ok = br#"{"access_token":"a.b-c_d~e+f/g=","expires_in":300,"refresh_token":"r","token_type":"Bearer",
        "id_token":"x.y.z","scope":"openid offline_access","refresh_expires_in":0}"#;
    let t = read_answer(200, ok).map_err(|_| ()).expect("Keycloak's answer");
    assert_eq!((t.lifetime.as_secs(), t.access.as_str()), (300, "a.b-c_d~e+f/g="));
    for bad in [
        &br#"{"access_token":"a","expires_in":300,"token_type":"mac"}"#[..],
        br#"{"access_token":"a b","expires_in":300,"token_type":"Bearer"}"#,
        br#"{"access_token":"","expires_in":300,"token_type":"Bearer"}"#,
        br#"{"access_token":"a","token_type":"Bearer"}"#,
        br#"{"access_token":"a","expires_in":0,"token_type":"Bearer"}"#,
        br#"{"access_token":"a","expires_in":86401,"token_type":"Bearer"}"#,
        br#"{"access_token":"a","expires_in":300,"token_type":"Bearer","refresh_token":"r\n"}"#,
        b"not json",
    ] {
        assert!(matches!(read_answer(200, bad), Err(Failure::Other(AuthError::Malformed(_)))));
    }
    let long = format!(r#"{{"access_token":"{}","expires_in":300,"token_type":"Bearer"}}"#, "a".repeat(16 * 1024 + 1));
    assert!(read_answer(200, long.as_bytes()).is_err());
    let grant = br#"{"error":"invalid_grant","error_description":"Offline user session not found"}"#;
    assert!(matches!(read_answer(400, grant), Err(Failure::InvalidGrant(m)) if m.contains("Offline")));
    let other = br#"{"error":"invalid_client","error_description":"<script>\u0007"}"#;
    assert!(matches!(read_answer(401, other), Err(Failure::Other(AuthError::Refused(m))) if !m.contains('\u{7}')));
    assert!(matches!(read_answer(502, b"<html>"), Err(Failure::Other(AuthError::Malformed(_)))));
}

fn token(claims: &serde_json::Value, alg: &str) -> String {
    let header = URL_SAFE_NO_PAD.encode(format!(r#"{{"alg":"{alg}"}}"#));
    format!("{header}.{}.sig", URL_SAFE_NO_PAD.encode(claims.to_string()))
}

#[test]
fn id_tokens_are_checked_claim_by_claim() {
    let now = 1_800_000_000u64;
    let good = serde_json::json!({"iss": ISSUER, "aud": "avalanche-game", "sub": "id-1", "exp": now + 300,
        "iat": now, "nonce": "n", "preferred_username": "frosty"});
    let check = |c: &serde_json::Value, alg: &str, nonce: Option<&str>, at: u64| {
        id_token::check(&token(c, alg), ISSUER, "avalanche-game", nonce, at)
    };
    let who = check(&good, "RS256", Some("n"), now).expect("fine");
    assert_eq!((who.sub.as_str(), who.name.as_str()), ("id-1", "frosty"));
    assert!(check(&good, "RS256", Some("n"), now + 360).is_ok());
    assert!(matches!(check(&good, "RS256", Some("n"), now + 361), Err(AuthError::Clock)));
    assert!(check(&good, "RS256", None, now).is_ok());
    assert!(check(&good, "none", Some("n"), now).is_err());
    assert!(check(&good, "RS256", Some("m"), now).is_err());
    let with = |k: &str, v: serde_json::Value| {
        let mut c = good.clone();
        c[k] = v;
        c
    };
    for c in [
        with("iss", "https://account.projavalanche.com/realms/master".into()),
        with("aud", "account".into()),
        with("aud", serde_json::json!(["account", "avalanche-game"])),
        with("azp", "account".into()),
        with("iat", (now + 400).into()),
        with("sub", "".into()),
        with("sub", "a b".into()),
        with("preferred_username", "a\u{1}b".into()),
        with("preferred_username", serde_json::Value::Null),
    ] {
        assert!(check(&c, "RS256", Some("n"), now).is_err(), "{c}");
    }
    let mut both = with("aud", serde_json::json!(["account", "avalanche-game"]));
    both["azp"] = "avalanche-game".into();
    assert!(check(&both, "RS256", Some("n"), now).is_ok());
    for t in ["a.b", "a.b.c.d", "!!.@@.##"] {
        assert!(id_token::check(t, ISSUER, "avalanche-game", None, now).is_err());
    }
}

#[test]
fn a_session_file_is_read_strictly_and_never_shows_its_token() {
    let good =
        br#"{"format":1,"issuer":"https://a.example/r","client_id":"avalanche-game","refresh_token":"Zq9xSecret",
        "sub":"id-1","name":"frosty"}"#;
    let s = Session::parse(good).expect("fine");
    assert_eq!((s.sub.as_str(), s.name.as_str()), ("id-1", "frosty"));
    assert!(!format!("{s:?}").contains("Zq9x"));
    let bytes = s.to_bytes().expect("written");
    assert_eq!(Session::parse(&bytes).expect("read back").refresh_token.as_str(), "Zq9xSecret");
    assert!(matches!(Session::parse(br#"{"format":2,"later":true}"#), Err(AuthError::Newer(_))));
    let file = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut v: serde_json::Value = serde_json::from_slice(good).expect("JSON");
        edit(&mut v);
        v.to_string().into_bytes()
    };
    let damaged: Vec<Vec<u8>> = vec![
        file(&|v| v["x"] = 1.into()),
        file(&|v| v["issuer"] = "".into()),
        file(&|v| v["refresh_token"] = "Zq9x Secret".into()),
        file(&|v| v["sub"] = "".into()),
        file(&|v| v["format"] = 0.into()),
        b"{".to_vec(),
    ];
    for bad in &damaged {
        let e = Session::parse(bad).expect_err("damaged");
        assert!(matches!(&e, AuthError::File(m) if !m.contains("Zq9x")), "{e}");
    }
}

fn expect() -> Expect {
    Expect {
        state: "S".into(),
        issuer: "http://127.0.0.1:9/realms/community".into(),
        port: 4000,
        program: crate::Program::Launcher,
    }
}

fn head(target: &str) -> Vec<u8> {
    format!("GET {target} HTTP/1.1\r\nhOsT:  127.0.0.1:4000 \r\nUser-Agent: x").into_bytes()
}

#[test]
fn the_redirect_is_judged_by_its_state_then_its_code_or_error() {
    let (page, out) = judge(&head("/callback?state=S&session_state=x&code=abc"), &expect());
    assert!(matches!((page, out), (Page::Received, Outcome::Final(Ok(Callback::Code(c)))) if c.as_str() == "abc"));
    let (page, out) = judge(&head("/callback?error=access_denied&error_description=No+thanks%21&state=S"), &expect());
    assert_eq!(page, Page::NotSignedIn);
    assert!(matches!(out, Outcome::Final(Ok(Callback::Error { error, description: Some(d) }))
        if error == "access_denied" && d == "No thanks!"));
    let iss = "/callback?state=S&iss=http%3A%2F%2F127.0.0.1%3A9%2Frealms%2Fcommunity&code=abc";
    assert!(matches!(judge(&head(iss), &expect()).1, Outcome::Final(Ok(_))));
    for (target, page) in [
        ("/callback?state=T&code=abc", Page::Refused),
        ("/callback?code=abc", Page::Refused),
        ("/callback", Page::Refused),
        ("/callback?state=S&code=a&error=b", Page::NotSignedIn),
        ("/callback?state=S&code=a%0Ab", Page::NotSignedIn),
        ("/callback?state=S&error=a%0Ab", Page::NotSignedIn),
        ("/callback?state=S&code=abc&iss=https%3A%2F%2Fevil.example", Page::NotSignedIn),
        ("/Callback?state=S&code=abc", Page::NotFound),
        ("/callback/?state=S&code=abc", Page::NotFound),
        ("/callback?state=S&code=abc&code=abc", Page::Refused),
        ("/callback?state=S&code=%e2%82", Page::Refused),
        ("/callback?state=S&code=%4", Page::Refused),
        ("/callback?state=S&code=abc&", Page::Refused),
    ] {
        assert_eq!(judge(&head(target), &expect()).0, page, "{target}");
    }
    let many: String = (0..40).map(|i| format!("&x{i}=1")).collect();
    assert_eq!(judge(&head(&format!("/callback?state=S&code=a{many}")), &expect()).0, Page::Refused);
    assert_eq!(judge(b"GET /callback?state=S&code=a HTTP/1.1\r\nHost: 127.0.0.1:4001", &expect()).0, Page::BadRequest);
    assert_eq!(judge(b"GET /callback?state=S&code=a HTTP/1.1\nHost: 127.0.0.1:4000", &expect()).0, Page::BadRequest);
    assert_eq!(judge(b"GET  /callback HTTP/1.1\r\nHost: 127.0.0.1:4000", &expect()).0, Page::BadRequest);
    assert_eq!(
        judge(b"GET /callback?state=S&code=a HTTP/1.1\r\nHost: 127.0.0.1:4000\r", &expect()).0,
        Page::BadRequest
    );
    assert_eq!(judge(b"HEAD /callback HTTP/1.1\r\nHost: 127.0.0.1:4000", &expect()).0, Page::MethodNotAllowed);
}

#[test]
fn the_pages_are_fixed_words_with_strict_headers() {
    let programs = [crate::Program::Launcher, crate::Program::Game];
    for (page, program) in [Page::Received, Page::NotSignedIn, Page::Refused, Page::NotFound, Page::MethodNotAllowed]
        .into_iter()
        .flat_map(|page| programs.map(|program| (page, program)))
    {
        let text = String::from_utf8(response(page, program)).expect("UTF-8");
        let (head, body) = text.split_once("\r\n\r\n").expect("a head");
        let (back, other) = match program {
            crate::Program::Launcher => ("Go back to the launcher", "the game"),
            crate::Program::Game => ("Go back to the game", "the launcher"),
        };
        assert!(body.contains(back) && !body.contains(other), "{page:?} {program:?}: {body}");
        assert!(head.contains(&format!("Content-Length: {}", body.len())), "{head}");
        for h in ["Cache-Control: no-store", "Connection: close", "Referrer-Policy: no-referrer", "nosniff"] {
            assert!(head.contains(h), "{h}");
        }
        assert!(head.contains("Content-Security-Policy: default-src 'none'"));
        assert_eq!(head.contains("Allow: GET"), page == Page::MethodNotAllowed);
    }
}
