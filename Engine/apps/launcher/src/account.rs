use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui;
use ssx_ridernet_auth::{AuthError, Issuer, SignIn, Stored};

use crate::account_words as words;
use crate::jobs::Background;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Reading,
    SignedOut,
    SignedIn(Stored),
    Unreadable(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    Reading,
    SigningIn,
    SigningOut,
}

struct Done {
    state: State,
    message: Option<(bool, String)>,
}

pub struct AccountPage {
    pub issuer: Result<Issuer, String>,
    pub state: State,
    pub message: Option<(bool, String)>,
    busy: Option<Busy>,
    job: Option<Background<Done>>,
    cancel: Arc<AtomicBool>,
    page: Arc<Mutex<Option<String>>>,
    opened: bool,
}

impl Default for AccountPage {
    fn default() -> Self {
        AccountPage::with_issuer(Issuer::of_build().map_err(|e| e.to_string()))
    }
}

impl AccountPage {
    pub fn with_issuer(issuer: Result<Issuer, String>) -> Self {
        AccountPage {
            issuer,
            state: State::Reading,
            message: None,
            busy: None,
            job: None,
            cancel: Arc::new(AtomicBool::new(false)),
            page: Arc::new(Mutex::new(None)),
            opened: false,
        }
    }
}

fn read(app_dir: &Path, issuer: &Issuer) -> State {
    match ssx_ridernet_auth::stored(app_dir, issuer) {
        Ok(Some(stored)) => State::SignedIn(stored),
        Ok(None) => State::SignedOut,
        Err(e) => State::Unreadable(e.to_string()),
    }
}

impl AccountPage {
    pub fn busy(&self) -> Option<Busy> {
        self.busy
    }

    pub fn browser_page(&self) -> Option<String> {
        match self.busy {
            Some(Busy::SigningIn) => self.page.lock().unwrap_or_else(PoisonError::into_inner).clone(),
            _ => None,
        }
    }

    pub fn settling(&self) -> bool {
        self.busy.is_some() && self.browser_page().is_none()
    }

    pub fn poll(&mut self, ctx: &egui::Context, app_dir: &Path) {
        if self.state == State::Reading && self.busy.is_none() {
            self.refresh(ctx, app_dir);
        }
        if !self.opened
            && let Some(page) = self.browser_page()
        {
            self.opened = true;
            ctx.open_url(egui::OpenUrl::new_tab(page));
        }
        let Some(done) = self.job.as_ref().and_then(Background::take) else { return };
        (self.job, self.busy) = (None, None);
        self.state = done.state;
        if done.message.is_some() {
            self.message = done.message;
        }
    }

    fn run(&mut self, ctx: &egui::Context, busy: Busy, f: impl FnOnce() -> Done + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        self.busy = Some(busy);
        self.job = Some(Background::spawn(ctx, f));
    }

    pub fn refresh(&mut self, ctx: &egui::Context, app_dir: &Path) {
        let Ok(issuer) = self.issuer.clone() else {
            self.state = State::SignedOut;
            return;
        };
        let app_dir = app_dir.to_owned();
        self.run(ctx, Busy::Reading, move || Done { state: read(&app_dir, &issuer), message: None });
    }

    pub fn sign_in(&mut self, ctx: &egui::Context, app_dir: &Path) {
        let Ok(issuer) = self.issuer.clone() else { return };
        self.cancel = Arc::new(AtomicBool::new(false));
        self.page = Arc::new(Mutex::new(None));
        self.opened = false;
        self.message = None;
        let (cancel, page, repaint, app_dir) =
            (self.cancel.clone(), self.page.clone(), ctx.clone(), app_dir.to_owned());
        self.run(ctx, Busy::SigningIn, move || sign_in(&issuer, &app_dir, &cancel, &page, &repaint));
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn open_again(&self, ctx: &egui::Context) {
        if let Some(page) = self.browser_page() {
            ctx.open_url(egui::OpenUrl::new_tab(page));
        }
    }

    pub fn manage(&self, ctx: &egui::Context) {
        if let Ok(issuer) = &self.issuer {
            ctx.open_url(egui::OpenUrl::new_tab(issuer.account_console()));
        }
    }

    pub fn sign_out(&mut self, ctx: &egui::Context, app_dir: &Path) {
        let Ok(issuer) = self.issuer.clone() else { return };
        self.message = None;
        let app_dir: PathBuf = app_dir.to_owned();
        self.run(ctx, Busy::SigningOut, move || {
            let result = ssx_ridernet_auth::sign_out(&app_dir, &issuer);
            let message = words::signed_out(&result, &issuer.account_console());
            Done { state: read(&app_dir, &issuer), message: Some(message) }
        });
    }
}

fn sign_in(
    issuer: &Issuer,
    app_dir: &Path,
    cancel: &AtomicBool,
    page: &Mutex<Option<String>>,
    repaint: &egui::Context,
) -> Done {
    let failed = |e: &AuthError| Done { state: read(app_dir, issuer), message: Some((false, words::not_signed_in(e))) };
    let flow = match SignIn::begin(issuer) {
        Ok(flow) => flow,
        Err(e) => return failed(&e),
    };
    *page.lock().unwrap_or_else(PoisonError::into_inner) = Some(flow.browser_url().to_owned());
    repaint.request_repaint();
    match flow.finish(app_dir, cancel) {
        Ok(account) => {
            let stored = Stored { id: account.id().to_owned(), name: account.name().to_owned() };
            Done { message: Some((true, words::signed_in(&stored.name))), state: State::SignedIn(stored) }
        }
        Err(AuthError::Cancelled) => Done { state: read(app_dir, issuer), message: None },
        Err(e) => failed(&e),
    }
}
