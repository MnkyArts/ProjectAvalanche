use std::collections::HashMap;

use ssx_content::ui::asm::{Asm, Push, op, path, value};
use ssx_content::ui::write::{Tags, movie};

use super::{BridgeValue, caps};
use crate::avm1::Vm;
use crate::display::Player;
use crate::fs::{FileSource, PackageOrigin};
use crate::library::{Library, MovieId};

struct Files(HashMap<String, Vec<u8>>);

const PKG: &str = "data/common/fe/views/pkg.gfx";

impl FileSource for Files {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
    fn exists(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }
    fn list(&self, _: &str, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn image(&self, path: &str) -> anyhow::Result<crate::image::ImageData> {
        anyhow::bail!("{path}: no images")
    }
    fn package_origin(&self, path: &str) -> Option<PackageOrigin> {
        (path == PKG).then(|| PackageOrigin {
            id: ssx_content::ui::movie_id(path, false).expect("a movie path"),
            source: "proof".into(),
        })
    }
}

fn one_frame(code: Asm) -> Vec<u8> {
    let mut t = Tags::new();
    t.do_action(&code.finish());
    t.show_frame();
    movie(8, 640, 480, 30, &t, false)
}

struct World {
    vm: Vm,
    lib: Library,
    player: Player,
    movie: MovieId,
}

fn world(pkg: Asm, disc: Option<Asm>, enabled: bool) -> World {
    let mut files = HashMap::new();
    files.insert(PKG.to_string(), one_frame(pkg));
    if let Some(d) = disc {
        files.insert("data/common/fe/views/disc.gfx".to_string(), one_frame(d));
    }
    let mut lib = Library::new(Box::new(Files(files)));
    let mut player = Player::new();
    let mut vm = Vm::new();
    vm.bridge.enabled = enabled;
    let movie = lib.load_movie("views/pkg.gfx").expect("the package movie loads");
    vm.load_level(&mut lib, &mut player, movie, 0);
    if lib.files().exists("data/common/fe/views/disc.gfx") {
        let d = lib.load_movie("views/disc.gfx").expect("the disc movie loads");
        vm.load_level(&mut lib, &mut player, d, 1);
    }
    World { vm, lib, player, movie }
}

impl World {
    fn invoke(&mut self, name: &str, args: &[BridgeValue]) -> Result<BridgeValue, String> {
        self.vm.movie_invoke(&mut self.lib, &mut self.player, self.movie, name, args, None)
    }
}

fn s(x: &str) -> Push {
    Push::Str(x.into())
}

fn call(name: &str, args: Vec<Asm>) -> Asm {
    let mut all = vec![value(s(name))];
    all.extend(args);
    Asm::new().call_method(path("flash.external.ExternalInterface"), "call", all).op(op::POP)
}

fn add_callback(name: &str, body: Asm) -> Asm {
    let f = Asm::new().function("", &["x"], body);
    Asm::new().call_method(
        path("flash.external.ExternalInterface"),
        "addCallback",
        vec![value(s(name)), value(Push::Null), f],
    )
}

#[test]
fn a_package_movies_call_is_copied_for_its_luau() {
    let list = Asm::new().push(&[Push::Int(4), Push::Int(3), Push::Int(2)]).op(op::INIT_ARRAY);
    let map = Asm::new().push(&[s("a"), Push::Bool(true), Push::Int(1)]).op(op::INIT_OBJECT);
    let code = call("hello", vec![value(Push::Int(1)), value(s("two")), list, map]);
    let mut w = world(code, None, true);
    let calls = w.vm.take_movie_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].name, "hello");
    assert_eq!(calls[0].movie, w.movie);
    let want = vec![
        BridgeValue::Number(1.0),
        BridgeValue::String("two".into()),
        BridgeValue::List(vec![BridgeValue::Number(3.0), BridgeValue::Number(4.0)]),
        BridgeValue::Map(vec![("a".into(), BridgeValue::Bool(true))]),
    ];
    assert_eq!(calls[0].args, want);
}

#[test]
fn without_a_handler_a_call_is_undefined_and_the_executables_warning_noted() {
    let mut w = world(call("hello", vec![]), None, false);
    assert!(w.vm.take_movie_calls().is_empty());
    let warned = w.vm.diag.counts.keys().any(|(k, d)| k == "ExternalInterface" && d.contains("not installed"));
    assert!(warned);
}

#[test]
fn a_disc_movies_code_never_reaches_a_package() {
    let disc = call("from_disc", vec![]).then(add_callback("cb", Asm::new().push(&[Push::Int(1)]).op(op::RETURN)));
    let mut w = world(Asm::new(), Some(disc), true);
    assert!(w.vm.take_movie_calls().is_empty());
    assert_eq!(w.vm.bridge.refused, 2);
    assert!(w.vm.bridge.names(w.movie).is_empty());
    let told = w.vm.bridge.take_refusals();
    assert_eq!(told.len(), 2);
    assert!(told.iter().all(|r| r.movie.is_none() && r.what.contains("a disc movie's code never reaches a package")));
    assert!(w.vm.bridge.take_refusals().is_empty());
}

