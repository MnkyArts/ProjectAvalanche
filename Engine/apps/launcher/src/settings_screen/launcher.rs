use eframe::egui;
use ssx_update::types::Channel;

use super::{select, switched};
use crate::app::Launcher;
use crate::ui::footer;
use crate::ui::settings::table::{Button, Control, Group, Input, Key, Row, Table};
use crate::update::Update;
use crate::updater::{Goal, Work, words};

// PORT(choice): the LAUNCHER sections' words, the approved mockup's app.js `S.LAUNCHER` (the rows Channel, Check at
// start, Installed, Previous version, Check now, News on the Play page, Reduce motion with their lines); the Updates
// lead says what this build's updater does: the new one asks the project's two update addresses for a signed update
// and checks every file before it installs (trust.rs), the old one asks GitHub for the latest release. The console had
// no launcher.
const UPDATES_LEAD_NEW: &str = "New versions show on the Play button. The launcher asks the project's two update \
     addresses for a signed update and checks every file before it installs; each update can be undone.";
const LAUNCHER_LEAD: &str = "The launcher itself.";

impl Launcher {
    pub(super) fn updates_table(&self) -> Table {
        let rl = crate::update::managed_by_recomplauncher();
        let at_start = match rl {
            true => Row::new(
                Key::CheckAtStart,
                "Check at start",
                "Always on: RecompLauncher installs the updates, and players and servers need the same version",
                Control::Switch(true),
            )
            .enabled(false),
            false => Row::new(
                Key::CheckAtStart,
                "Check at start",
                "Asks for a new version when the launcher opens",
                Control::Switch(self.settings.check_at_start),
            ),
        }
        .words("auto update");
        let installed = || Row::new(Key::Installed, "Installed", "", Control::Mono(footer::version()));
        let Some(updates) = &self.updates else {
            let (line, more) = self.old_update_line();
            let channel = Row::new(
                Key::Channel,
                "Channel",
                "This version follows the project's latest release on GitHub",
                Control::Mono("Release".into()),
            )
            .words("dev release candidate beta version");
            let previous = Row::new(
                Key::PreviousVersion,
                "Previous version",
                "This version's updater keeps no version before it",
                Control::None,
            )
            .words("rollback downgrade");
            let mut buttons = vec![
                Button::new("Check now")
                    .enabled(!matches!(self.update, Update::Checking(_) | Update::Downloading { .. })),
            ];
            if more {
                buttons.push(Button::new("Show the update"));
            }
            let mut rows = vec![
                channel,
                at_start,
                installed(),
                previous,
                Row::new(Key::CheckNow, "", line, Control::Buttons(buttons)),
            ];
            if let Some(lack) = crate::words::lack_line(&self.program_missing) {
                rows.push(Row::new(
                    Key::Repair,
                    "Repair the installation",
                    lack,
                    Control::Buttons(vec![
                        Button::new("Repair")
                            .enabled(matches!(self.update, Update::Idle | Update::UpToDate | Update::Failed(_))),
                    ]),
                ));
            }
            return Table::new(crate::words::updates_intro(), vec![Group::new("", rows)]);
        };
        let here = updates.looked.as_ref().and_then(|l| l.here.channel);
        let pick = updates.pick.or(here).unwrap_or(Channel::Release);
        let channel = Row::new(
            Key::Channel,
            "Channel",
            "Also in the picker above the Play button",
            // PORT(choice): the release channel named "Release (recommended)" in this list, the approved mockup's
            // option (app.js `S.LAUNCHER`: "sel:Release (recommended)"); it is the one for everybody (`words::about`).
            // The console had no launcher.
            select(
                Channel::ALL
                    .iter()
                    .map(|c| match c {
                        Channel::Release => format!("{} (recommended)", words::channel(*c)),
                        _ => words::channel(*c).to_owned(),
                    })
                    .collect(),
                Channel::ALL.iter().position(|c| *c == pick),
            ),
        )
        .words("dev release candidate beta version");
        let kept = updates.looked.as_ref().and_then(|l| l.here.kept.as_ref()).map(|(_, kept)| kept.id.to_string());
        let previous = match &kept {
            Some(id) => Row::new(
                Key::PreviousVersion,
                "Previous version",
                "Kept on disk; no download needed to go back",
                Control::Buttons(vec![
                    Button::new(format!("Go back to {id}")).enabled(matches!(updates.work, Work::Rest)),
                ]),
            ),
            None => Row::new(
                Key::PreviousVersion,
                "Previous version",
                "None kept yet: the version before an update stays here",
                Control::None,
            ),
        }
        .words("rollback downgrade");
        let line = match (&updates.work, &updates.told, updates.none()) {
            (_, _, Some(why)) => why.to_owned(),
            (Work::Looking { .. }, _, _) => "Asking what is new\u{2026}".to_owned(),
            (Work::Preparing { .. }, _, _) => "Getting the update ready\u{2026}".to_owned(),
            (Work::Installing(_), _, _) => "The new files are being put in place. Don't close the launcher.".to_owned(),
            (Work::Rest, Some(told), _) => told.text.clone(),
            (Work::Rest, None, _) => "The launcher has not asked for news yet".to_owned(),
        };
        let more = updates.ready.is_some()
            || updates.looked.as_ref().is_some_and(|l| l.step.is_some())
            || !matches!(updates.work, Work::Rest | Work::Looking { .. });
        let mut buttons =
            vec![Button::new("Check now").enabled(matches!(updates.work, Work::Rest) && updates.none().is_none())];
        if more {
            buttons.push(Button::new("Show the update"));
        }
        let mut rows = vec![
            channel,
            at_start,
            installed(),
            previous,
            Row::new(Key::CheckNow, "", line, Control::Buttons(buttons)),
        ];
        if updates.looked.as_ref().is_some_and(|l| l.here.list.is_some()) {
            let line = "Checks every file of this version and replaces what is missing or damaged; your saves, settings and mods are not touched";
            rows.push(Row::new(
                Key::Repair,
                "Repair the installation",
                line,
                Control::Buttons(vec![Button::new("Repair").enabled(matches!(updates.work, Work::Rest))]),
            ));
        }
        let mut groups = vec![Group::new("", rows)];
        if let Some(looked) = updates.looked.as_ref().filter(|l| !l.parts.is_empty()) {
            let mut parts: Vec<Row> = looked
                .parts
                .iter()
                .enumerate()
                .filter_map(|(i, part)| {
                    let on = updates.parts.get(&part.id).copied().unwrap_or(part.wanted);
                    let line = format!("{} ({})", words::about_part(&part.id), words::size(part.bytes));
                    Some(Row::new(Key::Part(u8::try_from(i).ok()?), words::part(&part.id), line, Control::Switch(on)))
                })
                .collect();
            let changed = looked.parts.iter().any(|p| updates.parts.get(&p.id).is_some_and(|on| *on != p.wanted));
            if changed {
                let button = Button::new("Change the parts").enabled(matches!(updates.work, Work::Rest));
                let line = "Nothing changes until you press it";
                parts.push(Row::new(Key::ChangeParts, "", line, Control::Buttons(vec![button])));
            }
            groups.push(Group::new("Parts", parts));
        }
        Table::new(UPDATES_LEAD_NEW, groups)
    }

