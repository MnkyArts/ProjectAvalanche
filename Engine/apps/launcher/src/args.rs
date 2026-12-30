use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::path::PathBuf;

use eframe::egui::Key;

use crate::ui::{self, Page};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    pub version: bool,
    pub help: bool,
    pub screenshot: Option<PathBuf>,
    pub setup: bool,
    pub extract: bool,
    pub launch: bool,
    pub play: bool,
    pub launcher: bool,
    pub update_status: bool,
    pub print: bool,
    pub no_update_check: bool,
    pub restore_backup: Option<String>,
    pub installed_from: Option<PathBuf>,
    pub prepare: bool,
    pub game: Option<PathBuf>,
    pub page: Option<Page>,
    pub tab: Option<String>,
    pub mod_name: Option<String>,
    pub window: Option<[f32; 2]>,
    pub scroll: f32,
    pub hover: Option<String>,
    pub dump_art: Option<PathBuf>,
    pub after_setup: bool,
    pub during_install: bool,
    pub install: Option<PathBuf>,
    pub dlc_install: Option<PathBuf>,
    pub tuner_install: Option<PathBuf>,
    pub keys: Vec<KeyStep>,
    pub nav_dump: Option<PathBuf>,
    pub pad: Vec<crate::pads::PadButton>,
    pub clicks: Vec<ui::titlebar::Click>,
    pub link: Option<String>,
    pub host: Vec<crate::host::Action>,
    pub state: Option<ui::play_state::PlayState>,
    pub open: Option<ui::shell::Open>,
    pub layout_dump: Option<PathBuf>,
    pub frame_log: Option<PathBuf>,
    pub news: Option<PathBuf>,
    pub query: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeyStep {
    Key(Key, bool),
    Text(String),
}

pub struct Opt {
    pub name: &'static str,
    pub value: Option<&'static str>,
    pub about: &'static str,
}

const HELP: [&str; 2] = ["--help", "-h"];
const VERSION: [&str; 2] = ["--version", "-V"];

