use eframe::egui;
use ssx_assets::content::tuner::TUNER_FILE;

use crate::app::Launcher;
use crate::art::{Slot, Source};
use crate::data_folder::moving::Way;
use crate::data_place::beside_the_game;
use crate::data_state;
use crate::settings::Settings;
use crate::setup_flow::gb;
use crate::ui::settings::table::{Button, Control, Group, Input, Key, Row, Table};

// PORT(choice): the DATA sections' words, the approved mockup's app.js `S.DATA` (the rows Status, Disc image with its
// path, Data folder, Check and repair, "Tuner pack and profile", App folder, Picture cache and their lines), with the
// launcher's own states: a folder that is gone, a better folder, a move asked, under way or not ended, game data found
// in the folder chosen, each a row with its answers; every folder and file of the Files page with its path. The
// console had no launcher.
const DATA_LEAD: &str = "The data extracted from your own disc image. The image is only read, never changed.";
const STORAGE_LEAD: &str = "Where everything is.";

fn buttons(list: &[(&str, bool)]) -> Control {
    Control::Buttons(list.iter().map(|(label, on)| Button::new(*label).enabled(*on)).collect())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Change,
    Beside,
    Default,
    Move,
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            Choice::Change => "Change\u{2026}",
            Choice::Beside => "Beside the game",
            Choice::Default => "In your folder (default)",
            Choice::Move => "Move\u{2026}",
        }
    }
}

const GONE: u8 = 0;
const WARNED: u8 = 1;
const MOVING: u8 = 2;
const PENDING: u8 = 3;
const PLANNED: u8 = 4;
const FOUND: u8 = 5;

impl Launcher {
    pub(super) fn game_data_table(&mut self, ctx: &egui::Context) -> Table {
        let shown = self.page == crate::ui::Page::Settings && self.settings_tab == crate::ui::SettingsTab::GameData;
        if shown {
            self.check_remembered_image(ctx);
            if !self.data_ready {
                self.judge_data_folder(ctx);
            }
        }
        let busy = self.job.is_some();
        let place_busy = busy || self.data_place.busy();
        let (_, word) = data_state::status(&self.data_state);
        let status = Row::new(
            Key::DataStatus,
            "Status",
            data_state::folder_line(&self.data_state),
            Control::Mono(word.to_uppercase()),
        );
        let notice = data_state::notice(&self.data_state)
            .filter(|_| !busy && (self.data_state.needs_repair() || !data_state::may_set_up(&self.data_state)))
            .map(|(_, text)| text);
        let (check, note) = self.image_check_text();
        let mut lines: Vec<String> = Vec::new();
        match check {
            Some(Ok(text)) | Some(Err(text)) => lines.push(text),
            None if self.checking.is_some() => lines.push("Checking the image\u{2026}".to_owned()),
            None if self.settings.iso.is_some() => lines.push("Only read, never changed".to_owned()),
            None => lines.push("None selected. Only read, never changed".to_owned()),
        }
        lines.extend(note.map(str::to_owned));
        let label = if self.settings.iso.is_some() {
            "Another disc image\u{2026}"
        } else {
            "Select SSX (2012) Xbox 360 ISO\u{2026}"
        };
        let mut image = Row::new(Key::DiscImage, "Disc image", lines.join(". "), buttons(&[(label, !busy)]));
        if let Some(iso) = &self.settings.iso {
            image = image.path(iso.display().to_string());
        }
        let mut words: Vec<String> = Vec::new();
        if !self.data_ready {
            match self.data_folder_words() {
                Some(Ok((free, warnings))) => {
                    words.push(free);
                    words.extend(warnings.into_iter().map(str::to_owned));
                }
                Some(Err(refusal)) => words.push(refusal),
                None => words.push("Looking at the folder\u{2026}".to_owned()),
            }
        }
        if self.data_place.busy() && self.data_place.moving.is_none() {
            words.push("Looking at the folder\u{2026}".to_owned());
        }
        if let Some((_, text)) = &self.data_place.message {
            words.push(text.clone());
        }
        if !self.viewer_closed() {
            words.push("The game data move once the game (or a tool) has closed".to_owned());
        }
        let choices: Vec<(&str, bool)> = self.folder_choices().iter().map(|(c, on)| (c.label(), *on)).collect();
        let folder = Row::new(Key::DataFolder, "Data folder", words.join(". "), buttons(&choices))
            .path(self.settings.game_data().display().to_string());
        let mut rows = vec![status, image, folder];
        rows.extend(self.data_questions(place_busy));
        rows.extend(self.check_repair_row(busy));
        Table::new(DATA_LEAD, vec![Group::new("", rows), Group::new("Level-15 data", vec![self.tuner_row()])])
            .notice(notice)
    }
}

