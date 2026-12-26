mod generate;
mod json;

#[cfg(test)]
mod tests;

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use ssx_content::Kind;
use ssx_content::data::RecordSchema;

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct SchemaKind {
    pub name: &'static str,
    pub doc: &'static str,
    pub disc: bool,
    pub what: &'static str,
}

const fn k(name: &'static str, doc: &'static str, disc: bool, what: &'static str) -> SchemaKind {
    SchemaKind { name, doc, disc, what }
}

pub const KINDS: [SchemaKind; 41] = [
    k("tuning", "content.md#21.3", true, "the tuning bundle's records (one schema per group of records alike)"),
    k("scoring", "content.md#21.3", true, "the scoring bundle's records"),
    k("camera", "content.md#21.14", true, "the camera's presets"),
    k("event", "content.md#21.4", true, "a ui_drop's event record"),
    k("drop", "content.md#21.4", true, "a ui_drop's drop record"),
    k("store", "content.md#21.11", true, "the store's info, templates and groups"),
    k("peak", "content.md#21.12", true, "a peak of the globe"),
    k("range", "content.md#21.12", true, "a range of the globe"),
    k("material", "content.md#13.5", false, "material.toml, one schema per family"),
    k("object", "content.md#13.7", false, "object.toml with its [rigid_body]"),
    k("lighting", "content.md#15.2", true, "lighting.toml: the disc presets' fields and the port's"),
    k("postfx", "content.md#15.3", true, "postfx.toml: the disc presets' fields and the port's"),
    k("particles", "content.md#15.4", false, "particles.toml: a system, each class's parameters, a spray table"),
    k("sky", "content.md#15.1", false, "sky.toml"),
    k("character", "content.md#17.4", false, "character.toml"),
    k("gear", "content.md#17.5", false, "gear.toml"),
    k("board", "content.md#17.5", false, "board.toml"),
    k("marker", "content.md#19.2", false, "marker.toml"),
    k("map", "content.md#22.3", false, "map.toml"),
    k("anim", "content.md#23.3", false, "anim.toml"),
    k("trick", "content.md#25.3", false, "trick.toml"),
    k("gamemode", "content.md#26.2", false, "gamemode.toml"),
    k("textures", "content.md#8.2", false, "textures.toml: one table per image file of its folder"),
    k("music", "content.md#16.3", false, "music.toml: a playlist and its songs, or a single song"),
    k("music-control", "content.md#16.3", false, "music.toml's [control]: an action per control level"),
    k("shader-hooks", "content.md#15.6", false, "each hook family's interface types, signatures and caps"),
    k("render-recipe", "content.md#33.1", false, "[override.\"<texture>\".render]: a rendered texture's recipe"),
    k("loading_tip", "content.md#21.18", true, "a loading screen's tip"),
    k("loading_tip_choosers", "content.md#21.18", true, "a loading tip chooser's lists"),
    k("tutorial", "content.md#21.18", true, "a front-end hint (the tutorial class)"),
    k("bot_catchup", "content.md#21.18", true, "a rival's catch-up curve"),
    k("explorerewards", "content.md#21.18", true, "an Explore tier's credits"),
    k("globe", "content.md#21.18", true, "the front end's globe"),
    k("ripple", "content.md#21.18", true, "the terrain's landing ripple"),
    k("helicopter", "content.md#21.18", true, "a drop's helicopter (its name picks the intro's banks)"),
    k("audio_game_info", "content.md#21.18", true, "an audio game info (banks, speech)"),
    k("audio_tuning", "content.md#21.18", true, "the audio tuning (the board's, speech's and music's timings)"),
    k("audio_3d_settings", "content.md#21.18", true, "a 3D sound emitter's or listener's settings"),
    k("postfx_layers", "content.md#21.18", true, "a post-FX layer's blend priority"),
    k("weather", "content.md#21.18", true, "the weather manager's default preset"),
    k("fe_trickhud", "content.md#21.18", true, "the trick HUD's (Super) Tricky warning time"),
];

pub fn kind(name: &str) -> Result<SchemaKind> {
    match KINDS.iter().find(|k| k.name == name) {
        Some(k) => Ok(*k),
        None => {
            let names: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
            bail!("{}: the kinds are {}", ssx_core::text::quoted(name), names.join(", "))
        }
    }
}

pub struct Described {
    pub name: String,
    pub ids: Vec<String>,
    pub key: Option<Value>,
    pub fields: Vec<Value>,
    pub extra: serde_json::Map<String, Value>,
}

impl Described {
    fn of(rs: &RecordSchema, doc: &str) -> Described {
        Described {
            name: rs.name.clone(),
            ids: Vec::new(),
            key: None,
            fields: json::fields(rs, doc),
            extra: serde_json::Map::new(),
        }
    }
}

type SchemaOf = dyn Fn(&ssx_content::ContentId) -> Option<RecordSchema>;

