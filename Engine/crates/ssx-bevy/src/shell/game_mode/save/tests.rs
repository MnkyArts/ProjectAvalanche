use ssx_assets::career::save::PROFILE_GROUP;
use ssx_formats::t3db::{Database, MetaSchema};

use super::*;
use ssx_assets::career::save::credits::Entry;
use ssx_content::hash::ContentHash;

fn schema() -> SaveSchema {
    let tables: [(&str, &[&str]); 6] = [
        ("attribs", &["NAME", "VALUE"]),
        ("character_stats", &["CHARID", "MONEYEARNED", "NEXTLEVELOFFSET", "MAXACHIEVEDLEVEL", "MAXPURCHASEDLEVEL"]),
        ("equipment", &["NAME"]),
        ("equip_unlockables", &["EQUIPID"]),
        ("equip_generated", &["EQUIPID"]),
        ("explore_scores", &["DROPID", "SCORE"]),
    ];
    let mut xml = String::from("<database name=\"x\" shortname=\"y\" version=\"6\">");
    let mut shorts = Vec::new();
    let mut n = 0;
    for (k, (name, fields)) in tables.iter().enumerate() {
        let short = format!("t{k:03}");
        xml += &format!(
            "<table name=\"{name}\" shortname=\"{short}\" maxinsert=\"100\" savegroups=\"{PROFILE_GROUP}\"><fields>"
        );
        for field in *fields {
            n += 1;
            xml += &format!(
                "<field name=\"{field}\" shortname=\"f{n:03}\" type=\"FIELDTYPE_INTEGER\" depth=\"32\" \
                 rangelow=\"-2147483648\" rangehigh=\"2147483647\" />"
            );
        }
        xml += "</fields></table>";
        shorts.push(short);
    }
    xml += "</database>";
    let meta = MetaSchema::parse(&xml).unwrap();
    let order: Vec<&str> = shorts.iter().map(String::as_str).collect();
    let database = Database::from_meta(&meta, &order).unwrap();
    SaveSchema { database, meta, riders: Vec::new(), items: Default::default(), drops: Vec::new(), audio: None }
}

#[cfg(target_os = "linux")]
fn written_by_this_thread() -> u64 {
    let io = std::fs::read_to_string("/proc/thread-self/io").expect("/proc/thread-self/io (the task's I/O counts)");
    io.lines()
        .find_map(|l| l.strip_prefix("wchar:"))
        .and_then(|v| v.trim().parse().ok())
        .expect("a wchar line in /proc/thread-self/io")
}

#[cfg(target_os = "linux")]
#[test]
fn the_frames_thread_writes_none_of_the_save() {
    let dir = std::env::temp_dir().join(format!("ssx-save-slot-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    let path = dir.join("Saves").join("ssxvprofile");
    let (mut slot, profile, _) = SaveSlot::load(path.clone(), schema()).unwrap();
    let expected = profile.to_save(&slot.schema, &slot.extras).unwrap().write();
    let before = written_by_this_thread();
    let ticket = slot.write(&profile, "the test's save").expect("handed to the writer");
    let on_this_thread = written_by_this_thread() - before;
    slot.describe(false);
    assert_eq!(slot.outcome(ticket), Some(true), "the library's write ended well");
    assert_eq!(on_this_thread, 0, "the frame's thread wrote {on_this_thread} bytes of the save itself");
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    drop(slot);
    std::fs::remove_dir_all(&dir).unwrap();
}

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ssx-save-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn new_profile_file(headed: bool) -> Vec<u8> {
    let s = schema();
    let file = Profile::new().to_save(&s, &SaveExtras::fresh()).unwrap();
    if headed { file.write_headed() } else { file.write() }
}

#[test]
fn a_file_larger_than_a_profile_file_is_a_damaged_profile() {
    let dir = Scratch::new("large");
    let path = dir.0.join("ssxvprofile");
    std::fs::write(&path, new_profile_file(true)).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), ssx_formats::save::MAX_FILE_LEN as u64);
    let (slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(!slot.damaged && slot.headed, "{note}");
    assert!(note.starts_with(&format!("save: loaded {} (358428 bytes)", path.display())), "{note}");
    drop(slot);
    for len in [ssx_formats::save::MAX_FILE_LEN as u64 + 1, 1 << 30] {
        std::fs::File::create(&path).unwrap().set_len(len).unwrap();
        let (mut slot, profile, note) = SaveSlot::load(path.clone(), schema()).unwrap();
        assert!(slot.damaged, "{note}");
        assert_eq!(profile, Profile::new());
        assert_eq!(
            note,
            format!(
                "save: ERROR: {} ({len} bytes) is not a profile the game can read (larger than a profile file, \
                 358428 bytes); a new profile starts and the sign-in asks what to do with the file",
                path.display()
            )
        );
        assert_eq!(slot.write(&Profile::new(), "the test's save"), None, "a write the library sees fail");
        assert!(slot.describe(false).ends_with("damaged and not written (the dialog was not answered)"));
        drop(slot);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len);
    }
}

