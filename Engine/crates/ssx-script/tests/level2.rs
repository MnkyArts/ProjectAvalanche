use std::sync::Arc;
use std::time::Duration;

use ssx_content::ContentId;
use ssx_content::manifest::{ControlKind, Files, Scripts, SettingControl, SettingsPage};
use ssx_script::Limits;
use ssx_script::host::game::state::{MusicOrder, ProfileView, RiderProfileView, ScreenView, ShellView, SongView};
use ssx_script::host::game::{Catalog, ContentMeta, GameFrame};
use ssx_script::host::package::PackageScripts;
use ssx_script::host::{HostConfig, ScriptHost, Side};

fn id(s: &str) -> ContentId {
    s.parse().unwrap()
}

fn package(name: &str, api: u32, src: &str) -> PackageScripts {
    let scripts = Scripts { client: vec!["client/**/*.luau".into()], server: vec![], shared: vec![] };
    let files = [("client/main.luau".to_string(), src.to_string())];
    let limits = HostConfig::new(Side::Client).limits;
    let mut settings = toml::Table::new();
    settings.insert("hud".into(), toml::Value::Boolean(false));
    settings.insert("scale".into(), toml::Value::Float(1.0));
    let mut p = PackageScripts::from_memory(name, Side::Client, &scripts, &Files::default(), settings, &files, &limits)
        .unwrap();
    p.api = api;
    p
}

fn host_with(storage: Option<std::path::PathBuf>) -> ScriptHost {
    let mut c = HostConfig::new(Side::Client);
    let b = &mut c.limits.budgets;
    (b.call, b.call_backstop) = (Limits::MAX_CHECKPOINTS, Duration::from_secs(2));
    (b.chain, b.chain_backstop) = (u64::MAX, Duration::from_secs(4));
    (b.tick, b.tick_checkpoints, b.tick_backstop) = (Duration::from_secs(4), u64::MAX, Duration::from_secs(4));
    c.limits.game.frame_bound = Duration::from_secs(4);
    c.storage_root = storage;
    let h = ScriptHost::new(c).unwrap();
    let mut cat = Catalog::default();
    for m in ["ssx:music/licensed/145", "ava:music/song", "ssx:sound/hud/gate"] {
        cat.ids.insert(id(m), ContentMeta { source: "ssx".into(), layer: "L1 port" });
    }
    h.set_catalog(Arc::new(cat));
    h
}

fn host() -> ScriptHost {
    host_with(None)
}

fn out(h: &ScriptHost, name: &str) -> Vec<String> {
    h.take_output(name).map(|o| o.lines).unwrap_or_default()
}

fn at(t: u64, shell: ShellView) -> GameFrame {
    GameFrame { now: Duration::from_millis(t * 16), shell, ..GameFrame::default() }
}

fn shell(state: &'static str, view: Option<&str>) -> ShellView {
    ShellView { state, view: view.map(str::to_string), ..ShellView::default() }
}

#[test]
fn a_level_1_package_has_exactly_level_1() {
    let h = host();
    let probe = "print(type(game), type(music), type(career), type(getScreen), type(getCursor), type(playSound)) \
                 print(pcall(addEventHandler, 'onClientStateChange', root, function() end)) \
                 print(pcall(playSound, 'move')) \
                 print(pcall(addEvent, 'onClientSongEnd'))";
    h.start(package("one", 1, probe)).unwrap();
    let lines = out(&h, "one");
    assert_eq!(lines[0], "nil\tnil\tnil\tnil\tnil\tfunction");
    assert!(lines[1].starts_with("false") && lines[1].contains("not declared"), "{}", lines[1]);
    assert!(lines[2].starts_with("false"), "{}", lines[2]);
    assert!(lines[3].starts_with("false") && lines[3].contains("host's own event"), "{}", lines[3]);
    h.start(package("two", 2, probe)).unwrap();
    let lines = out(&h, "two");
    assert_eq!(lines[0], "table\ttable\ttable\tfunction\tfunction\tfunction");
    assert_eq!(lines[1], "true\ttrue");
    assert_eq!(lines[2], "true\ttrue");
    assert!(lines[3].starts_with("false") && lines[3].contains("host's own event"), "{}", lines[3]);
    let r = h.frame(at(1, shell("main_menu", None))).unwrap();
    assert_eq!(r.orders.menu_sounds, [("two".to_string(), 0)]);
}

#[test]
fn level_2_libraries_are_read_only() {
    let h = host();
    let probe = "local writes = 0 for _, f in ipairs({function() game.getState = print end, \
                 function() music.play = print end, function() career.x = 1 end, function() rawset(music, 'x', 1) end, \
                 function() json.encode = print end}) do if pcall(f) then writes += 1 end end print('writes', writes)";
    h.start(package("two", 2, probe)).unwrap();
    assert_eq!(out(&h, "two"), ["writes\t0"]);
}

