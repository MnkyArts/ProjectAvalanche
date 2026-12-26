use ssx_formats::ghost::{RECORDER_BUILD, RECORDER_STREAMS, UserHeader, compress};

use super::*;

struct Fixture {
    dir: PathBuf,
    pkg: PathBuf,
    save: PathBuf,
    event: ContentId,
    manifest: String,
    record: String,
    container: Vec<u8>,
}

const END: [f32; 3] = [-885.25, 1172.5, -568.75];

fn fixture(tag: &str) -> Fixture {
    let dir = std::env::temp_dir().join(format!("ssx-mod-rival-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pkg/records")).unwrap();
    let manifest = "[resource]\nname = \"evx\"\nversion = \"0.1.0\"\napi = 2\ntype = \"mod\"\n\n# the events\n[add]\n\
                    \"event/e\" = \"records/e.toml\"\n"
        .to_string();
    let record = "# the record\nEventType = 6\n[rivals.0]\nghostid = 1727147421\nstartingidx = 0\n".to_string();
    std::fs::write(dir.join("pkg/resource.toml"), &manifest).unwrap();
    std::fs::write(dir.join("pkg/records/e.toml"), &record).unwrap();
    let header = UserHeader { gamertag: "Tester".into(), gear_flags: 0, score: 41_250, build: RECORDER_BUILD };
    let mut g = GhostFile::empty(header, &RECORDER_STREAMS).unwrap();
    for (k, t) in [0.0f32, 1.0 / 3.0].into_iter().enumerate() {
        let p: Vec<u8> = END.iter().flat_map(|v| (v - (1 - k) as f32).to_be_bytes()).collect();
        assert!(g.streams[0].push(t, &p));
    }
    let container = compress(&g.write().unwrap()).unwrap();
    let event: ContentId = "evx:event/e".parse().unwrap();
    let save = dir.join("p.sav");
    let mut ghosts = AddedGhosts::default();
    assert_eq!(ghosts.keep(&event, 41_250, container.clone()).unwrap(), Some(0));
    std::fs::write(ghosts_path(&save), ghosts.write()).unwrap();
    Fixture { pkg: dir.join("pkg"), dir, save, event, manifest, record, container }
}

fn export_of<'a>(f: &'a Fixture, force: bool, row: Option<usize>) -> RivalExport<'a> {
    RivalExport {
        dir: &f.pkg,
        save: &f.save,
        event: &f.event,
        name: "run1",
        character: "griff",
        catchup: "none",
        starting_idx: 0,
        row,
        force,
    }
}

#[test]
fn the_own_ghost_becomes_a_rival_and_is_put_back_whole() {
    let f = fixture("ok");
    let x = export_of(&f, false, None);
    let mut before = Vec::new();
    let done = write(&x, &mut before).unwrap();
    assert!(done.contains("ghosts/run1.bin") && done.contains("rivals.1 (score 41250)"), "{done}");
    let pkg = f.dir.join("pkg");
    assert_eq!(std::fs::read(pkg.join("ghosts/run1.bin")).unwrap(), f.container);
    let m = Manifest::parse(&std::fs::read_to_string(pkg.join(MANIFEST_FILE)).unwrap(), &pkg).unwrap();
    let ghost: ContentId = "evx:ghost/run1".parse().unwrap();
    assert!(m.add.get(&ghost).is_some_and(|e| e.files() == ["ghosts/run1.bin"]), "{:?}", m.add.keys());
    let record = std::fs::read_to_string(pkg.join("records/e.toml")).unwrap();
    assert!(record.starts_with(&f.record), "the record's text kept, the row after it");
    let t: toml::Table = record.parse().unwrap();
    let row = t["rivals"]["1"].as_table().unwrap();
    assert_eq!(row["ghostid"].as_str(), Some("evx:ghost/run1"));
    assert_eq!(row["score"].as_integer(), Some(41_250));
    assert_eq!(row["characterid"].as_integer(), Some(i64::from(fnv1(b"griff"))));
    let words: Vec<i64> = ["split1", "split2", "split3"].iter().map(|c| row[*c].as_integer().unwrap()).collect();
    assert_eq!(words, END.map(|v| i64::from(v.to_bits())), "the run's last position");
    assert_eq!(t["rivals"]["0"]["ghostid"].as_integer(), Some(1_727_147_421), "the earlier row kept");
    let mut again = Vec::new();
    let e = write(&x, &mut again).unwrap_err().to_string();
    assert!(e.contains("--force replaces it"), "{e}");
    assert!(again.is_empty());
    put_back(before).unwrap();
    assert_eq!(std::fs::read_to_string(pkg.join(MANIFEST_FILE)).unwrap(), f.manifest);
    assert_eq!(std::fs::read_to_string(pkg.join("records/e.toml")).unwrap(), f.record);
    assert!(!pkg.join("ghosts").exists(), "the folder it made is gone too");
    std::fs::remove_dir_all(&f.dir).unwrap();
}