pub const OPTIONS: &[Opt] = &[
    Opt { name: "--help", value: None, about: "print this list and exit" },
    Opt { name: "--version", value: None, about: "print the version and exit" },
    Opt {
        name: ssx_core::self_check::OPTION,
        value: None,
        about: "alone: exit with 0 when this computer can start the launcher, nothing else done",
    },
    Opt { name: "--play", value: None, about: "start the game with the saved settings" },
    Opt { name: "--launcher", value: None, about: "open the launcher's window, also with Skip launcher on" },
    Opt {
        name: ssx_assets::launcher_start::STATUS_OPTION,
        value: None,
        about: "print whether there is an update as one line of JSON (the game asks this), no window",
    },
    Opt { name: "--launch", value: None, about: "start the asset viewer with the saved settings" },
    Opt { name: "--setup", value: None, about: "open on the game data's setup (Play, or Settings, Game data)" },
    Opt { name: "--extract", value: None, about: "start the setup as soon as the remembered disc image checks out" },
    Opt {
        name: "--print",
        value: None,
        about: "print the settings' file, the game data, tracks, riders and the commands, no window",
    },
    Opt { name: "--no-update-check", value: None, about: NO_UPDATE_CHECK },
    Opt {
        name: "--restore-backup",
        value: Some("NAME"),
        about: "put back your files of this backup (a folder in Backups), a copy of the present ones made first",
    },
    Opt {
        name: "--prepare",
        value: None,
        about: "set up the game data without a window (RecompLauncher's setup step), then exit (codes below)",
    },
    Opt {
        name: "--game",
        value: Some("PATH"),
        about: "with --prepare: your SSX (2012) Xbox 360 disc image (also --game=PATH)",
    },
    Opt { name: "--page", value: Some("NAME"), about: "open on a page: play, content, hosting, settings" },
    Opt {
        name: "--tab",
        value: Some("NAME"),
        about: "open on a section of the page (mods, dlc, profile, audio, ...; mount and browse on mods)",
    },
    Opt {
        name: "--mod",
        value: Some("NAME"),
        about: "with --page content: open that mod's page in the index (as an avalanche://mod/ link does)",
    },
    Opt { name: "--window", value: Some("WxH"), about: "the window's inner size in physical pixels" },
    Opt { name: "--install", value: Some("PATH"), about: "install a mod package (.zip or folder)" },
    Opt {
        name: "--installed-from",
        value: Some("FOLDER"),
        about: "Linux: the unpacked folder Install… came from, removed once its launcher has ended",
    },
    Opt { name: "--dlc-install", value: Some("PATH"), about: "install the DLC packages of a folder or .zip" },
    Opt { name: "--tuner-install", value: Some("PATH"), about: "install a level-15 save or tuner pack" },
    Opt { name: "--screenshot", value: Some("OUT.png"), about: "save the window once it has settled, then quit" },
    Opt { name: "--after-setup", value: None, about: "with --screenshot --extract: capture once the setup has ended" },
    Opt {
        name: "--during-install",
        value: None,
        about: "with --screenshot: capture while an install from the mod index is under way",
    },
    Opt {
        name: "--nav-dump",
        value: Some("PATH"),
        about: "with --screenshot: the page's controls, the ones the arrows reach and the focus",
    },
    Opt { name: "--scroll", value: Some("N"), about: "scroll the page's body by N points" },
    Opt {
        name: "--hover",
        value: Some("NAME"),
        about: "draw that element as hovered (window_close, tab_content, ...)",
    },
    Opt {
        name: "--keys",
        value: Some("LIST"),
        about: "keys pressed one after the other: up, down, left, right, enter, esc, space, q, e, n, tab,\n\
                backtab, end, pgdown, pgup, backspace, text=<characters>",
    },
    Opt {
        name: "--pad",
        value: Some("LIST"),
        about: "a pad's buttons after the keys: up, down, left, right, a, b, lb, rb, y",
    },
    Opt {
        name: "--click",
        value: Some("LIST"),
        about: "the pointer: the title bar's minimize, maximize, close, move, resize; X:Y a click there,\n\
                hover:X:Y the pointer left there (points from the window's inner corner)",
    },
    Opt { name: "--host", value: Some("LIST"), about: "Hosting's buttons: prepare, start, status, stop" },
    Opt { name: "--dump-art", value: Some("DIR"), about: "write every picture slot as PNG, no window" },
    Opt {
        name: "--state",
        value: Some("NAME"),
        about: "the Play page in a state of the mockup with its sample words: setup, extracting, repair, ready,\n\
                update, downloading, installing, updated, waitgame, waitserver, running, failed, updfailed,\n\
                titleupdate, tudownloading, tuinstalling, tufailed",
    },
    Opt {
        name: "--open",
        value: Some("NAME"),
        about: "open from the start: profilepop, chanpop, gearpop, notes, chan-Release, chan-Release-candidate,\n\
                chan-Dev, morepop, installpop, remove",
    },
    Opt {
        name: "--layout-dump",
        value: Some("PATH"),
        about: "with --screenshot: the elements drawn (boxes, texts, fonts, colours) as JSON",
    },
    Opt { name: "--frame-log", value: Some("PATH"), about: "a line a frame: its time and the frame before's CPU time" },
    Opt { name: "--news", value: Some("PATH"), about: "the Play page's news from this JSON file" },
    Opt { name: "--query", value: Some("TEXT"), about: "Settings' search with this text, its results shown" },
];

const NO_UPDATE_CHECK: &str = if ssx_core::build::NEW_UPDATER {
    "do not check for a new version at the start"
} else {
    "do not ask GitHub for a newer release at the start"
};

const PREPARE_WORDS: [&str; 2] = ["--game", "--no-update-check"];

const ENVIRONMENT: [(&str, &str); 5] = [
    ("PROJECT_AVALANCHE_HOME", "the app folder (settings, profiles, mods) instead of every other"),
    ("RECOMPLAUNCHER_DATA", "RecompLauncher's data folder: the app folder unless PROJECT_AVALANCHE_HOME is set"),
    ("RECOMPLAUNCHER", "1: RecompLauncher updates the program (an update is only said)"),
    ("SSX_NO_UPDATE_CHECK", "any value: as --no-update-check"),
    ("PROJECT_AVALANCHE_TIMING", "any value: print the times to the first frame and to the last picture"),
];

