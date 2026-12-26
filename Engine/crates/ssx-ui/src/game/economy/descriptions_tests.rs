use super::catalogue::{Catalogue, Document, Versions};
use super::descriptions::apply;
use super::dime::{Dime, Offer};

const CATALOGUE: &str = "<dime><configFormatVersion>1</configFormatVersion><fileVersion>1</fileVersion><content>\
     <dlcs><dlc><uniqueId>100</uniqueId><name>dlc</name><pulcLink>200</pulcLink>\
     <extensions><fifaStore><contentId>dlc_a</contentId></fifaStore></extensions></dlc></dlcs>\
     <pulcs><pulc><uniqueId>200</uniqueId><name>pulc</name><dlcLink>100</dlcLink>\
     <extensions><fifaStore><contentId>DUP</contentId></fifaStore></extensions></pulc>\
     <pulc><uniqueId>201</uniqueId><name>free</name><dlcLink>999</dlcLink>\
     <extensions><fifaStore><contentId>pulc_free</contentId></fifaStore></extensions></pulc></pulcs>\
     <consumables><consumable><uniqueId>10</uniqueId><name>pack</name>\
     <extensions><fifaStore><contentId>CONS_A</contentId></fifaStore></extensions></consumable>\
     <consumable><uniqueId>11</uniqueId><name>dup</name>\
     <extensions><fifaStore><contentId>DUP</contentId></fifaStore></extensions></consumable></consumables>\
     </content></dime>";

fn catalogue() -> Catalogue {
    Catalogue::parse(CATALOGUE.as_bytes()).expect("the test's catalogue")
}

fn texts(c: &Catalogue) -> Vec<(u32, &str, &str)> {
    c.entries.iter().map(|e| (e.id, e.name.as_str(), e.description.as_str())).collect()
}

#[test]
fn the_items_name_and_describe_their_entries() {
    let mut c = catalogue();
    let doc = br#"<?xml version="1.0"?><!-- c --><contents language="eng-us" version="1.0">
        <item id="CONS_A" name="50,000" description="a pack"/>
        <item id="nobody" />
        <item id="DUP" name="dup!" description="the consumable"/>
        <item id="dlc_a" name="Japan" description="a range"/>
        <item id="pulc_free" name="Free" description="no dlc 999"/>
    </contents>"#;
    assert_eq!(apply(&mut c, doc), Ok(5));
    assert_eq!(
        texts(&c),
        [
            (0x100, "Japan", "a range"),
            (0x200, "Japan", "a range"),
            (0x201, "Free", "no dlc 999"),
            (0x10, "50,000", "a pack"),
            (0x11, "dup!", "the consumable"),
        ]
    );
}

#[test]
fn the_walks_end_at_contents() {
    let mut c = catalogue();
    let doc = br#"<root><contents></contents><item id="CONS_A" name="no" description="no"/>
        <item id="CONS_A" name="no either" description="its start was the outer walk's"></item>
        <x><item id="CONS_A" name="read" description="1"/><y><item id="CONS_A" name="nested" description="2"/></y></x>
        </root>"#;
    assert_eq!(apply(&mut c, doc), Ok(2));
    assert_eq!(texts(&c)[3], (0x10, "nested", "2"));
}

