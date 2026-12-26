use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{Scratch, fake, issuer_of, refresh_token_in, sign_in};
use crate::testkit::{Authorize, Behaviour, IdFault, redirect_of};
use crate::{AuthError, SignIn, stored};

#[test]
fn the_whole_sign_in_writes_the_session_and_gives_the_account() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("whole");
    let account = sign_in(&fake, &folder).expect("signed in");
    assert_eq!(account.id(), "8d4c7e2a-1f3b-4c5d-9e6f-0a1b2c3d4e5f");
    assert_eq!(account.name(), "frosty");
    let counts = fake.counts();
    assert_eq!((counts.discovery, counts.authorizations, counts.exchanges), (1, 1, 1));
    let token = refresh_token_in(&folder);
    assert!(fake.is_alive(&token));
    let text = std::fs::read_to_string(folder.session()).expect("the file");
    let value: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    let keys: Vec<&str> = value.as_object().expect("an object").keys().map(String::as_str).collect();
    assert_eq!(keys.len(), 6, "{keys:?}");
    assert_eq!(value["format"], 1);
    assert_eq!(value["issuer"], fake.issuer());
    assert_eq!(value["client_id"], "avalanche-game");
    assert_eq!(value["sub"], account.id());
    assert_eq!(value["name"], "frosty");
    assert!(!text.contains("never-stored@example.org"), "no e-mail address is kept");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(folder.session()).expect("its metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "owner-only");
    }
    let first = account.access_token().expect("a token");
    assert_eq!(account.access_token().expect("a token").secret(), first.secret());
    assert_eq!(fake.counts().refreshes, 0);
    assert_eq!(format!("{first:?}"), "AccessToken(..)");
    assert!(!format!("{account:?}").contains(&token));
    let shown = stored(folder.path(), &issuer_of(&fake)).expect("read").expect("signed in");
    assert_eq!((shown.id.as_str(), shown.name.as_str()), (account.id(), "frosty"));
    let again = sign_in(&fake, &folder).expect("signed in again");
    assert_eq!(again.id(), account.id());
    assert_ne!(refresh_token_in(&folder), token);
}

#[test]
fn the_authorization_request_is_pkce_s256_with_state_nonce_and_the_loopback_redirect() {
    let fake = fake(Behaviour::default());
    let flow = SignIn::begin(&issuer_of(&fake)).expect("begun");
    let url = url::Url::parse(flow.browser_url()).expect("an address");
    assert!(url.as_str().starts_with(&format!("{}/protocol/openid-connect/auth?", fake.issuer())));
    let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(q.len(), 8, "{q:?}");
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["client_id"], "avalanche-game");
    assert_eq!(q["scope"], "openid offline_access");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["code_challenge"].len(), 43);
    assert_eq!(q["state"].len(), 43);
    assert_eq!(q["nonce"].len(), 43);
    let redirect = url::Url::parse(&q["redirect_uri"]).expect("the redirect");
    assert_eq!((redirect.scheme(), redirect.host_str(), redirect.path()), ("http", Some("127.0.0.1"), "/callback"));
    assert!(redirect.port().is_some_and(|p| p > 0));
}

fn refused(behaviour: Behaviour, tag: &str) -> AuthError {
    let fake = fake(behaviour);
    let folder = Scratch::new(tag);
    let e = sign_in(&fake, &folder).expect_err("refused");
    assert!(!folder.session().exists(), "{tag}: no session file");
    e
}

#[test]
fn a_wrong_nonce_issuer_audience_time_or_a_missing_name_is_refused() {
    let with = |f: IdFault| Behaviour { id_fault: f, ..Behaviour::default() };
    let e = refused(with(IdFault::WrongNonce), "nonce");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("nonce")), "{e}");
    let e = refused(with(IdFault::WrongIssuer), "iss");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("another issuer")), "{e}");
    let e = refused(with(IdFault::WrongAudience), "aud");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("not for this client")), "{e}");
    let e = refused(with(IdFault::Expired), "exp");
    assert!(matches!(e, AuthError::Clock), "{e}");
    let e = refused(with(IdFault::NoName), "name");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("preferred_username")), "{e}");
}

#[test]
fn no_offline_access_is_refused() {
    let e = refused(Behaviour { grant_offline: false, ..Behaviour::default() }, "offline");
    assert!(matches!(&e, AuthError::Refused(m) if m.contains("offline_access")), "{e}");
}

#[test]
fn an_error_answer_ends_the_sign_in_with_it() {
    let e = refused(Behaviour { authorize: Authorize::Deny("access_denied".into()), ..Behaviour::default() }, "deny");
    assert!(matches!(&e, AuthError::Denied(m) if m.contains("access_denied") && m.contains("The fake said no")), "{e}");
}

fn waiting(fake: &crate::testkit::FakeIssuer, folder: &Scratch, limit: Duration, cancel: Arc<AtomicBool>) -> Waiting {
    let flow = SignIn::begin(&issuer_of(fake)).expect("begun");
    let location = redirect_of(flow.browser_url()).expect("the issuer's redirect");
    let path = folder.path().to_owned();
    let deadline = Instant::now() + limit;
    let thread = std::thread::spawn(move || flow.finish_by(&path, &cancel, deadline));
    Waiting { location, thread }
}

pub(super) struct Waiting {
    pub location: String,
    pub thread: std::thread::JoinHandle<Result<crate::Account, AuthError>>,
}

pub(super) fn wait_for(fake: &crate::testkit::FakeIssuer, folder: &Scratch) -> (Waiting, Arc<AtomicBool>) {
    let cancel = Arc::new(AtomicBool::new(false));
    (waiting(fake, folder, Duration::from_secs(60), Arc::clone(&cancel)), cancel)
}

#[test]
fn cancel_and_the_time_limit_end_the_wait() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("cancel");
    let (w, cancel) = wait_for(&fake, &folder);
    std::thread::sleep(Duration::from_millis(200));
    cancel.store(true, Ordering::Release);
    let e = w.thread.join().expect("the thread").expect_err("cancelled");
    assert!(matches!(e, AuthError::Cancelled), "{e}");
    let w = waiting(&fake, &folder, Duration::from_millis(300), Arc::new(AtomicBool::new(false)));
    let e = w.thread.join().expect("the thread").expect_err("out of time");
    assert!(matches!(e, AuthError::TimedOut), "{e}");
    assert!(!folder.session().exists());
    assert_eq!(fake.counts().exchanges, 0);
}
