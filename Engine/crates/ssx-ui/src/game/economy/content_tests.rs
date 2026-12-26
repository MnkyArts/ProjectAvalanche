use super::catalogue::{Catalogue, Document, Kind, strtoul};
use super::content::{
    self, ADDED_TO_CART, AUTHORIZED, CartCleared, ContentManager, INSTALLED, OFFERED, Record, UPDATE,
};
use super::dime::{Answer, Dime, Offer, Package};
use super::installed::{self, Outcome};
use super::mainmenu::{self, Summary};
use crate::game::loc::{Language, Localization};

pub(super) const CATALOGUE: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<dime>
  <configFormatVersion>1</configFormatVersion>
  <fileVersion>1</fileVersion>
  <content>
    <dlcs>
      <dlc><uniqueId>0001001</uniqueId><name>Japan</name><metaData>m</metaData>
        <xenon><contentVersion>2</contentVersion></xenon>
        <extensions><fifaStore><contentId>dlc_presell_japan</contentId><imageUrl>dlc_japan.dds</imageUrl>
          <gameArea>ssx</gameArea></fifaStore></extensions></dlc>
      <dlc><uniqueId>0001005</uniqueId><name>Mac</name><metaData>_never_show_mac</metaData>
        <xenon><contentVersion>9</contentVersion></xenon>
        <extensions><fifaStore><contentId>dlc_presell_mac</contentId></fifaStore></extensions></dlc>
      <dlc><uniqueId>00000103</uniqueId><name>Eddie</name><pulcLink>00000200</pulcLink>
        <xenon><contentVersion>3</contentVersion></xenon>
        <extensions><fifaStore><contentId>dlc_eddie</contentId><imageUrl>eddie.dds</imageUrl></fifaStore></extensions>
      </dlc>
      <dlc><uniqueId>00000104</uniqueId><name>Ann's</name>
        <extensions><fifaStore><contentId>dlc_ann</contentId><availability> <gamertag>ann</gamertag></availability>
        </fifaStore></extensions></dlc>
      <dlc><uniqueId>00000105</uniqueId><name>Promo</name>
        <extensions><fifaStore><contentId>dlc_promo</contentId><availability> <promocode>CODE</promocode></availability>
        </fifaStore></extensions></dlc>
    </dlcs>
    <pulcs>
      <pulc><uniqueId>00000200</uniqueId><name>Eddie licence</name><dlcLink>00000103</dlcLink>
        <extensions><fifaStore><contentId>pulc_eddie</contentId></fifaStore></extensions></pulc>
      <pulc><uniqueId>00000201</uniqueId><name>Free</name>
        <extensions><fifaStore><contentId>pulc_free</contentId></fifaStore></extensions></pulc>
    </pulcs>
    <consumables>
      <consumable><uniqueId>00000010</uniqueId><name>Pack</name><xenon><purchaseable>true</purchaseable></xenon>
        <extensions><fifaStore><contentId>CONS_MP50K</contentId><replenishable>true</replenishable></fifaStore>
        </extensions></consumable>
    </consumables>
  </content>
  <extensions><fifaStore><categories>
    <category name="all"></category>
    <category name="updates"></category>
    <category name="mainmenuoffers"><item id="dlc_presell_mac" /><item id="dlc_presell_japan" /><item id="dlc_eddie" />
      <item id="dlc_presell_japan" /><item id="unknown" /></category>
    <category name="featureditems"><item id="pulc_free" /></category>
    <category name="TXT_MP_ALL_PACKS"><item id="CONS_MP50K" /></category>
  </categories></fifaStore></extensions>
</dime>"#;

fn catalogue() -> Catalogue {
    Catalogue::parse(CATALOGUE.as_bytes()).expect("the test's catalogue")
}

pub(super) fn document() -> Document {
    Document::parse(CATALOGUE.as_bytes()).expect("the test's catalogue")
}

pub(super) fn packages(infos: &[Vec<u8>]) -> Vec<Package> {
    infos.iter().map(|i| Package::new("p".into(), i.clone(), None)).collect()
}

pub(super) fn over(c: Catalogue) -> Dime {
    let mut d = Dime::default();
    d.catalogue = c;
    d
}