#[test]
fn a_row_is_replaced_only_when_asked() {
    let f = fixture("row");
    let e = write(&export_of(&f, false, Some(0)), &mut Vec::new()).unwrap_err().to_string();
    assert!(e.contains("rivals.0: the event has it already"), "{e}");
    let e = write(&export_of(&f, true, Some(2)), &mut Vec::new()).unwrap_err().to_string();
    assert!(e.contains("rivals.2: the event has 1 rows"), "{e}");
    let mut before = Vec::new();
    write(&export_of(&f, true, Some(0)), &mut before).unwrap();
    let t: toml::Table = std::fs::read_to_string(f.dir.join("pkg/records/e.toml")).unwrap().parse().unwrap();
    assert_eq!(t["rivals"].as_table().unwrap().len(), 1);
    assert_eq!(t["rivals"]["0"]["ghostid"].as_str(), Some("evx:ghost/run1"));
    put_back(before).unwrap();
    assert_eq!(std::fs::read_to_string(f.dir.join("pkg/records/e.toml")).unwrap(), f.record);
    std::fs::remove_dir_all(&f.dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_package_is_refused() {
    let f = fixture("link");
    let outside = f.dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, f.dir.join("pkg/ghosts")).unwrap();
    let mut before = Vec::new();
    let e = format!("{:#}", write(&export_of(&f, false, None), &mut before).unwrap_err());
    assert!(e.contains("a link (a package holds none)") || e.contains("exists already"), "{e}");
    put_back(before).unwrap();
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "nothing written outside");
    assert_eq!(std::fs::read_to_string(f.dir.join("pkg/records/e.toml")).unwrap(), f.record);
    std::fs::remove_dir_all(&f.dir).unwrap();
}

#[test]
fn an_own_ghost_with_hostile_values_is_refused() {
    let f = fixture("hostile");
    let header = UserHeader { gamertag: "Tester".into(), gear_flags: 0, score: 41_250, build: RECORDER_BUILD };
    let mut g = GhostFile::empty(header, &RECORDER_STREAMS).unwrap();
    let p: Vec<u8> = [f32::NAN, 0.0, 0.0].iter().flat_map(|v| v.to_be_bytes()).collect();
    assert!(g.streams[0].push(0.0, &p));
    let mut ghosts = AddedGhosts::default();
    assert_eq!(ghosts.keep(&f.event, 41_250, compress(&g.write().unwrap()).unwrap()).unwrap(), Some(0));
    std::fs::write(ghosts_path(&f.save), ghosts.write()).unwrap();
    let mut before = Vec::new();
    let e = format!("{:#}", write(&export_of(&f, false, None), &mut before).unwrap_err());
    assert!(e.contains("the own ghost: a sample position is"), "{e}");
    put_back(before).unwrap();
    assert_eq!(std::fs::read_to_string(f.dir.join("pkg/records/e.toml")).unwrap(), f.record);
    assert!(!f.pkg.join(GHOSTS_DIR).join("run1.bin").exists(), "no replay written");
    std::fs::remove_dir_all(&f.dir).unwrap();
}
