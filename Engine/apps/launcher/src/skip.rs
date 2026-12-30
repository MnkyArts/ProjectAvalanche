use std::path::Path;

use ssx_assets::content::title_update::{self, TuSet};
use ssx_assets::folder::State;
use ssx_assets::launcher_start::{self, Once};

use crate::args::Args;
use crate::jobs::{self, Program};
use crate::settings::Settings;
use crate::tu_list::TuPage;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Back {
    pub once: Option<Once>,
    pub ended: Option<String>,
    pub error: Option<String>,
}

impl Back {
    pub fn asks(&self) -> bool {
        self.once.is_some()
    }
}

// PORT(choice): Skip launcher goes to the game only on a start that asks for nothing else, with game data that need
// neither setup nor repair and with nothing left for the launcher to show; everything else opens the window as before.
// The launcher waits for its game without a window, so a program that started it (Steam) sees it run as long as the
// game does, and so a game that ends badly or asks for the launcher has it at hand. The console had no launcher.
pub fn due(args: &Args, settings: &Settings, back: &Back, data: &State) -> bool {
    settings.skip_launcher && args.is_plain() && !back.asks() && data.is_complete()
}

// (the game stops at its start without title update 3.02, and the launcher's window is where it is downloaded)
pub fn has_title_update(settings: &Settings, app: &Path) -> bool {
    let header = title_update::retail_header(&settings.big_root());
    title_update::require_3_02(&TuSet::load(&TuPage::root(app), header.as_deref())).is_ok()
}

pub fn play(settings: &Settings) -> Option<Back> {
    let app = crate::settings::app_dir();
    let ended = match started(settings, &app) {
        Ok(ended) => ended,
        Err(why) => return Some(Back { error: Some(why), ..Back::default() }),
    };
    after(launcher_start::take(&app), ended)
}

fn after(once: Option<Once>, ended: String) -> Option<Back> {
    let ended = (ended != jobs::NORMALLY).then_some(ended);
    (once.is_some() || ended.is_some()).then_some(Back { once, ended, error: None })
}

fn started(settings: &Settings, app: &Path) -> Result<String, String> {
    if crate::updater::start::half_done() {
        return Err("not started: an update is being put in place. Start the launcher again".into());
    }
    let opened = ssx_assets::profiles::Store::new(app.to_path_buf()).open();
    let list = opened.map_err(|e| format!("not started: the profiles cannot be used: see Settings, Profiles ({e})"))?;
    let game = crate::command::game(settings, &settings.big_root(), Some(&list.list.active));
    let path = game.program.display();
    if !game.program.is_file() {
        return Err(format!("the game is missing: {path} (it ships next to the launcher)"));
    }
    let (mut child, _) =
        jobs::child(&game, app, Program::Game.log()).map_err(|e| format!("could not start {path}: {e}"))?;
    Ok(jobs::ended(child.wait()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_start_with_everything_in_order_skips_the_window() {
        let (plain, on) = (Args::default(), Settings { skip_launcher: true, ..Settings::default() });
        let nothing = Back::default();
        assert!(due(&plain, &on, &nothing, &State::Complete { marked: true, files: 1 }));
        assert!(due(
            &Args { play: true, ..Args::default() },
            &on,
            &nothing,
            &State::Complete { marked: true, files: 1 }
        ));
        assert!(
            !due(&plain, &Settings::default(), &nothing, &State::Complete { marked: true, files: 1 }),
            "off unless chosen"
        );
        assert!(!due(
            &Args { launcher: true, ..Args::default() },
            &on,
            &nothing,
            &State::Complete { marked: true, files: 1 }
        ));
        for once in [Once::Show, Once::Update] {
            assert!(
                !due(
                    &plain,
                    &on,
                    &Back { once: Some(once), ..Back::default() },
                    &State::Complete { marked: true, files: 1 }
                ),
                "{once:?}"
            );
        }
        for data in [State::Missing, State::Unfinished] {
            assert!(!due(&plain, &on, &nothing, &data), "{data:?}");
        }
    }

    #[test]
    fn without_the_title_update_the_window_opens() {
        let app = std::env::temp_dir().join(format!("ava-skip-tu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&app);
        assert!(!has_title_update(&Settings::default(), &app), "no folder");
        std::fs::create_dir_all(TuPage::root(&app).join("tu00000002")).unwrap();
        assert!(!has_title_update(&Settings::default(), &app), "an empty one");
        std::fs::remove_dir_all(&app).unwrap();
    }

    #[test]
    fn the_window_opens_after_a_game_that_asks_for_it_or_ends_badly() {
        let normally = || jobs::NORMALLY.to_owned();
        assert_eq!(after(None, normally()), None);
        for once in [Once::Show, Once::Update] {
            assert_eq!(after(Some(once), normally()), Some(Back { once: Some(once), ..Back::default() }));
        }
        let bad = "exited with code 1".to_owned();
        assert_eq!(after(None, bad.clone()), Some(Back { ended: Some(bad), ..Back::default() }));
    }
}
