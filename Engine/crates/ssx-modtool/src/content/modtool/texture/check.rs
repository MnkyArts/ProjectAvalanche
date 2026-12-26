use std::path::Path;

use ssx_content::check::{Checked, Severity};
use ssx_content::texture::stack::{Size, fit_stack, stack_of};
use ssx_content::texture::{Limits, Shape, Texture, TextureKind, fit};
use ssx_content::{ContentId, Kind};

use super::decode::{DecodedTexture, decode_file_source, disc_want, face_names, shape_name};
use super::uses::{RUN_TIME_NAMES, Stack, Upload, Use, Uses, layer_sizes, uses_of};
use crate::content::GameContent;
use crate::content::modtool::report::json_findings;
use crate::content::textures::header_of;
use crate::texture_slots::{raw_format, upload_format};

pub const CHECK_FORMAT: &str = "ssx-texture-check/1";

const AT_SHOWN: usize = 16;

struct Disc {
    file: String,
    shape: Shape,
    format: &'static str,
    stored: Option<&'static str>,
    texture: Texture,
}

fn disc_of(content: &GameContent, id: &ContentId) -> Result<Disc, String> {
    if id.kind() != Kind::Texture {
        return Err(format!("{id}: not a texture id"));
    }
    let file = content.base_file(id).ok_or_else(|| format!("{id}: no such texture on the disc"))?;
    let rel = file.strip_prefix(content.big_root()).unwrap_or(&file).to_string_lossy().replace('\\', "/");
    let header = header_of(&file).map_err(|e| format!("{e:#}"))?;
    let found = content.base_texture(id, &disc_want(header.shape, header.format)).map_err(|e| e.to_string())?;
    Ok(Disc {
        file: rel,
        shape: header.shape,
        format: header.format,
        stored: header.stored.map(|b| b.name()),
        texture: found.texture,
    })
}

fn level_list(t: &Texture, origin: Option<usize>) -> Vec<serde_json::Value> {
    let images = t.levels.first().map_or(0, |l| l.images.len());
    let faces = face_names(t.shape, images);
    let mut out = Vec::new();
    for (level, l) in t.levels.iter().enumerate() {
        for face in faces.iter().take(l.images.len()) {
            let mut v = serde_json::json!({ "face": face, "level": level, "width": l.width, "height": l.height });
            if let Some(file_levels) = origin {
                v["origin"] = (if level < file_levels { "file" } else { "mip" }).into();
            }
            out.push(v);
        }
    }
    out
}

fn sizes(t: &Texture) -> Vec<Size> {
    t.levels.iter().map(|l| (l.width, l.height)).collect()
}

pub(crate) struct Verdict {
    pub(crate) accepts: bool,
    pub(crate) severity: Severity,
    pub(crate) reason: Option<String>,
    pub(crate) stack: Option<Vec<Size>>,
    pub(crate) notes: Vec<String>,
}

const LEVEL_STACK: &str =
    "the array holds the level's lights' textures: the stack it must fit is known when the level loads";

pub(crate) fn verdict(
    content: &GameContent,
    id: &ContentId,
    shape: Shape,
    kind: Option<TextureKind>,
    levels: &[Size],
    u: &Use,
) -> Verdict {
    let mut v = Verdict { accepts: false, severity: Severity::Error, reason: None, stack: None, notes: Vec::new() };
    if let Some(r) = &u.refused {
        v.reason = Some(r.clone());
        return v;
    }
    if u.base_only {
        v.severity = Severity::Warning;
        v.reason =
            Some(format!("the {} reads the base game's file alone; a package's file is not shown there", u.reader));
        return v;
    }
    if let Err(e) = fit(shape, kind, &u.want()) {
        v.reason = Some(e);
        return v;
    }
    match &u.stack {
        Stack::Layers(others) => match layer_sizes(content, others) {
            Ok(layers) => {
                let refs: Vec<&[Size]> = layers.iter().map(Vec::as_slice).collect();
                match stack_of(&refs) {
                    Some(stack) => {
                        let fits = fit_stack(levels, &stack);
                        v.stack = Some(stack);
                        if let Err(why) = fits {
                            v.reason = Some(format!("{id} from a mod is {why}: the disc's is used"));
                            return v;
                        }
                    }
                    None => v.notes.push("the array's disc layers do not stack: the terrain look fails".into()),
                }
            }
            Err(e) => v.notes.push(format!("the array's other layers: {e}")),
        },
        Stack::Level => v.notes.push(LEVEL_STACK.into()),
        Stack::None => {}
    }
    if u.level0 {
        v.notes.push("level 0 alone is read".into());
    }
    v.accepts = true;
    v.severity = Severity::Note;
    v
}

