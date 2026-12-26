use super::catalogue::{Catalogue, Dependency, Document};
use super::content::{self, DISABLED, FEATURED, OFFERED, OWNED, TYPE_CONSUMABLE, TYPE_DLC, update_dependencies};
use super::content_tests::record;
use super::dime::{Answer, Dime, Offer, Package, Scan};
use super::pass::{CATALOGUE_LOADED, COUNTDOWN, Event, PARSE_CONFIG, Pass, Rest, SCAN_CONTENT, STATE_CHANGED};
use super::{EVENT_CATALOGUE, EVENT_RESCAN, EVENT_STORE};

const A: u32 = 0x20;
const B: u32 = 0x21;
const C: u32 = 0x22;
const D: u32 = 0x1001;
const NEG: u32 = 0x8000_0001;

fn doc_at(version: u32, store: &str) -> String {
    let packs: String = [(A, "CONS_A"), (B, "CONS_B"), (C, "CONS_C")]
        .iter()
        .map(|(id, name)| {
            format!(
                "<consumable><uniqueId>{id:x}</uniqueId><xenon><purchaseable>true</purchaseable></xenon><extensions>\
                 <fifaStore><contentId>{name}</contentId><replenishable>true</replenishable></fifaStore></extensions>\
                 </consumable>"
            )
        })
        .collect();
    format!(
        "<dime><configFormatVersion>1</configFormatVersion><fileVersion>{version}</fileVersion><content><dlcs>\
         <dlc><uniqueId>1001</uniqueId><extensions><fifaStore><contentId>dlc_d</contentId></fifaStore></extensions>\
         </dlc><dlc><uniqueId>80000001</uniqueId><extensions><fifaStore><contentId>dlc_neg</contentId></fifaStore>\
         </extensions></dlc></dlcs><consumables>{packs}</consumables></content><extensions><fifaStore>{store}\
         </fifaStore></extensions></dime>"
    )
}

fn doc(store: &str) -> String {
    doc_at(1, store)
}

fn parse(store: &str) -> Result<Catalogue, String> {
    Catalogue::parse(doc(store).as_bytes())
}

fn deps(block: &str) -> Vec<Dependency> {
    parse(&format!("<dependencies>{block}</dependencies>")).expect("the catalogue").dependencies
}