    fn switch_part(&mut self, i: u8, on: bool) {
        let Some(updates) = &mut self.updates else { return };
        let id = updates.looked.as_ref().and_then(|l| l.parts.get(usize::from(i))).map(|p| p.id.clone());
        if let Some(id) = id {
            updates.parts.insert(id, on);
        }
    }

    fn old_update_line(&self) -> (String, bool) {
        let shown = ssx_core::build::shown();
        match &self.update {
            Update::Idle => ("Not checked since the launcher opened".to_owned(), false),
            Update::Checking(_) => ("Asking GitHub for the latest release\u{2026}".to_owned(), false),
            Update::UpToDate => (format!("This is the latest version (v{shown})"), false),
            Update::Failed(e) => (e.clone(), false),
            Update::Available(r) => (format!("Version v{} is available (this is v{shown})", r.version), true),
            Update::Downloading { release, .. } => (format!("Downloading v{}\u{2026}", release.version), true),
            Update::Ready(staged) => (format!("v{} is downloaded and verified", staged.release.version), true),
        }
    }

    pub(super) fn launcher_table(&self) -> Table {
        let s = &self.settings;
        let skip = Row::new(
            Key::SkipLauncher,
            "Skip launcher",
            "Starts the game at once. The way back is in the game: Options, Launcher & Updates",
            Control::Switch(s.skip_launcher),
        )
        .words("steam start directly");
        let news = Row::new(
            Key::News,
            "News on the Play page",
            "Off: the launcher asks the website for nothing",
            Control::Switch(s.news),
        )
        .words("privacy network");
        let motion = Row::new(
            Key::ReduceMotion,
            "Reduce motion",
            "No transitions or animated progress",
            Control::Switch(s.reduce_motion),
        )
        .words("animation accessibility");
        let mut groups = vec![Group::new("", vec![skip, news, motion])];
        let install = self.install_rows();
        if !install.is_empty() {
            groups.push(Group::new("Installation", install));
        }
        Table::new(LAUNCHER_LEAD, groups)
    }

