use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::super::files;
use super::super::nav::Chart;
use super::super::plan::{Base, Offer, Plan};
use crate::id::ContentId;
use crate::package::PackageSource;
use crate::registry::{Asset, Layer, Source};
use crate::test_dir::TestDir;

fn chart() -> Value {
    let load = |v: &str| json!([["loadView", [v]]]);
    let unload = |v: &str| json!([["unloadView", [v]]]);
    json!({"name": "root", "initial": {"targets": ["bootlogo"]}, "states": [
        {"name": "bootlogo", "initial": {"targets": ["BootLogoIdle"]}, "states": [
            {"name": "BootLogoIdle", "transitions": [
                {"event": "go_to_ssx_login", "targets": ["SSXBootLogin"]},
                {"event": "go_to_getonlinepass", "targets": ["BootOnlinePass"]},
                {"event": "start", "targets": ["Menu"]}]},
            {"name": "SSXBootLogin", "initial": {"targets": ["SSXBootLoginIdle"]},
                "onEnter": load("loginbanner"), "onExit": unload("loginbanner"),
                "transitions": [{"event": "complete_ssx_login", "targets": ["Menu"]}], "states": [
                {"name": "SSXBootLoginIdle", "transitions": [
                    {"event": "go_to_ssx_login_info", "targets": ["SSXBootLoginInfo"]}]},
                {"name": "SSXBootLoginInfo", "onEnter": load("logininfo"), "onExit": unload("logininfo"),
                    "transitions": [{"event": "back", "targets": ["SSXBootLoginIdle"]}]}]},
            {"name": "BootOnlinePass", "onEnter": load("onlinepass"), "onExit": unload("onlinepass"),
                "transitions": [{"event": "complete_getonlinepass", "targets": ["Menu"]}]}]},
        {"name": "Menu", "onEnter": load("menu"), "onExit": unload("menu"),
            "transitions": [{"event": "go_back", "targets": ["bootlogo"]}]}]})
}

fn base() -> Base {
    let mut b = Base { nav: chart(), ..Base::default() };
    for v in ["loginbanner", "logininfo", "onlinepass", "menu"] {
        b.view_models.insert(v.into(), files::view_model(&json!({"view": v, "dataproviders": []})).unwrap());
    }
    b
}

const MANIFEST: &str = r#"
[resource]
name = "mine"
version = "1.0.0"
api = 2
[add]
"ui/nav/open" = "ui/open.json"
"ui/nav/load" = "ui/load.json"
"ui/nav/invoke" = "ui/invoke.json"
"ui/nav/fine" = "ui/fine.json"
"ui/viewmodels/over" = "ui/over.json"
[override]
"ssx:ui/viewmodels/logininfo" = "ui/logininfo.json"
"ssx:ui/views/logininfo" = "ui/logininfo.swf"
"ssx:ui/views/menu" = "ui/menu.swf"
[actionscript]
files = ["ui/*.swf"]
"#;

const FLOW: [&str; 7] = [
    "mine:ui/nav/open",
    "mine:ui/nav/load",
    "mine:ui/nav/invoke",
    "mine:ui/nav/fine",
    "mine:ui/viewmodels/over",
    "ssx:ui/viewmodels/logininfo",
    "ssx:ui/ssxgame",
];

fn id(s: &str) -> ContentId {
    s.parse().unwrap()
}

fn bytes(a: Asset) -> std::sync::Arc<[u8]> {
    match a {
        Asset::Bytes(b) => b,
        _ => panic!("not bytes"),
    }
}

