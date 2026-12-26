use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::testkit::{Behaviour, FakeIssuer};
use crate::{Account, Issuer, SignIn};

mod flow;
mod hostile;
mod refresh;
mod signout;
mod units;

pub(crate) struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ssx-ridernet-auth-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        Scratch(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn session(&self) -> PathBuf {
        crate::session_path(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn issuer_of(fake: &FakeIssuer) -> Issuer {
    Issuer::at(fake.issuer()).expect("the fake's issuer")
}

pub(crate) fn fake(behaviour: Behaviour) -> FakeIssuer {
    FakeIssuer::start(behaviour).expect("the fake issuer runs")
}

pub(crate) fn sign_in(fake: &FakeIssuer, folder: &Scratch) -> Result<Account, crate::AuthError> {
    let flow = SignIn::begin(&issuer_of(fake))?;
    let url = flow.browser_url().to_owned();
    let browser = std::thread::spawn(move || crate::testkit::browse(&url));
    let result = flow.finish(folder.path(), &AtomicBool::new(false));
    let page = browser.join().expect("the browser's thread");
    assert_eq!(page.ok(), Some(200), "the loopback page");
    result
}

pub(crate) fn refresh_token_in(folder: &Scratch) -> String {
    let bytes = std::fs::read(folder.session()).expect("the session file");
    let value: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
    value["refresh_token"].as_str().expect("its token").to_owned()
}