pub fn usage() -> String {
    let form = |o: &Opt| match (o.name, o.value) {
        ("--help", _) => "-h, --help".to_string(),
        ("--version", _) => "-V, --version".to_string(),
        (name, Some(value)) => format!("{name} {value}"),
        (name, None) => name.to_string(),
    };
    let width = OPTIONS.iter().map(|o| form(o).len()).max().unwrap_or(0);
    let mut out = format!(
        "Project Avalanche's launcher {}\n\nUsage: project-avalanche [OPTION]...\n       project-avalanche --link \
         avalanche://connect/HOST:PORT   (a server link, alone: the system's start for it)\n       project-avalanche \
         --link-handler on|off   (whether avalanche:// links open with this launcher)\n\nOptions:\n",
        ssx_core::build::shown()
    );
    for o in OPTIONS {
        let about = o.about.replace('\n', &format!("\n  {:width$}  ", ""));
        let _ = writeln!(out, "  {:width$}  {about}", form(o));
    }
    out.push_str("\nEnvironment:\n");
    let width = ENVIRONMENT.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    for (name, about) in ENVIRONMENT {
        let _ = writeln!(out, "  {name:width$}  {about}");
    }
    out.push_str(
        "\nApp folder (settings, profiles, mods, the game data by default), the first that is there:\n  \
         PROJECT_AVALANCHE_HOME; RecompLauncher's (RECOMPLAUNCHER_DATA, or recompdata beside the program);\n  \
         portable.txt beside the program: the folder PortableData beside it; the system's folder for this user.\n",
    );
    out.push_str("\nExit codes of --prepare:\n");
    for (code, about) in crate::prepare::EXIT_CODES {
        let _ = writeln!(out, "  {code}  {about}");
    }
    out
}

fn unknown(word: &str) -> String {
    format!("{}: not an option of the launcher (--help lists them)", ssx_core::text::shown(word))
}

fn strip_prefix(word: &OsStr, prefix: &str) -> Option<OsString> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        word.as_bytes().strip_prefix(prefix.as_bytes()).map(|rest| OsStr::from_bytes(rest).to_owned())
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let wide: Vec<u16> = word.encode_wide().collect();
        let prefix: Vec<u16> = prefix.encode_utf16().collect();
        wide.strip_prefix(prefix.as_slice()).map(OsString::from_wide)
    }
    #[cfg(not(any(unix, windows)))]
    {
        word.to_str()?.strip_prefix(prefix).map(OsString::from)
    }
}

fn window_size(text: &str) -> Option<[f32; 2]> {
    let (w, h) = text.split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse::<u32>().ok()?, h.trim().parse::<u32>().ok()?);
    ((64..=16384).contains(&w) && (64..=16384).contains(&h)).then_some([w as f32, h as f32])
}

