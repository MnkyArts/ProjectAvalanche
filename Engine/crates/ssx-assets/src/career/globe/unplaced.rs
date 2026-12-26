use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use ssx_formats::attrib::collection::{Collection, DecodedCollection};

use crate::career::data::{CLASS_PEAK, CLASS_RANGE, Layers, Vaults};
use crate::data_roots::TunerVault;

pub const FIELD_GLOBE: u32 = 0x4963_5FFF;
pub const FIELD_PEAK_RANGE: u32 = 0xAB6B_2547;
const CLASSES: &[u32] = &[CLASS_RANGE, CLASS_PEAK];

pub fn phase3_only(
    ranges: &BTreeMap<u32, u32>,
    store: &BTreeSet<u32>,
    peaks: impl IntoIterator<Item = (u32, u32)>,
) -> BTreeMap<u32, Vec<u32>> {
    let mut out: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (peak, range) in peaks {
        if range == 0 {
            continue;
        }
        let phase1 = ranges.get(&range).is_some_and(|&globe| globe != 0);
        let phase2 = !ranges.contains_key(&range) && store.contains(&range);
        if !phase1 && !phase2 {
            out.entry(range).or_default().push(peak);
        }
    }
    for peaks in out.values_mut() {
        peaks.sort_unstable();
        peaks.dedup();
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unplaced {
    pub range: u32,
    pub name: String,
    pub peaks: Vec<(u32, String)>,
}

impl Unplaced {
    pub fn sentence(&self) -> String {
        let peaks: Vec<String> = self.peaks.iter().map(|(key, name)| format!("{name} ({key:#010x})")).collect();
        format!(
            "the range {} ({:#010x}) of the peak(s) {} is made only by the globe's third phase (0x824A1CE8): no range \
             of that key has a globe reference (0x49635FFF, 0x824A0EB0) and no store entry names it (0x824A16A8), so \
             its peaks' shots and places are not determined by the image",
            self.name,
            self.range,
            peaks.join(", ")
        )
    }
}

pub(crate) fn of_vaults(v: &Vaults) -> Result<Vec<Unplaced>> {
    let mut ranges = BTreeMap::new();
    for key in v.keys_of(CLASS_RANGE) {
        ranges.insert(key, v.rec(CLASS_RANGE, key)?.reference(FIELD_GLOBE));
    }
    let mut peaks = Vec::new();
    for key in v.keys_of(CLASS_PEAK) {
        peaks.push((key, v.rec(CLASS_PEAK, key)?.reference(FIELD_PEAK_RANGE)));
    }
    Ok(phase3_only(&ranges, &BTreeSet::new(), peaks)
        .into_iter()
        .map(|(range, peaks)| Unplaced {
            range,
            name: v.name("range", range),
            peaks: peaks.into_iter().map(|p| (p, v.name("peak", p))).collect(),
        })
        .collect())
}

pub(crate) enum Packages<'a> {
    None,
    Mounted,
    One(&'a Package<'a>),
}

pub(crate) struct Package<'a> {
    pub added: (&'a [Collection], &'a [DecodedCollection]),
    pub change: &'a dyn Fn(&[Collection], &mut [DecodedCollection]),
}

pub(crate) fn with_layers(
    big_root: &Path,
    tuner: Option<&TunerVault>,
    dlc: Vec<PathBuf>,
    packages: Packages<'_>,
) -> Result<Vec<Unplaced>> {
    let mounted = matches!(packages, Packages::Mounted);
    let one = match packages {
        Packages::One(p) => Some(p),
        Packages::None | Packages::Mounted => None,
    };
    let layers = Layers {
        tuner: tuner.map(|t| Arc::new(t.clone())),
        dlc,
        packages: mounted,
        route: mounted,
        classes: Some(CLASSES),
        added: one.map(|p| p.added),
        change: one.map(|p| p.change),
    };
    of_vaults(&Vaults::read_layers(big_root, &layers)?)
}

pub fn at_intake(big_root: &Path, tuner: &TunerVault, dlc: &[PathBuf]) -> Result<Vec<Unplaced>> {
    with_layers(big_root, Some(tuner), ssx_rules::vault_db::delta_vaults_of(dlc, big_root), Packages::None)
}

pub fn at_load(big_root: &Path, tuner: &TunerVault) -> Result<Vec<Unplaced>> {
    with_layers(big_root, Some(tuner), ssx_rules::vault_db::dlc_delta_vaults(big_root), Packages::Mounted)
}

pub(crate) fn with_package(big_root: &Path, dlc: &[PathBuf], package: Option<&Package<'_>>) -> Result<Vec<Unplaced>> {
    let packages = package.map_or(Packages::None, Packages::One);
    with_layers(big_root, None, ssx_rules::vault_db::delta_vaults_of(dlc, big_root), packages)
}

#[cfg(test)]
pub(crate) mod fixtures {
    use std::path::PathBuf;

    use ssx_content::data::schema::{Class, FieldType, Scalar};
    use ssx_content::data::vault::{FieldSpec, apply};
    use ssx_formats::attrib::collection::{self, Collection, DecodedCollection};
    use ssx_formats::attrib::fixtures::{RANGE, minimal_pair, places_pair, places_schema_pair, th};
    use ssx_formats::attrib::schema::Schema;
    use ssx_formats::attrib::value::{RefSpec, ValueKind};
    use ssx_formats::attrib::{Vault, fnv1};

    pub const EARTH: u32 = fnv1(b"Earth");

    pub struct Disc(pub PathBuf);

