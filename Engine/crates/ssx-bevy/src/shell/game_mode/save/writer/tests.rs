use ssx_content::ContentId;
use ssx_content::profile_state::StateValue;

use super::*;

fn job(why: &str, path: &Path, bytes: &[u8]) -> Job {
    Job {
        why: why.into(),
        path: path.to_path_buf(),
        bytes: bytes.to_vec(),
        state: ModState::default(),
        released: Default::default(),
        summary: String::new(),
        asked: Instant::now(),
        made: Duration::ZERO,
        ticket: 1,
        packages: Packages::default(),
        credits: Entry { save: ssx_content::hash::ContentHash::of(bytes), credits: 4500, earned: 0 },
    }
}

fn profile(tag: &[u8]) -> Vec<u8> {
    let mut chunks: Vec<Vec<u8>> = (0..ssx_formats::save::PROFILE_CHUNKS).map(|_| Vec::new()).collect();
    chunks[0] = tag.to_vec();
    ssx_formats::save::ProfileFile { chunks, tail: Vec::new() }.write()
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ssx-save-writer-{tag}-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn write_job_writes_the_file_then_the_mod_state() {
    let dir = folder("write-job");
    let save = dir.join("Saves").join("ssxvprofile");
    let state = ssx_content::profile_state::state_path(&save);
    let asides = Asides::default();
    write_job(job("first", &save, &profile(b"profile one")), &asides);
    assert_eq!(std::fs::read(&save).unwrap(), profile(b"profile one"));
    assert!(!state.exists(), "no entries and no file: no state file");

    let mut j = job("second", &save, &profile(b"profile two"));
    let id = ContentId::parse("tunes:music/one").unwrap();
    assert!(j.state.set(&id, "enabled", StateValue::Bool(false)));
    let text = j.state.write();
    write_job(j, &asides);
    assert_eq!(std::fs::read(&save).unwrap(), profile(b"profile two"));
    assert_eq!(std::fs::read_to_string(&state).unwrap(), text);

    *asides.state_unread.lock().unwrap() = Some("a test's unreadable state".into());
    write_job(job("third", &save, &profile(b"profile three")), &asides);
    assert_eq!(std::fs::read_to_string(state.with_extension("toml.unread1")).unwrap(), text, "kept aside");
    assert!(!state.exists(), "the third save has no entries");
    assert!(asides.state_unread.lock().unwrap().is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nothing_is_written_beside_a_newer_versions_file() {
    let dir = folder("newer");
    let save = dir.join("ssxvprofile");
    let state = ssx_content::profile_state::state_path(&save);
    std::fs::write(&save, b"the newer version's save").unwrap();
    std::fs::write(&state, b"format = 2\n").unwrap();
    let asides = Asides::default();
    *asides.state_unread.lock().unwrap() = Some("unread".into());
    write_job(job("newer", &save, &profile(b"profile one")), &asides);
    assert_eq!(*asides.finished.lock().unwrap(), (job("", &save, b"").ticket, false));
    let only = StateJob { why: "marks".into(), path: save.clone(), state: ModState::default() };
    write_state_job(only, &asides);
    assert_eq!(std::fs::read(&save).unwrap(), b"the newer version's save");
    assert_eq!(std::fs::read(&state).unwrap(), b"format = 2\n");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_damaged_file_is_kept_aside_by_the_writer_before_the_new_profile() {
    let dir = folder("damaged");
    let save = dir.join("ssxvprofile");
    let state = ssx_content::profile_state::state_path(&save);
    std::fs::write(&save, b"damaged bytes").unwrap();
    std::fs::write(&state, b"its mod state").unwrap();
    std::fs::write(save.with_extension("damaged1"), b"an older one").unwrap();
    let asides = Asides::default();
    asides.damaged.store(true, Ordering::Release);
    write_job(job("a new profile", &save, &profile(b"new profile")), &asides);
    assert_eq!(std::fs::read(&save).unwrap(), profile(b"new profile"));
    assert_eq!(std::fs::read(save.with_extension("damaged2")).unwrap(), b"damaged bytes");
    assert_eq!(std::fs::read(save.with_extension("damaged1")).unwrap(), b"an older one");
    let state_aside = ssx_content::profile_state::state_path(&save.with_extension("damaged2"));
    assert_eq!(std::fs::read(state_aside).unwrap(), b"its mod state");
    assert!(!state.exists(), "the new profile has no mod state entries");
    assert!(!asides.damaged.load(Ordering::Acquire));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_credits_record_names_the_new_save_the_replaced_one_and_the_kept_copy() {
    use ssx_assets::career::save::credits::{CreditsRecord, record_path};
    let dir = folder("credits");
    let save = dir.join("ssxvprofile");
    let asides = Asides::default();
    let big = |bytes: &[u8], credits: i64| {
        let mut j = job("big", &save, bytes);
        j.credits.credits = credits;
        j.credits.earned = credits;
        j
    };
    let (one, two, three) = (profile(b"one"), profile(b"two"), profile(b"three"));
    write_job(big(&one, 5_000_000_000), &asides);
    let first = asides.credits.lock().unwrap().on_disk.expect("the file on disk");
    assert_eq!((first.save, first.credits), (ssx_content::hash::ContentHash::of(&one), 5_000_000_000));
    let record = CreditsRecord::read_file(&save).unwrap().unwrap();
    assert_eq!((record.saves(), record.kept()), (&[first][..], None));
    let mut j = big(&two, 6_000_000_000);
    j.packages.wrote = true;
    write_job(j, &asides);
    let second = asides.credits.lock().unwrap().on_disk.unwrap();
    let record = CreditsRecord::read_file(&save).unwrap().unwrap();
    assert_eq!((record.saves(), record.kept()), (&[second, first][..], Some(first)));
    assert_eq!(std::fs::read(ssx_assets::career::save::packages::keep_path(&save)).unwrap(), one);
    let mut bad = three.clone();
    bad.push(0);
    write_job(big(&bad, 7), &asides);
    assert_eq!(CreditsRecord::read_file(&save).unwrap().unwrap().saves(), [second, first]);
    assert_eq!(asides.credits.lock().unwrap().on_disk, Some(second));
    assert_eq!(std::fs::read(&save).unwrap(), two);
    std::fs::write(record_path(&save), "garbage").unwrap();
    asides.credits.lock().unwrap().unread = true;
    write_job(big(&three, 8_000_000_000), &asides);
    assert_eq!(std::fs::read_to_string(dir.join("ssxvprofile.credits.unread1")).unwrap(), "garbage");
    let record = CreditsRecord::read_file(&save).unwrap().unwrap();
    assert_eq!(record.saves()[1], second);
    assert!(!asides.credits.lock().unwrap().unread);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_state_alone_writes_the_state_file_only() {
    let dir = folder("state-alone");
    let save = dir.join("ssxvprofile");
    let state = ssx_content::profile_state::state_path(&save);
    std::fs::write(&save, b"the profile as saved").unwrap();
    let id = ContentId::parse("tunes:music/one").unwrap();
    let mut st = ModState::default();
    assert!(st.set(&id, "opener_played", StateValue::Bool(true)));
    let asides = Asides::default();
    asides.damaged.store(true, Ordering::Release);
    write_state_job(StateJob { why: "marks".into(), path: save.clone(), state: st.clone() }, &asides);
    assert!(!state.exists(), "a damaged file waits to be kept aside with its own state");
    asides.damaged.store(false, Ordering::Release);
    write_state_job(StateJob { why: "marks".into(), path: save.clone(), state: st.clone() }, &asides);
    assert_eq!(std::fs::read_to_string(&state).unwrap(), st.write());
    assert_eq!(std::fs::read(&save).unwrap(), b"the profile as saved", "the profile's file is not written");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_state_alone_joins_a_waiting_save_and_gives_way_to_a_new_one() {
    use std::sync::mpsc;
    let (go, gate) = mpsc::channel::<()>();
    let (took, taken) = mpsc::channel::<()>();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let w: Writer = ssx_files::writer::Writer::start("test-profile-save", move |work: Work| {
        took.send(()).unwrap();
        gate.recv().unwrap();
        log.lock().unwrap().push(match work {
            Work::Save(j) => (Some(j.bytes), j.state),
            Work::State(j) => (None, j.state),
        });
    })
    .unwrap();
    let id = ContentId::parse("tunes:music/one").unwrap();
    let marked = |day: &str| {
        let mut st = ModState::default();
        assert!(st.set(&id, "opener_day", StateValue::Text(day.into())));
        st
    };
    let path = Path::new("ssxvprofile");
    ask(&w, job("one", path, b"one"));
    taken.recv().unwrap();
    ask(&w, job("two", path, b"two"));
    ask_state(&w, StateJob { why: "marks".into(), path: path.into(), state: marked("2026-12-12") });
    go.send(()).unwrap();
    taken.recv().unwrap();
    ask_state(&w, StateJob { why: "marks".into(), path: path.into(), state: marked("2026-12-13") });
    let mut three = job("three", path, b"three");
    three.state = marked("2026-12-14");
    ask(&w, three);
    go.send(()).unwrap();
    taken.recv().unwrap();
    go.send(()).unwrap();
    w.settle();
    let seen = seen.lock().unwrap();
    let want = [
        (Some(b"one".to_vec()), ModState::default()),
        (Some(b"two".to_vec()), marked("2026-12-12")),
        (Some(b"three".to_vec()), marked("2026-12-14")),
    ];
    assert_eq!(*seen, want, "two saves and no state alone: each joined or gave way");
}
