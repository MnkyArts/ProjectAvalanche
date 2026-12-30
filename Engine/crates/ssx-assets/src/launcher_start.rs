use std::ffi::OsStr;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Map, Value as Json, json};

pub const SKIP: &str = "skip_launcher";
pub const FILE: &str = "launcher-once.txt";
pub const STARTED_BY: &str = "PROJECT_AVALANCHE_LAUNCHER";
pub const STATUS_OPTION: &str = "--update-status";

const MAX_FILE: u64 = 64;
const MAX_STATUS: u64 = 16 * 1024;
const STATUS_POLL: Duration = Duration::from_millis(50);

static ASKED: AtomicBool = AtomicBool::new(false);

// PORT(choice): what the next start of the launcher shows once, in a file of its own: the player's choice to skip the
// launcher stays in settings.json untouched, so nothing that ends midway (a crash, a failed or cancelled update) can
// lose it, and the file is gone as soon as a launcher has read it. The console's dashboard started and updated the
// game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Once {
    Show,
    Update,
}

impl Once {
    fn word(self) -> &'static str {
        match self {
            Once::Show => "show",
            Once::Update => "update",
        }
    }
}

pub fn leave(app: &Path, once: Once) -> Result<(), ssx_files::Error> {
    ssx_files::replace(&app.join(FILE), once.word().as_bytes(), &ssx_files::Options::new())
}

pub fn take(app: &Path) -> Option<Once> {
    let path = app.join(FILE);
    let file = match ssx_files::open_plain(&path) {
        Ok(file) => file?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
        Err(e) => {
            ssx_core::eprintln!("note: {e}");
            return None;
        }
    };
    let mut text = Vec::new();
    let read = file.take(MAX_FILE).read_to_end(&mut text);
    if let Err(e) = std::fs::remove_file(&path) {
        ssx_core::eprintln!("note: {}: not removed: {e}", path.display());
    }
    match read.is_ok() && text.trim_ascii() == Once::Update.word().as_bytes() {
        true => Some(Once::Update),
        false => Some(Once::Show),
    }
}

pub fn ask(app: &Path, once: Once) -> Result<(), ssx_files::Error> {
    leave(app, once)?;
    ASKED.store(true, Ordering::Release);
    Ok(())
}

pub fn asked() -> bool {
    ASKED.load(Ordering::Acquire)
}

pub fn launcher() -> Option<PathBuf> {
    let layout = ssx_core::layout::Layout::this().as_ref().ok()?;
    Some(layout.root().join(ssx_core::layout::LAUNCHER))
}

pub fn open(launcher: &Path) -> io::Result<()> {
    let mut command = Command::new(launcher);
    command.current_dir(launcher.parent().unwrap_or(Path::new(".")));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.env_remove(STARTED_BY).spawn().map(drop)
}

pub struct Starter(Option<sys::Process>);

impl Starter {
    pub fn of_this_process() -> Self {
        Self::of(std::env::var_os(STARTED_BY).as_deref())
    }

    fn of(process: Option<&OsStr>) -> Self {
        Self(process.and_then(OsStr::to_str).and_then(|id| id.parse().ok()).and_then(sys::Process::of))
    }

    pub fn known(&self) -> bool {
        self.0.is_some()
    }

    pub fn runs(&self) -> bool {
        self.0.as_ref().is_some_and(sys::Process::runs)
    }
}

