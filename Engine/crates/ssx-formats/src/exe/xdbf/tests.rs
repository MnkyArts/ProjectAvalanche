use super::*;
use crate::spa::fixtures::build;

fn three() -> Vec<(u16, u64, Vec<u8>)> {
    vec![(1, 0x10, vec![1, 2, 3]), (2, 0x20, vec![]), (3, 1, vec![9; 5])]
}

#[test]
fn a_built_file_reads_back_with_its_tables() {
    let bytes = build(&three(), 2, 3);
    let x = Xdbf::parse(&bytes).unwrap();
    assert_eq!((x.version, x.entry_capacity, x.free_capacity), (VERSION, 5, 4));
    assert_eq!(x.entries.len(), 3);
    assert_eq!(x.free, [FreeSpan { offset: 8, size: 0 }]);
    assert_eq!(x.bytes(x.entry(3, 1).unwrap()), &[9; 5]);
    assert_eq!(x.bytes(x.entry(2, 0x20).unwrap()), &[] as &[u8]);
    assert!(x.entry(3, 2).is_none());
}

#[test]
fn the_header_is_checked() {
    let good = build(&three(), 0, 0);
    let mut bad = good.clone();
    bad[0] = b'Y';
    assert!(matches!(Xdbf::parse(&bad), Err(Error::BadMagic { .. })));
    let mut bad = good.clone();
    bad[7] = 1;
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("version"));
    let mut bad = good.clone();
    bad[15] = 4;
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("uses 4 of 3"));
    let mut bad = good.clone();
    bad[8..12].copy_from_slice(&0x1000_0000u32.to_be_bytes());
    assert!(Xdbf::parse(&bad).is_err());
    assert!(Xdbf::parse(&good[..HEADER_SIZE - 1]).is_err());
}

#[test]
fn unused_slots_must_be_zero() {
    let bytes = build(&three(), 1, 1);
    let mut bad = bytes.clone();
    bad[HEADER_SIZE + 3 * ENTRY_SIZE + 4] = 1;
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("entry table"));
    let mut bad = bytes.clone();
    bad[HEADER_SIZE + 4 * ENTRY_SIZE + FREE_SIZE + 1] = 1;
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("free table"));
}

fn set_entry(bytes: &mut [u8], i: usize, e: Entry) {
    let at = HEADER_SIZE + i * ENTRY_SIZE;
    bytes[at..at + 2].copy_from_slice(&e.section.to_be_bytes());
    bytes[at + 2..at + 10].copy_from_slice(&e.id.to_be_bytes());
    bytes[at + 10..at + 14].copy_from_slice(&e.offset.to_be_bytes());
    bytes[at + 14..at + 18].copy_from_slice(&e.size.to_be_bytes());
}

#[test]
fn the_data_is_covered_once() {
    let good = build(&three(), 0, 0);
    let mut bad = good.clone();
    set_entry(&mut bad, 2, Entry { section: 1, id: 0x10, offset: 3, size: 5 });
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("twice"));
    let mut bad = good.clone();
    set_entry(&mut bad, 2, Entry { section: 3, id: 1, offset: 2, size: 5 });
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("overlaps"));
    let mut bad = good.clone();
    set_entry(&mut bad, 0, Entry { section: 1, id: 0x10, offset: 0, size: 2 });
    assert!(Xdbf::parse(&bad).unwrap_err().to_string().contains("gap"));
    let mut bad = good.clone();
    set_entry(&mut bad, 2, Entry { section: 3, id: 1, offset: 3, size: 0xFFFF_FFFF });
    assert!(Xdbf::parse(&bad).is_err());
    let mut long = good.clone();
    long.push(0);
    assert!(Xdbf::parse(&long).unwrap_err().to_string().contains("cover"));
    let mut bad = good;
    let free = HEADER_SIZE + 3 * ENTRY_SIZE;
    bad[free..free + 4].copy_from_slice(&7u32.to_be_bytes());
    assert!(Xdbf::parse(&bad).is_err());
}
