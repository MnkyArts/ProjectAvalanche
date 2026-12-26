use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use anyhow::Result;
use ssx_content::texture::stack::Size;
use ssx_content::texture::{Sampling, Want};
use ssx_content::{ContentId, Kind};
use ssx_formats::attrib::{Field, FieldData, Value};
use ssx_formats::fxo::Effect;

use crate::content::textures::texture_id;
use crate::texture_slots as slots;
use crate::vault_db::{CLASS_MATERIAL, CLASS_TEXTURE, Db, fnv1};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Upload {
    Gpu,
    Array,
    Rgba8,
    Cpu,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stack {
    None,
    Layers(Vec<ContentId>),
    Level,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Use {
    pub kind: &'static str,
    pub reader: &'static str,
    pub upload: Upload,
    pub stack: Stack,
    pub level0: bool,
    pub base_only: bool,
    pub refused: Option<String>,
}

impl Use {
    pub fn want(&self) -> Want {
        match self.kind {
            "normal" | "terrain_layer" => Want::NORMAL,
            "cube" => Want::CUBE,
            _ => Want::PLANE,
        }
    }

    pub(super) fn of(kind: &'static str, reader: &'static str, upload: Upload) -> Use {
        Use { kind, reader, upload, stack: Stack::None, level0: false, base_only: false, refused: None }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Uses {
    pub uses: BTreeMap<Use, BTreeSet<String>>,
    pub unread: BTreeSet<String>,
    pub coverage: Vec<String>,
}

impl Uses {
    fn add(&mut self, u: Use, at: String) {
        self.uses.entry(u).or_default().insert(at);
    }
}

fn kind_of(want: Want) -> &'static str {
    if want.sampling == Sampling::NormalXy { "normal" } else { "plane" }
}

fn texture_refs(db: &Db, f: &Field) -> Result<Vec<ContentId>> {
    let values: Vec<&Value> = match &f.data {
        FieldData::Single(v) => vec![v],
        FieldData::Array(vs) => vs.iter().collect(),
    };
    let mut out = Vec::new();
    for v in values {
        if let Value::Ref(r) = v
            && r.class == CLASS_TEXTURE
            && r.collection != 0
            && let Some(id) = db.text_of(r.class, r.collection)?.as_deref().and_then(texture_id)
        {
            out.push(id);
        }
    }
    Ok(out)
}

struct Effects<'a> {
    big_root: &'a Path,
    read: HashMap<String, Option<Effect>>,
}

impl Effects<'_> {
    fn samples(&mut self, effect: &str, param: &str) -> Option<bool> {
        let fx = self.read.entry(effect.to_string()).or_insert_with(|| {
            crate::shaders::read_effect(self.big_root, effect).ok().and_then(|(_, data)| Effect::parse(&data).ok())
        });
        fx.as_ref().map(|fx| slots::samples(fx, slots::techniques(effect), param))
    }
}

fn material_use(
    effects: &mut Effects,
    effect: &str,
    param: &str,
    textures: &BTreeMap<String, String>,
) -> Result<Option<Use>, String> {
    if effect == slots::TERRAIN_EFFECT {
        let snow: Vec<String> = slots::TERRAIN_SNOW_LAYERS.iter().map(|n| slots::terrain_snow_map(n)).collect();
        if snow.iter().any(|s| s == param) {
            let others =
                snow.iter().filter(|s| *s != param).filter_map(|s| textures.get(s)).filter_map(|p| texture_id(p));
            let mut u = Use::of("terrain_layer", "terrain (snow layer array)", Upload::Array);
            u.stack = Stack::Layers(others.collect());
            return Ok(Some(u));
        }
        let base = slots::TERRAIN_BASE_SURFACES;
        return Ok(
            if base.iter().any(|[d, _]| *d == param)
                || param == slots::SCATTER_NORMAL_MAP
                || param == slots::SPARKLE_NORMAL_MAP
            {
                Some(Use::of("plane", "terrain", Upload::Gpu))
            } else if base.iter().any(|[_, n]| *n == param) {
                Some(Use::of("normal", "terrain", Upload::Gpu))
            } else {
                None
            },
        );
    }
    let listed = |names: &[&str], reader: &'static str| {
        Ok(names.contains(&param).then(|| Use::of("plane", reader, Upload::Gpu)))
    };
    match effect {
        slots::MIDGROUND_EFFECT => return listed(&slots::MIDGROUND_TEXTURES, "mid-ground"),
        slots::FE_MIDGROUND_EFFECT => return listed(&slots::FE_MIDGROUND_TEXTURES, "globe mid-ground"),
        slots::WAVE_EFFECT => return listed(&slots::WAVE_TEXTURES, "ocean waves"),
        slots::FE_WAVE_EFFECT => return listed(&slots::FE_WAVE_TEXTURES, "globe ocean waves"),
        slots::GLOBE_EFFECT => return listed(&slots::GLOBE_TEXTURES, "globe"),
        slots::GEOTAG_EFFECT => return listed(&[slots::GEOTAG_TEXTURE], "geotags"),
        slots::GHOST_EFFECT => {
            return Ok((param == slots::GHOST_TEXTURE).then(|| Use::of("normal", "ghost rider", Upload::Rgba8)));
        }
        e if e.starts_with("terrain_midground") || e.starts_with("terrain_oceanwave") => return Ok(None),
        _ => {}
    }
    if !slots::object_slots(effect).contains(&param) {
        return Ok(None);
    }
    match effects.samples(effect, param) {
        Some(true) => Ok(Some(Use::of(kind_of(slots::slot_want(param)), "objects and riders", Upload::Gpu))),
        Some(false) => Ok(None),
        None => Err(format!("{effect}: unreadable, whether it samples {param} is not known")),
    }
}