#[test]
fn the_state_change_is_raised_once_per_change() {
    let h = host();
    let src = "addEventHandler('onClientStateChange', root, function(new, old) \
                 local s = game.getState() print(new, old, s.view, s.session, s.event) end)";
    h.start(package("watch", 2, src)).unwrap();
    h.frame(at(1, shell("boot", None))).unwrap();
    h.frame(at(2, shell("main_menu", None))).unwrap();
    h.frame(at(3, shell("main_menu", None))).unwrap();
    h.frame(at(4, shell("menu", Some("settings")))).unwrap();
    h.frame(at(5, shell("menu", Some("explorerange")))).unwrap();
    let ride = ShellView { event: Some("race".into()), session: true, ..shell("ride", None) };
    h.frame(at(6, ride)).unwrap();
    assert_eq!(
        out(&h, "watch"),
        [
            "main_menu\tboot\tnil\tfalse\tnil",
            "menu\tmain_menu\tsettings\tfalse\tnil",
            "menu\tmenu\texplorerange\tfalse\tnil",
            "ride\tmenu\tnil\ttrue\trace",
        ]
    );
}

#[test]
fn screen_cursor_and_profile_are_the_frames() {
    let h = host();
    let src = "addEventHandler('onClientRender', root, function() \
                 local s, c, p = getScreen(), getCursor(), career.getProfile() \
                 if not s then print('none', c, p) return end \
                 print(s.width, s.height, s.stageX, s.stageY, s.stageWidth, s.stageHeight, c.x, c.y) \
                 print(p.credits, #p.riders, p.riders[1].id, p.riders[1].name, p.riders[1].xp, p.riders[1].level, p.items[1]) \
                 p.credits = 0 print(career.getProfile().credits) end)";
    h.start(package("look", 2, src)).unwrap();
    h.frame(at(1, shell("main_menu", None))).unwrap();
    let profile = ProfileView {
        credits: 125_000,
        riders: vec![RiderProfileView { id: id("ssx:character/elise"), name: "Elise".into(), xp: 4200, level: 3 }],
        items: vec![id("ssx:board/b01")],
        made: Vec::new(),
    };
    let wide = GameFrame {
        screen: Some(ScreenView { width: 2560, height: 1080, stage: [320.0, 0.0, 1920.0, 1080.0] }),
        cursor: Some([640.0, 360.0]),
        profile: Some(Arc::new(profile)),
        ..at(2, shell("main_menu", None))
    };
    h.frame(wide).unwrap();
    assert_eq!(
        out(&h, "look"),
        [
            "none\tnil\tnil",
            "2560\t1080\t320\t0\t1920\t1080\t640\t360",
            "125000\t1\tssx:character/elise\tElise\t4200\t3\tssx:board/b01",
            "125000",
        ]
    );
}

#[test]
fn the_music_player_orders_caps_and_end() {
    let h = host();
    let src = "print(music.pause()) print(pcall(music.play, 'ava:music/none')) print(pcall(music.play, 'ssx:sound/hud/gate')) \
               print(music.play('ava:music/song', {from = 30, fade = 2})) print(music.seek(45)) print(music.setVolume(0.5)) \
               for i = 1, 3 do music.play('ssx:music/licensed/145') end print(pcall(music.play, 'ava:music/song')) \
               addEventHandler('onClientSongEnd', root, function(id) print('end', id, music.getState()) end) \
               addEventHandler('onClientRender', root, function() local s = music.getState() \
                 if s then print(s.id, s.position, s.length, s.playing, s.volume, s.held) end end)";
    h.start(package("dj", 2, src)).unwrap();
    h.start(package("other", 2, "addEventHandler('onClientSongEnd', root, function() print('not mine') end)")).unwrap();
    let lines = out(&h, "dj");
    assert_eq!(lines[0], "false", "no song yet: nothing to pause");
    assert!(lines[1].starts_with("false") && lines[1].contains("no source provides it"), "{}", lines[1]);
    assert!(lines[2].starts_with("false") && lines[2].contains("not a music id"), "{}", lines[2]);
    assert_eq!(lines[3..6], ["true", "true", "true"]);
    assert!(lines[6].starts_with("false") && lines[6].contains("at most 4"), "{}", lines[6]);
    let song = SongView {
        package: "dj".into(),
        id: id("ssx:music/licensed/145").into(),
        position: 12.5,
        length: 240.0,
        playing: true,
        volume: 0.5,
        held: false,
    };
    let r = h.frame(GameFrame { song: Some(song), ..at(1, shell("main_menu", None)) }).unwrap();
    let play = MusicOrder::Play { package: "dj".into(), id: id("ava:music/song").into(), from: 30.0, fade: 2.0 };
    assert_eq!(r.orders.music_player[0], play);
    assert_eq!(r.orders.music_player[1], MusicOrder::Seek { package: "dj".into(), seconds: 45.0 });
    assert_eq!(r.orders.music_player.len(), 6);
    assert_eq!(out(&h, "dj"), ["ssx:music/licensed/145\t12.5\t240\ttrue\t0.5\tfalse"]);
    let ended = GameFrame {
        song_ended: Some(("dj".into(), id("ssx:music/licensed/145").into())),
        ..at(2, shell("main_menu", None))
    };
    h.frame(ended).unwrap();
    assert_eq!(out(&h, "dj"), ["end\tssx:music/licensed/145\tnil"]);
    assert!(out(&h, "other").is_empty());
    h.start(package("again", 2, "print(music.play('ava:music/song'))")).unwrap();
    assert_eq!(out(&h, "again"), ["true"]);
    h.stop("again", "test");
    let r = h.frame(at(3, shell("main_menu", None))).unwrap();
    assert_eq!(r.orders.music_player, [MusicOrder::Stop { package: "again".into(), fade: 0.0 }]);
}

