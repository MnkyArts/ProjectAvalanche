use std::collections::VecDeque;

use crate::game::loc::{Language, Localization};

// PORT(choice): each notice stays 5 s (0.3 s in and out), one after another, at most 50 waiting (the title's 50
// achievements); the console's guide toast was the system's, its timing not the game's.
pub const SHOW_SECONDS: f32 = 5.0;
pub const FADE_SECONDS: f32 = 0.3;
pub const MAX_WAITING: usize = 50;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notices {
    waiting: VecDeque<u16>,
    shown: Option<(u16, f32)>,
}

impl Notices {
    pub fn push(&mut self, id: u16) -> bool {
        if self.waiting.len() >= MAX_WAITING || self.waiting.contains(&id) {
            return false;
        }
        self.waiting.push_back(id);
        true
    }

    pub fn update(&mut self, dt: f32, on: bool) {
        if !on {
            self.clear();
            return;
        }
        if let Some((_, age)) = self.shown.as_mut() {
            *age += dt.max(0.0);
            if *age < SHOW_SECONDS {
                return;
            }
            self.shown = None;
        }
        self.shown = self.waiting.pop_front().map(|id| (id, 0.0));
    }

    pub fn shown(&self) -> Option<(u16, f32)> {
        let (id, age) = self.shown?;
        let alpha = (age / FADE_SECONDS).min((SHOW_SECONDS - age) / FADE_SECONDS).clamp(0.0, 1.0);
        Some((id, alpha))
    }

    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.shown = None;
    }
}

pub fn table_language(language: Language) -> u16 {
    language.word() as u16 + 1
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeText {
    pub heading: String,
    pub line: String,
}

pub fn text(loc: &mut Localization, name: &str, gamerscore: u16) -> NoticeText {
    NoticeText {
        heading: loc.text("TXT_AVA_ACHIEVEMENT_UNLOCKED"),
        line: loc.format("TXT_AVA_ACHIEVEMENT_LINE", &[&gamerscore.to_string(), name]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_show_one_at_a_time_with_their_fades() {
        let mut n = Notices::default();
        assert!(n.push(7) && n.push(9) && !n.push(9), "an id waits once");
        assert_eq!(n.shown(), None);
        n.update(0.0, true);
        assert_eq!((n.shown(), n.waiting()), (Some((7, 0.0)), 1));
        n.update(FADE_SECONDS / 2.0, true);
        assert!((n.shown().unwrap().1 - 0.5).abs() < 1e-5);
        n.update(1.0, true);
        assert_eq!(n.shown(), Some((7, 1.0)));
        n.update(SHOW_SECONDS - 1.0 - FADE_SECONDS / 2.0 - FADE_SECONDS / 4.0, true);
        assert!((n.shown().unwrap().1 - 0.25).abs() < 1e-3, "{:?}", n.shown());
        n.update(1.0, true);
        assert_eq!((n.shown(), n.waiting()), (Some((9, 0.0)), 0), "the next one");
        n.update(SHOW_SECONDS, true);
        assert_eq!(n.shown(), None);
    }

    #[test]
    fn the_setting_off_clears_them_and_the_queue_is_bounded() {
        let mut n = Notices::default();
        for id in 0..MAX_WAITING as u16 {
            assert!(n.push(id));
        }
        assert!(!n.push(999));
        n.update(0.0, true);
        assert!(n.shown().is_some());
        n.update(0.0, false);
        assert_eq!((n.shown(), n.waiting()), (None, 0));
    }

    #[test]
    fn the_text_takes_the_port_strings() {
        let mut loc = Localization::empty(Language::German);
        loc.add_port_string("TXT_AVA_ACHIEVEMENT_UNLOCKED", "Achievement unlocked").unwrap();
        loc.add_port_string("TXT_AVA_ACHIEVEMENT_LINE", "%1sG - %2s").unwrap();
        let t = text(&mut loc, "Ein Name", 20);
        assert_eq!(t, NoticeText { heading: "Achievement unlocked".into(), line: "20G - Ein Name".into() });
        assert_eq!((table_language(Language::English), table_language(Language::German)), (1, 3));
        assert_eq!(table_language(Language::Italian), 6);
    }
}