impl Launcher {
    fn data_questions(&self, busy: bool) -> Vec<Row> {
        use std::sync::atomic::Ordering;
        let mut rows = Vec::new();
        let ask = |at: u8, name: &str, line: String, answers: &[(&str, bool)]| {
            Row::new(Key::DataQuestion(at), name, line, buttons(answers))
        };
        if self.settings.game_data_gone(&self.data_state) {
            let line = format!(
                "Your game data were in {}, and that folder is not there now. If it is on a drive that is not \
                 connected, connect it and look again; if you moved the folder, locate it. Set up anew only if they \
                 are gone",
                self.settings.game_data().display()
            );
            let free = !self.data_place.busy();
            rows.push(ask(GONE, "Folder not found", line, &[("Look again", free), ("Locate folder\u{2026}", free)]));
        }
        if let Some(place) = &self.data_place.warned {
            let mut line = format!("Another folder would be better than {}", place.folder.display());
            for warning in &place.warnings {
                line = format!("{line}. {}", crate::folder_words::warning(*warning));
            }
            let answers = [("Choose another folder\u{2026}", !busy), ("Use this folder anyway", !busy)];
            rows.push(ask(WARNED, "Data folder", line, &answers));
        }
        if let Some(moving) = &self.data_place.moving {
            let now = moving.now.lock().map(|now| now.clone()).unwrap_or_default();
            let line = match now.total {
                0 => "Moving the game data\u{2026}".to_owned(),
                total => format!(
                    "{:.0} %: {} ({} of {})",
                    now.done as f64 / total as f64 * 100.0,
                    now.step,
                    gb(now.done),
                    gb(total)
                ),
            };
            let stopping = moving.cancel.load(Ordering::Acquire);
            let label = if stopping { "Stopping\u{2026}" } else { "Stop" };
            rows.push(ask(MOVING, "Moving the game data", line, &[(label, !stopping)]));
            return rows;
        }
        match &self.data_place.pending {
            Some(Ok(journal)) => {
                let line = format!(
                    "A move of the game data from {} to {} has not ended. Until it has, the game plays them where they \
                     were",
                    journal.from.display(),
                    journal.to.display()
                );
                let whole = ssx_assets::folder::state(&journal.to).is_complete();
                let second = if whole { "Leave the old files" } else { "Undo" };
                rows.push(ask(PENDING, "Move not ended", line, &[("Go on", !busy), (second, !busy)]));
            }
            Some(Err(why)) => {
                rows.push(ask(PENDING, "Move not ended", format!("A move of the game data cannot go on: {why}"), &[]));
            }
            None => {}
        }
        if let Some(planned) = &self.data_place.planned {
            let mut line = match planned.way {
                Way::Rename => format!(
                    "Move the game data to {}? On this drive the folder is renamed, in a moment",
                    planned.to.display()
                ),
                Way::Copy => format!(
                    "Move the game data ({}) to {}? They are copied and read back, then the old files are deleted. \
                     {} free there",
                    gb(planned.bytes),
                    planned.to.display(),
                    gb(planned.free)
                ),
            };
            if planned.others {
                line = format!("{line}. Your own files in {} stay there", planned.from.display());
            }
            for warning in &planned.warnings {
                line = format!("{line}. {}", crate::folder_words::warning(*warning));
            }
            let answers = [("Move", !busy && self.viewer_closed()), ("Cancel", true)];
            rows.push(ask(PLANNED, "Move the game data?", line, &answers));
        }
        if let Some(found) = &self.data_place.found {
            let line = format!(
                "There are game data in {} already. Use them instead? The ones in {} stay where they are",
                found.display(),
                self.settings.game_data().display()
            );
            rows.push(ask(FOUND, "Game data found", line, &[("Use them", !busy), ("Cancel", true)]));
        }
        rows
    }

