use super::{Scratch, fake, issuer_of, refresh_token_in, sign_in};
use crate::testkit::Behaviour;
use crate::{AuthError, SignOut, sign_out, stored};

#[test]
fn sign_out_revokes_the_token_then_removes_the_file() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("signout");
    let account = sign_in(&fake, &folder).expect("signed in");
    let token = refresh_token_in(&folder);
    let result = sign_out(folder.path(), &issuer_of(&fake)).expect("signed out");
    assert!(matches!(result, SignOut::Revoked), "{result:?}");
    assert!(!fake.is_alive(&token), "revoked at the issuer");
    assert!(!folder.session().exists());
    assert_eq!(fake.counts().revocations, 1);
    assert!(stored(folder.path(), &issuer_of(&fake)).expect("read").is_none());
    let e = account.fresh_access_token().expect_err("signed out");
    assert!(matches!(e, AuthError::SignedOutElsewhere), "{e}");
    assert!(matches!(sign_out(folder.path(), &issuer_of(&fake)).expect("nothing"), SignOut::NotSignedIn));
}

#[test]
fn sign_out_with_the_issuer_down_removes_the_file_and_says_so() {
    let fake = fake(Behaviour::default());
    let folder = Scratch::new("signout-down");
    sign_in(&fake, &folder).expect("signed in");
    let token = refresh_token_in(&folder);
    fake.change(|b| b.down = true);
    let result = sign_out(folder.path(), &issuer_of(&fake)).expect("signed out here");
    assert!(matches!(&result, SignOut::NotRevoked(AuthError::Unreachable(_))), "{result:?}");
    assert!(!folder.session().exists());
    assert!(fake.is_alive(&token), "not revoked");
    fake.change(|b| b.down = false);
    sign_in(&fake, &folder).expect("signed in");
    let issuer = issuer_of(&fake);
    drop(fake);
    let result = sign_out(folder.path(), &issuer).expect("signed out here");
    assert!(matches!(&result, SignOut::NotRevoked(AuthError::Unreachable(_))), "{result:?}");
    assert!(!folder.session().exists());
}

#[test]
fn a_session_of_another_issuer_is_removed_without_sending_its_token() {
    let first = fake(Behaviour::default());
    let folder = Scratch::new("signout-other");
    sign_in(&first, &folder).expect("signed in");
    let other = fake(Behaviour::default());
    let result = sign_out(folder.path(), &issuer_of(&other)).expect("removed");
    assert!(matches!(&result, SignOut::NotRevoked(AuthError::File(m)) if m.contains("another")), "{result:?}");
    assert_eq!(first.counts().revocations + other.counts().revocations, 0);
    assert!(!folder.session().exists());
    std::fs::create_dir_all(folder.session().parent().expect("its folder")).expect("the folder");
    std::fs::write(folder.session(), b"{ not json").expect("a damaged file");
    let result = sign_out(folder.path(), &issuer_of(&other)).expect("removed");
    assert!(matches!(result, SignOut::NotRevoked(AuthError::File(_))), "{result:?}");
    assert!(!folder.session().exists());
}
