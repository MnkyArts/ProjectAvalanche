use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::Localization;
use crate::game::values::{PopupButton, UiValue};

pub const SHOW_EVENT: &str = "go_to_saveload_popup";
pub const RESULT_EVENT: &str = "saveload_dialog_result";
pub const BUTTONS: u16 = 0x1BC;
pub const DEFAULT_BUTTON: u16 = 0x1BD;
pub const IMAGE: u16 = 0x1BE;
pub const MESSAGE: u16 = 0x1BF;
pub const TYPE: u16 = 0x1C2;
pub const GAME_TITLE: &str = "GameTitle";
pub const PROFILE_GROUP_NAME: &str = "TXT_PROF_SAVEGROUP_NAME";
pub const GHOSTS_DISPLAY_NAME: &str = "TXT_SSXV_COMMONFILE_DISPLAY";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError {
    Corrupt,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GhostsRead {
    #[default]
    Loaded,
    Missing,
    Corrupt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhostsLoad {
    SignIn,
    Slot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Load,
    SaveNew,
    NoSaving,
    LoadGhosts(GhostsLoad),
    NewGhosts,
    NoOwnGhost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub id: u32,
    pub body: String,
    pub buttons: Vec<String>,
    pub default_button: i32,
}

#[derive(Clone, Debug, Default)]
pub struct SaveLoad {
    pub load_error: Option<LoadError>,
    pub dialog: Option<u32>,
    pub signing_in: Option<i32>,
    pub no_file: bool,
    pub ghosts: GhostsRead,
    pub ghosts_load: Option<GhostsLoad>,
    pub requests: Vec<Request>,
}

pub fn fill(text: &str, args: &[String]) -> String {
    let mut s = text.as_bytes().to_vec();
    let mut from = 0;
    while let Some(i) = s.iter().skip(from).position(|&b| b == b'%').map(|i| i + from) {
        if i + 2 >= s.len() {
            break;
        }
        let n = usize::from(s[i + 1].wrapping_sub(b'0'));
        let mut at = i;
        if n != 0 && n < 9 && n <= args.len() {
            let a = args[n - 1].as_bytes();
            s.splice(i..i + 3, a.iter().copied());
            at = i + a.len();
        }
        from = at + 1;
    }
    String::from_utf8_lossy(&s).into_owned()
}

fn format(loc: &mut Localization, key: &str, args: &[&str], all_keys: bool) -> String {
    let args: Vec<String> = args
        .iter()
        .map(|a| if all_keys || a.eq_ignore_ascii_case(GAME_TITLE) { loc.text(a) } else { a.to_string() })
        .collect();
    fill(&loc.text(key), &args)
}

pub fn corrupt_saving(loc: &mut Localization) -> Dialog {
    let group = loc.text(PROFILE_GROUP_NAME);
    Dialog {
        id: 0x23,
        body: format(loc, "SL_CorruptSaving", &[GAME_TITLE, &group], false),
        buttons: vec![
            format(loc, "SL_RETRY", &[], true),
            format(loc, "SL_CreateANew", &[GAME_TITLE, &group], false),
            format(loc, "SL_ContinueWithoutSaving", &[], true),
        ],
        default_button: 0,
    }
}

// PORT(choice): the file's name is the group's key's text in the language of now; the console shows the display name
// its content package was created with.
pub fn save_failed(loc: &mut Localization, group: crate::game::fe::savemgr::Group) -> Dialog {
    let name = loc.text(match group {
        crate::game::fe::savemgr::Group::Profile => PROFILE_GROUP_NAME,
        crate::game::fe::savemgr::Group::Ghosts => GHOSTS_DISPLAY_NAME,
    });
    Dialog {
        id: 0x29,
        body: format(loc, "SL_SAVE_FAILED", &[&name], false),
        buttons: vec![
            format(loc, "SL_RETRY", &[], true),
            format(loc, "SL_CANCEL", &[], true),
            format(loc, "SL_ContinueWithoutSaving", &[], true),
        ],
        default_button: 0,
    }
}

// PORT(choice): the file's name is the key's text in the language of now; the console shows the display name its
// content package was created with.
pub fn corrupt_ghosts(loc: &mut Localization) -> Dialog {
    let file = loc.text(GHOSTS_DISPLAY_NAME);
    Dialog {
        id: 0xB,
        body: format(loc, "SSXV_FILE_CORRUPT_RECREATE", &[&file], false),
        buttons: vec![format(loc, "SL_RETRY", &[], true), format(loc, "SL_CANCEL", &[], true)],
        default_button: 0,
    }
}

pub fn show(fe: &mut FrontEnd, env: &mut FeEnv, d: Dialog) {
    env.values.set_str(MESSAGE, d.body);
    env.values.set_int(DEFAULT_BUTTON, d.default_button);
    env.values.set_int(TYPE, 1);
    env.values.set_str(IMAGE, "");
    let button = |label: &String| PopupButton { label: label.clone(), event: RESULT_EVENT.into(), event_data: 0 };
    env.values.set(BUTTONS, UiValue::Buttons(d.buttons.iter().take(3).map(button).collect()));
    fe.note(format!("SaveLoad dialog {:#x}: message 0x129DCB5F → A_SaveloadPopup → {SHOW_EVENT}", d.id));
    env.nav_events.push(SHOW_EVENT.into());
    fe.saveload.dialog = Some(d.id);
}

fn save_icon(fe: &mut FrontEnd, env: &mut FeEnv, on: bool) {
    fe.busy.set_saving(env, on);
}

// PORT(choice): the flow starts at its load (state 0) without the autosave notice (the user, 2026-12-19: one press less
// after START at every start of the game; the notice speaks to the console's owner). The console's flow, set up with
// "autosave always on" (the library's flags 5, bit 2 → the device manager's +0x63), opens in 0x83169548 with dialog
// 0xC (the table 0x83167278's case 0xC: `SL_AutoSaveAlwaysOn` "This title uses an autosave feature. … Please do not
// turn off your Xbox 360 console while the autosave icon is displayed." with the one answer `SL_Okay`; the case also
// posts 0x10AD2001 {0, 1}, the busy icon's "Saving" form until the flow's result) in state 0x16, whose any answer goes
// to state 0. The port's saves still show that icon while they write (`savemgr`: `FlowAutoSave`'s own 0x10AD2001).
pub fn lead_profile_load(fe: &mut FrontEnd, env: &mut FeEnv, device: i32) {
    fe.saveload.signing_in = Some(device);
    load(fe, env);
}

fn load(fe: &mut FrontEnd, env: &mut FeEnv) {
    match fe.saveload.load_error {
        None if std::mem::take(&mut fe.saveload.no_file) => {
            fe.note("SaveLoad: no profile file (the find fails, 0x17 → 0x11): a new one saved");
            fe.savemgr.lead_save();
        }
        None => flow_ended(fe, env, true),
        Some(LoadError::Corrupt) => {
            let d = corrupt_saving(env.loc);
            show(fe, env, d);
        }
    }
}

pub fn answer(fe: &mut FrontEnd, env: &mut FeEnv, index: i32) {
    let Some(id) = fe.saveload.dialog.take() else { return };
    fe.note(format!("SaveLoad dialog {id:#x}: answer {index} (message 0x10AD1002)"));
    match (id, index) {
        (0x29, i) => fe.savemgr.answer(i),
        (0x23, 0) => fe.saveload.requests.push(Request::Load),
        (0x23, 1) => {
            fe.saveload.requests.push(Request::SaveNew);
            fe.savemgr.lead_save();
        }
        (0x23, 2) => {
            fe.savemgr.no_saving = true;
            fe.saveload.requests.push(Request::NoSaving);
            flow_ended(fe, env, false);
        }
        (0xB, 0) => {
            let load = fe.saveload.ghosts_load.take().unwrap_or(GhostsLoad::SignIn);
            fe.saveload.requests.push(Request::LoadGhosts(load));
        }
        (0xB, _) => match fe.saveload.ghosts_load.take() {
            Some(GhostsLoad::Slot) => fe.saveload.requests.push(Request::NoOwnGhost),
            _ => sign_in_ghosts_failed(fe),
        },
        _ => flow_ended(fe, env, false),
    }
}

pub fn loaded(fe: &mut FrontEnd, env: &mut FeEnv, error: Option<LoadError>) {
    fe.saveload.load_error = error;
    match error {
        None => {
            crate::game::fe::flow::profile_into_sign_in(fe, env);
            flow_ended(fe, env, true);
        }
        Some(LoadError::Corrupt) => {
            let d = corrupt_saving(env.loc);
            show(fe, env, d);
        }
    }
}

pub fn lead_saved(fe: &mut FrontEnd, env: &mut FeEnv, ok: bool) {
    fe.note(format!("SaveLoad: the load flow's save ended ({})", if ok { "written" } else { "failed" }));
    flow_ended(fe, env, ok);
}

fn flow_ended(fe: &mut FrontEnd, env: &mut FeEnv, ok: bool) {
    save_icon(fe, env, false);
    fe.saveload.load_error = None;
    if fe.saveload.signing_in.is_none() {
        return;
    }
    if ok {
        sign_in_ghosts_load(fe, env);
    } else {
        sign_in_job_done(fe);
    }
}

fn sign_in_ghosts_load(fe: &mut FrontEnd, env: &mut FeEnv) {
    match fe.saveload.ghosts {
        GhostsRead::Loaded => sign_in_job_done(fe),
        GhostsRead::Missing => sign_in_ghosts_failed(fe),
        GhostsRead::Corrupt => {
            fe.saveload.ghosts_load = Some(GhostsLoad::SignIn);
            let d = corrupt_ghosts(env.loc);
            show(fe, env, d);
        }
    }
}

fn sign_in_ghosts_failed(fe: &mut FrontEnd) {
    fe.note("the sign-in's ghosts load failed (0x825081E8): message 0xDDA6AD47, the ghosts group saved");
    fe.messages.push(crate::game::fe::FeMessage::BootFlowLoaded);
    fe.saveload.requests.push(Request::NewGhosts);
    fe.savemgr.request_ghosts(true);
}

pub fn lead_ghosts_saved(fe: &mut FrontEnd) {
    sign_in_job_done(fe);
}

fn sign_in_job_done(fe: &mut FrontEnd) {
    if let Some(device) = fe.saveload.signing_in.take() {
        fe.savemgr.sign_in_lead_done(device);
    }
}

pub fn ghosts_loaded(fe: &mut FrontEnd, env: &mut FeEnv, read: GhostsRead) {
    fe.saveload.ghosts = read;
    fe.saveload.ghosts_load = None;
    sign_in_ghosts_load(fe, env);
}

pub fn own_ghost_damaged(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.saveload.ghosts_load = Some(GhostsLoad::Slot);
    let d = corrupt_ghosts(env.loc);
    show(fe, env, d);
}

#[cfg(test)]
mod tests {
    use super::fill;

    #[test]
    fn the_formatter_fills_numbered_placeholders() {
        let args = ["SSX".to_string(), "Profile".to_string()];
        assert_eq!(fill("Your %1s %2s is corrupt. A new %2s.", &args), "Your SSX Profile is corrupt. A new Profile.");
        assert_eq!(fill("%3s %0s 5%", &args), "%3s %0s 5%");
        assert_eq!(fill("100%1", &args), "100%1");
        assert_eq!(fill("%1d!", &args), "SSX!");
        assert_eq!(fill("%1s%2s %2s", &args), "SSX%2s Profile");
        assert_eq!(fill("%1s", &["%2s".to_string(), "x".to_string()]), "%2s");
    }

    #[test]
    fn the_damaged_ghosts_dialog_names_the_file() {
        let mut loc = crate::game::loc::Localization::empty(crate::game::loc::Language::English);
        let d = super::corrupt_ghosts(&mut loc);
        assert_eq!((d.id, d.default_button), (0xB, 0));
        assert_eq!(d.buttons, vec![loc.text("SL_RETRY"), loc.text("SL_CANCEL")]);
        let file = loc.text(super::GHOSTS_DISPLAY_NAME);
        assert_eq!(d.body, super::fill(&loc.text("SSXV_FILE_CORRUPT_RECREATE"), &[file]));
    }
}