pub(super) fn info(tag: &str, id: &str, version: u32) -> Vec<u8> {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<dime>\n  <name>p</name>\n  <contentVersion>{version}</contentVersion>\n  \
         <dimeConfigFileVersion>1</dimeConfigFileVersion>\n  <{tag}>{id}</{tag}>\n</dime>\n"
    )
    .into_bytes()
}

fn dime(infos: &[Vec<u8>]) -> Dime {
    let mut d = Dime::new(document(), packages(infos));
    d.update_content(0, "");
    d
}

fn ids(d: &Dime) -> Vec<(u32, u32)> {
    d.content.records.iter().map(|r| (r.id, r.kind)).collect()
}

fn names(cm: &ContentManager) -> Vec<(u32, &[u8], &[u32])> {
    cm.categories.iter().map(|k| (k.id, k.name.as_slice(), k.records.as_slice())).collect()
}

#[test]
fn the_item_lists() {
    let c = catalogue();
    let items: Vec<(u32, u32, Option<u32>)> =
        content::items(&c).iter().map(|i| (i.kind, i.entry.id, i.pulc.map(|p| p.id))).collect();
    assert_eq!(
        items,
        [
            (0, 0x201, None),
            (1, 0x103, Some(0x200)),
            (2, 0x1001, None),
            (2, 0x1005, None),
            (2, 0x104, None),
            (2, 0x105, None),
            (3, 0x10, None)
        ]
    );
    assert_eq!(c.availability.get(&0x104).map(|a| a.gamertags.len()), Some(1));
    assert_eq!(c.file_version, 1);
}

#[test]
fn nothing_installed_gives_no_record() {
    let d = dime(&[]);
    assert!(d.content.records.is_empty());
    let expected: [(u32, &[u8], &[u32]); 5] = [
        (0, b"all", &[]),
        (1, b"updates", &[]),
        (2, b"mainmenuoffers", &[]),
        (3, b"featureditems", &[]),
        (4, b"TXT_MP_ALL_PACKS", &[]),
    ];
    assert_eq!(names(&d.content), expected);
    let mut loc = Localization::empty(Language::English);
    assert!(mainmenu::summaries(&d.content, &mut loc).is_empty());
}

#[test]
fn installed_packages_have_their_records() {
    let d = dime(&[
        info("uniqueDlcId", "0001001", 1),
        info("uniqueDlcId", "0001005", 9),
        info("uniqueDlcId", "00000103", 3),
        info("uniquePulcId", "00000201", 0),
        info("uniqueDlcId", "00000999", 1),
    ]);
    assert_eq!(ids(&d), [(0x103, 1), (0x201, 0), (0x1001, 2), (0x1005, 2)]);
    let japan = d.record(0x1001).expect("Japan's record");
    assert_eq!((japan.content_version, japan.installed_version), (2, 1));
    assert_eq!((japan.flags, japan.state), (INSTALLED | UPDATE, 0x2 | 0x1));
    assert!(!japan.current());
    assert_eq!(japan.image, b"dlc_japan.dds");
    assert_eq!(japan.game_area, b"ssx");
    assert_eq!(japan.description, "", "item slot +0x68: the entry's +0x70, empty without a descriptions file");
    let mac = d.record(0x1005).expect("Mac's record");
    assert!(mac.current() && mac.flags == INSTALLED);
    let eddie = d.record(0x103).expect("Eddie's record");
    assert_eq!((eddie.flags, eddie.state, eddie.current()), (INSTALLED | AUTHORIZED, 0x3, true));
    let free = d.record(0x201).expect("the pulc's record");
    assert_eq!((free.flags, free.state), (INSTALLED | AUTHORIZED, 0x1), "type 0 without bit 2: 0x20, trimmed to 1");
    let expected: [(u32, &[u8], &[u32]); 5] = [
        (0, b"all", &[0x103, 0x201, 0x1001, 0x1005]),
        (1, b"updates", &[0x1001]),
        (2, b"mainmenuoffers", &[0x1005, 0x1001, 0x103, 0x1001]),
        (3, b"featureditems", &[0x201]),
        (4, b"TXT_MP_ALL_PACKS", &[]),
    ];
    assert_eq!(names(&d.content), expected);
    let mut loc = Localization::empty(Language::English);
    let rows = mainmenu::summaries(&d.content, &mut loc);
    assert_eq!(rows, [Summary { id: 0x1001, text: String::new(), image: b"dlc_japan.dds".to_vec() }]);
    let mut d = d;
    d.update_content(-1, "");
    assert!(d.content.records.is_empty());
    assert_eq!(names(&d.content), expected);
    assert!(d.category_records("all").is_empty() && mainmenu::summaries(&d.content, &mut loc).is_empty());
}

