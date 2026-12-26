use std::collections::HashMap;

use ssx_content::ui::asm::{Asm, Push, op, path, value};
use ssx_content::ui::write::{Tags, movie};

use super::caps;
use crate::avm1::Vm;
use crate::avm1::value::Value;
use crate::display::Player;
use crate::fs::{FileSource, PackageOrigin};
use crate::library::Library;

struct Files {
    files: HashMap<String, Vec<u8>>,
    packages: Vec<String>,
}

impl FileSource for Files {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }
    fn exists(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
    fn list(&self, _: &str, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn image(&self, path: &str) -> anyhow::Result<crate::image::ImageData> {
        anyhow::bail!("{path}: no images")
    }
    fn package_origin(&self, path: &str) -> Option<PackageOrigin> {
        self.packages.iter().any(|p| p == path).then(|| PackageOrigin {
            id: ssx_content::ui::movie_id(path, false).expect("a movie path"),
            source: "hostile".into(),
        })
    }
}

fn one_frame(code: Vec<u8>) -> Vec<u8> {
    let mut t = Tags::new();
    t.do_action(&code);
    t.show_frame();
    movie(8, 640, 480, 30, &t, false)
}

struct World {
    vm: Vm,
    lib: Library,
    player: Player,
}

fn world(pkg: Vec<u8>, disc: Option<Vec<u8>>) -> World {
    let mut files = HashMap::new();
    files.insert("data/common/fe/views/pkg.gfx".to_string(), pkg);
    if let Some(d) = disc {
        files.insert("data/common/fe/views/disc.gfx".to_string(), d);
    }
    let packages = vec!["data/common/fe/views/pkg.gfx".to_string()];
    let mut lib = Library::new(Box::new(Files { files, packages }));
    let mut player = Player::new();
    let mut vm = Vm::new();
    let m = lib.load_movie("views/pkg.gfx").expect("the package movie loads");
    assert!(lib.origin(m).is_some());
    vm.load_level(&mut lib, &mut player, m, 0);
    if lib.files().exists("data/common/fe/views/disc.gfx") {
        let d = lib.load_movie("views/disc.gfx").expect("the disc movie loads");
        vm.load_level(&mut lib, &mut player, d, 1);
    }
    World { vm, lib, player }
}

impl World {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.vm.step_frame(&mut self.lib, &mut self.player);
        }
    }

    fn stopped(&self) -> Vec<String> {
        self.vm.sandbox.stopped.values().cloned().collect()
    }

    fn global(&mut self, name: &str) -> Value {
        let g = Value::Object(self.vm.global);
        self.vm.ctx(&mut self.lib, &mut self.player).get_member(&g, name).unwrap_or_default()
    }
}

#[test]
fn an_endless_loop_is_stopped_within_its_frame() {
    let code = Asm::new().label("top").push(&[Push::Bool(true)]).if_true("top").finish();
    let mut w = world(one_frame(code), None);
    w.frames(3);
    let stops = w.stopped();
    assert_eq!(stops.len(), 1, "{stops:?}");
    assert!(stops[0].contains("actions and work units in one frame"), "{stops:?}");
    assert!(w.vm.diag.actions < 2 * caps::WORK_PER_FRAME, "{}", w.vm.diag.actions);
    assert_eq!(w.vm.take_stops().len(), 1);
}

#[test]
fn recursion_ends_at_the_call_depth_on_a_small_stack() {
    let code = Asm::new()
        .function(
            "f",
            &[],
            Asm::new().push(&[Push::Int(0), Push::Str("f".into())]).op(op::CALL_FUNCTION).op(op::RETURN),
        )
        .push(&[Push::Int(0), Push::Str("f".into())])
        .op(op::CALL_FUNCTION)
        .op(op::POP)
        .finish();
    let (depth, stops) = std::thread::Builder::new()
        // unoptimised debug frames are larger than a 1 MiB stack, so the 255-level cap is checked on 4 MiB
        .stack_size(4 << 20)
        .spawn(move || {
            let mut w = world(one_frame(code), None);
            w.frames(1);
            (w.vm.sandbox.peaks.call_depth, w.stopped())
        })
        .expect("a thread")
        .join()
        .expect("no stack overflow");
    assert_eq!(depth, crate::avm1::interp::MAX_CALL_DEPTH);
    assert_eq!(stops, vec!["256 levels of recursion".to_string()]);
}

