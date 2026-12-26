use ssx_ridernet_proto::online::Offline;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::util::{ClientConfig, DLC_WORDS, Setting, UserSettingsLoad, UserSettingsSave};
use ssx_ridernet_proto::{Endpoint, Online};

use super::catalogue::{Catalogue, Document, Kind};
use super::dime::{Dime, Offer, Package};
use super::*;
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::{Language, Localization};
use crate::game::notifications::Notifications;
use crate::game::ridernet::{Link, RiderNet, Session, SignInFailure};
use crate::game::values::UiValues;

const CATALOGUE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<dime>
  <configFormatVersion>1</configFormatVersion>
  <content>
    <dlcs>
      <dlc><uniqueId>0001001</uniqueId><name>dlc_presell_japan</name><metaData>_no_entitlement_reqd_</metaData>
        <extensions><fifaStore><contentId>dlc_presell_japan</contentId></fifaStore></extensions></dlc>
      <dlc><uniqueId>0001005</uniqueId><name>dlc_presell_mac</name>
        <extensions><fifaStore><contentId>dlc_presell_mac</contentId></fifaStore></extensions></dlc>
      <dlc><uniqueId>10000000</uniqueId><name>EA Sports Online Pass - SSX (free)</name>
        <extensions><fifaStore><contentId>ONLINEPASSFREE</contentId></fifaStore></extensions></dlc>
    </dlcs>
    <consumables>
      <consumable><uniqueId>00000010</uniqueId><name>Money Pack - $50000</name><metaData>5</metaData>
        <xenon><purchaseable>true</purchaseable></xenon>
        <extensions><fifaStore><contentId>CONS_MP50K</contentId></fifaStore></extensions></consumable>
      <consumable><uniqueId>00000013</uniqueId><name>Money Pack - $10000000</name><metaData>1000</metaData>
        <xenon><purchaseable>true</purchaseable></xenon>
        <extensions><fifaStore><contentId>CONS_MP10M</contentId></fifaStore></extensions></consumable>
    </consumables>
  </content>
  <extensions><fifaStore><categories>
    <category name="TXT_MP_PACKS"><item id="CONS_MP50K" /><item id="CONS_MP10M" /></category>
    <category name="TXT_MP_ALL_PACKS"><item id="CONS_MP50K" /><item id="CONS_MP10M" /></category>
    <category name="mainmenuoffers"></category>
  </categories></fifaStore></extensions>
</dime>"#;

fn catalogue() -> Catalogue {
    Catalogue::parse(CATALOGUE.as_bytes()).expect("the test's catalogue")
}

#[test]
fn the_catalogue_s_entries_ids_and_categories() {
    let c = catalogue();
    let ids: Vec<(Kind, u32)> = c.entries.iter().map(|e| (e.kind, e.id)).collect();
    assert_eq!(
        ids,
        [
            (Kind::Dlc, 0x1001),
            (Kind::Dlc, 0x1005),
            (Kind::Dlc, 0x1000_0000),
            (Kind::Consumable, 0x10),
            (Kind::Consumable, 0x13)
        ]
    );
    assert_eq!(c.category(PACKS).map(|k| k.items.len()), Some(2));
    assert!(c.category("mainmenuoffers").is_some_and(|k| k.items.is_empty()));
    assert!(c.category("TXT_NONE").is_none());
    let mp10m = c.entry(0x13).map(|e| (e.content_id.as_slice(), e.meta.as_str()));
    assert_eq!(mp10m, Some((&b"CONS_MP10M"[..], "1000")));
}

#[test]
fn a_hostile_catalogue_is_refused() {
    let deep = format!("<dime>{}{}</dime>", "<a>".repeat(20), "</a>".repeat(20));
    let big = format!("<dime>{}</dime>", " ".repeat(catalogue::MAX_BYTES));
    let entity = "<dime><content><dlcs><dlc><uniqueId>&x;</uniqueId></dlc></dlcs></content></dime>";
    let doctype = "<!DOCTYPE dime [<!ENTITY x \"y\">]><dime/>";
    let cdata = "<dime><content><dlcs><dlc><uniqueId><![CDATA[]]>1</uniqueId></dlc></dlcs></content></dime>";
    for doc in [deep.as_str(), &big, entity, doctype, cdata, "<dime/><dime/>", "<dime><a></dime>", "x<dime/>"] {
        assert!(Catalogue::parse(doc.as_bytes()).is_err(), "{}", &doc[..doc.len().min(60)]);
    }
    assert!(Catalogue::parse(b"\xff\xfe<dime/>").is_err(), "not UTF-8");
}

