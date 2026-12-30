#![cfg_attr(windows, windows_subsystem = "windows")]

mod account;
mod account_words;
mod app;
mod args;
mod art;
mod backup;
mod catalog;
mod command;
mod content_screen;
mod copy_in;
mod data_folder;
mod data_place;
mod data_state;
mod dev_fill;
mod display;
mod dlc_list;
mod folder_words;
mod frame_log;
mod gpu;
mod host;
mod hosting_screen;
mod input;
mod install_notes;
mod install_offer;
mod jobs;
mod language;
mod link_handler;
mod main_screen;
mod markdown;
mod masters;
mod menu_entry;
mod mod_icons;
mod mod_list;
mod mods_browse;
mod mods_entries;
mod mods_index;
mod mods_plan;
mod mods_record;
mod mods_reset;
mod news;
mod pad_names;
mod pads;
mod play_screen;
mod prepare;
mod profile_list;
#[cfg(test)]
mod recomplauncher;
mod retired;
mod settings;
mod settings_flow;
mod settings_screen;
mod setup_flow;
mod setup_offer;
mod skip;
mod system_trash;
mod tu_download;
mod tu_list;
mod tu_words;
mod tuner_page;
mod ui;
mod uninstall;
mod update;
mod update_flow;
mod update_screen;
mod updater;
mod window_place;
#[cfg(windows)]
mod window_windows;
mod words;

use std::ffi::OsString;
use std::path::Path;

use eframe::egui;
use ssx_core::output::{Keep, Stream};

use crate::ui::MenuItem;

// PORT(choice): 1280 × 800 points, the Steam Deck's screen and the approved mockup's `.win`. The console had no
// launcher.
const DEFAULT_WINDOW: [f32; 2] = [1280.0, 800.0];

// PORT(choice): 2 for a refused command line or link start (as before), 3 for an app folder that cannot be used (the
// game's code for it too), so RecompLauncher's exit_codes and a script tell them apart. The console's dashboard
// started the game.
pub mod exit {
    pub const REFUSED: i32 = 2;
    pub const APP_FOLDER: i32 = 3;
}

fn texts(words: &[OsString]) -> Result<Vec<String>, String> {
    words.iter().map(|w| w.clone().into_string()).collect::<Result<_, _>>().map_err(|w| {
        format!("{}: a word of the command line that is not UTF-8", ssx_core::text::shown(&w.to_string_lossy()))
    })
}