#[test]
fn the_package_files_in_document_order() {
    let mut c = catalogue();
    let late = b"<dime><uniqueDlcId>0001001</uniqueDlcId><contentVersion>4</contentVersion></dime>";
    assert_eq!(installed::mark(&mut c, late), Outcome::Read { marked: 1 });
    assert_eq!(c.entry(0x1001).map(|e| (e.installed, e.installed_version)), Some((true, 0)));
    assert_eq!(installed::mark(&mut c, &info("uniqueDlcId", "0001001", 3)), Outcome::Read { marked: 1 });
    assert_eq!(installed::mark(&mut c, &info("uniqueDlcId", "0001001", 2)), Outcome::Read { marked: 0 });
    assert_eq!(c.entry(0x1001).map(|e| e.installed_version), Some(3));
    let newer = b"<dime><dimeConfigFileVersion>2</dimeConfigFileVersion><uniqueDlcId>0001005</uniqueDlcId></dime>";
    assert_eq!(installed::mark(&mut c, newer), Outcome::NewerCatalogue { version: 2, marked: 0 });
    assert_eq!(c.entry(0x1005).map(|e| e.installed), Some(false));
    let mac = b"<dime><contentVersion>4</contentVersion><uniqueDlcId>0001005</uniquePulcId></dime>";
    assert_eq!(installed::mark(&mut c, mac), Outcome::Read { marked: 1 });
    let empty = b"<dime><uniqueDlcId/>00000103<name>x</name>00000103</dime>";
    assert_eq!(installed::mark(&mut c, empty), Outcome::Read { marked: 0 });
}

#[test]
fn hostile_package_files() {
    let mut c = catalogue();
    let big = vec![b' '; super::catalogue::MAX_BYTES + 1];
    assert!(matches!(installed::mark(&mut c, &big), Outcome::Stopped { marked: 0, .. }));
    assert!(matches!(installed::mark(&mut c, b"\xff<dime/>"), Outcome::Stopped { marked: 0, .. }));
    let doctype = b"<!DOCTYPE dime [<!ENTITY x \"0001001\">]><dime><uniqueDlcId>&x;</uniqueDlcId></dime>";
    assert!(matches!(installed::mark(&mut c, doctype), Outcome::Stopped { marked: 0, .. }));
    let entity = b"<dime><uniqueDlcId>&x;</uniqueDlcId></dime>";
    assert!(matches!(installed::mark(&mut c, entity), Outcome::Stopped { marked: 0, .. }));
    let broken = b"<dime><uniqueDlcId>0001001</uniqueDlcId";
    assert!(matches!(installed::mark(&mut c, broken), Outcome::Stopped { marked: 1, .. }));
    assert_eq!(c.entry(0x1001).map(|e| e.installed), Some(true));
}

#[test]
fn strtoul_as_the_game_reads_numbers() {
    assert_eq!(strtoul(" \t0001001", 16), 0x1001);
    assert_eq!(strtoul("0x1F zz", 16), 0x1F);
    assert_eq!(strtoul("+12a", 10), 12);
    assert_eq!(strtoul("-1", 10), u32::MAX);
    assert_eq!(strtoul("99999999999999999999999", 10), u32::MAX);
    assert_eq!(strtoul("100000000", 16), 0);
    assert_eq!(strtoul("", 10), 0);
    assert_eq!(strtoul("\u{a0}7", 10), 0, "U+00A0 is two bytes in UTF-8, neither of them 0xA0 alone");
}

#[test]
fn the_gate_reads_the_gamertag_and_promocode_lists() {
    let infos = [info("uniqueDlcId", "00000104", 0), info("uniqueDlcId", "00000105", 0)];
    let mut d = Dime::new(document(), packages(&infos));
    for (persona, expected) in [("ann", vec![(0x104, 2)]), ("Ann", vec![]), ("", vec![]), ("bob", vec![])] {
        d.update_content(0, persona);
        assert_eq!(ids(&d), expected, "{persona:?}");
    }
}

