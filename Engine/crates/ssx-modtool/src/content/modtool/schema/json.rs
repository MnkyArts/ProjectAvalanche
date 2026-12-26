use serde_json::{Map, Value, json};
use ssx_content::data::{FieldSchema, FieldType, RecordSchema, Scalar};

fn scalar(s: &Scalar) -> Map<String, Value> {
    let v = match s {
        Scalar::Bool => json!({"type": "bool"}),
        Scalar::Int { min, max } => json!({"type": "int", "min": min, "max": max}),
        Scalar::IntOf(values) => json!({"type": "int", "oneOf": values}),
        Scalar::Float { min, max, f32 } => {
            json!({"type": "float", "min": min, "max": max, "bits": if *f32 { 32 } else { 64 }})
        }
        Scalar::Text { max, one_of } => json!({"type": "text", "maxBytes": max, "oneOf": one_of}),
        Scalar::Guid { classes, null: allows_null, one_of } => json!({
            "type": "guid",
            "classes": classes,
            "allowsNull": allows_null,
            "oneOf": one_of.as_ref().map(|v| v.iter().map(|g| ssx_formats::ant::Guid(*g).to_string()).collect::<Vec<_>>()),
        }),
        Scalar::Hex { max } => json!({"type": "hex", "maxBytes": max}),
        Scalar::Id(kind) => json!({"type": "id", "idKind": kind.as_str()}),
        Scalar::Fixed(why) => json!({"type": "fixed", "why": why}),
    };
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

pub fn type_keys(t: &FieldType) -> Map<String, Value> {
    match t {
        FieldType::Scalar(s) => scalar(s),
        FieldType::Tuple(items) => {
            let items: Vec<Value> = items.iter().map(|i| Value::Object(type_keys(i))).collect();
            obj(json!({"type": "tuple", "items": items}))
        }
        FieldType::List { elem, min, max, ascending } => obj(json!({
            "type": "list",
            "minItems": min,
            "maxItems": max,
            "ascending": ascending,
            "items": Value::Object(type_keys(elem)),
        })),
        FieldType::Table(rs) => obj(json!({"type": "table", "table": rs.name})),
        FieldType::Map { key, value, max } => obj(json!({
            "type": "map",
            "maxEntries": (*max != usize::MAX).then_some(*max),
            "key": Value::Object(scalar(key)),
            "value": Value::Object(type_keys(value)),
        })),
        FieldType::OneOf(alts) => {
            let of: Vec<Value> = alts.iter().map(|a| Value::Object(type_keys(a))).collect();
            obj(json!({"type": "oneOf", "of": of}))
        }
    }
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

pub fn field_row(path: &str, f: &FieldSchema, doc: &str) -> Value {
    let mut row = Map::new();
    row.insert("name".into(), json!(path));
    row.extend(type_keys(&f.ty));
    for key in ["min", "max"] {
        row.entry(key).or_insert(Value::Null);
    }
    row.entry("oneOf").or_insert(json!([]));
    row.insert("class".into(), json!(f.class.as_str()));
    row.insert("optional".into(), json!(f.optional));
    row.insert("text".into(), json!(f.ty.to_string()));
    row.insert("source".into(), json!(f.source));
    row.insert("note".into(), json!(f.note));
    row.insert("doc".into(), json!(doc));
    Value::Object(row)
}

pub fn fields(rs: &RecordSchema, doc: &str) -> Vec<Value> {
    rs.flat().iter().map(|(path, f)| field_row(path, f, doc)).collect()
}
