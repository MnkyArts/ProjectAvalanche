use std::path::Path;

use ssx_assets::career::CareerDb;

use super::*;

struct Rig {
    fe: FrontEnd,
    values: crate::game::values::UiValues,
    loc: Localization,
    nav: Vec<String>,
    dir: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn found(state: State) -> Status {
    let version = (state == State::Update).then(|| "0.5.1".to_owned());
    Status { state, version, text: "What the launcher said.".into() }
}

impl Rig {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ava-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut fe = FrontEnd::without_data(CareerDb::default());
        fe.ava.options.file = Some(dir.join("settings.json"));
        fe.ava.launcher.program = Some(dir.join("no launcher"));
        let loc = Localization::empty(crate::game::loc::Language::English);
        Rig { fe, values: crate::game::values::UiValues::new(), loc, nav: Vec::new(), dir }
    }

    fn open(name: &str, status: Status) -> Self {
        let mut rig = Self::new(name);
        activate(&mut rig.fe);
        rig.answer(status);
        rig
    }

    fn answer(&mut self, status: Status) {
        (self.fe.ava.launcher.checking, self.fe.ava.launcher.status) = (None, Some(status));
        show(&mut self.fe);
    }

    fn act(&mut self, name: &str, number: f64) {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        let param = ActionParam { number, ..ActionParam::default() };
        let ridernet = &mut crate::game::ridernet::NoRiderNet::default();
        let geocache = &crate::game::geocache::GeoCache::new(0);
        let live_events = (&mut Default::default(), 0);
        let mut env = FeEnv { values, loc, nav_events, nav_idle: true, ridernet, live_events, geocache };
        action(&mut self.fe, &mut env, name, &param);
    }

    fn select(&mut self, row: Row) {
        let k = self.fe.ava.launcher.rows().iter().position(|r| *r == row).unwrap();
        self.act("A_AvaLauncherHighlight", k as f64);
        self.act("A_AvaLauncherSelect", f64::NAN);
    }

    fn settle(&mut self) {
        self.fe.settle_files();
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        let ridernet = &mut crate::game::ridernet::NoRiderNet::default();
        let geocache = &crate::game::geocache::GeoCache::new(0);
        let live_events = (&mut Default::default(), 0);
        let mut env = FeEnv { values, loc, nav_events, nav_idle: true, ridernet, live_events, geocache };
        super::super::options::saved(&mut self.fe, &mut env);
    }

    fn saved(&mut self) -> bool {
        self.settle();
        written(&self.dir)
    }

    fn exits(&self) -> bool {
        self.fe.requests.iter().any(|r| matches!(r, GameRequest::ExitGame))
    }
}

fn written(dir: &Path) -> bool {
    super::super::port_settings::read_file(&dir.join("settings.json")).unwrap()["skip_launcher"] == true
}

#[test]
fn the_switch_is_saved_at_once_and_back() {
    let mut rig = Rig::open("switch", found(State::Current));
    rig.select(Row::Skip);
    assert!(rig.fe.ava.options.settings.skip_launcher && rig.saved());
    rig.act("A_AvaLauncherStep", -1.0);
    assert!(!rig.saved() && !rig.fe.ava.options.settings.skip_launcher);
    rig.act("A_AvaLauncherHighlight", 1.0);
    rig.act("A_AvaLauncherStep", 1.0);
    assert!(!rig.saved(), "left and right change the switch's own row only");
}

#[test]
fn a_switch_that_is_not_saved_is_not_shown_as_on() {
    let mut rig = Rig::open("not-saved", found(State::Current));
    std::fs::write(rig.dir.join("settings.json"), r#"{"format": 999, "skip_launcher": false}"#).unwrap();
    rig.select(Row::Skip);
    rig.settle();
    assert!(!rig.fe.ava.options.settings.skip_launcher);
    assert_eq!(rig.nav.last().map(String::as_str), Some("ava_settings_newer"));
}

#[test]
fn the_update_button_is_there_only_with_an_update() {
    let mut rig = Rig::open("button", found(State::Update));
    assert_eq!(rig.fe.ava.launcher.rows(), [Row::Skip, Row::Updates, Row::UpdateNow, Row::Open]);
    rig.act("A_AvaLauncherHighlight", 2.0);
    for state in [State::Current, State::Unknown, State::Managed] {
        rig.answer(found(state));
        assert_eq!(rig.fe.ava.launcher.rows(), [Row::Skip, Row::Updates, Row::Open], "{state:?}");
        assert!(!rig.fe.ava.launcher.news());
    }
    assert_eq!(rig.fe.ava.launcher.row, Row::Updates, "the focus goes to a row that is there");
}

#[test]
fn every_answer_has_its_own_words() {
    let mut rig = Rig::new("words");
    let mut keys = vec![status_key(&rig.fe.ava.launcher)];
    for state in [State::Current, State::Update, State::Unknown, State::Managed] {
        rig.answer(found(state));
        keys.push(status_key(&rig.fe.ava.launcher));
    }
    let distinct: std::collections::BTreeSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), 5, "{keys:?}");
}

#[test]
fn a_launcher_that_does_not_answer_is_never_up_to_date() {
    let mut rig = Rig::new("no-launcher");
    activate(&mut rig.fe);
    assert_eq!(status_key(&rig.fe.ava.launcher), "TXT_AVA_LAUNCHER_CHECKING");
    for _ in 0..500 {
        update(&mut rig.fe);
        if rig.fe.ava.launcher.checking.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(rig.fe.ava.launcher.status.as_ref().map(|s| s.state), Some(State::Unknown));
    assert_eq!(status_key(&rig.fe.ava.launcher), "TXT_AVA_LAUNCHER_UNKNOWN");
}

#[test]
fn updating_leaves_the_choice_and_asks_the_launcher_once() {
    for on in [false, true] {
        let mut rig = Rig::open(&format!("update-{on}"), found(State::Update));
        if on {
            rig.select(Row::Skip);
            assert!(rig.saved());
        }
        rig.select(Row::UpdateNow);
        assert_eq!(rig.nav, [CONFIRM]);
        nav_action(&mut rig.fe, CONFIRM_NO);
        nav_action(&mut rig.fe, CONFIRM_YES);
        assert!(!rig.exits() && launcher_start::take(&rig.dir).is_none(), "nothing without a yes");
        rig.select(Row::UpdateNow);
        nav_action(&mut rig.fe, CONFIRM_YES);
        assert!(rig.exits());
        assert_eq!(launcher_start::take(&rig.dir), Some(Once::Update));
        assert_eq!(rig.fe.ava.options.settings.skip_launcher, on);
        assert!(!on || written(&rig.dir), "the saved choice stays");
    }
}

#[test]
fn the_launcher_opens_from_the_game() {
    let mut rig = Rig::open("open", found(State::Unknown));
    rig.select(Row::Open);
    nav_action(&mut rig.fe, CONFIRM_YES);
    assert!(rig.exits());
    assert_eq!(launcher_start::take(&rig.dir), Some(Once::Show));
}

#[test]
fn the_game_goes_on_when_the_launcher_cannot_be_asked() {
    let mut rig = Rig::open("cannot", found(State::Update));
    std::fs::create_dir(rig.dir.join(launcher_start::FILE)).unwrap();
    rig.select(Row::UpdateNow);
    nav_action(&mut rig.fe, CONFIRM_YES);
    assert!(!rig.exits() && rig.fe.ava.launcher.problem.is_some());
}