struct Fake {
    net: Scripted,
    offline: Option<Offline>,
    link: Link,
    table: Notifications,
}

impl RiderNet for Fake {
    fn online(&mut self) -> &mut dyn Online {
        match &mut self.offline {
            Some(offline) => offline,
            None => &mut self.net,
        }
    }
    fn entered(&mut self) -> Session {
        Session::SignedIn { name: "ann".into() }
    }
    fn can_sign_in(&self) -> bool {
        true
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        Ok(())
    }
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        None
    }
    fn cancel_sign_in(&mut self) {}
    fn link(&self) -> Link {
        self.link
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
    fn notifications(&self) -> &Notifications {
        &self.table
    }
    fn client_config(&self) -> Option<&ClientConfig> {
        None
    }
}

struct Shop {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
    rn: Fake,
}

impl Shop {
    fn new() -> Self {
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        fe.economy = Economy::new(Dime::new(Document::parse(CATALOGUE.as_bytes()).expect("parsed"), Vec::new()));
        fe.economy.dime.update_content(0, "");
        crate::game::economy::moneypack::construct(&mut fe);
        fe.hub_status = AUTHENTICATED;
        fe.economy.state_changed(AUTHENTICATED);
        let rn = Fake { net: Scripted::new(), offline: None, link: Link::Connected, table: Notifications::default() };
        let loc = Localization::empty(Language::English);
        Shop { fe, values: UiValues::new(), loc, nav: Vec::new(), rn }
    }

