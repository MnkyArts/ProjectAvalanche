use std::process::{Command, Stdio};

#[test]
fn the_self_check_answers_alone_in_an_empty_folder() {
    let dir = std::env::temp_dir().join(format!("movie-self-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (home, update) = (dir.join("home"), dir.join("update"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&update).unwrap();
    let program = update.join(if cfg!(windows) { "avalanche-movie.exe" } else { "avalanche-movie" });
    std::fs::copy(env!("CARGO_BIN_EXE_avalanche-movie"), &program).unwrap();
    let start = |args: &[&str]| {
        let mut command = Command::new(&program);
        command.args(args).current_dir(&update).stdin(Stdio::null());
        command.env("HOME", &home).env("USERPROFILE", &home).output().unwrap()
    };
    let out = start(&["--self-check"]);
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(start(&["--self-check", "--self-check"]).status.code(), Some(2));
    std::fs::remove_file(&program).unwrap();
    for folder in [&home, &update] {
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0, "{}", folder.display());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
