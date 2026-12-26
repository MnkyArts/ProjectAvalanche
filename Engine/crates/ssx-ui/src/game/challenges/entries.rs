use super::{BoardDrop, CountSource, CustomDrop, ahead, places};
use crate::game::friends::sort::sort;
use crate::game::hud::results::result_kind;
use crate::game::leaderboard::value_text;
use crate::game::liveevents::cache::Entry as CacheEntry;
use crate::game::liveevents::clock::remaining_ms;
use crate::game::loc::Localization;
use crate::game::records::rows::FriendSource;

pub const KIND_EXPLORE: i32 = 0;
pub const KIND_CUSTOM: i32 = 3;

pub const START_MIN_MS: u32 = 0xEA60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub heading: String,
    pub to_beat: String,
    pub your_best: String,
    pub timer: String,
    pub label: String,
    pub reward_text: String,
    pub difficulty: String,
    pub description: String,
    pub value_text: String,
    pub drop: u32,
    pub friend: u64,
    pub reward: i64,
    pub remaining_ms: u32,
    pub kind: i32,
    pub valid: bool,
    pub new: bool,
}

impl Default for Entry {
    fn default() -> Self {
        Entry {
            heading: String::new(),
            to_beat: String::new(),
            your_best: String::new(),
            timer: String::new(),
            label: String::new(),
            reward_text: String::new(),
            difficulty: String::new(),
            description: String::new(),
            value_text: String::new(),
            drop: 0,
            friend: 0,
            reward: 0,
            remaining_ms: 0,
            kind: -1,
            valid: false,
            new: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DropFacts {
    pub name: String,
    pub difficulty: u32,
    pub requirements: String,
}

// PORT(choice): a cut inside a UTF-8 character ends before that character, as a Rust string holds whole characters;
// the console cut at the byte and kept the character's leading bytes.
fn cut(mut s: String, max: usize) -> String {
    if s.len() > max {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

fn keys(event_type: i64) -> Option<(&'static str, &'static str, bool)> {
    match event_type {
        0..=2 => Some(("TXT_SCORE_CHALLENGE_COLON", "TXT_SCORE_TO_BEAT_COLON", false)),
        5..=7 => Some(("TXT_RACE_CHALLENGE_COLON", "TXT_TIME_TO_BEAT_COLON", false)),
        3 | 4 => Some(("TXT_SURVIVE_CHALLENGE_COLON", "TXT_DESCENT_TO_BEAT_COLON", true)),
        _ => None,
    }
}

const DIFFICULTY: [&str; 4] =
    ["TXT_DIFFICULTY_EASY", "TXT_DIFFICULTY_MEDIUM", "TXT_DIFFICULTY_HARD", "TXT_DIFFICULTY_EXTREME"];

pub fn clock_text(ms: u32) -> String {
    let (hours, minutes, seconds) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    if hours != 0 { format!("{hours:02}:{minutes:02}:{seconds:02}") } else { format!("{minutes:02}:{seconds:02}") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventReads {
    pub now: u32,
    pub events_menu: bool,
}

pub fn custom(
    e: &mut Entry,
    key: u32,
    event: &CacheEntry,
    facts: &DropFacts,
    reads: EventReads,
    loc: &mut Localization,
) {
    e.heading = cut(format!("{} {}", loc.text("TXT_GLOBAL_EVENT_ON"), facts.name), 0x3F);
    e.your_best = cut(loc.text("TXT_LIVEEVENT_EVENT_DURATION"), 0x3F);
    let remaining = remaining_ms(event.ends_at, reads.now);
    e.timer = cut(clock_text(remaining), 0x3F);
    e.label = cut(loc.text("TXT_GO_TO_EVENT"), 0x1F);
    let mut last = loc.currency(event.pool, true);
    e.reward_text = cut(last.clone(), 0x1F);
    if let Some(k) = DIFFICULTY.get(facts.difficulty as usize) {
        last = loc.text(k);
    }
    e.difficulty = cut(last, 0x1F);
    e.description = cut(facts.requirements.clone(), 0x3F);
    e.value_text = cut(loc.currency32(event.entry_fee, true), 0x1F);
    e.kind = KIND_CUSTOM;
    e.reward = event.pool;
    e.drop = key;
    e.new = true;
    e.remaining_ms = remaining;
    e.valid = remaining >= START_MIN_MS && reads.events_menu;
    if remaining == 0 {
        e.timer = cut(loc.text("TXT_ACTIVITYFEED_GLOBALEVENTENDED"), 0x3F);
    }
}

pub fn refresh<'c>(
    table: &mut [Entry],
    find: &dyn Fn(u32) -> Option<&'c CacheEntry>,
    facts: &dyn Fn(u32) -> DropFacts,
    reads: EventReads,
    loc: &mut Localization,
) {
    for e in table.iter_mut().filter(|e| e.kind == KIND_CUSTOM) {
        match find(e.drop) {
            Some(event) => {
                let key = e.drop;
                custom(e, key, event, &facts(key), reads, loc);
            }
            None => {
                e.timer = loc.text("TXT_ACTIVITYFEED_GLOBALEVENTENDED");
                e.valid = false;
            }
        }
    }
}

pub struct Reads<'a> {
    pub explore_menu: bool,
    pub events: EventReads,
    pub facts: &'a dyn Fn(u32) -> DropFacts,
    pub reward: &'a dyn Fn(&BoardDrop, u32) -> i64,
}

pub fn customs(customs: &[CustomDrop], friend: u64, reads: &Reads, loc: &mut Localization) -> Vec<Entry> {
    let mut out = Vec::new();
    for c in customs.iter().filter(|c| c.holds(friend)) {
        let mut e = Entry { friend, ..Entry::default() };
        custom(&mut e, c.key, c.entry, &(reads.facts)(c.key), reads.events, loc);
        out.push(e);
    }
    sort(&mut out, |a, b| b.remaining_ms < a.remaining_ms);
    out
}

pub fn build(
    src: &CountSource,
    friends: &FriendSource,
    friend: u64,
    reads: &Reads,
    loc: &mut Localization,
) -> Vec<Entry> {
    let mut table = customs(src.customs, friend, reads, loc);
    let mut explore = Vec::new();
    let mut last = String::new();
    for drop in src.drops {
        let rows = drop.rows(src.boards, friends, false);
        let (at, own) = places(&rows, friend);
        let Some(f) = at.filter(|_| ahead(at, own)) else { continue };
        let theirs = &rows[f];
        let facts = (reads.facts)(drop.key.0);
        let mut e = Entry { friend, ..Entry::default() };
        let kind = result_kind(drop.event_type as i32);
        if let Some((heading, to_beat, unit)) = keys(drop.event_type) {
            e.heading = cut(format!("{} {}", loc.text(heading), facts.name), 0x3F);
            last = value_text(loc, kind, theirs.value as i32, unit);
            e.to_beat = cut(format!("{} {last}", loc.text(to_beat)), 0x3F);
            if let Some(o) = own {
                last = value_text(loc, kind, rows[o].value as i32, unit);
                e.your_best = cut(format!("{} {last}", loc.text("TXT_YOUR_BEST_COLON")), 0x3F);
            }
        }
        if let Some(key) = DIFFICULTY.get(facts.difficulty as usize) {
            last = loc.text(key);
        }
        e.difficulty = cut(last.clone(), 0x1F);
        e.description = cut(facts.requirements, 0x3F);
        e.label = cut(loc.text("TXT_CHALLENGE"), 0x1F);
        let amount = (reads.reward)(drop, theirs.value) as i32;
        last = loc.currency32(amount, true);
        e.reward_text = cut(last.clone(), 0x1F);
        e.kind = KIND_EXPLORE;
        e.reward = i64::from(amount);
        e.drop = drop.key.0;
        e.valid = reads.explore_menu;
        e.new = src.since < theirs.modified;
        explore.push(e);
    }
    sort(&mut explore, |a, b| a.reward > b.reward);
    table.append(&mut explore);
    table
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    pub refund: Option<i32>,
    pub selected: i32,
}

// PORT(choice): +0xA8 outside the table selects nothing; the console read its byte +0x270 at the index's offset past
// the table's end.
pub fn select(table: &[Entry], selected: i32, clicked: i32, start: i32, reserved: i32) -> Option<Selected> {
    let entry = usize::try_from(selected).ok().and_then(|i| table.get(i))?;
    entry.valid.then(|| Selected { refund: (reserved >= 0).then_some(reserved), selected: clicked.wrapping_add(start) })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Explore { drop: u32, friend: u64 },
    Custom { drop: u32 },
}

// PORT(choice): +0xA8 outside the table starts nothing (the console read the entry at the index's offset).
pub fn start(table: &[Entry], selected: i32) -> Option<Start> {
    let e = usize::try_from(selected).ok().and_then(|i| table.get(i)).filter(|e| e.valid)?;
    match e.kind {
        KIND_EXPLORE => Some(Start::Explore { drop: e.drop, friend: e.friend }),
        KIND_CUSTOM => Some(Start::Custom { drop: e.drop }),
        _ => None,
    }
}