pub(crate) fn use_sentence(id: &ContentId, u: &Use, reason: Option<&str>, gpu: Option<&str>) -> String {
    let what = format!("{id} as {} ({})", u.kind, u.reader);
    match reason {
        Some(r) => format!("{what}: {r}"),
        None => format!("{what}: accepted{}", gpu.map(|g| format!(", uploads as {g}")).unwrap_or_default()),
    }
}

pub(crate) fn unasked_sentence(id: &ContentId) -> String {
    format!("{id}: no reader of the port asks for it by the vaults or the readers' own names; {RUN_TIME_NAMES}")
}

pub(crate) fn package_findings(
    content: &GameContent,
    id: &ContentId,
    shape: Shape,
    kind: Option<TextureKind>,
    levels: &[Size],
    uses: &Uses,
) -> Vec<(Severity, String)> {
    if uses.uses.is_empty() {
        return vec![(Severity::Warning, unasked_sentence(id))];
    }
    let judged: Vec<(&Use, Verdict)> =
        uses.uses.keys().map(|u| (u, verdict(content, id, shape, kind, levels, u))).collect();
    let reading = judged.iter().filter(|(u, _)| !u.base_only);
    let every = reading.clone().all(|(_, v)| !v.accepts);
    let mut out = Vec::new();
    for (u, v) in &judged {
        let sentence = use_sentence(id, u, v.reason.as_deref(), None);
        if u.base_only {
            out.push((v.severity, sentence));
        } else if !v.accepts {
            out.push((if every { Severity::Error } else { Severity::Warning }, sentence));
        } else if u.stack == Stack::Level {
            out.push((Severity::Note, format!("{sentence}; {LEVEL_STACK}")));
        }
    }
    out
}

struct Judged {
    v: Verdict,
    gpu: Option<String>,
    gpu_without_bc: Option<String>,
}

fn judge(content: &GameContent, id: &ContentId, t: &DecodedTexture, u: &Use) -> Judged {
    let v = verdict(content, id, t.texture.shape, t.kind, &sizes(&t.texture), u);
    let mut j = Judged { v, gpu: None, gpu_without_bc: None };
    if !j.v.accepts {
        return j;
    }
    let want = u.want();
    let base = t.texture.levels.first().map_or((0, 0), |l| (l.width, l.height));
    match u.upload {
        Upload::Gpu | Upload::Array if t.texture.shape == Shape::Plane => {
            let target = content.block_target(id, &want, &t.texture);
            if u.stack == Stack::Level {
                j.v.notes.push(format!(
                    "goes up as {} when every layer of the level's array is {} blocks, else RGBA8",
                    upload_format(Some(target), base, want.sampling),
                    target.name()
                ));
            } else {
                j.gpu = Some(upload_format(Some(target), base, want.sampling).into());
            }
            j.gpu_without_bc = Some(raw_format(want.sampling).into());
        }
        Upload::Gpu | Upload::Array | Upload::Rgba8 => {
            j.gpu = Some("RGBA8".into());
            j.gpu_without_bc = Some("RGBA8".into());
        }
        Upload::Cpu => j.v.notes.push("read on the CPU, not uploaded".into()),
    }
    j
}

fn source_json(t: &super::decode::Origin) -> serde_json::Value {
    serde_json::json!({ "format": t.format, "blake3": t.blake3 })
}

