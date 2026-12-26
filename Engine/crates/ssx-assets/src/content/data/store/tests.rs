use super::*;
use ssx_formats::attrib::value::ValueKind;

#[test]
fn the_info_fields_are_the_readers() {
    let info: BTreeSet<u32> = FIELDS.iter().filter(|d| d.part == Part::Info).map(|d| d.key).collect();
    let mut read: BTreeSet<u32> = crate::career::data::STORE_INFO_KEYS.into_iter().collect();
    read.extend([0x69BB_AD40, 0x665F_A517, 0x446D_D69D, 0x2CDB_E895]);
    assert_eq!(info, read);
    let all: BTreeSet<u32> = FIELDS.iter().map(|d| d.key).collect();
    assert_eq!(all.len(), FIELDS.len());
}

#[test]
fn the_template_fields_are_the_readers() {
    let template: BTreeSet<u32> = FIELDS.iter().filter(|d| d.part == Part::Template).map(|d| d.key).collect();
    let read: BTreeSet<u32> = [
        0xCE9C_0603,
        0x972C_8CB2,
        0x0A78_9FA7,
        0xB862_10C3,
        0x2E98_BC3F,
        0xE120_8475,
        0x5CAD_E5A0,
        0xDEF5_B19A,
        0xEC0D_8C05,
        0x57CE_9BD3,
        0xD867_E313,
        0x20BF_EB89,
        0xB251_4A1A,
    ]
    .into_iter()
    .collect();
    assert_eq!(template, read);
    let group: Vec<u32> = FIELDS.iter().filter(|d| d.part == Part::Group).map(|d| d.key).collect();
    assert_eq!(group, [MEMBERS]);
    for d in &FIELDS {
        if let Some((min, max)) = d.count {
            assert!(min <= max && max <= ssx_content::limits::MAX_LIST, "0x{:08x}", d.key);
        }
    }
}

#[test]
fn field_types_follow_the_layout() {
    use ssx_content::data::schema::{FieldType, Scalar};
    let by = |key: u32| FIELDS.iter().find(|d| d.key == key).unwrap();
    match fields::field_type(by(0x1FEF_6756), &[]) {
        FieldType::List { elem, min: 1, max: 51, .. } => {
            assert!(matches!(*elem, FieldType::Tuple(ref t) if t.len() == 2))
        }
        t => panic!("{t:?}"),
    }
    match fields::field_type(by(0x446D_D69D), &[]) {
        FieldType::List { elem, .. } => assert!(matches!(*elem, FieldType::Tuple(ref t) if t.len() == 5)),
        t => panic!("{t:?}"),
    }
    let groups = fields::field_type(by(0x1A3F_D5C3), &["equipment/0x155da562".to_string()]);
    match groups {
        FieldType::List { elem, min: 5, max: 5, .. } => {
            assert!(matches!(*elem, FieldType::Scalar(Scalar::Text { ref one_of, .. }) if one_of.len() == 1))
        }
        t => panic!("{t:?}"),
    }
}

fn hand_store() -> DiscStore {
    let field = |key: u32, name: &str| StoreField {
        key,
        name: name.to_string(),
        type_hash: 0,
        kind: ValueKind::ClassRefSpec(CLASS_EQUIPMENT),
        layout: fields::Layout::Ref,
        array: true,
    };
    let mut records = vec![("info".to_string(), INFO, Part::Info), ("template/t".to_string(), 0x7000, Part::Template)];
    records.extend((0..5u32).map(|k| (format!("template/g{k}"), 0x6000 + k, Part::Group)));
    let by_path = records.iter().map(|(p, key, part)| (p.clone(), (*key, *part))).collect();
    let index = records.iter().enumerate().map(|(i, (_, key, _))| ((CLASS_EQUIPMENT, *key), i)).collect();
    let names: BTreeMap<(u32, u32), String> = records
        .iter()
        .filter_map(|(p, key, _)| {
            Some(((CLASS_EQUIPMENT, *key), format!("equipment/{}", p.strip_prefix("template/")?)))
        })
        .collect();
    let ref_keys = names.iter().map(|(&(class, collection), n)| (n.clone(), RefSpec { class, collection })).collect();
    DiscStore {
        by_path,
        fields: vec![(Part::Info, field(GROUPS, "groups")), (Part::Group, field(MEMBERS, "members"))],
        targets: BTreeMap::new(),
        cols: Vec::new(),
        decoded: Vec::new(),
        index,
        ref_names: names,
        ref_keys,
    }
}

fn table(field: &str, refs: &[&str]) -> toml::Table {
    let list = refs.iter().map(|r| toml::Value::String((*r).to_string())).collect();
    toml::Table::from_iter([(field.to_string(), toml::Value::Array(list))])
}

#[test]
fn every_kind_keeps_a_row_in_its_template_group() {
    let s = hand_store();
    let id = |path: &str| ContentId::new(ssx_content::BASE_NAMESPACE, Kind::Store, path).expect("an id");
    let groups = ["equipment/g0", "equipment/g1", "equipment/g2", "equipment/g3", "equipment/g4"];
    assert_eq!(s.rules(&id("info"), &table("groups", &groups)), Vec::new());
    assert_eq!(s.rules(&id("template/g2"), &table("members", &["equipment/t"])), Vec::new());
    assert_eq!(s.rules(&id("template/g2"), &toml::Table::new()), Vec::new(), "a patch of other fields");
    let empty = s.rules(&id("template/g2"), &table("members", &[]));
    assert_eq!(empty.iter().map(|(at, _)| at.as_str()).collect::<Vec<_>>(), ["members"]);
    assert!(empty[0].1.contains("no templates"), "{empty:?}");
    let mut named = groups;
    named[1] = "equipment/t";
    let wrong = s.rules(&id("info"), &table("groups", &named));
    assert_eq!(wrong.iter().map(|(at, _)| at.as_str()).collect::<Vec<_>>(), ["groups[1]"]);
    assert!(wrong[0].1.contains("equipment/t is a store template") && wrong[0].1.contains("boards"), "{wrong:?}");
    named[1] = "equipment/g0";
    assert_eq!(s.rules(&id("info"), &table("groups", &named)), Vec::new());
}
