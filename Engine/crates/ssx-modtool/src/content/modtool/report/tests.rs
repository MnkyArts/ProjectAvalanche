use std::path::{Path, PathBuf};

use ssx_content::check::{Checked, Finding, Severity};
use ssx_core::text::Text;

use super::*;

fn finding(severity: Severity, file: &str, (line, column): (usize, usize), message: &str, id: Option<&str>) -> Finding {
    Finding {
        severity,
        file: file.to_string(),
        line,
        column,
        message: Text::new(message),
        id: id.map(|i| i.parse().expect("an id")),
    }
}

fn report(findings: Vec<Finding>) -> Report {
    let mut checked = Checked::default();
    checked.findings = findings;
    Report { checked, hashed: 7, short: 2, archive: None }
}

fn line_of(dir: &Path, f: &serde_json::Value) -> String {
    let file = f["file"].as_str().expect("file");
    let path = if file.is_empty() { dir.display().to_string() } else { dir.join(file).display().to_string() };
    let path = ssx_core::text::shown_max(&path, ssx_core::text::PATH_CHARS);
    let (line, column) = (f["line"].as_u64().expect("line"), f["column"].as_u64().expect("column"));
    let (severity, message) = (f["severity"].as_str().expect("severity"), f["message"].as_str().expect("message"));
    match line {
        0 => format!("{path}: {severity}: {message}"),
        l => format!("{path}:{l}:{column}: {severity}: {message}"),
    }
}

#[test]
fn every_human_line_is_a_json_finding_at_the_same_place() {
    let dir = PathBuf::from("/tmp/my mods/pâte à neige");
    let findings = vec![
        finding(Severity::Error, "", (0, 0), "no resource.toml at the package's root", None),
        finding(Severity::Error, "resource.toml", (4, 12), "a: b: \"c\" \\ d\ne\tf", Some("pack:model/boulder")),
        finding(Severity::Warning, "textures/b.png", (0, 0), "named by no entry: ünïcode \u{202e}gnp.exe", None),
        finding(Severity::Note, "objects/a.toml", (1, 1), "C:\\path: 'single' \"double\"", Some("ssx:object/rock")),
        finding(Severity::Error, "strings/de.toml", (3, 1), "\"txt_x\": {0} \u{1b}[31m red", Some("pack:string/txt_x")),
    ];
    let r = report(findings.clone());
    let doc: serde_json::Value = serde_json::from_str(&json_document(&dir, &r).expect("a document")).expect("JSON");
    assert_eq!(doc["version"], JSON_VERSION);
    assert_eq!(doc["package"], "/tmp/my mods/pâte à neige");
    let listed = doc["findings"].as_array().expect("a list");
    assert_eq!(listed.len(), findings.len());
    for (f, j) in findings.iter().zip(listed) {
        assert_eq!(human_line(&dir, f), line_of(&dir, j), "{j}");
        assert_eq!(j["message"].as_str(), Some(f.message.as_str()));
        assert_eq!(j["id"].as_str(), f.id.as_ref().map(|i| i.as_str()));
    }
    assert_eq!(listed[1]["message"], "a: b: \"c\" \\ d\\ne\\tf");
    assert_eq!(listed[4]["message"], "\"txt_x\": {0} \\u{1b}[31m red");
    assert!(listed[2]["message"].as_str().is_some_and(|m| m.contains("ünïcode \\u{202e}gnp.exe")));
    assert_eq!(listed[0]["id"], serde_json::Value::Null);
    assert_eq!(doc["counts"], serde_json::json!({"error": 3, "warning": 1, "note": 1}));
    assert_eq!(doc["compared"], serde_json::json!({"files": 7, "short": 2, "min_bytes": MIN_REFUSED_BYTES}));
    assert_eq!(counts(&r), [3, 1, 1]);
    assert!(human_summary(&r).starts_with("check: 3 errors, 1 warnings, 1 notes; 7 files compared"));
}

#[test]
fn an_empty_report_is_a_document_with_no_findings() {
    let doc = json_document(Path::new("pkg"), &report(Vec::new())).expect("a document");
    let doc: serde_json::Value = serde_json::from_str(&doc).expect("JSON");
    assert_eq!(doc["findings"], serde_json::json!([]));
    assert_eq!(doc["counts"], serde_json::json!({"error": 0, "warning": 0, "note": 0}));
    assert_eq!(doc["archive"], serde_json::Value::Null);
    assert_eq!(human_archive(&report(Vec::new())), None);
}