fn main() -> eframe::Result {
    ssx_core::self_check::answer();
    ssx_core::program_build!();
    let started = std::time::Instant::now();
    let words: Vec<OsString> = std::env::args_os().skip(1).collect();
    if words.first().is_some_and(|w| w.to_str() == Some("--apply-update")) {
        match texts(&words[1..]) {
            Ok(rest) => std::process::exit(update::install::helper(&rest)),
            Err(e) => {
                ssx_core::eprintln!("error: {e}");
                std::process::exit(exit::REFUSED);
            }
        }
    }
    if let Some(code) = uninstall::answer(&words) {
        std::process::exit(code);
    }
    if updater::IN_USE && words.first().is_some_and(|w| w.to_str() == Some(updater::start::HELPER)) {
        let code = texts(&words[1..]).map_or(exit::REFUSED, |rest| updater::start::helper(&rest));
        std::process::exit(code);
    }
    let args = if link_handler::link_start_asked(&words) {
        match texts(&words).and_then(|t| link_handler::link_start(&t)) {
            Ok(link) if handed_over(&link) => std::process::exit(0),
            Ok(link) => args::Args { link: Some(link), ..Default::default() },
            Err(reason) => {
                ssx_core::eprintln!("error: the link was not opened: {reason}");
                refused("This link was not opened", reason, LINK_NOTE);
                std::process::exit(exit::REFUSED);
            }
        }
    } else {
        match args::Args::parse(&words) {
            Ok(args) => args,
            Err(e) => {
                ssx_core::eprintln!("error: {e}");
                std::process::exit(exit::REFUSED);
            }
        }
    };
    if args.help || args.version {
        let text = match args.help {
            true => args::usage(),
            false => format!("project-avalanche {}\n", ssx_core::build::shown()),
        };
        let code = match ssx_core::output::line(Stream::Out, Keep::Always, text.into_bytes()) {
            Ok(()) => 0,
            Err(e) => {
                ssx_core::eprintln!("error: the text was not printed: {e}");
                1
            }
        };
        std::process::exit(code);
    }
    #[cfg(ssx_update_test_server)]
    ssx_assets::app_folder::dev::as_with_the_new_updater();
    if args.update_status {
        std::process::exit(updater::status::answer());
    }
    updater::start::at_start();
    if args.prepare {
        std::process::exit(prepare::run(args.game.as_deref()));
    }
    let folder = match ssx_assets::app_folder::checked() {
        Ok(folder) => folder,
        Err(e) => {
            ssx_core::eprintln!("error: {e}");
            if !args.print && args.dump_art.is_none() {
                refused("The app folder cannot be used", e.to_string(), APP_FOLDER_NOTE);
            }
            std::process::exit(exit::APP_FOLDER);
        }
    };
    for note in &folder.ignored {
        ssx_core::eprintln!("note: {note}");
    }
    update::install::cleanup_leftovers();
    install_notes::at_start(folder);
    if !args.print && args.dump_art.is_none() {
        if let Some(offer) = copy_in::offer_for(folder) {
            match copy_in::ask(offer, folder.source, args.screenshot.clone()) {
                copy_in::Answer::Closed => std::process::exit(0),
                copy_in::Answer::Copied | copy_in::Answer::Empty => {
                    if let Err(e) = ssx_assets::app_folder::backup::without(&folder.path) {
                        ssx_core::eprintln!("note: {e}");
                    }
                }
            }
        }
        if !backup::at_start(&folder.path, args.restore_backup.as_deref(), args.screenshot.clone()) {
            std::process::exit(0);
        }
        dev_fill::at_start(folder);
    }
    let mut settings = settings::Settings::load();
    if let Some(note) = masters::old_member_note(settings.old_masters) {
        ssx_core::eprintln!("note: {note}");
    }
    if let Some(note) = retired::objects_note(settings.old_objects) {
        ssx_core::eprintln!("note: {note}");
    }
    if args.print {
        std::process::exit(print(&settings));
    }
    if let Some(dir) = &args.dump_art {
        std::process::exit(dump_art(&settings, dir));
    }
    if args.screenshot.is_none() {
        links_at_start(&settings);
    }
    let mut data_state = settings.data_state();
    let mut back = skip::Back::default();
    if args.link.is_none() {
        back.once = ssx_assets::launcher_start::take(&folder.path);
    }
    if skip::due(&args, &settings, &back, &data_state) && skip::has_title_update(&settings, &folder.path) {
        match skip::play(&settings) {
            Some(asked) => back = asked,
            None => std::process::exit(0),
        }
        settings = settings::Settings::load();
        data_state = settings.data_state();
    }
    let gallery = art::Gallery::start(app::art_request(&settings, data_state.playable()));
    // PORT(choice): the launcher's window has no system title bar; it draws its own (`ui::titlebar`: minimize,
    // maximize / restore, close, the move and resize areas), the user's request of 2026-11-20; a launcher is the
    // port's own, the console had none.
    // (as the player left it: its size, its place (`window_place`, once the window is made) and maximized state;
    // `--window`, the checks', sets its pixels instead and nothing is restored)
    let remembered = settings.launcher_window.filter(|w| args.window.is_none() && w.size().is_some());
    let size = remembered.and_then(|w| w.size()).unwrap_or(DEFAULT_WINDOW);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Project Avalanche")
        .with_app_id("project-avalanche")
        .with_decorations(false)
        .with_transparent(ui::corners::OURS)
        .with_inner_size(args.window.unwrap_or(size))
        .with_maximized(remembered.is_some_and(|w| w.maximized));
    if args.window.is_none() {
        viewport = viewport.with_min_inner_size(settings::WINDOW_MIN);
    }
    let options = gpu::native_options(viewport);
    eframe::run_native(
        "Project Avalanche",
        options,
        Box::new(move |cc| {
            ui::theme::install(&cc.egui_ctx);
            ui::backdrop::warm_up();
            if ui::corners::OURS
                && let Some(render_state) = cc.wgpu_render_state.as_ref()
            {
                ui::corners::install(render_state);
            }
            if ui::style::steam_deck() {
                ui::css::set_min_text(ui::style::DECK_MIN_TEXT);
            }
            let at_start = settings.check_at_start || update::managed_by_recomplauncher();
            let asked = back.once == Some(ssx_assets::launcher_start::Once::Update);
            let check = asked || !args.no_update_check && update::auto_check_enabled() && at_start;
            let mut app =
                app::Launcher::new(&cc.egui_ctx, settings, args.screenshot.clone(), gallery, check, data_state);
            if let Some(page) = args.start_page() {
                app.go(page);
            }
            if args.opens_setup() {
                app.go_to_setup();
            }
            if let Some(tab) = args.start_tab() {
                app.open_tab(tab);
            }
            if args.hover.as_deref() == Some(MenuItem::Exit.name()) {
                app.cursor = MenuItem::Exit;
            }
            app.forced_hover = args.hover.clone();
            app.window_pixels = args.window;
            app.scripted_keys = args.keys.iter().cloned().collect();
            app.nav_dump = args.nav_dump.clone();
            let news = args.news.clone().filter(|_| app.settings.news);
            let website = args.news.is_none() && args.state.is_none();
            app.redesign = ui::shell::Redesign::new(news, args.state);
            if website {
                let place = news::reader::Place::website(&app.app_dir, args.screenshot.is_some());
                app.redesign.reader = news::reader::Reader::new(place);
            }
            if let Some(open) = args.open {
                app.open_at_start(&cc.egui_ctx, open);
            }
            if let Some(query) = &args.query {
                app.redesign.settings.query = query.clone();
                app.redesign.settings.results = true;
            }
            app.layout_dump = args.layout_dump.clone();
            if let Some(path) = &args.frame_log {
                match frame_log::FrameLog::create(path) {
                    Ok(log) => app.frame_log = Some(log),
                    Err(e) => ssx_core::eprintln!("error: --frame-log {}: {e}", path.display()),
                }
            }
            if app.layout_dump.is_some() {
                ui::css::start_dump(&cc.egui_ctx);
            }
            app.fit_window = args.window.is_none();
            app.remember_window = args.window.is_none() && args.screenshot.is_none();
            #[cfg(windows)]
            if let Some(window) = cc.winit_window() {
                window_windows::install(window, &cc.egui_ctx);
            }
            if let Some(left) = remembered {
                if let (Some(window), Some(at)) = (cc.winit_window(), left.at) {
                    window_place::restore(window, at, left.maximized);
                }
                app.window_seen = Some(left);
            }
            app.scripted_pad = args.pad.iter().copied().collect();
            app.scripted_clicks = args.clicks.iter().copied().collect();
            app.scroll = args.scroll;
            app.timing = std::env::var_os("PROJECT_AVALANCHE_TIMING").map(|_| started);
            app.auto_extract = args.extract;
            app.shot_after_setup = args.after_setup;
            app.shot_during_install = args.during_install;
            app.auto_launch = args.launch;
            app.auto_launch_pending = args.launch;
            let (game_link, mod_link, link_plays) = link_start(args.link.as_deref());
            app.auto_play_pending = args.play && back == skip::Back::default() || link_plays;
            app.flow.asked = asked;
            app.launch_error = back.error;
            app.viewer = back.ended.map(|ended| jobs::Viewer::after(&cc.egui_ctx, ended, jobs::GAME_LOG));
            app.link = game_link;
            app.mod_link = args.mod_name.clone().or(mod_link);
            app.host.script = args.host.iter().copied().collect();
            app.install_offer = install_offer::Offer::at_start(
                &cc.egui_ctx,
                app.settings.setup_offer_left,
                args.installed_from.clone(),
            );
            if let Some(package) = &args.install {
                app.mods.start_install(&cc.egui_ctx, settings::app_dir(), package.clone(), false);
            }
            if let Some(package) = &args.dlc_install {
                let root = crate::dlc_list::DlcPage::root(&settings::app_dir());
                let big = app.data_ready.then(|| app.settings.big_root());
                app.dlc.start_install(&cc.egui_ctx, root, big, package.clone(), false);
            }
            if let Some(file) = &args.tuner_install {
                let store = ssx_assets::profiles::Store::new(settings::app_dir());
                let root = crate::tuner_page::TunerPage::root(&settings::app_dir());
                match store.open() {
                    Ok(opened) => {
                        let to = crate::tuner_page::Target { store, id: opened.list.active };
                        let data = app.tuner_game_data();
                        app.tuner.start_install(&cc.egui_ctx, root, to, file.clone(), false, data);
                    }
                    Err(e) => app.tuner.message = Some((false, format!("Not installed: {e}"))),
                }
            }
            Ok(Box::new(app))
        }),
    )
}

