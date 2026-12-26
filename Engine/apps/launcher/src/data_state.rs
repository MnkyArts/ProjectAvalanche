use eframe::egui::Color32;
use ssx_assets::folder::State;

use crate::ui::theme;

const DETAIL_CHARS: usize = 160;

pub fn status(state: &State) -> (Color32, &'static str) {
    match state {
        State::Complete { .. } => (theme::GOOD, "Ready"),
        State::Missing => (theme::WARN, "Not set up"),
        State::Unfinished => (theme::WARN, "Setup unfinished"),
        State::NoExecutable { .. } | State::NoIndex | State::IndexDamaged(_) => (theme::WARN, "Repair needed"),
        State::NoMovies | State::MarkerDamaged(_) | State::FilesDamaged(_) => (theme::ERROR, "Repair needed"),
        State::Newer(_) => (theme::ERROR, "A newer version's"),
    }
}

pub fn button(state: &State) -> &'static str {
    if state.needs_repair() { "Repair game data" } else { "Extract game data" }
}

pub fn may_set_up(state: &State) -> bool {
    !matches!(state, State::Newer(_))
}

pub fn notice(state: &State) -> Option<(Color32, String)> {
    let detail = |why: &str| ssx_core::text::shown_max(why, DETAIL_CHARS).to_string();
    let text = match state {
        State::Complete { .. } | State::Missing => return None,
        State::Unfinished => {
            return Some((
                theme::WARN,
                "An earlier setup into this folder stopped; it resumes where it left off.".into(),
            ));
        }
        State::NoMovies => {
            "This folder was set up by an earlier version: it has no movies and no content index, so the \
             game cannot play its intro, stops after the World Tour tutorial pages and cannot join a server. Select \
             the disc image and click Repair game data: the archives are compared with the image and kept, the \
             movies (about 1.2 GB) are added, the index is made."
                .to_string()
        }
        State::NoExecutable { .. } => "This folder was set up by an earlier version and holds no copy of the game's \
             executable (default.xex), whose title data carry the achievements' names and pictures: the game plays \
             and joins servers, but an unlocked achievement shows no notice. Select your disc image and click Repair \
             game data: default.xex (about 9.6 MB) is copied from it, the files already there are kept."
            .to_string(),
        State::NoIndex => "This folder was set up by an earlier version and has no content index: single player \
             works, but no server can be joined (a join checks the server's levels against the index). Select your \
             disc image and click Repair game data: every file is compared with the image, only what differs is \
             written again, and the index is made from the image."
            .to_string(),
        State::IndexDamaged(why) => format!(
            "The folder's content index is damaged ({}): single player works, but no server can be joined. Select your \
             disc image and click Repair game data: what the index lost is read from the image again.",
            detail(why)
        ),
        State::MarkerDamaged(why) => format!(
            "The folder's setup record is damaged ({}). Select your disc image and click Repair game data: every \
             file is compared with the image, only what differs is written again.",
            detail(why)
        ),
        State::Newer(n) => format!(
            "A newer version of Project Avalanche set this folder up (format {n}; this version reads formats up to \
             {}). Nothing is wrong with it, and this version leaves it as it is: use that version, or choose another \
             data folder for this one.",
            ssx_assets::setup::MARKER_FORMAT
        ),
        State::FilesDamaged(why) => format!(
            "Files of this folder are missing or damaged ({}): the game cannot start on it. Select your disc image \
             and click Repair game data: the archives (or the movies) that hold them are read from the image again, \
             only what differs is written again.",
            detail(why)
        ),
    };
    let colour = if state.playable() { theme::WARN } else { theme::ERROR };
    Some((colour, text))
}

pub fn folder_line(state: &State) -> String {
    let words = match state {
        State::IndexDamaged(why) => State::IndexDamaged(ssx_core::text::shown_max(why, DETAIL_CHARS).to_string()),
        State::MarkerDamaged(why) => State::MarkerDamaged(ssx_core::text::shown_max(why, DETAIL_CHARS).to_string()),
        State::FilesDamaged(why) => State::FilesDamaged(ssx_core::text::shown_max(why, DETAIL_CHARS).to_string()),
        other => other.clone(),
    }
    .to_string();
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => words,
    }
}

