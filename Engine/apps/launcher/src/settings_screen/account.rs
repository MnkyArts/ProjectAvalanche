use eframe::egui;

use crate::account::{AccountPage, Busy, State};
use crate::account_words as words;
use crate::app::Launcher;
use crate::ui::settings::table::{Button, Control, Group, Input, Key, Row, Table};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    SignIn,
    OpenAgain,
    Cancel,
    Manage,
    SignOut,
}

fn row(page: &AccountPage) -> (String, String, Vec<(Action, Button)>) {
    let free = page.busy().is_none();
    let sign_in = |enabled: bool| (Action::SignIn, Button::new(words::SIGN_IN).primary().enabled(enabled));
    if let Err(why) = &page.issuer {
        return (words::ROW.to_owned(), words::no_server(why), vec![sign_in(false)]);
    }
    match (page.busy(), &page.state) {
        (Some(Busy::SigningIn), _) => match page.browser_page() {
            Some(_) => (
                words::ROW.to_owned(),
                words::WAITING.to_owned(),
                vec![(Action::OpenAgain, Button::new(words::OPEN_AGAIN)), (Action::Cancel, Button::new(words::CANCEL))],
            ),
            None => (words::ROW.to_owned(), words::STARTING.to_owned(), vec![sign_in(false)]),
        },
        (_, State::Reading) => (words::ROW.to_owned(), words::READING.to_owned(), Vec::new()),
        (_, State::SignedOut) => (words::ROW.to_owned(), words::SIGNED_OUT.to_owned(), vec![sign_in(free)]),
        (_, State::Unreadable(why)) => (
            words::ROW.to_owned(),
            words::unreadable(why),
            vec![sign_in(free), (Action::SignOut, Button::new(words::SIGN_OUT).enabled(free))],
        ),
        (_, State::SignedIn(account)) => (
            words::signed_in_as(&account.name),
            words::SIGNED_IN.to_owned(),
            vec![
                (Action::Manage, Button::new(words::MANAGE)),
                (Action::SignOut, Button::new(words::SIGN_OUT).enabled(free)),
            ],
        ),
    }
}

pub(crate) fn table(page: &AccountPage) -> Table {
    let (name, line, buttons) = row(page);
    let control = match buttons.is_empty() {
        true => Control::None,
        false => Control::Buttons(buttons.into_iter().map(|(_, b)| b).collect()),
    };
    let rows = vec![Row::new(Key::Account, name, line, control).words("ridernet online sign in login keycloak")];
    let notice = match page.busy() {
        Some(Busy::SigningOut) => Some(words::SIGNING_OUT.to_owned()),
        _ => page.message.as_ref().map(|(_, text)| text.clone()),
    };
    Table::new(words::LEAD, vec![Group::new("", rows)]).notice(notice)
}

impl Launcher {
    pub(super) fn account_table(&self) -> Table {
        table(&self.account)
    }