    pub(super) fn apply_launcher(&mut self, ctx: &egui::Context, key: Key, input: &Input) -> bool {
        match (key, input) {
            (Key::CheckAtStart, input) => {
                self.settings.check_at_start = switched(input).unwrap_or(self.settings.check_at_start)
            }
            (Key::SkipLauncher, input) => {
                self.settings.skip_launcher = switched(input).unwrap_or(self.settings.skip_launcher)
            }
            (Key::News, input) => self.settings.news = switched(input).unwrap_or(self.settings.news),
            (Key::ReduceMotion, input) => {
                self.settings.reduce_motion = switched(input).unwrap_or(self.settings.reduce_motion)
            }
            (Key::Channel, Input::Pick(i)) => {
                let here = self.updates.as_ref().and_then(|u| u.looked.as_ref()).and_then(|l| l.here.channel);
                if Channel::ALL.get(*i).is_some_and(|c| Some(*c) != here) {
                    self.ask_channel(ctx, *i);
                }
            }
            (Key::PreviousVersion, Input::Press(_)) => {
                if let Some(updates) = &mut self.updates {
                    updates.look(ctx, Goal::Back);
                    self.show_update();
                }
            }
            (Key::CheckNow, Input::Press(0)) => match &mut self.updates {
                Some(updates) => updates.look(ctx, Goal::News(None)),
                None => self.update = Update::start_check(ctx),
            },
            (Key::CheckNow, Input::Press(_)) => self.show_update(),
            (Key::Repair, Input::Press(_)) => match &mut self.updates {
                Some(updates) => {
                    updates.look(ctx, Goal::Repair);
                    self.show_update();
                }
                None => {
                    let missing = self.program_missing.iter().map(|n| n.to_string()).collect();
                    self.update = Update::start_repair(ctx, missing);
                    self.show_update();
                }
            },
            (Key::Part(i), Input::Switch(on)) => self.switch_part(i, *on),
            (Key::ChangeParts, Input::Press(_)) => {
                if let Some(updates) = &mut self.updates {
                    updates.look(ctx, Goal::Parts(updates.parts.clone()));
                    self.show_update();
                }
            }
            (Key::SetupOffer | Key::InstallOffer | Key::Uninstall, input) => self.apply_install(ctx, key, input),
            (Key::Channel | Key::Installed | Key::PreviousVersion | Key::CheckNow | Key::Repair | Key::Part(_), _) => {}
            _ => return false,
        }
        true
    }
}
