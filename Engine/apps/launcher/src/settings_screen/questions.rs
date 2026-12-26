use eframe::egui::{self, Ui};

use crate::app::Launcher;
use crate::profile_list::Confirm;
use crate::ui::widgets;

impl Launcher {
    pub(crate) fn profiles_confirm(&mut self, ui: &mut Ui) {
        let texts = self.profiles.confirm.as_ref().map(|c| match c {
            Confirm::Delete { name, .. } => (
                format!("Delete the profile {name}?"),
                "Its folder — the save with its progress, the ghosts of its runs and the mods' records — goes to the \
                 system's trash, and the profile leaves the list. The other profiles are not touched."
                    .to_owned(),
                "Move to the trash",
            ),
            Confirm::DeleteForGood { name, why, .. } => (
                format!("Delete the profile {name} for good?"),
                format!("The system's trash is not available here ({why}). Deleting cannot be undone."),
                "Delete permanently",
            ),
        });
        let asked = texts.as_ref().map(|(title, text, yes)| widgets::Question {
            title,
            text,
            yes,
            yes_enabled: !self.profiles.busy(),
        });
        let ctx = ui.ctx().clone();
        let Some(yes) = widgets::question(&ctx, egui::Id::new("profiles-confirm"), asked) else { return };
        let app = self.app_dir.clone();
        match self.profiles.confirm.take().filter(|_| yes) {
            Some(Confirm::Delete { id, name }) => self.profiles.delete(&ctx, &app, id, name, false),
            Some(Confirm::DeleteForGood { id, name, .. }) => self.profiles.delete(&ctx, &app, id, name, true),
            None => {}
        }
    }

    pub(crate) fn backups_confirm(&mut self, ui: &mut Ui) {
        let texts = self.backups.confirm.as_ref().map(|b| {
            (
                format!("Put back the files of {}?", b.time()),
                format!(
                    "Your profiles with their progress, your settings and your list of mods become what they were then \
                     (version {}). What they are now is copied to a backup of its own first. The launcher starts again \
                     for it.",
                    b.version()
                ),
            )
        });
        let asked = texts.as_ref().map(|(title, text)| widgets::Question {
            title,
            text,
            yes: "Put them back",
            yes_enabled: self.restart_blocker().is_none(),
        });
        let ctx = ui.ctx().clone();
        let Some(yes) = widgets::question(&ctx, egui::Id::new("backups-confirm"), asked) else { return };
        if let Some(b) = self.backups.confirm.take().filter(|_| yes) {
            self.settings_save.flush(&mut self.settings, &mut self.saved);
            self.backups.error = Some(crate::backup::restart_with(&b.name));
        }
    }

    pub(crate) fn tuner_confirm(&mut self, ui: &mut Ui) -> bool {
        let ctx = ui.ctx().clone();
        let Some(confirm) = self.tuner.confirm.take() else { return false };
        let root = self.tuner_root.clone();
        let target = crate::tuner_page::Target::active(&self.app_dir, &self.profiles);
        if target.is_none() && matches!(confirm, crate::tuner_page::Confirm::Replace { .. }) {
            self.tuner.confirm = Some(confirm);
            return false;
        }
        let save = target.as_ref().map(crate::tuner_page::Target::save).unwrap_or_default();
        let (title, text, yes) = match &confirm {
            crate::tuner_page::Confirm::Replace { source, tuner, profile } => {
                let name = source
                    .file_name()
                    .map_or_else(|| source.display().to_string(), |n| n.to_string_lossy().into_owned());
                let what = match (tuner, profile) {
                    (true, true) => format!(
                        "A tuner file is installed and your profile {} exists already. Replace both with {name}?",
                        save.display()
                    ),
                    (true, false) => format!("A tuner file is installed already. Replace it with {name}?"),
                    (false, true) => format!("Your profile {} exists already. Replace it with {name}?", save.display()),
                    (false, false) => format!("Replace the installed level-15 data with {name}?"),
                };
                ("Replace the level-15 data?".to_string(), what, "Replace")
            }
            crate::tuner_page::Confirm::Remove => (
                "Remove the level-15 data?".to_string(),
                "The copy in the Tuner folder is deleted; the game keeps the disc's 10 levels (and a profile's own \
                 chunk 7, if it has one). Your original file is not touched."
                    .to_string(),
                "Remove",
            ),
        };
        let asked = widgets::Question { title: &title, text: &text, yes, yes_enabled: !self.tuner.busy() };
        let Some(answer) = widgets::question(&ctx, egui::Id::new("tuner-confirm"), Some(asked)) else {
            self.tuner.confirm = Some(confirm);
            return false;
        };
        if !answer {
            return false;
        }
        match confirm {
            crate::tuner_page::Confirm::Replace { source, .. } => {
                if self.tuner.install.is_none()
                    && let Some(target) = target
                {
                    let data = self.tuner_game_data();
                    self.tuner.start_install(&ctx, root, target, source, true, data);
                }
                false
            }
            crate::tuner_page::Confirm::Remove => self.tuner.remove(&root),
        }
    }
}
