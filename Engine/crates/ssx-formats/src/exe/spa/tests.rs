use super::fixtures::{Fixture, build, name_in, png, string_id};
use super::*;

#[test]
fn a_fixture_reads_back_whole() {
    let f = Fixture::default();
    let bytes = f.bytes();
    let spa = Spa::parse(&bytes).unwrap();
    assert_eq!(spa.title.title_id, 0x4541_096D);
    assert_eq!((spa.title.title_type, spa.title.version, spa.title.header.size), (1, [1, 0, 0xB0, 0], 0));
    assert_eq!(spa.default_language, 1);
    assert_eq!(spa.achievements.len(), 2);
    let a = spa.achievement(9).unwrap();
    assert_eq!((a.gamerscore, a.image, a.flags, a.unk_0e, a.unk_14), (25, 5, 9, 0, [0; 4]));
    assert_eq!(spa.string(3, a.label), Some(name_in("Third", 3).as_str()));
    assert_eq!(spa.string(1, a.description), Some("Third done"));
    assert_eq!(spa.string(2, a.label), None, "no table of language 2");
    assert_eq!(spa.strings.keys().copied().collect::<Vec<_>>(), [1, 3]);
    assert_eq!(spa.images[&4], png(1).as_slice());
    let (_, names) = spa.image_names.as_ref().unwrap();
    assert_eq!(names[1], ImageName { image: 5, name: "ACHIEVEMENT_005.png".into() });
    assert_eq!(spa.other.len(), 1);
    assert_eq!((&spa.other[0].header.magic, spa.other[0].body), (b"XGAA", &[0u8, 0][..]));
}

fn with(f: impl FnOnce(&mut Vec<u8>), section: u16, id: u64) -> Vec<u8> {
    let mut entries = Fixture::default().entries();
    let e = entries.iter_mut().find(|(s, i, _)| *s == section && *i == id).unwrap();
    f(&mut e.2);
    build(&entries, 0, 0)
}

fn err(bytes: &[u8]) -> String {
    Spa::parse(bytes).unwrap_err().to_string()
}

#[test]
fn every_section_header_is_checked() {
    let xach = fourcc(b"XACH");
    assert!(err(&with(|b| b[0] = b'Y', 1, xach)).contains("in the entry of id"));
    assert!(err(&with(|b| b[7] = 2, 1, xach)).contains("version 2"));
    assert!(err(&with(|b| b[11] ^= 1, 1, xach)).contains("size word"));
    assert!(err(&with(|b| b[8..12].fill(0), 1, xach)).contains("size word"));
}

#[test]
fn sections_parse_to_their_exact_end() {
    let xach = fourcc(b"XACH");
    let longer = |b: &mut Vec<u8>| {
        b.push(0);
        let size = u32::from_be_bytes(b[8..12].try_into().unwrap()) + 1;
        b[8..12].copy_from_slice(&size.to_be_bytes());
    };
    assert!(err(&with(longer, 1, xach)).contains("records in"));
    assert!(err(&with(longer, 3, 1)).contains("after its end"));
    assert!(err(&with(longer, 1, fourcc(b"XSTC"))).contains("after its end"));
    assert!(err(&with(longer, 1, fourcc(b"XITB"))).contains("after its end"));
    assert!(Spa::parse(&with(|b| b[17] = 0xFF, 3, 1)).is_err());
}

#[test]
fn strings_and_names_are_checked() {
    assert!(err(&with(|b| b[18] = 0xFF, 3, 1)).contains("not UTF-8"));
    let dup = |b: &mut Vec<u8>| {
        let id = b[14..16].to_vec();
        b[23..25].copy_from_slice(&id);
    };
    assert!(err(&with(dup, 3, 1)).contains("twice"));
    assert!(err(&with(|b| b[1] = b'X', 2, 4)).contains("not a PNG"));
}

#[test]
fn the_references_are_checked() {
    let mut f = Fixture::default();
    f.achievements[1].image = 6;
    assert!(err(&f.bytes()).contains("picture 0x6 is missing"));
    let mut f = Fixture::default();
    f.achievements[1].id = 7;
    assert!(err(&f.bytes()).contains("achievement 0x7 twice"));
    let f = Fixture { default_language: 2, ..Fixture::default() };
    assert!(err(&f.bytes()).contains("no string table of its language 2"));
    let drop_label = |b: &mut Vec<u8>| {
        let id = string_id(0, 0).to_be_bytes();
        let at = b.windows(2).position(|w| w == id).unwrap();
        b[at..at + 2].copy_from_slice(&9999u16.to_be_bytes());
    };
    assert!(err(&with(drop_label, 3, 1)).contains("string 100 is missing"));
    let rename = |b: &mut Vec<u8>| b[16..20].copy_from_slice(&0x77u32.to_be_bytes());
    assert!(err(&with(rename, 1, fourcc(b"XITB"))).contains("XITB"));
}

#[test]
fn required_sections_and_section_numbers() {
    for magic in [b"XTHD", b"XSTC", b"XACH"] {
        let entries: Vec<_> =
            Fixture::default().entries().into_iter().filter(|(_, id, _)| *id != fourcc(magic)).collect();
        assert!(err(&build(&entries, 0, 0)).contains("without its"), "{magic:?}");
    }
    let mut entries = Fixture::default().entries();
    entries.push((4, 1, vec![]));
    assert!(err(&build(&entries, 0, 0)).contains("section 4"));
    let mut entries = Fixture::default().entries();
    entries.push((SECTION_STRINGS, 0x1_0000, vec![]));
    assert!(err(&build(&entries, 0, 0)).contains("language 0x10000"));
}
