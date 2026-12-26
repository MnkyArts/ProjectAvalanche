pub mod billboards;
pub mod boost;
pub mod dynlb;
pub mod eventtimer;
mod examples;
pub mod finish;
pub mod hint;
pub mod layout;
pub mod le_leaderboard;
pub mod meters;
pub mod nis;
pub mod results;
pub mod rewind;
pub mod scoring;
pub mod text;
pub mod timepanel;
pub mod trick;

use super::clip::Clip;
use super::drop_db::Live;
use super::loc::Localization;
use super::plain::Plain;
use super::values::{FriendRow, LeaderboardRow, UiValue, UiValues, id};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::display::InstanceId;

pub struct HudEnv<'a> {
    pub values: &'a mut UiValues,
    pub loc: &'a mut Localization,
    pub event_type: i32,
    pub sounds: &'a mut Vec<u32>,
    pub nav_events: &'a mut Vec<String>,
    pub gear: [bool; 15],
    pub icons: ssx_assets::port_options::ButtonIcons,
    pub posts: &'a mut dyn HudPosts,
}

pub trait HudPosts {
    fn update_projected_bracket(&mut self, values: &mut UiValues);
}

pub struct NoHandlers;

impl HudPosts for NoHandlers {
    fn update_projected_bracket(&mut self, _values: &mut UiValues) {}
}

pub struct LiveEventPosts<'a> {
    pub live: &'a crate::game::liveevents::LiveEvents,
    pub run_value: u32,
}

impl HudPosts for LiveEventPosts<'_> {
    fn update_projected_bracket(&mut self, values: &mut UiValues) {
        self.live.projected_bracket(values, self.run_value);
    }
}

pub trait Component {
    fn bindings(&self) -> &'static [&'static str];
    fn bind(&mut self, cx: &mut Ctx, env: &mut HudEnv, name: &str, clip: Clip);
    fn unbind(&mut self, name: &str);
    fn update(&mut self, cx: &mut Ctx, env: &mut HudEnv, dt: f64);
    fn view_gone(&mut self);
}

#[derive(Clone, Copy, Debug)]
pub struct DataField {
    pub value: u16,
    pub kind: u8,
    pub name: &'static str,
    pub fmt: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct DataObject {
    pub name: &'static str,
    pub fields: &'static [DataField],
    pub literals: &'static [(&'static str, &'static str)],
    pub statics: &'static [(&'static str, &'static str)],
}

const fn f(value: u16, kind: u8, name: &'static str) -> DataField {
    DataField { value, kind, name, fmt: 0 }
}

pub const HUD_DATA: &[DataObject] = &[
    DataObject {
        name: "hud_message",
        literals: &[],
        statics: &[],
        fields: &[
            f(0xD1, 0, "isEnabled"),
            f(0xD4, 4, "title"),
            f(0xD3, 4, "message"),
            f(0xCF, 4, "dropsSurvivedLabel"),
            f(0xD0, 4, "dropsSurvivedText"),
            f(0xD5, 4, "totalDescentLabel"),
            f(0xD6, 4, "totalDescentText"),
            f(0xD2, 0, "isRestartSurvivalMsg"),
        ],
    },
    DataObject {
        name: "hud_message_rival",
        literals: &[],
        statics: &[],
        fields: &[
            f(0xD8, 0, "isEnabled"),
            f(0xDC, 4, "title"),
            f(0xD7, 4, "gamertagIcon"),
            f(0xDB, 4, "rivalName"),
            f(0xDA, 4, "rewardValue"),
            f(0xD9, 4, "rewardHeading"),
        ],
    },
    DataObject {
        name: "tutorial_hud",
        literals: &[],
        statics: &[],
        fields: &[
            f(0x21D, 0, "isDirty"),
            f(0x21E, 0, "isEnabled"),
            f(0x21F, 4, "help"),
            f(0x220, 4, "objective"),
            f(0x221, 4, "summary"),
            f(0x222, 0, "success"),
            f(0x224, 7, "buttonlocation"),
            f(0x223, 7, "buttonid"),
            f(0x225, 5, "buttonstring"),
            f(0x226, 0, "showLeftTweak"),
            f(0x227, 0, "showRightTweak"),
        ],
    },
];

impl DataObject {
    pub fn dirty(&self, values: &UiValues) -> bool {
        self.fields.iter().any(|f| values.is_dirty(f.value))
    }

    pub fn build(&self, cx: &mut Ctx, values: &UiValues, loc: &mut Localization) -> Value {
        self.plain(values, loc).to_value(cx)
    }

