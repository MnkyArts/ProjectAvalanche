use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::Duration;

use ssx_assets::launcher_start::{self, Once, State, Status};

use super::bounded;
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::pause::GameRequest;
use crate::game::fe::{ActionParam, FeEnv, FrontEnd};
use crate::game::loc::Localization;

pub const PROVIDER: &str = "avalauncher";
pub const DP: &str = "dp_ava_launcher";
pub const DP_ROWS: &str = "dp_ava_launcher_rows";
pub const DP_ROWS_INDEX: &str = "dp_ava_launcher_rows_index";
pub const DP_DETAILS: &str = "dp_ava_launcher_details";
pub const OPEN: &str = "go_to_ava_launcher";
pub const CONFIRM: &str = "ava_launcher_confirm";
pub const CONFIRM_YES: &str = "do_ava_launcher_confirm_yes";
pub const CONFIRM_NO: &str = "do_ava_launcher_confirm_no";

const MAX_TEXT: usize = 300;
const MAX_VERSION: usize = 40;
const TOGGLED: i32 = 7;
const REFUSED: i32 = 8;

// PORT(choice): the launcher's check asks its two addresses for a few small files and gives up on them by itself; a
// minute is past that, for a launcher that hangs. The console has no launcher.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Row {
    #[default]
    Skip,
    Updates,
    UpdateNow,
    Open,
}

#[derive(Default)]
pub struct Page {
    pub active: bool,
    pub program: Option<PathBuf>,
    pub status: Option<Status>,
    pub problem: Option<String>,
    row: Row,
    checking: Option<JoinHandle<Status>>,
    confirming: Option<Once>,
}

impl Page {
    fn update(&self) -> Option<&Status> {
        self.status.as_ref().filter(|s| s.state == State::Update && self.checking.is_none())
    }

    pub fn news(&self) -> bool {
        self.update().is_some()
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Skip, Row::Updates];
        rows.extend(self.news().then_some(Row::UpdateNow));
        rows.push(Row::Open);
        rows
    }
}

pub fn check(fe: &mut FrontEnd) {
    let page = &mut fe.ava.launcher;
    if page.checking.is_some() {
        return;
    }
    let Some(program) = page.program.clone().or_else(launcher_start::launcher) else {
        page.status = Some(Status::unknown(""));
        return;
    };
    let asked = std::thread::Builder::new()
        .name("update status".into())
        .spawn(move || launcher_start::status(&program, PATIENCE));
    match asked {
        Ok(answer) => page.checking = Some(answer),
        Err(e) => page.status = Some(Status::unknown(e.to_string())),
    }
    fe.note("launcher: asked whether there is an update");
    show(fe);
}

pub fn update(fe: &mut FrontEnd) {
    let Some(answer) = fe.ava.launcher.checking.take_if(|answer| answer.is_finished()) else { return };
    let status = answer.join().unwrap_or_else(|_| Status::unknown(""));
    fe.note(format!("launcher: {:?} {:?}", status.state, status.version));
    fe.ava.launcher.status = Some(status);
    show(fe);
    fe.publish.push(super::options::DP_MENU.into());
}

fn show(fe: &mut FrontEnd) {
    let page = &mut fe.ava.launcher;
    if !page.rows().contains(&page.row) {
        page.row = Row::Updates;
    }
    if page.active {
        fe.publish.extend([DP.into(), DP_ROWS.into(), DP_ROWS_INDEX.into(), DP_DETAILS.into()]);
    }
}

pub fn activate(fe: &mut FrontEnd) {
    let page = &mut fe.ava.launcher;
    (page.active, page.row, page.problem, page.confirming) = (true, Row::default(), None, None);
    if !page.news() {
        check(fe);
    }
    show(fe);
}

