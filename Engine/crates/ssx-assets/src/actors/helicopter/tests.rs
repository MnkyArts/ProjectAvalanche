use std::collections::{HashMap, HashSet};

use super::*;

#[derive(Default)]
struct Table {
    collections: HashSet<(u32, u32)>,
    refs: HashMap<(u32, u32, u32), u32>,
    texts: HashMap<(u32, u32, u32), String>,
}

impl Table {
    fn reference_field(&mut self, class: u32, coll: u32, field: u32, to: u32) {
        self.collections.insert((class, coll));
        self.refs.insert((class, coll, field), to);
    }

    fn text_field(&mut self, class: u32, coll: u32, field: u32, text: &str) {
        self.collections.insert((class, coll));
        self.texts.insert((class, coll, field), text.into());
    }

    fn held(&self, class: u32, coll: u32) -> Result<()> {
        anyhow::ensure!(self.collections.contains(&(class, coll)), "collection {class:#010x}/{coll:#010x} not found");
        Ok(())
    }
}

impl DropFields for Table {
    fn holds(&self, class: u32, coll: u32) -> bool {
        self.collections.contains(&(class, coll))
    }

    fn reference(&self, class: u32, coll: u32, key: u32) -> Result<u32> {
        self.held(class, coll)?;
        Ok(self.refs.get(&(class, coll, key)).copied().unwrap_or(0))
    }

    fn text(&self, class: u32, coll: u32, key: u32) -> Result<Option<String>> {
        self.held(class, coll)?;
        Ok(self.texts.get(&(class, coll, key)).cloned())
    }
}

const GE_DROP: u32 = 0x1111_0001;
const RANGE: u32 = 0x2222_0001;
const HELI: u32 = 0x3333_0001;
const OWN_HELI: u32 = 0x3333_0002;
const DISC_DROP: u32 = 0x4444_0001;
const RUN_TIME_KEY: u32 = 0x5C43_1788;

fn database() -> Table {
    let mut t = Table::default();
    t.collections.insert((CLASS_UI_DROP, ssx_rules::quick_select::TEMPLATE));
    t.text_field(CLASS_GE_DROP, GE_DROP, FIELD_GE_DROP_PEAK, "alps_peak_1");
    t.reference_field(CLASS_PEAK, fnv1(b"alps_peak_1"), FIELD_PEAK_RANGE, RANGE);
    t.reference_field(CLASS_RANGE, RANGE, FIELD_RANGE_HELICOPTER, HELI);
    for (heli, name) in [(HELI, "red"), (OWN_HELI, "wizard"), (DEFAULT_HELICOPTER, "dragonfly")] {
        t.reference_field(CLASS_HELICOPTER, heli, FIELD_HELI_GAMEOBJECT, heli ^ 0xFFFF);
        t.text_field(CLASS_HELICOPTER, heli, FIELD_HELI_NAME, name);
    }
    t
}

#[test]
fn a_quick_select_drop_flies_its_ge_drops_range_helicopter() {
    let t = database();
    let c = choice(&t, DropRef::QuickSelect { ge_drop: GE_DROP }).unwrap();
    assert_eq!((c.key, c.source, c.peak, c.range), (HELI, HeliSource::Range, fnv1(b"alps_peak_1"), RANGE));
    assert_eq!((c.name.as_str(), c.gameobject), ("red", HELI ^ 0xFFFF));
    let by_key = choice(&t, DropRef::Vault(RUN_TIME_KEY)).unwrap_err();
    assert!(format!("{by_key:#}").contains("not found"), "{by_key:#}");
}