#[test]
fn an_archives_report_names_the_paths_inside_it() {
    use super::super::check::{Archive, ArchiveIndexState};
    let zip = PathBuf::from("/tmp/my mods/pâte à neige-1.0.0.zip");
    let mut r = report(vec![
        finding(Severity::Error, "pâte/notes/a b.txt", (0, 0), "its size or BLAKE3 differs: \"x\"\n", None),
        finding(Severity::Warning, "pâte/resource.toml", (2, 5), "key: value\n", Some("pack:model/a")),
        finding(Severity::Note, "", (0, 0), "the archive has no package-index.tsv", None),
    ]);
    for (index, word) in [
        (ArchiveIndexState::Absent, "absent"),
        (ArchiveIndexState::Matches, "matches"),
        (ArchiveIndexState::Differs, "differs"),
    ] {
        r.archive = Some(Archive { prefix: "pâte/".into(), index, files: 3, bytes: 1234 });
        let doc: serde_json::Value = serde_json::from_str(&json_document(&zip, &r).expect("a document")).expect("JSON");
        assert_eq!(doc["package"], "/tmp/my mods/pâte à neige-1.0.0.zip");
        assert_eq!(doc["archive"]["prefix"], "pâte/");
        assert_eq!(doc["archive"]["index"], word);
        assert_eq!(doc["archive"]["files"], 3);
        assert_eq!(doc["archive"]["bytes"], 1234);
        assert_eq!(doc["archive"].as_object().map(|o| o.len()), Some(4));
        let listed = doc["findings"].as_array().expect("a list");
        for (f, j) in r.checked.findings.iter().zip(listed) {
            assert_eq!(j["file"].as_str(), Some(f.file.as_str()));
            assert_eq!(j["message"].as_str(), Some(f.message.as_str()));
            assert_eq!(human_line(&zip, f), line_of(&zip, j));
        }
        let line = human_archive(&r).expect("a line");
        assert!(line.starts_with("archive: 3 files, 1234 bytes in pâte/; content index: ") && line.ends_with(word));
    }
    assert!(
        human_line(&zip, &r.checked.findings[0]).starts_with("/tmp/my mods/pâte à neige-1.0.0.zip/pâte/notes/a b.txt")
    );
    r.archive = Some(Archive { prefix: String::new(), index: ArchiveIndexState::Matches, files: 1, bytes: 1 });
    assert_eq!(human_archive(&r).as_deref(), Some("archive: 1 files, 1 bytes at its root; content index: matches"));
}

#[cfg(unix)]
#[test]
fn a_folder_path_that_is_not_unicode_is_refused() {
    use std::os::unix::ffi::OsStrExt;
    let dir = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/mods/\xff\xfe"));
    let e = json_document(dir, &report(Vec::new())).expect_err("refused");
    assert!(e.contains("not Unicode"), "{e}");
    assert!(json_package(dir).is_err());
}

#[test]
fn a_helpers_findings_keep_their_place_and_id() {
    use crate::content::modtool::scripts::push_findings;
    let text = "error\tscripts/a.luau\t3\t7\tcall: \"x\" expected 1: got 2\n\
                not a finding line\n\
                warning\tmaps/course.gltf\t0\t0\tthe spawn: falls 12.5 m\twith a tab\n";
    let map: ssx_content::ContentId = "pack:map/course".parse().expect("an id");
    let mut c = Checked::default();
    assert_eq!(push_findings(&mut c, text, "", Some(&map)), 1);
    assert_eq!(push_findings(&mut c, text, "script: ", None), 1);
    let r = Report { checked: c, hashed: 0, short: 0, archive: None };
    let dir = Path::new("pkg");
    let doc: serde_json::Value = serde_json::from_str(&json_document(dir, &r).expect("a document")).expect("JSON");
    let listed = doc["findings"].as_array().expect("a list");
    assert_eq!(listed.len(), 4);
    for (f, j) in r.checked.findings.iter().zip(listed) {
        assert_eq!(human_line(dir, f), line_of(dir, j));
    }
    assert_eq!(listed[0]["id"], "pack:map/course");
    assert_eq!(listed[0]["message"], "call: \"x\" expected 1: got 2");
    assert_eq!((&listed[0]["line"], &listed[0]["column"]), (&serde_json::json!(3), &serde_json::json!(7)));
    assert_eq!(listed[1]["message"], "the spawn: falls 12.5 m\\twith a tab");
    assert_eq!(listed[2]["id"], serde_json::Value::Null);
    assert_eq!(listed[2]["message"], "script: call: \"x\" expected 1: got 2");
}
