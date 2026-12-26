use std::io::Read;
use std::path::{Path, PathBuf};

use ssx_content::texture::{
    BlockFormat, Decoded, FolderSettings, Limits, Sampling, Shape, Texture, TextureKind, TextureSettings, Want,
    decode_file_parts, kind_channels, settings::SETTINGS_FILE,
};
use ssx_content::{ContentHash, ContentId, Kind};

use super::out::{OutDir, Plan};
use crate::content::GameContent;
use crate::content::textures::header_of;

pub const DECODE_FORMAT: &str = "ssx-texture-decode/1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Id(ContentId),
}

impl Source {
    pub fn parse(arg: &str) -> Source {
        match arg.parse::<ContentId>() {
            Ok(id) => Source::Id(id),
            Err(_) => Source::File(PathBuf::from(arg)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub kind: &'static str,
    pub value: String,
    pub format: String,
    pub blake3: Option<String>,
    pub file: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DecodedTexture {
    pub origin: Origin,
    pub texture: Texture,
    pub kind: Option<TextureKind>,
    pub kind_source: String,
    pub file_levels: usize,
    pub stored: Option<BlockFormat>,
}

#[derive(Clone, Debug)]
pub struct Refused {
    pub origin: Origin,
    pub errors: Vec<String>,
}

fn shown(path: &Path) -> String {
    ssx_core::text::shown_max(&path.to_string_lossy(), ssx_core::text::PATH_CHARS).to_string()
}

pub(super) fn read_plain(path: &Path, max: u64, cap_message: impl Fn(u64) -> String) -> Result<Vec<u8>, String> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{}: is a link; a texture and its textures.toml are read as plain files", shown(path)));
    }
    let file = match ssx_files::open_plain(path) {
        Ok(Some(f)) => f,
        Ok(None) => return Err(format!("{}: is not a regular file", shown(path))),
        Err(e) => return Err(format!("{}: {}", shown(path), e.io())),
    };
    let len = file.metadata().map_err(|e| format!("{}: {e}", shown(path)))?.len();
    if len > max {
        return Err(cap_message(len));
    }
    let mut out = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    file.take(max.saturating_add(1)).read_to_end(&mut out).map_err(|e| format!("{}: {e}", shown(path)))?;
    if out.len() as u64 > max {
        return Err(cap_message(out.len() as u64));
    }
    Ok(out)
}

fn folder_settings(file: &Path, name: &str) -> Result<(TextureSettings, Option<String>), String> {
    let folder = file.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let path = folder.join(SETTINGS_FILE);
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((TextureSettings::default(), None)),
        Err(e) => return Err(format!("{}: {e}", shown(&path))),
        Ok(_) => {}
    }
    let max = ssx_content::limits::MAX_RECORD_BYTES;
    let bytes = read_plain(&path, max, |n| format!("{}: {n} bytes (at most {max})", shown(&path)))?;
    let rel = shown(&path);
    let settings = FolderSettings::parse(&bytes, &rel)?;
    if settings.files().any(|(f, _)| f == name) {
        let (line, column) = settings.position(name);
        Ok((settings.of(name), Some(format!("textures.toml: {rel}:{line}:{column}"))))
    } else {
        Ok((TextureSettings::default(), None))
    }
}

pub fn decode_file_source(
    path: &Path,
    kind: Option<TextureKind>,
    limits: &Limits,
) -> Result<DecodedTexture, Box<Refused>> {
    let given = path.to_string_lossy().into_owned();
    let mut origin = Origin { kind: "file", value: given.clone(), format: String::new(), blake3: None, file: None };
    let refused = |origin: &Origin, e: String| Box::new(Refused { origin: origin.clone(), errors: vec![e] });
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Err(refused(&origin, format!("{}: the file's name is not Unicode", shown(path))));
    };
    origin.format = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let (mut settings, declared) = folder_settings(path, name).map_err(|e| refused(&origin, e))?;
    let shown_name = shown(path);
    let cap = limits.max_file_bytes;
    let bytes = read_plain(path, cap, |n| format!("{shown_name}: {n} bytes, over the texture file cap of {cap}"))
        .map_err(|e| refused(&origin, e))?;
    origin.blake3 = Some(ContentHash::of(&bytes).to_string());
    let kind_source = match (kind, declared) {
        (Some(_), _) => "flag --kind".to_string(),
        (None, Some(at)) => at,
        (None, None) => "undeclared".to_string(),
    };
    if kind.is_some() {
        settings.kind = kind;
    }
    let Decoded { texture, file_levels, stored } =
        decode_file_parts(&shown_name, &bytes, &settings, limits).map_err(|e| refused(&origin, e.to_string()))?;
    Ok(DecodedTexture { origin, kind: texture.kind, texture, kind_source, file_levels, stored })
}

