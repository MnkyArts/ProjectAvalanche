use std::collections::VecDeque;

use ssx_assets::career::CareerDb;
use ssx_assets::career::profile::Profile;

use super::{Counters, Credit, credit, ui};
use crate::game::loc::Localization;
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

const ACTIVITYFEED_DOCKANIMATIONSTATE: u16 = ui_key("ACTIVITYFEED_dockanimationstate");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResultRow {
    pub post: u32,
    pub drop: u32,
    pub bracket: i32,
    pub earned: i32,
}

pub fn rows(listed: &[ResultRow], values: &UiValues) -> Vec<ResultRow> {
    let events = values.int(ui::EVENTS) as u32;
    let mut counted = 0u32;
    let mut rows = Vec::new();
    for row in listed.iter().take(4).filter(|r| r.bracket < 5 && r.earned > 0) {
        if counted < events {
            rows.push(*row);
        }
        counted = counted.wrapping_add(row.earned as u32);
    }
    let rest = events.wrapping_sub(values.int(ui::EVENTS_PAID) as u32);
    if rest > counted {
        rows.push(ResultRow { post: 0, drop: 0, bracket: -1, earned: rest.wrapping_sub(counted) as i32 });
    }
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Ghost,
    Geocache,
    Events,
    Exit,
}

pub fn panels(values: &UiValues, rows: &[ResultRow]) -> VecDeque<Panel> {
    let word = |id: u16| values.int(id) as u32;
    let mut panels = VecDeque::new();
    if word(ui::GHOST) != word(ui::GHOST_PAID) {
        panels.push_back(Panel::Ghost);
    }
    if (word(ui::GEOCACHE).wrapping_sub(word(ui::GEOCACHE_PAID)) as i32) > 0 {
        panels.push_back(Panel::Geocache);
    }
    if !rows.is_empty() {
        panels.push_back(Panel::Events);
    }
    panels.push_back(Panel::Exit);
    panels
}

#[derive(Clone, Debug, Default)]
pub struct Hub {
    pub panels: VecDeque<Panel>,
    pub rows: Vec<ResultRow>,
    pub shown: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selected {
    Nothing,
    NextRow,
    PanelDone,
    Exit,
}

impl Hub {
    pub fn new(listed: &[ResultRow], values: &UiValues) -> Self {
        let rows = rows(listed, values);
        Self { panels: panels(values, &rows), rows, shown: 0 }
    }

