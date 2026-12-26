use serde_json::{Value, json};
use ssx_content::Kind;
use ssx_content::data::{Class, FieldSchema, FieldType, RecordSchema, Scalar};
use ssx_content::particles as p;
use ssx_content::shader::HookFamily;
use ssx_formats::lynx_schema::{self, ParamType};

use super::Described;

fn field(ty: FieldType, class: Class, source: &str, optional: bool) -> FieldSchema {
    FieldSchema { ty, class, source: source.into(), note: String::new(), optional }
}

fn text(max: usize) -> FieldType {
    FieldType::Scalar(Scalar::Text { max, one_of: Vec::new() })
}

fn float() -> FieldType {
    let m = f64::from(f32::MAX);
    FieldType::Scalar(Scalar::Float { min: -m, max: m, f32: true })
}

fn list(elem: FieldType, max: usize) -> FieldType {
    FieldType::List { elem: Box::new(elem), min: 0, max, ascending: false }
}

fn value_type(name: &str, ty: ParamType) -> Option<FieldType> {
    Some(match ty {
        ParamType::Bool => FieldType::Scalar(Scalar::Bool),
        ParamType::Int => FieldType::Scalar(Scalar::Int { min: i64::from(i32::MIN), max: i64::from(i32::MAX) }),
        ParamType::Float => float(),
        ParamType::Vector2 => FieldType::Tuple(vec![float(); 2]),
        ParamType::Vector3 => FieldType::Tuple(vec![float(); 3]),
        ParamType::Vector4 => {
            let (lo, hi) = p::VECTOR4_LEN.into_inner();
            FieldType::List { elem: Box::new(float()), min: lo, max: hi, ascending: false }
        }
        ParamType::Reference => text(p::REFERENCE_BYTES),
        ParamType::String64 if name == p::TEXTURE_PARAMETER => FieldType::Scalar(Scalar::Id(Kind::Texture)),
        ParamType::String64 => text(p::NAME_BYTES),
        ParamType::Matrix33 | ParamType::Matrix44 => return None,
    })
}

fn parameters() -> FieldType {
    let name = text(p::NAME_BYTES);
    let index = FieldType::Scalar(Scalar::Int { min: 0, max: i64::from(p::MAX_INDEX) });
    let value = FieldType::OneOf(
        [ParamType::Bool, ParamType::Int, ParamType::Float, ParamType::Vector2, ParamType::Vector3, ParamType::Vector4]
            .into_iter()
            .chain([ParamType::String64])
            .filter_map(|t| value_type("", t))
            .collect(),
    );
    let forms = vec![
        FieldType::Tuple(vec![name.clone(), value.clone()]),
        FieldType::Tuple(vec![name.clone(), index.clone(), value.clone()]),
        FieldType::Tuple(vec![name, index.clone(), value, index]),
    ];
    list(FieldType::OneOf(forms), p::MAX_PARAMETERS)
}

fn table(name: &str, keys: &[&str], typed: Vec<(&str, FieldSchema)>) -> RecordSchema {
    let mut rs = RecordSchema::new(name);
    for k in keys {
        let f = typed.iter().find(|(t, _)| t == k).map(|(_, f)| f.clone());
        let f = f
            .unwrap_or_else(|| field(FieldType::Scalar(Scalar::Fixed("not described")), Class::Presentation, "", true));
        rs.fields.insert(k.to_string(), f);
    }
    rs
}

