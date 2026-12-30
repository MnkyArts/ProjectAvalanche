use crate::app::Launcher;
use crate::jobs::Program;
use crate::update::Update;
use crate::update_flow::{Phase, rate_line};
use crate::updater::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Setup,
    Extracting,
    Repair,
    Ready,
    Update,
    Downloading,
    Installing,
    Updated,
    WaitGame,
    WaitServer,
    Running,
    Failed,
    UpdFailed,
    TitleUpdate,
    TuDownloading,
    TuInstalling,
    TuFailed,
}

impl PlayState {
    pub const ALL: [Self; 17] = [
        Self::Setup,
        Self::Extracting,
        Self::Repair,
        Self::Ready,
        Self::Update,
        Self::Downloading,
        Self::Installing,
        Self::Updated,
        Self::WaitGame,
        Self::WaitServer,
        Self::Running,
        Self::Failed,
        Self::UpdFailed,
        Self::TitleUpdate,
        Self::TuDownloading,
        Self::TuInstalling,
        Self::TuFailed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Extracting => "extracting",
            Self::Repair => "repair",
            Self::Ready => "ready",
            Self::Update => "update",
            Self::Downloading => "downloading",
            Self::Installing => "installing",
            Self::Updated => "updated",
            Self::WaitGame => "waitgame",
            Self::WaitServer => "waitserver",
            Self::Running => "running",
            Self::Failed => "failed",
            Self::UpdFailed => "updfailed",
            Self::TitleUpdate => "titleupdate",
            Self::TuDownloading => "tudownloading",
            Self::TuInstalling => "tuinstalling",
            Self::TuFailed => "tufailed",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CancelSetup,
    WhatsNew,
    PlayInstead,
    ShowLog,
    Retry,
    CopyLog,
    OpenLog,
    RetryUpdate,
    CopyReason,
    InstallTuFile,
    CancelTuDownload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Bold(String),
    Link(String, Action),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    Solid,
    Progress(f32),
    Outline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    None,
    Play,
    Download,
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub state: PlayState,
    pub label: String,
    pub glyph: Glyph,
    pub fill: Fill,
    pub pause: bool,
    pub sub: Vec<Span>,
    pub notice: bool,
    pub warn: bool,
    pub status: String,
    pub version: String,
    pub channel: String,
    pub setup: bool,
    pub update_step: bool,
    pub update_note: Option<String>,
}

// PORT(choice): the approved mockup's sample values for `--state` (app.js `STATES`, `CH.Release`, `NEXT.Release`):
// v0.4.4 on Release, v0.4.5 next, 112 MB, 42 % / 63 %, "2 mods on", the exit code 101; test tooling, never shown
// without `--state`. The console had no launcher.
const SAMPLE_VERSION: &str = "v0.4.4";
const SAMPLE_NEXT: &str = "v0.4.5";
const SAMPLE_CHANNEL: &str = "Release";

fn text(s: &str) -> Span {
    Span::Text(s.to_owned())
}

fn link(s: &str, action: Action) -> Span {
    Span::Link(s.to_owned(), action)
}

impl View {
    pub fn sample(state: PlayState) -> Self {
        let (cur, next) = (SAMPLE_VERSION, SAMPLE_NEXT);
        let ready = "Game data ready · 2 mods on";
        let mut v = View {
            state,
            label: "PLAY".into(),
            glyph: Glyph::Play,
            fill: Fill::Solid,
            pause: false,
            sub: Vec::new(),
            notice: false,
            warn: false,
            status: ready.into(),
            version: cur.into(),
            channel: SAMPLE_CHANNEL.into(),
            setup: false,
            update_step: false,
            update_note: None,
        };
        let update = "UPDATE · 112 MB".to_owned();
        match state {
            PlayState::Setup => {
                (v.label, v.glyph, v.warn, v.status, v.setup) =
                    ("SET UP GAME".into(), Glyph::None, true, "No game data yet".into(), true);
            }
            PlayState::Extracting => {
                (v.label, v.glyph, v.fill, v.setup) =
                    ("EXTRACTING 42 %".into(), Glyph::None, Fill::Progress(0.42), true);
                v.sub = vec![text("About 3 min left · "), link("Cancel", Action::CancelSetup)];
                v.status = "Extracting game data from your disc image".into();
            }
            PlayState::Repair => {
                (v.label, v.glyph, v.warn, v.status) =
                    ("REPAIR GAME DATA".into(), Glyph::None, true, "Game data needs a repair".into());
                v.sub = vec![text(
                    "12 files are missing or changed since the setup. The repair reads them again from your disc image.",
                )];
            }
            PlayState::Ready => {}
            PlayState::Update => {
                (v.label, v.glyph) = (update, Glyph::Download);
                v.sub = vec![
                    text(&format!("{next} is out. ")),
                    link("What's new", Action::WhatsNew),
                    text(" · "),
                    link(&format!("Play {cur} instead"), Action::PlayInstead),
                ];
            }
            PlayState::Downloading => {
                (v.label, v.glyph, v.fill, v.pause) =
                    ("DOWNLOADING 63 %".into(), Glyph::None, Fill::Progress(0.63), true);
                v.sub = vec![text("2.1 MB/s · about 40 s left")];
                v.status = format!("Downloading {next}");
            }
            PlayState::Installing => {
                (v.label, v.glyph, v.fill) = ("INSTALLING…".into(), Glyph::None, Fill::Progress(1.0));
                v.sub = vec![text(
                    "The launcher closes and opens again by itself. Your settings, saves and game data stay.",
                )];
                v.status = format!("Installing {next}");
            }
            PlayState::Updated => {
                v.sub = vec![text(&format!("Updated to {next}. ")), link("What's new", Action::WhatsNew)];
                v.version = next.into();
            }
            PlayState::WaitGame => {
                (v.label, v.glyph, v.fill) = ("RUNNING".into(), Glyph::None, Fill::Outline);
                v.sub = vec![text(&format!("{next} is downloaded and installs when you close the game."))];
                v.status = "Game running".into();
            }
            PlayState::WaitServer => {
                (v.label, v.glyph) = ("STOP SERVER AND UPDATE".into(), Glyph::Download);
                v.sub = vec![text(&format!("{next} is downloaded. Updating stops your server (3 players)."))];
                v.status = "Server running".into();
            }
            PlayState::Running => {
                (v.label, v.glyph, v.fill) = ("RUNNING".into(), Glyph::None, Fill::Outline);
                v.sub = vec![text("SSX (2012) is running. "), link("Show log", Action::ShowLog)];
                v.status = "Game running".into();
            }
            PlayState::Failed => {
                v.notice = true;
                v.sub = vec![
                    Span::Bold("The game closed with an error (exit code 101).".into()),
                    text(" "),
                    link("Retry", Action::Retry),
                    text(" · "),
                    link("Copy log", Action::CopyLog),
                    text(" · "),
                    link("Open the log", Action::OpenLog),
                ];
                (v.warn, v.status) = (true, "Last start failed".into());
            }
            PlayState::UpdFailed => {
                (v.label, v.glyph, v.notice) = (update, Glyph::Download, true);
                v.sub = vec![
                    Span::Bold("The download stopped: the connection was lost.".into()),
                    text(" "),
                    link("Retry", Action::RetryUpdate),
                    text(" · "),
                    link("Copy log", Action::CopyReason),
                    text(" · "),
                    link(&format!("Play {cur}"), Action::PlayInstead),
                ];
                (v.warn, v.status) = (true, "Update not installed".into());
            }
            PlayState::TitleUpdate | PlayState::TuDownloading | PlayState::TuInstalling | PlayState::TuFailed => {
                let step = match state {
                    PlayState::TuDownloading => TuStep::Downloading { received: 3_913_728, total: 9_318_400 },
                    PlayState::TuInstalling => TuStep::Installing,
                    PlayState::TuFailed => TuStep::Failed(
                        "XboxUnity could not be reached. Check the internet connection and try again.".into(),
                    ),
                    _ => TuStep::Offer,
                };
                tu_step(&mut v, &step);
            }
        }
        v
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TuStep {
    Offer,
    Downloading { received: u64, total: u64 },
    Installing,
    Failed(String),
}

pub fn tu_step(v: &mut View, step: &TuStep) {
    use crate::tu_words as w;
    let size = megabytes(crate::tu_download::TU_3_02.size);
    let offer = format!("DOWNLOAD 3.02 \u{b7} {size}");
    (v.update_step, v.warn, v.status, v.notice) = (true, true, w::STATUS.into(), false);
    let file = Span::Link(w::FROM_FILE.into(), Action::InstallTuFile);
    match step {
        TuStep::Offer => {
            (v.state, v.label, v.glyph, v.fill) = (PlayState::TitleUpdate, offer, Glyph::Download, Fill::Solid);
            v.sub = vec![Span::Text(w::OFFER.into()), file];
        }
        TuStep::Downloading { received, total } => {
            let fraction = if *total == 0 { 0.0 } else { (*received as f32 / *total as f32).clamp(0.0, 1.0) };
            let pct = (*received).min(*total) * 100 / (*total).max(1);
            (v.state, v.label, v.glyph, v.fill) =
                (PlayState::TuDownloading, format!("DOWNLOADING {pct} %"), Glyph::None, Fill::Progress(fraction));
            v.sub = vec![
                Span::Text(format!("{} \u{b7} ", w::progress(*received, *total))),
                Span::Link("Cancel".into(), Action::CancelTuDownload),
            ];
            v.status = "Downloading title update 3.02 from XboxUnity".into();
        }
        TuStep::Installing => {
            (v.state, v.label, v.glyph, v.fill) =
                (PlayState::TuInstalling, "INSTALLING 3.02\u{2026}".into(), Glyph::None, Fill::Progress(1.0));
            v.sub = vec![Span::Text(w::INSTALLING.into())];
            v.status = "Installing title update 3.02".into();
        }
        TuStep::Failed(text) => {
            (v.state, v.label, v.glyph, v.fill, v.notice) =
                (PlayState::TuFailed, offer, Glyph::Download, Fill::Solid, true);
            v.sub = vec![Span::Bold(text.clone()), Span::Text(" ".into()), file];
        }
    }
}

pub fn megabytes(bytes: u64) -> String {
    format!("{:.0} MB", (bytes as f64 / 1e6).max(1.0))
}

pub fn build_label(version: &str, number: Option<u16>) -> String {
    match number {
        Some(_) if !version.contains('-') => version.to_owned(),
        _ => ssx_core::build::shown_as(version, number),
    }
}

pub fn channel_of(version: &str) -> &'static str {
    match version.split_once('-').map(|(_, pre)| pre) {
        Some(pre) if pre.starts_with("dev") => "Dev",
        Some(pre) if pre.starts_with("rc") => "Release candidate",
        _ => "Release",
    }
}

impl Launcher {
    pub fn play_view(&self) -> View {
        let version = format!("v{}", build_label(ssx_core::build::VERSION, ssx_core::build::this().number()));
        let channel = channel_of(ssx_core::build::VERSION).to_owned();
        let mut v = View { version, channel, ..View::sample(PlayState::Ready) };
        let mods = self.mods.snapshot.as_ref().map_or(0, |s| s.rows.iter().filter(|r| r.enabled).count());
        v.status = match mods {
            0 => "Game data ready".to_owned(),
            1 => "Game data ready · 1 mod on".to_owned(),
            n => format!("Game data ready · {n} mods on"),
        };
        v.sub.clear();
        let phase = self.update_phase();
        if let Some(p) = self.setup_progress() {
            let pct = (p.fraction * 100.0).floor().clamp(0.0, 100.0);
            (v.state, v.label, v.glyph, v.fill, v.setup) = (
                PlayState::Extracting,
                format!("EXTRACTING {pct:.0} %"),
                Glyph::None,
                Fill::Progress(p.fraction),
                true,
            );
            v.sub = vec![Span::Text(format!("{} · ", p.line)), Span::Link("Cancel".into(), Action::CancelSetup)];
            if let Some(Phase::Ready { next }) = &phase {
                v.sub.push(Span::Text(format!(" · {next} installs after the setup")));
            }
            v.status = "Extracting game data from your disc image".into();
            return v;
        }
        match &phase {
            Some(Phase::Getting { next, fraction, received, total }) => {
                let pct = (fraction * 100.0).floor().clamp(0.0, 100.0);
                (v.state, v.label, v.glyph, v.fill) =
                    (PlayState::Downloading, format!("DOWNLOADING {pct:.0} %"), Glyph::None, Fill::Progress(*fraction));
                v.pause = self.updates.is_some();
                let line = match self.updates.as_ref().is_some_and(crate::updater::Updates::pausing) {
                    true => "Pausing\u{2026}".to_owned(),
                    false => rate_line(self.flow.rate.per_second(), *received, *total),
                };
                v.sub = vec![Span::Text(line)];
                v.status = format!("Downloading {next}");
                return v;
            }
            Some(Phase::Installing { next, restarts }) => {
                (v.state, v.label, v.glyph, v.fill) =
                    (PlayState::Installing, "INSTALLING\u{2026}".into(), Glyph::None, Fill::Progress(1.0));
                v.sub = vec![Span::Text(installing_line(*restarts).to_owned())];
                v.status = format!("Installing {next}");
                return v;
            }
            _ => {}
        }
        if let Some(done) = self.data_view(&mut v) {
            return done;
        }
        if self.running() {
            (v.state, v.label, v.glyph, v.fill) = (PlayState::Running, "RUNNING".into(), Glyph::None, Fill::Outline);
            let name = self.started.name();
            v.sub = vec![Span::Text(format!("{name} is running. ")), Span::Link("Show log".into(), Action::ShowLog)];
            v.status = match self.started {
                Program::Game => "Game running".into(),
                _ => format!("{name} running"),
            };
            if let Some(Phase::Ready { next }) = &phase {
                v.state = PlayState::WaitGame;
                let what = if self.started == Program::Game { "the game".to_owned() } else { name.to_owned() };
                v.sub = vec![Span::Text(format!("{next} is downloaded and installs when you close {what}."))];
            }
            return v;
        }
        if let Some(Phase::Ready { next }) = &phase {
            if self.host.server_running() {
                (v.state, v.label, v.glyph) = (PlayState::WaitServer, "STOP SERVER AND UPDATE".into(), Glyph::Download);
                let line = match self.flow.stopping_server {
                    true => format!("{next} is downloaded. The server is stopping; the update follows."),
                    false => format!("{next} is downloaded. Updating stops your server."),
                };
                v.sub = vec![Span::Text(line)];
                v.status = "Server running".into();
                return v;
            }
            let line = if self.mods.install.is_some() {
                format!("{next} is downloaded and installs when the mod install has ended.")
            } else if self.host.busy() {
                format!("{next} is downloaded and installs when the server's preparation has ended.")
            } else {
                format!("{next} is downloaded and checked.")
            };
            (v.state, v.label, v.glyph, v.fill) =
                (PlayState::Installing, "INSTALLING\u{2026}".into(), Glyph::None, Fill::Progress(1.0));
            v.sub = vec![Span::Text(line)];
            v.status = format!("Installing {next}");
            return v;
        }
        if let Some((step, note)) = self.tu_step_now() {
            tu_step(&mut v, &step);
            v.update_note = note;
            return v;
        }
        if let Some(done) = self.failed_view(&mut v) {
            return done;
        }
        if let Some(phase) = &phase {
            self.offer_view(&mut v, phase);
            if v.state != PlayState::Ready {
                return v;
            }
        }
        if let Update::Available(release) = &self.update
            && crate::update::managed_by_recomplauncher()
        {
            v.sub = vec![Span::Text(format!("v{} is out: update it in RecompLauncher.", release.version))];
            return v;
        }
        if let Some((_, newer)) = &self.flow.updated_from {
            v.state = PlayState::Updated;
            v.sub = match newer {
                true => vec![
                    Span::Text(format!("Updated to {}. ", v.version)),
                    Span::Link("What's new".into(), Action::WhatsNew),
                ],
                false => vec![Span::Text(format!("Went back to {}.", v.version))],
            };
            return v;
        }
        let lacks = self.updates.as_ref().and_then(|u| u.looked.as_ref()).map_or(0, |l| l.lacks);
        if lacks > 0 {
            let files = crate::updater::words::files(lacks);
            v.sub = vec![Span::Text(format!("This installation lacks {files}: repair it in Settings, Updates."))];
            (v.warn, v.status) = (true, "Program files missing".into());
            return v;
        }
        if let Some(line) = crate::words::repair_line(&self.program_missing) {
            v.sub = vec![Span::Text(line)];
            (v.warn, v.status) = (true, "Program files missing".into());
            return v;
        }
        match (&self.setup_message, self.mods_line()) {
            (Some((true, message)), _) => v.sub = vec![Span::Text(message.clone())],
            (_, Some((line, problems))) if problems => {
                v.sub = vec![Span::Text(line)];
                v.warn = true;
            }
            _ => {}
        }
        v
    }