pub fn uses_of(big_root: &Path, id: &ContentId) -> Result<Uses> {
    let mut all = uses_of_all(big_root, &BTreeSet::from([id.clone()]))?;
    Ok(all.remove(id).unwrap_or_default())
}

pub fn uses_of_all(big_root: &Path, ids: &BTreeSet<ContentId>) -> Result<BTreeMap<ContentId, Uses>> {
    let mut all: BTreeMap<ContentId, Uses> = ids.iter().map(|id| (id.clone(), Uses::default())).collect();
    for (id, out) in &mut all {
        by_name(id, id.path(), out);
    }
    let mut effects = Effects { big_root, read: HashMap::new() };
    let mut counts = BTreeMap::<&str, usize>::new();
    let mut problems = Vec::new();
    crate::vault_db::with_all_db(big_root, |db| {
        materials(db, &mut effects, &mut all, &mut counts)?;
        presets(db, &mut all, &mut counts)?;
        packs(db, &mut effects, &mut all, &mut counts, &mut problems)?;
        listed_refs(db, &mut all, &mut counts)?;
        Ok(())
    })?;
    let scanned: Vec<String> = counts.iter().map(|(k, n)| format!("{n} {k}")).collect();
    let read = format!("vault references read (attribdb, ge_attribdb, mounted deltas): {}", scanned.join(", "));
    for out in all.values_mut() {
        out.coverage.insert(0, read.clone());
        out.coverage.extend(problems.iter().cloned());
        out.coverage.extend(RUN_TIME.iter().map(|s| s.to_string()));
    }
    Ok(all)
}

const RUN_TIME: [&str; 3] = [
    "known at run time only: a level's box lights decide the projected-texture array a light's texture stacks with",
    RUN_TIME_NAMES,
    "known at run time only: which track package's materials a level uses (the track's package decision)",
];
pub(super) const RUN_TIME_NAMES: &str = "known at run time only: scripts (draw, looks, career items) and a package's \
     records and materials may name any texture id, sampled as a plane (a part mask: level 0, RGBA8)";