#[test]
fn array_and_string_bombs_are_refused() {
    let code = Asm::new()
        .push(&[Push::Str("a".into()), Push::Int(0), Push::Str("Array".into())])
        .op(op::NEW_OBJECT)
        .op(op::SET_VARIABLE)
        .then(path("a"))
        .push(&[Push::Str("length".into()), Push::Num(1e9)])
        .op(op::SET_MEMBER)
        .finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    assert_eq!(w.stopped(), vec!["an array of more than 1 048 576 elements".to_string()]);
    let code = Asm::new()
        .push(&[Push::Str("s".into()), Push::Str("x".into())])
        .op(op::SET_VARIABLE)
        .label("top")
        .push(&[Push::Str("s".into())])
        .then(path("s"))
        .then(path("s"))
        .op(op::ADD2)
        .op(op::SET_VARIABLE)
        .push(&[Push::Bool(true)])
        .if_true("top")
        .finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    assert_eq!(w.stopped(), vec!["a string of more than 1 MiB".to_string()]);
    assert!(w.vm.sandbox.peaks.string_bytes <= caps::STRING_BYTES);
}

#[test]
fn a_display_list_bomb_is_refused() {
    let code = Asm::new()
        .push(&[Push::Str("c".into())])
        .then(path("this"))
        .op(op::SET_VARIABLE)
        .label("top")
        .push(&[Push::Str("c".into()), Push::Int(1), Push::Str("x".into()), Push::Int(2)])
        .then(path("c"))
        .push(&[Push::Str("createEmptyMovieClip".into())])
        .op(op::CALL_METHOD)
        .op(op::SET_VARIABLE)
        .push(&[Push::Bool(true)])
        .if_true("top")
        .finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    assert!(w.player.refused > 0);
    assert!(w.player.peak_nesting < crate::display::MAX_NESTING);
    assert!(w.player.instance_count() <= crate::display::MAX_INSTANCES);
}

#[test]
fn a_stack_bomb_is_stopped() {
    let forty: Vec<Push> = (0..40).map(Push::Int).collect();
    let code = Asm::new().label("top").push(&forty).push(&[Push::Bool(true)]).if_true("top").finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    assert_eq!(w.stopped(), vec!["more than 65 536 values on the stack".to_string()]);
    assert!(w.vm.sandbox.peaks.stack <= caps::STACK_VALUES + 64, "{}", w.vm.sandbox.peaks.stack);
}

#[test]
fn a_wide_display_list_bomb_is_stopped_and_unloaded() {
    let code = Asm::new()
        .push(&[Push::Str("i".into()), Push::Int(0)])
        .op(op::SET_VARIABLE)
        .label("top")
        .push(&[Push::Str("i".into())])
        .then(path("i"))
        .op(op::INCREMENT)
        .op(op::SET_VARIABLE)
        .then(path("i"))
        .push(&[Push::Str("c".into()), Push::Int(2)])
        .then(path("this"))
        .push(&[Push::Str("createEmptyMovieClip".into())])
        .op(op::CALL_METHOD)
        .op(op::POP)
        .push(&[Push::Bool(true)])
        .if_true("top")
        .finish();
    let mut w = world(one_frame(code), Some(one_frame(Asm::new().finish())));
    w.frames(1);
    let stops = w.stopped();
    assert!(stops.len() == 1 && stops[0].contains("actions and work units"), "{stops:?}");
    assert!(w.player.peak_instances > 100 && w.player.peak_instances <= crate::display::MAX_OWNED_INSTANCES + 1);
    assert_eq!(w.player.instance_count(), 2);
    let m = w.player.get(w.player.levels[&0]).map(|i| i.movie).expect("level 0");
    assert_eq!(w.player.owned_by(m), 0);
}