    pub fn plain(&self, values: &UiValues, loc: &mut Localization) -> Plain {
        let mut o = Vec::with_capacity(self.fields.len() + self.literals.len() + self.statics.len());
        for fd in self.fields {
            if fd.fmt > 6 {
                continue;
            }
            if fd.fmt != 0 {
                o.push((fd.name, formatted(values, loc, fd)));
                continue;
            }
            let v = match fd.kind {
                0 => Plain::Bool(values.bool(fd.value)),
                1 => match values.get(fd.value) {
                    Some(UiValue::Long(v)) => Plain::Num(*v as f64),
                    _ => Plain::int(values.int(fd.value)),
                },
                2 => continue,
                3 => Plain::Num(f64::from(values.float(fd.value))),
                4 => Plain::str(values.str(fd.value)),
                8 => Plain::List(values.rows(fd.value).iter().map(LeaderboardRow::plain).collect()),
                9 => values.rival(fd.value).cloned().unwrap_or_default().plain(),
                10 => match values.panel(fd.value) {
                    Some(p) => crate::game::fe::globe::panel::plain(p),
                    None => crate::game::fe::globe::panel::plain(&Default::default()),
                },
                11 => Plain::List(values.friend_rows(fd.value).iter().map(FriendRow::plain).collect()),
                7 => Plain::List(values.list(fd.value).iter().map(|s| Plain::Num(s.parse().unwrap_or(0.0))).collect()),
                6 => Plain::List(values.list(fd.value).iter().map(|s| Plain::Bool(s == "true" || s == "1")).collect()),
                5 => Plain::List(values.list(fd.value).iter().map(|s| Plain::str(s)).collect()),
                _ => continue,
            };
            o.push((fd.name, v));
        }
        for (name, key) in self.statics {
            o.push((name, Plain::Str(loc.text(key))));
        }
        for (name, text) in self.literals {
            o.push((name, Plain::str(text)));
        }
        Plain::Record(o)
    }
}

fn formatted(values: &UiValues, loc: &mut Localization, fd: &DataField) -> Plain {
    match fd.fmt {
        1 => Plain::Str(loc.race_time(values.int(fd.value).max(0) as u32)),
        2 => Plain::Str(match fd.kind {
            1 => loc.currency32(values.int(fd.value), true),
            2 => loc.currency(values.long(fd.value), true),
            _ => String::new(),
        }),
        3 => {
            let key = values.str(fd.value).to_string();
            Plain::Str(if key.is_empty() { String::new() } else { loc.text(&key) })
        }
        4 => Plain::List(values.list(fd.value).to_vec().iter().map(|k| Plain::Str(loc.text(k))).collect()),
        5 => Plain::Str(loc.int32(values.int(fd.value))),
        _ => Plain::Str(loc.abbreviated_int(values.int(fd.value) as u32)),
    }
}

pub const LEADERBOARD_ENABLED: u16 = 0x16C;
pub const ENDED_WHILE_PAUSED: u16 = 0x188;
pub const LIVEEVENT_RESULTS_SCREEN: u32 = 0x22;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HudMessage {
    BanksFlushed { captured: bool, duplicate: bool },
    ScoreComboEnded(trick::ComboEnded),
}

#[derive(Default)]
pub struct HudProvider {
    pub messages: Vec<HudMessage>,
    pub time_panel: timepanel::TimePanel,
    pub ghosts: billboards::GhostData,
    pub tombstones: billboards::Tombstones,
    pub scoring: scoring::Scoring,
    pub trick: trick::TrickIndicator,
    pub le_leaderboard: le_leaderboard::LeLeaderboard,
    pub rewind: rewind::RewindIndicator,
    pub finish: finish::FinishMessage,
    pub meters: meters::HudMeters,
    pub boost: boost::BoostNotification,
    pub dynlb: dynlb::DynamicLeaderboard,
    pub nis_prompt: nis::NisPrompt,
    pub nis_title: nis::NisTitle,
    pub eventtimer: eventtimer::EventTimer,
    pub screen_requests: Vec<u32>,
    pub hint: hint::HintPanel,
    frame: Option<Clip>,
    frame_active: Option<Clip>,
    frame_started: bool,
    frame_animated: bool,
    sent: [bool; 5],
    pub unknown: Vec<String>,
    bound_at: Vec<(String, Clip)>,
    trick_lent: examples::Lent,
    trick_list: Vec<String>,
    trick_frames: u8,
}

impl HudProvider {
    pub fn bound_instance(&mut self, cx: &mut Ctx, binding: &str) -> Option<InstanceId> {
        self.bound_at.iter_mut().find(|(n, _)| n == binding).and_then(|(_, c)| c.instance(cx))
    }

    pub fn release(&mut self, provider: &str) -> bool {
        let names: Vec<&'static str> = match provider {
            "hud" => self.own_bindings(),
            "finishmessage" => self.finish.bindings().to_vec(),
            "hudmeters" => self.meters.bindings().to_vec(),
            "boostnotification" => self.boost.bindings().to_vec(),
            "dynamicleaderboard" => self.dynlb.bindings().to_vec(),
            "nisprompt" => self.nis_prompt.bindings().to_vec(),
            "nistitle" => self.nis_title.bindings().to_vec(),
            "eventtimer" => self.eventtimer.bindings().to_vec(),
            "hint" => hint::HintPanel::BINDINGS.to_vec(),
            _ => Vec::new(),
        };
        self.bound_at.retain(|(n, _)| !names.contains(&n.as_str()));
        match provider {
            "hud" => {
                let (finish, meters, boost, dynlb) = (
                    std::mem::take(&mut self.finish),
                    std::mem::take(&mut self.meters),
                    std::mem::take(&mut self.boost),
                    std::mem::take(&mut self.dynlb),
                );
                let (nis_prompt, nis_title, unknown, hint) = (
                    std::mem::take(&mut self.nis_prompt),
                    std::mem::take(&mut self.nis_title),
                    std::mem::take(&mut self.unknown),
                    std::mem::take(&mut self.hint),
                );
                let eventtimer = std::mem::take(&mut self.eventtimer);
                let bound_at = std::mem::take(&mut self.bound_at);
                let trick_lent = std::mem::take(&mut self.trick_lent);
                *self = HudProvider {
                    finish,
                    meters,
                    boost,
                    dynlb,
                    nis_prompt,
                    nis_title,
                    eventtimer,
                    unknown,
                    hint,
                    bound_at,
                    trick_lent,
                    ..Default::default()
                };
            }
            "finishmessage" => self.finish = Default::default(),
            "hudmeters" => self.meters = Default::default(),
            "boostnotification" => self.boost = Default::default(),
            "dynamicleaderboard" => self.dynlb = Default::default(),
            "nisprompt" => self.nis_prompt = Default::default(),
            "nistitle" => self.nis_title = Default::default(),
            "eventtimer" => self.eventtimer = Default::default(),
            _ => return false,
        }
        true
    }