    fn tu_step_now(&self) -> Option<(TuStep, Option<String>)> {
        if !self.tu_needed() {
            return None;
        }
        if let Some(download) = &self.tu.download {
            let watch = download.watch();
            let step = match watch.installing() {
                true => TuStep::Installing,
                false => TuStep::Downloading { received: watch.received(), total: crate::tu_download::TU_3_02.size },
            };
            return Some((step, None));
        }
        if self.tu.install.is_some() || (self.tu.reading() && self.tu.message.is_some()) {
            return Some((TuStep::Installing, None));
        }
        if let Some(failure) = &self.tu.download_failed {
            let (text, detail) = crate::tu_words::failure(failure);
            return Some((TuStep::Failed(text), detail));
        }
        Some((TuStep::Offer, self.tu.message.as_ref().map(|(_, text)| text.clone())))
    }

    fn data_view(&self, v: &mut View) -> Option<View> {
        if !self.data_ready {
            let line = crate::data_state::unplayable_line(&self.data_state).to_owned();
            if self.data_state.needs_repair() {
                (v.state, v.label, v.glyph, v.warn) = (PlayState::Repair, "REPAIR GAME DATA".into(), Glyph::None, true);
                v.sub = vec![Span::Text(line)];
                v.status = "Game data needs a repair".into();
            } else {
                (v.state, v.label, v.glyph, v.warn, v.setup) =
                    (PlayState::Setup, "SET UP GAME".into(), Glyph::None, true, true);
                v.status = match &self.data_state {
                    ssx_assets::folder::State::Unfinished => "Setup unfinished".into(),
                    state if !crate::data_state::may_set_up(state) => {
                        v.sub = vec![Span::Text(line)];
                        "Game data: a newer version's".into()
                    }
                    _ => "No game data yet".into(),
                };
            }
            return Some(v.clone());
        }
        if self.tracks.is_empty() || !self.data_state.is_complete() {
            (v.state, v.label, v.glyph, v.warn) = (PlayState::Repair, "REPAIR GAME DATA".into(), Glyph::None, true);
            let dir = self.settings.big_root().join(crate::catalog::TRACKS_DIR);
            let line = match self.tracks.is_empty() {
                true => format!("No tracks found under {}.", dir.display()),
                false => crate::data_state::HERO_JOIN_REPAIR.to_owned(),
            };
            v.sub = vec![Span::Text(line)];
            v.status = "Game data needs a repair".into();
            return Some(v.clone());
        }
        None
    }

