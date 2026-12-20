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
        generated: Vec::new(),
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
               print(music.setVolume(1.5)) print(pcall(music.setVolume, 1.6)) \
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
    assert_eq!(lines[3..7], ["true"; 4], "a volume of 1.5, past the licensed songs' level, too");
    assert!(lines[7].starts_with("false") && lines[7].contains("a number in 0..1.5"), "past the bound: {}", lines[7]);
    assert!(lines[8].starts_with("false") && lines[8].contains("at most 4"), "{}", lines[8]);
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
    assert_eq!(r.orders.music_player[3], MusicOrder::Volume { package: "dj".into(), volume: 1.5 });
    assert_eq!(r.orders.music_player.len(), 7);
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

fn drawn_by(h: &ScriptHost, t: u64) -> Vec<String> {
    let r = h.frame(at(t, shell("menu", None))).unwrap();
    r.orders.draws.unwrap_or_default().into_iter().map(|(p, _)| p).collect()
}

#[test]
fn the_package_brought_to_the_front_draws_over_the_others() {
    let h = host();
    let draws = |front: bool| {
        let call = if front { "print(draw.toFront())" } else { "" };
        format!(
            "addEventHandler('onClientRender', root, function() draw.rect(0, 0, 1, 1, 0) draw.rect(1, 1, 1, 1, 0) end) \
             {call}"
        )
    };
    h.start(package("first", 2, &draws(false))).unwrap();
    h.start(package("second", 2, &draws(false))).unwrap();
    assert_eq!(drawn_by(&h, 1), ["first", "first", "second", "second"]);
    h.start(package("front", 2, &draws(true))).unwrap();
    assert_eq!(out(&h, "front"), ["true"]);
    h.stop("front", "test");
    h.start(package("again", 2, &draws(false))).unwrap();
    assert_eq!(
        drawn_by(&h, 2),
        ["first", "first", "second", "second", "again", "again"],
        "a stopped package's place let go"
    );
    h.stop("again", "test");
    h.stop("second", "test");
    h.start(package("second", 2, &draws(false))).unwrap();
    h.start(package("third", 2, &draws(false))).unwrap();
    h.stop("first", "test");
    h.start(package("first", 2, &draws(true))).unwrap();
    assert_eq!(drawn_by(&h, 3), ["second", "second", "third", "third", "first", "first"]);
    h.start(package("zeroth", 2, &draws(false))).unwrap();
    let want = ["second", "second", "third", "third", "zeroth", "zeroth", "first", "first"];
    assert_eq!(drawn_by(&h, 4), want, "the front package over a newer one");
    for p in ["second", "third", "zeroth", "first"] {
        h.stop(p, "test");
    }
    let later = "local n = 0 addEventHandler('onClientRender', root, function() n = n + 1 draw.rect(0, 0, 1, 1, 0) \
                 if n == 2 then draw.toFront() end end)";
    h.start(package("later", 2, later)).unwrap();
    h.start(package("plain", 2, &draws(false))).unwrap();
    assert_eq!(drawn_by(&h, 5), ["later", "plain", "plain"]);
    assert_eq!(drawn_by(&h, 6), ["plain", "plain", "later"]);
    h.start(package("old", 1, "print(draw.toFront)")).unwrap();
    assert_eq!(out(&h, "old"), ["nil"], "level 1 keeps its draw library");
}

#[test]
fn a_package_hides_the_games_song_card_while_it_says_so_and_runs() {
    let h = host();
    let hidden = |t: u64| h.frame(at(t, shell("menu", None))).unwrap().orders.hide_song_card;
    assert!(!hidden(1));
    h.start(package("player", 2, "print(music.hideGameCard(true))")).unwrap();
    assert_eq!(out(&h, "player"), ["true"]);
    assert!(hidden(2));
    assert!(hidden(3), "held with every frame, not once");
    h.start(package("other", 2, "music.hideGameCard(false)")).unwrap();
    assert!(hidden(4), "another package letting go changes nothing");
    h.start(package("second", 2, "music.hideGameCard(true)")).unwrap();
    h.stop("player", "test");
    assert!(hidden(5), "the other holder still holds it");
    h.stop("second", "test");
    assert!(!hidden(6), "let go as the last holder stops");
    h.start(package("toggle", 2, "music.hideGameCard(true) music.hideGameCard(false)")).unwrap();
    assert!(!hidden(7));
    h.start(package("old", 1, "print(music)")).unwrap();
    assert_eq!(out(&h, "old"), ["nil"]);
}