fn disc_records(kind: Kind, data: &Path, doc: &str) -> Result<Vec<Described>> {
    use crate::content::data::{events::DiscEvents, places::DiscPlaces, store::DiscStore, tuning::DiscTuning};
    let big = crate::setup::big_root(data);
    let ids = crate::content::catalogue(&crate::content::DataDirs { big: &big, disc: &data.join("disc") }, Some(kind))?;
    let of: Box<SchemaOf> = match kind {
        Kind::Tuning | Kind::Scoring | Kind::Camera => {
            let t = DiscTuning::load(&big)?;
            Box::new(move |id| t.schema_of(id))
        }
        Kind::Store => {
            let s = DiscStore::load(&big)?;
            Box::new(move |id| s.schema_of(id))
        }
        Kind::Peak | Kind::Range => {
            let p = DiscPlaces::load(&big)?;
            Box::new(move |id| p.schema_of(id))
        }
        Kind::Vault(_) => {
            let v = crate::content::data::vault_records::DiscVaultRecords::load(&big)?;
            Box::new(move |id| v.schema_of(id))
        }
        _ => {
            let e = DiscEvents::load(&big)?;
            Box::new(move |id| e.schema_of(id))
        }
    };
    let mut out: Vec<Described> = Vec::new();
    for (id, _) in &ids.rows {
        let rs = of(id).with_context(|| format!("{id}: the disc has no schema for it"))?;
        let d = Described::of(&rs, doc);
        match out.iter_mut().find(|o| o.name == d.name && o.fields == d.fields) {
            Some(o) => o.ids.push(id.to_string()),
            None => out.push(Described { ids: vec![id.to_string()], ..d }),
        }
    }
    if out.is_empty() {
        bail!("the disc has no {kind} record");
    }
    Ok(out)
}

pub fn schemas(kind: &SchemaKind, data: &Path) -> Result<Vec<Described>> {
    let doc = kind.doc;
    let one = |rs: RecordSchema| vec![Described::of(&rs, doc)];
    Ok(match kind.name {
        "tuning" | "scoring" | "camera" | "event" | "drop" | "store" | "peak" | "range" => {
            disc_records(Kind::parse(kind.name).context("a data kind")?, data, doc)?
        }
        name if matches!(Kind::parse(name), Some(Kind::Vault(_))) => {
            disc_records(Kind::parse(name).context("a data kind")?, data, doc)?
        }
        "lighting" => {
            let content = crate::content::GameContent::of(&crate::setup::big_root(data));
            one(crate::content::data::kinds::lighting(&content).map_err(anyhow::Error::msg)?)
        }
        "postfx" => one(crate::content::data::kinds::postfx(&crate::setup::big_root(data))?),
        "material" => ssx_content::material::Family::ALL
            .iter()
            .map(|f| Described::of(&crate::content::data::kinds::material(*f), doc))
            .collect(),
        "object" => one(ssx_content::data::kinds::object()),
        "sky" => one(ssx_content::data::kinds::sky()),
        "character" => one(ssx_content::data::kinds::character()),
        "gear" => one(ssx_content::data::kinds::item(false)),
        "board" => one(ssx_content::data::kinds::item(true)),
        "marker" => one(ssx_content::data::kinds::marker()),
        "map" => one(ssx_content::data::kinds::map()),
        "anim" => one(ssx_content::data::kinds::anim()),
        "trick" => one(ssx_content::data::kinds::trick()),
        "gamemode" => one(ssx_content::data::kinds::gamemode()),
        "particles" => generate::particles(doc),
        "textures" => generate::texture_settings(doc),
        "music" => vec![
            Described::of(&ssx_content::data::kinds::music_playlist(), doc),
            Described::of(&ssx_content::data::kinds::music_song(), doc),
        ],
        "music-control" => generate::music_control(doc),
        "shader-hooks" => generate::hooks(doc)?,
        "render-recipe" => generate::render_recipe(doc),
        other => bail!("{other}: no schema"),
    })
}

pub fn document(kind: &SchemaKind, data: &Path) -> Result<Value> {
    let schemas: Vec<Value> = schemas(kind, data)?
        .into_iter()
        .map(|d| {
            let mut o = serde_json::Map::new();
            o.insert("name".into(), json!(d.name));
            if !d.ids.is_empty() {
                o.insert("ids".into(), json!(d.ids));
            }
            if let Some(key) = d.key {
                o.insert("key".into(), key);
            }
            o.extend(d.extra);
            o.insert("fields".into(), Value::Array(d.fields));
            Value::Object(o)
        })
        .collect();
    Ok(json!({"version": SCHEMA_VERSION, "kind": kind.name, "doc": kind.doc, "schemas": schemas}))
}

pub fn list_json() -> Value {
    let kinds: Vec<Value> =
        KINDS.iter().map(|k| json!({"kind": k.name, "doc": k.doc, "data": k.disc, "what": k.what})).collect();
    json!({"version": SCHEMA_VERSION, "kinds": kinds})
}

pub fn human_lines(doc: &Value) -> Vec<String> {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut out = vec![format!("{} ({})", s(&doc["kind"]), s(&doc["doc"]))];
    for schema in doc["schemas"].as_array().into_iter().flatten() {
        let ids = schema["ids"].as_array().map_or(String::new(), |a| format!(" — {} ids", a.len()));
        out.push(format!("  {}{ids}", s(&schema["name"])));
        for f in schema["fields"].as_array().into_iter().flatten() {
            let ty = if f["text"].as_str().is_some_and(|t| !t.is_empty()) { s(&f["text"]) } else { s(&f["type"]) };
            let optional = if f["optional"].as_bool() == Some(true) { ", optional" } else { "" };
            let source = s(&f["source"]);
            let source = if source.is_empty() { String::new() } else { format!(" — {source}") };
            out.push(format!("    {}: {ty} ({}{optional}){source}", s(&f["name"]), s(&f["class"])));
        }
    }
    out
}

pub fn list_lines() -> Vec<String> {
    KINDS.iter().map(|k| format!("{}\t{}\t{}\t{}", k.name, k.doc, if k.disc { "data" } else { "-" }, k.what)).collect()
}