    pub fn select(
        &mut self,
        values: &mut UiValues,
        counters: &mut Counters,
        profile: &mut Profile,
        pass: bool,
    ) -> Selected {
        let Some(&panel) = self.panels.front() else { return Selected::Nothing };
        match panel {
            Panel::Ghost | Panel::Geocache => {
                let (category, id) = if panel == Panel::Ghost { (0, ui::GHOST) } else { (1, ui::GEOCACHE) };
                let amount = values.int(id) as u32;
                credit(values, counters, Some(profile), Credit { category, unk_word1: u32::MAX, amount });
            }
            Panel::Events => {
                let count = self.rows.len();
                if self.shown + 1 < count {
                    self.shown += 1;
                    return Selected::NextRow;
                }
                if self.shown < count && pass {
                    for row in &self.rows {
                        let paid = Credit { category: 2, unk_word1: row.post, amount: row.earned as u32 };
                        credit(values, counters, Some(profile), paid);
                    }
                }
            }
            Panel::Exit => {
                values.set_int(ACTIVITYFEED_DOCKANIMATIONSTATE, 1);
                self.panels.pop_front();
                return Selected::Exit;
            }
        }
        self.panels.pop_front();
        Selected::PanelDone
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Member {
    Int(i32),
    Str(String),
    Bool(bool),
}

#[derive(Clone, Debug, Default)]
pub struct Provider {
    pub hub: Hub,
    pub active: bool,
    pub select: bool,
    pub exiting: bool,
    pub collected: i32,
    pub with_pass: i32,
    pub panel: Vec<(&'static str, Member)>,
}

impl Provider {
    pub fn activate(&mut self, listed: &[ResultRow], values: &UiValues) {
        self.exiting = false;
        self.hub = Hub::new(listed, values);
        self.collected = 0;
        self.with_pass = 0;
        self.active = true;
        self.select = false;
    }

    pub fn build(&mut self, values: &UiValues, loc: &mut Localization, career: &CareerDb, pass: bool) {
        let Some(&panel) = self.hub.panels.front() else {
            self.panel.clear();
            return;
        };
        let code = match panel {
            Panel::Ghost => 0,
            Panel::Geocache => 1,
            Panel::Events => 2,
            Panel::Exit => 4,
        };
        let mut o: Vec<(&'static str, Member)> =
            vec![("iPanelType", Member::Int(code)), ("eventAdvance", Member::Str("A_ActivityFeedSelectItem".into()))];
        let int = |id: u16| values.int(id);
        let shown = match panel {
            Panel::Ghost => {
                let earning = int(ui::GHOST);
                o.extend([
                    ("strHeading", Member::Str(loc.text("TXT_GHOST_EARNINGS_COLON"))),
                    ("strEarning", Member::Str(loc.currency32(earning, true))),
                    ("iNumTableRows", Member::Int(1)),
                    ("strTableLabel0", Member::Str(loc.text("TXT_GHOST_WINS_COLON"))),
                    ("strTableValue0", Member::Int(int(ui::GHOST_WINS))),
                ]);
                Some((earning, 0))
            }
            Panel::Geocache => {
                let earning = int(ui::GEOCACHE);
                o.extend([
                    ("strHeading", Member::Str(loc.text("TXT_GEOTAG_EARNINGS_COLON"))),
                    ("strEarning", Member::Str(loc.currency32(earning, true))),
                    ("iNumTableRows", Member::Int(3)),
                    ("strTableLabel0", Member::Str(loc.text("TXT_SURVIVED"))),
                    ("strTableValue0", Member::Int(int(0xAD))),
                    ("strTableLabel1", Member::Str(loc.text("TXT_COLLECTED"))),
                    ("strTableValue1", Member::Int(int(0xAC))),
                    ("strTableLabel2", Member::Str(loc.text("TXT_STILL_ACTIVE"))),
                    ("strTableValue2", Member::Int(int(0xAA))),
                ]);
                Some((earning, 0))
            }
            Panel::Events => self.build_row(&mut o, loc, career, pass),
            Panel::Exit => None,
        };
        if let Some((collected, with_pass)) = shown {
            self.collected = self.collected.wrapping_add(collected);
            self.with_pass = self.with_pass.wrapping_add(with_pass);
            o.extend([
                ("strEventEarningCollected", Member::Str(loc.currency32(collected, true))),
                ("iEventEarningCollected", Member::Int(collected)),
                ("strAccumulatedEarningCollected", Member::Str(loc.currency32(self.collected, true))),
                ("strEventEarningOnlinePass", Member::Str(loc.currency32(with_pass, true))),
                ("iEventEarningOnlinePass", Member::Int(with_pass)),
                ("strAccumulatedEarningOnlinePass", Member::Str(loc.currency32(self.with_pass, true))),
            ]);
        }
        self.panel = o;
    }

    fn build_row(
        &self,
        o: &mut Vec<(&'static str, Member)>,
        loc: &mut Localization,
        career: &CareerDb,
        pass: bool,
    ) -> Option<(i32, i32)> {
        let count = self.hub.rows.len();
        let row = self.hub.rows.get(self.hub.shown)?;
        let of = |loc: &mut Localization, key: &str| format!("{} {}/{}", loc.text(key), self.hub.shown + 1, count);
        o.push(("strEarning", Member::Str(loc.currency32(row.earned, true))));
        if row.drop == 0 {
            o.extend([
                ("strHeading", Member::Str(of(loc, "TXT_LE_RESULTS_LIFETIME_EARNINGS"))),
                ("hideBracketInfo", Member::Bool(true)),
            ]);
        } else {
            o.extend([
                ("strHeading", Member::Str(of(loc, "TXT_ONLINE_PASS_LE_EARNINGS_LABEL_WELCOME"))),
                ("iNumTableRows", Member::Int(0)),
                ("iEventMedalType", Member::Int(4i32.wrapping_sub(row.bracket))),
                ("strEventTitle", Member::Str(event_title(loc, career, row.drop))),
                ("strEventAwardLabel", Member::Str(loc.text("TXT_LE_RESULTS_FINAL_BRACKET"))),
                ("strEventAwardValue", Member::Str(loc.text(bracket_name(row.bracket as u32)))),
            ]);
        }
        Some(if pass { (row.earned, 0) } else { (0, row.earned) })
    }
}

pub fn bracket_name(bracket: u32) -> &'static str {
    match bracket {
        0 => "TXT_BRACKETNAME_0",
        1 => "TXT_BRACKETNAME_1",
        2 => "TXT_BRACKETNAME_2",
        3 => "TXT_BRACKETNAME_3",
        4 => "TXT_BRACKETNAME_4",
        _ => "TXT_BRACKETNAME_NONE",
    }
}

pub fn event_title(loc: &mut Localization, career: &CareerDb, drop: u32) -> String {
    let event = career.event(drop);
    let (event_type, status) = event.map_or((0, 0), |e| (e.event_type, e.custom_status));
    let kind = if status == 2 {
        "TXT_LE_CUSTOM_CREATED"
    } else {
        match event_type {
            5..=7 => "TXT_EVENTTYPE_RACE_BOTS",
            0..=2 => "TXT_EVENTTYPE_TRICK_BOTS",
            3 | 4 => "TXT_EVENTTYPE_SURVIVE_TO_BOTTOM",
            _ => "TXT_UNKNOWN",
        }
    };
    format!("{}:{}", drop_name(loc, career, drop), loc.text(kind))
}

pub fn drop_name(loc: &mut Localization, career: &CareerDb, drop: u32) -> String {
    // PORT(choice): a drop without a title key (no `ui_drop`, or none of its `ge_drop`) shows an empty name: the
    // console read the key from the zeroed default record (0x82365400 → 0x82EAA0D8), a null pointer that the
    // localisation's lookup 0x8256A878 reads through; the drop comes from the service, so it is checked here.
    career.event(drop).and_then(|e| career.title_of(e)).map(|key| loc.text(key)).unwrap_or_default()
}