#[test]
fn an_offered_consumable_has_its_record() {
    let mut d = dime(&[info("uniqueDlcId", "0001001", 2)]);
    assert!(d.offer(Offer { id: 0x10, count: 5 }));
    assert!(!d.offer(Offer { id: 0x1001, count: 1 }), "not a consumable");
    let pack = d.record(0x10).expect("the pack's record");
    assert_eq!((pack.kind, pack.flags & OFFERED, pack.count, pack.state), (3, OFFERED, 0, 0x20));
    d.purchase(0x10, 0);
    d.update_content(0, "");
    let pack = d.record(0x10).expect("the pack's record");
    assert_eq!((pack.count, pack.state), (5, 0x40), "replenishable with a count: bit 2, +0x24 0x40");
    assert_eq!(d.category_records("TXT_MP_ALL_PACKS").iter().map(|r| r.id).collect::<Vec<_>>(), [0x10]);
    let all: Vec<u32> = d.category_records("all").iter().map(|r| r.id).collect();
    assert_eq!(all, [0x1001, 0x10], "the pack (id 0x10, first in the map) after Japan");
}

pub(super) fn record(id: u32, kind: u32, flags: u32, count: u32) -> Record {
    Record {
        kind,
        id,
        entry: None,
        name: format!("r{id}"),
        meta: String::new(),
        group: Vec::new(),
        description: String::new(),
        image: Vec::new(),
        game_area: Vec::new(),
        flags,
        state: 0,
        count,
        content_version: 0,
        installed_version: 0,
        price: 0.0,
        multiplier: 0.0,
    }
}

#[test]
fn the_categories_sort() {
    let a = record(1, 2, INSTALLED, 0);
    let owned = record(2, 0, content::OWNED, 0);
    let plain = record(3, 2, 0, 0);
    let (few, many) = (record(4, 3, 0, 1), record(5, 3, 0, 9));
    assert!(content::less(&a, &owned) && content::less(&owned, &plain) && content::less(&plain, &few));
    assert!(content::less(&many, &few) && !content::less(&few, &many) && !content::less(&a, &a));
    let pool = [a, owned, plain, few, many];
    for n in [0usize, 1, 2, 5, 28, 29, 64, 300] {
        let mut v: Vec<(usize, usize)> = (0..n).map(|i| ((i * 7 + 3) % pool.len(), i)).collect();
        super::sort::sort(&mut v, &|x, y| content::less(&pool[x.0], &pool[y.0]));
        assert!(v.windows(2).all(|w| !content::less(&pool[w[1].0], &pool[w[0].0])), "n {n}");
        let mut seen: Vec<usize> = v.iter().map(|x| x.1).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..n).collect::<Vec<_>>());
        if n <= 28 {
            assert!(v.windows(2).all(|w| w[0].0 != w[1].0 || w[0].1 < w[1].1), "stable up to 28: n {n}");
        }
    }
}

fn category(id: u32, name: &str, records: &[u32]) -> content::Category {
    content::Category { id, name: name.as_bytes().to_vec(), records: records.to_vec() }
}