fn page(scale_max: f64) -> SettingsPage {
    let control = |name: &str, label: &str, kind, default| SettingControl {
        name: name.into(),
        label: label.into(),
        kind,
        default,
    };
    SettingsPage {
        controls: vec![
            control("hud", "Show the HUD", ControlKind::Toggle, toml::Value::Boolean(false)),
            control(
                "scale",
                "Scale",
                ControlKind::Slider { min: 0.5, max: scale_max, step: 0.25 },
                toml::Value::Float(1.0),
            ),
        ],
    }
}

#[test]
fn the_players_settings_are_read_over_the_manifests() {
    let root = std::env::temp_dir().join(format!("ssx-script-level2-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let h = host_with(Some(root.clone()));
    let src = "print(get('hud'), get('scale')) \
               addEventHandler('onClientSettingChange', root, function(n, v) print('changed', n, v, get(n)) end)";
    let with_page = |max| {
        let mut p = package("opts", 2, src);
        p.settings_ui = Some(page(max));
        p
    };
    h.start(with_page(2.0)).unwrap();
    h.start(package("plain", 2, "addEventHandler('onClientSettingChange', root, function() print('not mine') end)"))
        .unwrap();
    assert_eq!(out(&h, "opts"), ["false\t1"]);
    h.set_setting("opts", "scale", &toml::Value::Float(1.5)).unwrap();
    assert!(h.set_setting("opts", "scale", &toml::Value::Float(1.6)).unwrap_err().contains("step"));
    assert!(h.set_setting("opts", "scale", &toml::Value::Float(f64::NAN)).is_err());
    assert!(h.set_setting("opts", "hud", &toml::Value::Integer(1)).is_err());
    assert!(h.set_setting("opts", "nope", &toml::Value::Boolean(true)).is_err());
    assert!(h.set_setting("plain", "hud", &toml::Value::Boolean(true)).unwrap_err().contains("no settings page"));
    assert_eq!(out(&h, "opts"), ["changed\tscale\t1.5\t1.5"]);
    assert!(out(&h, "plain").is_empty());
    let pages = h.settings_pages();
    assert_eq!(pages.len(), 1);
    let want = [("hud".to_string(), toml::Value::Boolean(false)), ("scale".to_string(), toml::Value::Float(1.5))];
    assert_eq!(pages[0].values, want);
    h.stop("opts", "restart");
    h.start(with_page(2.0)).unwrap();
    assert_eq!(out(&h, "opts"), ["false\t1.5"]);
    assert!(root.join("opts/settings.bin").is_file());
    h.stop("opts", "restart");
    h.start(with_page(1.25)).unwrap();
    assert_eq!(out(&h, "opts"), ["false\t1"], "1.5 is beyond the changed page's slider");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_package_brought_to_the_front_draws_over_the_others() {
    let h = host();
    let draws = |front: bool| {
        let call = if front { "print(draw.toFront())" } else { "" };
        format!("addEventHandler('onClientRender', root, function() draw.rect(0, 0, 1, 1, 0) end) {call}")
    };
    let order = |t: u64| -> Vec<String> {
        let r = h.frame(at(t, shell("menu", None))).unwrap();
        r.orders.draws.unwrap_or_default().into_iter().map(|(p, _)| p).collect()
    };
    h.start(package("first", 2, &draws(false))).unwrap();
    h.start(package("second", 2, &draws(false))).unwrap();
    assert_eq!(order(1), ["first", "second"]);
    h.start(package("front", 2, &draws(true))).unwrap();
    assert_eq!(out(&h, "front"), ["true"]);
    h.stop("front", "test");
    h.start(package("again", 2, &draws(false))).unwrap();
    assert_eq!(order(2), ["first", "second", "again"], "a stopped package's place at the front is let go");
    h.stop("again", "test");
    h.stop("second", "test");
    h.start(package("second", 2, &draws(false))).unwrap();
    h.start(package("third", 2, &draws(false))).unwrap();
    h.stop("first", "test");
    h.start(package("first", 2, &draws(true))).unwrap();
    assert_eq!(order(3), ["second", "third", "first"]);
    h.start(package("zeroth", 2, &draws(false))).unwrap();
    assert_eq!(order(4), ["second", "third", "zeroth", "first"], "the front package still over a newer one");
}