pub fn deactivate(fe: &mut FrontEnd) {
    fe.ava.launcher.active = false;
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    let page = &mut fe.ava.launcher;
    match action {
        "A_AvaLauncherHighlight" if param.number >= 0.0 => {
            if let Some(&row) = page.rows().get(param.number as usize) {
                page.row = row;
                fe.publish.extend([DP.into(), DP_DETAILS.into()]);
            }
        }
        "A_AvaLauncherSelect" => match page.row {
            Row::Skip => switch(fe),
            Row::Updates if page.checking.is_some() => fe.play_sound(REFUSED),
            Row::Updates => {
                page.problem = None;
                check(fe);
            }
            Row::UpdateNow => confirm(fe, env, Once::Update),
            Row::Open => confirm(fe, env, Once::Show),
        },
        "A_AvaLauncherStep" => match page.row {
            Row::Skip => switch(fe),
            _ => fe.play_sound(REFUSED),
        },
        "A_AvaLauncherBack" => env.nav_events.push("ava_options_menu".into()),
        _ => {}
    }
}

fn switch(fe: &mut FrontEnd) {
    let on = !fe.ava.options.settings.skip_launcher;
    fe.ava.options.settings.skip_launcher = on;
    fe.ava.launcher.problem = None;
    fe.note(format!("launcher: skipped at the start: {on}"));
    fe.play_sound(TOGGLED);
    super::options::save(fe, super::options::POPUPS);
    show(fe);
}

pub fn not_saved(fe: &mut FrontEnd, why: Option<String>) {
    let o = &mut fe.ava.options;
    if o.settings.skip_launcher != o.kept.skip_launcher {
        o.settings.skip_launcher = o.kept.skip_launcher;
        fe.ava.launcher.problem = why;
        show(fe);
    }
}

fn confirm(fe: &mut FrontEnd, env: &mut FeEnv, once: Once) {
    let page = &mut fe.ava.launcher;
    page.confirming = Some(once);
    let body = match (once, page.update()) {
        (Once::Update, Some(status)) => {
            let version = version(status, fe.ava.glyphs.as_ref());
            env.loc.format("TXT_AVA_LAUNCHER_CONFIRM_UPDATE", &[&version])
        }
        _ => env.loc.text("TXT_AVA_LAUNCHER_CONFIRM_OPEN"),
    };
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, body);
    env.nav_events.push(CONFIRM.into());
}

pub fn nav_action(fe: &mut FrontEnd, name: &str) {
    let Some(once) = fe.ava.launcher.confirming.take().filter(|_| name == CONFIRM_YES) else { return };
    let app = fe.ava.options.file.as_ref().and_then(|file| file.parent());
    let left = app.ok_or_else(String::new).and_then(|app| launcher_start::ask(app, once).map_err(|e| e.to_string()));
    match left {
        Ok(()) => {
            fe.note(format!("launcher: {once:?} asked of it; the game ends"));
            fe.requests.push(GameRequest::ExitGame);
        }
        Err(why) => {
            fe.note(format!("launcher: ERROR {once:?} could not be asked of it: {why}"));
            fe.ava.launcher.problem = Some(why);
            show(fe);
        }
    }
}

fn version(status: &Status, glyphs: Option<&std::collections::BTreeSet<char>>) -> String {
    bounded(status.version.as_deref().unwrap_or_default(), MAX_VERSION, glyphs)
}

fn arrows(glyphs: Option<&std::collections::BTreeSet<char>>, value: &str) -> String {
    match glyphs.is_some_and(|g| g.contains(&'\u{2039}') && g.contains(&'\u{203A}')) {
        true => format!("\u{2039}  {value}  \u{203A}"),
        false => format!("<  {value}  >"),
    }
}

fn status_key(page: &Page) -> &'static str {
    match page.status.as_ref().filter(|_| page.checking.is_none()).map(|s| s.state) {
        None => "TXT_AVA_LAUNCHER_CHECKING",
        Some(State::Current) => "TXT_AVA_LAUNCHER_CURRENT",
        Some(State::Update) => "TXT_AVA_LAUNCHER_UPDATE",
        Some(State::Unknown) => "TXT_AVA_LAUNCHER_UNKNOWN",
        Some(State::Managed) => "TXT_AVA_LAUNCHER_MANAGED",
    }
}

