use super::text::TextObject;
use super::{Component, HudEnv};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::clip::{Clip, DI_X};
use crate::game::liveevents::brackets::Row;
use crate::game::liveevents::heat::{count_302, rows_302};
use crate::game::liveevents::ui;
use crate::game::loc::Localization;
use crate::game::value_names::ui_key;

pub const IS_ACTIVE: u16 = ui_key("HUD_LeaderboardIsActive");
pub const SHOW: u16 = ui_key("LIVEEVENT_ShowLeaderboard");
pub const BRACKETS: u16 = ui_key("LIVEEVENT_InGameLeaderboardBrackets");
pub const PROJECTED_INDEX: u16 = ui_key("LIVEEVENT_ProjectedCurrentRunBracketIndex");
pub const USE_COMPACT: u16 = ui_key("LIVEEVENT_LeaderboardUseCompactState");
pub const SCORE_ID: u16 = ui_key("LIVEEVENT_scoreid");
pub const GAMERTAG: u16 = ui_key("USER_gamertag");
pub const IMAGE_URL: u16 = ui_key("USER_imageurl");
pub const EXPLORE_IS_ACTIVE: u16 = ui_key("HUD_EXPLORE_LeaderboardIsActive");
const ALLOW_READY_UP: &str = "mAllowH2HReadyUp";

const ROWS: [&str; 6] = [
    "db_hud_leaderboard_row0",
    "db_hud_leaderboard_row1",
    "db_hud_leaderboard_row2",
    "db_hud_leaderboard_row3",
    "db_hud_leaderboard_row4",
    "db_hud_leaderboard_row5",
];

pub const BINDINGS: &[&str] = &[
    "db_hud_leaderboard",
    "db_hud_leaderboard_title",
    "db_hud_leaderboard_title_updating",
    "db_hud_leaderboard_title_projected",
    "db_hud_leaderboard_gamerpic",
    ROWS[0],
    ROWS[1],
    ROWS[2],
    ROWS[3],
    ROWS[4],
    ROWS[5],
];

const COLLAPSED_SECONDS: f32 = 8.0;
const EXPANDED_SECONDS: f32 = 3.0;
const NAME_GAP: f64 = 190.0;
const ICON_GAP: f64 = 7.0;
const CALLOUT_GAP: f64 = 32.0;

fn medal(bracket: i32) -> &'static str {
    match bracket {
        0 => "Diamond",
        1 => "Platinum",
        2 => "Gold",
        3 => "Silver",
        4 => "Bronze",
        _ => "DidNotPlace",
    }
}

fn medal_keys(label: &str) -> (&'static str, &'static str, bool) {
    match label {
        "Diamond" => ("TXT_RESULTS_MEDAL_DIAMOND", "TXT_REULTS_MEDAL_DIAMOND_ABBR", true),
        "Platinum" => ("TXT_RESULTS_MEDAL_PLATINUM", "TXT_RESULTS_MEDAL_PLATINUM_ABBR", true),
        "Gold" => ("TXT_RESULTS_MEDAL_GOLD", "TXT_RESULTS_MEDAL_GOLD_ABBR", true),
        "Silver" => ("TXT_RESULTS_MEDAL_SILVER", "TXT_RESULTS_MEDAL_SILVER_ABBR", true),
        "Bronze" => ("TXT_RESULTS_MEDAL_BRONZE", "TXT_RESULTS_MEDAL_BRONZE_ABBR", true),
        _ => ("TXT_RESULTS_MEDAL_DNP", "TXT_RESULTS_MEDAL_DNP_ABBR", false),
    }
}

pub fn score_text(loc: &mut Localization, score_id: u32, score: u32, survival: bool) -> String {
    if score == u32::MAX {
        return loc.text("TXT_N_A");
    }
    match score_id {
        0 => {
            let time = loc.race_time(score);
            if survival { format!("{time} {}", loc.text("TXT_RANK_TIME_ABBR")) } else { time }
        }
        1 => loc.abbreviated_int(score),
        2 => {
            let metres = score as f32 * f32::from_bits(0x3A83_126F);
            if survival { loc.distance_with_unit(metres, 2) } else { loc.distance(metres, 2) }
        }
        _ => String::new(),
    }
}

#[derive(Debug)]
struct RowObject {
    clip: Clip,
    frame: Option<i32>,
    divider: Clip,
    dnp_icon: Clip,
    abbreviation: Clip,
    title: Clip,
    row_icon: Clip,
    image_loader: Clip,
    score: Clip,
    txt_name: Clip,
    txt_score: Clip,
    rowback: Clip,
    abbreviation_text: TextObject,
    title_text: TextObject,
    name_text: TextObject,
    score_text: TextObject,
    checkbox: Option<Clip>,
    callout: Option<Clip>,
}

