use std::collections::{BTreeSet, HashSet};

use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, Task, block_on, poll_once};
use bevy::text::FontSource;
use ssx_content::font::shipped::SHIPPED;
use ssx_ui::fallback;

const FONTS: usize = SHIPPED.len();
const MAX_ASKED: usize = 4096;

type Found = Vec<(usize, Vec<u8>)>;

pub(in crate::shell::game_mode) struct OverlayFonts {
    who: &'static str,
    loaded: [Option<Handle<Font>>; FONTS],
    asked: HashSet<char>,
    task: Option<Task<Found>>,
}

impl Default for OverlayFonts {
    fn default() -> Self {
        Self::named("performance overlay")
    }
}

impl OverlayFonts {
    pub(in crate::shell::game_mode) fn named(who: &'static str) -> Self {
        OverlayFonts { who, loaded: Default::default(), asked: HashSet::new(), task: None }
    }

    pub(in crate::shell::game_mode) fn idle(&self) -> bool {
        self.task.is_none()
    }

    pub(in crate::shell::game_mode) fn need(&mut self, text: &str) {
        if self.task.is_some() {
            return;
        }
        let loaded: Vec<_> = (0..FONTS).filter(|&i| self.loaded[i].is_some()).filter_map(fallback::shipped).collect();
        let mut missing = Vec::new();
        for c in text.chars() {
            if c.is_whitespace() || self.asked.contains(&c) || loaded.iter().any(|f| f.covers(c)) {
                continue;
            }
            if self.asked.len() >= MAX_ASKED {
                break;
            }
            self.asked.insert(c);
            missing.push(c);
        }
        if missing.is_empty() {
            return;
        }
        let have = self.loaded.each_ref().map(Option::is_some);
        self.task = Some(IoTaskPool::get().spawn(async move { find(&missing, have) }));
    }

    pub(in crate::shell::game_mode) fn poll(&mut self, fonts: &mut Assets<Font>) -> Option<FontSource> {
        let found = block_on(poll_once(self.task.as_mut()?))?;
        self.task = None;
        if found.is_empty() {
            return None;
        }
        for (i, bytes) in found {
            info!("{}: {} for its text", self.who, SHIPPED[i].id);
            self.loaded[i] = Some(fonts.add(Font::from_bytes(bytes)));
        }
        Some(FontSource::List(self.loaded.iter().flatten().cloned().map(FontSource::Handle).collect()))
    }
}

fn find(chars: &[char], have: [bool; FONTS]) -> Found {
    let wanted: BTreeSet<usize> = chars
        .iter()
        .filter_map(|&c| (0..FONTS).find(|&i| fallback::shipped(i).is_some_and(|f| f.covers(c))))
        .filter(|&i| !have[i])
        .collect();
    wanted.into_iter().filter_map(|i| Some((i, fallback::shipped(i)?.bytes().to_vec()))).collect()
}