    impl Disc {
        pub fn new(tag: &str, ranges: &[(&str, Option<&str>, Option<u32>)], peaks: &[(&str, u32)]) -> Disc {
            let root = std::env::temp_dir().join(format!("ssx-unplaced-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let dir = root.join("bootcache/data/xenon/attribdb");
            std::fs::create_dir_all(&dir).unwrap();
            let files = [
                ("attribdb_schema", places_schema_pair()),
                ("attribdb", places_pair(ranges, peaks)),
                ("ge_attribdb", minimal_pair()),
            ];
            for (stem, (vlt, bin)) in files {
                std::fs::write(dir.join(format!("{stem}.vlt")), vlt).unwrap();
                std::fs::write(dir.join(format!("{stem}.bin")), bin).unwrap();
            }
            Disc(root)
        }
    }

    impl Drop for Disc {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn decoded((vlt, bin): (Vec<u8>, Vec<u8>)) -> (Vec<Collection>, Vec<DecodedCollection>) {
        let (svlt, sbin) = places_schema_pair();
        let schema = Schema::from_vault(&Vault::parse(&svlt, &sbin).unwrap()).unwrap();
        let v = Vault::parse(&vlt, &bin).unwrap();
        let cols = collection::collections(&v).unwrap();
        let decoded = cols.iter().map(|c| c.decode(&v, &schema).unwrap()).collect();
        (cols, decoded)
    }

    pub fn changing(
        class: u32,
        key: u32,
        field: u32,
        text: &'static str,
    ) -> impl Fn(&[Collection], &mut [DecodedCollection]) {
        move |cols, decoded| {
            let spec = FieldSpec {
                key: field,
                name: format!("{field:#010x}"),
                type_hash: th(3),
                kind: ValueKind::RefSpec,
                array: false,
                ty: FieldType::Scalar(Scalar::Text { max: 64, one_of: Vec::new() }),
                class: Class::Presentation,
                source: String::new(),
                note: String::new(),
            };
            let table: toml::Table = [(spec.name.clone(), toml::Value::String(text.into()))].into_iter().collect();
            let refs = |_: u32, s: &str| match s {
                "" => Some(RefSpec { class: 0, collection: 0 }),
                _ => s.strip_prefix("range/").map(|n| RefSpec { class: RANGE, collection: fnv1(n.as_bytes()) }),
            };
            let i = cols.iter().position(|c| c.class == class && c.key == key).expect("the disc's record");
            apply(&[spec], &mut decoded[i].fields, &table, &refs).expect("the change applies");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::PoisonError;

    use ssx_formats::attrib::fixtures::{PEAK, PEAK_RANGE, RANGE, RANGE_GLOBE, places_pair};
    use ssx_formats::attrib::fnv1;

    use super::fixtures::{Disc, EARTH, changing, decoded};
    use super::*;

    fn keys(got: &[Unplaced]) -> Vec<(u32, Vec<u32>)> {
        got.iter().map(|u| (u.range, u.peaks.iter().map(|p| p.0).collect())).collect()
    }

    #[test]
    fn only_a_range_no_phase_before_made_is_phase_3s() {
        let ranges = BTreeMap::from([(1, 0xE4), (2, 0), (3, 0)]);
        let store = BTreeSet::from([3, 4]);
        let peaks = [(10, 1), (11, 2), (12, 3), (13, 4), (14, 5), (15, 0), (16, 2), (11, 2)];
        let got = phase3_only(&ranges, &store, peaks);
        assert_eq!(got, BTreeMap::from([(2, vec![11, 16]), (3, vec![12]), (5, vec![14])]));
        assert!(phase3_only(&ranges, &store, [(10, 1), (13, 4)]).is_empty());
        let one = Unplaced { range: 2, name: "off".into(), peaks: vec![(11, "p".into())] };
        assert!(
            one.sentence().contains("the range off (0x00000002) of the peak(s) p (0x0000000b)"),
            "{}",
            one.sentence()
        );
    }

    #[test]
    fn a_packages_peak_of_a_range_off_the_globe_is_phase_3s() {
        let _lock = crate::OVERLAY_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let alps = fnv1(b"alps");
        let disc = Disc::new("peak", &[("alps", None, Some(EARTH))], &[("alps_peak", alps)]);
        assert!(with_package(&disc.0, &[], None).unwrap().is_empty());
        let none = |_: &[Collection], _: &mut [DecodedCollection]| {};
        let (cols, records) = decoded(places_pair(&[], &[("pkg_peak", fnv1(b"nowhere"))]));
        let added = Package { added: (&cols, &records), change: &none };
        let got = with_package(&disc.0, &[], Some(&added)).unwrap();
        assert_eq!(keys(&got), [(fnv1(b"nowhere"), vec![fnv1(b"pkg_peak")])]);
        let change = changing(PEAK, fnv1(b"alps_peak"), PEAK_RANGE, "range/nowhere");
        let changed = Package { added: (&[], &[]), change: &change };
        let got = with_package(&disc.0, &[], Some(&changed)).unwrap();
        assert_eq!(keys(&got), [(fnv1(b"nowhere"), vec![fnv1(b"alps_peak")])]);
    }

    #[test]
    fn a_packages_range_without_its_globe_leaves_its_peaks_to_phase_3() {
        let _lock = crate::OVERLAY_TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let alps = fnv1(b"alps");
        let disc = Disc::new("range", &[("alps", None, Some(EARTH))], &[("alps_peak", alps)]);
        let change = changing(RANGE, alps, RANGE_GLOBE, "");
        let changed = Package { added: (&[], &[]), change: &change };
        let got = with_package(&disc.0, &[], Some(&changed)).unwrap();
        assert_eq!(keys(&got), [(alps, vec![fnv1(b"alps_peak")])]);
        assert_eq!((got[0].name.as_str(), got[0].peaks[0].1.as_str()), ("alps", "alps_peak"));
    }
}