fn by_name(id: &ContentId, path: &str, out: &mut Uses) {
    if Some(id) == texture_id(slots::SNOW_NOISE).as_ref() {
        let mut u = Use::of("plane", "snow tracks' displacement noise", Upload::Cpu);
        u.level0 = true;
        out.add(u, format!("{} (0x82FD76D8)", slots::SNOW_NOISE));
    }
    if Some(id) == texture_id(&crate::postfx_overlay::texture_path(slots::TOPOGRID_TEXTURE)).as_ref() {
        out.add(Use::of("plane", "post-FX topographic grid", Upload::Gpu), slots::TOPOGRID_TEXTURE.into());
    }
    use crate::postfx_overlay::OverlayDrop;
    for drop in [OverlayDrop::Default, OverlayDrop::Cold, OverlayDrop::LowOxygen, OverlayDrop::Avalanche] {
        for name in drop.maps() {
            if Some(id) == texture_id(&crate::postfx_overlay::texture_path(name)).as_ref() {
                out.add(Use::of("plane", "post-FX overlays", Upload::Gpu), format!("{drop:?} drop: {name}"));
            }
        }
    }
    if path.starts_with("fe/") {
        let mut u = Use::of("plane", "front end (ssx-ui images)", Upload::Rgba8);
        u.level0 = true;
        out.add(u, "the fe/ folder: an image a front-end movie names (ssx-ui Disc::image)".into());
    }
    if path == slots::LAUNCHER_LOGO_PATH {
        let mut u = Use::of("plane", "launcher logo", Upload::Rgba8);
        u.level0 = true;
        u.base_only = true;
        out.add(u, "apps/launcher art/disc.rs logo (the boot logo atlas)".into());
    }
    if slots::LAUNCHER_SPLASH_PATHS.contains(&path) {
        let mut u = Use::of("plane", "launcher splash screen", Upload::Rgba8);
        u.level0 = true;
        u.base_only = true;
        out.add(u, "apps/launcher art/disc.rs hero (the first splash screen that decodes)".into());
    }
    if path.starts_with("fx/textures/") {
        out.add(Use::of("plane", "particles", Upload::Rgba8), "particles::texture_id (fx/textures/<name>)".into());
    }
    out.coverage.push(
        "fixed names read: snow noise, post-FX grid and overlays, front-end images (fe/), launcher logo and splash \
         screens, particle textures (fx/textures/); a volume (the colour cube) has no reader"
            .into(),
    );
}

fn materials(
    db: &Db,
    effects: &mut Effects,
    all: &mut BTreeMap<ContentId, Uses>,
    counts: &mut BTreeMap<&str, usize>,
) -> Result<()> {
    for (key, _) in db.collections_of_all(CLASS_MATERIAL) {
        let Ok(m) = db.material(CLASS_MATERIAL, key) else { continue };
        *counts.entry("material parameters").or_default() += m.textures.len();
        let effect = m.effect.clone().unwrap_or_default();
        for (param, rel) in &m.textures {
            let Some(out) = texture_id(rel).and_then(|id| all.get_mut(&id)) else { continue };
            let at = format!("material {} ({effect}) {param}", m.name);
            match material_use(effects, &effect, param, &m.textures) {
                Ok(Some(u)) => out.add(u, at),
                Ok(None) => {
                    out.unread.insert(at);
                }
                Err(e) => out.coverage.push(e),
            }
        }
    }
    Ok(())
}

fn presets(db: &Db, all: &mut BTreeMap<ContentId, Uses>, counts: &mut BTreeMap<&str, usize>) -> Result<()> {
    for (key, _) in db.collections_of_all(fnv1("ge_globallightingparams")) {
        let p = crate::track::track_lighting::preset(db, key, None)?;
        *counts.entry("lighting preset textures").or_default() += p.textures.len();
        for (field, rel) in &p.textures {
            let id = crate::content::presets::preset_texture_id(rel);
            let Some(out) = id.and_then(|id| all.get_mut(&id)) else { continue };
            let at = format!("lighting preset {} {field}", p.name);
            if field == slots::PRESET_CUBE {
                out.add(Use::of("cube", "lighting (reflection cube)", Upload::Rgba8), at);
            } else if slots::PRESET_PLANES.contains(&field.as_str()) {
                out.add(Use::of("plane", "sky and globe backdrop", Upload::Gpu), at);
            } else {
                out.unread.insert(at);
            }
        }
    }
    Ok(())
}

fn walk_effect(db: &Db, root: (u32, u32), steps: &[u32]) -> Result<Option<String>> {
    let mut at = root;
    let mut effect = None;
    for &step in steps {
        let Some(f) = db.field(at.0, at.1, step)? else { return Ok(None) };
        let first = match &f.data {
            FieldData::Single(v) => Some(v),
            FieldData::Array(vs) => vs.first(),
        };
        let Some(Value::Ref(r)) = first else { return Ok(None) };
        if r.class == 0 || r.collection == 0 || db.find(r.class, r.collection).is_none() {
            return Ok(None);
        }
        if r.class == CLASS_MATERIAL {
            effect = db.material(CLASS_MATERIAL, r.collection)?.effect;
        }
        at = (r.class, r.collection);
    }
    Ok(effect)
}