    fn own_bindings(&self) -> Vec<&'static str> {
        let mut v = vec!["db_hud_frame", "db_hud_frame_active"];
        v.extend(self.time_panel.bindings());
        v.extend(self.ghosts.bindings());
        v.extend(self.tombstones.bindings());
        v.extend(self.scoring.bindings());
        v.extend(self.trick.bindings());
        v.extend(self.le_leaderboard.bindings());
        v.extend(self.rewind.bindings());
        v
    }

    // PORT(choice): a component whose view a stop took away starts over for the view that comes back, keeping what the
    // game is owed (the hint's input lock and its record, a pending `*_disable` nav event, the score animation's end, the
    // NIS title's time); the console never reloads a view under a provider that stays, and its unbinds (e.g. the time
    // panel's 0x82630F70) clear only the binding, not what was drawn.
    pub fn view_gone(&mut self, container: Option<&str>) {
        let gone: Vec<String> = self
            .bound_at
            .iter()
            .filter(|(_, clip)| container.is_none_or(|c| super::stops::under(&clip.path, c)))
            .map(|(n, _)| n.clone())
            .collect();
        if gone.is_empty() {
            return;
        }
        self.bound_at.retain(|(n, _)| !gone.contains(n));
        let any = |names: &[&str]| names.iter().any(|n| gone.iter().any(|g| g == n));
        if any(&["db_hud_frame", "db_hud_frame_active"]) {
            (self.frame, self.frame_active, self.frame_started) = (None, None, false);
        }
        let parts: [&mut dyn Component; 14] = [
            &mut self.time_panel,
            &mut self.ghosts,
            &mut self.tombstones,
            &mut self.scoring,
            &mut self.trick,
            &mut self.le_leaderboard,
            &mut self.rewind,
            &mut self.finish,
            &mut self.meters,
            &mut self.boost,
            &mut self.dynlb,
            &mut self.nis_prompt,
            &mut self.nis_title,
            &mut self.eventtimer,
        ];
        for c in parts {
            if any(c.bindings()) {
                c.view_gone();
            }
        }
        if any(&hint::HintPanel::BINDINGS) {
            self.hint.view_gone();
        }
    }

    pub fn binding_names(&self) -> Vec<&'static str> {
        let mut v = vec!["db_hud_frame", "db_hud_frame_active"];
        v.extend(self.time_panel.bindings());
        v.extend(self.ghosts.bindings());
        v.extend(self.tombstones.bindings());
        v.extend(self.scoring.bindings());
        v.extend(self.trick.bindings());
        v.extend(self.le_leaderboard.bindings());
        v.extend(self.rewind.bindings());
        v.extend(self.finish.bindings());
        v.extend(self.meters.bindings());
        v.extend(self.boost.bindings());
        v.extend(self.dynlb.bindings());
        v.extend(self.nis_prompt.bindings());
        v.extend(self.nis_title.bindings());
        v.extend(self.eventtimer.bindings());
        v.extend(hint::HintPanel::BINDINGS);
        v
    }

    pub fn bind(&mut self, cx: &mut Ctx, env: &mut HudEnv, name: &str, clip: Clip) -> bool {
        let kept = clip.clone();
        if !self.bind_component(cx, env, name, clip) {
            return false;
        }
        match self.bound_at.iter_mut().find(|(n, _)| n == name) {
            Some((_, c)) => *c = kept,
            None => self.bound_at.push((name.to_string(), kept)),
        }
        true
    }

    fn bind_component(&mut self, cx: &mut Ctx, env: &mut HudEnv, name: &str, clip: Clip) -> bool {
        match name {
            "db_hud_frame" => self.frame = Some(clip),
            "db_hud_frame_active" => self.frame_active = Some(clip),
            n if self.time_panel.bindings().contains(&n) => self.time_panel.bind(cx, env, n, clip),
            n if self.ghosts.bindings().contains(&n) => self.ghosts.bind(cx, env, n, clip),
            n if self.tombstones.bindings().contains(&n) => self.tombstones.bind(cx, env, n, clip),
            n if self.scoring.bindings().contains(&n) => self.scoring.bind(cx, env, n, clip),
            n if self.trick.bindings().contains(&n) => self.trick.bind(cx, env, n, clip),
            n if self.le_leaderboard.bindings().contains(&n) => self.le_leaderboard.bind(cx, env, n, clip),
            n if self.rewind.bindings().contains(&n) => self.rewind.bind(cx, env, n, clip),
            n if self.finish.bindings().contains(&n) => self.finish.bind(cx, env, n, clip),
            n if self.meters.bindings().contains(&n) => self.meters.bind(cx, env, n, clip),
            n if self.boost.bindings().contains(&n) => self.boost.bind(cx, env, n, clip),
            n if self.dynlb.bindings().contains(&n) => self.dynlb.bind(cx, env, n, clip),
            n if self.nis_prompt.bindings().contains(&n) => self.nis_prompt.bind(cx, env, n, clip),
            n if self.nis_title.bindings().contains(&n) => self.nis_title.bind(cx, env, n, clip),
            n if self.eventtimer.bindings().contains(&n) => self.eventtimer.bind(cx, env, n, clip),
            n if hint::HintPanel::BINDINGS.contains(&n) => self.hint.bind(n, clip),
            n => {
                self.unknown.push(n.to_string());
                return false;
            }
        }
        true
    }

    pub fn unbind(&mut self, name: &str) {
        self.bound_at.retain(|(n, _)| n != name);
        match name {
            "db_hud_frame" => self.frame = None,
            "db_hud_frame_active" => self.frame_active = None,
            n if self.time_panel.bindings().contains(&n) => self.time_panel.unbind(n),
            n if self.ghosts.bindings().contains(&n) => self.ghosts.unbind(n),
            n if self.tombstones.bindings().contains(&n) => self.tombstones.unbind(n),
            n if self.scoring.bindings().contains(&n) => self.scoring.unbind(n),
            n if self.trick.bindings().contains(&n) => self.trick.unbind(n),
            n if self.le_leaderboard.bindings().contains(&n) => self.le_leaderboard.unbind(n),
            n if self.rewind.bindings().contains(&n) => self.rewind.unbind(n),
            n if self.finish.bindings().contains(&n) => self.finish.unbind(n),
            n if self.meters.bindings().contains(&n) => self.meters.unbind(n),
            n if self.boost.bindings().contains(&n) => self.boost.unbind(n),
            n if self.dynlb.bindings().contains(&n) => self.dynlb.unbind(n),
            n if self.nis_prompt.bindings().contains(&n) => self.nis_prompt.unbind(n),
            n if self.nis_title.bindings().contains(&n) => self.nis_title.unbind(n),
            n if self.eventtimer.bindings().contains(&n) => self.eventtimer.unbind(n),
            n if hint::HintPanel::BINDINGS.contains(&n) => self.hint.unbind(n),
            _ => {}
        }
    }

    pub fn update(&mut self, cx: &mut Ctx, env: &mut HudEnv, dt: f64) {
        self.update_frame(cx, env);
        let v = &*env.values;
        let started = v.bool(id::RACE_STARTED);
        let toggles: [(bool, u16, &str); 5] = [
            (started && v.bool(id::METERS_ACTIVE), id::METERS_ACTIVE, "hudmeters_enable"),
            (!started && v.bool(0x112), 0x112, "nisprompt_enable"),
            (!started && v.bool(0x116), 0x116, "nistitle_enable"),
            (
                started && v.bool(id::DYNAMIC_LEADERBOARD_ENABLED),
                id::DYNAMIC_LEADERBOARD_ENABLED,
                "dynamicleaderboard_enable",
            ),
            (v.bool(id::FINISH_MESSAGE_ACTIVE), id::FINISH_MESSAGE_ACTIVE, "finishmessage_enable"),
        ];
        for (k, (fire, flag, event)) in toggles.into_iter().enumerate() {
            if !self.sent[k] {
                if fire {
                    env.nav_events.push(event.to_string());
                    self.sent[k] = true;
                }
            } else if !v.bool(flag) {
                self.sent[k] = false;
            }
        }
        self.ended_while_paused(env.values);
        for m in std::mem::take(&mut self.messages) {
            match m {
                HudMessage::BanksFlushed { captured, duplicate } => {
                    self.trick.banks_flushed(cx, env, captured, duplicate)
                }
                HudMessage::ScoreComboEnded(e) => self.trick.combo_ended(cx, env, e, &mut self.scoring),
            }
        }
        self.time_panel.update(cx, env, dt);
        self.ghosts.update(cx, env, dt);
        self.tombstones.update(cx, env, dt);
        self.scoring.update(cx, env, dt);
        self.trick.update(cx, env, dt);
        self.le_leaderboard.update(cx, env, dt);
        self.rewind.update(cx, env, dt);
        self.finish.update(cx, env, dt);
        self.meters.update(cx, env, dt);
        self.boost.update(cx, env, dt);
        self.dynlb.update(cx, env, dt);
        self.nis_prompt.update(cx, env, dt);
        self.nis_title.update(cx, env, dt);
        self.eventtimer.update(cx, env, dt);
    }

    fn ended_while_paused(&mut self, values: &mut UiValues) {
        if !values.bool(ENDED_WHILE_PAUSED) {
            return;
        }
        if values.bool(id::IS_ENABLED)
            || (!values.bool(id::NIS_PROMPT_POPUP_IS_ACTIVE) && values.bool(id::NIS_PROMPT_ACTIVE))
        {
            values.set_bool(ENDED_WHILE_PAUSED, false);
            self.screen_requests.push(LIVEEVENT_RESULTS_SCREEN);
        }
    }

    fn update_frame(&mut self, cx: &mut Ctx, env: &mut HudEnv) {
        let (Some(frame), Some(_)) = (self.frame.as_mut(), self.frame_active.as_ref()) else { return };
        let started = env.values.bool(id::RACE_STARTED);
        if started == self.frame_started {
            return;
        }
        self.frame_started = started;
        let method = match (started, self.frame_animated) {
            (true, false) => {
                self.frame_animated = true;
                "AnimateIn"
            }
            (true, true) => "GoToIdleState",
            (false, _) => "GoToInitialState",
        };
        frame.invoke(cx, method, &[]);
    }
}