impl RowObject {
    fn new(cx: &mut Ctx, clip: Clip, tu302: bool) -> Self {
        let p = clip.path.clone();
        let part = |cx: &mut Ctx, path: &str| Clip::bind(cx, &format!("{p}.{path}"));
        let text = |cx: &mut Ctx, path: &str| {
            let mut t = TextObject::default();
            t.bind(Some(part(cx, path)));
            t
        };
        RowObject {
            frame: None,
            divider: part(cx, "mcDivider"),
            dnp_icon: part(cx, "mcDnpIcon"),
            abbreviation: part(cx, "mcBracketAbbreviation"),
            title: part(cx, "mcBracketTitle"),
            row_icon: part(cx, "mcName.mcRowIcon"),
            image_loader: part(cx, "mcName.mcRowIcon.mcRowGamerpic.mcImageLoader"),
            score: part(cx, "mcScore"),
            txt_name: part(cx, "mcName.txtName"),
            txt_score: part(cx, "mcScore.txtScore"),
            rowback: part(cx, "mcRowback"),
            abbreviation_text: text(cx, "mcBracketAbbreviation.txtBracketAbbreviation"),
            title_text: text(cx, "mcBracketTitle.txtBracketTitle"),
            name_text: text(cx, "mcName.txtName"),
            score_text: text(cx, "mcScore.txtScore"),
            checkbox: tu302.then(|| part(cx, "mcCheckboxIcon")),
            callout: tu302.then(|| part(cx, "mcName.mcCalloutWrapper")),
            clip,
        }
    }

    fn medal(&mut self, cx: &mut Ctx, loc: &mut Localization, label: &str, h2h: bool) {
        for c in [&mut self.divider, &mut self.abbreviation, &mut self.title] {
            c.goto_label(cx, label, true);
        }
        let (title, abbreviation, placed) = medal_keys(label);
        let (title, abbreviation) = (loc.text(title), loc.text(abbreviation));
        self.title_text.write(cx, &title);
        self.abbreviation_text.write(cx, &abbreviation);
        self.divider.set_visible(cx, placed);
        self.abbreviation.set_visible(cx, placed);
        self.dnp_icon.set_visible(cx, !placed && !h2h);
    }

    fn icon(&mut self, cx: &mut Ctx, picture: &str, label: &str) {
        if label == "userIcon" {
            self.rowback.goto_label(cx, "userRowback", true);
            self.image_loader.invoke(cx, "LoadImage", &[Value::str(picture)]);
        } else {
            self.rowback.goto_label(cx, "rowBack", true);
        }
        self.row_icon.goto_label(cx, label, true);
    }

    fn score_width(&mut self, cx: &mut Ctx) -> i32 {
        self.txt_score.get_number(cx, "textWidth") as i32
    }

    fn layout(&mut self, cx: &mut Ctx, width: i32) {
        let score_x = self.score.info(cx).x;
        let name_x = score_x - f64::from(width) - NAME_GAP;
        let mut name = self.txt_name.info(cx);
        name.x = name_x;
        self.txt_name.set_info(cx, &name, DI_X);
        let field_width = self.txt_name.get_number(cx, "_width");
        let text_width = self.txt_name.get_number(cx, "textWidth");
        let mut x = name_x + field_width - text_width - ICON_GAP;
        if let Some(callout) = self.callout.as_mut() {
            let mut info = callout.info(cx);
            if info.visible {
                info.x = x;
                callout.set_info(cx, &info, DI_X);
                x -= CALLOUT_GAP;
            }
        }
        let mut icon = self.row_icon.info(cx);
        icon.x = x;
        self.row_icon.set_info(cx, &icon, DI_X);
    }

    fn show_checkbox(&mut self, cx: &mut Ctx, visible: bool) {
        if let Some(c) = self.checkbox.as_mut() {
            c.set_visible(cx, visible);
        }
    }

    fn show_callout(&mut self, cx: &mut Ctx, visible: bool) {
        if let Some(c) = self.callout.as_mut() {
            c.set_visible(cx, visible);
        }
    }

    fn ready(&mut self, cx: &mut Ctx, ready: u32) {
        let (checkbox, rowback) = match ready {
            1 => (Some("on"), "rowBackReady"),
            0 => (Some("off"), "rowBackNotReady"),
            _ => (None, "rowBackReady"),
        };
        if let (Some(label), Some(c)) = (checkbox, self.checkbox.as_mut()) {
            c.goto_label(cx, label, true);
        }
        self.rowback.goto_label(cx, rowback, true);
    }

    fn moving(&mut self, cx: &mut Ctx) -> bool {
        let f = self.clip.current_frame(cx);
        self.frame.replace(f) != Some(f)
    }
}

// PORT(choice): a row binding the movie does not make leaves its row object out: the console dereferences the missing
// object (0x8261FF48 reads row 0's at +0x6C for 0x8261FE38, its row labels go to each of +0x6C … +0x80, 0x82622850
// indexes the draw order +0x84 by the bracket rows without a bound); the disc's `hud.gfx` binds all six, so only a
// package's movie can leave one out. The port draws the rows that have an object, sends the labels to those, treats a
// missing row 0 as a stopped clip, and draws no more bracket rows than there are row objects (UI 0x19F comes from the
// server: 0x8241D800 adds one row per bracket it answered with).
#[derive(Debug)]
pub struct LeLeaderboard {
    gamertag: String,
    bound: bool,
    active: bool,
    intro: bool,
    outro: bool,
    labels: bool,
    expanded_once: bool,
    first_pass: bool,
    has_rows: bool,
    timer: f32,
    projected: u32,
    state_sent: i32,
    state: i32,
    root: Option<Clip>,
    title: Option<Clip>,
    root_frame: Option<i32>,
    projected_title: TextObject,
    rows: [Option<RowObject>; 6],
    order: Vec<usize>,
    tu302: bool,
}