#[test]
fn the_two_passes() {
    let mut outdated = record(1, 2, INSTALLED | UPDATE, 0);
    (outdated.content_version, outdated.installed_version) = (2, 1);
    let mut hidden = outdated.clone();
    (hidden.id, hidden.meta) = (2, "_never_show_x".into());
    let mut redownload = record(3, 2, UPDATE, 0);
    redownload.state = 0x10 | 0x04;
    let mut update = record(4, 2, UPDATE, 0);
    (update.state, update.meta) = (0x04, "_never_show_y".into());
    let mut neither = record(5, 2, UPDATE, 0);
    neither.state = 0x01;
    let mut taken = outdated.clone();
    (taken.id, taken.state) = (6, 0x04);
    let cm = ContentManager {
        records: vec![outdated, hidden, redownload, update, neither, taken],
        categories: vec![category(0, "updates", &[3, 4, 5, 6, 3]), category(1, "mainmenuoffers", &[1, 2, 1, 6])],
        cart: Vec::new(),
    };
    let mut loc = Localization::empty(Language::English);
    let rows: Vec<(u32, String)> = mainmenu::summaries(&cm, &mut loc).into_iter().map(|s| (s.id, s.text)).collect();
    let redo = loc.format(mainmenu::REDOWNLOAD, &["r3"]);
    let upd = loc.format(mainmenu::UPDATE, &["r4"]);
    assert_eq!(rows, [(1, String::new()), (6, String::new()), (3, redo.clone()), (4, upd), (3, redo)]);
    let only_updates = ContentManager {
        records: cm.records.clone(),
        categories: vec![category(0, "updates", &[3])],
        cart: Vec::new(),
    };
    assert!(mainmenu::summaries(&only_updates, &mut loc).is_empty());
    let only_offers = ContentManager {
        records: cm.records.clone(),
        categories: vec![category(0, "mainmenuoffers", &[1, 3])],
        cart: Vec::new(),
    };
    assert_eq!(mainmenu::summaries(&only_offers, &mut loc).iter().map(|s| s.id).collect::<Vec<_>>(), [1, 3]);
}

#[test]
fn category_edges() {
    let early = "<dime><configFormatVersion>1</configFormatVersion><extensions><fifaStore><categories>\
                 <category name=\"x\"><item id=\"CONS_MP50K\" /></category>\
                 </categories></fifaStore></extensions><content><consumables><consumable><uniqueId>10</uniqueId>\
                 <extensions><fifaStore><contentId>CONS_MP50K</contentId></fifaStore></extensions></consumable>\
                 </consumables></content></dime>";
    let mut d = Dime::new(Document::parse(early.as_bytes()).expect("parsed"), Vec::new());
    assert!(d.offer(Offer { id: 0x10, count: 1 }));
    assert_eq!(names(&d.content), [(0, &b"x"[..], &[][..])]);
    let bare = "<dime><configFormatVersion>1</configFormatVersion><content><consumables><consumable>\
                <uniqueId>10</uniqueId></consumable></consumables></content></dime>";
    let mut d = Dime::new(Document::parse(bare.as_bytes()).expect("parsed"), Vec::new());
    assert!(d.offer(Offer { id: 0x10, count: 1 }));
    assert_eq!(names(&d.content), [(0, &b"all"[..], &[0x10][..])]);
    let long = format!(
        "<dime><configFormatVersion>1</configFormatVersion><extensions><fifaStore><categories>\
         <category name=\"{}\"></category></categories></fifaStore></extensions></dime>",
        "n".repeat(40)
    );
    let mut d = Dime::new(Document::parse(long.as_bytes()).expect("parsed"), Vec::new());
    d.update_content(0, "");
    assert_eq!(d.content.categories[0].name.len(), 31);
}

const LICENCES: &str = r#"<dime><fileVersion>1</fileVersion><content>
  <dlcs>
    <dlc><uniqueId>301</uniqueId><pulcLink>401</pulcLink><xenon><licenseBits>8</licenseBits><contentVersion>2</contentVersion>
      </xenon></dlc>
    <dlc><uniqueId>302</uniqueId><pulcLink>402</pulcLink></dlc>
    <dlc><uniqueId>303</uniqueId><xenon><licenseBits>1</licenseBits></xenon></dlc>
  </dlcs>
  <pulcs>
    <pulc><uniqueId>401</uniqueId><dlcLink>301</dlcLink><xenon><licenseBits>00000008</licenseBits>
      <contentVersion>7</contentVersion></xenon></pulc>
    <pulc><uniqueId>402</uniqueId><dlcLink>302</dlcLink><xenon><licenseBits>zz</licenseBits></xenon></pulc>
    <pulc><uniqueId>403</uniqueId><xenon><licenseBits>FFFFFFFFF</licenseBits></xenon></pulc>
    <pulc><uniqueId>404</uniqueId><xenon><licenseBits>1</licenseBits><licenseBits> 0x0</licenseBits></xenon></pulc>
    <pulc><uniqueId>405</uniqueId><extensions><fifaStore><multiplier>2.5</multiplier></fifaStore></extensions></pulc>
  </pulcs>
  <consumables>
    <consumable><uniqueId>10</uniqueId><xenon><licenseBits>4</licenseBits></xenon>
      <extensions><fifaStore><multiplier> 1.5e1x</multiplier></fifaStore></extensions></consumable>
    <consumable><uniqueId>11</uniqueId><extensions><fifaStore><multiplier>-.25</multiplier></fifaStore></extensions>
    </consumable>
    <consumable><uniqueId>12</uniqueId><extensions><fifaStore><multiplier>1e999</multiplier><multiplier>nan</multiplier>
      </fifaStore></extensions></consumable>
  </consumables>