pub fn elements_off(values: &mut UiValues) {
    for i in [
        id::RACE_STARTED,
        id::DESCENT_ACTIVE,
        id::SPEED_ACTIVE,
        id::TIME_ACTIVE,
        id::SCORE_ACTIVE,
        id::TRICK_INDICATOR_ACTIVE,
        id::COMBO_INDICATOR_ACTIVE,
        id::RANK_IS_ACTIVE,
        id::LEADER_IS_ACTIVE,
        id::LEADERBOARD_IS_ACTIVE,
        id::DYNAMIC_LEADERBOARD_ENABLED,
        id::METERS_ACTIVE,
        id::TUTORIAL_HUD_IS_ENABLED,
        id::IS_ENABLED,
        id::WINGSUIT_ACTIVE,
    ] {
        values.set_bool(i, false);
    }
}

pub fn set_hud_shown(
    values: &mut UiValues,
    show: bool,
    nis_active: bool,
    drop_key: u32,
    free_ride: bool,
    live: Live,
    game_mode: Option<i64>,
) {
    if !show {
        elements_off(values);
        return;
    }
    if nis_active {
        elements_off(values);
    } else {
        show_drop_elements(values, drop_key, free_ride, live);
    }
    if game_mode == Some(3) && values.bool(LEADERBOARD_ENABLED) {
        values.set_bool(id::LEADERBOARD_IS_ACTIVE, true);
    }
}

pub fn level_start(values: &mut UiValues, nis_active: bool) {
    values.set_bool(id::NIS_IS_ACTIVE, nis_active);
    values.set_bool(id::EXPLORE_LEADERBOARD_IS_ACTIVE, false);
    values.set(id::LEADERBOARD, UiValue::Rows(Vec::new()));
    values.set_bool(id::PAUSE_MENU_DISABLE, false);
}