pub fn disc_want(shape: Shape, format: &str) -> Want {
    let sampling = if format == "k_DXN" { Sampling::NormalXy } else { Sampling::Texels };
    Want { sampling, shape }
}

pub fn decode_id_source(
    big_root: &Path,
    id: &ContentId,
    kind: Option<TextureKind>,
) -> Result<DecodedTexture, Box<Refused>> {
    let mut origin = Origin { kind: "id", value: id.to_string(), format: String::new(), blake3: None, file: None };
    let refused = |origin: &Origin, e: String| Box::new(Refused { origin: origin.clone(), errors: vec![e] });
    if id.kind() != Kind::Texture {
        return Err(refused(&origin, format!("{id}: not a texture id")));
    }
    let content = GameContent::of(big_root);
    let Some(file) = content.base_file(id) else {
        return Err(refused(&origin, format!("{id}: no such texture on the disc (`content ids --kind texture`)")));
    };
    let rel = file.strip_prefix(content.big_root()).unwrap_or(&file).to_string_lossy().replace('\\', "/");
    origin.file = Some(rel);
    let header = header_of(&file).map_err(|e| refused(&origin, format!("{e:#}")))?;
    origin.format = header.container.to_string();
    let want = disc_want(header.shape, header.format);
    let found = content.base_texture(id, &want).map_err(|e| refused(&origin, e.to_string()))?;
    let mut texture = found.texture;
    let (kind, kind_source) = match kind {
        Some(k) => {
            kind_channels(&mut texture.levels, Some(k));
            (Some(k), "flag --kind".to_string())
        }
        None => (Some(found.kind), format!("disc: {}", header.format)),
    };
    let file_levels = texture.levels.len();
    Ok(DecodedTexture { origin, texture, kind, kind_source, file_levels, stored: header.stored })
}

pub fn face_names(shape: Shape, images: usize) -> Vec<String> {
    match shape {
        Shape::Plane => vec!["plane".to_string()],
        Shape::Cube => ["px", "nx", "py", "ny", "pz", "nz"].iter().map(|s| s.to_string()).collect(),
        Shape::Volume => {
            let width = images.saturating_sub(1).to_string().len().max(2);
            (0..images).map(|z| format!("slice{z:0width$}")).collect()
        }
    }
}

pub fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Plane => "plane",
        Shape::Cube => "cube",
        Shape::Volume => "volume",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub face: String,
    pub level: usize,
    pub width: u32,
    pub height: u32,
    pub folder: String,
    pub name: String,
    pub origin: &'static str,
}

pub fn pictures(t: &DecodedTexture) -> Vec<Picture> {
    let images = t.texture.levels.first().map_or(0, |l| l.images.len());
    let faces = face_names(t.texture.shape, images);
    let mut out = Vec::new();
    for (level, l) in t.texture.levels.iter().enumerate() {
        for (face, _) in faces.iter().zip(&l.images) {
            out.push(Picture {
                face: face.clone(),
                level,
                width: l.width,
                height: l.height,
                folder: face.clone(),
                name: format!("{level:04}.png"),
                origin: if level < t.file_levels { "file" } else { "mip" },
            });
        }
    }
    out
}

