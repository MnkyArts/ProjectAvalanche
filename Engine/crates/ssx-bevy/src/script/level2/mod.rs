pub(super) mod career;
pub(super) mod files;
pub(super) mod look;
pub(super) mod movie;
pub(super) mod place;
mod player;
mod profile;
pub(super) mod reads;
pub(super) mod screen;
pub(super) mod ui;
pub(super) mod view;

use bevy::prelude::*;
use bevy::window::{CursorOptions, PrimaryWindow};
use ssx_script::host::game::GameFrame;
use ssx_script::host::game::state::{ScreenView, ShellView};
use ssx_script::host::settings::PageValues;
use ssx_ui::game::GameUi;
use ssx_ui::game::fe::screens::{id, nav_event};

pub(super) use player::Player;

use super::ScriptBridge;
use crate::shell::game_level::LevelGame;
use crate::ui::{UiCamera, UiScene};

#[derive(Resource, Default)]
pub(crate) struct Level2 {
    shell: ShellView,
    screen: Option<ScreenView>,
    cursor: Option<[f32; 2]>,
    profile: profile::ProfileRead,
    pub(super) views: view::Views,
    pub(super) api: u32,
    pub(super) player: Player,
    pub(super) ui: ui::Menus,
    pub(super) screen_ui: screen::Screens,
    pub(super) career: career::Career,
    pub(super) files: files::Files,
    pub(super) look: look::Looks,
    pub(super) reads: reads::Reads,
    pub(super) place: place::Placements,
}

#[derive(Resource, Default)]
pub struct ModSettings {
    book: ssx_script::host::book::SettingsBook,
    pub pages: Vec<PageValues>,
    seen: Option<u64>,
    notify: bool,
    waiting: std::collections::VecDeque<super::worker::Job>,
}

// PORT(choice): while the script host takes no jobs (before its first answer, a frame in flight, a session holding
// the client mods) the settings changed wait for it, one per setting with its newest value, at most 64; a change of a
// 65th setting is refused and not kept. The console had no packages' settings.
const MAX_WAITING_SETTINGS: usize = 64;

impl ModSettings {
    pub fn new(book: ssx_script::host::book::SettingsBook) -> Self {
        ModSettings { book, ..Self::default() }
    }

    pub(super) fn book(&self) -> &ssx_script::host::book::SettingsBook {
        &self.book
    }

    pub(super) fn host_up(&mut self) {
        self.notify = true;
    }

    pub(super) fn refresh(&mut self) -> Vec<(String, String)> {
        let serial = self.book.serial();
        if self.seen != Some(serial) {
            self.pages = self.book.pages();
            self.seen = Some(serial);
        }
        self.book.flush()
    }

    pub fn set(&mut self, package: String, name: String, value: toml::Value) -> Result<(), String> {
        let same = |j: &super::worker::Job| matches!(j, super::worker::Job::Setting { package: p, name: n, .. } if *p == package && *n == name);
        let waiting = self.waiting.iter().position(same);
        if self.notify && waiting.is_none() && self.waiting.len() >= MAX_WAITING_SETTINGS {
            return Err("too many settings wait for the host".into());
        }
        let value = self.book.set(&package, &name, &value)?;
        if self.notify {
            if let Some(k) = waiting {
                self.waiting.remove(k);
            }
            self.waiting.push_back(super::worker::Job::Setting { package, name, value });
        }
        Ok(())
    }

    pub(super) fn next(&mut self) -> Option<super::worker::Job> {
        self.waiting.pop_front()
    }

    pub(super) fn give_back(&mut self, job: super::worker::Job) {
        self.waiting.push_front(job);
    }
}