impl Default for LeLeaderboard {
    fn default() -> Self {
        LeLeaderboard {
            gamertag: String::new(),
            bound: false,
            active: false,
            intro: false,
            outro: false,
            labels: false,
            expanded_once: false,
            first_pass: false,
            has_rows: false,
            timer: 0.0,
            projected: u32::MAX,
            state_sent: 0,
            state: 0,
            root: None,
            title: None,
            root_frame: None,
            projected_title: TextObject::default(),
            rows: [None, None, None, None, None, None],
            order: Vec::new(),
            tu302: false,
        }
    }
}

impl LeLeaderboard {
    pub fn set_title_update_302(&mut self, on: bool) {
        self.tu302 = on;
    }

    fn row_count(&self, values: &crate::game::values::UiValues) -> usize {
        if self.tu302 { count_302(values, BRACKETS) } else { values.bracket_rows(BRACKETS).len() }
    }

    fn projected_bracket(&mut self, cx: &mut Ctx, env: &mut HudEnv) -> bool {
        env.posts.update_projected_bracket(env.values);
        let index = env.values.int(PROJECTED_INDEX) as u32;
        if index == self.projected {
            return false;
        }
        self.projected = index;
        let rows = self.row_count(env.values);
        let key = if (index as usize) < rows {
            "TXT_LEADERBOARD_PROJECTED_BRACKET"
        } else {
            "TXT_LEADERBOARD_CURRENT_LEADERBOARD"
        };
        let text = env.loc.text(key);
        self.projected_title.write(cx, &text);
        true
    }

    fn draw_rows(&mut self, cx: &mut Ctx, env: &mut HudEnv, redraw: bool) {
        if self.root.is_none() || !redraw {
            return;
        }
        let rows: Vec<Row> = env.values.bracket_rows(BRACKETS).to_vec();
        let survival = matches!(env.event_type, 3 | 4);
        let image_url = env.values.str(IMAGE_URL).to_string();
        let drawn = rows.len().min(self.order.len());
        for (k, row) in rows.iter().take(drawn).enumerate() {
            let slot = self.order[k];
            let score_id = env.values.int(SCORE_ID) as u32;
            let score = score_text(env.loc, score_id, row.score, survival);
            let Some(obj) = self.rows[slot].as_mut() else { continue };
            obj.medal(cx, env.loc, medal(row.bracket), false);
            obj.name_text.write(cx, &row.name);
            obj.score_text.write(cx, &score);
            if row.name == self.gamertag {
                obj.icon(cx, &image_url, "userIcon");
                if k > 0
                    && let Some(before) = self.rows[self.order[k - 1]].as_mut()
                {
                    before.icon(cx, &image_url, "carrotIcon");
                }
            } else {
                obj.icon(cx, &image_url, if row.bracket == 0 { "leaderIcon" } else { "none" });
            }
        }
        self.has_rows = !rows.is_empty();
        for &slot in &self.order[drawn..] {
            if let Some(obj) = self.rows[slot].as_mut() {
                obj.clip.set_visible(cx, false);
                obj.icon(cx, &image_url, "none");
            }
        }
        let mut width = 0;
        for &slot in &self.order[..drawn] {
            if let Some(obj) = self.rows[slot].as_mut() {
                width = width.max(obj.score_width(cx));
            }
        }
        for &slot in &self.order {
            if let Some(obj) = self.rows[slot].as_mut() {
                obj.layout(cx, width);
            }
        }
    }

    fn draw_rows_302(&mut self, cx: &mut Ctx, env: &mut HudEnv, redraw: bool) {
        if self.root.is_none() || !redraw {
            return;
        }
        let rows = rows_302(env.values, BRACKETS);
        let h2h = env.values.bool(ui::IS_HEAD_TO_HEAD_EVENT);
        let survival = matches!(env.event_type, 3 | 4);
        let image_url = env.values.str(IMAGE_URL).to_string();
        let drawn = rows.len().min(self.order.len());
        for (k, row) in rows.iter().take(drawn).enumerate() {
            let slot = self.order[k];
            let score_id = env.values.int(SCORE_ID) as u32;
            let score = score_text(env.loc, score_id, row.score, survival);
            let Some(obj) = self.rows[slot].as_mut() else { continue };
            obj.clip.set_visible(cx, true);
            obj.medal(cx, env.loc, medal(row.index), h2h);
            obj.name_text.write(cx, &row.name);
            obj.score_text.write(cx, &score);
            obj.show_checkbox(cx, row.ready != 2);
            obj.show_callout(cx, false);
            if h2h {
                let picture = if row.picture.is_empty() { image_url.as_str() } else { row.picture.as_str() };
                obj.icon(cx, picture, "userIcon");
                obj.ready(cx, row.ready);
                obj.show_callout(cx, row.own_label);
                obj.title_text.write(cx, "");
                obj.abbreviation_text.write(cx, "");
                if row.out {
                    let dnf = env.loc.text("TXT_H2H_DNF");
                    obj.score_text.write(cx, &dnf);
                    if let Some(c) = obj.checkbox.as_mut() {
                        c.goto_label(cx, "off", true);
                    }
                    obj.rowback.goto_label(cx, "rowBackNotReady", true);
                } else if row.score == u32::MAX {
                    obj.score_text.write(cx, "");
                }
            } else if row.name == self.gamertag {
                obj.icon(cx, &image_url, "userIcon");
                if k > 0
                    && let Some(before) = self.rows[self.order[k - 1]].as_mut()
                {
                    before.icon(cx, &image_url, "carrotIcon");
                }
            } else {
                obj.icon(cx, &image_url, if row.index == 0 { "leaderIcon" } else { "none" });
            }
        }
        self.has_rows = !rows.is_empty();
        for &slot in &self.order[drawn..] {
            if let Some(obj) = self.rows[slot].as_mut() {
                obj.clip.set_visible(cx, false);
                obj.icon(cx, &image_url, "none");
            }
        }
        let mut width = 0;
        for &slot in &self.order[..drawn] {
            if let Some(obj) = self.rows[slot].as_mut() {
                width = width.max(obj.score_width(cx));
            }
        }
        for &slot in &self.order {
            if let Some(obj) = self.rows[slot].as_mut() {
                obj.layout(cx, width);
            }
        }
    }

