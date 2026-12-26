use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

use ssx_ridernet_auth::{Account, AuthError, Issuer, Program, SignIn};
use ssx_ui::game::ridernet::SignInFailure;

pub type Opener = Arc<dyn Fn(&str) -> std::io::Result<()> + Send + Sync>;

pub fn system_browser(url: &str) -> std::io::Result<()> {
    webbrowser::open(url)
}

pub(crate) struct Running {
    cancel: Arc<AtomicBool>,
    answer: Receiver<Result<Account, SignInFailure>>,
}

impl Running {
    pub(crate) fn start(app_folder: PathBuf, issuer: Issuer, opener: Opener) -> Result<Self, SignInFailure> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, answer) = std::sync::mpsc::channel();
        let stop = Arc::clone(&cancel);
        std::thread::Builder::new()
            .name("ridernet-sign-in".into())
            .spawn(move || {
                let _ = send.send(run(&app_folder, &issuer, &*opener, &stop));
            })
            .map_err(|e| SignInFailure::Failed(format!("no thread for the sign-in: {e}")))?;
        Ok(Self { cancel, answer })
    }

    pub(crate) fn poll(&self) -> Option<Result<Account, SignInFailure>> {
        match self.answer.try_recv() {
            Ok(end) => Some(end),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(SignInFailure::Failed("the sign-in stopped".into()))),
        }
    }

    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel();
    }
}

// PORT(choice): the game signs in to RiderNet in the system browser with `ssx-ridernet-auth`'s flow (OpenID Connect,
// PKCE, a loopback redirect: the launcher's), on a thread of its own so no frame waits; the page is opened only when it
// is the account server's own address; the console signed in to Xbox Live through its own guide, outside the game, and
// what its game showed after the offline gate is not decoded (lane r11).
fn run(
    app_folder: &std::path::Path,
    issuer: &Issuer,
    opener: &dyn Fn(&str) -> std::io::Result<()>,
    cancel: &AtomicBool,
) -> Result<Account, SignInFailure> {
    let sign_in = SignIn::begin_in(issuer, Program::Game).map_err(failure)?;
    let page = sign_in.browser_url();
    checked_page(page, issuer)?;
    if cancel.load(Ordering::Acquire) {
        return Err(SignInFailure::Cancelled);
    }
    opener(page).map_err(|e| SignInFailure::NoBrowser(ssx_core::text::shown_max(&e.to_string(), 200).to_string()))?;
    sign_in.finish(app_folder, cancel).map_err(failure)
}

pub(crate) fn checked_page(page: &str, issuer: &Issuer) -> Result<(), SignInFailure> {
    let refused = |why: &str| Err(SignInFailure::Failed(format!("the sign-in page's address is refused: {why}")));
    let (Ok(page), Ok(own)) = (url::Url::parse(page), url::Url::parse(issuer.url())) else {
        return refused("not an address");
    };
    if !matches!(page.scheme(), "https" | "http") {
        return refused("neither HTTPS nor HTTP");
    }
    if page.origin() != own.origin() {
        return refused("not the account server's");
    }
    Ok(())
}

fn failure(e: AuthError) -> SignInFailure {
    match e {
        AuthError::Cancelled => SignInFailure::Cancelled,
        AuthError::Denied(t) => SignInFailure::Denied(t),
        AuthError::TimedOut => SignInFailure::TimedOut,
        AuthError::Unreachable(t) => SignInFailure::Unreachable(t),
        other => SignInFailure::Failed(other.to_string()),
    }
}