#[cfg(windows)]
mod sys {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};

    use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

    pub struct Process(OwnedHandle);

    impl Process {
        pub fn of(id: u32) -> Option<Self> {
            let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, id) };
            (!handle.is_null()).then(|| Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
        }

        pub fn runs(&self) -> bool {
            unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) == WAIT_TIMEOUT }
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub struct Process(u32);

    impl Process {
        pub fn of(id: u32) -> Option<Self> {
            let process = Self(id);
            process.runs().then_some(process)
        }

        pub fn runs(&self) -> bool {
            std::os::unix::process::parent_id() == self.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Current,
    Update,
    Unknown,
    Managed,
}

impl State {
    const ALL: [(State, &str); 4] = [
        (State::Current, "current"),
        (State::Update, "update"),
        (State::Unknown, "unknown"),
        (State::Managed, "managed"),
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub version: Option<String>,
    pub text: String,
}

impl Status {
    pub fn unknown(text: impl Into<String>) -> Self {
        Self { state: State::Unknown, version: None, text: text.into() }
    }

    pub fn line(&self) -> String {
        let state = State::ALL.iter().find(|(state, _)| *state == self.state).map_or("", |(_, name)| name);
        json!({"state": state, "version": self.version, "text": self.text}).to_string()
    }

    pub fn read(line: &[u8]) -> Option<Self> {
        let m: Map<String, Json> = serde_json::from_slice(line).ok()?;
        let text = |name: &str| m.get(name).and_then(Json::as_str).map(str::to_owned);
        let state = text("state")?;
        let (state, _) = State::ALL.into_iter().find(|(_, name)| *name == state)?;
        Some(Self { state, version: text("version"), text: text("text")? })
    }
}

// PORT(choice): the game asks its own launcher whether there is an update, and the launcher answers with the check it
// makes itself: one updater, one set of keys and addresses. A launcher that does not answer within the time (or an
// older one, which refuses the option) is a check that did not get through, never "up to date". The console's
// dashboard looked for title updates before it started a game.
pub fn status(launcher: &Path, patience: Duration) -> Status {
    asked_status(launcher, patience).unwrap_or_else(|why| {
        ssx_core::eprintln!("update: {}: {why}", launcher.display());
        Status::unknown(why)
    })
}

fn asked_status(launcher: &Path, patience: Duration) -> Result<Status, String> {
    if !launcher.is_file() {
        return Err("The launcher is not beside the game.".into());
    }
    let mut command = Command::new(launcher);
    command.arg(STATUS_OPTION).env_remove(STARTED_BY);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| format!("The launcher did not start: {e}."))?;
    let out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut line = Vec::new();
        out.map(|out| out.take(MAX_STATUS).read_to_end(&mut line));
        line
    });
    let began = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if began.elapsed() < patience => std::thread::sleep(STATUS_POLL),
            Ok(None) => break Err("The launcher did not answer in time.".to_owned()),
            Err(e) => break Err(format!("The launcher could not be waited for: {e}.")),
        }
    };
    if ended.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    ended?;
    let line = reader.join().unwrap_or_default();
    Status::read(&line).ok_or_else(|| "This launcher cannot tell the game about updates.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::tests::Temp;

    #[test]
    fn what_is_left_for_the_launcher_is_taken_once() {
        let temp = Temp::new("launcher-once");
        let app = &temp.0;
        assert_eq!(take(app), None);
        for once in [Once::Show, Once::Update] {
            leave(app, once).unwrap();
            assert_eq!((take(app), take(app)), (Some(once), None));
        }
        leave(app, Once::Show).unwrap();
        leave(app, Once::Update).unwrap();
        assert_eq!(take(app), Some(Once::Update), "the last one asked for");
        for damaged in [&b""[..], b"updat", b"\xff\xff", &[b'u'; 4096]] {
            std::fs::write(app.join(FILE), damaged).unwrap();
            assert_eq!((take(app), take(app)), (Some(Once::Show), None), "shown, never an update nobody asked for");
        }
        assert!(leave(&app.join("nothing"), Once::Update).is_err());
    }

    #[test]
    fn asking_never_touches_the_saved_choice() {
        let temp = Temp::new("launcher-choice");
        let settings = temp.0.join("settings.json");
        let text = br#"{"skip_launcher": true}"#;
        std::fs::write(&settings, text).unwrap();
        leave(&temp.0, Once::Update).unwrap();
        assert_eq!(take(&temp.0), Some(Once::Update));
        assert_eq!(std::fs::read(&settings).unwrap(), text);
    }

    #[test]
    fn a_status_reads_back_and_nothing_else_reads() {
        for (state, _) in State::ALL {
            for version in [None, Some("0.5.1 \"x\"\n".to_owned())] {
                let status = Status { state, version, text: "Version 0.5.1 is available.".into() };
                assert!(!status.line().contains('\n'));
                assert_eq!(Status::read(status.line().as_bytes()), Some(status));
            }
        }
        for bad in
            ["", "{}", "[]", r#"{"state":"newest","text":""}"#, r#"{"state":"current"}"#, "error: --update-status"]
        {
            assert_eq!(Status::read(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn a_launcher_that_is_not_there_or_does_not_answer_is_unknown() {
        let temp = Temp::new("launcher-status");
        let missing = status(&temp.0.join("no launcher"), Duration::from_secs(1));
        assert_eq!(missing.state, State::Unknown);
        let me = std::env::current_exe().unwrap();
        let other = status(&me, Duration::from_secs(20));
        assert_eq!(other.state, State::Unknown, "a program that does not know the option: {other:?}");
    }

    #[test]
    fn a_starter_is_seen_while_it_runs() {
        assert!(!Starter::of(None).known());
        for none in ["", "x", "-1", "4294967296"] {
            assert!(!Starter::of(Some(OsStr::new(none))).runs(), "{none}");
        }
        #[cfg(windows)]
        {
            let mut pause = Command::new("cmd");
            let pause = pause.args(["/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null());
            let mut child = pause.spawn().unwrap();
            let starter = Starter::of(Some(OsStr::new(&child.id().to_string())));
            assert!(starter.known() && starter.runs());
            child.kill().unwrap();
            child.wait().unwrap();
            assert!(starter.known() && !starter.runs());
        }
        #[cfg(unix)]
        {
            let parent = std::os::unix::process::parent_id().to_string();
            assert!(Starter::of(Some(OsStr::new(&parent))).runs());
            assert!(!Starter::of(Some(OsStr::new(&std::process::id().to_string()))).known());
        }
    }
}
