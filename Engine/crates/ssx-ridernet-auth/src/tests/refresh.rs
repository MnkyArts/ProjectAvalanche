use std::time::Duration;

use super::{Scratch, fake, issuer_of, refresh_token_in, sign_in};
use crate::testkit::{Behaviour, IdFault};
use crate::{Account, AuthError};

#[test]
fn a_token_is_kept_until_30_s_before_it_expires_then_refreshed_and_the_newest_written_back() {
    let fake = fake(Behaviour { access_lifetime: 31, rotate: true, ..Behaviour::default() });
    let folder = Scratch::new("refresh");
    let account = sign_in(&fake, &folder).expect("signed in");
    let first = account.access_token().expect("the first token");
    assert_eq!(fake.counts().refreshes, 0, "kept for 1 s");
    let before = refresh_token_in(&folder);
    std::thread::sleep(Duration::from_millis(1100));
    let second = account.access_token().expect("refreshed");
    assert_ne!(first.secret(), second.secret());
    assert_eq!(fake.counts().refreshes, 1);
    let after = refresh_token_in(&folder);
    assert_ne!(before, after);
    assert!(fake.is_alive(&after) && !fake.is_alive(&before));
    assert_eq!(account.access_token().expect("kept").secret(), second.secret());
    let third = account.fresh_access_token().expect("fresh");
    assert_ne!(third.secret(), second.secret());
    assert_eq!(fake.counts().refreshes, 2);
    let game = Account::load(folder.path(), &issuer_of(&fake)).expect("read").expect("signed in");
    assert_eq!((game.id(), game.name()), (account.id(), "frosty"));
    game.access_token().expect("the game's token");
    assert_eq!(fake.counts().refreshes, 3);
    assert!(fake.is_alive(&refresh_token_in(&folder)));
    assert_eq!(fake.alive(), 1, "only the newest is alive");
}

#[test]
fn a_token_of_30_s_or_less_is_never_kept() {
    let fake = fake(Behaviour { access_lifetime: 30, ..Behaviour::default() });
    let folder = Scratch::new("short");
    let account = sign_in(&fake, &folder).expect("signed in");
    account.access_token().expect("a token");
    account.access_token().expect("a token");
    assert_eq!(fake.counts().refreshes, 2);
}

#[test]
fn invalid_grant_for_the_newest_token_signs_out_and_removes_the_file() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("invalid");
    let account = sign_in(&fake, &folder).expect("signed in");
    fake.end_all_sessions();
    let e = account.fresh_access_token().expect_err("signed out");
    assert!(matches!(e, AuthError::SignedOut), "{e}");
    assert!(!folder.session().exists(), "the file removed");
    assert_eq!(fake.counts().refused_refreshes, 1);
    let e = account.fresh_access_token().expect_err("gone");
    assert!(matches!(e, AuthError::SignedOutElsewhere), "{e}");
    assert!(Account::load(folder.path(), &issuer_of(&fake)).expect("read").is_none());
}

#[test]
fn an_issuer_that_is_down_leaves_the_session_as_it_is() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("down");
    let account = sign_in(&fake, &folder).expect("signed in");
    let before = std::fs::read(folder.session()).expect("the file");
    fake.change(|b| b.down = true);
    let e = account.fresh_access_token().expect_err("unreachable");
    assert!(matches!(e, AuthError::Unreachable(_)) && e.is_transient(), "{e}");
    assert_eq!(std::fs::read(folder.session()).expect("the file"), before);
    fake.change(|b| b.down = false);
    account.fresh_access_token().expect("back");
}

#[test]
fn another_account_in_the_file_or_a_refresh_naming_another_is_refused() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("changed");
    let account = sign_in(&fake, &folder).expect("signed in");
    fake.change(|b| b.id_fault = IdFault::OtherAccountOnRefresh);
    let before = std::fs::read(folder.session()).expect("the file");
    let e = account.fresh_access_token().expect_err("refused");
    assert!(matches!(&e, AuthError::Malformed(m) if m.contains("another account")), "{e}");
    assert_eq!(std::fs::read(folder.session()).expect("the file"), before);
    fake.change(|b| {
        b.id_fault = IdFault::None;
        b.sub = "another-account".into();
        b.name = "snowy".into();
    });
    sign_in(&fake, &folder).expect("the other account");
    let e = account.access_token().expect_err("changed");
    assert!(matches!(e, AuthError::AccountChanged), "{e}");
}

#[test]
fn two_threads_refreshing_at_once_both_get_tokens_and_the_newest_stays() {
    let fake = fake(Behaviour { rotate: true, token_delay: Duration::from_millis(300), ..Behaviour::default() });
    let folder = Scratch::new("threads");
    sign_in(&fake, &folder).expect("signed in");
    let issuer = issuer_of(&fake);
    let (a, b) = (
        Account::load(folder.path(), &issuer).expect("read").expect("signed in"),
        Account::load(folder.path(), &issuer).expect("read").expect("signed in"),
    );
    let ta = std::thread::spawn(move || a.access_token().map(|t| t.secret().to_owned()));
    let tb = std::thread::spawn(move || b.access_token().map(|t| t.secret().to_owned()));
    let (ra, rb) = (ta.join().expect("a"), tb.join().expect("b"));
    assert!(ra.is_ok() && rb.is_ok(), "{:?} {:?}", ra.err(), rb.err());
    assert_eq!(fake.counts().refused_refreshes, 0, "no old token was used");
    assert!(fake.is_alive(&refresh_token_in(&folder)));
}

const CHILD_FOLDER: &str = "SSX_RIDERNET_AUTH_TEST_FOLDER";
const CHILD_ISSUER: &str = "SSX_RIDERNET_AUTH_TEST_ISSUER";

#[test]
fn child_refreshes() {
    let (Some(folder), Some(issuer)) = (std::env::var_os(CHILD_FOLDER), std::env::var(CHILD_ISSUER).ok()) else {
        return;
    };
    let issuer = crate::Issuer::at(&issuer).expect("the parent's issuer");
    let account = Account::load(std::path::Path::new(&folder), &issuer).expect("read").expect("signed in");
    match account.fresh_access_token() {
        Ok(_) => println!("CHILD-OK {}", account.id()),
        Err(e) => println!("CHILD-ERR {e}"),
    }
}

#[test]
fn two_processes_refreshing_at_once_both_get_tokens_and_the_newest_stays() {
    let fake = fake(Behaviour { rotate: true, token_delay: Duration::from_millis(400), ..Behaviour::default() });
    let folder = Scratch::new("processes");
    let account = sign_in(&fake, &folder).expect("signed in");
    let exe = std::env::current_exe().expect("the test binary");
    let children: Vec<std::process::Child> = (0..2)
        .map(|_| {
            std::process::Command::new(&exe)
                .args(["tests::refresh::child_refreshes", "--exact", "--nocapture", "--test-threads=1"])
                .env(CHILD_FOLDER, folder.path())
                .env(CHILD_ISSUER, fake.issuer())
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .expect("a child")
        })
        .collect();
    for child in children {
        let out = child.wait_with_output().expect("the child ends");
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains(&format!("CHILD-OK {}", account.id())), "a child: {text}");
    }
    let counts = fake.counts();
    assert_eq!((counts.refreshes, counts.refused_refreshes), (2, 0), "each used the newest token");
    assert!(fake.is_alive(&refresh_token_in(&folder)));
    assert_eq!(fake.alive(), 1);
    account.fresh_access_token().expect("the launcher's refresh");
    assert_eq!(fake.counts().refused_refreshes, 0);
}