    fn intro_302(&mut self, cx: &mut Ctx, env: &mut HudEnv, fade: bool) {
        self.draw_rows_302(cx, env, true);
        let Some(root) = self.root.as_mut() else { return };
        (self.outro, self.labels, self.intro) = (false, false, true);
        root.set_visible(cx, true);
        root.goto_label(cx, if fade { "fadein" } else { "intro" }, false);
    }

    fn head_to_head(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        self.state = 2;
        let rows_changed = env.values.is_dirty(BRACKETS);
        let pot_changed = env.values.is_dirty(ui::HEAD_TO_HEAD_SERVER_STATE);
        self.gamertag = env.values.str(GAMERTAG).to_string();
        self.active = env.values.bool(IS_ACTIVE) && env.values.bool(SHOW) && env.values.bool(EXPLORE_IS_ACTIVE);
        if self.active && self.expanded_once {
            if pot_changed {
                let pot = env.values.str(ui::HEAD_TO_HEAD_SERVER_STATE).to_string();
                self.projected_title.write(cx, &pot);
            }
            if rows_changed {
                self.draw_rows_302(cx, env, true);
            }
        }
        if self.bound && !self.first_pass && count_302(env.values, BRACKETS) != 0 {
            let pot = env.values.str(ui::HEAD_TO_HEAD_SERVER_STATE).to_string();
            self.projected_title.write(cx, &pot);
            self.intro_302(cx, env, true);
            self.first_pass = true;
        }
        if self.bound {
            self.animate(cx, env);
        }
    }

    fn animate(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        let Some(root) = self.root.as_mut() else { return };
        let visible = root.visible(cx);
        if self.active {
            if !visible && self.has_rows {
                if self.tu302 {
                    self.intro_302(cx, env, false);
                } else {
                    (self.intro, self.outro, self.labels) = (true, false, false);
                    root.set_visible(cx, true);
                    root.goto_label(cx, "intro", false);
                }
            } else if self.intro {
                self.intro_step(cx);
            } else if self.labels {
                self.send_labels(cx, env);
            }
        } else if visible && !self.outro {
            (self.labels, self.outro, self.intro) = (false, true, false);
            root.goto_label(cx, "outro", false);
        } else if self.outro {
            self.outro_step(cx);
        }
    }

    fn intro_step(&mut self, cx: &mut Ctx) {
        let Some(root) = self.root.as_mut() else { return };
        let frame = root.current_frame(cx);
        let Some(old) = self.root_frame.replace(frame) else { return };
        if frame == old {
            (self.intro, self.labels) = (false, true);
            if self.state_sent == 0 {
                self.state = 2;
            }
        }
    }

    // PORT(choice): a root frame never read before compares unequal: the console compares the double at +8 of the value
    // the constructor allocated (0x82621870: 0x18 bytes from 0x82350818, whose words +0 / +4 it zeroes and whose +8 it
    // does not write), so its first compare after an outro that follows no intro reads what the heap held there; any
    // content but the exact frame number lets the outro run to its end, as here.
    fn outro_step(&mut self, cx: &mut Ctx) {
        let Some(root) = self.root.as_mut() else { return };
        let frame = root.current_frame(cx);
        if self.root_frame.replace(frame) == Some(frame) {
            self.outro = false;
            root.set_visible(cx, false);
        }
    }

    fn send_labels(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        let moving = self.rows[0].as_mut().is_some_and(|r| r.moving(cx));
        self.labels = moving;
        if moving || self.state == self.state_sent {
            return;
        }
        self.state_sent = self.state;
        let (title, rows) = match self.state {
            1 => {
                let count = self.row_count(env.values);
                let title = if self.projected as usize >= count {
                    Some("no_brackets".to_string())
                } else if self.projected <= 5 {
                    Some(format!("projected_finish_{}", self.projected))
                } else {
                    None
                };
                (title, "rowCollapse")
            }
            2 if !self.expanded_once => {
                self.expanded_once = true;
                (None, "titleOut")
            }
            2 => (Some("updating".to_string()), "rowExpand"),
            _ => return,
        };
        self.labels = true;
        if let (Some(label), Some(t)) = (title, self.title.as_mut()) {
            t.goto_label(cx, &label, false);
        }
        for r in self.rows.iter_mut().flatten() {
            r.clip.goto_label(cx, rows, false);
        }
    }
}