impl Args {
    pub fn parse<S: AsRef<OsStr>>(args: &[S]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut it = args.iter().map(AsRef::as_ref);
        let mut seen = Vec::new();
        while let Some(raw) = it.next() {
            if let Some(path) = strip_prefix(raw, "--game=") {
                out.set_game(path)?;
                seen.push("--game");
                continue;
            }
            let Some(arg) = raw.to_str() else {
                let shown = ssx_core::text::shown(&raw.to_string_lossy()).to_string();
                return Err(format!("{shown}: not an option of the launcher (not UTF-8; --help lists them)"));
            };
            if HELP.contains(&arg) {
                return Ok(Self { help: true, ..Self::default() });
            }
            if VERSION.contains(&arg) {
                return Ok(Self { version: true, ..Self::default() });
            }
            let Some(opt) = OPTIONS.iter().find(|o| o.name == arg) else {
                return Err(unknown(arg));
            };
            seen.push(opt.name);
            let mut path = || it.next().map(PathBuf::from).ok_or_else(|| format!("{arg} needs a value"));
            if arg == "--game" {
                let value = path()?;
                if value.as_os_str().to_string_lossy().starts_with('-') {
                    return Err(
                        "--game needs the disc image's path, not an option (--game=PATH takes a name starting with -)"
                            .to_owned(),
                    );
                }
                out.set_game(value.into_os_string())?;
                continue;
            }
            let mut value = || {
                let v = path()?;
                v.into_os_string().into_string().map_err(|_| format!("{arg}: its value is not UTF-8"))
            };
            match arg {
                ssx_core::self_check::OPTION => return Err(format!("{arg} stands alone, without another argument")),
                "--prepare" => out.prepare = true,
                "--restore-backup" => out.restore_backup = Some(value()?),
                "--installed-from" => out.installed_from = Some(path()?),
                "--screenshot" => out.screenshot = Some(path()?),
                "--setup" => out.setup = true,
                "--extract" => out.extract = true,
                "--launch" => out.launch = true,
                "--play" => out.play = true,
                "--launcher" => out.launcher = true,
                ssx_assets::launcher_start::STATUS_OPTION => out.update_status = true,
                "--print" => out.print = true,
                "--no-update-check" => out.no_update_check = true,
                "--page" => {
                    let v = value()?;
                    out.page = Some(Page::parse(&v).ok_or(format!("--page {v}: one of {}", Page::NAMES.join(", ")))?);
                }
                "--tab" => out.tab = Some(value()?),
                "--mod" => {
                    let v = value()?;
                    ssx_modindex::valid_package_name(&v).map_err(|why| format!("--mod {v}: {why}"))?;
                    out.mod_name = Some(v);
                }
                "--window" => {
                    let v = value()?;
                    out.window = Some(window_size(&v).ok_or(format!("--window {v}: a size like 1280x720"))?);
                }
                "--hover" => out.hover = Some(value()?),
                "--scroll" => out.scroll = value()?.parse().map_err(|_| "--scroll N".to_string())?,
                "--dump-art" => out.dump_art = Some(path()?),
                "--nav-dump" => out.nav_dump = Some(path()?),
                "--layout-dump" => out.layout_dump = Some(path()?),
                "--frame-log" => out.frame_log = Some(path()?),
                "--news" => out.news = Some(path()?),
                "--query" => {
                    let v = value()?;
                    let max = ui::settings::page::QUERY_MAX;
                    if v.chars().count() > max || v.chars().any(char::is_control) {
                        return Err(format!("--query: at most {max} characters, none of them a control character"));
                    }
                    out.query = Some(v);
                }
                "--state" => {
                    let v = value()?;
                    let names = ui::play_state::PlayState::ALL.map(ui::play_state::PlayState::name).join(", ");
                    out.state =
                        Some(ui::play_state::PlayState::parse(&v).ok_or(format!("--state {v}: one of {names}"))?);
                }
                "--open" => {
                    let v = value()?;
                    let names = ui::shell::Open::NAMES.join(", ");
                    out.open = Some(ui::shell::Open::parse(&v).ok_or(format!("--open {v}: one of {names}"))?);
                }
                "--install" => out.install = Some(path()?),
                "--dlc-install" => out.dlc_install = Some(path()?),
                "--tuner-install" => out.tuner_install = Some(path()?),
                "--after-setup" => out.after_setup = true,
                "--during-install" => out.during_install = true,
                "--host" => {
                    let names = value()?;
                    out.host = names
                        .split(',')
                        .map(|n| {
                            crate::host::Action::parse(n)
                                .ok_or(format!("--host {names}: a list of prepare, start, status, stop"))
                        })
                        .collect::<Result<_, _>>()?;
                    out.page.get_or_insert(Page::Hosting);
                }
                "--click" => {
                    let names = value()?;
                    let all = ui::titlebar::Click::NAMES.map(|(n, _)| n).join(", ");
                    let what = format!("--click {names}: a list of {all}, X:Y or hover:X:Y");
                    out.clicks = names
                        .split(',')
                        .map(|n| ui::titlebar::Click::parse(n).ok_or(what.clone()))
                        .collect::<Result<_, _>>()?;
                }
                "--pad" => {
                    let names = value()?;
                    let all = crate::pads::PadButton::NAMES.map(|(n, _)| n).join(", ");
                    out.pad = names
                        .split(',')
                        .map(|n| crate::pads::PadButton::parse(n).ok_or(format!("--pad {names}: a list of {all}")))
                        .collect::<Result<_, _>>()?;
                }
                "--keys" => {
                    let names = value()?;
                    let key = |name: &str| match name {
                        "up" => Ok(Key::ArrowUp),
                        "down" => Ok(Key::ArrowDown),
                        "left" => Ok(Key::ArrowLeft),
                        "right" => Ok(Key::ArrowRight),
                        "q" | "lb" => Ok(Key::Q),
                        "e" | "rb" => Ok(Key::E),
                        "n" | "y" => Ok(Key::N),
                        "end" => Ok(Key::End),
                        "pgdown" => Ok(Key::PageDown),
                        "pgup" => Ok(Key::PageUp),
                        "enter" => Ok(Key::Enter),
                        "esc" => Ok(Key::Escape),
                        "tab" => Ok(Key::Tab),
                        "space" => Ok(Key::Space),
                        "backspace" => Ok(Key::Backspace),
                        _ => Err(format!(
                            "--keys {names}: a list of up, down, left, right, enter, esc, space, q (lb), e (rb), n (y), \
                             tab, backtab, end, pgdown, pgup, backspace, text=<characters>"
                        )),
                    };
                    let one = |name: &str| match name {
                        "backtab" => Ok(KeyStep::Key(Key::Tab, true)),
                        _ => match name.strip_prefix("text=") {
                            Some("") => Err(format!("--keys {names}: text= needs characters")),
                            Some(text) => Ok(KeyStep::Text(text.to_owned())),
                            None => key(name).map(|k| KeyStep::Key(k, false)),
                        },
                    };
                    out.keys = names.split(',').map(one).collect::<Result<_, _>>()?;
                }
                _ => return Err(unknown(arg)),
            }
        }
        if out.game.is_some() && !out.prepare {
            return Err("--game is read with --prepare alone".to_owned());
        }
        if out.prepare
            && let Some(other) = seen.iter().find(|w| **w != "--prepare" && !PREPARE_WORDS.contains(w))
        {
            return Err(format!("--prepare takes only --game (and --no-update-check): {other} was given"));
        }
        if out.mod_name.is_some() {
            if out.page != Some(Page::Content) {
                return Err("--mod needs --page content (Browse mods is a sub-tab of Content)".to_owned());
            }
            if let Some(tab) = &out.tab
                && !tab.eq_ignore_ascii_case(ui::TAB_BROWSE)
            {
                return Err(format!("--mod opens Browse: --tab {tab} does not fit it"));
            }
        }
        if let (Some(tab), Some(page)) = (&out.tab, out.start_page()) {
            let names = ui::tab_names(page);
            let extra: &[&str] = if page == Page::Content { &[ui::TAB_MOUNT] } else { &[] };
            let known = ui::tab_known(page, tab) || extra.iter().any(|n| tab.eq_ignore_ascii_case(n));
            if !known {
                let more = extra.iter().map(|n| format!(", {n}")).collect::<String>();
                return Err(match names.is_empty() {
                    true => format!("--tab {tab}: the {} page has no sections", Page::NAMES[page as usize]),
                    false => format!("--tab {tab}: {} has {}{more}", Page::NAMES[page as usize], names.join(", ")),
                });
            }
        }
        Ok(out)
    }