#[test]
fn a_bare_buffer_with_more_bytes_is_a_damaged_profile() {
    let dir = Scratch::new("bare");
    let path = dir.0.join("ssxvprofile");
    let mut bytes = new_profile_file(false);
    std::fs::write(&path, &bytes).unwrap();
    let (slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(!slot.damaged && !slot.headed, "{note}");
    drop(slot);
    bytes.push(0);
    std::fs::write(&path, &bytes).unwrap();
    let (slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(slot.damaged && note.contains("(358401 bytes)") && note.contains("the profile buffer is 358400"), "{note}");
}

#[cfg(unix)]
#[test]
fn a_link_or_a_folder_is_a_damaged_profile() {
    let dir = Scratch::new("link");
    let good = dir.0.join("good");
    std::fs::write(&good, new_profile_file(true)).unwrap();
    let path = dir.0.join("ssxvprofile");
    std::os::unix::fs::symlink(&good, &path).unwrap();
    let (slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(slot.damaged, "{note}");
    assert!(note.contains("(not a plain file) is not a profile the game can read (a link, a folder"), "{note}");
    drop(slot);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let (slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(slot.damaged && note.contains("(not a plain file)"), "{note}");
}

#[test]
fn a_profile_that_would_not_read_back_is_not_written() {
    let dir = Scratch::new("unwritable");
    let path = dir.0.join("ssxvprofile");
    let good = new_profile_file(true);
    std::fs::write(&path, &good).unwrap();
    let asides = writer::Asides::default();
    let job = |bytes: Vec<u8>, ticket: u64| writer::Job {
        credits: Entry { save: ContentHash::of(&bytes), credits: 4500, earned: 0 },
        why: "the test's save".into(),
        path: path.clone(),
        bytes,
        state: ssx_content::profile_state::ModState::default(),
        released: Default::default(),
        summary: String::new(),
        asked: Instant::now(),
        made: std::time::Duration::ZERO,
        ticket,
        packages: writer::Packages::default(),
    };
    let finished = || *asides.finished.lock().unwrap();
    let mut long = new_profile_file(false);
    long.resize(ssx_formats::save::PROFILE_BUFFER_SIZE + 3, 1);
    writer::write_job(job(long, 1), &asides);
    assert_eq!(finished(), (1, false));
    let mut odd = good.clone();
    odd[0] = b'X';
    writer::write_job(job(odd, 2), &asides);
    assert_eq!(finished(), (2, false));
    assert_eq!(std::fs::read(&path).unwrap(), good);
    let bare = new_profile_file(false);
    writer::write_job(job(bare.clone(), 3), &asides);
    assert_eq!(finished(), (3, true));
    assert_eq!(std::fs::read(&path).unwrap(), bare);
}

#[test]
fn the_achievements_are_read_with_the_profile_and_written_beside_it() {
    use ssx_assets::career::save::achievements::{Unlocked, record_path};
    let dir = Scratch::new("achievements");
    let path = dir.0.join("ssxvprofile");
    std::fs::write(record_path(&path), "format = 1\n\n[unlocked]\n7 = 100\n").unwrap();
    let (mut slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(note.contains("achievements: 1 unlocked"), "{note}");
    let mut record = slot.achievements.take_loaded().unwrap();
    assert_eq!(record.iter().collect::<Vec<_>>(), [(7, 100)]);
    assert!(slot.achievements.take_loaded().is_none(), "handed over once");
    assert!(record.unlock(0x30, 200));
    slot.achievements.write(&path, &record);
    slot.settle();
    assert!(!slot.achievements_writing());
    assert_eq!(Unlocked::read_file(&path, |_| true).unwrap(), Some(record));
    drop(slot);
    let refused = "format = 1\n\n[unlocked]\n43 = 100\n";
    std::fs::write(record_path(&path), refused).unwrap();
    let (mut slot, _, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert!(note.contains("ERROR: the achievements are not read"), "{note}");
    assert!(slot.achievements.take_loaded().unwrap().is_empty());
    let mut fresh = Unlocked::default();
    assert!(fresh.unlock(8, 5));
    slot.achievements.write(&path, &fresh);
    slot.settle();
    let aside = dir.0.join("ssxvprofile.achievements.unread1");
    assert_eq!(std::fs::read_to_string(aside).unwrap(), refused);
    let back = Unlocked::read_file(&path, ssx_ui::game::achievements::is_registered).unwrap();
    assert_eq!(back, Some(fresh));
}

#[test]
fn a_balance_past_the_field_goes_through_a_save_and_a_load() {
    use ssx_assets::career::save::credits::record_path;
    let dir = Scratch::new("credits");
    let path = dir.0.join("ssxvprofile");
    let (mut slot, mut profile, _) = SaveSlot::load(path.clone(), schema()).unwrap();
    profile.add_credits(12_345, true);
    let ticket = slot.write(&profile, "the test's save").unwrap();
    slot.describe(false);
    assert_eq!(slot.outcome(ticket), Some(true));
    assert!(!record_path(&path).exists(), "no record for a balance the fields hold");
    drop(slot);
    let (mut slot, mut loaded, note) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert_eq!(loaded.credits(), 4500 + 12_345, "{note}");
    for credits in [i64::from(i32::MAX) + 1, i64::from(u32::MAX) + 5, i64::MAX] {
        loaded.add_credits(credits - loaded.credits(), true);
        let ticket = slot.write(&loaded, "the test's save").unwrap();
        assert!(slot.describe(false).contains(&format!("reads back: credits {credits}, ")));
        assert_eq!(slot.outcome(ticket), Some(true));
        drop(slot);
        let (s, back, note) = SaveSlot::load(path.clone(), schema()).unwrap();
        assert_eq!((back.credits(), back.earned()), (loaded.credits(), loaded.earned()), "{note}");
        assert!(note.contains("from their record beside the save"), "{note}");
        slot = s;
    }
    drop(slot);
    std::fs::remove_file(record_path(&path)).unwrap();
    let (_, back, _) = SaveSlot::load(path.clone(), schema()).unwrap();
    assert_eq!(back.credits(), i64::from(i32::MAX));
}