pub fn png_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| format!("PNG: {e}"))?;
    writer.write_image_data(rgba).map_err(|e| format!("PNG: {e}"))?;
    writer.finish().map_err(|e| format!("PNG: {e}"))?;
    Ok(out)
}

pub fn write_pictures(t: &DecodedTexture, plan: &Plan) -> Result<Vec<Picture>, String> {
    let pictures = pictures(t);
    let mut out = OutDir::open(plan)?;
    let images = t.texture.levels.iter().flat_map(|l| &l.images);
    for (p, image) in pictures.iter().zip(images) {
        let written = png_rgba8(p.width, p.height, image).and_then(|png| out.write(&p.folder, &p.name, &png));
        if let Err(e) = written {
            out.remove_made();
            return Err(e);
        }
    }
    Ok(pictures)
}

fn origin_json(o: &Origin) -> serde_json::Value {
    let mut v = serde_json::json!({ "type": o.kind, "value": o.value, "format": o.format });
    if let Some(h) = &o.blake3 {
        v["blake3"] = h.clone().into();
    }
    if let Some(f) = &o.file {
        v["file"] = f.clone().into();
    }
    v
}

pub fn document(t: &DecodedTexture, pictures: &[Picture]) -> serde_json::Value {
    let images = t.texture.levels.first().map_or(0, |l| l.images.len());
    let depth = if t.texture.shape == Shape::Volume { images } else { 1 };
    let levels: Vec<serde_json::Value> = pictures
        .iter()
        .map(|p| {
            serde_json::json!({
                "face": p.face,
                "level": p.level,
                "width": p.width,
                "height": p.height,
                "png": format!("{}/{}", p.folder, p.name),
                "origin": p.origin,
            })
        })
        .collect();
    serde_json::json!({
        "format": DECODE_FORMAT,
        "source": origin_json(&t.origin),
        "kind": t.kind.map(TextureKind::as_str),
        "kind_source": t.kind_source,
        "shape": shape_name(t.texture.shape),
        "depth": depth,
        "faces": face_names(t.texture.shape, images),
        "levels": levels,
        "gpu_format": t.stored.map(BlockFormat::name),
        "errors": [],
    })
}

pub fn refused_document(r: &Refused) -> serde_json::Value {
    let errors: Vec<serde_json::Value> = r.errors.iter().map(|m| serde_json::json!({ "message": m })).collect();
    serde_json::json!({
        "format": DECODE_FORMAT,
        "source": origin_json(&r.origin),
        "kind": null,
        "kind_source": null,
        "shape": null,
        "depth": null,
        "faces": [],
        "levels": [],
        "gpu_format": null,
        "errors": errors,
    })
}

pub fn run(source: &Source, out: &Path, big_root: &Path, kind: Option<TextureKind>) -> (serde_json::Value, bool) {
    let origin_of = |source: &Source| match source {
        Source::File(p) => Origin {
            kind: "file",
            value: p.to_string_lossy().into_owned(),
            format: String::new(),
            blake3: None,
            file: None,
        },
        Source::Id(id) => Origin { kind: "id", value: id.to_string(), format: String::new(), blake3: None, file: None },
    };
    let plan = match Plan::of(out) {
        Ok(p) => p,
        Err(e) => return (refused_document(&Refused { origin: origin_of(source), errors: vec![e] }), true),
    };
    let decoded = match source {
        Source::File(p) => decode_file_source(p, kind, &Limits::default()),
        Source::Id(id) => decode_id_source(big_root, id, kind),
    };
    let t = match decoded {
        Ok(t) => t,
        Err(r) => return (refused_document(&r), true),
    };
    match write_pictures(&t, &plan) {
        Ok(pictures) => (document(&t, &pictures), false),
        Err(e) => (refused_document(&Refused { origin: t.origin.clone(), errors: vec![e] }), true),
    }
}
