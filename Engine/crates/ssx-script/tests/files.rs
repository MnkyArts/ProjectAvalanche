use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ssx_content::ContentId;
use ssx_content::manifest::{Files, Scripts};
use ssx_content::runtime::OverrideFrom;
use ssx_content::user::FileKind;
use ssx_script::host::game::files::{FilesRoots, PickOrder, Picked};
use ssx_script::host::game::state::ShellView;
use ssx_script::host::game::view::Source;
use ssx_script::host::game::{Catalog, ContentMeta, GameFrame};
use ssx_script::host::package::PackageScripts;
use ssx_script::host::{HostConfig, ScriptHost, Side};

fn id(s: &str) -> ContentId {
    s.parse().unwrap()
}

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let d = std::env::temp_dir().join(format!("ssx-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn package(name: &str, files: &[FileKind], src: &str) -> PackageScripts {
    let scripts = Scripts { client: vec!["client/**/*.luau".into()], server: vec![], shared: vec![] };
    let sources = [("client/main.luau".to_string(), src.to_string())];
    let limits = HostConfig::new(Side::Client).limits;
    let mut p = PackageScripts::from_memory(
        name,
        Side::Client,
        &scripts,
        &Files::default(),
        toml::Table::new(),
        &sources,
        &limits,
    )
    .unwrap();
    p.api = 2;
    p.grants.files = files.iter().copied().collect();
    p
}

fn host(dir: &Path) -> ScriptHost {
    let mut c = HostConfig::new(Side::Client);
    std::fs::create_dir_all(dir.join("storage")).unwrap();
    c.storage_root = Some(dir.join("storage"));
    let h = ScriptHost::new(c).unwrap();
    let mut cat = Catalog::default();
    let disc = ["ssx:texture/fe/logo", "ssx:texture/frontend/textures/fe_background", "ssx:music/licensed/145"];
    for m in disc.into_iter().chain(["img:texture/own", "ssx:object/rock"]) {
        cat.ids.insert(id(m), ContentMeta { source: "ssx".into(), layer: "L1 port" });
    }
    h.set_catalog(Arc::new(cat));
    h.set_files(FilesRoots { user: Some(dir.join("ModFiles")), profile: Some(dir.join("profile.sav.scripts")) });
    h
}

fn out(h: &ScriptHost, name: &str) -> Vec<String> {
    h.take_output(name).map(|o| o.lines).unwrap_or_default()
}

fn at(ms: u64) -> GameFrame {
    let shell = ShellView { state: "menu", ..ShellView::default() };
    GameFrame { now: Duration::from_millis(ms), shell, ..GameFrame::default() }
}

#[test]
fn the_files_need_their_declaration() {
    let d = Dir::new("decl");
    let h = host(&d.0);
    h.start(package("plain", &[], "print(type(files), type(content.override), type(storage.getProfile))")).unwrap();
    assert_eq!(out(&h, "plain"), ["nil\tfunction\tfunction"]);
    let src = "print(pcall(files.list, 'audio')) print(#files.list('image'))";
    h.start(package("img", &[FileKind::Image], src)).unwrap();
    let lines = out(&h, "img");
    assert!(lines[0].starts_with("false") && lines[0].contains("does not declare"), "{}", lines[0]);
    assert_eq!(lines[1], "0");
}

#[test]
fn a_pick_is_ordered_and_answered_with_an_id() {
    let d = Dir::new("pick");
    let h = host(&d.0);
    let src = "local function pick() return pcall(files.pick, {kind = 'image', title = 'Your\\n picture'}, \
               function(id, why) print('done', id, why) end) end print(pick()) print(pick()) \
               setTimer(function() print(pick()) end, 1000, 1) setTimer(function() print(pick()) end, 2100, 1)";
    h.start(package("img", &[FileKind::Image], src)).unwrap();
    let lines = out(&h, "img");
    assert_eq!(lines[0], "true\ttrue");
    assert!(lines[1].starts_with("false") && lines[1].contains("a file dialog is open already"), "{}", lines[1]);
    let r = h.frame(at(16)).unwrap();
    let order = PickOrder { request: 1, package: "img".into(), kind: FileKind::Image, title: "Your picture".into() };
    assert_eq!(r.orders.files.picks, [order]);
    let mut f = at(32);
    f.files.picked = vec![
        Picked { request: 1, package: "other".into(), result: Ok((FileKind::Image, "x".into())) },
        Picked { request: 1, package: "img".into(), result: Ok((FileKind::Image, "sunset".into())) },
    ];
    h.frame(f).unwrap();
    assert_eq!(out(&h, "img"), ["done\timg:user/image/sunset\tnil"]);
    h.frame(at(1016)).unwrap();
    let lines = out(&h, "img");
    assert!(lines[0].starts_with("false") && lines[0].contains("one pick every 2 s"), "{}", lines[0]);
    let r = h.frame(at(2200)).unwrap();
    assert_eq!(out(&h, "img"), ["true\ttrue"]);
    assert_eq!(r.orders.files.picks.len(), 1);
    let mut f = at(2216);
    f.files.picked = vec![Picked { request: 2, package: "img".into(), result: Err("no file was chosen".into()) }];
    h.frame(f).unwrap();
    assert_eq!(out(&h, "img"), ["done\tnil\tno file was chosen"]);
}

#[test]
fn user_files_are_listed_renamed_and_removed_by_id() {
    let d = Dir::new("list");
    let image = d.0.join("ModFiles/img/image");
    std::fs::create_dir_all(&image).unwrap();
    for f in ["a.png", "b.jpg", "Bad Name.png", "c.webm"] {
        std::fs::write(image.join(f), b"bytes").unwrap();
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(image.join("a.png"), image.join("link.png")).unwrap();
    let h = host(&d.0);
    let src = "local function names() local t = {} for _, f in ipairs(files.list('image')) do \
               table.insert(t, f.id .. '=' .. f.bytes) end return table.concat(t, ' ') end \
               print(names()) print(files.rename('img:user/image/a', 'c')) print(files.remove('img:user/image/b')) \
               print(pcall(files.remove, 'other:user/image/c')) print(pcall(files.rename, 'img:user/image/c', 'Bad')) \
               print(names())";
    h.start(package("img", &[FileKind::Image], src)).unwrap();
    let lines = out(&h, "img");
    assert_eq!(lines[0], "img:user/image/a=5 img:user/image/b=5");
    assert_eq!(lines[1], "img:user/image/c");
    assert_eq!(lines[2], "true");
    assert!(lines[3].starts_with("false") && lines[3].contains("another package's file"), "{}", lines[3]);
    assert!(lines[4].starts_with("false"), "{}", lines[4]);
    assert_eq!(lines[5], "img:user/image/c=5");
    assert!(image.join("c.png").is_file() && !image.join("a.png").exists() && !image.join("b.jpg").exists());
}

#[test]
fn overrides_are_ordered_and_released_at_the_stop() {
    let d = Dir::new("over");
    let image = d.0.join("ModFiles/img/image");
    std::fs::create_dir_all(&image).unwrap();
    std::fs::write(image.join("sunset.png"), b"bytes").unwrap();
    let h = host(&d.0);
    let slot = "ava:movie/fe_background";
    let src = format!(
        "print(pcall(content.setMoviePaused, '{slot}', true)) \
         print(content.override('ssx:texture/fe/logo', 'img:texture/own')) \
         print(content.override('{slot}', 'img:user/image/sunset')) \
         print(pcall(content.override, 'ssx:texture/fe/logo', '/etc/passwd')) \
         print(pcall(content.override, 'ssx:object/rock', 'img:texture/own')) \
         print(pcall(content.override, 'ssx:music/licensed/145', 'img:texture/own')) \
         print(pcall(files.remove, 'img:user/image/sunset')) \
         print(content.setMoviePaused('{slot}', true))"
    );
    h.start(package("img", &[FileKind::Image], &src)).unwrap();
    let lines = out(&h, "img");
    assert!(lines[0].starts_with("false") && lines[0].contains("does not replace it"), "{}", lines[0]);
    assert_eq!(lines[1..3], ["true", "true"]);
    assert!(lines[3].starts_with("false"), "{}", lines[3]);
    assert!(lines[4].starts_with("false") && lines[4].contains("not presentation"), "{}", lines[4]);
    assert!(lines[5].starts_with("false") && lines[5].contains("cannot replace it"), "{}", lines[5]);
    assert!(lines[6].starts_with("false") && lines[6].contains("replaces content now"), "{}", lines[6]);
    assert_eq!(lines[7], "true");
    let r = h.frame(at(16)).unwrap();
    let now = &r.orders.files.overrides["img"];
    assert_eq!(now[&id("ssx:texture/fe/logo")], OverrideFrom::Own(id("img:texture/own")));
    assert_eq!(now[&id(slot)], OverrideFrom::User { kind: FileKind::Image, file: "sunset.png".into() });
    assert_eq!(r.orders.files.slot_paused, [("img".to_string(), true)]);
    h.stop("img", "test");
    let r = h.frame(at(32)).unwrap();
    assert!(r.orders.files.overrides["img"].is_empty());
    assert_eq!(r.orders.files.slot_paused, [("img".to_string(), false)]);
}

#[test]
fn a_background_is_drawn_as_it_is_only_for_the_package_replacing_it() {
    use ssx_script::host::CommandOrigin;
    let d = Dir::new("graded");
    std::fs::create_dir_all(d.0.join("ModFiles/bg/image")).unwrap();
    std::fs::write(d.0.join("ModFiles/bg/image/sky.png"), b"bytes").unwrap();
    let h = host(&d.0);
    let (slot, tex) = ("ava:movie/fe_background", "ssx:texture/frontend/textures/fe_background");
    let src = format!(
        "print(pcall(content.setGraded, '{slot}', false)) \
         print(pcall(content.setGraded, 'ssx:texture/fe/logo', false)) \
         print(content.override('{slot}', 'bg:user/image/sky'), content.override('{tex}', 'bg:user/image/sky')) \
         print(content.setGraded('{slot}', false), content.setGraded('{slot}', false)) \
         print(content.setGraded('{tex}', false), content.setGraded('{tex}', true), content.setGraded('{tex}', false)) \
         addCommandHandler('clear', function() print(content.clearOverride('{slot}')) end)"
    );
    h.start(package("bg", &[FileKind::Image], &src)).unwrap();
    h.start(package("other", &[], &format!("print(pcall(content.setGraded, '{slot}', false))"))).unwrap();
    let lines = out(&h, "bg");
    assert!(lines[0].starts_with("false") && lines[0].contains("does not replace it"), "{}", lines[0]);
    assert!(lines[1].starts_with("false") && lines[1].contains("not a background of the menus"), "{}", lines[1]);
    assert_eq!(lines[2..], ["true\ttrue", "true\ttrue", "true\ttrue\ttrue"]);
    let other = out(&h, "other");
    assert!(other[0].starts_with("false") && other[0].contains("does not replace it"), "{other:?}");
    let switch = |id: &str, graded: bool| ("bg".to_string(), self::id(id), graded);
    let r = h.frame(at(16)).unwrap();
    assert_eq!(
        r.orders.files.slot_graded,
        [switch(slot, false), switch(tex, false), switch(tex, true), switch(tex, false)]
    );
    h.execute_command(CommandOrigin::Console, "clear").unwrap();
    let r = h.frame(at(32)).unwrap();
    assert_eq!(out(&h, "bg"), ["true"]);
    assert_eq!(r.orders.files.slot_graded, [switch(slot, true)]);
    h.stop("bg", "test");
    let r = h.frame(at(48)).unwrap();
    assert_eq!(r.orders.files.slot_graded, [switch(tex, true)]);
}

#[test]
fn the_profile_store_is_kept_beside_the_save() {
    let d = Dir::new("profile");
    {
        let h = host(&d.0);
        h.start(package("img", &[], "storage.setProfile('runs', 3) print(storage.getProfile('runs'))")).unwrap();
        assert_eq!(out(&h, "img"), ["3"]);
        h.frame(at(1500)).unwrap();
        h.stop("img", "test");
        h.frame(at(1600)).unwrap();
    }
    let file = d.0.join("profile.sav.scripts/img/profile.bin");
    let bytes = std::fs::read(&file).unwrap();
    assert!(bytes.starts_with(b"AVPROF\x00\x01"), "{bytes:?}");
    let h = host(&d.0);
    h.start(package("img", &[], "print(storage.getProfile('runs'), storage.get('runs'))")).unwrap();
    assert_eq!(out(&h, "img"), ["3\tnil"]);
    let server = d.0.join("server");
    h.start_server_resource(package("srv", &[], "print(pcall(storage.getProfile, 'runs'))"), &server).unwrap();
    let lines = out(&h, "srv");
    assert!(lines[0].starts_with("false") && lines[0].contains("server's resource"), "{}", lines[0]);
}

fn pixels(r: &ssx_script::host::game::FrameReport, package: &str, name: &str) -> Option<([u32; 2], Vec<u8>)> {
    let sync = r.orders.views.as_ref()?;
    let w = sync.images.iter().find(|i| i.package == package && i.name == name)?;
    match &w.source {
        Source::Pixels { size, rgba } => Some((*size, rgba.0.to_vec())),
        Source::Render { .. } => None,
    }
}

#[test]
fn an_image_is_made_from_pixels_and_published() {
    let d = Dir::new("image");
    let h = host(&d.0);
    let src = "local img = image.new(2, 1) print(typeof(img), tostring(img)) print(img:publish('blank')) \
               local px = buffer.create(8) buffer.writeu32(px, 0, 0xff0000ff) buffer.writeu32(px, 4, 0xffff0000) \
               print(img:setPixels(px)) print(img:publish('tint')) buffer.fill(px, 0, 0) \
               print(pcall(img.setPixels, img, buffer.create(4))) print(pcall(img.setPixels, img, 'pixels')) \
               print(pcall(image.new, 0, 1)) print(pcall(image.new, 2049, 1)) print(pcall(img.publish, img, '../x')) \
               print(pcall(img.setPixels, {}, px)) print(image.state('img:generated/tint'))";
    h.start(package("img", &[], src)).unwrap();
    let lines = out(&h, "img");
    assert_eq!(lines[..4], ["Image\timage: 2 × 1 of img", "img:generated/blank", "true", "img:generated/tint"]);
    assert!(lines[4].starts_with("false") && lines[4].contains("4 bytes; 2 × 1 RGBA is 8"), "{}", lines[4]);
    assert!(lines[5].starts_with("false") && lines[5].contains("a buffer of 8 bytes"), "{}", lines[5]);
    for line in &lines[6..10] {
        assert!(line.starts_with("false"), "{line}");
    }
    assert!(lines[9].contains("call it on an image"), "{}", lines[9]);
    assert_eq!(lines[10], "loading\tnil", "ready once the game has made it");
    let r = h.frame(at(16)).unwrap();
    assert_eq!(pixels(&r, "img", "blank"), Some(([2, 1], vec![0; 8])));
    assert_eq!(pixels(&r, "img", "tint"), Some(([2, 1], vec![255, 0, 0, 255, 0, 0, 255, 255])));
}

#[test]
fn publishing_is_held_to_its_rate_and_the_packages_caps() {
    let d = Dir::new("rate");
    let h = host(&d.0);
    let src = "local small = image.new(1, 1) local n = 0 \
               for i = 1, 11 do if pcall(small.publish, small, 's' .. i) then n = n + 1 end end \
               print(n, select(2, pcall(small.publish, small, 's12')))";
    h.start(package("small", &[], src)).unwrap();
    let lines = out(&h, "small");
    assert!(lines[0].starts_with("10\t") && lines[0].contains("at most 10 images a second"), "{}", lines[0]);
    let src = "local big = image.new(2048, 2048) local function try(n) local ok, e = pcall(big.publish, big, n) \
               print(n, ok, ok or e) end try('b1') try('b2') try('b3') \
               setTimer(function() try('b3') try('b4') end, 1100, 1) \
               setTimer(function() try('b5') try('b1') end, 2300, 1)";
    h.start(package("big", &[], src)).unwrap();
    let lines = out(&h, "big");
    assert!(lines[0].starts_with("b1\ttrue") && lines[1].starts_with("b2\ttrue"), "{lines:?}");
    assert!(
        lines[2].starts_with("b3\tfalse") && lines[2].contains("33554432 bytes of images a second"),
        "{}",
        lines[2]
    );
    let ticks = |from: u64| (0..3).for_each(|i| _ = h.frame(at(from + 16 * i)).unwrap());
    ticks(1200);
    assert_eq!(out(&h, "big"), ["b3\ttrue\ttrue", "b4\ttrue\ttrue"]);
    ticks(2400);
    let lines = out(&h, "big");
    assert!(lines[0].starts_with("b5\tfalse") && lines[0].contains("would hold 83886080 bytes"), "{}", lines[0]);
    assert_eq!(lines[1], "b1\ttrue\ttrue", "the same name replaces its image");
}

#[test]
fn a_generated_image_replaces_a_texture_while_the_package_holds_it() {
    let d = Dir::new("genover");
    let h = host(&d.0);
    let src = "local img = image.new(2, 2) local id = img:publish('tint') \
               print(content.override('ssx:texture/fe/logo', id), content.override('ava:movie/fe_background', id)) \
               print(pcall(content.override, 'ssx:music/licensed/145', id)) \
               print(pcall(content.override, 'ssx:texture/fe/logo', 'other:generated/tint')) \
               print(pcall(content.override, 'ssx:texture/fe/logo', 'img:generated/none')) \
               print(pcall(image.remove, id)) \
               setTimer(function() print(content.clearOverride('ssx:texture/fe/logo'), \
               content.clearOverride('ava:movie/fe_background'), image.remove(id)) end, 100, 1)";
    h.start(package("img", &[], src)).unwrap();
    let lines = out(&h, "img");
    assert_eq!(lines[0], "true\ttrue");
    assert!(lines[1].starts_with("false") && lines[1].contains("cannot replace it"), "{}", lines[1]);
    assert!(lines[2].starts_with("false") && lines[2].contains("another package's image"), "{}", lines[2]);
    assert!(lines[3].starts_with("false") && lines[3].contains("no such image"), "{}", lines[3]);
    assert!(lines[4].starts_with("false") && lines[4].contains("replaces content now"), "{}", lines[4]);
    let r = h.frame(at(16)).unwrap();
    let tint = OverrideFrom::Generated { name: "tint".into() };
    let now = &r.orders.files.overrides["img"];
    assert_eq!((&now[&id("ssx:texture/fe/logo")], &now[&id("ava:movie/fe_background")]), (&tint, &tint));
    h.frame(at(200)).unwrap();
    assert_eq!(out(&h, "img"), ["true\ttrue\ttrue"]);
}

#[test]
fn a_user_image_is_drawn_by_its_own_package_from_its_folder() {
    use ssx_script::host::CommandOrigin;
    use ssx_script::host::game::Draw;
    use ssx_script::host::game::view::{UserImageReport, ViewsFrame};
    let d = Dir::new("userimg");
    let h = host(&d.0);
    std::fs::create_dir_all(d.0.join("ModFiles/img/image")).unwrap();
    std::fs::write(d.0.join("ModFiles/img/image/cover.png"), b"listed by its name; the game decodes it").unwrap();
    let src = "addEventHandler('onClientRender', root, function() \
                   draw.image(0, 0, 64, 64, 'img:user/image/cover') \
                   for _, id in ipairs({'img:user/image/gone', 'other:user/image/cover', 'img:user/audio/song', \
                                       'img:user/image/Cover'}) do print(pcall(draw.image, 0, 0, 8, 8, id)) end \
               end) \
               addCommandHandler('s', function() print(image.state('img:user/image/cover')) end)";
    h.start(package("img", &[FileKind::Image], src)).unwrap();
    h.start(package("plain", &[], "print(pcall(draw.image, 0, 0, 8, 8, 'plain:user/image/cover'))")).unwrap();
    let plain = out(&h, "plain");
    assert!(plain[0].starts_with("false") && plain[0].contains("does not declare"), "{plain:?}");
    let r = h.frame(at(16)).unwrap();
    let drawn: Vec<String> = (r.orders.draws.iter().flatten())
        .filter_map(|(_, d)| match d {
            Draw::Image { texture, .. } => Some(texture.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(drawn, ["img:user/image/cover"]);
    let lines = out(&h, "img");
    for (line, why) in lines.iter().zip(["no such file", "another package's file", "not an image", "not a user file"]) {
        assert!(line.starts_with("false") && line.contains(why), "{line} ({why})");
    }
    assert_eq!(r.orders.views.as_ref().map(|s| s.user_images.clone()), Some(vec!["img".to_string()]));
    h.execute_command(CommandOrigin::Console, "s").unwrap();
    let mut frame = at(32);
    let mut report = ViewsFrame::default();
    report.users.insert(("img".into(), FileKind::Image, "cover".into()), UserImageReport::Ready([64, 32]));
    frame.views = Arc::new(report);
    h.frame(frame).unwrap();
    h.execute_command(CommandOrigin::Console, "s").unwrap();
    let states: Vec<String> = out(&h, "img").into_iter().filter(|l| !l.starts_with("false")).collect();
    assert_eq!(states, ["none\tnil", "ready\tnil"], "made when drawn: none until the game reports it");
    h.stop("img", "test");
    let r = h.frame(at(48)).unwrap();
    assert_eq!(r.orders.views.map(|s| s.user_images.clone()), Some(vec![]), "stopped: none of its images");
}

#[test]
fn a_movies_first_picture_is_drawn_where_a_picture_is() {
    use ssx_script::host::CommandOrigin;
    use ssx_script::host::game::Draw;
    use ssx_script::host::game::view::{UserImageReport, ViewsFrame};
    let d = Dir::new("userstill");
    let h = host(&d.0);
    for (dir, file) in [("ModFiles/clips/movie", "intro.webm"), ("ModFiles/pics/movie", "intro.webm")] {
        std::fs::create_dir_all(d.0.join(dir)).unwrap();
        std::fs::write(d.0.join(dir).join(file), b"listed by its name; the game decodes it").unwrap();
    }
    let src = "addEventHandler('onClientRender', root, function() \
                   draw.image(0, 0, 64, 36, 'clips:user/movie/intro') \
                   print(pcall(draw.image, 0, 0, 8, 8, 'clips:user/movie/gone')) \
               end) \
               addCommandHandler('s', function() print(image.state('clips:user/movie/intro')) end)";
    h.start(package("clips", &[FileKind::Movie], src)).unwrap();
    h.start(package("pics", &[FileKind::Image], "print(pcall(draw.image, 0, 0, 8, 8, 'pics:user/movie/intro'))"))
        .unwrap();
    let pics = out(&h, "pics");
    assert!(pics[0].starts_with("false") && pics[0].contains("does not declare"), "{pics:?}");
    let r = h.frame(at(16)).unwrap();
    let drawn: Vec<String> = (r.orders.draws.iter().flatten())
        .filter_map(|(_, d)| match d {
            Draw::Image { texture, .. } => Some(texture.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(drawn, ["clips:user/movie/intro"]);
    let gone = out(&h, "clips");
    assert!(gone[0].starts_with("false") && gone[0].contains("no such file"), "{gone:?}");
    let may = r.orders.views.as_ref().map(|s| s.user_images.clone());
    assert_eq!(may, Some(vec!["clips".to_string(), "pics".to_string()]), "a package declaring movies only draws them");
    let mut frame = at(32);
    let mut report = ViewsFrame::default();
    report.users.insert(("clips".into(), FileKind::Image, "intro".into()), UserImageReport::Ready([8, 8]));
    frame.views = Arc::new(report.clone());
    h.frame(frame).unwrap();
    h.execute_command(CommandOrigin::Console, "s").unwrap();
    report.users.insert(("clips".into(), FileKind::Movie, "intro".into()), UserImageReport::Ready([1920, 1080]));
    let mut frame = at(48);
    frame.views = Arc::new(report);
    h.frame(frame).unwrap();
    h.execute_command(CommandOrigin::Console, "s").unwrap();
    let states: Vec<String> = out(&h, "clips").into_iter().filter(|l| !l.starts_with("false")).collect();
    assert_eq!(states, ["none\tnil", "ready\tnil"], "a picture of the same name is not the movie's");
}

#[test]
fn a_user_song_is_played_by_its_own_package_from_its_folder() {
    use ssx_content::user::UserId;
    use ssx_script::host::CommandOrigin;
    use ssx_script::host::game::state::{MusicOrder, SongView};
    let d = Dir::new("usersong");
    let h = host(&d.0);
    for (dir, file) in [("ModFiles/dj/audio", "tone.mp3"), ("ModFiles/dj/image", "cover.png")] {
        std::fs::create_dir_all(d.0.join(dir)).unwrap();
        std::fs::write(d.0.join(dir).join(file), b"listed by its name; the game decodes it").unwrap();
    }
    let src = "for _, id in ipairs({'dj:user/audio/gone', 'other:user/audio/tone', 'dj:user/image/cover', \
                                   'dj:user/audio/../tone', 'dj:user/audio/Tone', 'dj:user/song/tone'}) do \
                   print(pcall(music.play, id)) end \
               print(music.play('dj:user/audio/tone', {from = 5, fade = 1})) \
               addEventHandler('onClientSongEnd', root, function(id) print('end', id) end) \
               addCommandHandler('s', function() local s = music.getState() print(s and s.id) end)";
    h.start(package("dj", &[FileKind::Audio], src)).unwrap();
    h.start(package("plain", &[], "print(pcall(music.play, 'plain:user/audio/tone'))")).unwrap();
    let plain = out(&h, "plain");
    assert!(plain[0].starts_with("false") && plain[0].contains("does not declare"), "{plain:?}");
    let lines = out(&h, "dj");
    let whys = ["no such file", "another package's file", "not a file of the kind audio", "not a user file"];
    for (line, why) in lines.iter().zip(whys.into_iter().chain(["not a user file"; 2])) {
        assert!(line.starts_with("false") && line.contains(why), "{line} ({why})");
    }
    assert_eq!(lines[6], "true");
    let tone = UserId::new("dj", FileKind::Audio, "tone").unwrap();
    let r = h.frame(at(16)).unwrap();
    let play = MusicOrder::Play { package: "dj".into(), id: tone.clone().into(), from: 5.0, fade: 1.0 };
    assert_eq!(r.orders.music_player, [play]);
    let song = SongView {
        package: "dj".into(),
        id: tone.clone().into(),
        position: 5.0,
        length: 10.0,
        playing: true,
        volume: 1.0,
        held: false,
    };
    h.frame(GameFrame { song: Some(song), ..at(32) }).unwrap();
    h.execute_command(CommandOrigin::Console, "s").unwrap();
    h.frame(GameFrame { song_ended: Some(("dj".into(), tone.into())), ..at(48) }).unwrap();
    assert_eq!(out(&h, "dj"), ["dj:user/audio/tone", "end\tdj:user/audio/tone"]);
}

fn id3_song(frames: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, text) in frames {
        body.extend(*id);
        body.extend(u32::try_from(text.len() + 1).unwrap().to_be_bytes());
        body.extend([0, 0, 0]);
        body.extend(*text);
    }
    let n = body.len();
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend([(n >> 21) as u8 & 0x7F, (n >> 14) as u8 & 0x7F, (n >> 7) as u8 & 0x7F, n as u8 & 0x7F]);
    out.extend(body);
    out.extend([0xFF, 0xFB, 0x90, 0x00]);
    out
}

fn written(path: &Path, bytes: &[u8], modified: SystemTime) {
    std::fs::write(path, bytes).unwrap();
    std::fs::File::options().write(true).open(path).unwrap().set_modified(modified).unwrap();
}

fn hour_ago() -> SystemTime {
    SystemTime::now() - Duration::from_secs(3600)
}

fn flac_song(comments: &[&[u8]]) -> Vec<u8> {
    let mut c = 6u32.to_le_bytes().to_vec();
    c.extend(b"tester");
    c.extend(u32::try_from(comments.len()).unwrap().to_le_bytes());
    for x in comments {
        c.extend(u32::try_from(x.len()).unwrap().to_le_bytes());
        c.extend(*x);
    }
    let mut out = b"fLaC\x00\x00\x00\x22".to_vec();
    out.extend([0; 34]);
    out.extend([0x84, 0, (c.len() >> 8) as u8, c.len() as u8]);
    out.extend(c);
    out
}

#[test]
fn songs_are_listed_with_their_tags_titles() {
    let d = Dir::new("tags");
    let audio = d.0.join("ModFiles/dj/audio");
    std::fs::create_dir_all(&audio).unwrap();
    std::fs::create_dir_all(d.0.join("ModFiles/dj/image")).unwrap();
    std::fs::write(d.0.join("ModFiles/dj/image/cover.png"), b"a picture").unwrap();
    let songs: [(&str, Vec<u8>); 5] = [
        ("a.mp3", id3_song(&[(b"TIT2", b"Alpine Run"), (b"TPE1", b"Avalanche Band")])),
        ("b.flac", flac_song(&[b"title=Glacier", b"ARTIST=Nordwand"])),
        ("c.mp3", id3_song(&[(b"TIT2", b"Bad\x07Bell"), (b"TPE1", b"Kept")])),
        ("d.wav", b"RIFF\x04\x00\x00\x00WAVE".to_vec()),
        ("e.m4a", b"not an MP4 file at all".to_vec()),
    ];
    let then = hour_ago();
    for (file, bytes) in &songs {
        written(&audio.join(file), bytes, then);
    }
    written(&audio.join("f.flac"), &flac_song(&[b"TITLE=Cut\xE2\x82"]), then);
    let h = host(&d.0);
    let src = "local function songs() local t = {} for _, f in ipairs(files.list('audio')) do \
               table.insert(t, f.name .. '|' .. tostring(f.title) .. '|' .. tostring(f.artist)) end \
               return table.concat(t, ' ') end \
               print(songs()) print(tostring(files.list('image')[1].title)) \
               setTimer(function() print(songs()) end, 1100, 1)";
    h.start(package("dj", &[FileKind::Audio, FileKind::Image], src)).unwrap();
    let lines = out(&h, "dj");
    let notes = [
        "files: c.mp3: its title tag is not used (a title holds the control or format character U+0007 at byte 3)",
        "files: e.m4a: its tags are not read (not an MP4 file (its first box is not ftyp))",
        "files: f.flac: its title tag is not used (a cut or invalid UTF-8 sequence at byte 3)",
    ];
    assert_eq!(lines[..3], notes, "{lines:?}");
    assert_eq!(
        lines[3], "a|Alpine Run|Avalanche Band b|Glacier|Nordwand c|c|Kept d|d|nil e|e|nil f|f|nil",
        "{lines:?}"
    );
    assert_eq!(lines[4], "nil");
    assert_eq!(lines.len(), 5, "{lines:?}");
    h.frame(at(16)).unwrap();
    written(&audio.join("a.mp3"), &id3_song(&[(b"TIT2", b"Second Run")]), then + Duration::from_secs(60));
    h.frame(at(1200)).unwrap();
    assert_eq!(out(&h, "dj"), ["a|Second Run|nil b|Glacier|Nordwand c|c|Kept d|d|nil e|e|nil f|f|nil"]);
}

#[test]
fn a_listing_reads_the_tags_of_128_new_songs_at_most() {
    let d = Dir::new("many-tags");
    let audio = d.0.join("ModFiles/dj/audio");
    std::fs::create_dir_all(&audio).unwrap();
    let then = hour_ago();
    for i in 0..130 {
        written(&audio.join(format!("s{i:03}.mp3")), &id3_song(&[(b"TIT2", format!("Song {i}").as_bytes())]), then);
    }
    let h = host(&d.0);
    let src = "local function titled() local n, last = 0, '' for _, f in ipairs(files.list('audio')) do \
               if f.title ~= f.name then n = n + 1 end last = f.name .. '|' .. f.title end \
               return n .. ' ' .. last end \
               print(titled()) setTimer(function() print(titled()) end, 1100, 1)";
    h.start(package("dj", &[FileKind::Audio], src)).unwrap();
    assert_eq!(out(&h, "dj"), ["128 s129|s129"]);
    h.frame(at(16)).unwrap();
    h.frame(at(1200)).unwrap();
    assert_eq!(out(&h, "dj"), ["130 s129|Song 129"]);
}

#[test]
fn a_song_read_too_soon_after_its_time_is_read_again() {
    let d = Dir::new("grain");
    let audio = d.0.join("ModFiles/dj/audio");
    std::fs::create_dir_all(&audio).unwrap();
    let (ahead, then) = (SystemTime::now() + Duration::from_secs(3600), hour_ago());
    written(&audio.join("near.mp3"), &id3_song(&[(b"TIT2", b"Near One")]), ahead);
    written(&audio.join("past.mp3"), &id3_song(&[(b"TIT2", b"Past One")]), then);
    let h = host(&d.0);
    let src = "local function titles() local t = {} for _, f in ipairs(files.list('audio')) do \
               table.insert(t, f.name .. '|' .. f.title) end return table.concat(t, ' ') end \
               print(titles()) setTimer(function() print(titles()) end, 1100, 1)";
    h.start(package("dj", &[FileKind::Audio], src)).unwrap();
    assert_eq!(out(&h, "dj"), ["near|Near One past|Past One"]);
    written(&audio.join("near.mp3"), &id3_song(&[(b"TIT2", b"Near Two")]), ahead);
    written(&audio.join("past.mp3"), &id3_song(&[(b"TIT2", b"Past Two")]), then);
    h.frame(at(16)).unwrap();
    h.frame(at(1200)).unwrap();
    assert_eq!(out(&h, "dj"), ["near|Near Two past|Past One"]);
}
