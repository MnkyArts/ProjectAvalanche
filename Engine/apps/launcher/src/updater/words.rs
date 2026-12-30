use ssx_core::text::shown_max;
use ssx_update::error::Error;
use ssx_update::judge::{Found, Offer};
use ssx_update::list::Data;
use ssx_update::types::{BuildId, Channel, Platform, Time};

use super::{Goal, Kind, Looked, Step};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub good: bool,
    pub text: String,
    pub detail: Option<String>,
}

fn good(text: impl Into<String>) -> Told {
    Told { good: true, text: text.into(), detail: None }
}

pub fn of(why: &Error) -> Told {
    let nothing = "Nothing was changed.";
    let exact = || Some(shown_max(&why.to_string(), 600).to_string());
    let (text, detail) = match why {
        Error::Disk(e) => match e.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => {
                (format!("The disk is full. Free some space and try again. {nothing}"), exact())
            }
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => (
                format!("The launcher may not write to its own folder, so it cannot update itself there. {nothing}"),
                exact(),
            ),
            _ => (format!("A file could not be read or written. Try again. {nothing}"), exact()),
        },
        Error::Newer(_) => (
            "A newer launcher has worked in this folder, and this one leaves its files alone. Download the current \
             version to go on."
                .into(),
            exact(),
        ),
        Error::OtherSystem(platform) => {
            let system = match platform {
                Platform::WindowsX64 => "Windows",
                Platform::LinuxX64 => "Linux",
            };
            (format!("This folder holds the version for {system}. Put this one in a folder of its own."), None)
        }
        Error::Busy => ("Another launcher is working in this folder. Wait for it, or close it.".into(), None),
        Error::Runs(program) => {
            (format!("{} is still running. Close it and try again. {nothing}", shown_max(program, 100)), None)
        }
        Error::Blocked(path) => (
            format!(
                "A folder or a link is where a file of the new version has to go: {}. Move it away and try again. \
                 {nothing}",
                shown_max(&path.display().to_string(), 300)
            ),
            None,
        ),
        Error::Changed(_) => {
            (format!("The folder changed while the update was being prepared. Check again. {nothing}"), exact())
        }
        Error::Space { need, free } => {
            (format!("There is not enough free space: {} are needed, {} are free.", size(*need), size(*free)), None)
        }
        Error::Stopped => return good("Paused. What is downloaded already stays."),
        Error::SelfCheck { program, .. } => (
            format!("{} of the new version does not start on this PC. {nothing}", shown_max(program, 100)),
            exact(),
        ),
        Error::Download { .. } => (
            "The download did not get through. What is here already stays; check the connection and try again.".into(),
            exact(),
        ),
        Error::Refused(_) => (format!("The update was refused: something about it is not right. {nothing}"), exact()),
        Error::Unfinished(_) => (
            "An update was interrupted and could not be put right. Start the launcher again; if this stays, install the \
             current version over this folder."
                .into(),
            exact(),
        ),
        Error::Local => ("This launcher was built on this PC: no published version belongs to it.".into(), None),
        Error::Unconfirmed => (UNCONFIRMED.into(), None),
        Error::Old => ("That channel has had no confirmed news for too long to change to it.".into(), None),
        Error::BackUp(_) => {
            (format!("Your saves and settings could not be copied first, so the update did not begin. {nothing}"), exact())
        }
    };
    Told { good: false, text, detail }
}

pub const UNCONFIRMED: &str = "No update can be confirmed at the moment. Your version works as always.";

pub const LATEST: &str = "This is the latest version.";

pub fn by_the_helper(why: &str) -> Told {
    let detail = Some(shown_max(why, 600).to_string());
    Told { good: false, text: "The update was not put in place. Try again.".into(), detail }
}

pub fn not_restarted(why: String) -> Told {
    let text = "The new version is in place. Close the launcher and start it again.";
    Told { good: false, text: text.into(), detail: Some(why) }
}

