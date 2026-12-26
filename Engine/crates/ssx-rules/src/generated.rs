use crate::events::{
    EventType, FIELD_UI_DROP_AVALANCHE_SCRIPTS, FIELD_UI_DROP_EVENT_TYPE, FIELD_UI_DROP_FORCED_LOADOUT,
    FIELD_UI_DROP_GE_DROP, FIELD_UI_DROP_HUD_BODY, FIELD_UI_DROP_HUD_TITLE, FIELD_UI_DROP_MESSAGE_PARAMETER,
    FIELD_UI_DROP_NAME, FIELD_UI_DROP_PLACES, FIELD_UI_DROP_REQ_EQUIPMENT, FIELD_UI_DROP_SCRIPTS,
    FIELD_UI_DROP_SLOT_COUNTS, FIELD_UI_DROP_TARGETS, FIELD_UI_DROP_TYPE, UiDropRecord,
};

pub const DROP_TYPE: i32 = 3;

pub const LAYOUT_FIELDS: [u32; 6] = [
    FIELD_UI_DROP_NAME,
    FIELD_UI_DROP_GE_DROP,
    FIELD_UI_DROP_EVENT_TYPE,
    FIELD_UI_DROP_HUD_TITLE,
    FIELD_UI_DROP_HUD_BODY,
    FIELD_UI_DROP_TYPE,
];

pub const TABLE_FIELDS: [u32; 8] = [
    FIELD_UI_DROP_SCRIPTS,
    FIELD_UI_DROP_AVALANCHE_SCRIPTS,
    FIELD_UI_DROP_REQ_EQUIPMENT,
    FIELD_UI_DROP_FORCED_LOADOUT,
    FIELD_UI_DROP_SLOT_COUNTS,
    FIELD_UI_DROP_MESSAGE_PARAMETER,
    FIELD_UI_DROP_PLACES,
    FIELD_UI_DROP_TARGETS,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SetupFields {
    pub helicopter: u32,
    pub peak: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeneratedDrop {
    pub record: UiDropRecord,
    pub setup: SetupFields,
}

fn hex(key: u32) -> String {
    format!("{key:08x}")
}

pub fn blank(key: u32) -> UiDropRecord {
    UiDropRecord {
        name: hex(key),
        key,
        drop_key: 0,
        event_type: EventType::from_raw(0),
        scripts: Vec::new(),
        avalanche_scripts: Vec::new(),
        required_equipment: Vec::new(),
        forced: [0; 6],
        slot_counts: None,
        title: None,
        body: None,
        parameter: 0,
        kind: 0,
        places: None,
        goal: None,
    }
}

pub fn layout_copy(key: u32, template: Option<&UiDropRecord>) -> UiDropRecord {
    let empty = blank(key);
    let Some(t) = template else { return empty };
    let mut r = t.clone();
    r.key = key;
    if t.name == hex(t.key) {
        r.name = hex(key);
    }
    for f in TABLE_FIELDS {
        copy_table_field(&mut r, &empty, f);
    }
    r
}

pub fn copy_table_field(dst: &mut UiDropRecord, src: &UiDropRecord, field: u32) {
    match field {
        FIELD_UI_DROP_SCRIPTS => dst.scripts.clone_from(&src.scripts),
        FIELD_UI_DROP_AVALANCHE_SCRIPTS => dst.avalanche_scripts.clone_from(&src.avalanche_scripts),
        FIELD_UI_DROP_REQ_EQUIPMENT => dst.required_equipment.clone_from(&src.required_equipment),
        FIELD_UI_DROP_FORCED_LOADOUT => dst.forced = src.forced,
        FIELD_UI_DROP_SLOT_COUNTS => dst.slot_counts = src.slot_counts,
        FIELD_UI_DROP_MESSAGE_PARAMETER => dst.parameter = src.parameter,
        FIELD_UI_DROP_PLACES => dst.places = src.places,
        FIELD_UI_DROP_TARGETS => dst.goal = src.goal,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> UiDropRecord {
        UiDropRecord {
            name: "exp_rockies_whitehorn_drop_1_race".into(),
            key: 0x11A9_EAB2,
            drop_key: 0x89E6_E133,
            event_type: Some(EventType::RaceGhosts),
            scripts: vec!["eventtype_race_ghosts.lua".into()],
            avalanche_scripts: vec!["common/avalanche/avalanche_default.lua".into()],
            required_equipment: vec![3],
            forced: [0, 0, 0, 0, 0, 0x405D_C1D5],
            slot_counts: Some([1, 1, 3, 1, 1]),
            title: Some("TXT_DROP_GOAL_TITLE_EXP_1".into()),
            body: Some("TXT_DROP_GOAL_BODY_EXP_1".into()),
            parameter: 7,
            kind: 0,
            places: Some(1),
            goal: Some(500_000),
        }
    }

    #[test]
    fn the_layout_copy_takes_the_layout_alone() {
        let t = template();
        let r = layout_copy(0xBBDB_ABA1, Some(&t));
        assert_eq!((r.key, r.name.as_str(), r.drop_key), (0xBBDB_ABA1, t.name.as_str(), t.drop_key));
        assert_eq!((r.event_type, &r.title, &r.body, r.kind), (t.event_type, &t.title, &t.body, t.kind));
        assert_eq!(r.scripts, Vec::<String>::new());
        assert_eq!((r.forced, r.slot_counts, r.parameter, r.places, r.goal), ([0; 6], None, 0, None, None));
        let unnamed = UiDropRecord { name: hex(t.key), ..t };
        assert_eq!(layout_copy(0xBBDB_ABA1, Some(&unnamed)).name, "bbdbaba1");
        assert_eq!(layout_copy(0xBBDB_ABA1, None), blank(0xBBDB_ABA1));
    }

    #[test]
    fn each_table_field_copies() {
        let t = template();
        let mut r = blank(1);
        for f in TABLE_FIELDS {
            copy_table_field(&mut r, &t, f);
        }
        let want = UiDropRecord {
            name: hex(1),
            key: 1,
            drop_key: 0,
            event_type: EventType::from_raw(0),
            title: None,
            body: None,
            kind: 0,
            ..t.clone()
        };
        assert_eq!(r, want);
        for f in LAYOUT_FIELDS {
            let mut b = blank(1);
            copy_table_field(&mut b, &t, f);
            assert_eq!(b, blank(1), "{f:#010x}");
        }
    }
}
