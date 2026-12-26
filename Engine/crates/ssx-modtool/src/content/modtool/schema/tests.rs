use ssx_content::data::kinds::probe::{paths, refused_outside};
use ssx_content::data::{FieldType, RecordSchema, Scalar};
use ssx_content::material::{Family, VECTOR_PARAMETERS};

use super::*;

#[track_caller]
fn described(rs: &RecordSchema) {
    for (path, x) in rs.flat() {
        assert!(!matches!(x.ty, FieldType::Scalar(Scalar::Fixed(_))), "{}: {path} has no type", rs.name);
    }
}

#[track_caller]
fn covered(rs: &RecordSchema, samples: &[String], prefix: &[&str], reader: &dyn Fn(&str) -> bool) {
    described(rs);
    let mut given = Vec::new();
    for s in samples {
        given.extend(refused_outside(rs, s, prefix, reader).unwrap_or_else(|e| panic!("{e}\n{s}")));
    }
    for p in paths(rs) {
        assert!(given.contains(&p), "{}: {p} is in no sample the reader takes", rs.name);
    }
}

fn material_sample(family: Family) -> String {
    let mut t =
        format!("family = \"{}\"\neffect = \"{}\"\ndouble_sided = true\n", family.as_str(), family.effects()[0]);
    if family != Family::Sky {
        t += &format!("technique = \"{}\"\n", family.techniques()[0]);
    }
    if family.hooks().is_some() {
        t += "shader = \"shaders/hook.wgsl\"\n";
    }
    t += "[textures]\n";
    for k in family.textures() {
        t += &format!("{k} = \"p:texture/{}\"\n", k.to_ascii_lowercase());
    }
    t += "[parameters]\n";
    for k in family.parameters() {
        t += &format!("{k} = {}\n", if VECTOR_PARAMETERS.contains(k) { "[1.0, 1.0, 1.0]" } else { "1.0" });
    }
    t
}

#[test]
fn every_material_family_schema_is_its_readers() {
    for family in Family::ALL {
        let rs = crate::content::data::kinds::material(family);
        let read = |t: &str| ssx_content::material::parse_toml(t.as_bytes(), "m").is_ok();
        covered(&rs, &[material_sample(family)], &[], &read);
        let top: Vec<&str> = rs.fields.keys().map(String::as_str).collect();
        for k in ssx_content::material::keys() {
            let absent = (*k == "technique" && family == Family::Sky)
                || (*k == ssx_content::shader::SHADER_KEY && family.hooks().is_none());
            assert_eq!(top.contains(k), !absent, "{}: {k}", family.as_str());
        }
    }
}

fn value(ty: &FieldType) -> String {
    match ty {
        FieldType::Scalar(Scalar::Bool) => "true".into(),
        FieldType::Scalar(Scalar::Int { .. }) => "1".into(),
        FieldType::Scalar(Scalar::Float { .. }) => "1.0".into(),
        FieldType::Scalar(Scalar::Id(_)) => "\"p:texture/spark\"".into(),
        FieldType::Scalar(Scalar::Text { .. }) => "\"group/action/fSize\"".into(),
        FieldType::Tuple(items) => format!("[{}]", vec!["1.0"; items.len()].join(", ")),
        FieldType::List { max, .. } => format!("[{}]", vec!["1.0"; *max].join(", ")),
        other => panic!("no parameter of {other}"),
    }
}

fn system(effect: &str, group: &str, class: &str, params: &str) -> String {
    format!(
        "version = \"1\"\nshader = \"shaders/p.wgsl\"\n[[effect]]\nname = \"e\"\nparameters = [{effect}]\n\
         [[effect.group]]\nname = \"g\"\nparameters = [{group}]\n[[effect.group.action]]\nclass = \"{class}\"\n\
         instance = \"i\"\nname = \"a\"\nparameters = [{params}]\n[[effect.group.action.state]]\nid = \"s\"\n\
         parameters = [{params}]\n"
    )
}