pub fn run(file: &Path, as_id: &str, big_root: &Path) -> (serde_json::Value, bool) {
    let given = file.to_string_lossy().into_owned();
    let mut c = Checked::default();
    let content = GameContent::of(big_root);
    let decoded = decode_file_source(file, None, &Limits::default());
    let disc = as_id
        .parse::<ContentId>()
        .map_err(|e| format!("{as_id}: {e}"))
        .and_then(|id| disc_of(&content, &id).map(|d| (id, d)));
    let mut uses_json = Vec::new();
    let mut unread = Vec::new();
    let mut coverage = Vec::new();
    if let Err(r) = &decoded {
        for e in &r.errors {
            c.push(Severity::Error, &given, (0, 0), e.clone());
        }
    }
    if let Err(e) = &disc {
        c.push(Severity::Error, &given, (0, 0), e.clone());
    }
    match (&decoded, &disc) {
        (Err(_), _) | (_, Err(_)) => {}
        (Ok(t), Ok((id, d))) => {
            let found = uses_of(big_root, id).map_err(|e| format!("{e:#}"));
            let mut uses = match found {
                Ok(u) => u,
                Err(e) => {
                    c.push_for(id, Severity::Error, &given, (0, 0), format!("{id}: its uses: {e}"));
                    Uses::default()
                }
            };
            if d.shape == Shape::Volume {
                let mut u = Use::of("volume", "post-FX colour cube", Upload::Rgba8);
                u.refused = Some(crate::content::modtool::check::volume_sentence(id));
                uses.uses.entry(u).or_default().insert("PostFxColourStack_Init 0x82FD1238".into());
            }
            if uses.uses.is_empty() {
                c.push_for(id, Severity::Warning, &given, (0, 0), unasked_sentence(id));
            }
            for (u, at) in &uses.uses {
                let j = judge(&content, id, t, u);
                let message = use_sentence(id, u, j.v.reason.as_deref(), j.gpu.as_deref());
                c.push_for(id, j.v.severity, &given, (0, 0), message);
                uses_json.push(serde_json::json!({
                    "use": u.kind,
                    "reader": u.reader,
                    "at": at.iter().take(AT_SHOWN).collect::<Vec<_>>(),
                    "at_count": at.len(),
                    "accepts": j.v.accepts,
                    "reason": j.v.reason,
                    "gpu_format": j.gpu,
                    "gpu_format_without_bc": j.gpu_without_bc,
                    "stack_size": j.v.stack.as_ref().and_then(|s| s.first()).map(|(w, h)| serde_json::json!({
                        "width": w, "height": h, "levels": j.v.stack.as_ref().map_or(0, Vec::len),
                    })),
                    "level0_only": u.level0,
                    "base_only": u.base_only,
                    "notes": j.v.notes,
                }));
            }
            unread = uses.unread.into_iter().collect();
            coverage = uses.coverage;
        }
    }
    let (findings, counts) = json_findings(&c.findings);
    let failed = c.errors() > 0;
    let origin = match &decoded {
        Ok(t) => &t.origin,
        Err(r) => &r.origin,
    };
    let document = serde_json::json!({
        "format": CHECK_FORMAT,
        "file": given,
        "as": as_id,
        "source": source_json(origin),
        "kind": decoded.as_ref().ok().and_then(|t| t.kind).map(|k| k.as_str()),
        "kind_source": decoded.as_ref().ok().map(|t| t.kind_source.clone()),
        "shape": decoded.as_ref().ok().map(|t| shape_name(t.texture.shape)),
        "levels": decoded.as_ref().map(|t| level_list(&t.texture, Some(t.file_levels))).unwrap_or_default(),
        "disc": disc.as_ref().ok().map(|(_, d)| serde_json::json!({
            "file": d.file,
            "shape": shape_name(d.shape),
            "format": d.format,
            "gpu_format": d.stored,
            "levels": level_list(&d.texture, None),
        })),
        "uses": uses_json,
        "unread": unread,
        "coverage": coverage,
        "findings": findings,
        "counts": counts,
    });
    (document, failed)
}