pub fn show_drop_elements(values: &mut UiValues, drop_key: u32, free_ride: bool, live: Live) {
    values.set_bool(id::RACE_STARTED, true);
    values.set_bool(id::METERS_ACTIVE, true);
    if free_ride {
        return;
    }
    for (i, b) in [
        (id::IS_ENABLED, true),
        (id::DESCENT_ACTIVE, false),
        (id::SPEED_ACTIVE, false),
        (id::TIME_ACTIVE, false),
        (id::SCORE_ACTIVE, false),
        (id::TRICK_INDICATOR_ACTIVE, false),
        (id::COMBO_INDICATOR_ACTIVE, false),
        (id::SCORE_TIMER_ACTIVE, false),
        (id::DYNAMIC_LEADERBOARD_ENABLED, true),
    ] {
        values.set_bool(i, b);
    }
    match live {
        Live::Flags(flags) => return live_drop_elements(values, flags),
        // PORT(choice): a word the image never wrote switches no element: the common writes stand. The console tested
        // the bits of what it read there. For a `UI_EventType` above 8 that is the record's +0x4C, which 0x8249FE00
        // does not store (`bgt` at 0x824A00F8) and copies from its frame word r1+0x120 (0x824A305C…0x824A3064). For a
        // drop without a record it is memory past the database: the object is 0x6C bytes (allocated at 0x823F56C0;
        // 0x8249FCC8 fills +0x00…+0x68), the misses in +0x3C, +0x20 and +0x04 (by the key at 0x838C6E84, which no
        // instruction writes: 0) leave 0x8249FAE0's last find on a map at db+0xA8 (its root read at db+0xB4) and
        // 0x8249FB80's on one at db+0x11C (root db+0x128), so the word is heap memory: db+0x18C when both roots read 0.
        // Only a save's tuner vault reaches either: no drop of the disc, its DLC packages or EA's tuner names a range's
        // key as its peak, the service's live events are of the kinds 2, 4 and 6 (`ScoreId` 0…2), and a package's
        // drop on a range's key has its record and a type of 0…7 (`drop_db::live`).
        Live::Undetermined => return,
        Live::No => {}
    }
    match drop_key {
        0xC145_699A => {
            for (i, b) in [
                (id::DESCENT_ACTIVE, false),
                (id::SPEED_ACTIVE, false),
                (id::SCORE_ACTIVE, true),
                (id::TRICK_INDICATOR_ACTIVE, true),
                (id::COMBO_INDICATOR_ACTIVE, true),
                (id::SCORE_TIMER_ACTIVE, true),
                (id::TIME_ACTIVE, false),
                (id::DYNAMIC_LEADERBOARD_ENABLED, true),
                (id::TUTORIAL_HUD_IS_ENABLED, true),
            ] {
                values.set_bool(i, b);
            }
        }
        0xE389_832F => {}
        _ => {
            for i in [
                id::DESCENT_ACTIVE,
                id::SPEED_ACTIVE,
                id::SCORE_ACTIVE,
                id::TRICK_INDICATOR_ACTIVE,
                id::COMBO_INDICATOR_ACTIVE,
                id::SCORE_TIMER_ACTIVE,
                id::TIME_ACTIVE,
                id::DYNAMIC_LEADERBOARD_ENABLED,
            ] {
                values.set_bool(i, true);
            }
        }
    }
}

