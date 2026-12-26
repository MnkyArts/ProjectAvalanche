use super::super::*;
use super::Scratch;

const NEWER_LIST: &str = "format = 2\nactive = \"of another kind\"\nprofiles = 5\n";

fn is_newer<T: std::fmt::Debug>(r: Result<T, ProfileError>, file: &str) {
    match r {
        Err(e @ ProfileError::Newer(..)) => {
            let text = e.to_string();
            assert!(text.contains(file) && text.contains("newer version") && text.contains("backup"), "{text}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_newer_list_is_left_by_every_operation() {
    let s = Scratch::new("newer-list");
    std::fs::create_dir_all(s.join("Profiles").join(super::id('a').as_str())).unwrap();
    std::fs::create_dir_all(s.join("Saves")).unwrap();
    std::fs::write(s.join("Saves/ssxvprofile"), "an old save").unwrap();
    std::fs::write(s.join("Profiles/profiles.toml"), NEWER_LIST).unwrap();
    let store = Store::new(s.path());
    let id = super::id('a');
    is_newer(store.read(), LIST_FILE);
    is_newer(store.open().map(|_| ()), LIST_FILE);
    is_newer(store.create("Ann"), LIST_FILE);
    is_newer(store.rename(&id, "Ann"), LIST_FILE);
    is_newer(store.set_active(&id), LIST_FILE);
    is_newer(store.delete(&id, |_| panic!("nothing is removed")), LIST_FILE);
    is_newer(store.lease(None).map(|_| ()), LIST_FILE);
    is_newer(store.repair().map(|_| ()), LIST_FILE);
    assert_eq!(std::fs::read_to_string(s.join("Profiles/profiles.toml")).unwrap(), NEWER_LIST);
    assert_eq!(s.names("Profiles"), [id.as_str(), LIST_FILE]);
    assert!(store.hold_still().is_ok());
}

#[test]
fn a_profile_with_a_newer_file_is_not_played_and_the_others_are() {
    let ghosts = [&b"SSXMGHST"[..], &2u32.to_le_bytes(), b"rows"].concat();
    let cases: [(&str, &[u8]); 6] = [
        ("ssxvprofile.mods.toml", b"format = 2\n[\"a:b/c\"]\nx = []\n"),
        ("ssxvprofile.packages.toml", b"format = 2\n"),
        ("ssxvprofile.achievements.toml", b"format = 2\n[unlocked]\n"),
        ("ssxvprofile.credits.toml", b"format = 2\n[[save]]\n"),
        ("ssxvprofile.succession.toml", b"format = 7\nmoves = 1\n"),
        ("ssxvprofile.mods.ghosts", &ghosts),
    ];
    for (file, bytes) in cases {
        let s = Scratch::new("newer-file");
        let store = Store::new(s.path());
        let first = store.open().unwrap().list.active;
        let (_, second) = store.create("Ann").unwrap();
        for id in [&first, &second] {
            std::fs::create_dir_all(store.profile_dir(id)).unwrap();
            std::fs::write(store.save_path(id), "a save").unwrap();
        }
        let path = store.profile_dir(&first).join(file);
        std::fs::write(&path, bytes).unwrap();
        is_newer(store.lease(Some(&first)).map(|_| ()), file);
        is_newer(store.with_profile(&first, |_| -> Result<(), _> { panic!("not called: {file}") }), file);
        is_newer(store.with_every_profile(|_| -> Result<(), _> { panic!("not called: {file}") }), file);
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{file}");
        assert!(!store.in_use(&first).unwrap(), "{file}");
        assert!(store.lease(Some(&second)).is_ok(), "{file}");
        if file.ends_with(".toml") {
            std::fs::write(&path, "format = 1\n").unwrap();
            assert!(store.lease(Some(&first)).is_ok(), "{file}");
        }
    }
}
