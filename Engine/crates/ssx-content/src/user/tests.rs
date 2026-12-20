use super::*;
use crate::test_dir::TestDir;

#[test]
fn ids_and_names_follow_the_rule() {
    let id = UserId::parse("bgpack:user/image/sunset-2").unwrap();
    assert_eq!((id.package(), id.kind(), id.name()), ("bgpack", FileKind::Image, "sunset-2"));
    assert_eq!(id.to_string(), "bgpack:user/image/sunset-2");
    for bad in [
        "bgpack:user/image/Sunset",
        "bgpack:user/image/a.png",
        "bgpack:user/image/../x",
        "bgpack:user/image/a/b",
        "bgpack:user/picture/a",
        "bgpack:texture/a",
        "bgpack:user/image/",
        "bgpack:user/image/_a",
        "bgpack:user/audio/con",
        ":user/image/a",
    ] {
        assert_eq!(UserId::parse(bad), None, "{bad}");
    }
    assert!(UserId::parse(&format!("p:user/movie/{}", "a".repeat(MAX_NAME))).is_some());
    assert!(UserId::parse(&format!("p:user/movie/{}", "a".repeat(MAX_NAME + 1))).is_none());
    assert_eq!(name_from("My Holiday (2024).PNG"), "my_holiday__2024__png");
    assert_eq!(name_from("..."), "file");
    assert_eq!(name_from("NUL"), "filenul");
    assert_eq!(name_from(&"x".repeat(200)).len(), MAX_NAME - 3);
    assert!(check_name(&name_from("Ünïcödé ✓")).is_ok());
}