#[test]
fn a_package_movies_own_instances_are_capped() {
    let mut w = world(one_frame(Asm::new().finish()), Some(one_frame(Asm::new().finish())));
    w.frames(1);
    let (pkg_root, disc_root) = (w.player.levels[&0], w.player.levels[&1]);
    let m = w.player.get(pkg_root).map(|i| i.movie).expect("level 0");
    assert_eq!(w.player.owned_by(m), 1, "its level's root");
    w.player.making_for = Some(m);
    let made = (0..crate::display::MAX_OWNED_INSTANCES as i32 + 10)
        .filter(|&i| w.player.create_empty_movie_clip(disc_root, &format!("c{i}"), i).is_some())
        .count();
    w.player.making_for = None;
    assert_eq!(made, crate::display::MAX_OWNED_INSTANCES - 1);
    assert_eq!(w.player.over_cap, vec![m]);
    w.frames(1);
    assert_eq!(w.stopped().len(), 1);
    assert_eq!(w.player.owned_by(m), 0);
    assert_eq!(w.player.instance_count(), 2);
}

#[test]
fn name_lookups_on_a_crowded_clip_are_charged() {
    let mut make = Asm::new().push(&[Push::Str("i".into()), Push::Int(0)]).op(op::SET_VARIABLE).label("make");
    make = make
        .push(&[Push::Str("i".into())])
        .then(path("i"))
        .op(op::INCREMENT)
        .op(op::SET_VARIABLE)
        .then(path("i"))
        .push(&[Push::Str("c".into()), Push::Int(2)])
        .then(path("this"))
        .push(&[Push::Str("createEmptyMovieClip".into())])
        .op(op::CALL_METHOD)
        .op(op::POP)
        .then(path("i"))
        .push(&[Push::Int(10_000)])
        .op(op::LESS2)
        .if_true("make");
    let code = make
        .label("look")
        .then(path("this"))
        .push(&[Push::Str("nothing".into())])
        .op(op::GET_MEMBER)
        .op(op::POP)
        .push(&[Push::Bool(true)])
        .if_true("look")
        .finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    let stops = w.stopped();
    assert!(stops.len() == 1 && stops[0].contains("actions and work units"), "{stops:?}");
    assert!(w.vm.diag.actions < 400_000, "{}", w.vm.diag.actions);
}

#[test]
fn calls_into_the_game_are_checked() {
    let long = "x".repeat(2048);
    let call = |object: &str, method: &str, args: Vec<Push>| {
        let n = args.len() as i32;
        let mut a = Asm::new().push(&args.into_iter().rev().collect::<Vec<_>>()).push(&[Push::Int(n)]);
        a = a.then(path(object)).push(&[Push::Str(method.into())]).op(op::CALL_METHOD).op(op::POP);
        a
    };
    let code = Asm::new()
        .then(call("Dispatcher", "Action", vec![Push::Str("A_GameQuit".into()), Push::Int(0)]))
        .then(call("LocalDataStore", "Subscribe", vec![Push::Str("_level0".into()), Push::Str(long)]))
        .then(call(
            "ResourceHandler",
            "AcquireResource",
            vec![Push::Str("_level0".into()), Push::Int(0), Push::Str("TXT_OK".into())],
        ))
        .then(call("Dispatcher", "DispatchEvent", vec![Push::Num(f64::INFINITY), Push::Str("x".into())]))
        .finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    assert_eq!(w.vm.natives.refused, 3);
    let queued = w.vm.natives.take_queue();
    assert_eq!(queued.len(), 1);
    assert_eq!((queued[0].0, queued[0].1), ("ResourceHandler", "AcquireResource"));
    let mut a = Asm::new();
    for _ in 0..caps::CALLS_PER_FRAME + 1 {
        a = a.then(call("InputProvider", "Subscribe", vec![Push::Str("_level0".into())]));
    }
    let mut w = world(one_frame(a.finish()), None);
    w.frames(1);
    assert!(w.stopped()[0].contains("calls into the game"), "{:?}", w.stopped());
}

#[test]
fn a_package_movie_changes_view_to_its_own_events_only() {
    let change = |event: &str| {
        let args = [Push::Str(event.into()), Push::Int(0x2000_0001), Push::Int(2)];
        Asm::new().push(&args).then(path("Dispatcher")).push(&[Push::Str("DispatchEvent".into())]).op(op::CALL_METHOD)
    };
    let code = Asm::new()
        .then(change("hostile:open_shop"))
        .op(op::POP)
        .then(change("other:open_shop"))
        .op(op::POP)
        .then(change("equipment_shop"))
        .op(op::POP)
        .finish();
    let mut w = world(one_frame(code), None);
    w.frames(1);
    assert_eq!(w.vm.natives.refused, 2);
    let queued = w.vm.natives.take_queue();
    assert_eq!(queued.len(), 1);
    assert_eq!((queued[0].0, queued[0].1), ("Dispatcher", "DispatchEvent"));
}