    fn failed_view(&self, v: &mut View) -> Option<View> {
        let start_failed = |v: &mut View, lead: String| {
            (v.state, v.notice, v.warn) = (PlayState::Failed, true, true);
            v.sub = vec![
                Span::Bold(lead),
                Span::Text(" ".into()),
                Span::Link("Retry".into(), Action::Retry),
                Span::Text(" · ".into()),
                Span::Link("Open the log".into(), Action::OpenLog),
            ];
            v.status = "Last start failed".into();
            Some(v.clone())
        };
        if let Some(e) = &self.launch_error {
            return start_failed(v, e.clone());
        }
        if let Some(status) =
            self.viewer.as_ref().and_then(|viewer| viewer.status()).filter(|s| s != crate::jobs::NORMALLY)
        {
            return start_failed(v, format!("{} {status}.", self.started.name()));
        }
        let Some(Phase::Failed { bytes, text, .. }) = self.update_phase() else { return None };
        (v.state, v.notice, v.warn, v.glyph) = (PlayState::UpdFailed, true, true, Glyph::Download);
        v.label = match bytes {
            Some(bytes) if bytes > 0 => format!("UPDATE \u{b7} {}", megabytes(bytes)),
            _ => "UPDATE".into(),
        };
        v.sub = vec![
            Span::Bold(text),
            Span::Text(" ".into()),
            Span::Link("Retry".into(), Action::RetryUpdate),
            Span::Text(" · ".into()),
            Span::Link("Copy log".into(), Action::CopyReason),
            Span::Text(" · ".into()),
            Span::Link(format!("Play {}", v.version), Action::PlayInstead),
        ];
        v.status = "Update not installed".into();
        Some(v.clone())
    }