#[test]
fn a_listing_names_regular_files_by_the_rule_only() {
    let t = TestDir::new("user-list");
    let folder = UserFolder::open(&t.0, "bgpack").unwrap();
    assert_eq!(folder.list(FileKind::Image).unwrap(), Listing::default(), "no folder yet: nothing");
    t.write_bytes("bgpack/image/sunset.png", b"x");
    t.write_bytes("bgpack/image/beach.JPG", b"yy");
    t.write_bytes("bgpack/image/Upper.png", b"x");
    t.write_bytes("bgpack/image/song.mp3", b"x");
    t.write_bytes("bgpack/image/twice.png", b"x");
    t.write_bytes("bgpack/image/twice.jpeg", b"x");
    t.write_bytes("bgpack/image/.staged-1-0", b"x");
    t.write_bytes("bgpack/image/a.png.partial", b"x");
    std::fs::create_dir_all(t.0.join("bgpack/image/dir.png")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(t.0.join("bgpack/image/sunset.png"), t.0.join("bgpack/image/link.png")).unwrap();
    let l = folder.list(FileKind::Image).unwrap();
    let names: Vec<(&str, &str, u64)> = l.files.iter().map(|f| (f.name.as_str(), f.file.as_str(), f.size)).collect();
    assert_eq!(names, [("beach", "beach.JPG", 2), ("sunset", "sunset.png", 1)]);
    assert!(l.passed_over.iter().any(|p| p.starts_with("Upper.png")), "{:?}", l.passed_over);
    assert!(l.passed_over.iter().any(|p| p.starts_with("twice: two files")), "{:?}", l.passed_over);
    assert!(l.passed_over.iter().any(|p| p.starts_with("dir.png")), "{:?}", l.passed_over);
    #[cfg(unix)]
    assert!(l.passed_over.iter().any(|p| p.starts_with("link.png")), "{:?}", l.passed_over);
    assert!(!l.passed_over.iter().any(|p| p.contains("staged") || p.contains("partial")), "{:?}", l.passed_over);
}

#[test]
fn a_staged_copy_takes_a_free_name_and_never_follows_a_link() {
    let t = TestDir::new("user-stage");
    let folder = UserFolder::open(&t.0, "bgpack").unwrap();
    let staged = folder.stage(FileKind::Audio, &mut &b"song bytes"[..], 64).unwrap();
    assert!(folder.list(FileKind::Audio).unwrap().files.is_empty(), "a staged file is not listed");
    let name = folder.free_name(FileKind::Audio, "My Song").unwrap();
    assert_eq!(name, "my_song");
    assert_eq!(folder.take_staged(staged, &name, "MP3").unwrap(), "my_song.mp3");
    assert_eq!(folder.free_name(FileKind::Audio, "my song").unwrap(), "my_song-2");
    assert_eq!(folder.read(FileKind::Audio, "my_song.mp3", 64).unwrap(), b"song bytes");
    let e = folder.stage(FileKind::Audio, &mut &[0u8; 65][..], 64).unwrap_err();
    assert!(e.contains("cap of 64"), "{e}");
    let staged = folder.stage(FileKind::Audio, &mut &b"x"[..], 64).unwrap();
    assert!(folder.take_staged(staged, "my_song", "mp3").is_err(), "never over an existing file");
    let staged = folder.stage(FileKind::Audio, &mut &b"x"[..], 64).unwrap();
    assert!(folder.take_staged(staged, "other", "png").is_err(), "not an audio extension");
    let files: Vec<String> = std::fs::read_dir(t.0.join("bgpack/audio"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files, ["my_song.mp3"], "refused copies leave nothing");
    folder.rename(FileKind::Audio, "my_song.mp3", "renamed.mp3").unwrap();
    folder.remove(FileKind::Audio, "renamed.mp3").unwrap();
    assert!(folder.list(FileKind::Audio).unwrap().files.is_empty());
    #[cfg(unix)]
    {
        std::fs::write(t.0.join("victim.png"), b"elsewhere").unwrap();
        std::os::unix::fs::symlink(t.0.join("victim.png"), t.0.join("bgpack/image")).unwrap();
        assert!(folder.list(FileKind::Image).is_err(), "a linked kind folder is not entered");
        assert!(folder.stage(FileKind::Image, &mut &b"x"[..], 8).is_err());
        assert_eq!(std::fs::read(t.0.join("victim.png")).unwrap(), b"elsewhere");
        std::fs::create_dir_all(t.0.join("other")).unwrap();
        std::os::unix::fs::symlink(t.0.join("other"), t.0.join("linked")).unwrap();
        assert!(UserFolder::open(&t.0, "linked").is_err(), "a linked package folder is not entered");
    }
}

#[test]
fn a_song_dropped_in_under_its_own_name_is_taken_with_its_title() {
    let t = TestDir::new("user-titles");
    let folder = UserFolder::open(&t.0, "music").unwrap();
    t.write_bytes("music/audio/Barely Alive & Control Freak - Tick Tock.MP3", b"x");
    t.write_bytes("music/audio/plain.ogg", b"y");
    t.write_bytes("music/audio/notes.txt", b"z");
    let l = folder.list(FileKind::Audio).unwrap();
    let got: Vec<(&str, Option<&str>)> = l.files.iter().map(|f| (f.name.as_str(), f.title.as_deref())).collect();
    assert_eq!(
        got,
        [
            ("barely_alive___control_freak_-_tick_tock", Some("Barely Alive & Control Freak - Tick Tock")),
            ("plain", None)
        ]
    );
    assert!(t.0.join("music/audio/barely_alive___control_freak_-_tick_tock.mp3").is_file(), "renamed in its folder");
    folder.set_title(FileKind::Audio, "plain", "Plain $ong");
    folder.rename(FileKind::Audio, "plain.ogg", "other.ogg").unwrap();
    let l = folder.list(FileKind::Audio).unwrap();
    assert_eq!(l.find("other").and_then(|f| f.title.as_deref()), Some("Plain $ong"), "the title follows a rename");
    folder.remove(FileKind::Audio, "other.ogg").unwrap();
    folder.remove(FileKind::Audio, "barely_alive___control_freak_-_tick_tock.mp3").unwrap();
    assert!(!t.0.join("music/audio").join(TITLES).exists(), "no titles left: the list is gone");
    assert_eq!(title_of("  a\tb\u{202E}\n "), Some("ab".into()));
    assert_eq!(title_of(&"é".repeat(150)).map(|t| t.len()), Some(MAX_TITLE));
}

#[test]
fn songs_whose_names_come_out_alike_are_all_kept() {
    let t = TestDir::new("user-titles-alike");
    let folder = UserFolder::open(&t.0, "music").unwrap();
    for (file, body) in [("my_song.mp3", "a"), ("My Song.mp3", "b"), ("my-song!.mp3", "c"), ("my song.mp3x", "d")] {
        t.write_bytes(&format!("music/audio/{file}"), body.as_bytes());
    }
    t.write_bytes("music/audio/my$song.mp3", b"e");
    let l = folder.list(FileKind::Audio).unwrap();
    assert_eq!(l.files.len(), 4, "every song listed, each under a name of its own");
    let mut bodies: Vec<Vec<u8>> = l.files.iter().map(|f| folder.read(FileKind::Audio, &f.file, 8).unwrap()).collect();
    bodies.sort();
    assert_eq!(bodies, [b"a", b"b", b"c", b"e"], "none written over another");
    assert_eq!(folder.read(FileKind::Audio, "my_song.mp3", 8).unwrap(), b"a", "the one with the name keeps it");
    assert_eq!(folder.list(FileKind::Audio).unwrap().files.len(), 4, "the same at the next look");
}
