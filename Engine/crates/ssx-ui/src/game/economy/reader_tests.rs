use super::catalogue::{Catalogue, Document, Kind};
use super::reader::{Tok, read};

fn dlcs(body: &str) -> Catalogue {
    let doc = format!("<dime><content><dlcs>{body}</dlcs></content></dime>");
    Catalogue::parse(doc.as_bytes()).expect("parsed")
}

fn names(c: &Catalogue) -> Vec<(u32, &str)> {
    c.entries.iter().map(|e| (e.id, e.name.as_str())).collect()
}

#[test]
fn the_reader_s_nodes() {
    let text = |s: &str| Tok::Text(s.to_string());
    let start = |s: &str, empty| Tok::Start { name: s.to_string(), attrs: Vec::new(), empty };
    let end = |s: &str| Tok::End(s.to_string());
    assert_eq!(
        read(b"<a>x&amp;y<!-- c -->z<![CDATA[<c>]]><b/><![CDATA[d]]>e</a>"),
        Ok(vec![
            start("a", false),
            text("x&y"),
            text("z"),
            text("<c>"),
            text(""),
            start("b", true),
            text("d"),
            text("e"),
            end("a")
        ])
    );
    assert_eq!(read(b"<a></a>"), Ok(vec![start("a", false), end("a")]), "no text node between the tags");
}

#[test]
fn the_first_text_node_after_the_start_tag() {
    let c = dlcs(
        "<dlc><uniqueId>1</uniqueId><name><b>inner</b>outer</name></dlc>\
         <dlc><uniqueId>2</uniqueId><name>a<!-- c -->b</name></dlc>\
         <dlc><uniqueId>3</uniqueId><name>\n<i/>x</name></dlc>\
         <dlc><uniqueId>4</uniqueId><name><b></b>lost</name></dlc>",
    );
    assert_eq!(names(&c), [(1, "inner"), (2, "a"), (3, "\n"), (4, "")]);
}

#[test]
fn a_cdata_section_is_a_text_node() {
    let c = dlcs("<dlc><uniqueId><![CDATA[1F]]></uniqueId><name><![CDATA[<n>]]></name></dlc>");
    assert_eq!(names(&c), [(0x1F, "<n>")]);
    let c = dlcs(
        "<dlc><uniqueId>5</uniqueId><extensions><fifaStore><contentId/><imageUrl><![CDATA[u]]></imageUrl>\
         </fifaStore></extensions></dlc>",
    );
    assert_eq!((c.entries[0].content_id.as_slice(), c.entries[0].image_url.as_slice()), (&b"u"[..], &b""[..]));
    assert!(Catalogue::parse(b"<dime><![CDATA[]]></dime>").is_err());
}

#[test]
fn an_empty_last_element_keeps_the_value() {
    let c = dlcs(
        "<dlc><uniqueId>1</uniqueId><name>a</name><name></name><metaData>m</metaData><metaData/></dlc>\
         <dlc><uniqueId>2</uniqueId><name/><gameIndex>7</gameIndex></dlc>",
    );
    assert_eq!(names(&c), [(1, "a"), (2, "")], "`<name/>` set no mark, so 7 is gameIndex's");
    assert_eq!(c.entries[0].meta, "m");
}

#[test]
fn the_unique_id_is_strtoul_s() {
    let c = dlcs(
        "<dlc><uniqueId>1</uniqueId><uniqueId> 0x2Fz</uniqueId></dlc><dlc><uniqueId>12g</uniqueId></dlc>\
         <dlc><uniqueId>123456789</uniqueId></dlc><dlc><name>none</name></dlc><dlc><uniqueId>-1</uniqueId></dlc>",
    );
    let ids: Vec<u32> = c.entries.iter().map(|e| e.id).collect();
    assert_eq!(ids, [0x2F, 0x12, 0x2345_6789, 0, u32::MAX]);
}

#[test]
fn names_compare_whole() {
    let c = dlcs("<dlc><uniqueId>1</uniqueId><x:name>n</x:name></dlc><a:dlc><uniqueId>2</uniqueId></a:dlc>");
    assert_eq!(names(&c), [(1, "")]);
    let doc = "<other><content><dlcs><dlc><uniqueId>1</uniqueId></dlc></dlcs></content>\
               <content><consumables><consumable><uniqueId>2</uniqueId></consumable></consumables></content></other>";
    let c = Catalogue::parse(doc.as_bytes()).expect("parsed");
    let got: Vec<(Kind, u32)> = c.entries.iter().map(|e| (e.kind, e.id)).collect();
    assert_eq!(got, [(Kind::Dlc, 1), (Kind::Consumable, 2)]);
    let mut c = dlcs(
        "<dlc><uniqueId>1</uniqueId><extensions><fifaStore><contentId>A</contentId></fifaStore></extensions></dlc>",
    );
    let prefixed = br#"<c><item x:id="B" id="A" name="n" description="d"/></c>"#;
    assert_eq!(super::descriptions::apply(&mut c, prefixed), Ok(1), "`x:id` is not `id`");
}

#[test]
fn the_second_pass_writes_what_it_reaches() {
    let c = dlcs(
        "<dlc><uniqueId>1</uniqueId><extensions><fifaStore/></extensions></dlc><dlc><uniqueId>2</uniqueId>\
         <name>never</name></dlc>",
    );
    assert_eq!(names(&c), [(1, ""), (0, "")]);
    let doc = "<dime><content><dlcs><dlc><extensions><fifaStore/></extensions></dlc></dlcs></content><extensions>\
               <fifaStore><categories><category name=\"k\"></category></categories></fifaStore></extensions></dime>";
    assert_eq!(Catalogue::parse(doc.as_bytes()).map(|c| c.categories.len()), Ok(0));
    assert_eq!(Document::parse(doc.as_bytes()).map(|d| d.entries.len()), Ok(1));
}

#[test]
fn the_availability_walk_begins_at_a_text_node() {
    let c = dlcs(
        "<dlc><uniqueId>1</uniqueId><extensions><fifaStore><availability><gamertag>a</gamertag><gamertag>b</gamertag>\
         </availability></fifaStore></extensions></dlc>\
         <dlc><uniqueId>2</uniqueId><extensions><fifaStore><AVAILABILITY>\n<GamerTag>a</GamerTag></AVAILABILITY>\
         </fifaStore></extensions></dlc>",
    );
    let tags = |id: u32| c.availability[&id].gamertags.iter().cloned().collect::<Vec<_>>();
    assert_eq!((tags(1), tags(2)), (vec!["b".to_string()], vec!["a".to_string()]));
}

#[test]
fn line_ends_and_attribute_values() {
    let toks = read(b"<a v=\"x\ty\r\nz&#9;&lt;\" w='\r'>p\r\nq\rr<![CDATA[s\r\nt]]></a>").expect("read");
    let attrs = vec![("v".to_string(), "x\ty\nz\t<".to_string()), ("w".to_string(), "\n".to_string())];
    assert_eq!(toks[0], Tok::Start { name: "a".to_string(), attrs, empty: false });
    assert_eq!(
        &toks[1..4],
        [Tok::Text("p\nq\nr".to_string()), Tok::Text("s\nt".to_string()), Tok::Text(String::new())]
    );
    assert!(read(b"<a v=\"&nbsp;\"/>").is_err());
    assert!(read(b"<a>&nbsp;</a>").is_err());
}