impl Component for LeLeaderboard {
    fn bindings(&self) -> &'static [&'static str] {
        BINDINGS
    }

    fn bind(&mut self, cx: &mut Ctx, env: &mut HudEnv, name: &str, mut clip: Clip) {
        match name {
            "db_hud_leaderboard" => self.root = Some(clip),
            "db_hud_leaderboard_title" => self.title = Some(clip),
            "db_hud_leaderboard_title_updating" => {
                let text = env.loc.text("TXT_LEADERBOARD_UPDATING");
                clip.set_text(cx, &text);
            }
            "db_hud_leaderboard_title_projected" => {
                self.projected_title.bind(Some(clip));
                let text = env.loc.text("TXT_LEADERBOARD_CURRENT_LEADERBOARD");
                self.projected_title.write(cx, &text);
            }
            "db_hud_leaderboard_gamerpic" => {
                let url = env.values.str(IMAGE_URL).to_string();
                clip.invoke(cx, "LoadImage", &[Value::str(&url)]);
            }
            n => {
                if let Some(slot) = ROWS.iter().position(|r| *r == n) {
                    // PORT(choice): a row bound again leaves its old place in the draw order: the console frees the
                    // row object at the unbind (0x82622390 → 0x82623300) but keeps its pointer in the vector +0x84, and
                    // appends the new one at the next bind (0x82622650), which it never reaches — a provider never
                    // binds its view twice there; the port's views come back under the same provider (a relayout, a
                    // stopped movie), so the row is drawn in its new bind's place
                    self.order.retain(|&s| s != slot);
                    self.rows[slot] = Some(RowObject::new(cx, clip, self.tu302));
                    self.order.push(slot);
                }
            }
        }
        self.bound = true;
    }

    fn unbind(&mut self, name: &str) {
        self.bound = false;
        match name {
            "db_hud_leaderboard" => self.root = None,
            "db_hud_leaderboard_title" => self.title = None,
            "db_hud_leaderboard_title_projected" => self.projected_title.bind(None),
            n => {
                if let Some(slot) = ROWS.iter().position(|r| *r == n) {
                    self.rows[slot] = None;
                    self.order.retain(|&s| s != slot);
                }
            }
        }
    }

    fn update(&mut self, cx: &mut Ctx, env: &mut HudEnv, dt: f64) {
        if self.tu302 {
            let h2h = env.values.bool(ui::IS_HEAD_TO_HEAD_EVENT);
            if let Some(root) = self.root.as_mut() {
                root.set(cx, ALLOW_READY_UP, Value::Bool(h2h));
            }
            if h2h {
                self.head_to_head(cx, env);
                return;
            }
        }
        self.active = env.values.bool(IS_ACTIVE) && env.values.bool(SHOW);
        let mut redraw = false;
        if self.active {
            redraw = env.values.is_dirty(GAMERTAG) || env.values.is_dirty(BRACKETS);
            self.gamertag = env.values.str(GAMERTAG).to_string();
            if self.expanded_once {
                if !env.values.bool(USE_COMPACT) {
                    self.state = 2;
                } else {
                    self.timer -= dt as f32;
                    if self.timer < 0.0 {
                        if self.state_sent == 2 {
                            (self.state, self.timer) = (1, COLLAPSED_SECONDS);
                        } else if self.projected_bracket(cx, env) {
                            redraw = true;
                            (self.state, self.timer) = (2, EXPANDED_SECONDS);
                        } else {
                            self.timer = COLLAPSED_SECONDS;
                        }
                    }
                }
            }
            if self.bound && !self.first_pass {
                self.first_pass = true;
                redraw = true;
                self.projected_bracket(cx, env);
            }
        }
        if self.bound {
            if self.tu302 {
                self.draw_rows_302(cx, env, redraw);
            } else {
                self.draw_rows(cx, env, redraw);
            }
            self.animate(cx, env);
            if self.state != self.state_sent {
                self.labels = true;
            }
        }
    }

    fn view_gone(&mut self) {
        *self = LeLeaderboard { tu302: self.tu302, ..LeLeaderboard::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::hud::{HudPosts, with_hud};
    use crate::game::loc::Language;
    use crate::game::values::{UiValue, UiValues};

    const DT: f64 = 1.0 / 30.0;

    const PLACES: [&str; 11] =
        ["root", "title", "updating", "projected", "pic", "row0", "row1", "row2", "row3", "row4", "row5"];

    const PARTS: [(&str, &str); 14] = [
        ("", "mcDivider"),
        ("", "mcDnpIcon"),
        ("", "mcBracketAbbreviation"),
        ("mcBracketAbbreviation", "txtBracketAbbreviation"),
        ("", "mcBracketTitle"),
        ("mcBracketTitle", "txtBracketTitle"),
        ("", "mcName"),
        ("mcName", "txtName"),
        ("mcName", "mcRowIcon"),
        ("mcName.mcRowIcon", "mcRowGamerpic"),
        ("mcName.mcRowIcon.mcRowGamerpic", "mcImageLoader"),
        ("", "mcScore"),
        ("mcScore", "txtScore"),
        ("", "mcRowback"),
    ];

    fn clip(cx: &mut Ctx, path: &str) -> Clip {
        Clip::resolve(cx, &format!("_level0.{path}")).expect("made")
    }

    fn text(cx: &mut Ctx, path: &str) -> String {
        clip(cx, path).text(cx)
    }

    fn visible(cx: &mut Ctx, path: &str) -> bool {
        clip(cx, path).visible(cx)
    }

    fn x(cx: &mut Ctx, path: &str) -> f64 {
        clip(cx, path).get_number(cx, "_x")
    }

    fn bound(cx: &mut Ctx, env: &mut HudEnv) -> LeLeaderboard {
        bound_as(cx, env, false)
    }

    fn bound_as(cx: &mut Ctx, env: &mut HudEnv, tu302: bool) -> LeLeaderboard {
        const PARTS_302: [(&str, &str); 2] = [("", "mcCheckboxIcon"), ("mcName", "mcCalloutWrapper")];
        for row in &PLACES[5..] {
            let parts = PARTS.iter().chain(if tu302 { &PARTS_302[..] } else { &[] });
            for (depth, &(parent, name)) in (1..).zip(parts) {
                let path = if parent.is_empty() { (*row).to_string() } else { format!("{row}.{parent}") };
                let id = clip(cx, &path).instance(cx).expect("placed");
                cx.player.create_empty_movie_clip(id, name, depth).expect("made");
            }
            clip(cx, &format!("{row}.mcName.txtName")).set(cx, "textWidth", Value::Number(20.0));
        }
        let mut b = LeLeaderboard::default();
        b.set_title_update_302(tu302);
        for (name, place) in BINDINGS.iter().zip(PLACES) {
            let c = clip(cx, place);
            b.bind(cx, env, name, c);
        }
        b
    }

    fn row(name: &str, score: u32, bracket: i32) -> Row {
        Row { name: name.into(), score, pot: 0, bracket, account: None }
    }

    struct Projected(i32);

    fn step(b: &mut LeLeaderboard, cx: &mut Ctx, env: &mut HudEnv, posts: &mut Projected, dt: f64) {
        let mut env = HudEnv {
            values: &mut *env.values,
            loc: &mut *env.loc,
            event_type: env.event_type,
            sounds: &mut *env.sounds,
            nav_events: &mut *env.nav_events,
            gear: env.gear,
            icons: env.icons,
            posts,
        };
        b.update(cx, &mut env, dt);
    }

    impl HudPosts for Projected {
        fn update_projected_bracket(&mut self, values: &mut UiValues) {
            values.set_int(PROJECTED_INDEX, self.0);
        }
    }

    #[test]
    fn the_rows_show_each_bracket_with_its_medal_name_and_score() {
        with_hud(&PLACES, |cx, env| {
            let mut b = bound(cx, env);
            assert_eq!(text(cx, "updating"), "TXT_LEADERBOARD_UPDATING");
            assert_eq!(text(cx, "projected"), "TXT_LEADERBOARD_CURRENT_LEADERBOARD");
            for (r, w) in [("row0", 30.0), ("row1", 55.0), ("row2", 10.0)] {
                clip(cx, &format!("{r}.mcScore.txtScore")).set(cx, "textWidth", Value::Number(w));
            }
            env.values.set_bool(IS_ACTIVE, true);
            env.values.set_bool(SHOW, true);
            env.values.set_int(SCORE_ID, 1);
            env.values.set_str(GAMERTAG, "me");
            let rows = vec![row("lead", 1500, 0), row("me", 900, 2), row("late", u32::MAX, -1)];
            env.values.set(BRACKETS, UiValue::BracketRows(rows));
            b.update(cx, env, DT);
            assert_eq!(text(cx, "row0.mcName.txtName"), "lead");
            assert_eq!(text(cx, "row0.mcScore.txtScore"), "1,500");
            assert_eq!(text(cx, "row0.mcBracketTitle.txtBracketTitle"), "TXT_RESULTS_MEDAL_DIAMOND");
            assert_eq!(text(cx, "row0.mcBracketAbbreviation.txtBracketAbbreviation"), "TXT_REULTS_MEDAL_DIAMOND_ABBR");
            assert_eq!(text(cx, "row1.mcName.txtName"), "me");
            assert_eq!(text(cx, "row1.mcBracketTitle.txtBracketTitle"), "TXT_RESULTS_MEDAL_GOLD");
            assert_eq!(text(cx, "row2.mcScore.txtScore"), "TXT_N_A");
            assert_eq!(text(cx, "row2.mcBracketTitle.txtBracketTitle"), "TXT_RESULTS_MEDAL_DNP");
            assert!(visible(cx, "row0.mcDivider") && !visible(cx, "row0.mcDnpIcon"));
            assert!(!visible(cx, "row2.mcDivider") && !visible(cx, "row2.mcBracketAbbreviation"));
            assert!(visible(cx, "row2.mcDnpIcon"), "a row in no bracket did not place");
            assert!(visible(cx, "row2"));
            for r in ["row3", "row4", "row5"] {
                assert!(!visible(cx, r), "{r}: past the bracket rows");
            }
            for r in &PLACES[5..] {
                assert_eq!(x(cx, &format!("{r}.mcName.txtName")), -245.0, "{r}");
                assert_eq!(x(cx, &format!("{r}.mcName.mcRowIcon")), -245.0 - 20.0 - 7.0, "{r}");
            }
            assert_eq!(text(cx, "projected"), "TXT_LEADERBOARD_PROJECTED_BRACKET", "UI 0x1A0 = 0 names a row");
        });
    }

    #[test]
    fn the_root_plays_its_outro_and_intro_by_the_switches() {
        with_hud(&PLACES, |cx, env| {
            let mut b = bound(cx, env);
            b.update(cx, env, DT);
            assert!(b.outro && visible(cx, "root"), "inactive: the outro of the shown root");
            b.update(cx, env, DT);
            assert!(b.outro && visible(cx, "root"), "the root's first read compares unequal");
            b.update(cx, env, DT);
            assert!(!b.outro && !visible(cx, "root"), "the root's frame stood: hidden");
            env.values.set_bool(IS_ACTIVE, true);
            env.values.set_bool(SHOW, true);
            b.update(cx, env, DT);
            assert!(!visible(cx, "root"), "no rows: no intro");
            env.values.set(BRACKETS, UiValue::BracketRows(vec![row("lead", 1, 0)]));
            b.update(cx, env, DT);
            assert!(b.intro && visible(cx, "root"));
            b.update(cx, env, DT);
            assert!(
                !b.intro && b.labels && b.state == 2,
                "the root's frame stands (read by the outro): the intro ends"
            );
            b.update(cx, env, DT);
            assert_eq!(b.state_sent, 0, "row 0's first read: it moves");
            b.update(cx, env, DT);
            assert!(b.state_sent == 2 && b.expanded_once, "the rows' `titleOut`");
            env.values.set_bool(SHOW, false);
            b.update(cx, env, DT);
            assert!(b.outro, "UI 0x1A2 false: the outro");

            let mut c = LeLeaderboard::default();
            env.values.set_bool(SHOW, true);
            env.values.set(BRACKETS, UiValue::BracketRows(vec![row("other", 2, 1)]));
            c.update(cx, env, DT);
            assert_eq!(text(cx, "row0.mcName.txtName"), "lead", "unbound: nothing drawn");
        });
    }

    #[test]
    fn the_compact_state_cycles_between_the_rows_and_the_projected_bracket() {
        with_hud(&PLACES, |cx, env| {
            let mut posts = Projected(0);
            let mut b = bound(cx, env);
            clip(cx, "root").set_visible(cx, false);
            env.values.set_bool(IS_ACTIVE, true);
            env.values.set_bool(SHOW, true);
            env.values.set_bool(USE_COMPACT, true);
            env.values.set(BRACKETS, UiValue::BracketRows(vec![row("a", 1, 0), row("b", 2, 1)]));
            for _ in 0..5 {
                step(&mut b, cx, env, &mut posts, DT);
            }
            assert!(b.expanded_once && b.state_sent == 2);
            step(&mut b, cx, env, &mut posts, DT);
            assert_eq!((b.state, b.timer), (1, COLLAPSED_SECONDS), "collapsed for 8 s");
            assert_eq!(b.state_sent, 1, "`projected_finish_0` and `rowCollapse` sent");
            step(&mut b, cx, env, &mut posts, 7.9);
            assert_eq!(b.state, 1, "still waiting");
            step(&mut b, cx, env, &mut posts, 0.2);
            assert_eq!(b.timer, COLLAPSED_SECONDS, "the same projected bracket: another 8 s");
            posts.0 = 1;
            step(&mut b, cx, env, &mut posts, 8.1);
            assert_eq!((b.state, b.timer), (2, EXPANDED_SECONDS), "a new projected bracket: expanded for 3 s");
            assert_eq!(b.projected, 1);
            step(&mut b, cx, env, &mut posts, DT);
            assert_eq!(b.state_sent, 2, "`updating` and `rowExpand` sent");
            step(&mut b, cx, env, &mut posts, 3.0);
            assert_eq!((b.state, b.timer), (1, COLLAPSED_SECONDS), "after 3 s collapsed again");
            env.values.set_bool(USE_COMPACT, false);
            step(&mut b, cx, env, &mut posts, DT);
            assert_eq!(b.state, 2, "without the compact state: expanded");
        });
    }

    #[test]
    fn the_projected_title_names_the_bracket_or_the_board() {
        with_hud(&PLACES, |cx, env| {
            let mut b = bound(cx, env);
            env.values.set(BRACKETS, UiValue::BracketRows(vec![row("a", 1, 0)]));
            env.values.set_int(PROJECTED_INDEX, 3);
            assert!(b.projected_bracket(cx, env));
            assert_eq!(text(cx, "projected"), "TXT_LEADERBOARD_CURRENT_LEADERBOARD", "index 3 names no row");
            assert!(!b.projected_bracket(cx, env), "unchanged");
            env.values.set_int(PROJECTED_INDEX, 0);
            assert!(b.projected_bracket(cx, env));
            assert_eq!(text(cx, "projected"), "TXT_LEADERBOARD_PROJECTED_BRACKET");
        });
    }

    #[test]
    fn a_rows_score_is_written_by_the_score_id() {
        let mut loc = Localization::empty(Language::English);
        assert_eq!(score_text(&mut loc, 1, u32::MAX, false), "TXT_N_A");
        assert_eq!(score_text(&mut loc, 0, 83_456, false), "01:23.45");
        assert_eq!(score_text(&mut loc, 0, 83_456, true), "01:23.45 TXT_RANK_TIME_ABBR");
        assert_eq!(score_text(&mut loc, 1, 1_234_567, false), "1,234,567");
        assert_eq!(score_text(&mut loc, 1, 2_500_000_000, false), "2.5 TXT_CURRENCY_BILLIONS");
        assert_eq!(score_text(&mut loc, 2, 12_345, false), "12.35");
        assert_eq!(score_text(&mut loc, 2, 12_345, true), loc.distance_with_unit(12.345, 2));
        assert_eq!(score_text(&mut loc, 3, 5, false), "");
    }

    #[test]
    fn the_3_02_board_draws_a_heat_s_members() {
        use crate::game::liveevents::heat::HeatRow;
        with_hud(&PLACES, |cx, env| {
            let mut b = bound_as(cx, env, true);
            for place in ["row0", "row1", "row2"] {
                clip(cx, &format!("{place}.mcName.mcCalloutWrapper")).set_visible(cx, true);
            }
            env.values.set_bool(IS_ACTIVE, true);
            env.values.set_bool(SHOW, true);
            env.values.set_bool(EXPLORE_IS_ACTIVE, true);
            env.values.set_bool(ui::IS_HEAD_TO_HEAD_EVENT, true);
            env.values.set_str(ui::HEAD_TO_HEAD_SERVER_STATE, "POT 1,000");
            let member = |name: &str, ready, out, own_label| HeatRow {
                name: name.into(),
                score: u32::MAX,
                index: -1,
                ready,
                out,
                own_label,
                ..HeatRow::default()
            };
            let rows = vec![
                member("TXT_H2H_READY_QUESTION", 0, false, true),
                HeatRow { score: 61_000, ..member("rival", 1, false, false) },
                member("gone", 2, true, false),
            ];
            env.values.set(BRACKETS, UiValue::HeatRows(rows));
            b.update(cx, env, DT);
            let mut root = clip(cx, "root");
            assert!(matches!(root.get(cx, ALLOW_READY_UP), Value::Bool(true)));
            assert!(root.visible(cx) && b.intro && b.first_pass && b.state == 2);
            assert_eq!(text(cx, "projected"), "POT 1,000");
            let names: Vec<String> = (0..3).map(|k| text(cx, &format!("row{k}.mcName.txtName"))).collect();
            assert_eq!(names, ["TXT_H2H_READY_QUESTION", "rival", "gone"]);
            let scores: Vec<String> = (0..3).map(|k| text(cx, &format!("row{k}.mcScore.txtScore"))).collect();
            assert_eq!(scores, ["", "01:01.00", "TXT_H2H_DNF"]);
            for k in 0..3 {
                assert_eq!(text(cx, &format!("row{k}.mcBracketTitle.txtBracketTitle")), "", "row{k}");
                assert!(!visible(cx, &format!("row{k}.mcDnpIcon")), "row{k}: no did-not-place icon in a heat");
            }
            let checkboxes: Vec<bool> = (0..3).map(|k| visible(cx, &format!("row{k}.mcCheckboxIcon"))).collect();
            assert_eq!(checkboxes, [true, true, false]);
            let callouts: Vec<bool> = (0..3).map(|k| visible(cx, &format!("row{k}.mcName.mcCalloutWrapper"))).collect();
            assert_eq!(callouts, [true, false, false]);
            assert_eq!(x(cx, "row0.mcName.mcCalloutWrapper"), -190.0 - 20.0 - 7.0);
            assert_eq!(x(cx, "row0.mcName.mcRowIcon"), -190.0 - 20.0 - 7.0 - 32.0);
            assert_eq!(x(cx, "row1.mcName.mcRowIcon"), -190.0 - 20.0 - 7.0);
            assert!(!visible(cx, "row3"), "past the heat's rows");
            env.values.clear_dirty();
            env.values.set_str(ui::HEAD_TO_HEAD_SERVER_STATE, "POT 2,000");
            b.update(cx, env, DT);
            assert_eq!(text(cx, "projected"), "POT 1,000", "before the first `titleOut`");
            b.expanded_once = true;
            b.update(cx, env, DT);
            assert_eq!(text(cx, "projected"), "POT 2,000");
        });
    }

    #[test]
    fn the_3_02_board_outside_a_heat_is_retail_s_over_its_rows() {
        with_hud(&PLACES, |cx, env| {
            let mut b = bound_as(cx, env, true);
            env.values.set_bool(IS_ACTIVE, true);
            env.values.set_bool(SHOW, true);
            env.values.set_int(SCORE_ID, 1);
            env.values.set(BRACKETS, UiValue::BracketRows(vec![row("lead", 1500, 0), row("next", 900, 1)]));
            b.update(cx, env, DT);
            assert!(matches!(clip(cx, "root").get(cx, ALLOW_READY_UP), Value::Bool(false)));
            assert_eq!(text(cx, "row0.mcBracketTitle.txtBracketTitle"), "TXT_RESULTS_MEDAL_DIAMOND");
            assert_eq!(text(cx, "row1.mcScore.txtScore"), "900");
            assert!(!visible(cx, "row0.mcCheckboxIcon") && !visible(cx, "row0.mcName.mcCalloutWrapper"));
            assert!(visible(cx, "row1") && !visible(cx, "row2"));
            assert_eq!(text(cx, "projected"), "TXT_LEADERBOARD_PROJECTED_BRACKET", "UI 0x1A0 = 0 names a row");
        });
        with_hud(&PLACES, |cx, env| {
            let mut b = bound(cx, env);
            env.values.set_bool(ui::IS_HEAD_TO_HEAD_EVENT, true);
            b.update(cx, env, DT);
            assert!(clip(cx, "root").get(cx, ALLOW_READY_UP).is_undefined(), "the disc's controller");
        });
    }
}