#[test]
fn a_package_holds_the_menus_own_music_silent_while_it_says_so_and_runs() {
    let h = host();
    let off = |t: u64| h.frame(at(t, shell("menu", None))).unwrap().orders.menu_music_off;
    assert!(!off(1));
    h.start(package("player", 2, "print(music.setGameMenuMusic(false))")).unwrap();
    assert_eq!(out(&h, "player"), ["true"]);
    assert!(off(2));
    assert!(off(3), "held with every frame, not once");
    h.start(package("other", 2, "music.setGameMenuMusic(true)")).unwrap();
    assert!(off(4), "another package wanting it changes nothing");
    h.start(package("second", 2, "music.setGameMenuMusic(false)")).unwrap();
    h.stop("player", "test");
    assert!(off(5), "the other holder still holds it");
    h.stop("second", "test");
    assert!(!off(6), "back as the last holder stops");
    h.start(package("toggle", 2, "music.setGameMenuMusic(false) music.setGameMenuMusic(true)")).unwrap();
    assert!(!off(7));
    h.start(package("wrong", 2, "print(pcall(music.setGameMenuMusic, 0)) print(pcall(music.setGameMenuMusic))"))
        .unwrap();
    assert!(out(&h, "wrong").iter().all(|l| l.starts_with("false")), "a boolean and nothing else");
    assert!(!off(8));
}

#[test]
fn a_level_2_text_carries_its_band_and_level_1_keeps_its_options() {
    use ssx_script::host::game::Draw;
    let h = host();
    h.start(package(
        "band",
        2,
        r#"
        addEventHandler("onClientRender", root, function()
            draw.text("ticker", 100, 40, nil, { size = 20, clipX = 120, clipW = 300 })
            draw.text("plain", 100, 80)
            print(pcall(draw.text, "one edge", 0, 0, nil, { clipX = 10 }))
            print(pcall(draw.text, "wide", 0, 0, nil, { clipX = 0, clipW = -1 }))
        end)
        "#,
    ))
    .unwrap();
    h.start(package(
        "old",
        1,
        r#"
        addEventHandler("onClientRender", root, function()
            print(pcall(draw.text, "old", 0, 0, nil, { clipX = 0, clipW = 10 }))
            print(draw.text("old", 0, 0, nil, { size = 12 }))
        end)
        "#,
    ))
    .unwrap();
    let r = h.frame(at(1, shell("menu", None))).unwrap();
    let draws = r.orders.draws.unwrap_or_default();
    let clips: Vec<(String, Option<[f32; 2]>)> = draws
        .iter()
        .filter_map(|(_, d)| match d {
            Draw::Text { text, clip, .. } => Some((text.clone(), *clip)),
            _ => None,
        })
        .collect();
    assert_eq!(clips, [("ticker".to_string(), Some([120.0, 300.0])), ("plain".into(), None), ("old".into(), None)]);
    let band = out(&h, "band");
    assert!(band[0].starts_with("false") && band[0].contains("together"), "{band:?}");
    assert!(band[1].starts_with("false") && band[1].contains("clipW"), "{band:?}");
    let old = out(&h, "old");
    assert!(old[0].starts_with("false") && old[0].contains("clipX"), "{old:?}");
    assert_eq!(old[1], "true");
}