</content></dime>"#;

#[test]
fn the_licence_bits_and_the_multiplier_as_the_parsers_read_them() {
    const ALL: [u32; 4] = [u32::MAX; 4];
    let c = Catalogue::parse(LICENCES.as_bytes()).expect("the licences' catalogue");
    let bits = |id: u32| c.entry(id).map(|e| (e.license_bits, e.licenses));
    assert_eq!(bits(0x301), Some((0, ALL)), "a dlc's licenseBits is not read");
    assert_eq!(bits(0x303), Some((0, ALL)));
    assert_eq!(bits(0x401), Some((8, ALL)));
    assert_eq!(bits(0x402), Some((0, ALL)), "no digit: 0");
    assert_eq!(bits(0x403), Some((u32::MAX, ALL)), "nine digits: the low word of 2^64 - 1");
    assert_eq!(bits(0x404), Some((0, ALL)), "the last tag's text");
    assert_eq!(bits(0x10), Some((0, ALL)), "a consumable's licenseBits is not read");
    let version = |id: u32| c.entry(id).map(|e| e.content_version);
    assert_eq!((version(0x301), version(0x401)), (Some(2), Some(0)), "the pulc's <xenon> has no contentVersion");
    let multiplier = |id: u32| c.entry(id).map(|e| e.multiplier);
    assert_eq!(multiplier(0x405), Some(0.0), "a pulc's fifaStore block has no multiplier");
    assert_eq!(multiplier(0x10), Some(15.0), "blanks, an exponent, the rest ignored");
    assert_eq!(multiplier(0x11), Some(-0.25));
    assert_eq!(multiplier(0x12), Some(0.0), "the last tag's text: no digits");
    let big = LICENCES.replace("<multiplier>nan</multiplier>", "");
    let c2 = Catalogue::parse(big.as_bytes()).expect("the licences' catalogue");
    assert_eq!(c2.entry(0x12).map(|e| e.multiplier), Some(f32::INFINITY), "frsp of an overflowing double");
}

#[test]
fn blanks_around_a_value_are_kept() {
    let pack = |id: &str, content: &str, replenishable: &str, purchaseable: &str| {
        format!(
            "<consumable><uniqueId>{id}</uniqueId><name> first</name><name> last \n</name><metaData>\t5 </metaData>\
             <xenon><purchaseable>{purchaseable}</purchaseable></xenon><extensions><fifaStore>\
             <contentId>{content}</contentId><replenishable>{replenishable}</replenishable>\
             <availability><gamertag> ann </gamertag><gamertag></gamertag><gamertag>  </gamertag></availability>\
             </fifaStore></extensions></consumable>"
        )
    };
    let doc = format!(
        "<dime><content><consumables>{}{}</consumables></content><extensions><fifaStore><categories>\
         <category name=\"k\"><item id=\"CONS_A\" /><item id=\"CONS_B\" /></category></categories></fifaStore>\
         </extensions></dime>",
        pack("20", " CONS_A ", " true", "\ntrue"),
        pack("21", "CONS_B", "true \n", "true\t"),
    );
    let c = Catalogue::parse(doc.as_bytes()).expect("parsed");
    let a = c.entry(0x20).expect("CONS_A");
    let b = c.entry(0x21).expect("CONS_B");
    assert_eq!((a.replenishable, a.purchaseable), (false, false), "a blank before `true`");
    assert_eq!((b.replenishable, b.purchaseable), (true, true), "blanks after it");
    assert_eq!(a.content_id, b" CONS_A ");
    assert_eq!((a.name.as_str(), a.meta.as_str()), (" last \n", "\t5 "));
    assert_eq!(c.categories[0].items, [0x21], "` CONS_A ` is not `CONS_A`");
    let tags: Vec<&str> = c.availability[&0x20].gamertags.iter().map(String::as_str).collect();
    assert_eq!(tags, ["  "]);
}

