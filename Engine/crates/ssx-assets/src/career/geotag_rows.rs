use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use ssx_formats::save::chunks::GEOTAG_SET_LIMIT;

pub const GEOCACHE_DIR: &str = "data/common/geocaches";
pub const GEOTAG_FILE_SUFFIX: &str = "_track_geotagdb.csv";
pub const MAX_GEOTAG_FILE_BYTES: u64 = 1 << 20;

pub const OFFICIAL_GEOTAGS: usize = 599 + 31;

const _: () = assert!(OFFICIAL_GEOTAGS <= GEOTAG_SET_LIMIT, "the official data's geotags pass the geotag set's limit");

pub fn file_geotags(path: &Path) -> Result<usize> {
    let bytes = ssx_rules::read::read_file_at_most(path, MAX_GEOTAG_FILE_BYTES)?;
    let text = std::str::from_utf8(&bytes).with_context(|| format!("{}: not UTF-8", path.display()))?;
    let rows = ssx_formats::csvdb::parse_geotags(text).with_context(|| path.display().to_string())?;
    Ok(rows.iter().map(|g| g.id).collect::<BTreeSet<u32>>().len())
}

fn by_name(paths: Vec<PathBuf>) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.ends_with(GEOTAG_FILE_SUFFIX) {
            out.entry(name).or_insert(path);
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Admission {
    pub base: usize,
    pub total: usize,
    pub refused: Vec<(usize, String)>,
    pub notes: Vec<String>,
}

// PORT(choice): a package whose geotag files would take the collected disc geotags' set past its 1 000 nodes is not
// mounted (and so is one whose geotag file does not parse: the career's load reads every file whole); on the console
// such a set faults: the node allocator 0x82506570 returns NULL once the pool's 1 000 nodes are used and the insert
// writes through it (the key at 0x8250660C, NULL + 8 at 0x82B95228). The official data has 630.
pub fn admit_packages(big_root: &Path, roots: &[PathBuf]) -> Admission {
    let mut out = Admission::default();
    let mut held: BTreeMap<String, (Option<usize>, usize)> = BTreeMap::new();
    for (name, path) in by_name(ssx_rules::data_roots::base_files_in(big_root, GEOCACHE_DIR, "csv")) {
        let n = file_geotags(&path).unwrap_or_else(|e| {
            out.notes.push(format!("geotags: {e:#}"));
            0
        });
        held.insert(name, (None, n));
    }
    out.base = held.values().map(|(_, n)| n).sum();
    for (i, root) in roots.iter().enumerate() {
        let mut next = held.clone();
        let mut why = None;
        for (name, path) in by_name(ssx_rules::data_roots::package_files_in(root, GEOCACHE_DIR, "csv")) {
            if next.get(&name).is_some_and(|(owner, _)| owner.is_some()) {
                continue;
            }
            match file_geotags(&path) {
                Ok(n) => _ = next.insert(name, (Some(i), n)),
                Err(e) => {
                    why = Some(format!("its geotag file {name} does not read ({e:#})"));
                    break;
                }
            }
        }
        let total: usize = next.values().map(|(_, n)| n).sum();
        if why.is_none() && total > GEOTAG_SET_LIMIT {
            let own: usize = next.values().filter(|(owner, _)| *owner == Some(i)).map(|(_, n)| n).sum();
            why = Some(format!(
                "its {own} geotags would make {total} with the disc's and the packages' mounted before it, past the \
                 {GEOTAG_SET_LIMIT} the geotag set holds"
            ));
        }
        match why {
            Some(why) => out.refused.push((i, why)),
            None => held = next,
        }
    }
    out.total = held.values().map(|(_, n)| n).sum();
    out
}

// PORT(choice): a title update whose geotag files would take the collected disc geotags' set past its 1 000 nodes is
// not applied (nor is one whose geotag file does not parse); on the console such a set faults (the allocator 0x82506570
// returns NULL past the pool's 1 000 nodes and the insert writes through it, the key at 0x8250660C). The official
// updates bring no geotag file.
pub fn admit_title_update(big_root: &Path, tu: &Path, packages: &[PathBuf]) -> Option<String> {
    let mut held: BTreeMap<String, usize> = BTreeMap::new();
    for root in packages {
        for (name, path) in by_name(ssx_rules::data_roots::package_files_in(root, GEOCACHE_DIR, "csv")) {
            held.entry(name).or_insert_with(|| file_geotags(&path).unwrap_or(0));
        }
    }
    let mut own = 0;
    for (name, path) in by_name(ssx_rules::data_roots::package_files_in(tu, GEOCACHE_DIR, "csv")) {
        if held.contains_key(&name) {
            continue;
        }
        match file_geotags(&path) {
            Ok(n) => {
                own += n;
                held.insert(name, n);
            }
            Err(e) => return Some(format!("its geotag file {name} does not read ({e:#})")),
        }
    }
    for (name, path) in by_name(ssx_rules::data_roots::disc_files_in(big_root, GEOCACHE_DIR, "csv")) {
        held.entry(name).or_insert_with(|| file_geotags(&path).unwrap_or(0));
    }
    let total: usize = held.values().sum();
    (total > GEOTAG_SET_LIMIT).then(|| {
        format!(
            "its {own} geotags would make {total} with the disc's and the mounted packages', past the \
             {GEOTAG_SET_LIMIT} the geotag set holds"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv(rows: impl IntoIterator<Item = u32>) -> String {
        let mut s = String::from("Id,Quality,Level,XPos,YPos,ZPos\n");
        for id in rows {
            s.push_str(&format!("{id},1,2,0.5,1.5,2.5\n"));
        }
        s
    }

    fn write(dir: &Path, name: &str, text: &str) {
        let geo = dir.join(GEOCACHE_DIR);
        std::fs::create_dir_all(&geo).unwrap();
        std::fs::write(geo.join(name), text).unwrap();
    }

    #[test]
    fn a_package_past_the_geotag_set_is_refused_whole() {
        let _held = crate::OVERLAY_TEST_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = std::env::temp_dir().join(format!("ssx-geotag-rows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let big = dir.join("big");
        write(&big.join("cache1"), "a_track_geotagdb.csv", &csv(1..=300));
        write(&big.join("cache1"), "b_track_geotagdb.csv", &csv((1..=300).chain([7])));
        write(&big.join("cache1"), "manifest.txt", "a\nb\n");
        let (head, hostile, after, broken) =
            (dir.join("head"), dir.join("hostile"), dir.join("after"), dir.join("broken"));
        write(&head, "a_track_geotagdb.csv", &csv(1..=100));
        write(&head, "c_track_geotagdb.csv", &csv(1..=200));
        write(&hostile, "d_track_geotagdb.csv", &csv(1..=401));
        write(&after, "a_track_geotagdb.csv", &csv(1..=900));
        write(&after, "e_track_geotagdb.csv", &csv(1..=400));
        write(&broken, "f_track_geotagdb.csv", "Id,Quality\n1,2\n");
        let roots = [head, hostile, after, broken];
        let got = admit_packages(&big, &roots);
        assert_eq!((got.base, got.total), (600, GEOTAG_SET_LIMIT));
        assert_eq!(got.refused.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [1, 3]);
        assert!(got.refused[0].1.contains("its 401 geotags would make 1001"), "{}", got.refused[0].1);
        assert!(got.refused[1].1.contains("f_track_geotagdb.csv does not read"), "{}", got.refused[1].1);
        assert!(got.notes.is_empty());
        let huge = dir.join("huge");
        write(&huge, "g_track_geotagdb.csv", "");
        std::fs::File::create(huge.join(GEOCACHE_DIR).join("g_track_geotagdb.csv"))
            .unwrap()
            .set_len(MAX_GEOTAG_FILE_BYTES + 1)
            .unwrap();
        let got = admit_packages(&big, std::slice::from_ref(&huge));
        assert!(got.refused[0].1.contains("larger than"), "{:?}", got.refused);
        let tu = dir.join("tu");
        write(&tu, "a_track_geotagdb.csv", &csv(1..=900));
        write(&tu, "e_track_geotagdb.csv", &csv(1..=400));
        let packages = [dir.join("head")];
        assert_eq!(admit_title_update(&big, &tu, &packages), None);
        write(&tu, "e_track_geotagdb.csv", &csv(1..=401));
        let why = admit_title_update(&big, &tu, &packages).expect("refused");
        assert!(why.contains("its 401 geotags would make 1001"), "{why}");
        assert!(admit_title_update(&big, &huge, &packages).is_some_and(|w| w.contains("larger than")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
