use super::keyboard::{self, Outcome, Requester, TextRequest};
use super::options;
use super::port_settings::DEFAULT_PLAYER_NAME;
use super::settings_writer::Popups;
use crate::game::GameUi;
use crate::game::fe::{FeEnv, FrontEnd};

pub const PROVIDER: &str = "avanameprompt";
pub const TITLE: &str = "TXT_AVA_NAME_PROMPT_TITLE";
pub const NOTE: &str = "TXT_AVA_NAME_PROMPT_NOTE";
pub const REFUSED: &str = "ava_name_refused";
pub const POPUPS: Popups = Popups { broken: "ava_name_settings_broken", newer: "ava_name_settings_newer" };
const RULE_REFUSED: &str = "TXT_AVA_PLAYER_NAME_REFUSED";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Off,
    Due,
    Asking,
    Saving(String),
    Unsaved {
        text: String,
        key: &'static str,
        why: String,
    },
    Refused {
        text: String,
        shown: bool,
    },
    Named(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    Nothing,
    Read,
    Ask(String),
    Save(String),
    Refuse(&'static str, String),
}

#[derive(Clone, Debug, Default)]
pub struct NamePrompt {
    pub stage: Stage,
}

impl NamePrompt {
    pub fn waiting(&self) -> bool {
        matches!(
            self.stage,
            Stage::Due | Stage::Asking | Stage::Saving(_) | Stage::Unsaved { .. } | Stage::Refused { .. }
        )
    }

    pub fn step(&mut self, idle: bool, refusal_up: bool, result: Option<Outcome>) -> Do {
        match &mut self.stage {
            Stage::Due if idle => Do::Read,
            Stage::Asking => match result {
                None => Do::Nothing,
                Some(Outcome::Cancelled) => {
                    self.stage = Stage::Cancelled;
                    Do::Nothing
                }
                Some(Outcome::Done(text)) => match ssx_net_proto::name::player_name(&text) {
                    Ok(name) => {
                        self.stage = Stage::Named(name.clone());
                        Do::Save(name)
                    }
                    Err(e) => {
                        self.stage = Stage::Refused { text, shown: false };
                        Do::Refuse(RULE_REFUSED, e.to_string())
                    }
                },
            },
            Stage::Unsaved { text, key, why } if idle => {
                let (text, key, why) = (std::mem::take(text), *key, std::mem::take(why));
                self.stage = Stage::Refused { text, shown: false };
                Do::Refuse(key, why)
            }
            Stage::Refused { shown, .. } if refusal_up => {
                *shown = true;
                Do::Nothing
            }
            Stage::Refused { text, shown: true } if idle => {
                let text = std::mem::take(text);
                self.stage = Stage::Asking;
                Do::Ask(text)
            }
            _ => Do::Nothing,
        }
    }

    pub fn answered(&mut self, asked: String, result: Result<String, (&'static str, String)>) -> Option<String> {
        if !matches!(self.stage, Stage::Saving(_)) {
            return None;
        }
        match result {
            Ok(name) => {
                self.stage = Stage::Named(name.clone());
                Some(name)
            }
            Err((key, why)) => {
                self.stage = Stage::Unsaved { text: asked, key, why };
                None
            }
        }
    }

    pub fn found(&mut self, stored: Option<String>) -> Do {
        match stored {
            Some(name) => {
                self.stage = Stage::Named(name);
                Do::Nothing
            }
            None => {
                self.stage = Stage::Asking;
                Do::Ask(String::new())
            }
        }
    }
}

pub fn join_name(fe: &FrontEnd) -> String {
    name_for_join(fe.ava.confirmed_name.as_deref(), super::profile::stored_name(fe).as_deref())
}

fn name_for_join(confirmed: Option<&str>, file: Option<&str>) -> String {
    confirmed.or(file).unwrap_or(DEFAULT_PLAYER_NAME).to_string()
}

pub fn confirm(fe: &mut FrontEnd, name: String, saved: &super::profile::Saved) {
    if *saved == super::profile::Saved::Settings {
        fe.ava.options.settings.player_name = Some(name.clone());
    }
    fe.ava.confirmed_name = Some(name);
    fe.ava.profile_name_due = true;
}

pub const USER_GAMERTAG: u16 = 0x22B;

fn run(fe: &mut FrontEnd, env: &mut FeEnv, ready: bool) {
    let k = &fe.ava.keyboard;
    let free = !k.active && k.request.is_none() && fe.popups.stack.is_empty();
    let idle = ready && fe.ava.hub.active && !fe.in_drop && free;
    let refusal_up = fe.popups.stack.iter().any(|p| p == REFUSED);
    let result = (fe.ava.name_prompt.stage == Stage::Asking).then(|| keyboard::take_result(fe, PROVIDER)).flatten();
    let cancelled = result == Some(Outcome::Cancelled);
    let mut todo = fe.ava.name_prompt.step(idle, refusal_up, result);
    if cancelled {
        fe.note("name prompt: cancelled; nothing written, the default name for this start");
    }
    if todo == Do::Read {
        options::reload(fe);
        todo = fe.ava.name_prompt.found(super::profile::stored_name(fe));
        if let Stage::Named(name) = &fe.ava.name_prompt.stage {
            let whose = if fe.ava.profile.id().is_some() { "profile" } else { "settings" };
            fe.note(format!("name prompt: the {whose} name {name:?}; not asked"));
        }
    }
    match todo {
        Do::Nothing | Do::Read => {}
        Do::Ask(initial) => {
            let req = TextRequest {
                requester: Requester::Provider(PROVIDER),
                title: TITLE.into(),
                max_len: ssx_net_proto::name::MAX_PLAYER_NAME_CHARS,
                password: false,
                initial,
                page: keyboard::Page::Letters,
            };
            match keyboard::request_with_note(fe, env, req, NOTE) {
                Ok(()) => fe.note("name prompt: asked"),
                Err(e) => {
                    fe.note(format!("name prompt: ERROR the keyboard: {e}; the default name for this start"));
                    fe.ava.name_prompt.stage = Stage::Cancelled;
                }
            }
        }
        Do::Save(name) => match super::profile::save_name(fe, &name, super::profile::Asker::Prompt) {
            Ok(super::profile::Saved::Asked) => {
                fe.note(format!("name prompt: player name {name:?}: saving to the profile list"));
                fe.ava.name_prompt.stage = Stage::Saving(name);
            }
            Ok(saved) => {
                fe.note(format!("name prompt: player name {name:?} ({saved:?})"));
                let settings = saved == super::profile::Saved::Settings;
                confirm(fe, name, &saved);
                if settings {
                    options::save(fe, POPUPS);
                }
            }
            Err(e) => {
                fe.ava.name_prompt.stage = Stage::Refused { text: name, shown: false };
                let (key, why) = super::profile::refusal(&e);
                refuse(fe, env, key, &why);
            }
        },
        Do::Refuse(key, why) => refuse(fe, env, key, &why),
    }
}

pub fn renamed(fe: &mut FrontEnd, answer: super::profile::Answer) {
    let asked = answer.asked.clone();
    match fe.ava.name_prompt.answered(answer.asked, answer.result) {
        Some(name) => {
            fe.note(format!("name prompt: player name {name:?} saved to the profile list"));
            let saved = super::profile::Saved::Profile(name.clone());
            confirm(fe, name, &saved);
        }
        None => fe.note(format!("name prompt: player name {asked:?} not saved; the refusal once the menu is idle")),
    }
}

fn refuse(fe: &mut FrontEnd, env: &mut FeEnv, key: &str, why: &str) {
    fe.note(format!("name prompt: refused ({key}): {why}"));
    let body = env.loc.format(key, &[why]);
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, super::shown(&body, glyphs.as_ref()));
    env.nav_events.push(REFUSED.into());
}

impl GameUi {
    pub fn arm_name_prompt(&mut self) {
        if self.port.is_none() {
            return;
        }
        if let Some(fe) = self.fe.as_mut()
            && fe.ava.name_prompt.stage == Stage::Off
        {
            fe.ava.name_prompt.stage = Stage::Due;
            fe.note("name prompt: armed");
        }
    }

    pub fn name_prompt_waiting(&self) -> bool {
        self.fe.as_ref().is_some_and(|f| f.ava.name_prompt.waiting())
    }

    pub fn join_name(&self) -> String {
        self.fe.as_ref().map_or_else(|| DEFAULT_PLAYER_NAME.into(), join_name)
    }

    pub(crate) fn name_prompt_step(&mut self, ready: bool) -> bool {
        if self.name_prompt_waiting() {
            self.fe_call(|fe, env| run(fe, env, ready));
        }
        if let Some(fe) = self.fe.as_mut()
            && std::mem::take(&mut fe.ava.profile_name_due)
        {
            let name = join_name(fe);
            fe.note(format!("name prompt: the profile shows {name:?}"));
            // PORT(choice): the profile's shown name follows the player name the moment it is confirmed; written after
            // the seen flags' clearing (0x8256C9A8), so `userdata`'s next update (0x825BA5E8) sees the change and
            // republishes `dp_user_data` (the dock's `username`); the console writes `USER_gamertag` (UI 0x22B) with
            // 0x82393A18 from the dashboard profile's gamertag, at the sign-in and again when that profile's settings
            // change (`XN_SYS_PROFILESETTINGCHANGED`, the FE meta notifier 0x82393B20), the name being the dashboard's.
            self.values.set_str(USER_GAMERTAG, name.clone());
            let controller = i64::from(self.values.int(crate::game::fe::pads::USER_CONTROLLER_ID));
            let picture = crate::game::gamerpic::local(controller, &name, crate::game::gamerpic::LARGE);
            self.values.set_str(crate::game::gamerpic::USER_IMAGEURL, picture);
        }
        self.name_prompt_waiting()
    }
}

#[cfg(test)]
mod tests;