#[test]
fn bit_3_bit_11_and_the_floats() {
    let mut c = Catalogue::parse(LICENCES.as_bytes()).expect("the licences' catalogue");
    for (tag, id) in [("uniqueDlcId", "301"), ("uniqueDlcId", "302"), ("uniqueDlcId", "303"), ("uniquePulcId", "403")] {
        assert_eq!(installed::mark(&mut c, &info(tag, id, 1)), Outcome::Read { marked: 1 }, "{id}");
    }
    let pulc = |id: u32| c.entry(id).cloned().expect("the pulc");
    assert!([0x401, 0x402, 0x403, 0x404].into_iter().all(|id| content::authorized(&pulc(id))), "every pulc");
    let mut eight = pulc(0x401);
    eight.licenses = [!8, 7, 0x10, 0];
    assert!(!content::authorized(&eight), "no word holds bit 3 of licenseBits 8");
    eight.licenses = [!8, 7, 0x18, 0];
    assert!(content::authorized(&eight), "any of the four words");
    let mut full = pulc(0x403);
    full.licenses = [u32::MAX >> 1, !1, 0, 0x7FFF_FFFE];
    assert!(!content::authorized(&full), "licenseBits 0xFFFFFFFF needs a word with all 32");
    let mut none = pulc(0x402);
    none.licenses = [0; 4];
    assert!(content::authorized(&none), "licenseBits 0: any word holds it");
    let mut d = over(c.clone());
    d.update_content(0, "");
    let flags = |d: &Dime, id: u32| d.record(id).map(|r| r.flags & (AUTHORIZED | content::REQUIRE_DISCLAIMER));
    assert_eq!(flags(&d, 0x301), Some(AUTHORIZED), "type 1 over the pulc 0x401 (licenseBits 8)");
    assert_eq!(flags(&d, 0x302), Some(AUTHORIZED), "type 1 over the pulc 0x402 (licenseBits 0)");
    assert_eq!(flags(&d, 0x303), Some(0), "type 2");
    assert_eq!(flags(&d, 0x403), Some(AUTHORIZED), "type 0 with licenseBits 0xFFFFFFFF");
    for e in c.entries.iter_mut().filter(|e| e.kind == Kind::Pulc) {
        e.licenses = [e.license_bits.wrapping_sub(1) & e.license_bits; 4];
    }
    let mut lacking = over(c);
    lacking.update_content(0, "");
    assert_eq!(flags(&lacking, 0x301), Some(0), "type 1 over the pulc 0x401: its words lack bit 3");
    assert_eq!(flags(&lacking, 0x302), Some(AUTHORIZED), "licenseBits 0 is held by any word");
    assert_eq!(flags(&lacking, 0x403), Some(0), "type 0: its words lack bit 0");
    let floats = |d: &Dime, id: u32| d.record(id).map(|r| (r.price, r.multiplier));
    assert_eq!(floats(&d, 0x301), Some((0.0, 0.0)));
    assert_eq!(floats(&d, 0x303), Some((-1.0, 0.0)), "type 2 (0x8313861C)");
    assert_eq!(floats(&d, 0x403), Some((0.0, 0.0)));
    assert!(d.offer(Offer { id: 0x10, count: 1 }));
    assert_eq!(floats(&d, 0x10), Some((0.0, 15.0)), "type 3: +0x58 the entry's multiplier (0x83138328)");
}

fn answers(d: &mut Dime) -> Vec<Answer> {
    d.answers.drain(..).collect()
}