    fn offer_view(&self, v: &mut View, phase: &Phase) {
        let instead = Span::Link(format!("Play {} instead", v.version), Action::PlayInstead);
        let size = |bytes: u64| if bytes > 0 { format!(" \u{b7} {}", megabytes(bytes)) } else { String::new() };
        match phase {
            Phase::Offer { next, bytes, kind, line } => {
                v.state = PlayState::Update;
                v.glyph = Glyph::Download;
                v.label = match kind {
                    // PORT(choice): the way back from a withdrawn build is GO BACK with its size, in UPDATE's look (the
                    // approved mockup has no state for it; its words are the updater's, `words::step`). The console
                    // had no launcher.
                    Kind::Withdrawn => format!("GO BACK{}", size(*bytes)),
                    _ => format!("UPDATE{}", size(*bytes)),
                };
                v.sub = match line {
                    None => vec![
                        Span::Text(format!("{next} is out. ")),
                        Span::Link("What's new".into(), Action::WhatsNew),
                        Span::Text(" \u{b7} ".into()),
                        instead,
                    ],
                    Some(line) => vec![Span::Text(format!("{line} ")), instead],
                };
                if *kind == Kind::Withdrawn {
                    (v.warn, v.status) = (true, "Your version was withdrawn".into());
                }
            }
            Phase::Paused { bytes, .. } => {
                (v.state, v.glyph, v.label) = (PlayState::Update, Glyph::Download, format!("UPDATE{}", size(*bytes)));
                v.sub = vec![
                    Span::Text("Paused: what is downloaded stays. ".into()),
                    Span::Link("What's new".into(), Action::WhatsNew),
                    Span::Text(" \u{b7} ".into()),
                    instead,
                ];
            }
            _ => {}
        }
    }
}

fn installing_line(restarts: bool) -> &'static str {
    match restarts {
        true => "The launcher closes and opens again by itself. Your settings, saves and game data stay.",
        false => "The new files are put in place. Your settings, saves and game data stay.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_has_its_name_and_a_sample() {
        for s in PlayState::ALL {
            assert_eq!(PlayState::parse(s.name()), Some(s));
            assert_eq!(View::sample(s).state, s);
        }
        assert_eq!(PlayState::parse("nope"), None);
        assert!(View::sample(PlayState::Setup).setup && View::sample(PlayState::Extracting).setup);
        assert!(View::sample(PlayState::Downloading).pause);
        assert!(View::sample(PlayState::Failed).notice && View::sample(PlayState::UpdFailed).notice);
        assert_eq!(View::sample(PlayState::Updated).version, "v0.4.5");
        for s in [PlayState::TitleUpdate, PlayState::TuDownloading, PlayState::TuInstalling, PlayState::TuFailed] {
            assert!(View::sample(s).update_step && !View::sample(s).setup, "{s:?}");
        }
        assert!(View::sample(PlayState::TuFailed).notice && !View::sample(PlayState::TitleUpdate).notice);
        assert_eq!(View::sample(PlayState::TitleUpdate).label, "DOWNLOAD 3.02 \u{b7} 9 MB");
        assert_eq!(View::sample(PlayState::TuDownloading).label, "DOWNLOADING 42 %");
    }

    #[test]
    fn the_channel_follows_the_version() {
        assert_eq!(channel_of("0.4.4"), "Release");
        assert_eq!(channel_of("0.4.5-rc.2"), "Release candidate");
        assert_eq!(channel_of("0.5.0-dev.215"), "Dev");
        assert_eq!(channel_of("0.4.5-dev"), "Dev");
    }
}