#[test]
fn the_drops_own_fields_come_before_its_ge_drops() {
    let mut t = database();
    t.reference_field(CLASS_UI_DROP, DISC_DROP, FIELD_UI_DROP_GE_DROP, GE_DROP);
    let c = choice(&t, DropRef::Vault(DISC_DROP)).unwrap();
    assert_eq!((c.key, c.source), (HELI, HeliSource::Range));
    t.reference_field(CLASS_UI_DROP, DISC_DROP, FIELD_UI_DROP_HELICOPTER, OWN_HELI);
    let c = choice(&t, DropRef::Vault(DISC_DROP)).unwrap();
    assert_eq!((c.key, c.source, c.range, c.name.as_str()), (OWN_HELI, HeliSource::Drop, RANGE, "wizard"));
    t.reference_field(CLASS_PEAK, 0x7777_0001, FIELD_PEAK_RANGE, 0x2222_0002);
    t.reference_field(CLASS_UI_DROP, DISC_DROP, FIELD_UI_DROP_PEAK, 0x7777_0001);
    assert_eq!(peak_range(&t, DropRef::Vault(DISC_DROP)).unwrap(), (0x7777_0001, 0x2222_0002));
    t.reference_field(CLASS_UI_DROP, ssx_rules::quick_select::TEMPLATE, FIELD_UI_DROP_HELICOPTER, OWN_HELI);
    let c = choice(&t, DropRef::QuickSelect { ge_drop: GE_DROP }).unwrap();
    assert_eq!((c.key, c.source, c.range), (OWN_HELI, HeliSource::Drop, RANGE));
}

#[test]
fn a_drop_whose_peak_or_range_names_no_helicopter_flies_the_default() {
    let mut t = database();
    let other = 0x1111_0002;
    t.text_field(CLASS_GE_DROP, other, FIELD_GE_DROP_PEAK, "");
    let c = choice(&t, DropRef::QuickSelect { ge_drop: other }).unwrap();
    assert_eq!((c.key, c.source, c.peak, c.range), (DEFAULT_HELICOPTER, HeliSource::Default, fnv1(b""), 0));
    assert_eq!(c.name, "dragonfly");
    t.reference_field(CLASS_PEAK, fnv1(b""), FIELD_PEAK_RANGE, 0x2222_0009);
    let c = choice(&t, DropRef::QuickSelect { ge_drop: other }).unwrap();
    assert_eq!((c.key, c.source, c.range), (DEFAULT_HELICOPTER, HeliSource::Default, 0x2222_0009));
    t.refs.remove(&(CLASS_RANGE, RANGE, FIELD_RANGE_HELICOPTER));
    let c = choice(&t, DropRef::QuickSelect { ge_drop: GE_DROP }).unwrap();
    assert_eq!((c.key, c.source, c.range), (DEFAULT_HELICOPTER, HeliSource::Default, RANGE));
    t.reference_field(CLASS_UI_DROP, DISC_DROP, FIELD_UI_DROP_GE_DROP, other);
    t.reference_field(CLASS_UI_DROP, DISC_DROP, FIELD_UI_DROP_HELICOPTER, OWN_HELI);
    assert_eq!(choice(&t, DropRef::Vault(DISC_DROP)).unwrap().source, HeliSource::Drop);
    let e = choice(&t, DropRef::QuickSelect { ge_drop: 0x1111_0003 }).unwrap_err();
    assert!(format!("{e:#}").contains("not found"), "{e:#}");
    t.collections.insert((CLASS_GE_DROP, 0x1111_0003));
    let e = choice(&t, DropRef::QuickSelect { ge_drop: 0x1111_0003 }).unwrap_err();
    assert!(format!("{e:#}").contains("names no peak"), "{e:#}");
}

#[test]
fn a_generated_drop_flies_by_the_fields_it_was_made_with() {
    use ssx_rules::generated::SetupFields;
    let mut t = database();
    let generated = |helicopter, peak| DropRef::Generated { setup: SetupFields { helicopter, peak }, ge_drop: GE_DROP };
    let c = choice(&t, generated(0, 0)).unwrap();
    assert_eq!((c.key, c.source, c.peak, c.range), (HELI, HeliSource::Range, fnv1(b"alps_peak_1"), RANGE));
    let c = choice(&t, generated(OWN_HELI, 0)).unwrap();
    assert_eq!((c.key, c.source, c.range, c.name.as_str()), (OWN_HELI, HeliSource::Drop, RANGE, "wizard"));
    t.reference_field(CLASS_PEAK, 0x7777_0001, FIELD_PEAK_RANGE, 0x2222_0002);
    assert_eq!(peak_range(&t, generated(0, 0x7777_0001)).unwrap(), (0x7777_0001, 0x2222_0002));
    let by_key = choice(&t, DropRef::Vault(RUN_TIME_KEY)).unwrap_err();
    assert!(format!("{by_key:#}").contains("not found"), "{by_key:#}");
}
