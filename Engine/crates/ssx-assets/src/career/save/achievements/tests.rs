use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ssx-achievements-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn known(id: u16) -> bool {
    (7..=0x3A).contains(&id)
}

#[test]
fn unlocks_keep_their_first_time_and_the_cap() {
    let mut u = Unlocked::default();
    assert!(u.unlock(7, 100));
    assert!(!u.unlock(7, 50), "an id held keeps its first time");
    assert_eq!(u.time(7), Some(100));
    assert!(u.unlock(8, -5) && u.time(8) == Some(1), "a time before 1970 is clamped");
    assert!(u.unlock(9, i64::MAX) && u.time(9) == Some(MAX_TIME));
    let mut full = Unlocked::default();
    for id in 0..MAX_UNLOCKED as u16 {
        assert!(full.unlock(id, 1));
    }
    assert!(!full.unlock(999, 1) && full.len() == MAX_UNLOCKED);
}

#[test]
fn a_merge_is_a_union_with_the_earlier_time() {
    let mut a = Unlocked::default();
    a.unlock(7, 500);
    a.unlock(8, 100);
    let (added, changed) = a.merge([(7, 300), (8, 200), (9, 50)]);
    assert_eq!((added, changed), (vec![9], true));
    assert_eq!(a.iter().collect::<Vec<_>>(), [(7, 300), (8, 100), (9, 50)]);
    assert_eq!(a.merge([(7, 400), (9, 50)]), (vec![], false), "nothing new, nothing earlier");
    assert_eq!(a.merge([(7, 10)]), (vec![], true), "an earlier time alone is a change");
}

#[test]
fn the_text_reads_back() {
    let mut u = Unlocked::default();
    u.unlock(0x2D, 1_766_534_400);
    u.unlock(7, 1_766_000_000);
    let text = u.write();
    assert!(text.starts_with("format = 1\n"), "{text}");
    assert!(text.contains("\n7 = 1766000000\n45 = 1766534400\n"), "{text}");
    assert_eq!(Unlocked::parse(&text, known).unwrap(), u);
    assert_eq!(Unlocked::parse("format = 1\n", known).unwrap(), Unlocked::default());
}

#[test]
fn a_bad_file_is_refused_whole() {
    let cases = [
        ("format = 1\n[unlocked]\n7 = 1\nextra = 2\n", "no achievement id"),
        ("format = 1\nother = 1\n", "unknown key"),
        ("[unlocked]\n7 = 1\n", "no integer `format`"),
        ("format = 0\n", "format 0"),
        ("format = 1\nunlocked = 3\n", "no table"),
        ("format = 1\n[unlocked]\n6 = 1\n", "no achievement id"),
        ("format = 1\n[unlocked]\n07 = 1\n", "no achievement id"),
        ("format = 1\n[unlocked]\n\"+8\" = 1\n", "no achievement id"),
        ("format = 1\n[unlocked]\n70000 = 1\n", "no achievement id"),
        ("format = 1\n[unlocked]\n7 = 0\n", "the time"),
        ("format = 1\n[unlocked]\n7 = 253402300800\n", "the time"),
        ("format = 1\n[unlocked]\n7 = \"1\"\n", "the time"),
        ("format = 1\n[unlocked\n", ""),
    ];
    for (text, why) in cases {
        let e = Unlocked::parse(text, known).unwrap_err();
        assert!(e.contains(why), "{text:?}: {e}");
    }
    let big = format!("format = 1\n#{}\n", "x".repeat(MAX_FILE_BYTES as usize));
    assert!(Unlocked::parse(&big, known).unwrap_err().contains("at most"));
    let many: String = (0..=MAX_UNLOCKED).map(|i| format!("{i} = 1\n")).collect();
    let e = Unlocked::parse(&format!("format = 1\n[unlocked]\n{many}"), |_| true).unwrap_err();
    assert!(e.contains("achievements (at most"), "{e}");
    assert!(Unlocked::parse("format = 2\n", known).unwrap_err().contains("newer version"));
}

#[test]
fn the_file_is_read_bounded_and_never_through_a_link() {
    let dir = scratch("read");
    let save = dir.join("ssxvprofile");
    assert_eq!(record_path(&save), dir.join("ssxvprofile.achievements.toml"));
    assert_eq!(Unlocked::read_file(&save, known).unwrap(), None);
    std::fs::write(record_path(&save), vec![b'#'; MAX_FILE_BYTES as usize + 1]).unwrap();
    assert!(Unlocked::read_file(&save, known).unwrap_err().to_string().contains("more than"));
    std::fs::write(record_path(&save), b"format = 1\n[unlocked]\n7 = 5\n").unwrap();
    assert_eq!(Unlocked::read_file(&save, known).unwrap().unwrap().time(7), Some(5));
    std::fs::remove_file(record_path(&save)).unwrap();
    std::fs::create_dir(record_path(&save)).unwrap();
    assert!(Unlocked::read_file(&save, known).is_err(), "a folder");
    #[cfg(unix)]
    {
        std::fs::remove_dir(record_path(&save)).unwrap();
        std::fs::write(dir.join("elsewhere"), b"format = 1\n").unwrap();
        std::os::unix::fs::symlink(dir.join("elsewhere"), record_path(&save)).unwrap();
        assert!(Unlocked::read_file(&save, known).unwrap_err().to_string().contains("not a plain file"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_write_replaces_the_file_whole_and_keeps_a_refused_one_aside() {
    let dir = scratch("write");
    let save = dir.join("ssxvprofile");
    let mut u = Unlocked::default();
    u.unlock(7, 10);
    assert_eq!(write_record(&save, &u, false).unwrap(), None);
    u.unlock(8, 20);
    write_record(&save, &u, false).unwrap();
    assert_eq!(Unlocked::read_file(&save, known).unwrap(), Some(u.clone()));
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["ssxvprofile.achievements.toml"], "no partial file left behind");
    std::fs::write(record_path(&save), b"garbage").unwrap();
    let aside = write_record(&save, &u, true).unwrap().unwrap();
    assert_eq!(aside, dir.join("ssxvprofile.achievements.unread1"));
    assert_eq!(std::fs::read(&aside).unwrap(), b"garbage");
    assert_eq!(Unlocked::read_file(&save, known).unwrap(), Some(u.clone()));
    std::fs::write(record_path(&save), b"format = 9\n").unwrap();
    assert!(write_record(&save, &u, false).unwrap_err().to_string().contains("newer version"));
    assert_eq!(std::fs::read(record_path(&save)).unwrap(), b"format = 9\n");
    let _ = std::fs::remove_dir_all(&dir);
}
