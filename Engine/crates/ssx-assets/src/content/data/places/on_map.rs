use std::collections::BTreeSet;

use ssx_content::ContentId;
use ssx_content::data::schema::{Class, FieldSchema, FieldType, RecordSchema, Scalar};
use ssx_formats::attrib::fnv1;

use crate::content::data::event_fields as ef;

pub fn map_drop_key(id: &ContentId) -> u32 {
    fnv1(id.to_string().as_bytes())
}

pub fn ghost_key(id: &ContentId) -> u32 {
    fnv1(id.to_string().as_bytes())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapFacts {
    pub starts: usize,
    pub base_ge_drop: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GhostFacts {
    pub hash: ssx_content::ContentHash,
    pub first: [f32; 3],
}

// PORT(choice): a package replay racing on a disc ge_drop starts its run at most 33.18 m from the start slot its row
// names: the disc's 710 rival rows start 1.37 to 33.18 m from theirs (newzeal0903's ghost 517221778 the farthest,
// median 11.5 m; round modevents2's measure of every row's first POSI sample against its slot, and round
// rnghostfix1's of the first GMPY trajectory point, the racer's place, the same on all 710). The console's rivals are
// the disc's and the DLC's.
pub const MAX_FIRST_SAMPLE_FROM_SLOT: f32 = 33.18;

const STARTING_IDX: usize = 0;
const GHOST_ID: usize = 1;
const END_POSITION: [usize; 3] = [7, 8, 9];

pub fn map_row_schema(mut row: RecordSchema, starts: usize, ghosts: &BTreeSet<i64>) -> RecordSchema {
    let set = |row: &mut RecordSchema, col: usize, ty: Scalar, source: String| {
        if let Some(f) = row.fields.get_mut(ef::RIVAL_COLUMNS[col]) {
            (f.ty, f.source) = (FieldType::Scalar(ty), source);
        }
    };
    let slots = (0..starts as i64).collect();
    set(&mut row, STARTING_IDX, Scalar::IntOf(slots), format!("one of the map's {starts} spawns (its start slots)"));
    let ids = ghosts.iter().copied().collect();
    let source = "a replay of the package (`<ns>:ghost/<path>`) or, on a layout, of its base drop's disc rivals".into();
    set(&mut row, GHOST_ID, Scalar::IntOf(ids), source);
    for col in END_POSITION {
        set(&mut row, col, Scalar::Int { min: 0, max: u32::MAX.into() }, "a float's word: a point on the map".into());
    }
    row
}

pub fn rivals_field(row: RecordSchema, count: usize) -> FieldSchema {
    let mut table = RecordSchema::new("rivals");
    for i in 0..count {
        let fs = FieldSchema {
            ty: FieldType::Table(Box::new(row.clone())),
            class: Class::Simulation,
            source: "a ghostdb.csv row of this ui_drop".into(),
            note: String::new(),
            optional: false,
        };
        table.fields.insert(i.to_string(), fs);
    }
    FieldSchema {
        ty: FieldType::Table(Box::new(table)),
        class: Class::Simulation,
        source: "the rivals of an event on a map (GhostManager_RivalsForDrop 0x824B6648's rows)".into(),
        note: "the rivals by row (0 first): their scores are the medal times / points".into(),
        optional: true,
    }
}

pub fn end_position_ok(row: &[i64]) -> bool {
    END_POSITION.iter().all(|&c| {
        let v = row.get(c).copied().unwrap_or(0);
        u32::try_from(v).is_ok_and(|w| {
            let x = f32::from_bits(w);
            x.is_finite() && x.abs() <= ssx_content::map::MAX_COORDINATE
        })
    })
}

pub fn start_slots_refused(event: &toml::Table, starts: usize, what: &str) -> Vec<(String, String)> {
    let Some(rivals) = event.get("rivals").and_then(toml::Value::as_table) else { return Vec::new() };
    let col = ef::RIVAL_COLUMNS[STARTING_IDX];
    let cell = |row: &toml::Value| row.as_table().and_then(|t| t.get(col)).and_then(toml::Value::as_integer);
    rivals
        .iter()
        .filter_map(|(k, row)| Some((k, cell(row)?)))
        .filter(|&(_, i)| usize::try_from(i).is_ok_and(|i| i >= starts) || i < 0)
        .map(|(k, i)| {
            let why = match starts {
                0 => format!("{i}: {what} has no start slot for a rival"),
                1 => format!("{i}: {what} has 1 start slot (0), so its rivals start in slot 0"),
                n => format!("{i}: {what} has {n} start slots (0…{})", n - 1),
            };
            (format!("rivals.{k}.{col}"), why)
        })
        .collect()
}

pub fn resolve_ghost_names(
    event: &mut toml::Table,
    resolve: &mut dyn FnMut(&ContentId) -> Result<u32, String>,
) -> Vec<(String, String)> {
    let mut why = Vec::new();
    let Some(rivals) = event.get_mut("rivals").and_then(toml::Value::as_table_mut) else { return why };
    for (k, row) in rivals.iter_mut() {
        let Some(cell) = row.as_table_mut().and_then(|t| t.get_mut(ef::RIVAL_COLUMNS[GHOST_ID])) else { continue };
        let Some(text) = cell.as_str() else { continue };
        let path = format!("rivals.{k}.ghostid");
        match text.parse::<ContentId>() {
            Ok(id) if id.kind() == ssx_content::Kind::Ghost => match resolve(&id) {
                Ok(key) => *cell = toml::Value::Integer(key.into()),
                Err(w) => why.push((path, w)),
            },
            _ => why.push((path, format!("{}: not a replay's id (<ns>:ghost/<path>)", ssx_core::text::quoted(text)))),
        }
    }
    why
}

pub fn replay_key(
    g: &ContentId,
    ns: &str,
    facts: Option<&Result<GhostFacts, String>>,
    disc: &BTreeSet<u32>,
    taken: &dyn Fn(u32) -> Option<ContentId>,
) -> Result<u32, String> {
    if g.namespace() != ns {
        return Err(format!("{g}: an added event's rivals are its own package's replays ({ns}:ghost/…)"));
    }
    match facts {
        None => return Err(format!("{g}: no replay of that id is mounted")),
        Some(Err(why)) => return Err(format!("{g}: {why}")),
        Some(Ok(_)) => {}
    }
    let k = ghost_key(g);
    if k == 0 || k == u32::MAX {
        return Err(format!("{g}: its key 0x{k:08x} (FNV-1 of its id) is a padding row's"));
    }
    if disc.contains(&k) {
        return Err(format!("{g}: its key {k} (FNV-1 of its id) is a disc replay's"));
    }
    match taken(k).filter(|o| o != g) {
        Some(o) => Err(format!("{g}: its key {k} (FNV-1 of its id) is also {o}'s")),
        None => Ok(k),
    }
}

pub fn named_ghosts(event: &toml::Table) -> Vec<ContentId> {
    let rows = event.get("rivals").and_then(toml::Value::as_table).into_iter().flat_map(|t| t.values());
    rows.filter_map(|r| r.get(ef::RIVAL_COLUMNS[GHOST_ID])?.as_str()?.parse().ok())
        .filter(|id: &ContentId| id.kind() == ssx_content::Kind::Ghost)
        .collect()
}

pub fn disc_row(rivals: FieldSchema) -> Option<RecordSchema> {
    let FieldType::Table(table) = rivals.ty else { return None };
    match &table.fields.get("0")?.ty {
        FieldType::Table(row) => Some((**row).clone()),
        _ => None,
    }
}

pub fn map_facts(content: &crate::content::GameContent, map: &ssx_content::map::Map) -> Result<MapFacts, String> {
    let base = map.toml.base.as_ref().map(|b| content.layout_base(b)).transpose().map_err(|e| format!("{e:#}"))?;
    let starts = match (&base, map.definition.spawns.len()) {
        (Some(b), 0) => {
            let drops =
                ssx_rules::locators::load_drop_starts(content.big_root(), &b.track).map_err(|e| format!("{e:#}"))?;
            drops.get(b.index).map_or(0, |d| d.slots.len())
        }
        (_, n) => n,
    };
    Ok(MapFacts { starts, base_ge_drop: base.map(|b| b.ge_drop) })
}

pub fn ghost_facts_of(file: &ssx_formats::ghost::GhostFile) -> Result<GhostFacts, String> {
    let image = file.write().map_err(|e| e.to_string())?;
    let replay = crate::ghosts::GhostReplay::from_file(0, file).map_err(|e| format!("{e:#}"))?;
    let first = replay.gmpy.samples.first().ok_or("the replay has no pose block")?.trajectory_position;
    Ok(GhostFacts { hash: ssx_content::ContentHash::of(&image), first })
}

#[cfg(test)]
mod tests;