pub fn system() -> RecordSchema {
    let pr = Class::Presentation;
    let name = |source| field(text(p::NAME_BYTES), pr, source, false);
    let params = || field(parameters(), pr, "the element's class's parameters", true);
    let actions: Vec<String> =
        lynx_schema::CLASSES.iter().filter(|c| c.vtable.is_some()).map(|c| c.name.to_string()).collect();
    let state = table("state", &p::STATE_KEYS, vec![("id", name("the state's id")), ("parameters", params())]);
    let action = table(
        "action",
        &p::ACTION_KEYS,
        vec![
            (
                "class",
                field(FieldType::Scalar(Scalar::Text { max: 63, one_of: actions }), pr, "an action class", false),
            ),
            ("instance", field(text(p::NAME_BYTES), pr, "", true)),
            ("name", field(text(p::NAME_BYTES), pr, "", true)),
            ("parameters", params()),
            ("state", field(list(FieldType::Table(Box::new(state)), p::MAX_STATES), pr, "", true)),
        ],
    );
    let group = table(
        "group",
        &p::GROUP_KEYS,
        vec![
            ("name", name("the group's name")),
            ("parameters", params()),
            ("action", field(list(FieldType::Table(Box::new(action)), p::MAX_ACTIONS), pr, "", true)),
        ],
    );
    let effect = table(
        "effect",
        &p::EFFECT_KEYS,
        vec![
            ("name", name("the effect's name")),
            ("parameters", params()),
            ("group", field(list(FieldType::Table(Box::new(group)), p::MAX_GROUPS), pr, "", true)),
        ],
    );
    let effects = FieldType::List {
        elem: Box::new(FieldType::Table(Box::new(effect))),
        min: 1,
        max: p::MAX_EFFECTS,
        ascending: false,
    };
    let hook_class =
        if crate::content::view::view_hook(HookFamily::Particles) { Class::View } else { Class::Presentation };
    table(
        "particles.toml (a system)",
        &p::SYSTEM_KEYS,
        vec![
            ("version", field(text(p::NAME_BYTES), pr, "", true)),
            ("effect", field(effects, pr, "the system's effects", false)),
            (
                ssx_content::shader::SHADER_KEY,
                field(text(ssx_content::path::MAX_PATH_LEN), hook_class, "a .wgsl file of the package", true),
            ),
        ],
    )
}

pub fn class_parameters() -> Vec<(RecordSchema, Vec<&'static str>)> {
    lynx_schema::CLASSES
        .iter()
        .map(|c| {
            let mut rs = RecordSchema::new(&format!("parameters of {}", c.name));
            let mut refused = Vec::new();
            for param in c.params {
                let Some(ty) = value_type(param.name, param.ty) else {
                    refused.push(param.name);
                    continue;
                };
                let mut f = field(ty, Class::Presentation, "the class's table (lynx_schema)", true);
                f.note = format!("default {:?}; elements in the class's table: {}", param.default, param.max_count);
                rs.fields.insert(param.name.to_string(), f);
            }
            (rs, refused)
        })
        .collect()
}

pub fn spray() -> RecordSchema {
    let pr = Class::Presentation;
    let slot = table(
        "slot",
        &p::SLOT_KEYS,
        vec![
            (
                "node",
                field(
                    text(10),
                    pr,
                    "a ge_particlenode's key as \"0x<8 hex digits>\" (required in a whole table)",
                    true,
                ),
            ),
            (
                "particles",
                field(
                    FieldType::Scalar(Scalar::Id(Kind::Particles)),
                    pr,
                    "a particle system (not a spray table)",
                    true,
                ),
            ),
            ("effect", field(text(p::NAME_BYTES), pr, "the effect in it (with particles)", true)),
        ],
    );
    let mut row = RecordSchema::new("surface");
    for kind in p::SPRAY_KINDS {
        row.fields.insert(kind.to_string(), field(FieldType::Table(Box::new(slot.clone())), pr, "", true));
    }
    let mut rs = RecordSchema::new("particles.toml (snowspray/…)");
    for surface in p::SPRAY_SURFACES {
        rs.fields.insert(surface.to_string(), field(FieldType::Table(Box::new(row.clone())), pr, "", true));
    }
    rs
}

pub fn prefixes() -> Value {
    let rows: Vec<Value> = ["b", "i", "f", "r", "s", "v2", "v3", "v", "x"]
        .iter()
        .filter_map(|p| {
            let ty = ParamType::from_name(&format!("{p}_"))?;
            Some(match value_type("", ty) {
                Some(t) => json!({"prefix": p, "type": super::json::type_keys(&t)}),
                None => {
                    json!({"prefix": p, "type": null, "refused": "a matrix: the game's loader sets none from a file"})
                }
            })
        })
        .collect();
    Value::Array(rows)
}