pub fn installed() -> Told {
    good("Done.")
}

pub fn looked(goal: &Goal, looked: &Looked) -> Option<Told> {
    let nothing = looked.step.as_ref().is_some_and(|step| step.plan.nothing());
    match goal {
        Goal::Repair if nothing => Some(good("Every file of this version is in order.")),
        Goal::Parts(_) if nothing => Some(good("Nothing has to be changed for that.")),
        Goal::News(_) => looked.problem.as_ref().map(of),
        _ => None,
    }
}

pub fn channel(channel: Channel) -> &'static str {
    match channel {
        Channel::Release => "Release",
        Channel::Candidate => "Release candidate",
        Channel::Dev => "Dev",
    }
}

pub fn about(channel: Channel) -> &'static str {
    match channel {
        Channel::Release => "The finished versions. For everybody.",
        Channel::Candidate => {
            "The next release before it is out, for those who help to test it. It uses the same saves; they are copied \
             before each new version."
        }
        Channel::Dev => {
            "What is being worked on, new every few days, with unfinished and broken things. It has its own copy of \
             your saves, settings and mods: what you do on Dev stays on Dev."
        }
    }
}

pub fn part(id: &str) -> String {
    match id {
        "server" => "Dedicated server".into(),
        "tools" => "Mod tools".into(),
        other => shown_max(other, 32).to_string(),
    }
}

pub fn about_part(id: &str) -> &'static str {
    match id {
        "server" => "Runs a server on this PC, from Hosting or by itself. Playing does not need it.",
        "tools" => "The programs that check and pack a mod you make. Playing with mods does not need them.",
        _ => "An optional part of this version.",
    }
}

pub fn name(label: Option<&str>, id: &BuildId) -> String {
    match label {
        Some(label) => shown_max(label, 100).to_string(),
        None => id.version.to_string(),
    }
}

pub fn step(step: &Step) -> String {
    let name = name(step.label.as_deref(), &step.id());
    match step.kind {
        Kind::Update => format!("Version {name} is available."),
        Kind::Complete => {
            format!("The files of version {name} have to be put in order once, so that later updates are small.")
        }
        Kind::Withdrawn => {
            format!("Your version was withdrawn because something is wrong with it. You can go back to {name}.")
        }
        Kind::Switch => format!("{} is at version {name}.", step.target.channel.map_or("This channel", channel)),
        Kind::Back => format!("The version before this one, {name}, is still here."),
        Kind::Repair => match step.plan.all().count() {
            1 => "1 file is missing or damaged.".into(),
            n => format!("{n} files are missing or damaged."),
        },
        Kind::Parts => "The parts you chose can be changed.".into(),
    }
}

pub fn button(kind: Kind) -> &'static str {
    match kind {
        Kind::Update => "Download the update",
        Kind::Complete => "Put the files in order",
        Kind::Withdrawn | Kind::Back => "Go back",
        Kind::Switch => "Change to it",
        Kind::Repair => "Repair",
        Kind::Parts => "Change the parts",
    }
}

pub fn weight(step: &Step) -> String {
    let download = match step.download {
        0 => "Nothing has to be downloaded".to_owned(),
        bytes => format!("{} to download", size(bytes)),
    };
    format!("{download}; {} of free space are used on the way.", size(step.space))
}

pub fn files(n: usize) -> String {
    if n == 1 { "1 file".into() } else { format!("{n} files") }
}

pub fn warnings(step: &Step) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(since) = step.since {
        let since = day(since);
        out.push(format!("No news could be confirmed since {since}: there may be a newer version than this one."));
    }
    if step.withdrawn {
        out.push("That version was withdrawn because something is wrong with it.".into());
    }
    for (kind, here, reads) in &step.unreadable {
        let why = match *here > reads.reads_to {
            true => "a newer version has written it",
            false => "it is too old for it",
        };
        out.push(format!("It cannot use {} here: {why}. The file stays as it is.", data(*kind)));
    }
    if let Some(bytes) = step.copy {
        out.push(format!(
            "Dev gets its own copy of your saves, settings and mods ({}). What you do on Dev does not come back to the \
             other channels.",
            size(bytes)
        ));
    }
    out
}