fn keyed(t: u64, keys: &[(&'static str, bool)], open: bool, released: u32) -> GameFrame {
    use ssx_script::host::game::{KeyEvent, MenuKeysFrame};
    GameFrame {
        keys: keys.iter().map(|&(key, down)| KeyEvent { key, down, released }).collect(),
        menu_keys: MenuKeysFrame { riding: false, open, ride: false, released },
        ..at(t, shell("menu", None))
    }
}

#[test]
fn a_package_holds_the_menu_keys_only_in_answer_to_the_player() {
    let h = host();
    let menu = r#"
        addEventHandler("onClientKey", root, function(key, down)
            if down then print("key", key, captureMenuKeys(true)) end
        end)
        addEventHandler("onClientRender", root, function()
            local held, why = captureMenuKeys(true)
            if not held then print("render", why) end
        end)
    "#;
    let held = |f: GameFrame| h.frame(f).unwrap().orders.menu_keys;
    let greedy = "addEventHandler('onClientRender', root, function() print(captureMenuKeys(true)) end)";
    h.start(package("greedy", 2, greedy)).unwrap();
    assert_eq!(held(keyed(0, &[("g", true), ("g", false)], true, 0)), None);
    assert!(out(&h, "greedy")[0].starts_with("false\tonly in answer to the player"));
    h.stop("greedy", "test");
    h.start(package("menu", 2, menu)).unwrap();
    assert_eq!(held(keyed(1, &[], true, 0)), None, "asked every frame, never answering the player");
    let lines = out(&h, "menu");
    assert!(lines[0].starts_with("render\tonly in answer to the player"), "{lines:?}");
    assert_eq!(held(keyed(2, &[("up", true), ("pad_menu", true), ("mouse1", true)], true, 0)), None);
    assert!(out(&h, "menu").iter().any(|l| l.starts_with("key\tup\tfalse\tonly in answer to the player")));
    assert_eq!(held(keyed(3, &[("f5", true)], true, 0)), Some(0), "F5 is no menu input");
    assert!(out(&h, "menu").contains(&"key\tf5\ttrue\tnil".to_string()));
    assert_eq!(held(keyed(4, &[], true, 0)), Some(0), "held with every frame");
    h.start(package("other", 2, "captureMenuKeys(false)")).unwrap();
    assert_eq!(held(keyed(5, &[], true, 0)), Some(0), "another package letting go changes nothing");
    assert_eq!(held(keyed(6, &[], true, 1)), None);
    assert_eq!(held(keyed(7, &[], true, 1)), None);
    assert_eq!(held(keyed(8, &[("g", true)], true, 1)), Some(1), "the player asked again");
    assert_eq!(held(keyed(9, &[("g", false)], false, 1)), None);
    let _ = out(&h, "menu");
    assert_eq!(held(keyed(10, &[("g", true)], false, 1)), None);
    assert!(out(&h, "menu").iter().any(|l| l.starts_with("key\tg\tfalse\tthe game's screens are not up")));
    assert_eq!(held(keyed(11, &[], true, 1)), None, "closed: still the game's");
    assert_eq!(held(keyed(12, &[("1", true)], true, 1)), Some(1));
    h.stop("menu", "test");
    assert_eq!(held(keyed(13, &[], true, 1)), None, "let go as the package stops");
    h.start(package("old", 1, "print(captureMenuKeys)")).unwrap();
    assert_eq!(out(&h, "old"), ["nil"]);
}

#[test]
fn a_sticks_click_opens_a_packages_menu_as_it_goes_down_or_comes_up() {
    for on in ["true", "false"] {
        let h = host();
        let src = format!(
            "addEventHandler('onClientKey', root, function(key, down) if down == {on} then captureMenuKeys(true) end end)"
        );
        h.start(package("menu", 2, &src)).unwrap();
        let held = |f: GameFrame| h.frame(f).unwrap().orders.menu_keys;
        assert_eq!(held(keyed(0, &[("pad_a", true), ("pad_a", false)], true, 0)), None, "the menus' own button");
        assert_eq!(held(keyed(1, &[("pad_rs", on == "true")], true, 0)), Some(0), "down: {on}");
    }
}

#[test]
fn a_package_holds_the_keys_in_a_ride_and_a_servers_does_not() {
    let menu = r#"
        addEventHandler("onClientKey", root, function(key, down)
            if down then print(key, captureMenuKeys(true)) end
        end)
    "#;
    let in_ride = |t: u64, keys: &[(&'static str, bool)], riding: bool, released: u32| {
        let mut f = keyed(t, keys, true, released);
        (f.menu_keys.riding, f.menu_keys.ride) = (riding, true);
        f
    };
    let h = host();
    h.start(package("own", 2, menu)).unwrap();
    let held = |h: &ScriptHost, f: GameFrame| h.frame(f).unwrap().orders.menu_keys;
    assert_eq!(held(&h, in_ride(1, &[("up", true), ("k", true)], true, 1)), None);
    assert_eq!(out(&h, "own"), [""; 0], "the ride's keys are the ride's");
    assert_eq!(held(&h, in_ride(2, &[("f5", true)], true, 1)), Some(1));
    assert_eq!(held(&h, in_ride(3, &[("up", true)], false, 1)), Some(1));
    assert_eq!(out(&h, "own"), ["f5\ttrue\tnil", "up\ttrue\tnil"], "held: the ride's keys are the package's");
    let mut late = keyed(4, &[("f5", true)], true, 1);
    late.menu_keys.released = 2;
    assert_eq!(held(&h, late), None);
    assert!(out(&h, "own")[0].starts_with("f5\tfalse\tonly in answer to the player"));
    assert_eq!(held(&h, keyed(5, &[("f5", true)], true, 2)), Some(2), "a press after it");

    let dir = std::env::temp_dir().join(format!("ssx-script-level2-ride-keys-{}", std::process::id()));
    let h = host();
    h.start_server_resource(package("srv", 2, menu), &dir).unwrap();
    for riding in [true, false] {
        assert_eq!(held(&h, in_ride(1, &[("f5", true), ("f5", false)], riding, 0)), None);
        let lines = out(&h, "srv");
        assert_eq!(lines, ["f5\tfalse\ta server's resource does not take the keys in a ride or on its pause menu"]);
    }
    assert_eq!(held(&h, keyed(2, &[("f5", true)], true, 0)), Some(0), "the menus between two levels");
    assert_eq!(held(&h, in_ride(3, &[], true, 1)), None, "the next ride: let go");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn level_2_keys_reach_level_2_packages_only() {
    use ssx_script::host::game::{KeyEvent, MenuKeysFrame};
    let h = host();
    let listen = r#"
        addEventHandler("onClientKey", root, function(key, down) print(key, down) end)
    "#;
    h.start(package("one", 1, &format!("{listen} print(pcall(bindKey, 'up', 'down', print))"))).unwrap();
    h.start(package("two", 2, &format!("{listen} bindKey('mouse1', 'up', function(k, s) print('bind', k, s) end)")))
        .unwrap();
    let one = out(&h, "one");
    assert!(one[0].starts_with("false") && one[0].contains("\"up\""), "{one:?}");
    let keys = [("f5", true), ("up", true), ("mouse1", true), ("mouse1", false), ("wheel_up", true)];
    h.frame(keyed(1, &keys, true, 0)).unwrap();
    assert_eq!(out(&h, "one"), ["f5\ttrue"]);
    assert_eq!(
        out(&h, "two"),
        ["f5\ttrue", "up\ttrue", "mouse1\ttrue", "bind\tmouse1\tup", "mouse1\tfalse", "wheel_up\ttrue"]
    );
    let riding = |t: u64, keys: &[(&'static str, bool)]| GameFrame {
        keys: keys.iter().map(|&(key, down)| KeyEvent { key, down, released: 0 }).collect(),
        menu_keys: MenuKeysFrame { riding: true, open: true, ride: true, released: 0 },
        ..at(t, shell("ride", None))
    };
    h.frame(riding(2, &[("up", false), ("w", true), ("pad_a", true), ("mouse3", true), ("del", true)])).unwrap();
    assert_eq!(out(&h, "two"), ["up\tfalse", "mouse3\ttrue", "del\ttrue"]);
}
