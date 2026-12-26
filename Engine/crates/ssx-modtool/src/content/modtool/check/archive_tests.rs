use std::path::{Path, PathBuf};

use ssx_content::check::Finding;
use ssx_content::hash::{ContentHash, ContentIndex};
use ssx_content::zip::{INDEX_FILE, PackFile, ZipLimits, write_zip};

use super::super::{Template, new_package};
use super::{ArchiveIndexState, CheckOptions, check, check_archive};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("ssx check ü {name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn files_of(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let tree = ssx_content::path::PackageTree::open(dir).unwrap();
    tree.files().map(|f| (f.to_string(), tree.read(f, 1 << 20).unwrap())).collect()
}

fn zip_of(files: &[(String, Vec<u8>)], top: &str, indexed: Option<&[(String, Vec<u8>)]>) -> Vec<u8> {
    let mut rows: Vec<(String, Vec<u8>)> = files.iter().map(|(n, b)| (format!("{top}{n}"), b.clone())).collect();
    if let Some(indexed) = indexed {
        let mut index = ContentIndex::default();
        for (n, b) in indexed {
            index.entries.insert(n.clone(), (b.len() as u64, ContentHash::of(b)));
        }
        rows.push((format!("{top}{INDEX_FILE}"), index.to_tsv().into_bytes()));
    }
    rows.sort();
    let mut out = Vec::new();
    write_zip(&mut out, rows.into_iter().map(|(name, bytes)| Ok(PackFile { name, bytes })), &ZipLimits::default())
        .unwrap();
    out
}

fn key(f: &Finding) -> (String, usize, usize, &'static str, String) {
    (f.file.clone(), f.line, f.column, f.severity.word(), f.message.as_str().to_string())
}

#[test]
fn an_archive_is_checked_as_its_folder_with_the_paths_inside_it() {
    let t = Dir::new("archive");
    let (data, app) = (t.0.join("data"), t.0.join("app"));
    std::fs::create_dir_all(&data).unwrap();
    let opts = CheckOptions {
        data: &data,
        app_dir: &app,
        with: &[],
        texture_limits: ssx_content::texture::Limits::default(),
        shader_check: None,
        script_check: None,
        map_check: None,
        dlc: None,
    };
    let root = new_package("my-pack", Template::TexturePack, &t.0, Path::new("")).unwrap();
    std::fs::create_dir_all(root.join("notes")).unwrap();
    std::fs::write(root.join("notes/stray.txt"), "a file nothing names: \"quoted\", with: colons\n").unwrap();
    let folder = check(&root, &opts).unwrap();
    assert!(folder.archive.is_none());
    assert!(folder.checked.findings.iter().any(|f| f.file == "notes/stray.txt"), "{:?}", folder.checked.findings);
    let files = files_of(&root);

    std::fs::write(t.0.join("my pack ü.zip"), zip_of(&files, "my-pack-0.1.0/", Some(&files))).unwrap();
    let zipped = check_archive(&t.0.join("my pack ü.zip"), &opts).unwrap();
    let want: Vec<_> = folder
        .checked
        .findings
        .iter()
        .map(|f| {
            let mut k = key(f);
            if !k.0.is_empty() {
                k.0 = format!("my-pack-0.1.0/{}", k.0);
            }
            k
        })
        .collect();
    let mut have: Vec<_> = zipped.checked.findings.iter().map(key).collect();
    let mut want_sorted = want.clone();
    want_sorted.sort();
    have.sort();
    assert_eq!(have, want_sorted);
    let archive = zipped.archive.clone().unwrap();
    assert_eq!(
        (archive.prefix.as_str(), archive.index, archive.files),
        ("my-pack-0.1.0/", ArchiveIndexState::Matches, 3)
    );
    assert_eq!(archive.bytes, files.iter().map(|(_, b)| b.len() as u64).sum::<u64>());
    assert_eq!(zipped.hashed + zipped.short, folder.hashed + folder.short);

    std::fs::write(t.0.join("bare.zip"), zip_of(&files, "", None)).unwrap();
    let bare = check_archive(&t.0.join("bare.zip"), &opts).unwrap();
    assert_eq!(bare.archive.as_ref().map(|a| (a.prefix.as_str(), a.index)), Some(("", ArchiveIndexState::Absent)));
    assert!(
        bare.checked.findings.iter().any(|f| f.file.is_empty() && f.message.as_str().contains("no package-index.tsv"))
    );
    assert!(bare.checked.findings.iter().any(|f| f.file == "notes/stray.txt"));

    let mut changed = files.clone();
    let stray = changed.iter().position(|(n, _)| n == "notes/stray.txt").unwrap();
    changed[stray].1 = b"changed after packing".to_vec();
    std::fs::write(t.0.join("changed.zip"), zip_of(&changed, "top/", Some(&files))).unwrap();
    let r = check_archive(&t.0.join("changed.zip"), &opts).unwrap();
    assert_eq!(r.archive.as_ref().map(|a| a.index), Some(ArchiveIndexState::Differs));
    let at: Vec<_> = r.checked.findings.iter().filter(|f| f.message.as_str().contains("differs from")).collect();
    assert_eq!(at.len(), 1);
    assert_eq!((at[0].file.as_str(), at[0].severity.word()), ("top/notes/stray.txt", "error"));
    assert!(
        r.checked.findings.iter().any(|f| f.file == "top/notes/stray.txt" && f.message.as_str().contains("named by"))
    );

    std::fs::write(t.0.join("evil.zip"), b"PK\x03\x04 no archive at all").unwrap();
    let r = check_archive(&t.0.join("evil.zip"), &opts).unwrap();
    assert!(r.archive.is_none());
    assert_eq!(r.checked.findings.len(), 1);
    assert_eq!((r.checked.findings[0].file.as_str(), r.checked.errors()), ("", 1));
}