    fn check_repair_row(&self, busy: bool) -> Option<Row> {
        let needed = busy
            || !self.data_ready
            || self.data_state.needs_repair()
            || self.other_image()
            || self.image_for_unmarked();
        if !needed {
            return None;
        }
        let mut line = String::new();
        let control = if let Some(p) = self.setup_progress() {
            line = format!("{:.0} %  \u{b7}  {}", p.fraction * 100.0, p.line);
            let cancelling = self.job.as_ref().is_some_and(|j| j.cancelling());
            buttons(&[(if cancelling { "Cancelling\u{2026}" } else { "Cancel" }, !cancelling)])
        } else {
            let newer = !data_state::may_set_up(&self.data_state);
            let ready = matches!(self.check, Some(Ok(_)))
                && !self.running()
                && !newer
                && !self.data_folder_refused()
                && !self.data_place.busy();
            if newer {
                line = "Choose another data folder first: a newer version set this one up".to_owned();
            } else if !ready {
                line = "Select a valid image first; the game must not be running".to_owned();
            }
            buttons(&[(data_state::button(&self.data_state), ready)])
        };
        if let Some((_, message)) = &self.setup_message {
            line = if line.is_empty() { message.clone() } else { format!("{line}. {message}") };
        }
        if line.is_empty() {
            line = "Compares every file with the disc image; only what differs is written again".to_owned();
        }
        Some(Row::new(Key::CheckRepair, "Check and repair", line, control))
    }

    fn tuner_row(&self) -> Row {
        let installing = self.tuner.install.is_some();
        let target = crate::tuner_page::Target::active(&self.app_dir, &self.profiles);
        let installed = self.tuner.snapshot.as_ref().and_then(|s| s.installed.as_ref());
        let mut line = match &self.tuner.snapshot {
            Some(snapshot) => match &snapshot.installed {
                Some(loaded) => match snapshot.bytes {
                    Some(bytes) => format!("{}: installed ({} bytes)", loaded.line(), bytes),
                    None => format!("{}: installed", loaded.line()),
                },
                None => match &snapshot.error {
                    Some(e) => format!("Not installed: the game keeps the disc's 10 levels. {e}"),
                    None => "Not installed: the game keeps the disc's 10 levels".to_owned(),
                },
            },
            None => "Reading the tuner folder\u{2026}".to_owned(),
        };
        if installing {
            line = "Checking and copying\u{2026}".to_owned();
        }
        if let Some((_, text)) = &self.tuner.message {
            line = format!("{line}. {text}");
        }
        let mut list = vec![("Install\u{2026}", !installing && target.is_some())];
        if installed.is_some() {
            list.push(("Remove\u{2026}", !installing));
        }
        list.push(("Open the tuner folder", true));
        let row = Row::new(Key::TunerPack, "Tuner pack and profile", line, buttons(&list)).words("level 15 tuner save");
        match installed {
            Some(_) => row.path(self.tuner_root.join(TUNER_FILE).display().to_string()),
            None => row,
        }
    }
}

fn storage_lead() -> String {
    use ssx_assets::app_folder::{PORTABLE_FOLDER, PORTABLE_MARKER, Source};
    let Ok(folder) = ssx_assets::app_folder::current() else { return STORAGE_LEAD.to_owned() };
    let how = match folder.source {
        Source::System => format!("Put an empty {PORTABLE_MARKER} beside the launcher to keep it all in one folder."),
        Source::Portable => format!(
            "Portable mode is on: delete {PORTABLE_MARKER} beside the launcher to use the system's folder again (your \
             files stay in {PORTABLE_FOLDER})."
        ),
        Source::RecompLauncherEnv | Source::RecompLauncherFolder => {
            "RecompLauncher keeps the app folder and backs up your profiles; uninstalling the game there removes the \
             rest of it (mods, DLC, your online identity)."
                .to_owned()
        }
        Source::Home => {
            "PROJECT_AVALANCHE_HOME names the app folder; unset it to use the folder the rule finds otherwise."
                .to_owned()
        }
    };
    let mut parts = vec![STORAGE_LEAD.to_owned(), how];
    parts.extend(folder.ignored.iter().map(|note| format!("{note}.")));
    parts.join(" ")
}