    fn set_game(&mut self, path: OsString) -> Result<(), String> {
        if path.is_empty() {
            return Err("--game needs the disc image's path".to_owned());
        }
        if self.game.replace(PathBuf::from(path)).is_some() {
            return Err("--game was given twice".to_owned());
        }
        Ok(())
    }

    pub fn start_page(&self) -> Option<Page> {
        self.page
    }

    pub fn is_plain(&self) -> bool {
        *self == Self { play: self.play, no_update_check: self.no_update_check, ..Self::default() }
    }

    pub fn opens_setup(&self) -> bool {
        self.page.is_none() && (self.setup || self.extract)
    }

    pub fn start_tab(&self) -> Option<&str> {
        if self.mod_name.is_some() {
            return Some(ui::TAB_BROWSE);
        }
        self.tab.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(&line.split_whitespace().map(str::to_owned).collect::<Vec<_>>())
    }

    #[test]
    fn the_old_flags() {
        let a = parse("--screenshot out.png --setup --extract --launch --play --print").unwrap();
        assert_eq!(a.screenshot, Some(PathBuf::from("out.png")));
        assert!(a.setup && a.extract && a.launch && a.play && a.print);
        assert!(!a.no_update_check);
        assert!(parse("--no-update-check").unwrap().no_update_check);
        assert_eq!(parse("").unwrap(), Args::default());
        assert_eq!(parse("--scroll 400").unwrap().scroll, 400.0);
        assert_eq!(parse("--dlc-install dump.zip").unwrap().dlc_install, Some(PathBuf::from("dump.zip")));
        assert_eq!(parse("--tuner-install ssxvprofile").unwrap().tuner_install, Some(PathBuf::from("ssxvprofile")));
        let a = parse("--install p.zip --dump-art art --nav-dump nav.txt --after-setup --during-install").unwrap();
        assert_eq!((a.install, a.dump_art), (Some(PathBuf::from("p.zip")), Some(PathBuf::from("art"))));
        assert_eq!((a.nav_dump, a.after_setup, a.during_install), (Some(PathBuf::from("nav.txt")), true, true));
    }