#[test]
fn a_callback_runs_with_copied_values_and_its_result_comes_back() {
    let echo = add_callback("echo", Asm::new().strs(&["x"]).op(op::GET_VARIABLE).op(op::RETURN)).op(op::POP);
    let mut w = world(echo, None, true);
    assert_eq!(w.vm.bridge.names(w.movie), vec!["echo"]);
    let v = BridgeValue::Map(vec![("k".into(), BridgeValue::List(vec![BridgeValue::String("v".into())]))]);
    assert_eq!(w.invoke("echo", std::slice::from_ref(&v)), Ok(v));
    assert!(w.invoke("missing", &[]).is_err_and(|e| e.contains("no callback missing")));
}

#[test]
fn values_past_the_caps_are_refused_both_ways() {
    let mut code = Asm::new().push(&[s("s"), s("x")]).op(op::SET_VARIABLE);
    for _ in 0..20 {
        code = code.push(&[s("s"), s("s")]).op(op::GET_VARIABLE).strs(&["s"]).op(op::GET_VARIABLE);
        code = code.op(op::ADD2).op(op::SET_VARIABLE);
    }
    code = code.push(&[s("a"), Push::Int(0)]).op(op::INIT_ARRAY).op(op::SET_VARIABLE);
    for _ in 0..20 {
        code = code.push(&[s("a"), s("a")]).op(op::GET_VARIABLE).push(&[Push::Int(1)]).op(op::INIT_ARRAY);
        code = code.op(op::SET_VARIABLE);
    }
    let var = |n: &str| Asm::new().strs(&[n]).op(op::GET_VARIABLE);
    code = code.then(call("big", vec![var("s")])).then(call("deep", vec![var("a")]));
    code = code.then(call("func", vec![Asm::new().function("", &[], Asm::new())]));
    let mut w = world(code, None, true);
    assert!(w.vm.take_movie_calls().is_empty());
    assert_eq!(w.vm.bridge.refused, 3);
    let notes: Vec<&String> = w.vm.diag.counts.keys().filter(|(k, _)| k == "bridge refused").map(|(_, d)| d).collect();
    assert!(notes.iter().any(|d| d.contains("a string of 1048576 bytes")), "{notes:?}");
    assert!(notes.iter().any(|d| d.contains("nested deeper than 16")), "{notes:?}");
    assert!(notes.iter().any(|d| d.contains("a function cannot cross")), "{notes:?}");
    assert!(w.vm.sandbox.stopped.is_empty());
    let told = w.vm.bridge.take_refusals();
    assert_eq!(told.len(), 3);
    assert!(told.iter().all(|r| r.movie == Some(w.movie)), "{told:?}");
    assert!(told[0].what.starts_with("big: a string of 1048576 bytes"), "{told:?}");
    let long = BridgeValue::String("x".repeat(caps::STRING_BYTES + 1));
    let f = var_fn(&mut w);
    w.vm.bridge.callbacks.insert((w.movie, "cb".into()), (crate::avm1::value::Value::Null, f));
    assert!(w.invoke("cb", &[long]).is_err_and(|e| e.contains("a string of 65537 bytes")));
    let mut deep = BridgeValue::Nil;
    for _ in 0..=caps::DEPTH {
        deep = BridgeValue::List(vec![deep]);
    }
    assert!(w.invoke("cb", &[deep]).is_err_and(|e| e.contains("nested deeper")));
    let many = vec![BridgeValue::Nil; caps::ARGS + 1];
    assert!(w.invoke("cb", &many).is_err_and(|e| e.contains("at most 64")));
}

fn var_fn(w: &mut World) -> crate::avm1::value::Value {
    let mut cx = w.vm.ctx(&mut w.lib, &mut w.player);
    crate::avm1::value::Value::Object(cx.new_native(crate::avm1::builtins::no_op))
}

#[test]
fn a_call_flood_stops_the_movie_at_the_sandboxs_call_cap() {
    let code = Asm::new()
        .push(&[s("i"), Push::Int(0)])
        .op(op::SET_VARIABLE)
        .label("top")
        .then(call("flood", vec![]))
        .push(&[s("i"), s("i")])
        .op(op::GET_VARIABLE)
        .op(op::INCREMENT)
        .op(op::SET_VARIABLE)
        .strs(&["i"])
        .op(op::GET_VARIABLE)
        .push(&[Push::Int(5000)])
        .op(op::LESS2)
        .if_true("top");
    let mut w = world(code, None, true);
    let calls = w.vm.take_movie_calls();
    let cap = crate::avm1::sandbox::caps::CALLS_PER_FRAME as usize;
    assert_eq!(calls.len(), cap);
    let why = w.vm.sandbox.stopped.get(&w.movie).cloned().unwrap_or_default();
    assert!(why.contains("calls into the game in one frame"), "{why}");
    assert!(w.invoke("anything", &[]).is_err_and(|e| e.contains("stopped")));
}