#[test]
fn each_list_kind() {
    let got = deps(
        r#"<dependency name="CONS_A" show="TRUE?"><prerequisite id="CONS_C" type="and" />
             <prerequisite id="CONS_B" type="xor" /><prerequisite id="CONS_B" type="Or" />
             <preclusion id="CONS_C" /><discounted id="dlc_d" /><discounted id="CONS_B" /><discounted id="CONS_B" />
           </dependency>
           <dependency name="dlc_d"><discounted id="CONS_A" /></dependency>
           <dependency name="CONS_A"><x><discounted id="dlc_neg" /></x>
             <prerequisite id="CONS_A" type="OR" /></dependency>"#,
    );
    let a = Dependency {
        id: A,
        and: vec![B, C],
        or: vec![A, B],
        preclusions: vec![C],
        discounts: vec![NEG, B, D],
        show: true,
    };
    let d = Dependency { id: D, discounts: vec![A], ..Dependency::default() };
    assert_eq!(got, [a, d], "by the owner's signed id; a child at any depth of its <dependency>");
    let shown = |s: &str| deps(&format!(r#"<dependency name="CONS_A" show="{s}"></dependency>"#))[0].show;
    assert!(shown("true") && shown("tRuEx") && !shown("tru") && !shown(" true") && !shown("false"));
}

#[test]
fn missing_ids() {
    let got = deps(
        r#"<dependency name="nothing" show="true"><prerequisite type="and" /><preclusion /></dependency>
           <dependency name="CONS_A"><prerequisite id="nothing" /><discounted id="also nothing" /></dependency>"#,
    );
    let a = Dependency { id: A, ..Dependency::default() };
    let none = Dependency { id: u32::MAX, show: true, ..Dependency::default() };
    assert_eq!(got, [none, a], "0xFFFFFFFF is -1 for `cmpw`: first");
}

#[test]
fn missing_attributes_refuse_the_file() {
    let child = "a dependency's child without its attribute";
    for (store, why) in [
        (
            r#"<dependencies><dependency show="true"></dependency></dependencies>"#,
            "a <dependency> without its attribute",
        ),
        (r#"<dependencies><dependency name="CONS_A"><preclusion /></dependency></dependencies>"#, child),
        (r#"<dependencies><dependency name="CONS_A"><discounted ID="CONS_B" /></dependency></dependencies>"#, child),
        (
            r#"<dependencies><dependency name="CONS_A"><prerequisite id="CONS_B" /></dependency></dependencies>"#,
            "a <prerequisite> without a type",
        ),
        (r#"<categories><category><item id="CONS_A" /></category></categories>"#, "a <category> without a name"),
        (r#"<categories><category name="x"><item /></category></categories>"#, "an <item> without its attribute"),
    ] {
        let got = parse(store);
        assert!(got.as_ref().is_err_and(|e| e.starts_with(why)), "{store}: {got:?}");
    }
}

#[test]
fn hostile_dependency_lists() {
    let entries: String = (0..256)
        .map(|i| {
            format!(
                "<dlc><uniqueId>{:x}</uniqueId><extensions><fifaStore><contentId>d{i}</contentId></fifaStore>\
                 </extensions></dlc>",
                i + 1
            )
        })
        .collect();
    let with = |records: usize, ids: usize, unresolved: bool| {
        let children: String = (0..ids).map(|i| format!(r#"<discounted id="d{i}" />"#)).collect();
        let mut block: String =
            (0..records).map(|i| format!(r#"<dependency name="d{i}">{children}</dependency>"#)).collect();
        if unresolved {
            block.push_str(r#"<dependency name="nothing"></dependency>"#);
        }
        let doc = format!(
            "<dime><content><dlcs>{entries}</dlcs></content><extensions><fifaStore><dependencies>{block}\
             </dependencies></fifaStore></extensions></dime>"
        );
        Catalogue::parse(doc.as_bytes())
    };
    assert_eq!(with(256, 1, false).map(|c| c.dependencies.len()), Ok(256));
    assert_eq!(with(255, 1, true).map(|c| (c.dependencies.len(), c.dependencies[0].id)), Ok((256, u32::MAX)));
    assert_eq!(with(256, 1, true).map(|c| c.dependencies.len()), Err("more than 256 dependency records".into()));
    assert_eq!(with(1, 64, false).map(|c| c.dependencies[0].discounts.len()), Ok(64));
    assert_eq!(with(1, 65, false).map(|c| c.dependencies.len()), Err("a dependency list of more than 64 ids".into()));
}

#[test]
fn the_walkers_read_on_to_their_end_tags() {
    let c = parse(
        r#"<categories><category name="all" /><category name="b"><item id="CONS_B" /></category>
           <category name="c"><item id="CONS_C" /><item id="CONS_C" /><item id="none" /></category></categories>"#,
    )
    .expect("parsed");
    let got: Vec<(&str, &[u32])> = c.categories.iter().map(|k| (k.name.as_str(), k.items.as_slice())).collect();
    assert_eq!(got, [("all", &[B][..]), ("c", &[C, C][..])], "`b` swallowed; a repeated id kept, -1 dropped");
    for doc in [
        doc(r#"<categories><category name="x" /></categories>"#),
        "<dime><extensions><fifaStore /></extensions></dime>".to_string(),
        "<dime><extensions><a><extensions></extensions></a></extensions></dime>".to_string(),
        "<dime><extensions><fifaStore><dependencies><dependency name=\"x\" /></dependencies></fifaStore></extensions>\
         </dime>"
            .to_string(),
    ] {
        assert!(Catalogue::parse(doc.as_bytes()).is_err(), "{doc}");
    }
    let nested = "<dime><content><consumables><consumable><uniqueId>20</uniqueId><extensions><fifaStore>\
                  <contentId>CONS_A</contentId><categories><category name=\"inner\"></category></categories>\
                  </fifaStore></extensions></consumable></consumables></content>\
                  <x><extensions><w><fifaStore><categories><category name=\"first\"></category></categories>\
                  </fifaStore></w><voucherOption><fifaStore><categories><category name=\"voucher\"></category>\
                  </categories></fifaStore></voucherOption></extensions></x>\
                  <extensions><fifaStore><categories><category name=\"last\"><item id=\"CONS_A\" /></category>\
                  </categories></fifaStore></extensions><extensions /></dime>";
    let c = Catalogue::parse(nested.as_bytes()).expect("parsed");
    let got: Vec<(&str, &[u32])> = c.categories.iter().map(|k| (k.name.as_str(), k.items.as_slice())).collect();
    assert_eq!(got, [("last", &[A][..])]);
}

#[test]
fn the_lookups_resolution_base() {
    let store = r#"<categories><category name="k"><item id="CONS_A" /></category></categories>
                   <dependencies><dependency name="CONS_A" show="true"><discounted id="CONS_B" /></dependency>
                   </dependencies>"#;
    let before = format!(
        "<dime><extensions><fifaStore>{store}</fifaStore></extensions><content><consumables><consumable>\
         <uniqueId>20</uniqueId><extensions><fifaStore><contentId>CONS_A</contentId></fifaStore></extensions>\
         </consumable></consumables></content></dime>"
    );
    let first = Catalogue::parse(before.as_bytes()).expect("the first load");
    assert_eq!(first.categories[0].items, Vec::<u32>::new());
    assert_eq!(first.dependencies, [Dependency { id: u32::MAX, show: true, ..Dependency::default() }]);
    let after = Catalogue::parse(doc(store).as_bytes()).expect("content first");
    assert_eq!(after.categories[0].items, [A]);
    assert_eq!(after.dependencies, [Dependency { id: A, discounts: vec![B], show: true, ..Dependency::default() }]);
    let doc_before = Document::parse(before.as_bytes()).expect("parsed");
    assert!(doc_before.apply(&after).is_err(), "stale lists");
    let ann = "<dime><content><dlcs><dlc><uniqueId>104</uniqueId><extensions><fifaStore><availability> <gamertag>ann\
               </gamertag></availability></fifaStore></extensions></dlc></dlcs></content></dime>";
    let bob = ann.replace("ann", "bob");
    let one = Document::parse(ann.as_bytes()).expect("parsed").apply(&after).expect("applied");
    assert_eq!((one.categories.clone(), one.dependencies.clone()), (after.categories.clone(), after.dependencies));
    let two = Document::parse(bob.as_bytes()).expect("parsed").apply(&one).expect("applied");
    let tags: Vec<&str> = two.availability[&0x104].gamertags.iter().map(String::as_str).collect();
    assert_eq!(tags, ["ann", "bob"]);
    assert_eq!(two.entries.len(), 1);
}

fn owned(id: u32) -> content::Record {
    record(id, TYPE_CONSUMABLE, OFFERED | OWNED, 1)
}

fn not_owned(id: u32) -> content::Record {
    record(id, TYPE_CONSUMABLE, OFFERED, 0)
}

fn flags(records: &[content::Record]) -> Vec<(u32, u32)> {
    records.iter().map(|r| (r.id, r.flags & (DISABLED | FEATURED))).collect()
}

#[test]
fn update_dependencies_rules() {
    let dep = |id: u32| Dependency { id, ..Dependency::default() };
    let mut records = vec![owned(A), not_owned(B), not_owned(C)];
    update_dependencies(&mut records, &[Dependency { or: vec![B, 0x99], ..dep(C) }]);
    assert_eq!(flags(&records)[2], (C, DISABLED));
    update_dependencies(&mut records, &[Dependency { or: vec![A, B], ..dep(C) }]);
    assert_eq!(flags(&records)[2], (C, 0), "its own turn clears bit 9 first");
    update_dependencies(&mut records, &[Dependency { and: vec![A, 0x99], ..dep(C) }]);
    assert_eq!(flags(&records)[2], (C, 0));
    update_dependencies(&mut records, &[Dependency { and: vec![A, B], ..dep(C) }]);
    assert_eq!(flags(&records)[2], (C, DISABLED));
    update_dependencies(&mut records, &[Dependency { discounts: vec![B], ..dep(C) }]);
    assert_eq!(flags(&records)[2], (C, 0));
    update_dependencies(&mut records, &[Dependency { discounts: vec![A, B], ..dep(C) }]);
    update_dependencies(&mut records, &[dep(C)]);
    assert_eq!(flags(&records)[2], (C, FEATURED));
    update_dependencies(&mut records, &[Dependency { preclusions: vec![A, B], ..dep(C) }]);
    assert_eq!(flags(&records)[..2], [(A, 0), (B, 0)], "C is not owned");
    update_dependencies(&mut records, &[Dependency { preclusions: vec![A, B, 0x99], ..dep(A) }]);
    assert_eq!(flags(&records)[..2], [(A, 0), (B, DISABLED)], "A owned: B disabled, A itself not (owned)");
    let before = flags(&records);
    update_dependencies(&mut records, &[Dependency { or: vec![0x99], preclusions: vec![B, C], ..dep(0x98) }]);
    assert_eq!(flags(&records), before);
}

#[test]
fn a_later_turn_clears_a_preclusion() {
    let a_precludes_b = Dependency { id: A, preclusions: vec![B], ..Dependency::default() };
    let b_alone = Dependency { id: B, ..Dependency::default() };
    let mut records = vec![owned(A), not_owned(B)];
    let deps = vec![a_precludes_b.clone(), b_alone.clone()];
    update_dependencies(&mut records, &deps);
    assert_eq!(flags(&records), [(A, 0), (B, 0)], "B's turn (0x21) after A's (0x20) cleared it");
    assert_eq!(deps, [a_precludes_b, b_alone], "the copy, not the list");
    let neg_alone = Dependency { id: NEG, ..Dependency::default() };
    let a_precludes_neg = Dependency { id: A, preclusions: vec![NEG], ..Dependency::default() };
    let mut records = vec![not_owned(NEG), owned(A)];
    let deps = vec![neg_alone, a_precludes_neg];
    update_dependencies(&mut records, &deps);
    assert_eq!(flags(&records), [(NEG, DISABLED), (A, 0)], "NEG's turn came first: the bit stays");
    update_dependencies(&mut records, &deps);
    assert_eq!(flags(&records), [(NEG, DISABLED), (A, 0)], "a second pass: the same");
}

const PACK_RULES: &str = r#"<dependencies>
    <dependency name="CONS_B"><prerequisite id="CONS_A" type="and" /></dependency>
    <dependency name="CONS_C"><discounted id="CONS_A" /></dependency>
  </dependencies>
  <categories><category name="featureditems"><item id="CONS_B" /></category>
    <category name="all"></category></categories>"#;

fn packs() -> Dime {
    let mut d = Dime::new(Document::parse(doc(PACK_RULES).as_bytes()).expect("parsed"), Vec::new());
    for (id, count) in [(A, 5), (B, 1), (C, 1)] {
        assert!(d.offer(Offer { id, count }));
    }
    d.update_content(0, "");
    d
}

fn bought(d: &mut Dime) -> Vec<Answer> {
    d.answers.drain(..).filter(|a| matches!(a, Answer::Purchase { .. })).collect()
}

#[test]
fn the_bits_readers() {
    let mut d = packs();
    let state = |d: &Dime, id: u32| d.record(id).map(|r| (r.flags & (DISABLED | FEATURED), r.state));
    assert_eq!(state(&d, B), Some((DISABLED, 1)), "0x20 trimmed to 1");
    assert_eq!(state(&d, C), Some((0, 0x20)));
    d.purchase(B, 0);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 1, id: B }]);
    d.purchase(A, 0);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 0, id: A }]);
    d.update_content(0, "");
    assert_eq!(d.record(A).map(|r| r.flags & OWNED), Some(OWNED), "a count of 5");
    assert_eq!(state(&d, B), Some((0, 0x20)));
    assert_eq!(state(&d, C), Some((FEATURED, 0x20)));
    let featured: Vec<u32> = d.category_records("featureditems").iter().map(|r| r.id).collect();
    assert!(featured.len() == 2 && featured.contains(&B) && featured.contains(&C), "{featured:x?}");
    assert_eq!(d.record(C).map(|r| r.price), Some(0.0), "bit 10 is set after slot +0x10 ran");
    d.purchase(C, 0);
    d.purchase(B, 0);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 1, id: C }, Answer::Purchase { code: 0, id: B }]);
}

#[test]
fn the_purchase_slots() {
    let mut d = packs();
    let entry = d.catalogue.entries.iter_mut().find(|e| e.id == C).expect("C");
    entry.purchaseable = false;
    d.purchase(C, 0);
    d.purchase(A, 4);
    d.purchase(A, -1);
    let ones = [C, A, A].map(|id| Answer::Purchase { code: 1, id });
    assert_eq!(bought(&mut d), ones);
    for round in 0..6 {
        d.purchase(A, 1);
        assert_eq!(bought(&mut d), [Answer::Purchase { code: 0, id: A }], "slot {round}");
        d.refresh();
    }
    d.purchase(A, 1);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 3, id: A }], "six slots (0x82902690)");
    d.purchase(A, 2);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 0, id: A }], "another user's slots");
    d.refresh();
    d.clear_cart(1);
    d.purchase(A, 1);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 0, id: A }], "ClearCart zeroed them (0x82901344)");
    let mut dlc = Dime::new(Document::parse(doc("").as_bytes()).expect("parsed"), Vec::new());
    dlc.catalogue.entries.iter_mut().filter(|e| e.id == D).for_each(|e| e.installed = true);
    dlc.update_content(0, "");
    assert_eq!(dlc.record(D).map(|r| r.kind), Some(TYPE_DLC));
    dlc.purchase(D, 0);
    assert_eq!(bought(&mut dlc), [Answer::Purchase { code: 1, id: D }]);
}