    pub(super) fn apply_account(&mut self, ctx: &egui::Context, key: Key, input: &Input) -> bool {
        if key != Key::Account {
            return false;
        }
        let Input::Press(i) = input else { return true };
        let (_, _, buttons) = row(&self.account);
        match buttons.get(*i).filter(|(_, b)| b.enabled).map(|(a, _)| *a) {
            Some(Action::SignIn) => self.account.sign_in(ctx, &self.app_dir),
            Some(Action::OpenAgain) => self.account.open_again(ctx),
            Some(Action::Cancel) => self.account.cancel(),
            Some(Action::Manage) => self.account.manage(ctx),
            Some(Action::SignOut) => self.account.sign_out(ctx, &self.app_dir),
            None => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use ssx_ridernet_auth::Stored;
    use ssx_ridernet_auth::testkit::{Behaviour, FakeIssuer};

    use super::*;

    fn buttons(page: &AccountPage) -> Vec<(String, bool, bool)> {
        row(page).2.into_iter().map(|(_, b)| (b.label, b.enabled, b.primary)).collect()
    }

    fn b(label: &str, enabled: bool, primary: bool) -> (String, bool, bool) {
        (label.to_owned(), enabled, primary)
    }

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("pa-account-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("a scratch folder");
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn until(page: &mut AccountPage, ctx: &egui::Context, dir: &std::path::Path, done: impl Fn(&AccountPage) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(page) {
            assert!(Instant::now() < end, "timed out: {:?} {:?}", page.busy(), page.state);
            page.poll(ctx, dir);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn each_state_has_its_row() {
        let none = AccountPage::with_issuer(Err("no account server".into()));
        assert_eq!(buttons(&none), vec![b("Sign in", false, true)]);
        assert!(row(&none).1.contains("no account server"));
        let fake = FakeIssuer::start(Behaviour::default()).expect("the fake");
        let mut page = AccountPage::with_issuer(fake.as_issuer());
        assert!(buttons(&page).is_empty(), "reading");
        page.state = State::SignedOut;
        assert_eq!(buttons(&page), vec![b("Sign in", true, true)]);
        page.state = State::SignedIn(Stored { id: "id-1".into(), name: "fro\u{7}sty".into() });
        let (name, _, _) = row(&page);
        assert!(name.starts_with("Signed in as ") && !name.contains('\u{7}'), "{name}");
        assert_eq!(buttons(&page), vec![b("Manage account", true, false), b("Sign out", true, false)]);
        page.state = State::Unreadable("damaged".into());
        assert_eq!(buttons(&page), vec![b("Sign in", true, true), b("Sign out", true, false)]);
        let t = table(&page);
        assert_eq!(t.lead, words::LEAD);
        assert_eq!(t.rows().count(), 1);
    }

    #[test]
    fn sign_in_waits_for_the_browser_then_signs_in_and_out() {
        let fake = FakeIssuer::start(Behaviour::default()).expect("the fake");
        let dir = Scratch::new("flow");
        let ctx = egui::Context::default();
        let mut page = AccountPage::with_issuer(fake.as_issuer());
        until(&mut page, &ctx, &dir.0, |p| p.state == State::SignedOut && p.busy().is_none());
        page.sign_in(&ctx, &dir.0);
        until(&mut page, &ctx, &dir.0, |p| p.browser_page().is_some());
        assert!(!page.settling());
        assert_eq!(buttons(&page), vec![b("Open the page again", true, false), b("Cancel", true, false)]);
        let url = page.browser_page().expect("the page");
        assert_eq!(ssx_ridernet_auth::testkit::browse(&url).ok(), Some(200));
        until(&mut page, &ctx, &dir.0, |p| p.busy().is_none());
        assert!(matches!(&page.state, State::SignedIn(s) if s.name == "frosty"), "{:?}", page.state);
        assert_eq!(page.message, Some((true, "Signed in to RiderNet as frosty.".to_owned())));
        page.refresh(&ctx, &dir.0);
        until(&mut page, &ctx, &dir.0, |p| p.busy().is_none());
        assert!(matches!(&page.state, State::SignedIn(s) if s.id == "8d4c7e2a-1f3b-4c5d-9e6f-0a1b2c3d4e5f"));
        page.sign_out(&ctx, &dir.0);
        assert!(page.settling());
        until(&mut page, &ctx, &dir.0, |p| p.busy().is_none());
        assert_eq!(page.state, State::SignedOut);
        assert_eq!(page.message, Some((true, "Signed out, here and at the account server.".to_owned())));
        assert_eq!(fake.counts().revocations, 1);
    }

    #[test]
    fn cancel_ends_the_wait_and_an_unreachable_server_says_so() {
        let fake = FakeIssuer::start(Behaviour::default()).expect("the fake");
        let dir = Scratch::new("cancel");
        let ctx = egui::Context::default();
        let mut page = AccountPage::with_issuer(fake.as_issuer());
        page.state = State::SignedOut;
        page.sign_in(&ctx, &dir.0);
        until(&mut page, &ctx, &dir.0, |p| p.browser_page().is_some());
        page.cancel();
        until(&mut page, &ctx, &dir.0, |p| p.busy().is_none());
        assert_eq!((page.state.clone(), page.message.clone()), (State::SignedOut, None));
        fake.change(|b| b.down = true);
        page.sign_in(&ctx, &dir.0);
        until(&mut page, &ctx, &dir.0, |p| p.busy().is_none());
        let (ok, text) = page.message.clone().expect("a message");
        assert!(!ok && text.starts_with("Not signed in: the account server cannot be reached"), "{text}");
        assert_eq!(fake.counts().exchanges, 0);
    }
}