#[test]
fn a_disc_movie_calling_a_stopped_function_gets_undefined() {
    let pkg = Asm::new()
        .then(path("_global"))
        .push(&[Push::Str("spin".into())])
        .function("", &[], Asm::new().label("top").push(&[Push::Bool(true)]).if_true("top"))
        .op(op::SET_MEMBER)
        .finish();
    let disc = Asm::new()
        .push(&[Push::Str("r".into()), Push::Int(0)])
        .then(path("_global"))
        .push(&[Push::Str("spin".into())])
        .op(op::CALL_METHOD)
        .op(op::SET_VARIABLE)
        .then(path("_global"))
        .push(&[Push::Str("after".into()), Push::Str("went on".into())])
        .op(op::SET_MEMBER)
        .finish();
    let mut w = world(one_frame(pkg), Some(one_frame(disc)));
    w.frames(2);
    assert_eq!(w.stopped().len(), 1);
    assert!(matches!(w.global("after"), Value::String(s) if &*s == "went on"));
}

fn frames(codes: Vec<Asm>) -> Vec<u8> {
    let mut t = Tags::new();
    let n = codes.len();
    for (i, code) in codes.into_iter().enumerate() {
        let code = if i + 1 == n { code.op(op::STOP) } else { code };
        t.do_action(&code.finish());
        t.show_frame();
    }
    movie(8, 640, 480, 30, &t, false)
}

fn set(object: &str, name: &str, v: Asm) -> Asm {
    path(object).push(&[Push::Str(name.into())]).then(v).op(op::SET_MEMBER)
}

fn func() -> Asm {
    Asm::new().function("", &[], Asm::new())
}

fn register(name: &str, class: Asm) -> Asm {
    Asm::new().call_method(path("Object"), "registerClass", vec![value(Push::Str(name.into())), class]).op(op::POP)
}

fn spin() -> Asm {
    Asm::new().label("top").push(&[Push::Bool(true)]).if_true("top")
}

fn same(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::Object(x), Value::Object(y)) if x == y)
}

#[test]
fn a_stopped_movies_names_in_global_are_put_back() {
    let disc = Asm::new()
        .then(set("_global", "Equipment", func()))
        .then(set("_global", "discEquipment", path("_global.Equipment")))
        .then(register("Equipment", path("_global.Equipment")))
        .then(set("_global", "ns", Asm::new().push(&[Push::Int(0), Push::Str("Object".into())]).op(op::NEW_OBJECT)))
        .then(set("_global.ns", "Shared", func()))
        .then(set("_global", "discShared", path("_global.ns.Shared")))
        .then(set("_global", "keep", value(Push::Str("disc".into()))));
    let pkg = Asm::new()
        .then(set("_global", "Equipment", func()))
        .then(register("Equipment", path("_global.Equipment")))
        .then(set("_global.ns", "Shared", func()))
        .then(set("_global", "PkgOnly", func()))
        .then(register("PkgSym", path("_global.PkgOnly")))
        .then(set("_global", "pkgns", Asm::new().push(&[Push::Int(0), Push::Str("Object".into())]).op(op::NEW_OBJECT)))
        .then(set("_global.pkgns", "C", func()))
        .then(path("_global").push(&[Push::Str("keep".into())]).op(0x3A).op(op::POP))
        .then(spin());
    let mut w = world(frames(vec![Asm::new(), pkg]), Some(one_frame(disc.finish())));
    w.frames(3);
    assert_eq!(w.stopped().len(), 1);
    let (equipment, disc_equipment) = (w.global("Equipment"), w.global("discEquipment"));
    assert!(same(&equipment, &disc_equipment), "{equipment:?} {disc_equipment:?}");
    assert!(same(w.vm.classes.get("Equipment").expect("registered"), &disc_equipment));
    let ns = w.global("ns");
    let shared = w.vm.ctx(&mut w.lib, &mut w.player).get_member(&ns, "Shared").unwrap_or_default();
    assert!(same(&shared, &w.global("discShared")));
    assert!(matches!(w.global("keep"), Value::String(s) if &*s == "disc"));
    assert!(matches!(w.global("PkgOnly"), Value::Undefined));
    assert!(matches!(w.global("pkgns"), Value::Undefined));
    assert!(!w.vm.classes.contains_key("PkgSym"));
    assert!(w.vm.sandbox.journals.is_empty());
}