pub fn unplayable_line(state: &State) -> &'static str {
    match state {
        State::NoMovies => "This data folder was set up by an earlier version: select your disc image and repair it.",
        State::MarkerDamaged(_) => "The setup record of this data folder is damaged: repair it from your disc image.",
        State::FilesDamaged(_) => "Files of this data folder are missing or damaged: repair it from your disc image.",
        State::Newer(_) => {
            "A newer version set this data folder up: use that version, or choose another folder for this one."
        }
        State::Unfinished => "The setup stopped before it finished: start it again to resume.",
        _ => "Choose your SSX (2012) disc image: the game data is unpacked from it once.",
    }
}

pub const HERO_JOIN_REPAIR: &str = "Multiplayer needs a repair of the game data first: Settings, Game data.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_names_its_repair() {
        for state in [
            State::NoExecutable { files: 1 },
            State::NoIndex,
            State::IndexDamaged("x".into()),
            State::NoMovies,
            State::MarkerDamaged("y".into()),
            State::FilesDamaged("z".into()),
        ] {
            assert_eq!(status(&state).1, "Repair needed", "{state:?}");
            assert_eq!(button(&state), "Repair game data", "{state:?}");
            assert!(notice(&state).is_some_and(|(_, t)| t.contains("Repair game data")), "{state:?}");
        }
        assert_eq!(status(&State::Complete { marked: true, files: 1 }).1, "Ready");
        assert_eq!(button(&State::Missing), "Extract game data");
        assert_eq!(button(&State::Unfinished), "Extract game data");
        assert!(notice(&State::Missing).is_none());
        for state in [State::NoMovies, State::MarkerDamaged("y".into()), State::FilesDamaged("z".into())] {
            assert!(unplayable_line(&state).contains("repair"), "{state:?}");
        }
        assert!(unplayable_line(&State::Unfinished).contains("resume"));
    }

    #[test]
    fn a_newer_versions_folder_is_left_alone() {
        let newer = State::Newer(3);
        assert!(!newer.needs_repair() && !newer.playable() && !may_set_up(&newer));
        assert!(may_set_up(&State::Missing) && may_set_up(&State::MarkerDamaged("x".into())));
        let (_, text) = notice(&newer).unwrap();
        assert!(text.contains("format 3") && text.contains("choose another data folder"), "{text}");
        assert!(!text.contains("epair") && !text.contains("damaged"), "{text}");
        assert!(unplayable_line(&newer).contains("choose another folder"));
        assert!(folder_line(&newer).starts_with("Set up by a newer version"), "{}", folder_line(&newer));
    }

    #[test]
    fn a_damage_detail_is_escaped_and_cut() {
        let why = format!("bad {}\u{1b}[2J{}", "x".repeat(400), "\n");
        let (_, text) = notice(&State::IndexDamaged(why)).unwrap();
        assert!(!text.contains('\u{1b}') && !text.contains('\n'), "{text:?}");
        assert!(text.len() < 700, "{}", text.len());
        let line = folder_line(&State::FilesDamaged(format!("{}\u{1b}[2J", "y".repeat(400))));
        assert!(line.starts_with("Files of it are missing or damaged (") && !line.contains('\u{1b}'), "{line:?}");
        assert!(line.len() < 300, "{}", line.len());
    }

    #[test]
    fn the_folder_line_says_the_state() {
        assert_eq!(
            folder_line(&State::Complete { marked: true, files: 12_928 }),
            "Complete (12928 files in its content index)"
        );
        assert_eq!(folder_line(&State::NoIndex), "Set up by an earlier version: no content index");
        assert_eq!(
            folder_line(&State::NoExecutable { files: 12_928 }),
            "Set up by an earlier version: no copy of default.xex, the achievements' table (12928 files in its content \
             index)"
        );
    }
}