    fn call<R>(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> R {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        f(
            &mut self.fe,
            &mut FeEnv {
                values,
                loc,
                nav_events,
                nav_idle: true,
                ridernet: &mut self.rn,
                live_events: (&mut Default::default(), 0),
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        )
    }

    fn update(&mut self) {
        self.call(moneypack::update);
        self.call(update);
    }

    fn logged(&self, what: &str) -> bool {
        self.fe.log.iter().any(|l| l.contains(what))
    }

    fn saves(&self) -> Vec<[i32; DLC_WORDS]> {
        (0..self.rn.net.sent().len())
            .filter_map(|i| self.rn.net.sent_request::<UserSettingsSave>(i))
            .filter_map(Result::ok)
            .filter_map(|s| match s {
                Setting::DlcKey(w) => Some(w),
                Setting::FirstTimeFlag => None,
            })
            .collect()
    }
}

fn words(state: i32, base: i32) -> [i32; DLC_WORDS] {
    let mut w = [0; DLC_WORDS];
    (w[0], w[7]) = (state, base);
    w
}

#[test]
fn a_request_without_offers_opens_the_no_offers_popup() {
    let mut s = Shop::new();
    s.update();
    assert!(s.fe.economy.gate, "status 6 opens the gate (0x8249BE10)");
    s.call(moneypack::request);
    assert!(s.logged("play-sound 2"), "{:?}", s.fe.log);
    assert!(s.logged("{0, 2}"));
    assert_eq!(s.fe.economy.packs.queued, "moneypack_nooffers_popup");
    s.values.set_bool(crate::game::fe::pause::POPUP_IS_ACTIVE, true);
    s.update();
    assert!(s.nav.is_empty(), "a popup active: the queued one waits (0x825F1504)");
    s.values.set_bool(crate::game::fe::pause::POPUP_IS_ACTIVE, false);
    s.update();
    assert_eq!(s.nav, ["moneypack_nooffers_popup"]);
    assert!(s.fe.economy.packs.queued.is_empty());
}

#[test]
fn each_failed_check_queues_its_popup() {
    let mut s = Shop::new();
    use ssx_assets::career::profile::ATTRIB_CREDITS;
    s.rn.link = Link::SignedOut;
    s.fe.profile.attribs.insert(ATTRIB_CREDITS, moneypack::MAX_BANK);
    s.call(moneypack::request);
    assert_eq!(s.fe.economy.packs.queued, "moneypack_nofirstpartyconn_popup");
    s.rn.link = Link::Connected;
    s.call(moneypack::request);
    assert_eq!(s.fe.economy.packs.queued, "moneypack_max_bank_popup");
    s.fe.profile.attribs.insert(ATTRIB_CREDITS, moneypack::MAX_BANK - 1);
    s.fe.hub_status = 4;
    s.fe.economy.state_changed(4);
    s.update();
    s.call(moneypack::request);
    assert_eq!(s.fe.economy.packs.queued, "moneypack_noconnection_popup");
    assert_eq!(s.values.str(crate::game::fe::popup::POPUP_BODY), "TXT_ADDMONEY_ERROR_POPUP_MESSAGE_NO_CONNECTION");
    s.rn.link = Link::Unreachable;
    s.call(moneypack::request);
    let body = "TXT_ADDMONEY_ERROR_POPUP_MESSAGE_NO_FIRST_PARTY_CONNECTION";
    assert_eq!(s.values.str(crate::game::fe::popup::POPUP_BODY), body);
    s.fe.economy.dime = Dime::default();
    s.call(moneypack::request);
    assert_eq!(s.fe.economy.packs.queued, "moneypack_nooffers_popup", "no TXT_MP_PACKS category: code 2");
    moneypack::destroy(&mut s.fe);
    s.fe.economy.packs.queued.clear();
    s.call(moneypack::request);
    assert!(s.fe.economy.packs.queued.is_empty());
}

#[test]
fn the_transaction_loads_dlc_key_and_retries_after_an_error() {
    let mut s = Shop::new();
    s.rn.net.fail(UserSettingsLoad::PATH, ssx_ridernet_proto::OnlineError::TimedOut, 0);
    s.update();
    assert!(s.fe.economy.transaction.busy, "the load in flight (+0x04)");
    s.update();
    assert_eq!((s.fe.economy.transaction.state(), s.fe.economy.transaction.wait), (-1, transaction::RETRY_WAIT - 1));
    for _ in 0..transaction::RETRY_WAIT - 1 {
        s.update();
    }
    assert_eq!(s.rn.net.sent().len(), 1, "no load during the wait");
    s.rn.net.answer::<UserSettingsLoad>(&Setting::DlcKey([0; DLC_WORDS]), 0).expect("scripted");
    s.update();
    s.update();
    assert_eq!(s.rn.net.sent().len(), 2);
    assert_eq!((s.fe.economy.transaction.state(), s.fe.economy.transaction.busy), (0, false));
    s.fe.hub_status = 0;
    s.fe.economy.state_changed(0);
    s.update();
    assert_eq!(s.fe.economy.transaction.state(), -1);
    assert!(!s.fe.economy.gate);
}

#[test]
fn a_loaded_state_0_credits_what_mpur_lacks() {
    use ssx_assets::career::profile::ATTRIB_MPUR;
    let mut s = Shop::new();
    s.fe.profile.attribs.insert(ATTRIB_MPUR, 200_000);
    let before = s.fe.profile.credits();
    s.rn.net.answer::<UserSettingsLoad>(&Setting::DlcKey(words(0, 250_000)), 0).expect("scripted");
    s.update();
    s.update();
    assert_eq!(s.fe.profile.credits(), before + 50_000);
    assert_eq!(s.fe.profile.attribs.get(&ATTRIB_MPUR), Some(&250_000));
    assert_eq!(crate::game::bank::balance(&s.values), before + 50_000);
    assert!(s.logged("0xC89877DC {50000"));
    let mut t = std::mem::take(&mut s.fe.economy.transaction);
    t.words = words(0, 250_000);
    assert_eq!(transaction::credit(&mut t, &mut s.fe.profile, &mut s.values), 0);
    s.fe.profile.attribs.insert(ATTRIB_MPUR, i64::from(i32::MAX) - 10);
    t.words = words(0, i32::MAX);
    assert_eq!(transaction::credit(&mut t, &mut s.fe.profile, &mut s.values), 10);
    assert_eq!(s.fe.profile.attribs.get(&ATTRIB_MPUR), Some(&i64::from(i32::MAX)));
}

#[test]
fn a_bought_pack_is_consumed_saved_three_times_and_credited() {
    let mut s = Shop::new();
    assert!(s.fe.economy.dime.offer(Offer { id: 0x10, count: 5 }));
    let before = s.fe.profile.credits();
    s.rn.net.answer::<UserSettingsLoad>(&Setting::DlcKey(words(0, 0)), 0).expect("scripted");
    for _ in 0..3 {
        s.rn.net.answer::<UserSettingsSave>(&ssx_ridernet_proto::Empty {}, 0).expect("scripted");
    }
    s.update();
    s.update();
    s.fe.economy.scan_count = 1_000;
    s.call(|fe, env| select(fe, env, 0x10));
    s.update();
    assert_eq!(s.nav, ["moneypack_waiting_popup"], "opened at the provider's update (0x825F14B0)");
    assert!(s.fe.economy.packs.wait_shown);
    for _ in 0..12 {
        s.update();
    }
    let saves = s.saves();
    assert_eq!(saves.len(), 3, "{:?}", s.fe.log);
    assert_eq!(&saves[0][..8], &[1, 7, 0x10, 5, 0, 0, 50_000, 0]);
    assert_eq!(&saves[1][..8], &[2, 7, 0x10, 5, 0, 0, 50_000, 50_000]);
    assert_eq!(&saves[2][..8], &[0, 0, 0x10, 0, 0, 0, 0, 50_000]);
    assert_eq!(s.fe.profile.credits(), before + 50_000);
    assert!(s.logged("{50000, 0}"));
    assert!(s.nav.iter().any(|n| n == "moneypack_close_waiting_popup"));
    assert!(!s.fe.economy.packs.wait_shown && s.fe.economy.packs.queued.is_empty(), "code 0: no further popup");
    assert_eq!(s.fe.economy.dime.record(0x10).map(|r| r.count), Some(0));
}

#[test]
fn the_waiting_popup_ends_on_a_lost_connection_or_cancel() {
    let mut s = Shop::new();
    assert!(s.fe.economy.dime.offer(Offer { id: 0x13, count: 1 }));
    s.values.set_int(0x22F, 2);
    s.update();
    s.call(|fe, env| select(fe, env, 0x13));
    for _ in 0..4 {
        s.update();
    }
    assert!(s.fe.economy.packs.wait_shown);
    assert_eq!(s.fe.economy.transaction.state(), -1);
    s.values.set_int(0x22F, 0);
    s.update();
    assert!(s.logged("{0, 1}"));
    assert!(!s.fe.economy.packs.wait_shown);
    assert_eq!(s.fe.economy.packs.queued, "moneypack_noconnection_popup");
    let mut s = Shop::new();
    s.call(|fe, env| select(fe, env, -1));
    assert!(s.logged("{0, 6}"));
    assert!(s.fe.economy.packs.queued.is_empty(), "the queued waiting popup dropped, code 6 shows none");
}

#[test]
fn game_mode_3_offline_clears_the_queued_popup() {
    let mut s = Shop::new();
    s.fe.game_mode = 3;
    assert!(!s.fe.signin.hub.manager.service_connected());
    s.call(|fe, env| moneypack::result(fe, env, 0, 3));
    assert!(s.fe.economy.packs.queued.is_empty());
    assert!(s.logged("0x82401E28 answered 0: the queued popup cleared"));
    let mut s = Shop::new();
    s.fe.game_mode = 2;
    s.call(|fe, env| moneypack::result(fe, env, 0, 3));
    assert_eq!(s.fe.economy.packs.queued, "moneypack_parental_popup");
}

#[test]
fn game_mode_3_online_keeps_the_queued_popup() {
    let mut s = Shop::new();
    s.fe.game_mode = 3;
    s.fe.signin.hub.pump(Link::Connected);
    assert!(s.fe.signin.hub.manager.service_connected());
    s.call(|fe, env| moneypack::result(fe, env, 0, 3));
    assert_eq!(s.fe.economy.packs.queued, "moneypack_parental_popup");
    assert!(s.logged("0x82401E28 answered 1: the queued popup kept"));
    s.update();
    assert!(s.nav.iter().any(|n| n == "moneypack_parental_popup"), "{:?}", s.nav);
}

#[test]
fn the_store_events() {
    let mut e = Economy::new(Dime::default());
    e.scan_count = 200;
    assert_eq!(e.store_event(EVENT_RESCAN), []);
    assert_eq!(e.scan_count, 0);
    assert_eq!(e.store_event(EVENT_STORE), [Effect::Post(STORE_CHANGED)]);
    assert_eq!(e.store_event(EVENT_CATALOGUE), [Effect::Post(STORE_CHANGED)], "+0x50 clear");
    assert_eq!(e.store_event(0xDEA1_5002), []);
    e.dlc_armed = true;
    let rebuild = [Effect::DlcTask, Effect::Post(DROP_DB_REBUILD), Effect::Post(STORE_CHANGED)];
    assert_eq!(e.store_event(EVENT_CATALOGUE), rebuild);
    assert_eq!(e.store_event(EVENT_STORE), [Effect::Post(STORE_CHANGED)], "0xDEA15000 has no +0x50 branch");
    assert_eq!(e.store_event(EVENT_RESCAN), []);
}

#[test]
fn the_store_events_posts_reach_their_listeners() {
    let mut s = Shop::new();
    let cache = crate::game::liveevents::cache::EventCache::default();
    assert!(!s.fe.signin.licensed);
    deliver(&mut s.fe, &cache, &mut s.loc, EVENT_RESCAN);
    assert!(!s.fe.signin.licensed && s.fe.log.is_empty(), "0xDEA15003 posts nothing");
    deliver(&mut s.fe, &cache, &mut s.loc, EVENT_STORE);
    assert!(s.fe.signin.licensed, "0x82457FAC: a valid pass");
    assert!(s.logged("0xDEA15000 → 0x8249DC30: message 0xEAE4E621 → 0x82457D60: 0 store rows"));
    s.fe.signin.licensed = false;
    deliver(&mut s.fe, &cache, &mut s.loc, EVENT_CATALOGUE);
    assert!(s.fe.signin.licensed);
    assert!(!s.logged("0xE8A4902F") && !s.logged("0x8249C000"), "+0x50 clear: {:?}", s.fe.log);
    s.fe.economy.dlc_armed = true;
    deliver(&mut s.fe, &cache, &mut s.loc, EVENT_CATALOGUE);
    assert!(s.logged("0xDEA15001 → 0x8249DC30: message 0xE8A4902F, no globe entity"));
    s.fe.log.clear();
    s.fe.scene_made = true;
    deliver(&mut s.fe, &cache, &mut s.loc, EVENT_CATALOGUE);
    let at = |what: &str| s.fe.log.iter().position(|l| l.contains(what)).unwrap_or(usize::MAX);
    let (task, rebuild, changed) = (at("0x8249C000 (no closure) answered 0"), at("0x824F1980"), at("0x82457D60"));
    assert!(task < rebuild && rebuild < changed && changed < s.fe.log.len(), "{:?}", s.fe.log);
    assert!(s.logged("the drop database rebuilt (0 records), 0 drops flagged"));
}

fn online_frame(s: &mut Shop, live: &mut crate::game::liveevents::LiveEvents) {
    crate::game::signin::glue::game_frame(live, Some(&mut s.fe), &mut s.rn, &mut s.values, &mut s.loc, 1.0 / 30.0);
}

#[test]
fn the_check_s_pass_and_the_session_s_reach_the_store() {
    let mut s = Shop::new();
    let mut live = crate::game::liveevents::LiveEvents::default();
    s.rn.link = Link::SignedOut;
    s.fe.economy.scan_count = 50;
    online_frame(&mut s, &mut live);
    s.fe.signin.reset_checks();
    s.fe.signin.start_boot_check(0, false);
    for _ in 0..8 {
        online_frame(&mut s, &mut live);
    }
    let at = |s: &Shop, what: &str| s.fe.log.iter().position(|l| l.contains(what)).unwrap_or(usize::MAX);
    let first = at(&s, "DIME's pass (the catalogue load): 0xDEA15001 {0}");
    let changed = at(&s, "0xDEA15001 → 0x8249DC30: message 0xEAE4E621 → 0x82457D60: 0 store rows");
    let rescan = at(&s, "DIME's pass (the catalogue load): 0xDEA15003 {1}");
    let armed = at(&s, "store +0x50 set (0x824AE7DC)");
    assert!(first < changed && changed < rescan && rescan < armed && armed < s.fe.log.len(), "{:?}", s.fe.log);
    assert!(!s.logged("0xDEA15000") && !s.logged("0xE8A4902F"), "{:?}", s.fe.log);
    assert!(s.fe.signin.licensed && s.fe.economy.dlc_armed);
    assert_eq!(s.fe.economy.scan_count, 0);
    s.fe.log.clear();
    s.rn.link = Link::Connected;
    online_frame(&mut s, &mut live);
    let order = [
        "DIME's pass (USER_CHANGED_EVENT): 0xDEA15001 {0}",
        "0x8249C000 (no closure) answered 0",
        "0xDEA15001 → 0x8249DC30: message 0xE8A4902F",
        "0xDEA15001 → 0x8249DC30: message 0xEAE4E621",
        "DIME's pass (USER_CHANGED_EVENT): 0xDEA15003 {0}",
        "DIME's pass (USER_CHANGED_EVENT): 0xDEA15000 {1}",
        "0xDEA15000 → 0x8249DC30: message 0xEAE4E621",
    ];
    let seen: Vec<usize> = order.iter().map(|w| at(&s, w)).collect();
    assert!(seen.windows(2).all(|w| w[0] < w[1]) && seen[6] < s.fe.log.len(), "{:?}", s.fe.log);
}

#[test]
fn the_meta_update_takes_store_0x52_outside_a_level_s_set_up() {
    let mut s = Shop::new();
    s.fe.economy.load_due = true;
    s.fe.level_start.set_up = true;
    s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    assert!(s.fe.economy.load_due && !s.logged("DIME's pass"), "meta+0xF50 set: no load");
    s.fe.level_start.set_up = false;
    s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    assert!(!s.fe.economy.load_due);
    assert!(s.logged("DIME's pass (the catalogue load): 0xDEA15001 {0}"), "{:?}", s.fe.log);
    assert!(s.logged("DIME's pass (the catalogue load): 0xDEA15000 {1}"), "Connected: the byte set");
}

#[test]
fn the_loader_s_answer_and_the_descriptions() {
    let mut s = Shop::new();
    let file = |name: &str| {
        format!(r#"<contents><item id="CONS_MP50K" name="{name}" description="d {name}"/></contents>"#).into_bytes()
    };
    let mut files: [Option<Vec<u8>>; 6] = Default::default();
    (files[0], files[1]) = (Some(file("50,000")), Some(file("50 000")));
    s.fe.economy.dime = std::mem::take(&mut s.fe.economy.dime).with_descriptions(files);
    let pack = |s: &Shop| {
        let e = s.fe.economy.dime.catalogue.entry(0x10).expect("the pack");
        (e.name.clone(), e.description.clone())
    };
    assert_eq!(pack(&s), ("Money Pack - $50000".to_string(), String::new()));
    s.fe.economy.load_due = true;
    s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    let at = |s: &Shop, what: &str| s.fe.log.iter().position(|l| l.contains(what)).unwrap_or(usize::MAX);
    let (pass, wrote) = (at(&s, "DIME's pass (the catalogue load): 0xDEA15001 {0}"), at(&s, "wrote 1 entries"));
    assert!(pass < wrote && wrote < s.fe.log.len(), "{:?}", s.fe.log);
    assert!(s.logged("dime_descriptions_eng.xml wrote 1 entries"));
    assert!(s.logged("the loader had its 0xDEA15001 (+0x64): no request"), "the catalogue's <dlc>: {:?}", s.fe.log);
    assert_eq!(pack(&s), ("50,000".to_string(), "d 50,000".to_string()));
    s.fe.log.clear();
    s.fe.economy.load_due = true;
    s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    assert!(s.logged("0xD14DE001 {2}, no catalogue load") && !s.logged("DIME's pass"), "{:?}", s.fe.log);
    assert_eq!(pack(&s), ("50,000".to_string(), "d 50,000".to_string()));
}

#[test]
fn the_loader_s_state_8_and_the_records_texts() {
    let mut s = Shop::new();
    let doc = "<dime><configFormatVersion>1</configFormatVersion><fileVersion>1</fileVersion><content><consumables>\
               <consumable><uniqueId>00000010</uniqueId><name>Money Pack - $50000</name>\
               <extensions><fifaStore><contentId>CONS_MP50K</contentId></fifaStore></extensions></consumable>\
               </consumables></content></dime>";
    let mut files: [Option<Vec<u8>>; 6] = Default::default();
    files[0] = Some(br#"<contents><item id="CONS_MP50K" name="50,000" description="a pack"/></contents>"#.to_vec());
    let dime = Dime::new(Document::parse(doc.as_bytes()).expect("parsed"), Vec::new()).with_descriptions(files);
    s.fe.economy.dime = dime;
    assert!(s.fe.economy.dime.offer(Offer { id: 0x10, count: 1 }));
    s.fe.economy.load_due = true;
    s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    assert!(!s.logged("DIME's pass (the catalogue load): 0xDEA15001"), "{:?}", s.fe.log);
    assert!(s.logged("0x83130780: 1 records' name and description again"), "{:?}", s.fe.log);
    assert!(s.logged("no 0xDEA15001 during the load: 0xDEA10002 → 0x83136140: Set"), "{:?}", s.fe.log);
    let record = s.fe.economy.dime.record(0x10).expect("the offered pack");
    assert_eq!((record.name.as_str(), record.description.as_str()), ("50,000", "a pack"));
    s.fe.log.clear();
    s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    let order = ["DIME's pass (DIME's tick): 0xDEA15003 {0}", "DIME's pass (DIME's tick): 0xDEA15000 {1}"];
    let at = |s: &Shop, what: &str| s.fe.log.iter().position(|l| l.contains(what)).unwrap_or(usize::MAX);
    assert!(at(&s, order[0]) < at(&s, order[1]) && at(&s, order[1]) < s.fe.log.len(), "{:?}", s.fe.log);
    s.fe.log.clear();
    for _ in 0..6 {
        s.call(|fe, env| fe.update(env, 1.0 / 30.0));
    }
    assert!(!s.logged("DIME's pass"), "the pass cleared the byte: {:?}", s.fe.log);
}

fn outdated_japan() -> Shop {
    let mut s = Shop::new();
    let japan = super::content_tests::info("uniqueDlcId", "0001001", 1);
    let japan = Package::new("japan".into(), japan, None);
    s.fe.economy = Economy::new(Dime::new(super::content_tests::document(), vec![japan]));
    s.fe.economy.dime.update_content(0, "");
    s
}

#[test]
fn every_store_change_makes_the_store_rows_again() {
    use crate::game::activity::sponsored::Kind;
    let mut s = outdated_japan();
    s.fe.feed.sponsored.take_dirty();
    for (round, id) in [(0, 0), (1, 1), (2, 2)] {
        deliver(&mut s.fe, &EventCache::default(), &mut s.loc, EVENT_STORE);
        let kinds: Vec<(u32, Kind)> = s.fe.feed.sponsored.entries().iter().map(|e| (e.id, e.kind)).collect();
        assert_eq!(kinds, [(id, Kind::Offer(0x1001))], "round {round}");
        assert!(s.fe.feed.sponsored.take_dirty(), "round {round}");
    }
    assert_eq!(s.fe.feed.sponsored.entries()[0].image, "dlc_japan.dds");
    assert!(s.logged("0xDEA15000 → 0x8249DC30: message 0xEAE4E621 → 0x82457D60: 1 store rows"));
    s.fe.economy.dime = Dime::new(super::content_tests::document(), Vec::new());
    s.fe.economy.dime.update_content(0, "");
    deliver(&mut s.fe, &EventCache::default(), &mut s.loc, EVENT_CATALOGUE);
    assert!(s.fe.feed.sponsored.entries().is_empty() && s.fe.feed.sponsored.take_dirty());
}

#[test]
fn a_store_row_s_select_runs_the_store_op() {
    let mut s = outdated_japan();
    deliver(&mut s.fe, &EventCache::default(), &mut s.loc, EVENT_STORE);
    s.values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 1);
    let param = crate::game::fe::ActionParam { number: 0.0, ..Default::default() };
    s.call(|fe, env| fe.action(env, "menuhub", "A_MenuSponsoredEvent", &param));
    assert!(s.logged("the store op 0x8249BF50 {0x1001, 1}"));
    assert!(!s.logged("0x8983A20F") && s.nav.is_empty(), "no screen");
    s.call(update);
    assert!(s.logged("0x8249BEF8 posts 0xDEA10008"));
    assert!(s.logged("0xDEA14003 {0, 1}: no listener registers the id"), "{:?}", s.fe.log);
    assert!(!s.logged("with no op waiting"), "the purchase op took the answer: {:?}", s.fe.log);
    s.call(update);
    assert!(s.logged("0xDEA10006 {1}"));
    s.call(update);
    assert!(s.logged("op 0x8249BF50 {0x1001}: result 2, closure 0x82451938 (blr)"), "{:?}", s.fe.log);
    assert!(s.fe.economy.offers.ops.is_empty() && s.fe.economy.offers.orphans == 0);
    s.rn.link = Link::SignedOut;
    s.call(|fe, env| fe.action(env, "menuhub", "A_MenuSponsoredEvent", &param));
    s.call(update);
    assert!(s.logged("no 'onln' (0x82529218), result 3"));
    assert!(s.fe.economy.offers.ops.is_empty());
}

#[test]
fn a_pass_clears_the_cart_first() {
    let mut s = Shop::new();
    assert!(s.fe.economy.dime.offer(Offer { id: 0x10, count: 5 }));
    s.fe.economy.dime.purchase(0x10, 0);
    s.fe.economy.dime.answers.clear();
    assert_eq!(s.fe.economy.dime.content.cart, [0x10]);
    let pass = |s: &mut Shop| {
        s.call(|fe, env| {
            let mut cx = Cx::of(env.values, &*env.ridernet, env.loc);
            if fe.economy.pass.rest == pass::Rest::Initial {
                load(fe, &EventCache::default(), &mut cx, true);
            } else {
                session(fe, &EventCache::default(), &mut cx, Link::Connected, true);
            }
        })
    };
    s.values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, -1);
    pass(&mut s);
    assert!(s.logged("0xDEA12104 {2} → DoNotifyDimeStateChange: ClearCart (0x83130F58) for user -1: -1"));
    assert_eq!(s.fe.economy.dime.content.cart, [0x10]);
    s.fe.log.clear();
    s.values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 2);
    pass(&mut s);
    let at = |s: &Shop, what: &str| s.fe.log.iter().position(|l| l.contains(what)).unwrap_or(usize::MAX);
    let (cleared, first) = (at(&s, "ClearCart (0x83130F58) for user 2: 0"), at(&s, "0xDEA15001 {0}"));
    assert!(cleared < first && first < s.fe.log.len(), "{:?}", s.fe.log);
    assert!(s.fe.economy.dime.content.cart.is_empty());
    assert_eq!(s.fe.economy.dime.record(0x10).map(|r| r.flags & content::ADDED_TO_CART), Some(0));
    s.update();
    assert!(s.logged("0xDEA14003 {-1, -1}: no listener registers the id"), "{:?}", s.fe.log);
    assert!(s.logged("0xDEA14003 {0, 2}: no listener registers the id"));
}