fn links_at_start(settings: &settings::Settings) {
    if ssx_config::settings_file::read_object(&settings::Settings::path()).is_err() {
        return;
    }
    let kinds =
        [(&link_handler::GAME_LINKS, settings.game_links), (&link_handler::DISCORD_JOIN, settings.discord_starts)];
    for (links, choice) in kinds {
        match links.at_start(choice) {
            Some(Ok(done)) => ssx_core::eprintln!("links: {done}"),
            Some(Err(why)) => ssx_core::eprintln!("error: links: {why}"),
            None => {}
        }
    }
}

fn link_start(link: Option<&str>) -> (Option<String>, Option<String>, bool) {
    match link.map(crate::link_handler::parse) {
        Some(Ok(crate::link_handler::Link::Connect(_) | crate::link_handler::Link::Event(_))) => {
            (link.map(str::to_string), None, true)
        }
        Some(Ok(crate::link_handler::Link::Mod(name))) => (None, Some(name.to_string()), false),
        _ => (None, None, false),
    }
}

fn handed_over(link: &str) -> bool {
    let Ok(link_handler::Link::Event(code)) = link_handler::parse(link) else { return false };
    ssx_config::handover::hand_over(&settings::app_dir(), code.as_str()).unwrap_or_else(|e| {
        ssx_core::eprintln!("error: the running game was not told of the link: {e}");
        false
    })
}

