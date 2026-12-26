use serde_json::{Map, Value};
use ssx_content::live::view::{MAX_VIEW_PIXELS, MAX_VIEW_SIDE, Orbit};
use ssx_content::path::check_package_path;
use ssx_content::{BASE_NAMESPACE, ContentId, Kind};

use super::super::model_info::Use;

// PORT(choice): a request line is at most 64 KiB (the longest request the keys allow — two 512-byte paths, a
// 1 024-byte node path, four 256-byte ids, a 128-character id and the numbers — is under 4 KiB; the rest is room for
// white space); a longer line is refused without being parsed. The console had no preview server.
pub const MAX_LINE_BYTES: usize = 64 * 1024;
pub const MAX_ID_CHARS: usize = 128;
pub const MAX_LOD: u64 = 99;
pub const MAX_NODE_BYTES: usize = 1024;

const KEYS: [&str; 13] =
    ["id", "model", "use", "lod", "camera", "lighting", "size", "out", "entry", "material", "rider", "node", "quit"];
const CAMERA_KEYS: [&str; 4] = ["yaw", "pitch", "distance", "target"];
pub const STUDIO: &str = "studio";

#[derive(Clone, Debug, PartialEq)]
pub enum Light {
    Preset(ContentId),
    Default,
    Studio,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: Value,
    pub model: String,
    pub use_: Use,
    pub lod: usize,
    pub orbit: Orbit,
    pub light: Light,
    pub size: [u32; 2],
    pub out: String,
    pub entry: Option<ContentId>,
    pub material: Option<ContentId>,
    pub rider: Option<ContentId>,
    pub node: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Parsed {
    Request(Box<Request>),
    Quit,
    Refused { id: Value, problems: Vec<String> },
}

fn shown(s: &str) -> String {
    ssx_core::text::quoted(s).to_string()
}

fn read_id(v: Option<&Value>, problems: &mut Vec<String>) -> Value {
    match v {
        Some(Value::Number(n)) => Value::Number(n.clone()),
        Some(Value::String(s)) if s.chars().count() <= MAX_ID_CHARS && !s.chars().any(char::is_control) => {
            Value::String(s.clone())
        }
        Some(Value::String(_)) => {
            problems.push(format!("id: a string of at most {MAX_ID_CHARS} characters without control characters"));
            Value::Null
        }
        Some(_) => {
            problems.push("id: a number or a string".into());
            Value::Null
        }
        None => {
            problems.push("id: missing (a number or a string the reply echoes)".into());
            Value::Null
        }
    }
}

fn number(v: &Value, key: &str, problems: &mut Vec<String>) -> Option<f32> {
    match v.as_f64() {
        Some(x) if x.is_finite() && x.abs() <= f64::from(f32::MAX) => Some(x as f32),
        _ => {
            problems.push(format!("{key}: a finite number"));
            None
        }
    }
}

fn id_of(v: &Value, key: &str, kinds: &[Kind], problems: &mut Vec<String>) -> Option<ContentId> {
    let Some(s) = v.as_str() else {
        problems.push(format!("{key}: a content id (a string)"));
        return None;
    };
    match s.parse::<ContentId>() {
        Ok(id) if kinds.contains(&id.kind()) => Some(id),
        Ok(id) => {
            let names: Vec<&str> = kinds.iter().map(|k| k.as_str()).collect();
            problems.push(format!("{key}: {id} is no {}", names.join(" or ")));
            None
        }
        Err(e) => {
            problems.push(format!("{key}: {e}"));
            None
        }
    }
}

fn leaves_out_dir(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    if s.starts_with('/') {
        return Some(format!("{} is absolute (a picture's path is relative to the --out-dir folder)", shown(s)));
    }
    s.split('/').find(|seg| seg.is_empty() || *seg == "." || *seg == "..").map(|seg| {
        format!("{} has a {} segment (a picture is written below the --out-dir folder only)", shown(s), shown(seg))
    })
}

fn path_of(v: &Value, key: &str, extensions: &[&str], problems: &mut Vec<String>) -> Option<String> {
    let Some(s) = v.as_str() else {
        problems.push(format!("{key}: a path (a string)"));
        return None;
    };
    if let Err(e) = check_package_path(s, false) {
        problems.push(format!("{key}: {e}"));
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if !extensions.iter().any(|e| lower.ends_with(&format!(".{e}"))) {
        problems.push(format!("{key}: {} does not end in .{}", shown(s), extensions.join(" or .")));
        return None;
    }
    Some(s.to_string())
}

fn camera(v: Option<&Value>, problems: &mut Vec<String>) -> Orbit {
    let mut o = Orbit::default();
    let Some(v) = v else { return o };
    let Some(m) = v.as_object() else {
        problems.push("camera: an object of yaw, pitch, distance and target".into());
        return o;
    };
    for k in m.keys().filter(|k| !CAMERA_KEYS.contains(&k.as_str())) {
        problems.push(format!("camera: unknown key {} (known: {})", shown(k), CAMERA_KEYS.join(", ")));
    }
    if let Some(y) = m.get("yaw") {
        o.yaw = number(y, "camera.yaw", problems).unwrap_or(0.0);
    }
    if let Some(p) = m.get("pitch") {
        o.pitch = number(p, "camera.pitch", problems).unwrap_or(0.0);
    }
    match m.get("distance") {
        None => {}
        Some(Value::String(s)) if s == "fit" => {}
        Some(d @ Value::Number(_)) => o.distance = number(d, "camera.distance", problems),
        Some(_) => problems.push("camera.distance: a number (metres) or \"fit\"".into()),
    }
    if let Some(t) = m.get("target") {
        match t.as_array().filter(|a| a.len() == 3) {
            Some(a) => {
                let xyz: Vec<f32> = a.iter().filter_map(|x| number(x, "camera.target", problems)).collect();
                if let [x, y, z] = xyz[..] {
                    o.target = Some([x, y, z]);
                }
            }
            None => problems.push("camera.target: [x, y, z] (metres)".into()),
        }
    }
    match o.checked() {
        Ok(o) => o,
        Err(e) => {
            problems.push(format!("camera: {e}"));
            Orbit::default()
        }
    }
}

fn size(v: Option<&Value>, problems: &mut Vec<String>) -> [u32; 2] {
    let wanted = format!(
        "size: [width, height], each 1 … {MAX_VIEW_SIDE} pixels and at most {MAX_VIEW_PIXELS} pixels in all \
         (1920 × 1080)"
    );
    let Some(a) = v.and_then(Value::as_array).filter(|a| a.len() == 2) else {
        problems.push(wanted);
        return [1, 1];
    };
    let side = |x: &Value| x.as_u64().filter(|s| (1..=u64::from(MAX_VIEW_SIDE)).contains(s));
    match (side(&a[0]), side(&a[1])) {
        (Some(w), Some(h)) if w * h <= MAX_VIEW_PIXELS => [w as u32, h as u32],
        _ => {
            problems.push(wanted);
            [1, 1]
        }
    }
}

pub fn parse_line(line: &[u8]) -> Parsed {
    if line.len() > MAX_LINE_BYTES {
        let problem = format!("the line has {} bytes; a request is at most {MAX_LINE_BYTES}", line.len());
        return Parsed::Refused { id: Value::Null, problems: vec![problem] };
    }
    let text = match std::str::from_utf8(line) {
        Ok(t) => t,
        Err(e) => return Parsed::Refused { id: Value::Null, problems: vec![format!("the line is not UTF-8: {e}")] },
    };
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return Parsed::Refused { id: Value::Null, problems: vec![format!("not JSON: {e}")] },
    };
    let Value::Object(m) = value else {
        return Parsed::Refused { id: Value::Null, problems: vec!["a request is one JSON object".into()] };
    };
    parse_object(&m)
}

fn parse_object(m: &Map<String, Value>) -> Parsed {
    let mut problems = Vec::new();
    for k in m.keys().filter(|k| !KEYS.contains(&k.as_str())) {
        problems.push(format!("unknown key {} (known: {})", shown(k), KEYS.join(", ")));
    }
    match m.get("quit") {
        Some(Value::Bool(true)) => {
            let others: Vec<&str> = m.keys().map(String::as_str).filter(|k| *k != "quit" && *k != "id").collect();
            if problems.is_empty() && others.is_empty() {
                return Parsed::Quit;
            }
            problems.push(format!("quit goes alone (with an id at most), not with {}", others.join(", ")));
            let id = read_id(m.get("id"), &mut Vec::new());
            return Parsed::Refused { id, problems };
        }
        Some(_) => problems.push("quit: true, or left out".into()),
        None => {}
    }
    let id = read_id(m.get("id"), &mut problems);
    let model = match m.get("model") {
        Some(v) => path_of(v, "model", &ssx_content::model::FORMATS, &mut problems),
        None => {
            problems.push("model: missing (the model file's path in the package)".into());
            None
        }
    };
    let use_ = match m.get("use").map(|v| v.as_str().ok_or("use: a string").map_err(str::to_string)) {
        None => Some(Use::Static),
        Some(Ok(u)) => Use::parse(u).map_err(|e| problems.push(format!("use: {e}"))).ok(),
        Some(Err(e)) => {
            problems.push(e);
            None
        }
    };
    let lod = match m.get("lod") {
        None => 0,
        Some(v) => match v.as_u64().filter(|k| *k <= MAX_LOD) {
            Some(k) => k as usize,
            None => {
                problems.push(format!("lod: a level 0 … {MAX_LOD}"));
                0
            }
        },
    };
    let orbit = camera(m.get("camera"), &mut problems);
    let light = match m.get("lighting") {
        None => Light::Default,
        Some(Value::String(s)) if s == STUDIO => Light::Studio,
        Some(v) => match id_of(v, "lighting", &[Kind::Lighting], &mut problems) {
            Some(id) if id.namespace() == BASE_NAMESPACE => Light::Preset(id),
            Some(id) => {
                let why = "a disc preset by id (a package changes one by its override or patch), or \"studio\"";
                problems.push(format!("lighting: {id}: {why}"));
                Light::Default
            }
            None => Light::Default,
        },
    };
    let size = size(m.get("size"), &mut problems);
    let out = match m.get("out") {
        Some(v) => match v.as_str().and_then(leaves_out_dir) {
            Some(e) => {
                problems.push(format!("out: {e}"));
                None
            }
            None => path_of(v, "out", &["png"], &mut problems),
        },
        None => {
            problems.push("out: missing (the picture's path below the --out-dir folder)".into());
            None
        }
    };
    let entry_kinds: &[Kind] = match use_ {
        Some(Use::Static) => &[Kind::Model],
        Some(Use::Object) => &[Kind::Object],
        Some(Use::Character) => &[Kind::Character],
        Some(Use::Gear) => &[Kind::Gear],
        Some(Use::Board) => &[Kind::Board],
        Some(Use::Map) => &[Kind::Map],
        None => &[],
    };
    let entry = m.get("entry").and_then(|v| id_of(v, "entry", entry_kinds, &mut problems));
    let material = m.get("material").and_then(|v| id_of(v, "material", &[Kind::Material], &mut problems));
    let rider = m.get("rider").and_then(|v| id_of(v, "rider", &[Kind::Character], &mut problems));
    let node = match m.get("node") {
        None => None,
        Some(Value::String(s)) if !s.is_empty() && s.len() <= MAX_NODE_BYTES && !s.chars().any(char::is_control) => {
            Some(s.clone())
        }
        Some(_) => {
            problems.push(format!("node: a node path of 1 … {MAX_NODE_BYTES} bytes without control characters"));
            None
        }
    };
    let only = |key: &str, set: bool, uses: &[Use], problems: &mut Vec<String>| {
        if set && use_.is_some_and(|u| !uses.contains(&u)) {
            let names: Vec<&str> = uses.iter().map(|u| u.name()).collect();
            problems.push(format!("{key} goes with use {}", names.join(" or ")));
        }
    };
    only("material", material.is_some(), &[Use::Static], &mut problems);
    only("rider", rider.is_some(), &[Use::Board, Use::Gear], &mut problems);
    only("node", node.is_some(), &[Use::Map], &mut problems);
    match (model, use_, out) {
        (Some(model), Some(use_), Some(out)) if problems.is_empty() => Parsed::Request(Box::new(Request {
            id,
            model,
            use_,
            lod,
            orbit,
            light,
            size,
            out,
            entry,
            material,
            rider,
            node,
        })),
        _ => Parsed::Refused { id, problems },
    }
}
