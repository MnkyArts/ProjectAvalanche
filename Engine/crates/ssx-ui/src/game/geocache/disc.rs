use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ssx_assets::career::geotags::geotag_key;
use ssx_ridernet_proto::geocache::{GeoCacheData, GeoCacheId};

use super::GeoCache;

const GEOCACHES: &str = "data/common/geocaches";
const SUFFIX: &str = "_track_geotagdb.csv";

#[derive(Clone, Debug, Default)]
pub struct DiscKeys {
    keys: BTreeSet<u64>,
    read: Option<(PathBuf, u64)>,
}

impl DiscKeys {
    pub fn refresh(&mut self, big_root: &Path) -> Vec<String> {
        let generation = ssx_assets::data_roots::generation();
        if self.read.as_ref().is_some_and(|(root, g)| root == big_root && *g == generation) {
            return Vec::new();
        }
        let tracks: BTreeSet<String> = ssx_assets::data_roots::files_in(big_root, GEOCACHES, "csv")
            .iter()
            .filter_map(|p| p.file_name()?.to_str()?.strip_suffix(SUFFIX).map(str::to_owned))
            .collect();
        let mut notes = Vec::new();
        self.keys.clear();
        for track in &tracks {
            match ssx_assets::track_objects::geotags::load_rows(big_root, track) {
                Ok(rows) => {
                    let track_key = ssx_assets::vault_db::fnv1(&format!("{track}_track"));
                    self.keys.extend(rows.unwrap_or_default().iter().map(|g| geotag_key(track_key, g.id)));
                }
                Err(e) => notes.push(format!("geocache: the disc geotags of {track} did not load: {e:#}")),
            }
        }
        self.read = Some((big_root.to_path_buf(), generation));
        notes
    }

    pub fn extend(&mut self, keys: impl IntoIterator<Item = u64>) {
        self.keys.extend(keys);
    }

    pub fn holds(&self, id: GeoCacheId) -> bool {
        self.keys.contains(&id.get())
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

impl GeoCache {
    pub(super) fn refresh_disc_keys(&mut self) {
        let Some(disc) = self.disc.as_ref() else { return };
        let notes = self.disc_keys.refresh(&disc.big_root);
        self.notes.extend(notes);
    }

    // PORT(choice): an online record whose GCID equals the key of a disc geotag (`(id << 32) + track · 10^10`,
    // 0x82505F68, of any track the data roots hold a geotag file for) is refused before it is listed, so it is never
    // spawned, picked up or filed into the online collected set. That set is one set over all tracks, and the render
    // walk 0x82448F28 tests every `geocache` entity's key against it with no type test (0x82505770), so such an id
    // picked up on any track would hide that disc geotag in every later ride, offline ones included. The console
    // trusted EA's ids. The protocol's geotag ids count up from 1 (`ssx_ridernet_proto::geocache`), and the smallest
    // of the disc's 599 keys is 740 717 306 875 864 064 (rockies0705 id 1; 290 of them are above 2⁶³ − 1, which no
    // geotag id reaches): an honest service, numbering its tags from 1 up, never reaches one, and its records are
    // never refused.
    pub(super) fn refuse_disc_keys(&mut self, records: Vec<GeoCacheData>) -> Vec<GeoCacheData> {
        let (refused, kept): (Vec<_>, Vec<_>) = records.into_iter().partition(|r| self.disc_keys.holds(r.id));
        for r in refused {
            self.notes.push(format!("geocache: tag {} refused: its id is a disc geotag's key", r.id.get()));
        }
        kept
    }
}