#[test]
fn a_name_written_since_the_stopped_movie_is_left() {
    let pkg = frames(vec![set("_global", "Shared", func()), spin()]);
    let disc = set("_global", "Shared", value(Push::Str("disc".into())));
    let mut w = world(pkg, Some(one_frame(disc.finish())));
    w.frames(3);
    assert_eq!(w.stopped().len(), 1);
    assert!(matches!(w.global("Shared"), Value::String(s) if &*s == "disc"));
}

#[test]
fn a_stop_tells_where_its_clips_were() {
    let mut w = world(one_frame(spin().finish()), None);
    w.frames(2);
    let stops = w.vm.take_stops();
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].places, vec!["_level0".to_string()]);
    assert!(w.vm.take_stops().is_empty());
}

#[test]
fn the_names_a_package_movie_changes_are_capped() {
    let many = |target: &str| {
        Asm::new()
            .push(&[Push::Str("i".into()), Push::Int(0)])
            .op(op::SET_VARIABLE)
            .label("loop")
            .then(path(target))
            .push(&[Push::Str("n".into())])
            .then(path("i"))
            .op(op::ADD2)
            .push(&[Push::Int(1)])
            .op(op::SET_MEMBER)
            .push(&[Push::Str("i".into())])
            .then(path("i"))
            .op(op::INCREMENT)
            .op(op::SET_VARIABLE)
            .then(path("i"))
            .push(&[Push::Int(40_000)])
            .op(op::LESS2)
            .if_true("loop")
    };
    let mut w = world(frames(vec![many("_global"), many("_level1")]), Some(one_frame(Asm::new().finish())));
    w.frames(3);
    let stops = w.stopped();
    assert!(stops.len() == 1 && stops[0].contains("names of the game's objects changed"), "{stops:?}");
    assert!(matches!(w.global("n0"), Value::Undefined));
}

#[test]
fn a_stopped_movie_loaded_into_a_clip_tells_its_clip_and_its_load() {
    let disc = Asm::new()
        .call_method(path("this"), "createEmptyMovieClip", vec![value(Push::Str("slot".into())), value(Push::Int(1))])
        .op(op::POP)
        .call_method(path("slot"), "loadMovie", vec![value(Push::Str("views/pkg.swf".into()))])
        .op(op::POP);
    let mut files = HashMap::new();
    files.insert("data/common/fe/views/pkg.gfx".to_string(), one_frame(spin().finish()));
    files.insert("data/common/fe/views/disc.gfx".to_string(), one_frame(disc.finish()));
    let packages = vec!["data/common/fe/views/pkg.gfx".to_string()];
    let mut w = World { vm: Vm::new(), lib: Library::new(Box::new(Files { files, packages })), player: Player::new() };
    let d = w.lib.load_movie("views/disc.gfx").expect("the disc movie loads");
    w.vm.load_level(&mut w.lib, &mut w.player, d, 0);
    w.frames(3);
    let stops = w.vm.take_stops();
    assert_eq!(stops.len(), 1, "{:?}", w.stopped());
    let m = stops[0].movie;
    assert!(w.lib.origin(m).is_some(), "the package's movie stopped");
    assert_eq!(stops[0].places, vec!["_level0.slot".to_string()]);
    assert_eq!(w.vm.package_load_target(&mut w.lib, &mut w.player, m).as_deref(), Some("_level0.slot"));
    assert!(w.vm.drop_stopped_load(m));
    assert!(!w.vm.drop_stopped_load(m) && !w.vm.reload_stopped(m));
    assert_eq!(w.vm.package_load_target(&mut w.lib, &mut w.player, m), None);
}