fn info_at(dlc: &str, version: u32) -> Vec<u8> {
    format!(
        "<dime><name>p</name><contentVersion>1</contentVersion><dimeConfigFileVersion>{version}</dimeConfigFileVersion>\
         <uniqueDlcId>{dlc}</uniqueDlcId></dime>"
    )
    .into_bytes()
}

fn package(name: &str, info_version: u32, config: Option<(u32, &str)>) -> Package {
    let config =
        config.map(|(v, k)| doc_at(v, &format!(r#"<categories><category name="{k}"></category></categories>"#)));
    Package::new(name.into(), info_at("00001001", info_version), config.as_deref().map(str::as_bytes))
}

fn disc() -> Document {
    Document::parse(doc(r#"<categories><category name="disc"><item id="CONS_A" /></category></categories>"#).as_bytes())
        .expect("parsed")
}

fn category_names(d: &Dime) -> Vec<&str> {
    d.catalogue.categories.iter().map(|k| k.name.as_str()).collect()
}

fn installed(d: &Dime, id: u32) -> bool {
    d.catalogue.entries.iter().any(|e| e.id == id && e.installed)
}

#[test]
fn the_version_gate_and_the_replacement() {
    let mut d = Dime::new(disc(), vec![package("same", 1, Some((1, "same")))]);
    assert_eq!((category_names(&d), d.catalogue.file_version, installed(&d, D)), (vec!["disc"], 1, true));
    assert_eq!(d.load(false), Some(Scan { listed: true, loads: 0, looping: false }));
    let mut d = Dime::new(disc(), vec![package("newer", 2, Some((2, "newer")))]);
    assert_eq!((category_names(&d), d.catalogue.file_version, installed(&d, D)), (vec!["newer"], 2, true));
    assert!(d.notes.iter().any(|n| n.contains("newer names dimeConfigFileVersion 2: its dimecfg.xml queued")));
    assert_eq!(
        d.load(false),
        Some(Scan { listed: true, loads: 1, looping: false }),
        "the first load: the constructor's"
    );
    d.catalogue.entries.iter_mut().filter(|e| e.id == NEG).for_each(|e| e.installed = true);
    assert!(d.offer(Offer { id: A, count: 1 }));
    for _ in 0..6 {
        d.purchase(A, 0);
        d.refresh();
    }
    d.purchase(A, 0);
    assert_eq!(bought(&mut d).last(), Some(&Answer::Purchase { code: 3, id: A }));
    assert_eq!((d.load(true), d.answer), (None, Some(3)));
    assert!(installed(&d, NEG));
    assert_eq!(d.load(false), Some(Scan { listed: true, loads: 1, looping: false }));
    assert_eq!((category_names(&d), installed(&d, NEG), installed(&d, D)), (vec!["newer"], false, true));
    d.update_content(0, "");
    d.purchase(A, 0);
    assert_eq!(bought(&mut d), [Answer::Purchase { code: 0, id: A }], "the slots cleared (0x8290BC50)");
}

#[test]
fn the_first_package_wins() {
    let d = Dime::new(disc(), vec![package("p1", 2, Some((2, "p1"))), package("p2", 3, Some((3, "p2")))]);
    assert_eq!((category_names(&d), d.catalogue.file_version), (vec!["p2"], 3));
    assert!(d.notes.iter().any(|n| n.contains("p2 names dimeConfigFileVersion 3: its catalogue load is dropped")));
    let mut d = d;
    assert_eq!(d.load(false), Some(Scan { listed: true, loads: 2, looping: false }));
    let refused = Package::new(
        "p1".into(),
        info_at("00001001", 2),
        Some(doc_at(2, "<dependencies><dependency></dependency></dependencies>").as_bytes()),
    );
    for first in [package("p1", 2, None), refused] {
        let mut d = Dime::new(disc(), vec![first, package("p2", 3, Some((3, "p2")))]);
        assert_eq!(category_names(&d), vec!["p2"]);
        assert_eq!(d.load(false).map(|s| s.loads), Some(1));
        assert!(
            d.notes.iter().any(|n| n.contains("p1 names dimeConfigFileVersion 2: ") && n.ends_with("nothing queued"))
        );
    }
}

#[test]
fn a_package_that_loads_for_ever() {
    let mut d = Dime::new(disc(), vec![package("loop", 2, Some((1, "loop")))]);
    let scan = d.load(false).expect("the first load");
    assert_eq!(scan, Scan { listed: true, loads: 1, looping: true });
    assert_eq!(category_names(&d), ["loop"]);
    assert!(d.notes.iter().any(|n| n.contains("loop's catalogue would load a second time")));
    let mut p = Pass::default();
    let events = p.load(&mut || Some(scan), true);
    let state = |value| Event { id: STATE_CHANGED, value };
    let loaded = Event { id: CATALOGUE_LOADED, value: 0 };
    assert_eq!(events, [state(SCAN_CONTENT), state(PARSE_CONFIG), loaded, state(SCAN_CONTENT)]);
    assert_eq!(p.rest, Rest::Looping);
    let mut scans = 0;
    let mut probe = || {
        scans += 1;
        scan
    };
    assert_eq!(p.load(&mut || Some(probe()), true), []);
    assert_eq!(p.user_changed(&mut probe, true), []);
    for _ in 0..COUNTDOWN {
        assert_eq!(p.tick(&mut probe, true), [], "the countdown user_changed armed");
    }
    assert_eq!(scans, 0, "no scan runs");
}

#[test]
fn a_pass_with_package_loads() {
    let mut p = Pass::default();
    let scan = Scan { listed: true, loads: 2, looping: false };
    let state = |value| Event { id: STATE_CHANGED, value };
    let loaded = Event { id: CATALOGUE_LOADED, value: 0 };
    let tail = [
        Event { id: EVENT_CATALOGUE, value: 0 },
        Event { id: EVENT_RESCAN, value: 0 },
        Event { id: EVENT_STORE, value: 1 },
    ];
    let mut expected = vec![state(SCAN_CONTENT)];
    for _ in 0..2 {
        expected.extend([state(PARSE_CONFIG), loaded, state(SCAN_CONTENT)]);
    }
    expected.extend(tail);
    assert_eq!(p.load(&mut || Some(scan), true), expected);
    assert_eq!(p.rest, Rest::Ready);
}

#[test]
fn hostile_package_catalogues() {
    let big = format!("{}<!--{}-->", doc_at(2, ""), "x".repeat(super::catalogue::MAX_BYTES));
    let many: String = (0..65).map(|i| format!(r#"<category name="c{i}"></category>"#)).collect();
    let hostile = [
        big.into_bytes(),
        b"<dime><fileVersion>2</fileVersion><content>".to_vec(),
        b"<dime>\xff</dime>".to_vec(),
        doc_at(2, "<categories><category name=\"x\" /></categories>").into_bytes(),
        doc_at(2, &format!("<categories>{many}</categories>")).into_bytes(),
    ];
    for bytes in hostile {
        let p = Package::new("h".into(), info_at("00001001", 2), Some(&bytes));
        let mut d = Dime::new(disc(), vec![p]);
        assert_eq!((category_names(&d), d.catalogue.file_version), (vec!["disc"], 1));
        assert_eq!(d.load(false), Some(Scan { listed: true, loads: 0, looping: false }));
        assert!(d.notes.iter().any(|n| n.contains("was refused") && n.ends_with("nothing queued")), "{:?}", d.notes);
    }
}
