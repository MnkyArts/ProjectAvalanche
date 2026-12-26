use super::*;
use crate::career::profile::{MAX_CREDITS, START_CREDITS};
use crate::career::save::SaveExtras;
use ssx_formats::save::ProfileFile;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ssx-credits-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn entry(byte: u8, credits: i64, earned: i64) -> Entry {
    Entry { save: ContentHash([byte; 32]), credits, earned }
}

#[test]
fn the_text_reads_back_and_a_write_keeps_the_save_on_disk() {
    let kept = entry(3, 1, i64::MAX);
    let r = CreditsRecord::for_write(entry(1, 5_000_000_000, 7), Some(entry(2, 3_000_000_000, 9)), Some(kept));
    let text = r.write();
    assert!(text.starts_with("format = 1\n"), "{text}");
    assert!(text.contains("credits = 5000000000\nearned = 7\n"), "{text}");
    assert!(text.contains("\n[kept]\nhash = \"0303"), "{text}");
    assert_eq!(CreditsRecord::parse(&text).unwrap(), r);
    assert_eq!((r.saves().len(), r.kept()), (2, Some(kept)));
    assert_eq!(r.for_save(&ContentHash([2; 32])).map(|e| e.credits), Some(3_000_000_000));
    assert_eq!(r.for_save(&ContentHash([3; 32])).map(|e| e.earned), Some(i64::MAX), "the kept copy");
    assert_eq!(r.for_save(&ContentHash([4; 32])), None);
    let again = CreditsRecord::for_write(entry(1, 9, 9), Some(entry(1, 5, 5)), None);
    assert_eq!(again.saves(), [entry(1, 9, 9)]);
    assert_eq!(CreditsRecord::parse("format = 1\n").unwrap(), CreditsRecord::default());
}

#[test]
fn a_bad_file_is_refused_whole() {
    let hash = "ab".repeat(32);
    let one = |body: &str| format!("format = 1\n[[save]]\nhash = \"{hash}\"\n{body}");
    let twice = format!("{}[[save]]\nhash = \"{hash}\"\ncredits = 2\nearned = 2\n", one("credits = 1\nearned = 1\n"));
    let cases = [
        (one("credits = 1\nearned = 2\nextra = 3\n"), "unknown key"),
        (one("credits = -1\nearned = 2\n"), "no integer of 0 or more"),
        (one(&format!("credits = {}\nearned = 2\n", i64::MIN)), "no integer of 0 or more"),
        (one("credits = 1.5\nearned = 2\n"), "no integer of 0 or more"),
        (one("credits = 1\n"), "`earned` is no integer"),
        (one("credits = 9223372036854775808\nearned = 0\n"), ""),
        ("format = 1\n[[save]]\nhash = \"AB\"\ncredits = 1\nearned = 1\n".to_string(), "bad content hash"),
        ("format = 1\nsave = 5\n".to_string(), "no array of tables"),
        ("format = 1\nsave = [5]\n".to_string(), "no table"),
        ("format = 1\nkept = 5\n".to_string(), "kept: no table"),
        (format!("format = 1\n[kept]\nhash = \"{hash}\"\ncredits = -5\nearned = 0\n"), "kept: `credits`"),
        ("format = 1\nother = 1\n".to_string(), "unknown key"),
        ("format = 2\n".to_string(), ""),
        ("[[save]]\n".to_string(), ""),
        (twice, "named twice"),
    ];
    for (text, why) in cases {
        let e = CreditsRecord::parse(&text).unwrap_err();
        assert!(e.contains(why), "{text:?}: {e}");
    }
    let three: String = (1..=3u8)
        .map(|b| format!("[[save]]\nhash = \"{}\"\ncredits = 1\nearned = 1\n", format!("{b:02x}").repeat(32)))
        .collect();
    assert!(CreditsRecord::parse(&format!("format = 1\n{three}")).unwrap_err().contains("at most 2"));
    let big = format!("format = 1\n#{}\n", "x".repeat(MAX_FILE_BYTES as usize));
    assert!(CreditsRecord::parse(&big).unwrap_err().contains("bytes"));
}

fn saved(p: &Profile) -> (Vec<u8>, Profile) {
    let s = crate::career::save::tests::schema_with(true, true);
    let bytes = p.to_save(&s, &SaveExtras::fresh()).unwrap().write();
    let (q, _) = Profile::from_save(&ProfileFile::parse(&bytes).unwrap(), &s).unwrap();
    (bytes, q)
}

#[test]
fn a_balance_past_the_field_survives_a_save_and_a_load() {
    let dir = scratch("round-trip");
    let save = dir.join("ssxvprofile");
    for credits in [i64::from(i32::MAX) + 1, i64::from(u32::MAX) + 7, MAX_CREDITS] {
        let mut p = Profile::new();
        p.add_credits(credits - START_CREDITS, true);
        assert_eq!(p.credits(), credits);
        let earned = p.earned();
        let (bytes, mut q) = saved(&p);
        assert_eq!((q.credits(), q.earned()), (SAVE_FIELD_MAX, SAVE_FIELD_MAX.min(earned)), "the field's top");
        let new = Entry::of(&p, &bytes);
        assert!(new.beyond_fields() && needed(&save, &new, None, None));
        write_record(&save, &CreditsRecord::for_write(new, None, None), false).unwrap();
        assert_eq!(apply_record(&save, &ContentHash::of(&bytes), &mut q), (Applied::Taken(new), None));
        assert_eq!((q.credits(), q.earned()), (credits, earned), "{credits}");
    }
}