fn packs(
    db: &Db,
    effects: &mut Effects,
    all: &mut BTreeMap<ContentId, Uses>,
    counts: &mut BTreeMap<&str, usize>,
    problems: &mut Vec<String>,
) -> Result<()> {
    let pack = fnv1("ge_charactertexturepack");
    let board = fnv1("ge_snowboard");
    let bindings = crate::actors::character::binding_paths(db, board, problems)?;
    for (key, _) in db.collections_of_all(pack) {
        for f in db.fields(pack, key)? {
            let refs = texture_refs(db, f)?;
            *counts.entry("texture pack items").or_default() += refs.len();
            let hit: BTreeSet<ContentId> = refs.into_iter().filter(|r| all.contains_key(r)).collect();
            if hit.is_empty() {
                continue;
            }
            let at = format!("texture pack {} {}", db.collection_name(key), db.field_name(f.key));
            let mut skipped = Vec::new();
            let mut found = BTreeMap::<(String, String), usize>::new();
            for (source, target, indices) in &bindings {
                let Some((last, steps)) = target.split_last() else { continue };
                if source.last() != Some(&f.key) {
                    continue;
                }
                if indices.iter().any(|&i| i != 0) {
                    skipped.push(format!("{at}: a binding with target indices {indices:x?} is not followed"));
                    continue;
                }
                for (b, _) in db.collections_of_all(board) {
                    if let Some(effect) = walk_effect(db, (board, b), steps)? {
                        *found.entry((effect, db.field_name(*last))).or_default() += 1;
                    }
                }
            }
            let judged: Vec<_> = found
                .into_iter()
                .map(|((effect, param), n)| {
                    let u = material_use(effects, &effect, &param, &BTreeMap::new());
                    (effect, param, n, u)
                })
                .collect();
            for id in &hit {
                let Some(out) = all.get_mut(id) else { continue };
                out.coverage.extend(skipped.iter().cloned());
                if judged.is_empty() {
                    out.unread.insert(at.clone());
                }
                for (effect, param, n, u) in &judged {
                    match u {
                        Ok(Some(u)) => {
                            out.add(u.clone(), format!("{at}, the board design: {n} boards' {effect} {param}"))
                        }
                        Ok(None) => {
                            out.unread.insert(format!("{at}, the board design: {effect} {param}"));
                        }
                        Err(e) => out.coverage.push(e.clone()),
                    }
                }
            }
        }
    }
    Ok(())
}

fn listed_refs(db: &Db, all: &mut BTreeMap<ContentId, Uses>, counts: &mut BTreeMap<&str, usize>) -> Result<()> {
    let boxlight = fnv1("ge_scene_boxlight");
    for (key, _) in db.collections_of_all(boxlight) {
        let Some(f) = db.field(boxlight, key, fnv1("ProjectedTexture"))? else { continue };
        let refs = texture_refs(db, f)?;
        *counts.entry("box light projections").or_default() += refs.len();
        let hit: BTreeSet<ContentId> = refs.into_iter().collect();
        for id in &hit {
            let Some(out) = all.get_mut(id) else { continue };
            let mut u = Use::of("plane", "local lights (projected texture array)", Upload::Array);
            u.stack = Stack::Level;
            out.add(u, format!("box light {}", db.collection_name(key)));
        }
    }
    let lynx = crate::particles::CLASS_LYNX_VFX;
    for (key, _) in db.collections_of_all(lynx) {
        for f in db.fields(lynx, key)? {
            let refs = texture_refs(db, f)?;
            *counts.entry("particle effect textures").or_default() += refs.len();
            let hit: BTreeSet<ContentId> = refs.into_iter().collect();
            for id in &hit {
                let Some(out) = all.get_mut(id) else { continue };
                let at = format!("particle effect {}", db.collection_name(key));
                if id.path().starts_with("fx/textures/") {
                    out.add(Use::of("plane", "particles", Upload::Rgba8), at);
                } else {
                    out.unread.insert(at);
                }
            }
        }
    }
    Ok(())
}

pub fn layer_sizes(content: &crate::content::GameContent, ids: &[ContentId]) -> Result<Vec<Vec<Size>>, String> {
    ids.iter()
        .map(|i| {
            let found = content.base_texture(i, &Want::NORMAL).map_err(|e| format!("{i}: {e}"))?;
            Ok(found.texture.levels.iter().map(|l| (l.width, l.height)).collect())
        })
        .collect()
}

pub fn is_texture(id: &ContentId) -> bool {
    id.kind() == Kind::Texture
}