    #[test]
    fn help_is_the_usage_and_an_unknown_word_is_refused() {
        for line in ["--help", "-h", "--play --help", "--page settings -h --window 12"] {
            assert_eq!(parse(line).unwrap(), Args { help: true, ..Args::default() }, "{line}");
        }
        for line in ["--version", "-V", "--play -V", "--version --help"] {
            assert_eq!(parse(line).unwrap(), Args { version: true, ..Args::default() }, "{line}");
        }
        for (line, word) in [
            ("--unknown x", "--unknown"),
            ("x", "x"),
            ("--play extra", "extra"),
            ("--HELP", "--HELP"),
            ("-help", "-help"),
            ("--screenshot=out.png", "--screenshot=out.png"),
            ("--apply-update dir", "--apply-update"),
            ("--link avalanche://connect/a:1", "--link"),
        ] {
            let e = parse(line).unwrap_err();
            assert_eq!(e, format!("{word}: not an option of the launcher (--help lists them)"), "{line}");
        }
        assert!(parse("--bogus --help").unwrap_err().starts_with("--bogus: "));
        let e = Args::parse(&["--\u{1b}[2J".to_owned()]).unwrap_err();
        assert!(!e.contains('\u{1b}') && e.ends_with(": not an option of the launcher (--help lists them)"), "{e}");
    }

    #[test]
    fn every_option_listed_is_read() {
        let usage = usage();
        for o in OPTIONS {
            let sample = match (o.name, o.value) {
                ("--page", _) => "play",
                ("--window", _) => "1280x720",
                ("--scroll", _) => "40",
                ("--keys", _) => "down",
                ("--pad", _) => "a",
                ("--click", _) => "close",
                ("--host", _) => "status",
                ("--mod", _) => "neon-board",
                ("--state", _) => "ready",
                ("--open", _) => "notes",
                ("--query", _) => "raw",
                (_, Some(_)) => "x",
                (_, None) => "",
            };
            let mut words: Vec<String> = Vec::new();
            match o.name {
                "--game" => words.push("--prepare".to_owned()),
                "--mod" => words.extend(["--page".to_owned(), "content".to_owned()]),
                _ => {}
            }
            words.push(o.name.to_owned());
            if o.value.is_some() {
                words.push(sample.to_owned());
            }
            match o.name == ssx_core::self_check::OPTION {
                true => assert!(Args::parse(&words).unwrap_err().contains("stands alone"), "{words:?}"),
                false => assert!(Args::parse(&words).is_ok(), "{words:?}: {:?}", Args::parse(&words)),
            }
            let form = match o.value {
                Some(v) => format!("{} {v}", o.name),
                None => o.name.to_owned(),
            };
            assert!(usage.contains(&form), "{form} is not in the usage");
            assert!(o.value.is_none() || Args::parse(&[o.name.to_owned()]).is_err(), "{} without its value", o.name);
        }
        assert!(usage.contains("-h, --help") && usage.contains("--link avalanche://connect/HOST:PORT"));
        let names: std::collections::HashSet<_> = OPTIONS.iter().map(|o| o.name).collect();
        assert_eq!(names.len(), OPTIONS.len(), "an option listed twice");
    }