#[test]
fn hostile_descriptions_write_nothing() {
    let before = texts(&catalogue()).iter().map(|&(i, n, d)| (i, n.to_string(), d.to_string())).collect::<Vec<_>>();
    for doc in [
        r#"<c><item id="CONS_A" name="n" description="d"/><item name="n" description="d"/></c>"#,
        r#"<c><item id="CONS_A" name="n" description="d"/><item id="dlc_a" description="d"/></c>"#,
        r#"<c><item id="CONS_A" name="n"/></c>"#,
        "<c><item id=\"CONS_A\" name=\"n\" description=\"d\"/>",
        "<!DOCTYPE c><c/>",
    ] {
        let mut c = catalogue();
        assert!(apply(&mut c, doc.as_bytes()).is_err(), "{doc}");
        let after = texts(&c).iter().map(|&(i, n, d)| (i, n.to_string(), d.to_string())).collect::<Vec<_>>();
        assert_eq!(after, before, "{doc}");
    }
    assert_eq!(apply(&mut catalogue(), br#"<c><item id="unknown"/></c>"#), Ok(0));
}

fn gate(doc: &str) -> Option<Versions> {
    Document::parse(doc.as_bytes()).expect("parsed").gate
}

#[test]
fn the_gate_s_walk() {
    let v = |config_format, file_version| Some(Versions { config_format, file_version });
    assert_eq!(gate("<dime><configFormatVersion>1</configFormatVersion><fileVersion>7</fileVersion></dime>"), v(1, 7));
    assert_eq!(gate("<dime><fileVersion>7</fileVersion></dime>"), v(0, 7));
    assert_eq!(gate("<dime><configFormatVersion>\n<x/>1</configFormatVersion></dime>"), v(0, 0));
    assert_eq!(gate("<dime><configFormatVersion><x/> 1</configFormatVersion></dime>"), v(1, 0));
    assert_eq!(gate("<dime><configFormatVersion><x></x>1</configFormatVersion></dime>"), v(0, 0));
    let early = "<dime><a><configFormatVersion>1</configFormatVersion><fileVersion>2</fileVersion></a>\
                 <fileVersion>5</fileVersion></dime>";
    assert_eq!(gate(early), v(1, 2));
    assert_eq!(Document::parse(early.as_bytes()).map(|d| d.file_version), Ok(5));
    assert_eq!(gate("<dime><configFormatVersion><![CDATA[1]]></configFormatVersion></dime>"), v(1, 0));
    assert_eq!(gate("<dime><configFormatVersion/><fileVersion><![CDATA[1]]></fileVersion></dime>"), v(1, 0));
}

#[test]
fn the_gate_s_answers() {
    let bare = CATALOGUE.replace("<configFormatVersion>1</configFormatVersion>", "");
    let mut d = Dime::new(Document::parse(bare.as_bytes()).expect("parsed"), Vec::new());
    assert!(d.catalogue.entries.is_empty());
    assert_eq!((d.load(false), d.answer), (None, Some(1)));
    assert!(d.notes.iter().any(|n| n.contains("configFormatVersion 0, not 1")));
    let mut d = Dime::new(Document::parse(CATALOGUE.as_bytes()).expect("parsed"), Vec::new());
    assert!(d.load(false).is_some() && d.answer == Some(0));
    assert_eq!((d.load(true), d.answer), (None, Some(2)));
    for (version, answer) in [(0, Some(3)), (2, Some(0))] {
        let doc = CATALOGUE.replace("<fileVersion>1</fileVersion>", &format!("<fileVersion>{version}</fileVersion>"));
        let mut d2 = Dime::new(Document::parse(doc.as_bytes()).expect("parsed"), Vec::new());
        d2.load(false);
        d2.catalogue.file_version = 1;
        let loaded = d2.load(true).is_some();
        assert_eq!((loaded, d2.answer), (answer == Some(0), answer), "fileVersion {version}");
    }
}

#[test]
fn records_carry_the_descriptions() {
    let mut files: [Option<Vec<u8>>; 6] = Default::default();
    files[1] = Some(br#"<contents><item id="CONS_A" name="pack fr" description="un pack"/></contents>"#.to_vec());
    let mut d = Dime::new(Document::parse(CATALOGUE.as_bytes()).expect("parsed"), Vec::new()).with_descriptions(files);
    d.describe(0);
    assert!(d.notes.iter().any(|n| n.contains("no data/common/config/dime_descriptions_eng.xml")));
    d.describe(1);
    assert!(d.notes.iter().any(|n| n.contains("dime_descriptions_fr.xml wrote 1 entries")));
    assert!(d.offer(Offer { id: 0x10, count: 1 }));
    let r = d.record(0x10).expect("the offered pack's record");
    assert_eq!((r.name.as_str(), r.description.as_str()), ("pack fr", "un pack"));
}