#[test]
fn every_class_parameter_is_one_the_reader_takes() {
    let read = |t: &str| ssx_content::particles::parse_system(t.as_bytes()).is_ok();
    let first_action = ssx_formats::lynx_schema::CLASSES.iter().find(|c| c.vtable.is_some()).unwrap().name;
    for (rs, refused) in generate::class_parameters() {
        described(&rs);
        let class = rs.name.trim_start_matches("parameters of ");
        let list: Vec<String> = rs.fields.iter().map(|(n, f)| format!("[\"{n}\", {}]", value(&f.ty))).collect();
        let list = list.join(", ");
        let t = match class {
            "ParticleEffect" => system(&list, "", first_action, ""),
            "ParticleGroup" => system("", &list, first_action, ""),
            _ => system("", "", class, &list),
        };
        assert!(read(&t), "{class}: {t}");
        for name in refused {
            let t = system("", "", first_action, &format!("[\"{name}\", 1.0]"));
            assert!(!read(&t), "{class}: the matrix {name} is taken");
        }
    }
    for row in generate::prefixes().as_array().unwrap() {
        let probe = format!("{}Probe", row["prefix"].as_str().unwrap());
        let taken = match row["type"]["type"].as_str() {
            None => None,
            Some("bool") => Some("true"),
            Some("int") => Some("1"),
            Some("float") => Some("1.0"),
            Some("text") => Some("\"g/a/p\""),
            Some("tuple") if row["type"]["items"].as_array().unwrap().len() == 2 => Some("[1.0, 1.0]"),
            Some("tuple") => Some("[1.0, 1.0, 1.0]"),
            Some(_) => Some("[1.0, 1.0, 1.0, 1.0]"),
        };
        let t = system("", "", first_action, &format!("[\"{probe}\", {}]", taken.unwrap_or("1.0")));
        assert_eq!(read(&t), taken.is_some(), "{probe}: {t}");
    }
    let rs = generate::system();
    let sample = system("[\"fSize\", 1.0]", "[\"bActive\", true]", first_action, "[\"bActive\", true]");
    covered(&rs, &[sample], &[], &read);
}

#[test]
fn the_spray_schema_is_its_readers() {
    let rs = generate::spray();
    let mut t = String::new();
    for s in ssx_content::particles::SPRAY_SURFACES {
        for k in ssx_content::particles::SPRAY_KINDS {
            t += &format!("[{s}.{k}]\nnode = \"0x0000abcd\"\nparticles = \"p:particles/fx\"\neffect = \"e\"\n");
        }
    }
    covered(&rs, &[t], &[], &|t| ssx_content::particles::parse_spray(t.as_bytes()).is_ok());
}

#[cfg(feature = "shader")]
#[test]
fn every_hook_family_has_its_interface() {
    for family in ssx_content::shader::HOOK_FAMILIES {
        let types = ssx_content::shader::interface::interface(family).unwrap();
        let names: Vec<&str> = types.iter().map(|t| t.name).collect();
        assert_eq!(names, family.interface(), "{}", family.as_str());
        for t in &types {
            assert!(!t.members.is_empty(), "{}: {}", family.as_str(), t.name);
            if t.name != "VertexIn" {
                assert!(family.surface_signature().contains(t.name), "{}: {}", family.as_str(), t.name);
            }
        }
    }
    let object = ssx_content::shader::interface::interface(ssx_content::shader::HookFamily::Object).unwrap();
    let uv = &object[0].members[0];
    assert_eq!((uv.name.as_str(), uv.ty.as_str()), ("uv", "vec2<f32>"));
    assert!(uv.doc.contains("UV 0 and UV 1"), "{uv:?}");
}

#[test]
fn every_kind_without_the_disc_has_its_document() {
    let nowhere = std::path::Path::new("/nonexistent-data-folder");
    for k in KINDS.iter().filter(|k| !k.disc && (cfg!(feature = "shader") || k.name != "shader-hooks")) {
        let doc = document(k, nowhere).unwrap_or_else(|e| panic!("{}: {e:#}", k.name));
        let schemas = doc["schemas"].as_array().unwrap();
        assert!(!schemas.is_empty(), "{}", k.name);
        for s in schemas {
            for f in s["fields"].as_array().unwrap() {
                for key in ["name", "type", "min", "max", "oneOf", "class", "doc"] {
                    assert!(f.get(key).is_some(), "{}: {} has no {key}", k.name, f["name"]);
                }
                assert_ne!(f["type"], "fixed", "{}: {}", k.name, f["name"]);
            }
        }
    }
    assert!(kind("rider").is_err());
    assert_eq!(list_json()["kinds"].as_array().unwrap().len(), KINDS.len());
}

#[test]
fn every_vault_kind_is_in_the_content_schema() {
    use ssx_content::data::vault_kinds::VaultKind;
    let listed: Vec<&str> = KINDS.iter().map(|k| k.name).collect();
    for k in VaultKind::ALL {
        assert!(listed.contains(&k.as_str()), "{}", k.as_str());
    }
}