    #[test]
    fn prepare_and_its_image() {
        let a = parse("--prepare --game /discs/ssx.iso").unwrap();
        assert!(a.prepare && a.game == Some(PathBuf::from("/discs/ssx.iso")));
        let a = Args::parse(&["--prepare", "--game=/d/my ssx.iso"]).unwrap();
        assert_eq!(a.game, Some(PathBuf::from("/d/my ssx.iso")));
        assert_eq!(Args::parse(&["--game=-odd.iso", "--prepare"]).unwrap().game, Some(PathBuf::from("-odd.iso")));
        assert_eq!(parse("--prepare").unwrap(), Args { prepare: true, ..Args::default() });
        assert!(parse("--prepare --no-update-check").unwrap().no_update_check);
        for (bad, why) in [
            ("--game x.iso", "--game is read with --prepare"),
            ("--prepare --game", "needs a value"),
            ("--prepare --game --play", "not an option"),
            ("--prepare --game a --game b", "twice"),
            ("--prepare --game=a --game b", "twice"),
            ("--prepare --game=", "needs the disc image"),
            ("--prepare --play", "--play was given"),
            ("--prepare --page play", "--page was given"),
            ("--prepare --screenshot=x.png", "not an option of the launcher"),
        ] {
            let e = parse(bad).unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_path_may_be_any_name_an_option_must_be_utf8() {
        use std::os::unix::ffi::OsStringExt;
        let os = |b: &[u8]| OsString::from_vec(b.to_vec());
        let name = os(b"/discs/\xffssx.iso");
        let a = Args::parse(&[os(b"--prepare"), os(b"--game"), name.clone()]).unwrap();
        assert_eq!(a.game.unwrap().into_os_string(), name);
        let a = Args::parse(&[os(b"--prepare"), os(b"--game=/discs/\xffssx.iso")]).unwrap();
        assert_eq!(a.game.unwrap().into_os_string(), name);
        assert_eq!(Args::parse(&[os(b"--install"), name.clone()]).unwrap().install.unwrap().into_os_string(), name);
        for words in [vec![os(b"--pl\xffay")], vec![os(b"--page"), os(b"pl\xff")]] {
            let e = Args::parse(&words).unwrap_err();
            assert!(e.contains("not UTF-8"), "{e}");
        }
    }

    #[test]
    fn a_start_that_asks_for_nothing_else_is_plain() {
        for line in ["", "--play", "--no-update-check", "--play --no-update-check"] {
            assert!(parse(line).unwrap().is_plain(), "{line}");
        }
        for line in ["--launcher", "--play --launcher", "--page settings", "--setup", "--scroll 1", "--screenshot a"] {
            assert!(!parse(line).unwrap().is_plain(), "{line}");
        }
        assert!(!Args { link: Some("avalanche://connect/a:1".into()), ..Args::default() }.is_plain());
    }

    #[test]
    fn page_window_and_tab() {
        let a = parse("--page settings --tab about --window 1920x1080 --hover hero").unwrap();
        assert_eq!((a.page, a.window), (Some(Page::Settings), Some([1920.0, 1080.0])));
        assert_eq!((a.tab.as_deref(), a.hover.as_deref()), (Some("about"), Some("hero")));
        let setup = parse("--setup").unwrap();
        assert_eq!((setup.start_page(), setup.start_tab(), setup.opens_setup()), (None, None, true));
        let mods = parse("--setup --page content").unwrap();
        assert_eq!((mods.start_page(), mods.start_tab(), mods.opens_setup()), (Some(Page::Content), None, false));
        assert_eq!(parse("--extract --page settings --tab audio").unwrap().start_tab(), Some("audio"));
        for tab in ["about", "data", "Game data", "Storage & backups", "game"] {
            let args = ["--page", "settings", "--tab", tab].map(str::to_owned);
            assert_eq!(Args::parse(&args).unwrap().tab.as_deref(), Some(tab));
        }
        assert_eq!(parse("").unwrap().start_page(), None);
        assert_eq!(parse("--host start").unwrap().start_page(), Some(Page::Hosting));
        assert_eq!(parse("--page content --tab mount").unwrap().tab.as_deref(), Some("mount"));
        assert_eq!(parse("--page content --tab browse").unwrap().tab.as_deref(), Some("browse"));
        assert_eq!(parse("--page content --tab BROWSE").unwrap().tab.as_deref(), Some("BROWSE"));
        let at_mod = parse("--page content --mod neon-board").unwrap();
        assert_eq!(at_mod.mod_name.as_deref(), Some("neon-board"));
        assert_eq!(at_mod.start_tab(), Some(ui::TAB_BROWSE));
        assert_eq!(
            parse("--page content --tab browse --mod neon-board").unwrap().mod_name.as_deref(),
            Some("neon-board")
        );
        assert!(parse("--mod neon-board").is_err(), "without --page content");
        assert!(parse("--page settings --mod neon-board").is_err(), "on another page");
        assert!(parse("--page content --tab dlc --mod neon-board").is_err(), "another tab");
        assert!(parse("--page content --mod Neon_Board").is_err(), "not a package name");
        let refused = parse("--page content --tab mountx").unwrap_err();
        assert!(refused.contains("installed, browse, dlc, mount"), "{refused}");
        assert_eq!(
            parse("--keys down,backtab,esc,left,right,lb,e,backspace").unwrap().keys,
            [
                KeyStep::Key(Key::ArrowDown, false),
                KeyStep::Key(Key::Tab, true),
                KeyStep::Key(Key::Escape, false),
                KeyStep::Key(Key::ArrowLeft, false),
                KeyStep::Key(Key::ArrowRight, false),
                KeyStep::Key(Key::Q, false),
                KeyStep::Key(Key::E, false),
                KeyStep::Key(Key::Backspace, false)
            ]
        );
        assert!(parse("--keys down,sideways").is_err());
        let typed = Args::parse(&["--keys".to_owned(), "enter,text= Zoë  Q=1 ,enter".to_owned()]).unwrap();
        assert_eq!(
            typed.keys,
            [KeyStep::Key(Key::Enter, false), KeyStep::Text(" Zoë  Q=1 ".to_owned()), KeyStep::Key(Key::Enter, false)]
        );
        assert!(parse("--keys enter,text=").is_err());
        use crate::pads::PadButton;
        assert_eq!(parse("--pad a,down,rb").unwrap().pad, [PadButton::A, PadButton::Down, PadButton::Rb]);
        assert!(parse("--pad a,start").is_err());
        use crate::ui::titlebar::Click;
        assert_eq!(
            parse("--click maximize,move,resize").unwrap().clicks,
            [Click::Maximize, Click::Move, Click::Resize]
        );
        assert!(parse("--click maximize,drag").is_err());
        assert_eq!(
            parse("--click 960:250.5,hover:12:0").unwrap().clicks,
            [Click::At(eframe::egui::pos2(960.0, 250.5)), Click::Hover(eframe::egui::pos2(12.0, 0.0))]
        );
        for bad in
            ["--click 960", "--click 960:", "--click -1:2", "--click hover:NaN:2", "--click 1e9:2", "--click 1:2:3"]
        {
            assert!(parse(bad).is_err(), "{bad}");
        }
        for bad in [
            "--page nowhere",
            "--page",
            "--window 12",
            "--window 0x0",
            "--window axb",
            "--page settings --tab files",
            "--page mods",
            "--page host",
            "--page settings --tab output",
            "--page extras --tab output",
            "--page online --tab profile",
            "--page hosting --tab host",
            "--page play --tab mods",
            "--page settings --tab mount",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