#[test]
fn the_cart() {
    let mut d = dime(&[info("uniqueDlcId", "0001001", 2)]);
    assert!(d.offer(Offer { id: 0x10, count: 5 }));
    d.purchase(0x999, 0);
    d.purchase(0x1001, 0);
    assert_eq!(answers(&mut d), [Answer::Purchase { code: 2, id: 0x999 }, Answer::Purchase { code: 1, id: 0x1001 }]);
    assert!(d.content.cart.is_empty());
    d.purchase(0x10, 0);
    assert_eq!(answers(&mut d), [Answer::Purchase { code: 0, id: 0x10 }]);
    let bit = |d: &Dime, id: u32| d.record(id).map(|r| r.flags & ADDED_TO_CART != 0);
    assert_eq!((d.content.cart.as_slice(), bit(&d, 0x10)), (&[0x10][..], Some(true)));
    d.update_content(0, "");
    assert_eq!((bit(&d, 0x10), bit(&d, 0x1001)), (Some(true), Some(false)), "the sweep in UpdateContent");
    d.purchase(0x10, 0);
    assert_eq!(answers(&mut d), [Answer::Purchase { code: 4, id: 0x10 }], "already in the cart (0x83132918)");
    d.refresh();
    assert_eq!(answers(&mut d), [Answer::Refresh { code: 0, ids: vec![0x10] }]);
    assert!(d.content.cart.is_empty());
    assert_eq!(bit(&d, 0x10), Some(false), "0x83131740 swept");
    d.refresh();
    assert_eq!(answers(&mut d), [Answer::Refresh { code: 3, ids: Vec::new() }], "0x83132990");
    d.purchase(0x10, 0);
    answers(&mut d);
    for user in [-1, 4, i32::MAX, i32::MIN] {
        assert_eq!(d.clear_cart(user), CartCleared { result: -1, user });
        assert_eq!(d.content.cart, [0x10], "user {user}");
    }
    assert_eq!(answers(&mut d).len(), 4);
    assert_eq!(d.clear_cart(3), CartCleared { result: 0, user: 3 });
    assert_eq!(answers(&mut d), [Answer::CartCleared(CartCleared { result: 0, user: 3 })]);
    assert!(d.content.cart.is_empty() && bit(&d, 0x10) == Some(false));
}

#[test]
fn the_cart_s_order_and_a_long_refresh() {
    let mut cm = ContentManager::default();
    for id in [0x10, 0x8000_0000, 0x10, 0xFFFF_FFFF, 0] {
        cm.cart_insert(id);
    }
    assert_eq!(cm.cart, [0x8000_0000, 0xFFFF_FFFF, 0, 0x10]);
    assert!(cm.in_cart(0xFFFF_FFFF) && !cm.in_cart(1));
    cm.cart_remove(&[0x10, 0x999, 0x10]);
    assert_eq!(cm.cart, [0x8000_0000, 0xFFFF_FFFF, 0]);
    let mut d = dime(&[]);
    d.content.cart = (1..=9).collect();
    d.refresh();
    assert_eq!(answers(&mut d), [Answer::Refresh { code: 0, ids: (1..=6).collect() }]);
    assert!(d.content.cart.is_empty());
}

#[test]
fn hostile_catalogue_lists() {
    let entries = |n: usize| {
        let dlcs: String = (0..n).map(|i| format!("<dlc><uniqueId>{:x}</uniqueId></dlc>", i + 1)).collect();
        format!("<dime><fileVersion>1</fileVersion><content><dlcs>{dlcs}</dlcs></content></dime>")
    };
    assert_eq!(Catalogue::parse(entries(256).as_bytes()).map(|c| c.entries.len()), Ok(256));
    assert!(Catalogue::parse(entries(257).as_bytes()).is_err());
    let categories = |n: usize, items: usize| {
        let item: String = (0..items).map(|i| format!("<item id=\"i{i}\" />")).collect();
        let list: String = (0..n).map(|i| format!("<category name=\"c{i}\">{item}</category>")).collect();
        format!("<dime><extensions><fifaStore><categories>{list}</categories></fifaStore></extensions></dime>")
    };
    assert_eq!(Catalogue::parse(categories(64, 64).as_bytes()).map(|c| c.categories.len()), Ok(64));
    assert!(Catalogue::parse(categories(65, 0).as_bytes()).is_err());
    assert!(Catalogue::parse(categories(1, 65).as_bytes()).is_err());
    let mut c = Catalogue::parse(entries(256).as_bytes()).expect("256 entries");
    for e in &mut c.entries {
        e.installed = true;
    }
    let mut d = over(c);
    d.update_content(0, "");
    assert_eq!(d.content.records.len(), 256);
    assert!(d.content.records.windows(2).all(|w| (w[0].id as i32) < (w[1].id as i32)));
}