fn package(whole: Option<Value>) -> (TestDir, PackageSource, BTreeMap<ContentId, Vec<Offer>>) {
    let dir = TestDir::new("signin");
    let fragment = |mut v: Value| {
        v["format"] = json!(1);
        v.to_string()
    };
    let open = json!({"transitions": [{"state": "Menu", "transition": {"event": "mine:open",
        "targets": ["SSXBootLoginInfo"]}}]});
    dir.write("pkg/ui/open.json", &fragment(open));
    let load = json!({"onEnter": [{"state": "Menu", "actions": [["loadView", ["logininfo"]]]}]});
    dir.write("pkg/ui/load.json", &fragment(load));
    let invoke = json!({"onEnter": [{"state": "Menu", "actions": [["invoke", ["go_to_ssx_login"]]]}]});
    dir.write("pkg/ui/invoke.json", &fragment(invoke));
    let fine = json!({"transitions": [{"state": "BootLogoIdle", "transition": {"event": "mine:menu",
        "targets": ["Menu"]}}]});
    dir.write("pkg/ui/fine.json", &fragment(fine));
    dir.write("pkg/ui/over.json", r#"{"view": "logininfo", "dataproviders": []}"#);
    dir.write("pkg/ui/logininfo.json", r#"{"view": "logininfo", "dataproviders": []}"#);
    let movie = crate::ui::write::movie(8, 1280, 720, 30, crate::ui::write::Tags::new().show_frame(), false);
    dir.write_bytes("pkg/ui/logininfo.swf", &movie);
    dir.write_bytes("pkg/ui/menu.swf", &movie);
    let mut manifest = MANIFEST.to_string();
    if let Some(w) = whole {
        manifest = manifest.replace("[override]\n", "[override]\n\"ssx:ui/ssxgame\" = \"ui/ssxgame.json\"\n");
        dir.write("pkg/ui/ssxgame.json", &w.to_string());
    }
    dir.write("pkg/resource.toml", &manifest);
    let pkg = PackageSource::open(&dir.0.join("pkg")).unwrap();
    let mut offers: BTreeMap<ContentId, Vec<Offer>> = BTreeMap::new();
    for f in FLOW {
        let Ok(a) = pkg.load(&id(f)) else { continue };
        let o = Offer { source: "mine".into(), layer: Layer::ClientMods, priority: 0, bytes: bytes(a) };
        offers.entry(id(f)).or_default().push(o);
    }
    (dir, pkg, offers)
}

fn lines(p: &Plan) -> Vec<String> {
    p.refused.iter().map(|r| r.line()).collect()
}

#[test]
fn a_package_flow_opens_none_of_the_disc_s_sign_in_screens() {
    let (_dir, pkg, offers) = package(None);
    let p = Plan::build(&base(), &offers);
    let refused: BTreeMap<String, String> = p.refused.iter().map(|r| (r.id.to_string(), r.why.clone())).collect();
    assert_eq!(refused.len(), 4, "{:?}", lines(&p));
    let not_built = "the disc's EA sign-in and Online Pass screens are not built in the port";
    let why = |i: &str| refused.get(i).map_or("", String::as_str);
    assert!(why("mine:ui/nav/open").contains("Menu's transition mine:open enters SSXBootLogin"), "{:?}", lines(&p));
    assert!(why("mine:ui/nav/load").contains("the state Menu: loadView logininfo"), "{:?}", lines(&p));
    assert!(why("mine:ui/nav/invoke").contains("the state Menu: invoke go_to_ssx_login"), "{:?}", lines(&p));
    assert!(why("mine:ui/viewmodels/over").contains("its view logininfo is one of the disc's EA sign-in screens"));
    assert!(["mine:ui/nav/open", "mine:ui/nav/load", "mine:ui/nav/invoke"].iter().all(|i| why(i).ends_with(not_built)));
    let taken: Vec<&str> = p.fragments.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(taken, ["mine:fine"]);
    let vms: Vec<(&str, &str)> = p.view_models.iter().map(|t| (t.name.as_str(), t.source.as_str())).collect();
    assert_eq!(vms, [("logininfo", "mine")], "the replacement of the sign-in's view model: taken as any other");
    let c = Chart::read(p.nav.as_ref().unwrap()).unwrap();
    assert!(super::chart(&c).is_ok() && c.state("Menu").unwrap().on_enter.len() == 1);
    assert_eq!(super::super::Flow::of(&id("ssx:ui/views/logininfo")), None);
    assert_eq!(
        bytes(pkg.load(&id("ssx:ui/views/logininfo")).unwrap()),
        bytes(pkg.load(&id("ssx:ui/views/menu")).unwrap())
    );
}

#[test]
fn a_whole_chart_enters_the_sign_in_screens_only_on_their_events() {
    let (_dir, _pkg, offers) = package(Some(chart()));
    let p = Plan::build(&base(), &offers);
    assert!(p.whole_nav.is_some(), "{:?}", lines(&p));
    let mut on_start = chart();
    on_start["states"][0]["states"][0]["transitions"][2]["targets"] = json!(["SSXBootLogin"]);
    let mut by_default = chart();
    by_default["states"][0]["initial"]["targets"] = json!(["SSXBootLogin"]);
    let mut first_child = chart();
    first_child["states"][0].as_object_mut().unwrap().remove("initial");
    first_child["states"][0]["states"].as_array_mut().unwrap().swap(0, 1);
    let mut at_start = chart();
    at_start["name"] = json!("WelcomHubOnlinePass");
    let cases = [
        (on_start, "the state BootLogoIdle's transition start enters SSXBootLogin"),
        (by_default.clone(), "the state bootlogo enters SSXBootLogin by default"),
        (first_child, "the state bootlogo enters SSXBootLogin by default"),
        (at_start, "the chart starts in WelcomHubOnlinePass"),
    ];
    for (whole, want) in cases {
        let (_dir, _pkg, offers) = package(Some(whole));
        let p = Plan::build(&base(), &offers);
        let r = p.refused.iter().find(|r| r.id == id("ssx:ui/ssxgame")).map(|r| r.why.as_str()).unwrap_or("");
        assert!(p.whole_nav.is_none() && r.starts_with(want), "{want}: {:?}", lines(&p));
    }
    assert!(super::chart(&Chart::read(&chart()).unwrap()).is_ok());
    assert!(super::chart(&Chart::read(&by_default).unwrap()).is_err());
}