pub fn online(step: &Step) -> Option<&'static str> {
    let before = step.here.list.as_ref()?.protocol?;
    (step.target.list.protocol? != before)
        .then_some("Online you then meet players and servers of that version, not those who stay on yours.")
}

fn day(time: Time) -> String {
    time.to_string().chars().take(10).collect()
}

pub fn news(looked: &Looked, pc: Time) -> Option<Told> {
    let bad = |text: &str| Some(Told { good: false, text: text.into(), detail: None });
    let checked = looked.checked.as_ref()?;
    if checked.date {
        return Some(Told {
            good: false,
            text: format!(
                "Nothing new can be confirmed because the date does not fit. This PC says it is {}: is that right?",
                day(pc)
            ),
            detail: None,
        });
    }
    if checked.no_keys {
        return bad(UNCONFIRMED);
    }
    if checked.found == Some(Found::Ask) {
        return Some(good("This version is in no channel. Choose the one you want to follow below."));
    }
    let silent = "There was no answer about new versions. Check the connection and try again.";
    let Some(judged) = &checked.judged else { return bad(silent) };
    let Some(news) = &judged.news else {
        return if judged.empty { Some(good("This channel has no version yet.")) } else { bad(silent) };
    };
    match checked.offer {
        Some(Offer::Nothing | Offer::Newer) if news.expired => {
            let since = day(news.pointer.expires);
            bad(&format!("No news could be confirmed since {since}. Check the connection and try again."))
        }
        Some(Offer::Newer) => Some(good("Your version is newer than the one in this channel. It stays.")),
        Some(Offer::Nothing) if !judged.confirmed => bad(silent),
        Some(Offer::Nothing) => Some(good(LATEST)),
        _ => None,
    }
}

pub fn data(kind: Data) -> &'static str {
    match kind {
        Data::Profiles => "your profiles",
        Data::Settings => "your settings",
        Data::Mods => "the list of your mods",
        Data::GameData => "the game data",
    }
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_said_plainly() {
        let io = |kind: std::io::ErrorKind| Error::Disk(kind.into());
        let errors = [
            io(std::io::ErrorKind::StorageFull),
            io(std::io::ErrorKind::PermissionDenied),
            io(std::io::ErrorKind::Other),
            Error::Newer("install.json: format 2".into()),
            Error::OtherSystem(Platform::WindowsX64),
            Error::Busy,
            Error::Runs("app/avalanche-game".into()),
            Error::Blocked("/games/pa/app".into()),
            Error::Changed("app/a".into()),
            Error::Space { need: 1_300_000_000, free: 900_000_000 },
            Error::SelfCheck { program: "app/avalanche-game".into(), why: "exit status: 3".into() },
            Error::Download { object: "ab.zst".into(), tries: vec!["files: timed out".into()] },
            Error::Refused("files[0].path".into()),
            Error::Unfinished("x".into()),
            Error::Local,
            Error::Unconfirmed,
            Error::Old,
            Error::BackUp("a game plays".into()),
        ];
        for error in errors {
            let told = of(&error);
            assert!(!told.good && told.text.ends_with('.'), "{told:?}");
            for word in ["hash", "pointer", "journal", "manifest", "signature", "zst", "stage"] {
                assert!(!told.text.contains(word), "{told:?}");
            }
        }
        assert!(of(&Error::Stopped).good);
        assert_eq!(of(&Error::Space { need: 1_300_000_000, free: 900_000_000 }).text.matches("GB").count(), 1);
        assert_eq!((size(0), size(999_999), size(48_100_000)), ("0 KB".into(), "1000 KB".into(), "48.1 MB".into()));
    }
}