pub fn particles(doc: &str) -> Vec<Described> {
    let mut first = Described::of(&system(), doc);
    first.extra.insert("parameter_prefixes".into(), prefixes());
    let mut out = vec![first];
    for (rs, refused) in class_parameters() {
        let mut d = Described::of(&rs, doc);
        if !refused.is_empty() {
            d.extra.insert("refused".into(), json!(refused));
        }
        out.push(d);
    }
    out.push(Described::of(&spray(), doc));
    out
}

pub fn texture_settings(doc: &str) -> Vec<Described> {
    let mut d = Described::of(&ssx_content::data::kinds::texture_settings(), doc);
    let formats = Kind::Texture.formats().join(", ");
    d.key = Some(
        json!({"type": "text", "rule": format!("a file name of this folder (no `/`) with a texture extension: {formats}")}),
    );
    vec![d]
}

pub fn music_control(doc: &str) -> Vec<Described> {
    let mut d = Described::of(&ssx_content::data::kinds::music_action(), doc);
    let (lo, hi) = ssx_content::audio::CONTROL_LEVELS.into_inner();
    d.key = Some(
        json!({"type": "int", "min": lo, "max": hi, "rule": "the control level the game sets: the nearest at or below applies"}),
    );
    vec![d]
}

pub fn render_recipe(doc: &str) -> Vec<Described> {
    let mut d = Described::of(&ssx_content::data::kinds::render_recipe(), doc);
    d.key = Some(json!({
        "type": "text",
        "rule": "under [override]: a texture id, or `<namespace>:texture/<path pattern>` (`*`, `?`, `[…]`, `**`) that \
                 matches at least one texture; a texture of the game or of another package",
    }));
    vec![d]
}

#[cfg(feature = "shader")]
pub fn hooks(doc: &str) -> anyhow::Result<Vec<Described>> {
    let limits = ssx_content::shader::Limits::default();
    let caps = json!({
        "bytes": limits.max_bytes,
        "loop_trips": limits.max_trips,
        "operations": limits.max_operations,
        "texture_reads": limits.max_texture_reads,
        "frame_bytes": limits.max_frame_bytes,
        "value_bytes": limits.max_value_bytes,
    });
    let mut out = Vec::new();
    for family in ssx_content::shader::HOOK_FAMILIES {
        let mut fields = Vec::new();
        for t in ssx_content::shader::interface::interface(family).map_err(anyhow::Error::msg)? {
            let view = crate::content::view::view_hook(family)
                || (t.name == "VertexIn" && crate::content::view::view_vertex_hook(family));
            let class = if view { Class::View } else { Class::Presentation };
            for m in t.members {
                fields.push(json!({
                    "name": format!("{}.{}", t.name, m.name),
                    "type": m.ty,
                    "min": Value::Null,
                    "max": Value::Null,
                    "oneOf": [],
                    "class": class.as_str(),
                    "optional": false,
                    "text": format!("WGSL {}", m.ty),
                    "source": format!("{}_types.wgsl", family.as_str()),
                    "note": m.doc,
                    "doc": doc,
                }));
            }
        }
        let mut extra = serde_json::Map::new();
        extra.insert("family".into(), json!(family.as_str()));
        extra.insert("surface".into(), json!(family.surface_signature()));
        let vertex = family.has_vertex().then_some(ssx_content::shader::VERTEX_SIGNATURE);
        extra.insert("vertex".into(), json!(vertex));
        extra.insert("may_discard".into(), json!(family.may_discard()));
        extra.insert("caps".into(), caps.clone());
        out.push(Described {
            name: format!("{} hook interface", family.as_str()),
            ids: Vec::new(),
            key: None,
            fields,
            extra,
        });
    }
    Ok(out)
}

#[cfg(not(feature = "shader"))]
pub fn hooks(_doc: &str) -> anyhow::Result<Vec<Described>> {
    anyhow::bail!("the hook interfaces are read by naga: this build has no `shader` feature")
}