impl Launcher {
    pub(super) fn storage_table(&mut self) -> Table {
        if self.files_frame != self.frame.checked_sub(1) {
            self.save_exists = self.save_path.as_ref().is_some_and(|p| p.is_file());
        }
        self.files_frame = Some(self.frame);
        let mut line = "Settings, profiles, mods, logs".to_owned();
        if let Some((Key::AppFolder, why)) = &self.redesign.settings.refused {
            line = format!("{line}. Not opened: {why}");
        }
        let mut rows = vec![
            Row::new(Key::AppFolder, "App folder", line, buttons(&[("Open", true)])).words("portable folder files"),
        ];
        let files = self.files();
        let order = files.iter().enumerate().skip(1).filter(|(_, f)| f.0 == "Picture cache");
        let rest = files.iter().enumerate().skip(1).filter(|(_, f)| f.0 != "Picture cache");
        for (i, (name, path, what)) in order.chain(rest) {
            let key = if *name == "Picture cache" {
                Key::PictureCache
            } else {
                Key::File(u8::try_from(i).unwrap_or(u8::MAX))
            };
            rows.push(Row::new(key, *name, *what, buttons(&[("Copy", true)])).path(path.display().to_string()));
        }
        let pictures = Slot::ALL
            .iter()
            .enumerate()
            .map(|(i, slot)| {
                let (source, note) = match self.gallery.get(*slot) {
                    Some(art) => (
                        match art.source {
                            Source::User => "your file",
                            Source::Disc => "game data",
                            Source::BuiltIn => "built in",
                        },
                        art.note.clone(),
                    ),
                    None if *slot == Slot::Logo => ("none", "Shown only from your file or your game data".to_owned()),
                    None => ("loading", String::new()),
                };
                Row::new(
                    Key::Picture(u8::try_from(i).unwrap_or(u8::MAX)),
                    slot.name(),
                    note,
                    Control::Mono(source.to_owned()),
                )
            })
            .collect();
        let problems = (!self.gallery.problems.is_empty()).then(|| self.gallery.problems.join(" "));
        Table::new(storage_lead(), vec![Group::new("", rows), Group::new("Pictures of this window", pictures)])
            .notice(problems)
    }

    fn files(&self) -> Vec<(&'static str, std::path::PathBuf, &'static str)> {
        let app = self.app_dir.clone();
        let profiles = ssx_assets::profiles::Store::new(&app).dir();
        let (save, save_note) = match &self.save_path {
            Some(save) if self.save_exists => (save.clone(), "The active profile's progress"),
            Some(save) => (save.clone(), "None yet: Play starts the active profile from the beginning"),
            None => (profiles.clone(), "The profiles are not read yet, or cannot be: Settings, Profiles"),
        };
        vec![
            ("App folder", app.clone(), "Settings, profiles, the log"),
            ("Settings", Settings::path(), "Every choice made here"),
            ("Game data", self.settings.game_data(), "The unpacked archives (big/)"),
            ("Profiles", profiles, "One folder per profile: its save, ghosts and mods' records"),
            ("Profile save", save, save_note),
            ("Game log", app.join(crate::jobs::GAME_LOG), "The game's output since Play last started it"),
            ("Tools log", app.join(crate::jobs::VIEWER_LOG), "The asset viewer's output (Settings, Developer tools)"),
            ("Your pictures", app.join("LauncherArt"), "Your own <slot>.png replaces a picture below"),
            ("Picture cache", app.join("LauncherCache"), "Decoded from the game data; safe to delete"),
        ]
    }
}

impl Launcher {
    fn folder_choices(&self) -> Vec<(Choice, bool)> {
        let busy = self.job.is_some() || self.data_place.busy();
        let mut choices = vec![(Choice::Change, !busy)];
        if beside_the_game().is_some_and(|folder| folder != self.settings.game_data()) {
            choices.push((Choice::Beside, !busy));
        }
        choices.push((Choice::Default, !busy && self.settings.game_data.is_some()));
        if self.data_ready {
            let can_move = !busy && self.data_place.pending.is_none() && self.viewer_closed();
            choices.push((Choice::Move, can_move));
        }
        choices
    }