fn details(fe: &FrontEnd, loc: &mut Localization) -> (String, String) {
    let (page, glyphs) = (&fe.ava.launcher, fe.ava.glyphs.as_ref());
    if let Some(why) = &page.problem {
        let why = bounded(why, MAX_TEXT, glyphs);
        return (loc.text("TXT_AVA_LAUNCHER_PROBLEM"), loc.format("TXT_AVA_LAUNCHER_PROBLEM_HELP", &[&why]));
    }
    match page.row {
        Row::Skip => (loc.text("TXT_AVA_LAUNCHER_SKIP"), loc.text("TXT_AVA_LAUNCHER_SKIP_HELP")),
        Row::Updates => {
            let title = loc.text(status_key(page));
            let Some(status) = page.status.as_ref().filter(|_| page.checking.is_none()) else {
                return (title, loc.text("TXT_AVA_LAUNCHER_CHECKING_HELP"));
            };
            let said = (!status.text.is_empty()).then(|| bounded(&status.text, MAX_TEXT, glyphs));
            (title, said.into_iter().chain([loc.text("TXT_AVA_LAUNCHER_AGAIN")]).collect::<Vec<_>>().join("\n\n"))
        }
        Row::UpdateNow => {
            let version = page.update().map(|status| version(status, glyphs)).unwrap_or_default();
            (loc.text("TXT_AVA_LAUNCHER_NOW"), loc.format("TXT_AVA_LAUNCHER_NOW_HELP", &[&version]))
        }
        Row::Open => (loc.text("TXT_AVA_LAUNCHER_OPEN"), loc.text("TXT_AVA_LAUNCHER_OPEN_HELP")),
    }
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx, loc: &mut Localization, dp: &str) -> Option<Value> {
    let (page, glyphs) = (&fe.ava.launcher, fe.ava.glyphs.as_ref());
    let rows = page.rows();
    match dp {
        DP => {
            let o = Value::Object(cx.new_object());
            let _ = cx.set_member(&o, "title", Value::str(&loc.text("TXT_AVA_LAUNCHER_TITLE")));
            let installed = loc.format("TXT_AVA_LAUNCHER_INSTALLED", &[ssx_core::build::shown()]);
            let _ = cx.set_member(&o, "subtitle", Value::str(&installed));
            let _ = cx.set_member(&o, "bSteps", Value::Bool(page.row == Row::Skip));
            Some(o)
        }
        DP_ROWS_INDEX => Some(Value::Number(rows.iter().position(|row| *row == page.row).unwrap_or(0) as f64)),
        DP_ROWS => {
            let mut out = Vec::new();
            for (k, row) in rows.into_iter().enumerate() {
                let (label, value) = match row {
                    Row::Skip => {
                        let on = if fe.ava.options.settings.skip_launcher { "TXT_ON" } else { "TXT_OFF" };
                        ("TXT_AVA_LAUNCHER_SKIP", arrows(glyphs, &loc.text(on)))
                    }
                    Row::Updates => ("TXT_AVA_LAUNCHER_UPDATES", loc.text(status_key(page))),
                    Row::UpdateNow => {
                        let version = page.update().map(|status| version(status, glyphs));
                        ("TXT_AVA_LAUNCHER_NOW", version.unwrap_or_default())
                    }
                    Row::Open => ("TXT_AVA_LAUNCHER_OPEN", String::new()),
                };
                let o = Value::Object(cx.new_object());
                let _ = cx.set_member(&o, "strLabel", Value::str(&loc.text(label)));
                let _ = cx.set_member(&o, "strValue", Value::str(&value));
                let _ = cx.set_member(&o, "bEnabled", Value::Bool(true));
                let _ = cx.set_member(&o, "bFocusable", Value::Bool(true));
                let _ = cx.set_member(&o, "eventAdvance", Value::str("A_AvaLauncherSelect"));
                let _ = cx.set_member(&o, "eventBack", Value::str("A_AvaLauncherBack"));
                let _ = cx.set_member(&o, "eventHighlight", Value::str("A_AvaLauncherHighlight"));
                let _ = cx.set_member(&o, "eventHighlightParam", Value::Number(k as f64));
                out.push(o);
            }
            Some(Value::Object(cx.new_array(out)))
        }
        DP_DETAILS => {
            let o = Value::Object(cx.new_object());
            let (title, text) = details(fe, loc);
            let _ = cx.set_member(&o, "title", Value::str(&title));
            let _ = cx.set_member(&o, "text", Value::str(&text));
            Some(o)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