const LINK_NOTE: &str =
    "A link starts Project Avalanche with the link alone. Nothing was started and nothing was written.";
const APP_FOLDER_NOTE: &str = "Nothing was started and nothing was written. Settings, Storage & backups names the folder in use once \
     the launcher starts.";

fn refused(heading: &'static str, reason: String, note: &'static str) {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Project Avalanche")
        .with_app_id("project-avalanche")
        .with_inner_size([640.0, 280.0]);
    let options = gpu::native_options(viewport);
    let _ = eframe::run_native(
        "Project Avalanche",
        options,
        Box::new(move |cc| {
            ui::theme::install(&cc.egui_ctx);
            ui::backdrop::warm_up();
            Ok(Box::new(Refused { heading, reason, note }))
        }),
    );
}

struct Refused {
    heading: &'static str,
    reason: String,
    note: &'static str,
}

impl eframe::App for Refused {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::theme::NIGHT.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Frame::NONE.inner_margin(24.0).show(ui, |ui| {
            ui::widgets::heading(ui, self.heading);
            ui::widgets::paragraph(ui, &self.reason);
            ui::widgets::note(ui, self.note);
            ui.add_space(12.0);
            if ui::widgets::button(ui, "Close", ui::widgets::Kind::Primary, true).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
    }
}

fn print(s: &settings::Settings) -> i32 {
    ssx_core::println!("settings {}", settings::Settings::path().display());
    let state = s.data_state();
    ssx_core::println!("game data {} (ready: {}; {state})", s.game_data().display(), state.playable());
    if !state.playable() {
        return 1;
    }
    let big = s.big_root();
    let tracks = catalog::tracks(&big);
    ssx_core::println!("{} tracks: {}", tracks.len(), tracks.join(" "));
    match catalog::riders(&big) {
        Ok(r) => ssx_core::println!(
            "{} riders: {}",
            r.len(),
            r.iter().map(|r| format!("{} ({})", r.name, r.label)).collect::<Vec<_>>().join(", ")
        ),
        Err(e) => ssx_core::println!("riders: {e:#}"),
    }
    match catalog::DropCache::default().get(&big, &s.track) {
        Ok(drops) => {
            for (i, d) in drops.iter().enumerate() {
                ssx_core::println!(
                    "  {} drop {}: {} peak {} lighting {}",
                    s.track,
                    i + 1,
                    d.text_id,
                    d.peak,
                    d.lighting
                );
            }
            ssx_core::println!("  presets: {}", catalog::presets(drops).join(", "));
        }
        Err(e) => ssx_core::println!("  drops: {e}"),
    }
    ssx_core::println!("{}", command::viewer(s, &big).display());
    let list = ssx_assets::profiles::Store::new(settings::app_dir()).read().ok().flatten();
    let profile = list.as_ref().map(|l| &l.active);
    ssx_core::println!("{}", command::game(s, &big, profile).display());
    0
}

fn dump_art(s: &settings::Settings, dir: &Path) -> i32 {
    if let Err(e) = std::fs::create_dir_all(dir) {
        ssx_core::eprintln!("error: {}: {e}", dir.display());
        return 1;
    }
    let started = std::time::Instant::now();
    let mut failed = false;
    let problems = art::load(&app::art_request(s, s.data_ready()), &mut |l| {
        let file = dir.join(format!("{}.png", l.slot.name()));
        let (w, h) = (l.picture.width, l.picture.height);
        ssx_core::println!(
            "{:>6.0} ms  {:<13} {:?}: {w} x {h}  {}",
            started.elapsed().as_secs_f64() * 1e3,
            l.slot.name(),
            l.source,
            l.note
        );
        if let Err(e) = l.picture.write_png(&file) {
            ssx_core::eprintln!("error: {e:#}");
            failed = true;
        }
    });
    for p in &problems {
        ssx_core::println!("note: {p}");
    }
    failed as i32
}

fn save_png(path: &Path, image: &egui::ColorImage) -> anyhow::Result<()> {
    let [w, h] = image.size;
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    enc.write_header()?.write_image_data(&rgba)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::link_start;

    #[test]
    fn a_mod_link_is_not_a_game_link() {
        let (game, module, plays) = link_start(Some("avalanche://mod/neon-board"));
        assert_eq!((game, module.as_deref(), plays), (None, Some("neon-board"), false));
        let connect = "avalanche://connect/127.0.0.1:27450";
        let (game, module, plays) = link_start(Some(connect));
        assert_eq!((game.as_deref(), module, plays), (Some(connect), None, true));
        let event = "avalanche://event/0123456789abcdef";
        let (game, module, plays) = link_start(Some(event));
        assert_eq!((game.as_deref(), module, plays), (Some(event), None, true));
        let (game, module, plays) = link_start(Some("not a link"));
        assert_eq!((game, module, plays), (None, None, false));
        assert_eq!(link_start(None), (None, None, false));
    }
}