    pub(super) fn apply_data(&mut self, ctx: &egui::Context, key: Key, input: &Input) -> bool {
        let Input::Press(i) = *input else {
            return matches!(
                key,
                Key::DataStatus
                    | Key::DiscImage
                    | Key::DataFolder
                    | Key::DataQuestion(_)
                    | Key::CheckRepair
                    | Key::TunerPack
                    | Key::AppFolder
                    | Key::PictureCache
                    | Key::File(_)
                    | Key::Picture(_)
            );
        };
        let busy = self.job.is_some() || self.data_place.busy();
        match key {
            Key::DiscImage if self.job.is_none() => self.pick_iso(ctx),
            Key::DataFolder => match self.folder_choices().get(i) {
                Some((Choice::Change, true)) => self.pick_data_dir(ctx),
                Some((Choice::Beside, true)) => {
                    if let Some(folder) = beside_the_game() {
                        self.judge_picked_for_setup(ctx, folder);
                    }
                }
                Some((Choice::Default, true)) => {
                    self.settings.game_data = None;
                    self.data_changed();
                }
                Some((Choice::Move, true)) => self.move_data_dir(ctx),
                _ => {}
            },
            Key::DataQuestion(GONE) if !self.data_place.busy() => match i {
                0 => self.data_changed(),
                _ => self.locate_data_dir(ctx),
            },
            Key::DataQuestion(WARNED) if !busy => match (i, self.data_place.warned.clone()) {
                (0, _) => {
                    self.data_place.warned = None;
                    self.pick_data_dir(ctx);
                }
                (_, Some(place)) => self.use_data_folder(place.folder),
                _ => {}
            },
            Key::DataQuestion(MOVING) => {
                if let Some(moving) = &self.data_place.moving {
                    moving.cancel.store(true, std::sync::atomic::Ordering::Release);
                }
            }
            Key::DataQuestion(PENDING) if !busy => match (i, self.data_place.pending.clone()) {
                (0, Some(Ok(_))) => self.start_move(ctx, None),
                (_, Some(Ok(journal))) if ssx_assets::folder::state(&journal.to).is_complete() => self.forget_move(),
                (_, Some(Ok(_))) => self.undo_move(),
                _ => {}
            },
            Key::DataQuestion(PLANNED) => match (i, self.data_place.planned.clone()) {
                (0, Some(planned)) if !busy && self.viewer_closed() => self.start_move(ctx, Some(planned)),
                (1, _) => self.data_place.planned = None,
                _ => {}
            },
            Key::DataQuestion(FOUND) => match (i, self.data_place.found.take()) {
                (0, Some(found)) if !busy => self.use_data_folder(found),
                (0, found) => self.data_place.found = found,
                _ => {}
            },
            Key::CheckRepair => match &self.job {
                Some(job) => job.cancel(),
                None => {
                    let ready = matches!(self.check, Some(Ok(_)))
                        && !self.running()
                        && data_state::may_set_up(&self.data_state)
                        && !self.data_folder_refused()
                        && !self.data_place.busy();
                    if ready {
                        self.start_setup(ctx);
                    }
                }
            },
            Key::TunerPack => self.tuner_pressed(ctx, i),
            Key::AppFolder => {
                if let Err(e) = ssx_assets::setup::open_folder(&self.app_dir) {
                    self.redesign.settings.refused = Some((Key::AppFolder, e));
                }
            }
            Key::File(_) | Key::PictureCache => {
                let name = match key {
                    Key::PictureCache => "Picture cache",
                    _ => "",
                };
                let at = match key {
                    Key::File(n) => usize::from(n),
                    _ => usize::MAX,
                };
                let files = self.files();
                let found = files.iter().enumerate().find(|(n, (file, ..))| *n == at || *file == name);
                if let Some((_, (_, path, _))) = found {
                    ctx.copy_text(path.display().to_string());
                }
            }
            Key::DataStatus | Key::DiscImage | Key::DataQuestion(_) | Key::Picture(_) => {}
            _ => return false,
        }
        true
    }

    fn tuner_pressed(&mut self, ctx: &egui::Context, i: usize) {
        let installed = self.tuner.snapshot.as_ref().and_then(|s| s.installed.as_ref()).is_some();
        let root = self.tuner_root.clone();
        match (i, installed) {
            (0, _) => {
                let target = crate::tuner_page::Target::active(&self.app_dir, &self.profiles);
                if self.tuner.install.is_none()
                    && let Some(target) = target
                    && let Some(file) = rfd::FileDialog::new()
                        .set_title("Install a level-15 save (ssxvprofile) or tuner pack")
                        .pick_file()
                {
                    let data = self.tuner_game_data();
                    self.tuner.start_install(ctx, root, target, file, false, data);
                }
            }
            (1, true) => {
                if self.tuner.install.is_none() {
                    self.tuner.confirm = Some(crate::tuner_page::Confirm::Remove);
                }
            }
            _ => {
                if let Err(e) = ssx_assets::setup::open_folder(&root) {
                    self.tuner.message = Some((false, e));
                }
            }
        }
    }
}