#[test]
fn an_old_save_loads_unchanged() {
    let dir = scratch("old");
    let save = dir.join("ssxvprofile");
    let mut p = Profile::new();
    p.add_credits(123_456, true);
    let (bytes, mut q) = saved(&p);
    let hash = ContentHash::of(&bytes);
    let before = q.clone();
    assert_eq!(apply_record(&save, &hash, &mut q).0, Applied::NoRecord);
    assert!(!needed(&save, &Entry::of(&q, &bytes), None, None), "no record for a balance the fields hold");
    write_record(&save, &CreditsRecord::for_write(entry(9, 5_000_000_000, 0), None, None), false).unwrap();
    assert_eq!(apply_record(&save, &hash, &mut q).0, Applied::NotForThisSave);
    let wrong = Entry { save: hash, credits: 5_000_000_000, earned: 0 };
    write_record(&save, &CreditsRecord::for_write(wrong, None, None), false).unwrap();
    assert_eq!(apply_record(&save, &hash, &mut q).0, Applied::Disagrees(wrong), "the field holds 127 956, not the top");
    assert_eq!(q, before);
    assert!(needed(&save, &Entry::of(&q, &bytes), None, None), "a record there is written again");
    std::fs::write(record_path(&save), "format = 1\nsave = 1\n").unwrap();
    assert!(matches!(apply_record(&save, &hash, &mut q).0, Applied::Unread(_)));
    assert_eq!(q, before);
    let aside = write_record(&save, &CreditsRecord::for_write(entry(3, 1, 1), None, None), true).unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(aside).unwrap(), "format = 1\nsave = 1\n");
    std::fs::write(record_path(&save), "format = 2\n").unwrap();
    assert!(write_record(&save, &CreditsRecord::default(), false).is_err());
    assert_eq!(std::fs::read_to_string(record_path(&save)).unwrap(), "format = 2\n");
}

#[test]
fn a_negative_field_writes_a_record_that_reads_back() {
    let dir = scratch("negative");
    let save = dir.join("ssxvprofile");
    let mut p = Profile::new();
    p.attribs.insert(ATTRIB_CREDITS, -5);
    let (bytes, mut q) = saved(&p);
    assert_eq!(q.credits(), -5, "the field as the save holds it");
    let e = Entry::of(&q, &bytes);
    assert_eq!(e.credits, 0);
    write_record(&save, &CreditsRecord::for_write(e, None, None), false).unwrap();
    assert_eq!(apply_record(&save, &ContentHash::of(&bytes), &mut q).0, Applied::Disagrees(e));
    assert_eq!(q.credits(), -5);
}

#[test]
fn a_cut_write_and_the_kept_copy_load_whole() {
    let dir = scratch("cut");
    let save = dir.join("ssxvprofile");
    let mut p = Profile::new();
    p.add_credits(6_000_000_000, false);
    let (old_bytes, mut old) = saved(&p);
    let on_disk = Entry::of(&p, &old_bytes);
    p.add_credits(1_000, true);
    let (new_bytes, mut new_read) = saved(&p);
    assert_ne!(old_bytes, new_bytes);
    let new = Entry::of(&p, &new_bytes);
    let kept = on_disk;
    write_record(&save, &CreditsRecord::for_write(new, Some(on_disk), Some(kept)), false).unwrap();
    assert_eq!(apply_record(&save, &ContentHash::of(&old_bytes), &mut old), (Applied::Taken(on_disk), Some(kept)));
    assert_eq!(old.credits(), 6_000_000_000 + START_CREDITS);
    assert_eq!(apply_record(&save, &ContentHash::of(&new_bytes), &mut new_read).0, Applied::Taken(new));
    assert_eq!((new_read.credits(), new_read.earned()), (6_000_001_000 + START_CREDITS, 1_000));
    p.add_credits(1_000, true);
    let (later, _) = saved(&p);
    let r = CreditsRecord::for_write(Entry::of(&p, &later), Some(new), Some(kept));
    assert_eq!(r.for_save(&ContentHash::of(&old_bytes)), Some(&kept), "the kept copy's");
    assert_eq!(r.saves().len(), 2);
}

#[test]
fn saves_of_the_same_bytes_take_the_newest_entry() {
    let dir = scratch("same");
    let save = dir.join("ssxvprofile");
    let mut p = Profile::new();
    p.add_credits(6_000_000_000, true);
    let (old_bytes, _) = saved(&p);
    let on_disk = Entry::of(&p, &old_bytes);
    p.add_credits(1_000_000_000, true);
    let (new_bytes, mut read) = saved(&p);
    assert_eq!(old_bytes, new_bytes, "both fields 0x7FFFFFFF");
    let new = Entry::of(&p, &new_bytes);
    let r = CreditsRecord::for_write(new, Some(on_disk), Some(on_disk));
    assert_eq!(r.saves(), [new]);
    assert_eq!(r.for_save(&ContentHash::of(&old_bytes)), Some(&new));
    write_record(&save, &r, false).unwrap();
    assert_eq!(apply_record(&save, &ContentHash::of(&new_bytes), &mut read).0, Applied::Taken(new));
    assert_eq!((read.credits(), read.earned()), (7_000_000_000 + START_CREDITS, 7_000_000_000));
}