impl Level2 {
    pub(super) fn fill(
        &mut self,
        f: &mut GameFrame,
        audio: Option<&crate::audio::music::GameAudio>,
        content: &std::sync::Arc<ssx_assets::content::GameContent>,
    ) {
        f.shell = self.shell.clone();
        f.screen = self.screen;
        self.views.fill(f);
        f.cursor = self.cursor;
        f.profile = self.profile.view();
        (f.song, f.song_ended) = self.player.frame(audio, content);
        self.ui.fill(f);
        self.screen_ui.fill(f);
        self.career.fill(f);
        self.files.fill(f);
        self.look.fill(f);
        self.reads.fill(f);
        self.place.fill(f);
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Observed<'w, 's> {
    ui: Res<'w, crate::shell::game_mode::GameUiRes>,
    ride: Option<Res<'w, crate::ride::Ride>>,
    level: Option<Res<'w, LevelGame>>,
    live: Option<Res<'w, crate::shell::live::LiveSession>>,
    window: Query<'w, 's, (&'static Window, &'static CursorOptions), With<PrimaryWindow>>,
    cameras: Query<'w, 's, &'static Camera, With<UiCamera>>,
    scene: Option<ResMut<'w, UiScene>>,
}

pub(super) fn observe(mut l2: ResMut<Level2>, mut o: Observed, bridge: Res<ScriptBridge>) {
    let ui = &o.ui.0;
    let now = shell_of(ui, o.ride.as_deref(), o.level.as_deref(), o.live.is_some());
    let settled = ui.nav.idle() && !ui.views_loading();
    if let Some(next) = settled_shell(&l2.shell, now, settled) {
        l2.shell = next;
    }
    let mode = o.scene.as_deref_mut().and_then(UiScene::state).map(|s| s.scale_mode);
    let viewport = o.cameras.iter().find_map(Camera::physical_viewport_rect);
    let (screen, cursor) = match (o.window.single(), mode, viewport) {
        (Ok((w, c)), Some(mode), Some(vp)) => screen_of(w, c, vp, mode),
        _ => (None, None),
    };
    (l2.screen, l2.cursor) = (screen, cursor);
    let api = l2.api;
    l2.profile.observe(api, ui.fe.as_ref(), &bridge.content);
}

fn settled_shell(last: &ShellView, now: ShellView, settled: bool) -> Option<ShellView> {
    let front_end = matches!(now.state, "main_menu" | "menu");
    (settled || !front_end || last.state == now.state && last.view == now.view).then_some(now)
}

fn event_of(ride: &crate::ride::Ride) -> String {
    super::snapshot::mode_name(ride.session.event.setup.event_type).to_string()
}

fn shell_of(ui: &GameUi, ride: Option<&crate::ride::Ride>, level: Option<&LevelGame>, session: bool) -> ShellView {
    let screen = ui.fe.as_ref().map_or(0, |fe| fe.screen);
    let event = ride.map(event_of);
    let port_view = port_view(ui);
    let state = match (level, screen) {
        (_, _) if ui.fe.is_none() || ssx_ui::game::presence::starting(screen) => "boot",
        (_, id::LOADING) => "loading",
        (Some(l), _) if !l.is_up() => "loading",
        (Some(l), _) if l.results_shown() => "results",
        (Some(_), id::PAUSE | id::TUTORIAL_PAUSE) => "paused",
        (Some(_), _) => "ride",
        _ if port_view.is_some() => "menu",
        (None, id::MAIN_MENU) => "main_menu",
        _ => "menu",
    };
    // PORT(choice): a paused ride names the port's own screen over the pause menu too (the HUD's layout screen:
    // "avahudlayoutpause"), so scripts can stay out of its way; the pause menu itself names none.
    let view = match state {
        "menu" => port_view.or_else(|| nav_event(screen).map(|e| e.trim_start_matches("go_to_").to_string())),
        "paused" => port_view,
        _ => None,
    };
    let event = event.filter(|_| matches!(state, "ride" | "paused" | "results"));
    ShellView { state, view, session, event }
}

fn port_view(ui: &GameUi) -> Option<String> {
    let mut leaves: Vec<&str> =
        ui.nav.active_leaves().into_iter().filter(|n| n.starts_with("Ava") && ui.nav.loads_view(n)).collect();
    leaves.sort_unstable();
    leaves.first().map(|n| n.to_ascii_lowercase())
}

fn screen_of(
    window: &Window,
    cursor: &CursorOptions,
    viewport: URect,
    mode: ssx_ui::render::ScaleMode,
) -> (Option<ScreenView>, Option<[f32; 2]>) {
    let (ws, vs) = (window.physical_size(), viewport.size());
    if ws.x == 0 || ws.y == 0 || vs.x == 0 || vs.y == 0 {
        return (None, None);
    }
    let t = ssx_ui::render::overlay::stage_transform((vs.x, vs.y), mode);
    let k = ws.as_vec2() / vs.as_vec2();
    let min = viewport.min.as_vec2();
    let to_window = |x: f32, y: f32| {
        let (a, b) = t.apply(x, y);
        ((a + min.x) * k.x, (b + min.y) * k.y)
    };
    let (sw, sh) = ssx_ui::render::overlay::STAGE;
    let ((x0, y0), (x1, y1)) = (to_window(0.0, 0.0), to_window(sw, sh));
    let screen = ScreenView { width: ws.x, height: ws.y, stage: [x0, y0, x1 - x0, y1 - y0] };
    let at = window.physical_cursor_position().filter(|_| cursor.visible);
    let on_stage = at.and_then(|p| {
        let local = p / k - min;
        let (x, y) = t.inverse()?.apply(local.x, local.y);
        (x.is_finite() && y.is_finite()).then_some([x, y])
    });
    (Some(screen), on_stage)
}

#[cfg(test)]
mod tests {
    use ssx_script::value::NetValue;

    use super::*;

    fn shell(state: &'static str, view: Option<&str>) -> ShellView {
        ShellView { state, view: view.map(str::to_string), session: false, event: None }
    }

    #[test]
    fn a_front_end_state_is_taken_once_the_nav_has_settled() {
        let boot = shell("boot", None);
        assert_eq!(settled_shell(&boot, shell("main_menu", None), false), None);
        let hub = shell("menu", Some("avahub"));
        assert_eq!(settled_shell(&boot, hub.clone(), true), Some(hub.clone()));
        assert_eq!(settled_shell(&hub, shell("loading", None), false), Some(shell("loading", None)));
        assert_eq!(settled_shell(&hub, shell("ride", None), false), Some(shell("ride", None)));
        assert_eq!(settled_shell(&hub, hub.clone(), false), Some(hub));
    }

    fn book_of(root: &std::path::Path, n: usize) -> ssx_script::host::book::SettingsBook {
        use ssx_content::manifest::{ControlKind, SettingControl, SettingsPage};
        let speed = SettingControl {
            name: "speed".into(),
            label: "Speed".into(),
            kind: ControlKind::Slider { min: 0.5, max: 2.0, step: 0.1 },
            default: toml::Value::Float(1.0),
        };
        let book = ssx_script::host::book::SettingsBook::new();
        for k in 0..n {
            let page = SettingsPage { controls: vec![speed.clone()] };
            let owner = ssx_script::host::book::Owner::Game;
            book.add(&format!("p{k}"), page, Some(root), owner, (format!("P{k}"), "0.1.0".into())).unwrap();
        }
        book
    }

    fn speed(v: f64) -> toml::Value {
        toml::Value::Float(v)
    }

    #[test]
    fn a_settings_page_is_kept_with_or_without_a_host() {
        let root = std::env::temp_dir().join(format!("ssx-bevy-modsettings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut s = ModSettings::new(book_of(&root, 2));
        assert!(s.refresh().is_empty());
        assert_eq!(s.pages.len(), 2);
        assert_eq!((s.pages[0].title.as_str(), s.pages[0].values[0].1.as_float()), ("P0", Some(1.0)));
        s.set("p0".into(), "speed".into(), speed(1.3)).unwrap();
        assert!(s.next().is_none(), "no host: nothing waits");
        assert!(s.set("p0".into(), "speed".into(), speed(9.0)).is_err());
        s.refresh();
        assert_eq!(s.pages[0].values[0].1.as_float(), Some(1.3));
        s.host_up();
        s.set("p0".into(), "speed".into(), speed(1.4)).unwrap();
        s.set("p1".into(), "speed".into(), speed(0.7)).unwrap();
        s.set("p0".into(), "speed".into(), speed(1.5)).unwrap();
        let job = |s: &mut ModSettings| match s.next() {
            Some(super::super::worker::Job::Setting { package, name, value }) => Some((package, name, value)),
            _ => None,
        };
        let jobs: Vec<_> = std::iter::from_fn(|| job(&mut s)).collect();
        let want = [("p1", NetValue::Number(0.7)), ("p0", NetValue::Number(1.5))];
        assert_eq!(jobs.len(), 2, "one per setting, the newest value: {jobs:?}");
        for ((package, name, value), (p, v)) in jobs.into_iter().zip(want) {
            assert_eq!((package.as_str(), name.as_str(), value), (p, "speed", v));
        }
        drop(s);
        let mut again = ModSettings::new(book_of(&root, 2));
        again.refresh();
        let values: Vec<_> = again.pages.iter().map(|p| p.values[0].1.as_float()).collect();
        assert_eq!(values, [Some(1.5), Some(0.7)]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_settings_waiting_for_the_host_are_bounded() {
        let root = std::env::temp_dir().join(format!("ssx-bevy-modsettings-bound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut s = ModSettings::new(book_of(&root, MAX_WAITING_SETTINGS + 1));
        s.host_up();
        for k in 0..MAX_WAITING_SETTINGS {
            s.set(format!("p{k}"), "speed".into(), speed(0.6)).unwrap();
        }
        let last = format!("p{MAX_WAITING_SETTINGS}");
        let refused = s.set(last.clone(), "speed".into(), speed(1.7)).unwrap_err();
        assert!(refused.contains("wait for the host"), "{refused}");
        s.set("p0".into(), "speed".into(), speed(1.5)).unwrap();
        s.refresh();
        let value = |name: &str| s.pages.iter().find(|p| p.package == name).map(|p| p.values[0].1.as_float());
        assert_eq!((value("p0"), value("p1"), value(&last)), (Some(Some(1.5)), Some(Some(0.6)), Some(Some(1.0))));
        drop(s);
        let _ = std::fs::remove_dir_all(&root);
    }
}