fn live_drop_elements(values: &mut UiValues, flags: u32) {
    for (bit, ids) in [
        (0x1, &[id::DESCENT_ACTIVE][..]),
        (0x4, &[id::SPEED_ACTIVE]),
        (0x8, &[id::SCORE_ACTIVE]),
        (0x10, &[id::TRICK_INDICATOR_ACTIVE, id::COMBO_INDICATOR_ACTIVE]),
        (0x20, &[id::SCORE_TIMER_ACTIVE]),
        (0x40, &[id::TIME_ACTIVE]),
        (0x2, &[id::DYNAMIC_LEADERBOARD_ENABLED]),
    ] {
        if flags & bit != 0 {
            for &i in ids {
                values.set_bool(i, true);
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn with_hud(names: &[&str], f: impl FnOnce(&mut Ctx, &mut HudEnv)) {
    use crate::display::tests::{empty_lib, movie, po};
    let mut lib = empty_lib();
    let places = (1u16..)
        .zip(names)
        .map(|(depth, n)| {
            let mut p = po(depth, Some(10), false, 0);
            p.name = Some((*n).into());
            crate::library::FrameTag::Place(std::sync::Arc::new(p))
        })
        .collect();
    let m = movie(&mut lib, vec![places]);
    let mut player = crate::display::Player::new();
    let mut vm = crate::avm1::Vm::new();
    vm.load_level(&mut lib, &mut player, m, 0);
    let mut cx = vm.ctx(&mut lib, &mut player);
    let mut values = UiValues::new();
    let mut loc = Localization::empty(super::loc::Language::English);
    let (mut sounds, mut nav_events) = (Vec::new(), Vec::new());
    let mut env = HudEnv {
        values: &mut values,
        loc: &mut loc,
        event_type: 0,
        sounds: &mut sounds,
        nav_events: &mut nav_events,
        gear: [false; 15],
        icons: Default::default(),
        posts: &mut NoHandlers,
    };
    f(&mut cx, &mut env);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hud_shown_under_an_nis_has_no_element() {
        let mut v = UiValues::new();
        show_drop_elements(&mut v, 0x1234_5678, false, Live::No);
        assert!(v.bool(id::TIME_ACTIVE) && v.bool(id::SCORE_ACTIVE) && v.bool(id::RACE_STARTED));
        set_hud_shown(&mut v, true, true, 0x1234_5678, false, Live::No, None);
        for i in [id::RACE_STARTED, id::TIME_ACTIVE, id::SCORE_ACTIVE, id::METERS_ACTIVE, id::IS_ENABLED] {
            assert!(!v.bool(i), "{i:#x} stays off under the NIS");
        }
        set_hud_shown(&mut v, true, false, 0x1234_5678, false, Live::No, None);
        assert!(v.bool(id::TIME_ACTIVE) && v.bool(id::SPEED_ACTIVE) && v.bool(id::DESCENT_ACTIVE));
        set_hud_shown(&mut v, false, false, 0x1234_5678, false, Live::No, None);
        assert!(!v.bool(id::TIME_ACTIVE) && !v.bool(id::IS_ENABLED));
    }

    #[test]
    fn a_live_event_hud_switches_its_leaderboard_on() {
        let mut v = UiValues::new();
        set_hud_shown(&mut v, true, false, 0x1234_5678, false, Live::No, Some(3));
        assert!(!v.bool(id::LEADERBOARD_IS_ACTIVE), "UI 0x16C false");
        v.set_bool(LEADERBOARD_ENABLED, true);
        for mode in [None, Some(0), Some(2)] {
            set_hud_shown(&mut v, true, false, 0x1234_5678, false, Live::No, mode);
            assert!(!v.bool(id::LEADERBOARD_IS_ACTIVE), "{mode:?}");
        }
        set_hud_shown(&mut v, false, false, 0x1234_5678, false, Live::No, Some(3));
        assert!(!v.bool(id::LEADERBOARD_IS_ACTIVE), "hidden");
        set_hud_shown(&mut v, true, false, 0x1234_5678, false, Live::No, Some(3));
        assert!(v.bool(id::LEADERBOARD_IS_ACTIVE));
        set_hud_shown(&mut v, true, true, 0x1234_5678, false, Live::No, Some(3));
        assert!(v.bool(id::LEADERBOARD_IS_ACTIVE), "under the NIS too, after the elements went off");
    }

    #[test]
    fn an_event_ended_while_paused_asks_for_its_results() {
        let mut h = HudProvider::default();
        let mut v = UiValues::new();
        v.set_bool(ENDED_WHILE_PAUSED, true);
        h.ended_while_paused(&mut v);
        assert!(h.screen_requests.is_empty() && v.bool(ENDED_WHILE_PAUSED), "neither the HUD nor the prompt");
        v.set_bool(id::NIS_PROMPT_ACTIVE, true);
        v.set_bool(id::NIS_PROMPT_POPUP_IS_ACTIVE, true);
        h.ended_while_paused(&mut v);
        assert!(h.screen_requests.is_empty(), "a popup over the prompt");
        v.set_bool(id::NIS_PROMPT_POPUP_IS_ACTIVE, false);
        h.ended_while_paused(&mut v);
        assert_eq!(h.screen_requests, [LIVEEVENT_RESULTS_SCREEN]);
        assert!(!v.bool(ENDED_WHILE_PAUSED));
        h.ended_while_paused(&mut v);
        assert_eq!(h.screen_requests.len(), 1, "once per flag");
        v.set_bool(ENDED_WHILE_PAUSED, true);
        v.set_bool(id::NIS_PROMPT_ACTIVE, false);
        v.set_bool(id::NIS_PROMPT_POPUP_IS_ACTIVE, true);
        v.set_bool(id::IS_ENABLED, true);
        h.ended_while_paused(&mut v);
        assert_eq!(h.screen_requests.len(), 2, "the HUD enabled, popup or not");
    }

    #[test]
    fn the_publisher_writes_each_type_as_the_builder_does() {
        const FIELDS: &[DataField] = &[
            DataField { value: 0x179, kind: 2, name: "potRaw", fmt: 0 },
            DataField { value: 0x179, kind: 2, name: "potSize", fmt: 2 },
            DataField { value: 0x60, kind: 1, name: "cash", fmt: 2 },
            DataField { value: 0x61, kind: 4, name: "word", fmt: 2 },
            DataField { value: 0x17C, kind: 11, name: "topFriendsList", fmt: 0 },
            DataField { value: 0x62, kind: 12, name: "beyond", fmt: 0 },
        ];
        const OBJECT: DataObject = DataObject { name: "test", fields: FIELDS, literals: &[], statics: &[] };
        let mut v = UiValues::new();
        let mut loc = Localization::empty(super::super::loc::Language::English);
        v.set_long(0x179, 5_000_000_000);
        v.set_int(0x60, 1234);
        v.set_str(0x61, "TXT_DOLLAR");
        let friend = FriendRow { name: "rival".into(), score: "12".into(), bracket: 1, ..FriendRow::default() };
        v.set(0x17C, UiValue::Friends(vec![friend.clone()]));
        let Plain::Record(fields) = OBJECT.plain(&v, &mut loc) else { panic!("a record") };
        let names: Vec<&str> = fields.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, ["potSize", "cash", "word", "topFriendsList"]);
        assert_eq!(fields[0].1, Plain::str("TXT_DOLLAR5.0 TXT_CURRENCY_BILLIONS"));
        assert_eq!(fields[1].1, Plain::str("TXT_DOLLAR1,234"));
        assert_eq!(fields[2].1, Plain::str(""));
        assert_eq!(fields[3].1, Plain::List(vec![friend.plain()]));
    }

    #[test]
    fn formats_2_and_5_of_a_word_take_the_words_routines() {
        const FIELDS: &[DataField] = &[
            DataField { value: 0x60, kind: 1, name: "cash", fmt: 2 },
            DataField { value: 0x179, kind: 2, name: "pot", fmt: 2 },
            DataField { value: 0x60, kind: 1, name: "grouped", fmt: 5 },
            DataField { value: 0x61, kind: 1, name: "small", fmt: 5 },
        ];
        const OBJECT: DataObject = DataObject { name: "test", fields: FIELDS, literals: &[], statics: &[] };
        let mut v = UiValues::new();
        let mut loc = Localization::empty(super::super::loc::Language::English);
        v.set_int(0x60, i32::MIN);
        v.set_long(0x179, i64::from(i32::MIN));
        v.set_int(0x61, -1_234_567);
        let Plain::Record(fields) = OBJECT.plain(&v, &mut loc) else { panic!("a record") };
        let texts: Vec<Plain> = fields.into_iter().map(|(_, p)| p).collect();
        assert_eq!(
            texts,
            [
                Plain::str("TXT_DOLLAR--2,147,483,648"),
                Plain::str("TXT_DOLLAR-2.1 TXT_CURRENCY_BILLIONS"),
                Plain::str("--2,147,483,648"),
                Plain::str("-1,234,567"),
            ]
        );
    }

    #[test]
    fn a_new_level_sets_the_nis_flag_for_the_hud_state() {
        let mut v = UiValues::new();
        level_start(&mut v, true);
        assert!(v.bool(id::NIS_IS_ACTIVE));
        level_start(&mut v, false);
        assert!(!v.bool(id::NIS_IS_ACTIVE), "a level starting outside its NIS: the start state's value");
        level_start(&mut v, true);
        set_hud_shown(&mut v, true, true, 0x1234_5678, false, Live::No, None);
        assert!(!v.bool(id::METERS_ACTIVE) && !v.bool(id::WINGSUIT_ACTIVE));
    }

    #[test]
    fn a_new_level_drops_the_last_events_leaderboard() {
        use crate::game::leaderboard::{RaceEntrant, TrickBot, TrickStandings};
        use crate::game::loc::{Language, Localization};
        use ssx_physics::event::EventType;
        let mut v = UiValues::new();
        let mut loc = Localization::empty(Language::English);
        let player = RaceEntrant { name: "elise".into(), ..Default::default() };
        let griff = TrickBot { name: "griff".into(), live: 1_210_877.0, recorded: 1_210_877, ..Default::default() };
        let mut trick = TrickStandings::default();
        let bots = [griff];
        let f = crate::game::leaderboard::TrickFrame {
            event_type: EventType::TrickBots,
            player: &player,
            points: 19_667_448.0,
            progress: 1.0,
            world_tour: true,
            bots: &bots,
        };
        trick.update(&mut v, &mut loc, f);
        assert_eq!(v.rows(id::LEADERBOARD).len(), 2);
        assert!(v.bool(id::EXPLORE_LEADERBOARD_IS_ACTIVE));
        v.set_bool(id::PAUSE_MENU_DISABLE, true);
        level_start(&mut v, true);
        show_drop_elements(&mut v, 0x1234_5678, false, Live::No);
        assert!(v.bool(id::DYNAMIC_LEADERBOARD_ENABLED));
        assert!(v.rows(id::LEADERBOARD).is_empty(), "the trick event's standings stay off the next drop");
        assert!(!v.bool(id::EXPLORE_LEADERBOARD_IS_ACTIVE), "0x824C9DB0 writes 0xEC false");
        assert!(!v.bool(id::PAUSE_MENU_DISABLE), "0x824C9DB0 writes 0x1BB false");
    }

    #[test]
    fn a_free_ride_writes_only_race_started_and_the_meters() {
        let elements = [
            id::IS_ENABLED,
            id::DESCENT_ACTIVE,
            id::SPEED_ACTIVE,
            id::SCORE_ACTIVE,
            id::TRICK_INDICATOR_ACTIVE,
            id::COMBO_INDICATOR_ACTIVE,
            id::SCORE_TIMER_ACTIVE,
            id::TIME_ACTIVE,
            id::DYNAMIC_LEADERBOARD_ENABLED,
        ];
        let mut v = UiValues::new();
        show_drop_elements(&mut v, 0x1234_5678, true, Live::No);
        assert!(v.bool(id::RACE_STARTED) && v.bool(id::METERS_ACTIVE));
        for i in elements {
            assert!(v.get(i).is_none(), "{i:#x} not written in a free ride");
        }
        let mut v = UiValues::new();
        set_hud_shown(&mut v, true, true, 0x1234_5678, true, Live::No, None);
        set_hud_shown(&mut v, true, false, 0x1234_5678, true, Live::No, None);
        assert!(v.bool(id::METERS_ACTIVE) && !v.bool(id::TIME_ACTIVE) && !v.bool(id::SCORE_ACTIVE));
    }

    #[test]
    fn the_first_drops_elements() {
        let mut v = UiValues::new();
        show_drop_elements(&mut v, 0xC145_699A, false, Live::No);
        assert!(v.bool(id::SCORE_ACTIVE) && v.bool(id::TUTORIAL_HUD_IS_ENABLED));
        assert!(!v.bool(id::TIME_ACTIVE) && !v.bool(id::SPEED_ACTIVE) && !v.bool(id::DESCENT_ACTIVE));
        let mut v = UiValues::new();
        show_drop_elements(&mut v, 0xE389_832F, false, Live::No);
        assert!(v.bool(id::RACE_STARTED) && v.bool(id::METERS_ACTIVE));
        assert!(!v.bool(id::SCORE_ACTIVE) && !v.bool(id::TIME_ACTIVE));
    }

    const DROP_ELEMENTS: [u16; 8] = [
        id::DESCENT_ACTIVE,
        id::SPEED_ACTIVE,
        id::SCORE_ACTIVE,
        id::TRICK_INDICATOR_ACTIVE,
        id::COMBO_INDICATOR_ACTIVE,
        id::SCORE_TIMER_ACTIVE,
        id::TIME_ACTIVE,
        id::DYNAMIC_LEADERBOARD_ENABLED,
    ];

    fn on_after(key: u32, live: Live) -> Vec<u16> {
        let mut v = UiValues::new();
        show_drop_elements(&mut v, key, false, live);
        assert!(v.bool(id::RACE_STARTED) && v.bool(id::METERS_ACTIVE) && v.bool(id::IS_ENABLED));
        DROP_ELEMENTS.into_iter().filter(|&i| v.bool(i)).collect()
    }

    #[test]
    fn a_live_drop_shows_the_elements_of_its_record_bits() {
        use id::*;
        let only = |bit: u32| on_after(0x1234_5678, Live::Flags(bit));
        assert_eq!(only(0x1), [DESCENT_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]);
        assert_eq!(only(0x4), [SPEED_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]);
        assert_eq!(only(0x8), [SCORE_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]);
        assert_eq!(only(0x10), [TRICK_INDICATOR_ACTIVE, COMBO_INDICATOR_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]);
        assert_eq!(only(0x20), [SCORE_TIMER_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]);
        assert_eq!(only(0x40), [TIME_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]);
        for bit in [0x0, 0x2, 0x80, 0xFFFF_FF00] {
            assert_eq!(only(bit), [DYNAMIC_LEADERBOARD_ENABLED], "{bit:#x}");
        }
        assert_eq!(on_after(0x1234_5678, Live::Flags(0x7F)), DROP_ELEMENTS);
        assert_eq!(
            only(0xFD),
            [
                DESCENT_ACTIVE,
                SPEED_ACTIVE,
                SCORE_ACTIVE,
                TRICK_INDICATOR_ACTIVE,
                COMBO_INDICATOR_ACTIVE,
                SCORE_TIMER_ACTIVE,
                TIME_ACTIVE,
                DYNAMIC_LEADERBOARD_ENABLED
            ]
        );
        assert_eq!(
            only(0x98),
            [SCORE_ACTIVE, TRICK_INDICATOR_ACTIVE, COMBO_INDICATOR_ACTIVE, DYNAMIC_LEADERBOARD_ENABLED]
        );
        let mut v = UiValues::new();
        show_drop_elements(&mut v, 0xC145_699A, false, Live::Flags(0x8));
        assert!(v.get(id::TUTORIAL_HUD_IS_ENABLED).is_none(), "the key's cases are the false branch's");
    }

    /// A word the image never wrote switches no element (the `PORT(choice)` in `show_drop_elements`): the common
    /// writes alone; a free ride stops before the test (TU2 0x823976a4).
    #[test]
    fn an_undetermined_word_leaves_the_common_writes() {
        assert_eq!(on_after(0x1234_5678, Live::Undetermined), [id::DYNAMIC_LEADERBOARD_ENABLED]);
        let mut v = UiValues::new();
        show_drop_elements(&mut v, 0x1234_5678, true, Live::Flags(0x7F));
        assert!(v.get(id::TIME_ACTIVE).is_none() && v.get(id::IS_ENABLED).is_none());
    }

    #[test]
    fn the_hint_view_takes_the_screens_input_while_it_shows_modal() {
        with_hud(&["view", "panel"], |cx, env| {
            let mut hint = hint::HintPanel::construct(env);
            let dt = 1.0 / 30.0;
            hint.update(cx, env, dt, None);
            assert!(!hint.takes_input(), "no view bound");
            let mut view = Clip::resolve(cx, "_level0.view").expect("the placed view");
            let mut panel = Clip::resolve(cx, "_level0.panel").expect("the placed panel");
            hint.bind("db_hud_hint_container", view.clone());
            hint.bind("db_hud_hint_panel", panel.clone());
            let mut step = |hint: &mut hint::HintPanel, cx: &mut Ctx, env: &mut HudEnv, member: &str, on: bool| {
                panel.set(cx, member, Value::Bool(on));
                hint.update(cx, env, dt, None);
                hint.takes_input()
            };
            assert!(!step(&mut hint, cx, env, "mSuspendInput", false), "a single presentation that suspends nothing");
            assert!(step(&mut hint, cx, env, "mSuspendInput", true), "one that suspends input");
            step(&mut hint, cx, env, "mSuspendInput", false);
            assert!(step(&mut hint, cx, env, "mNoInput", true), "TUTORIALHINT_NoInput");
            step(&mut hint, cx, env, "mNoInput", false);
            assert!(step(&mut hint, cx, env, "mUsingPages", true), "the pages take every input");
            view.set_visible(cx, false);
            hint.update(cx, env, dt, None);
            assert!(!hint.takes_input(), "the view hidden (its OnOutroDone)");
            view.set_visible(cx, true);
            hint.update(cx, env, dt, None);
            assert!(hint.takes_input());
            hint.unbind("db_hud_hint_container");
            assert!(!hint.takes_input(), "the view gone");
        });
    }

    #[test]
    fn a_hint_in_a_view_gone_keeps_its_lock_and_gives_it_back_once() {
        use crate::game::fe::hint::{HINT_ID, INPUT_LOCK_COUNT, Page, Record, Records};
        with_hud(&["hint"], |cx, env| {
            let (single, paged) = (0x1111_u32, 0x2222_u32);
            let record = |key, screen_type| Record {
                key,
                pages: vec![Page { screen_type, ..Default::default() }],
                suspend_input: true,
                seconds: 2.0,
                ..Default::default()
            };
            let records = Records([(single, record(single, 0)), (paged, record(paged, 1))].into());
            let mut hud = HudProvider::default();
            env.values.set_int(INPUT_LOCK_COUNT, 1);
            hud.hint = hint::HintPanel::construct(env);
            let bind = |hud: &mut HudProvider, cx: &mut Ctx, env: &mut HudEnv| {
                let clip = Clip::resolve(cx, "_level0.hint").expect("the placed instance");
                assert!(hud.bind(cx, env, "db_hud_hint_panel", clip));
            };
            let dt = 1.0 / 30.0;
            bind(&mut hud, cx, env);
            env.values.set_int(HINT_ID, single as i32);
            for _ in 0..30 {
                hud.hint.update(cx, env, dt, Some(&records));
            }
            assert_eq!(env.values.int(INPUT_LOCK_COUNT), 2, "the record takes the lock");
            assert_eq!(env.values.int(HINT_ID), 0);
            hud.view_gone(Some("_level0.elsewhere"));
            hud.hint.update(cx, env, dt, Some(&records));
            assert!(!hud.hint.outro);
            hud.view_gone(Some("_level0"));
            hud.hint.update(cx, env, dt, Some(&records));
            bind(&mut hud, cx, env);
            for _ in 0..20 {
                hud.hint.update(cx, env, dt, Some(&records));
            }
            assert_eq!(env.values.int(INPUT_LOCK_COUNT), 2, "presented again, the lock not taken twice");
            assert!(!hud.hint.outro, "1.7 s of its 2: on show");
            for _ in 0..12 {
                hud.hint.update(cx, env, dt, Some(&records));
            }
            assert!(hud.hint.outro, "its time ran on from where it was, not from the start");
            env.values.set_int(HINT_ID, paged as i32);
            hud.hint.update(cx, env, dt, Some(&records));
            hud.view_gone(None);
            bind(&mut hud, cx, env);
            hud.hint.update(cx, env, dt, Some(&records));
            let panel_sounds = env.sounds.iter().filter(|&&s| s == hint::PANEL_SOUND).count();
            assert_eq!(panel_sounds, 1, "the panel's sound is not played again");
            assert_eq!(env.values.int(INPUT_LOCK_COUNT), 2);
            hud.hint.destroy(env);
            assert_eq!(env.values.int(INPUT_LOCK_COUNT), 1, "given back once");
            hud.hint.destroy(env);
            assert_eq!(env.values.int(INPUT_LOCK_COUNT), 1, "and only once");
        });
    }
}
