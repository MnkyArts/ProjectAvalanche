use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result};
use ssx_formats::gfx::avm1::Action;
use ssx_formats::gfx::place::PlaceObject;
use ssx_formats::gfx::shape::{DefineShape, MorphShape};
use ssx_formats::gfx::text::{EditText, Font, StaticText};
use ssx_formats::gfx::types::Rgba;
use ssx_formats::gfx::{Movie, Tag, TagRecord};

use super::ahead::{self, Ahead, Icon, Loader, MoviesAhead};
use crate::fs::{FE_ROOT, FileSource, PackageOrigin, contained, normalise};
use crate::geom::RectF;
use crate::image::{self, ImageData};

pub type MovieId = usize;
pub type ImageId = usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CharRef {
    pub movie: MovieId,
    pub id: u16,
}

#[derive(Clone, Debug)]
pub enum FrameTag {
    Place(Arc<PlaceObject>),
    Remove(u16),
}

#[derive(Clone, Debug, Default)]
pub struct FrameDef {
    pub tags: Vec<FrameTag>,
    pub actions: Vec<Arc<[Action]>>,
    pub init_actions: Vec<(u16, Arc<[Action]>)>,
    pub labels: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct TimelineDef {
    pub movie: MovieId,
    pub id: u16,
    pub frames: Vec<FrameDef>,
}

impl TimelineDef {
    pub fn frame_count(&self) -> u16 {
        self.frames.len() as u16
    }

    pub fn label_frame(&self, label: &str) -> Option<u16> {
        self.frames.iter().position(|f| f.labels.iter().any(|l| l.eq_ignore_ascii_case(label))).map(|i| i as u16 + 1)
    }

    fn build(movie: MovieId, id: u16, frame_count: u16, tags: &[TagRecord]) -> TimelineDef {
        let mut frames = Vec::with_capacity(usize::from(frame_count));
        let mut cur = FrameDef::default();
        for t in tags {
            match &t.tag {
                Tag::ShowFrame => frames.push(std::mem::take(&mut cur)),
                Tag::PlaceObject(p) => cur.tags.push(FrameTag::Place(Arc::new((**p).clone()))),
                Tag::RemoveObject2 { depth } => cur.tags.push(FrameTag::Remove(*depth)),
                Tag::DoAction(a) => cur.actions.push(Arc::from(a.as_slice())),
                Tag::DoInitAction { sprite_id, actions } => {
                    cur.init_actions.push((*sprite_id, Arc::from(actions.as_slice())))
                }
                Tag::FrameLabel { name, .. } => cur.labels.push(name.clone()),
                _ => {}
            }
        }
        let n = usize::from(frame_count.max(1));
        frames.resize_with(n, FrameDef::default);
        frames.truncate(n);
        TimelineDef { movie, id, frames }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitmapDef {
    pub image: ImageId,
    pub rect: [u32; 4],
    pub size: [u32; 2],
}

impl BitmapDef {
    pub fn of_rect(image: ImageId, rect: [u32; 4]) -> Self {
        BitmapDef { image, rect, size: [rect[2] - rect[0], rect[3] - rect[1]] }
    }

    pub fn width(&self) -> u32 {
        self.rect[2] - self.rect[0]
    }

    pub fn height(&self) -> u32 {
        self.rect[3] - self.rect[1]
    }

    pub fn texel_to_pixel(&self) -> crate::geom::Mat2d {
        let k = |size: u32, texels: u32| if texels == 0 { 1.0 } else { size as f32 / texels as f32 };
        crate::geom::Mat2d::scale(k(self.size[0], self.width()), k(self.size[1], self.height()))
    }
}

#[derive(Clone, Debug)]
pub enum Character {
    Shape(Arc<DefineShape>),
    Morph(Arc<MorphShape>),
    Sprite(Arc<TimelineDef>),
    EditText(Arc<EditText>),
    Text(Arc<StaticText>),
    Bitmap(BitmapDef),
    Font(Arc<Font>),
}

impl Character {
    pub fn kind(&self) -> &'static str {
        match self {
            Character::Shape(_) => "shape",
            Character::Morph(_) => "morph shape",
            Character::Sprite(_) => "sprite",
            Character::EditText(_) => "edit text",
            Character::Text(_) => "static text",
            Character::Bitmap(_) => "bitmap",
            Character::Font(_) => "font",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Import {
    pub url: String,
    pub name: String,
    pub target: Option<CharRef>,
}

#[derive(Clone, Debug)]
pub struct MovieDef {
    pub path: String,
    pub dir: String,
    pub version: u8,
    pub frame_rate: f32,
    pub stage: RectF,
    pub background: Option<Rgba>,
    pub swf_name: String,
    pub root: Arc<TimelineDef>,
    pub chars: HashMap<u16, Character>,
    pub exports: HashMap<String, u16>,
    pub imports: HashMap<u16, Import>,
    pub scaling_grids: HashMap<u16, RectF>,
}

pub type MovieBuilder = Arc<dyn Fn(&mut Library) -> Result<MovieId> + Send + Sync>;

pub struct Library {
    fs: Arc<dyn FileSource>,
    ahead: Option<Ahead>,
    movies_ahead: Option<MoviesAhead>,
    /// The menus' loads made ready on threads (`movie_ready`), while `load_async` is on.
    loader: Option<Loader>,
    /// A movie's or a picture's load waits till it's been made ready, the frames going on meanwhile (the menus).
    pub load_async: bool,
    movies: Vec<MovieDef>,
    by_path: HashMap<String, MovieId>,
    builders: HashMap<String, MovieBuilder>,
    images: Vec<Arc<ImageData>>,
    image_by_path: HashMap<String, ImageId>,
    font_lib: HashMap<String, Arc<Font>>,
    pub log: Vec<String>,
    package_movies: HashMap<MovieId, PackageOrigin>,
    fallback: Vec<Arc<Font>>,
    disc_fallback: Vec<Arc<Font>>,
    japanese_wrap: bool,
    disc_glyphs: HashMap<u16, (usize, usize)>,
    package_ot: Vec<Arc<crate::ot::OtFont>>,
    text_budget: crate::ot::Budget,
    import_depth: usize,
    text_images: HashMap<(Option<String>, String), Option<BitmapDef>>,
    text_image_budgets: HashMap<Option<String>, TextImageBudget>,
    /// The equipment's icons loaded (each icon's name: its movie), for the icons rendered from the 3-D models to take
    /// the originals' places (the HD Icons mod).
    icon_movies: HashMap<String, MovieId>,
    /// Icons rendered (or read from disk) before their movies were loaded (asked for ahead), oldest first: shown at
    /// once when they are.
    /// Each icon's picture as in the library (its image, its width and height): rendered (or read from disk) before
    /// its movie was loaded (asked for ahead), or its movie's; a list draws an item from it while its cell loads.
    icon_ready: HashMap<String, (ImageId, u32, u32)>,
    /// The icons' pictures made finer (by their own pixels' key), so each is made so once.
    icon_finer: HashMap<u64, ImageData>,
    /// The image movie being made is a baked icon's (the HD Icons mod: shown at the game's icon size, not made finer,
    /// not asked to be rendered).
    baked_now: bool,
}

#[derive(Debug, Default)]
struct TextImageBudget {
    sources: usize,
    pixels: u64,
    logged: usize,
}

// PORT(choice): an `<img src>` with `img://` or `imgps://` (ProcessImageTags 0x826C8088 hands such a URL to the game's
// image creator 0x825A4050, which opens the name with `.xpr` for its extension through the EA file system and its
// `http:` and `gamerpic:` handlers, else the name as it is) is a path below `data/common/fe/` through the UI's file
// source: no further scheme or drive (a `:` refuses it), no climbing out (`fs::contained`), only the disc's front end
// or — for a package's movie — its own package's folder `mods/<package>/` (the content registry's textures), the
// `.xpr` beside a name first as the creator opens it. A source longer than 1 024 bytes is refused, and an image wider
// or taller than 4 096 pixels. Each origin — the disc's movies, each package's movies — has a budget of its own, so one
// package's sources never take another's: at most 256 sources remembered (loaded, failed or refused alike; past them a
// source is refused untried) and at most 2^26 pixels of loaded images (256 MiB as RGBA8, four images of 4 096 × 4 096).
// The text images of N origins hold at most N × 256 MiB, N being the disc and the packages that supply a movie. A
// refused or failed image draws nothing; an origin logs at most 16 such problems, then one line saying later ones go
// unlogged (nothing in the game empties the library's log). The console reads any path and URL its file system takes,
// as many as its memory holds.
pub const MAX_TEXT_IMAGE_FILES: usize = 256;
pub const MAX_TEXT_IMAGE_SIDE: u32 = 4096;
pub const MAX_TEXT_IMAGE_PIXELS: u64 = 1 << 26;
pub const MAX_TEXT_IMAGE_SRC_BYTES: usize = 1024;
pub const MAX_TEXT_IMAGE_LOG: usize = 16;
pub const MAX_CSS_FILE_BYTES: usize = 1 << 20;

pub const MAX_IMPORT_DEPTH: usize = 16;
/// The game's equipment icons' size (pixels): a baked icon's shown so.
const BAKED_ICON_SIZE: (u32, u32) = (84, 48);
pub const MAX_MOVIES: usize = 8192;

// PORT(choice): a package's picture a whole number of times as large as the one it replaces is that picture drawn
// finer: it keeps the original's place and size. The console loads its own pictures alone.
fn times_finer(picture: (u32, u32), original: (u32, u32)) -> u32 {
    let times = picture.0.checked_div(original.0).unwrap_or(1).max(1);
    let whole = original.0.checked_mul(times) == Some(picture.0) && original.1.checked_mul(times) == Some(picture.1);
    if whole { times } else { 1 }
}

fn origin_name(origin: &Option<String>) -> String {
    origin.as_deref().map_or_else(|| "the disc's movies".to_string(), |p| format!("package {p}"))
}

pub fn movie_key(rel: &str) -> String {
    let mut k = normalise(rel);
    if let Some(stem) = k.strip_suffix(".swf") {
        k = format!("{stem}.gfx");
    }
    if let Some(rest) = k.strip_prefix(FE_ROOT) {
        k = rest.to_string();
    }
    k
}

pub(crate) fn first_glyphs(fonts: &[Arc<Font>]) -> HashMap<u16, (usize, usize)> {
    let mut out = HashMap::new();
    for (i, f) in fonts.iter().enumerate() {
        for &code in &f.codes {
            let Some(c) = char::from_u32(u32::from(code)) else { continue };
            if !out.contains_key(&code)
                && let Some(glyph) = crate::text::glyph_index(f, c)
            {
                out.insert(code, (i, glyph));
            }
        }
    }
    out
}

impl Library {
    pub fn new(fs: Box<dyn FileSource>) -> Self {
        Library {
            fs: Arc::from(fs),
            ahead: None,
            movies_ahead: None,
            loader: None,
            load_async: false,
            movies: Vec::new(),
            by_path: HashMap::new(),
            builders: HashMap::new(),
            images: Vec::new(),
            image_by_path: HashMap::new(),
            font_lib: HashMap::new(),
            log: Vec::new(),
            package_movies: HashMap::new(),
            fallback: Vec::new(),
            disc_fallback: Vec::new(),
            japanese_wrap: false,
            disc_glyphs: HashMap::new(),
            package_ot: Vec::new(),
            text_budget: crate::ot::Budget::default(),
            import_depth: 0,
            text_images: HashMap::new(),
            text_image_budgets: HashMap::new(),
            icon_movies: HashMap::new(),
            icon_ready: HashMap::new(),
            icon_finer: HashMap::new(),
            baked_now: false,
        }
    }

    // PORT(choice): the URL is a path below `data/common/fe/` through the UI's file source, as a movie's `loadMovie`:
    // no scheme or drive (a `:` refuses it), no climbing out (`fs::contained`), a package's own folder
    // `mods/<package>/` only for that package's movie, at most 1 MiB; a refused or missing file reads as a failed load
    // (`onLoad(false)`). The console's loader opens any path or URL its file system takes.
    pub fn css_file(&self, by: Option<MovieId>, url: &str) -> Result<Vec<u8>, String> {
        if url.contains(':') {
            return Err(format!("{url}: not a path inside the front end"));
        }
        let Some(rel) = contained(url).filter(|r| !r.is_empty()) else {
            return Err(format!("{url}: not a path inside the front end"));
        };
        if let Some(after) = rel.strip_prefix("mods/") {
            let ns = after.split('/').next().unwrap_or("");
            if by.and_then(|m| self.origin(m)).map(|o| o.source.as_str()) != Some(ns) {
                return Err(format!("{url}: another package's folder"));
            }
        }
        let bytes = self.fs.read(&format!("{FE_ROOT}{rel}")).ok_or_else(|| format!("{url}: no such file"))?;
        if bytes.len() > MAX_CSS_FILE_BYTES {
            return Err(format!("{url}: {} bytes (at most {MAX_CSS_FILE_BYTES})", bytes.len()));
        }
        Ok(bytes)
    }

    fn text_image_key(&self, movie: MovieId, src: &str) -> Option<(Option<String>, String)> {
        (src.starts_with("img://") || src.starts_with("imgps://"))
            .then(|| (self.origin(movie).map(|o| o.source.clone()), src.to_string()))
    }

    fn text_image_file(&self, movie: MovieId, src: &str) -> Option<Result<String, String>> {
        let rest = src.strip_prefix("img://").or_else(|| src.strip_prefix("imgps://"))?;
        let Some(rel) = contained(rest).filter(|r| !r.is_empty() && !rest.contains(':')) else {
            return Some(Err(format!("{src}: not a path inside the front end")));
        };
        if let Some(after) = rel.strip_prefix("mods/") {
            let ns = after.split('/').next().unwrap_or("");
            if self.origin(movie).map(|o| o.source.as_str()) != Some(ns) {
                return Some(Err(format!("{src}: another package's folder")));
            }
        }
        let stem = rel.rsplit_once('.').map_or(rel.as_str(), |(stem, _)| stem);
        let xpr = format!("{FE_ROOT}{stem}.xpr");
        Some(Ok(if self.fs.exists(&xpr) { xpr } else { format!("{FE_ROOT}{rel}") }))
    }

    pub fn load_text_images<'s>(&mut self, movie: MovieId, srcs: impl IntoIterator<Item = &'s str>) {
        for src in srcs {
            let Some(key) = self.text_image_key(movie, src) else { continue };
            if self.text_images.contains_key(&key) {
                continue;
            }
            let origin = key.0.clone();
            let shown = crate::avm1::cut(src, 128);
            if src.len() > MAX_TEXT_IMAGE_SRC_BYTES {
                let why = format!("{shown}…: {} bytes (at most {MAX_TEXT_IMAGE_SRC_BYTES})", src.len());
                self.text_image_problem(&origin, format!("text image refused: {why}"));
                continue;
            }
            if self.text_image_budgets.get(&origin).is_some_and(|b| b.sources >= MAX_TEXT_IMAGE_FILES) {
                let why = format!("{shown}: {MAX_TEXT_IMAGE_FILES} sources of {} tried", origin_name(&origin));
                self.text_image_problem(&origin, format!("text image refused: {why}"));
                continue;
            }
            let Some(file) = self.text_image_file(movie, src) else { continue };
            self.text_image_budgets.entry(origin.clone()).or_default().sources += 1;
            let file = match file {
                Err(why) => {
                    self.text_image_problem(&origin, format!("text image refused: {}", crate::avm1::cut(&why, 160)));
                    self.text_images.insert(key, None);
                    continue;
                }
                Ok(f) => f,
            };
            let used = self.text_image_budgets.get(&origin).map_or(0, |b| b.pixels);
            let loaded = match image::load(self.fs.as_ref(), &file) {
                Ok(img) if img.width > MAX_TEXT_IMAGE_SIDE || img.height > MAX_TEXT_IMAGE_SIDE => {
                    let why = format!("{shown}: {} x {} pixels", img.width, img.height);
                    self.text_image_problem(&origin, format!("text image refused: {why}"));
                    None
                }
                Ok(img) if used + u64::from(img.width) * u64::from(img.height) > MAX_TEXT_IMAGE_PIXELS => {
                    let why = format!(
                        "{shown}: {} x {} pixels past {} of {}",
                        img.width,
                        img.height,
                        MAX_TEXT_IMAGE_PIXELS,
                        origin_name(&origin)
                    );
                    self.text_image_problem(&origin, format!("text image refused: {why}"));
                    None
                }
                Ok(img) => {
                    let (w, h) = (img.width, img.height);
                    self.text_image_budgets.entry(origin.clone()).or_default().pixels += u64::from(w) * u64::from(h);
                    let id = self.insert_image(img);
                    Some(BitmapDef::of_rect(id, [0, 0, w, h]))
                }
                Err(e) => {
                    let why = format!("{e:#}");
                    self.text_image_problem(&origin, format!("text image {shown}: {}", crate::avm1::cut(&why, 160)));
                    None
                }
            };
            self.text_images.insert(key, loaded);
        }
    }

    #[cfg(test)]
    pub(crate) fn text_image_sources(&self, origin: Option<&str>) -> usize {
        self.text_images.keys().filter(|(o, _)| o.as_deref() == origin).count()
    }

    fn text_image_problem(&mut self, origin: &Option<String>, line: String) {
        let budget = self.text_image_budgets.entry(origin.clone()).or_default();
        if budget.logged < MAX_TEXT_IMAGE_LOG {
            budget.logged += 1;
            self.log.push(line);
        } else if budget.logged == MAX_TEXT_IMAGE_LOG {
            budget.logged += 1;
            self.log.push(format!(
                "text images of {}: {MAX_TEXT_IMAGE_LOG} problems logged, later ones are not",
                origin_name(origin)
            ));
        }
    }

    pub fn text_image(&self, movie: MovieId, src: &str, roots: &[MovieId]) -> Option<BitmapDef> {
        if let Some(key) = self.text_image_key(movie, src) {
            return self.text_images.get(&key).copied().flatten();
        }
        let r = self.export(movie, src).or_else(|| self.export_from_importers(movie, src, roots))?;
        match self.resolve(r)? {
            (_, Character::Bitmap(b)) => Some(*b),
            _ => None,
        }
    }

    pub fn origin(&self, movie: MovieId) -> Option<&PackageOrigin> {
        self.package_movies.get(&movie)
    }

    pub fn has_package_movies(&self) -> bool {
        !self.package_movies.is_empty()
    }

    pub fn forget_movies(&mut self, changed: impl Fn(&str) -> bool) -> usize {
        self.ahead = None;
        let keys: Vec<String> = self.by_path.keys().filter(|k| changed(&format!("{FE_ROOT}{k}"))).cloned().collect();
        for k in &keys {
            self.by_path.remove(k);
        }
        keys.len()
    }

    pub fn japanese_wrap(&self) -> bool {
        self.japanese_wrap
    }

    pub fn fallback_fonts(&self) -> &[Arc<Font>] {
        &self.fallback
    }

    pub fn disc_fallback(&self) -> &[Arc<Font>] {
        &self.disc_fallback
    }

    pub fn disc_glyph(&self, c: char) -> Option<(&Arc<Font>, usize)> {
        let code = u16::try_from(u32::from(c)).ok()?;
        let &(font, glyph) = self.disc_glyphs.get(&code)?;
        Some((&self.disc_fallback[font], glyph))
    }

    pub fn package_ot(&self) -> &[Arc<crate::ot::OtFont>] {
        &self.package_ot
    }

    pub fn text_budget(&self) -> &crate::ot::Budget {
        &self.text_budget
    }

    pub fn files(&self) -> &dyn FileSource {
        self.fs.as_ref()
    }

    pub fn movie(&self, id: MovieId) -> &MovieDef {
        &self.movies[id]
    }

    pub fn movies(&self) -> &[MovieDef] {
        &self.movies
    }

    pub fn image(&self, id: ImageId) -> &Arc<ImageData> {
        &self.images[id]
    }

    pub fn images(&self) -> &[Arc<ImageData>] {
        &self.images
    }

    pub fn movie_by_path(&self, rel: &str) -> Option<MovieId> {
        self.by_path.get(&movie_key(rel)).copied()
    }

    pub fn insert_movie(&mut self, m: MovieDef) -> MovieId {
        self.insert_movie_from(m, None)
    }

    pub fn insert_movie_from(&mut self, m: MovieDef, origin: Option<PackageOrigin>) -> MovieId {
        let id = self.movies.len();
        self.by_path.insert(m.path.clone(), id);
        self.movies.push(m);
        if let Some(o) = origin {
            self.package_movies.insert(id, o);
        }
        id
    }

    pub fn insert_image(&mut self, img: ImageData) -> ImageId {
        self.images.push(Arc::new(img));
        self.images.len() - 1
    }

    pub fn reload_images(&mut self, changed: impl Fn(&str) -> bool) -> usize {
        let mut n = 0;
        for i in 0..self.images.len() {
            let source = self.images[i].source.clone();
            if !changed(&source) {
                continue;
            }
            match image::load(self.fs.as_ref(), &source) {
                Ok(img) => {
                    self.images[i] = Arc::new(sharpen_button_icon(img));
                    n += 1;
                }
                Err(e) => self.log.push(format!("reloading {source}: {e:#}")),
            }
        }
        n
    }

    pub fn load_font_library(&mut self, region: &str) -> Result<MovieId> {
        let id = self.load_movie(&format!("gfxfontlib/{region}/gfxfontlib.gfx"))?;
        self.japanese_wrap = region == "jp";
        let mut fonts: Vec<Arc<Font>> = self.movies[id]
            .chars
            .values()
            .filter_map(|c| match c {
                Character::Font(f) if !f.glyphs.is_empty() => Some(f.clone()),
                _ => None,
            })
            .collect();
        fonts.sort_by_key(|f| f.id);
        self.disc_fallback = fonts.clone();
        for f in fonts {
            self.font_lib.insert(f.name.clone(), f);
        }
        let other = if region == "jp" { "na" } else { "jp" };
        let file = format!("{FE_ROOT}gfxfontlib/{other}/gfxfontlib.gfx");
        match self.fs.read(&file).map(|d| Movie::parse(&d)) {
            Some(Ok(m)) => self.disc_fallback.extend(m.tags.iter().filter_map(|t| match &t.tag {
                Tag::Font(f) if !f.glyphs.is_empty() => Some(Arc::new(f.clone())),
                _ => None,
            })),
            Some(Err(e)) => self.log.push(format!("{file}: the other region's fonts not read: {e}")),
            None => self.log.push(format!("{file}: not found (the other region's fonts)")),
        }
        self.disc_glyphs = first_glyphs(&self.disc_fallback);
        self.apply_package_fonts(region);
        Ok(id)
    }

    pub fn apply_package_fonts(&mut self, region: &str) {
        let Some(content) = self.fs.content() else { return };
        self.fallback.clear();
        self.package_ot.clear();
        for pf in content.package_fonts() {
            let mut font = pf.font.font.clone();
            match &pf.replaces {
                Some(lib) if lib.region == region => font.name = lib.name.clone(),
                Some(_) => continue,
                None => font.name = pf.id.as_str().to_string(),
            }
            let font = Arc::new(font);
            self.font_lib.insert(font.name.clone(), font.clone());
            self.fallback.push(font);
            let bytes = ssx_content::font::lazy::Bytes(pf.font.bytes.clone());
            match crate::ot::OtFont::open(pf.id.as_str(), bytes, &ssx_content::font::Limits::default()) {
                Ok(f) => self.package_ot.push(Arc::new(f)),
                Err(e) => self.log.push(format!("font {}: not shaped: {e}", pf.id.as_str())),
            }
        }
    }

    pub fn font_library(&self) -> &HashMap<String, Arc<Font>> {
        &self.font_lib
    }

    // TODO(guess): a zero-glyph font resolves by name to the font library's export (the disc's placeholders match by name); settle: Scaleform's FontLib / FontMap lookup (font library set up at 0x82594A68).
    pub fn font_for(&self, owner: MovieId, font_id: Option<u16>, face: Option<&str>) -> Option<Arc<Font>> {
        let own = font_id.and_then(|i| match self.resolve(CharRef { movie: owner, id: i }) {
            Some((_, Character::Font(f))) => Some(f.clone()),
            _ => None,
        });
        if let Some(f) = own.as_ref().filter(|f| !f.glyphs.is_empty() && face.is_none_or(|n| n == f.name)) {
            return Some(f.clone());
        }
        let name = face.map(str::to_string).or_else(|| own.as_ref().map(|f| f.name.clone()))?;
        self.font_lib.get(&name).cloned()
    }

    pub fn resolve(&self, r: CharRef) -> Option<(CharRef, &Character)> {
        let mut r = r;
        for _ in 0..16 {
            let m = self.movies.get(r.movie)?;
            if let Some(c) = m.chars.get(&r.id) {
                return Some((r, c));
            }
            r = m.imports.get(&r.id)?.target?;
        }
        None
    }

    pub fn export(&self, movie: MovieId, name: &str) -> Option<CharRef> {
        let m = self.movies.get(movie)?;
        let id = m
            .exports
            .get(name)
            .or_else(|| m.exports.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|e| e.1))?;
        self.resolve(CharRef { movie, id: *id }).map(|(r, _)| r)
    }

    pub fn export_from_importers(&self, movie: MovieId, name: &str, roots: &[MovieId]) -> Option<CharRef> {
        let mut current = movie;
        for &i in roots {
            if i == movie {
                continue;
            }
            let Some(m) = self.movies.get(i) else { continue };
            if m.imports.values().any(|imp| imp.target.is_some_and(|t| t.movie == current)) {
                if let Some(r) = self.export(i, name) {
                    return Some(r);
                }
                current = i;
            }
        }
        None
    }

    pub fn scaling_grid(&self, r: CharRef) -> Option<RectF> {
        self.movies.get(r.movie)?.scaling_grids.get(&r.id).copied()
    }

    fn image_file(&mut self, path: &str) -> Option<ImageId> {
        if let Some(&id) = self.image_by_path.get(path) {
            return Some(id);
        }
        let loaded = match self.take_movie_image_ahead(path) {
            Some(img) => Ok(img),
            None => image::load(self.fs.as_ref(), path),
        };
        match loaded {
            Ok(img) => {
                let id = self.images.len();
                self.images.push(Arc::new(sharpen_button_icon(img)));
                self.image_by_path.insert(path.to_string(), id);
                Some(id)
            }
            Err(e) => {
                self.log.push(format!("{e:#}"));
                None
            }
        }
    }

    fn load_image_movie(&mut self, key: &str, file: &str) -> Result<MovieId> {
        let img = match self.take_movie_image_ahead(file) {
            Some(img) => img,
            None => image::load(self.fs.as_ref(), file).with_context(|| format!("loading {file} as an image"))?,
        };
        self.image_movie(key, file, img)
    }

    pub fn add_image_movie(&mut self, rel: &str, img: ImageData) -> Result<MovieId> {
        let key = movie_key(rel);
        if self.builders.contains_key(&key) || self.fs.exists(&format!("{FE_ROOT}{key}")) {
            anyhow::bail!("{key}: a movie of that path exists");
        }
        if let Some(&id) = self.by_path.get(&key) {
            return Ok(id);
        }
        if self.movies.len() >= MAX_MOVIES {
            anyhow::bail!("{key}: the library holds {MAX_MOVIES} movies already");
        }
        if img.rgba.len() as u64 != u64::from(img.width) * u64::from(img.height) * 4 {
            anyhow::bail!("{key}: {} bytes of RGBA for {} x {} pixels", img.rgba.len(), img.width, img.height);
        }
        self.image_movie(&key, &key, img)
    }

    // TODO(guess): the image movie's layout (one frame, the bitmap at depth 1 at 0, 0, the stage the image's size, 30 fps) follows Flash's loadMovie of a bitmap; settle: Scaleform's load-queue image branch.
    fn image_movie(&mut self, key: &str, file: &str, img: ImageData) -> Result<MovieId> {
        let baked = std::mem::take(&mut self.baked_now);
        let (w, h) = (img.width, img.height);
        // A port addition: a rider portrait a mod replaces with a sharper picture (of the same shape) shows at the game's
        // portrait size (88 x 256 pixels), its texels finer.
        // (a baked equipment icon: the game's icon's size (84 x 48 pixels), its texels finer)
        let shown = if baked {
            BAKED_ICON_SIZE
        } else if file.to_ascii_lowercase().contains("riderportraitslarge")
            && (w, h) != (88, 256)
            && u64::from(w) * 256 == u64::from(h) * 88
        {
            (88, 256)
        } else {
            let finer = self.fs.replaced_size(file).map_or(1, |original| times_finer((w, h), original));
            (w / finer, h / finer)
        };
        // (a controller button's picture: drawn from one made finer, at its own size)
        let img = sharpen_button_icon(img);
        // A port addition (the HD Icons mod): the equipment's small icons drawn from a picture made finer (each texel
        // four, smoothly, its edges sharpened): drawn larger than they are, they're smooth, not blocky, till the one
        // rendered from the 3-D model takes their place.
        let icon = !baked
            && ssx_core::icon_studio::enabled()
            && file.to_ascii_lowercase().contains("equipmenticons")
            && w <= 256
            && h <= 256
            && w > 0
            && h > 0;
        // (one rendered already (asked for ahead): its picture at once)
        let icon_key = if icon { Some(ssx_core::icon_studio::icon_name(key)) } else { None };
        let waiting = icon_key.as_ref().and_then(|n| self.icon_ready.get(n).copied());
        let ready = waiting.is_some();
        let img = match waiting {
            Some(_) => ImageData { width: 0, height: 0, rgba: Vec::new(), source: String::new() },
            None if icon => {
                // (made finer once a picture: a shop's suits share their pieces' pictures, a list's worth a scroll)
                let k = icon_pixels(&img);
                match self.icon_finer.get(&k) {
                    Some(done) => done.clone(),
                    None => {
                        let done = finer(&img, ICON_FINER);
                        if self.icon_finer.len() >= 512 {
                            self.icon_finer.clear();
                        }
                        self.icon_finer.insert(k, done.clone());
                        done
                    }
                }
            }
            None => img,
        };
        let (tw, th, image) = match waiting {
            Some((image, w, h)) => (w, h, image),
            None => {
                let (w, h) = (img.width, img.height);
                (w, h, self.insert_image(img))
            }
        };
        if let Some(n) = icon_key {
            self.icon_ready.insert(n, (image, tw, th));
        }
        // (a baked icon: its picture for a list to draw while its cell loads, as a rendered one's)
        if baked {
            self.icon_ready.insert(ssx_core::icon_studio::icon_name(key), (image, tw, th));
        }
        let id = self.movies.len();
        let dir = file.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
        let place = PlaceObject {
            version: 2,
            flags: PlaceObject::HAS_CHARACTER | 0x04,
            flags3: 0,
            depth: 1,
            class_name: None,
            character_id: Some(1),
            matrix: Some(ssx_formats::gfx::types::Matrix::IDENTITY),
            color_transform: None,
            ratio: None,
            name: None,
            clip_depth: None,
            filters: Vec::new(),
            blend_mode: None,
            cache_as_bitmap: None,
            visible: None,
            background: None,
            clip_actions: None,
        };
        let frame = FrameDef { tags: vec![FrameTag::Place(Arc::new(place))], ..Default::default() };
        let mut chars = HashMap::new();
        chars.insert(1, Character::Bitmap(BitmapDef { image, rect: [0, 0, tw, th], size: [shown.0, shown.1] }));
        self.movies.push(MovieDef {
            path: key.to_string(),
            dir,
            version: 8,
            frame_rate: 30.0,
            stage: RectF::new(0.0, 0.0, shown.0 as f32 * 20.0, shown.1 as f32 * 20.0),
            background: None,
            swf_name: String::new(),
            root: Arc::new(TimelineDef { movie: id, id: 0, frames: vec![frame] }),
            chars,
            exports: HashMap::new(),
            imports: HashMap::new(),
            scaling_grids: HashMap::new(),
        });
        self.by_path.insert(key.to_string(), id);
        // (an equipment icon: rendered from its 3-D model, to show in its place once it's ready)
        if icon {
            let name = ssx_core::icon_studio::icon_name(key);
            self.icon_movies.insert(name.clone(), id);
            if !ready {
                ssx_core::icon_studio::request(&name);
            }
        }
        Ok(id)
    }

    /// A port addition (the HD Icons mod): the equipment's icons rendered from their 3-D models since last
    /// time, shown in the originals' places (each picture keeps its place and size on the screen, its texels finer).
    /// How many were put in.
    pub fn apply_rendered_icons(&mut self) -> usize {
        let mut n = 0;
        for icon in ssx_core::icon_studio::take_rendered() {
            if icon.width == 0
                || icon.height == 0
                || icon.rgba.len() as u64 != u64::from(icon.width) * u64::from(icon.height) * 4
            {
                continue;
            }
            let source = format!("rendered icon {}", icon.name);
            let (w, h) = (icon.width, icon.height);
            // (asked for ahead, its movie not loaded yet: a picture of the library's, for when it is (and for a list
            // to draw meanwhile))
            let Some(&movie) = self.icon_movies.get(&icon.name) else {
                let image = match self.icon_ready.get(&icon.name).copied() {
                    Some((image, ..)) => {
                        self.images[image] = Arc::new(ImageData { width: w, height: h, rgba: icon.rgba, source });
                        image
                    }
                    None => self.insert_image(ImageData { width: w, height: h, rgba: icon.rgba, source }),
                };
                self.icon_ready.insert(icon.name.clone(), (image, w, h));
                continue;
            };
            let Some(m) = self.movies.get_mut(movie) else { continue };
            let Some(Character::Bitmap(b)) = m.chars.get_mut(&1) else { continue };
            let image = b.image;
            b.rect = [0, 0, w, h];
            self.images[image] = Arc::new(ImageData { width: w, height: h, rgba: icon.rgba, source });
            self.icon_ready.insert(icon.name.clone(), (image, w, h));
            n += 1;
        }
        n
    }

    /// An equipment icon's picture as the library has it (its name as asked for: `griff_top_7`), if it has it: a list
    /// draws its item from it while its cell loads.
    pub fn icon_bitmap(&self, name: &str) -> Option<BitmapDef> {
        let &(image, w, h) = self.icon_ready.get(name)?;
        (w > 0 && h > 0).then(|| BitmapDef::of_rect(image, [0, 0, w, h]))
    }

    pub fn add_builder(&mut self, rel: &str, builder: MovieBuilder) -> Result<()> {
        let key = movie_key(rel);
        if self.by_path.contains_key(&key)
            || self.builders.contains_key(&key)
            || self.fs.exists(&format!("{FE_ROOT}{key}"))
        {
            anyhow::bail!("the movie {key} exists already");
        }
        self.builders.insert(key, builder);
        Ok(())
    }

    pub fn load_movie(&mut self, rel: &str) -> Result<MovieId> {
        let key = movie_key(rel);
        if let Some(&id) = self.by_path.get(&key) {
            return Ok(id);
        }
        let _lag = ssx_core::lag::part(|| format!("movie {key}"));
        if self.movies.len() >= MAX_MOVIES {
            anyhow::bail!("{key}: the library holds {MAX_MOVIES} movies already");
        }
        if self.import_depth >= MAX_IMPORT_DEPTH {
            anyhow::bail!("{key}: imports nested deeper than {MAX_IMPORT_DEPTH}");
        }
        if self.builders.contains_key(&key)
            && let Some((data, origin)) = self.fs.port_override(&key)
        {
            return self.parse_movie(&key, &format!("{FE_ROOT}{key}"), &data, Some(origin));
        }
        if let Some(build) = self.builders.get(&key).cloned() {
            let id = build(self).with_context(|| format!("building {key}"))?;
            if self.movies.get(id).is_none_or(|m| m.path != key) {
                anyhow::bail!("the builder of {key} added no movie of that path");
            }
            return Ok(id);
        }
        // (the HD Icons mod: a suit's equipment icon, `<picture>~with-<other>~glow.dds`: the same picture, a movie of
        // its own (its rendered picture shows the suit's other half, and glows))
        let file = icon_file(&key);
        match self.loader.as_ref().and_then(|l| l.take_icon(&key)) {
            Some(Icon::Baked(icon)) => {
                let source = format!("baked icon {}", icon.name);
                let img = ImageData { width: icon.width, height: icon.height, rgba: icon.rgba, source };
                self.baked_now = true;
                return self.image_movie(&key, &file, img);
            }
            Some(Icon::Game(img, finer)) => {
                if let Some((k, done)) = finer {
                    if self.icon_finer.len() >= 512 {
                        self.icon_finer.clear();
                    }
                    self.icon_finer.insert(k, done);
                }
                return self.image_movie(&key, &file, img);
            }
            None => {}
        }
        // (the HD Icons mod: an icon baked (its rendered picture kept in the mod's folder): its picture loaded in the
        // original's place, at once)
        if key.contains("equipmenticons/")
            && let Some(icon) = ssx_core::icon_studio::baked(&ssx_core::icon_studio::icon_name(&key))
        {
            let source = format!("baked icon {}", icon.name);
            let img = ImageData { width: icon.width, height: icon.height, rgba: icon.rgba, source };
            self.baked_now = true;
            return self.image_movie(&key, &file, img);
        }
        if let Some(img) = self.take_ahead(&file) {
            return self.image_movie(&key, &file, img);
        }
        if self.fs.is_content_image(&file) {
            return self.load_image_movie(&key, &file);
        }
        if let Some(parsed) = self.take_movie_ahead(&file) {
            let origin = self.fs.package_origin(&file);
            return self.add_movie(&key, &file, parsed, origin);
        }
        if let Some(img) = self.take_movie_image_ahead(&file) {
            return self.image_movie(&key, &file, img);
        }
        let data = self.fs.read(&file).with_context(|| format!("movie {file} not found"))?;
        if !ahead::is_movie(&data) {
            return self.load_image_movie(&key, &file);
        }
        let origin = self.fs.package_origin(&file);
        self.parse_movie(&key, &file, &data, origin)
    }

    /// Whether a load can be done now without holding the frame up (`load_async`): the library has it, or it has been
    /// made ready; else it's asked for.
    pub fn movie_ready(&mut self, rel: &str) -> bool {
        if !self.load_async {
            return true;
        }
        let key = movie_key(rel);
        self.ready(&key, true)
    }

    /// Loads the menus will want made ready beforehand, behind those they wait for.
    pub fn make_ready(&mut self, rels: &[&str]) {
        for rel in rels {
            let key = movie_key(rel);
            self.ready(&key, false);
        }
    }

    fn ready(&mut self, key: &str, wanted: bool) -> bool {
        if self.by_path.contains_key(key) || self.builders.contains_key(key) {
            return true;
        }
        if let Some(a) = &self.movies_ahead
            && a.has_movie(&format!("{FE_ROOT}{key}"))
        {
            return true;
        }
        if self.loader.as_ref().is_some_and(|l| !l.is_current(self.fs.as_ref())) {
            self.loader = None;
        }
        if self.loader.is_none() {
            match Loader::start(&self.fs) {
                Ok(l) => self.loader = Some(l),
                Err(e) => {
                    self.load_async = false;
                    self.log.push(format!("loader: no thread ({e}); each movie is loaded at once"));
                    return true;
                }
            }
        }
        let Some(loader) = self.loader.as_mut() else { return true };
        let (by_path, builders) = (&self.by_path, &self.builders);
        loader.ready(key, wanted, || match key.ends_with(".gfx") {
            true => by_path.keys().chain(builders.keys()).cloned().collect(),
            false => Default::default(),
        })
    }

    pub fn parse_ahead(&mut self, rels: impl IntoIterator<Item = String>) {
        let keys: Vec<String> = rels
            .into_iter()
            .map(|r| movie_key(&r))
            .filter(|k| !self.by_path.contains_key(k) && !self.builders.contains_key(k))
            .collect();
        if keys.is_empty() {
            return;
        }
        // PORT(choice): the movies a view will load are parsed (with the movies they import and their external images
        // decoded) beforehand on a thread, and the load takes the parsed movie and the decoded images instead of
        // reading, parsing and decoding them on the main thread. The shell asks when a level's load starts for the
        // HUD's view `views/hud.gfx`, and in the frame the level's loaded data arrives (before its spawn), once the
        // view is in the library, for the views
        // of the HUD's containers as the framework's ViewMap names them (`GameUi::hud_view_files`: seven
        // `views/hud/*container.swf` on the disc); the movies the library holds are not parsed again. The view
        // parsed in the level's spawn frame took 24-57 ms of it; a container the HUD's navigation loads in the
        // ride's first second (dynamicleaderboard, boostnotification, hudmeters, 0.07-0.21 s in) took 33-40 ms of its
        // frame with its files out of the system's file cache, 26-35 ms of it reading the container's file, and 2-5 ms
        // with them in it (alps0101; development laptop, `trace_chrome`). The movie and the images are the ones the
        // load reads (the same file source and decision; a change of the mounted packages, the title update or the
        // content registry discards them), and the library adds them in the load's order, in the update the load comes
        // in; a movie not parsed yet is loaded as before. The console's resource loads are not decoded.
        let held = self.by_path.keys().chain(self.builders.keys()).cloned().collect();
        match MoviesAhead::start(self.fs.clone(), keys, held) {
            Ok(a) => self.movies_ahead = Some(a),
            Err(e) => {
                self.movies_ahead = None;
                self.log.push(format!("movies ahead: no thread ({e}); each movie is parsed at its load"));
            }
        }
    }

    fn take_movie_ahead(&mut self, file: &str) -> Option<Movie> {
        if let Some(m) = self.loader.as_ref().and_then(|l| l.take_movie(file)) {
            return Some(m);
        }
        let ahead = self.movies_ahead.as_ref()?;
        if !ahead.is_current(self.fs.as_ref()) {
            self.movies_ahead = None;
            return None;
        }
        ahead.take_movie(file)
    }

    fn take_movie_image_ahead(&mut self, path: &str) -> Option<ImageData> {
        if let Some(img) = self.loader.as_ref().and_then(|l| l.take_image(path)) {
            return Some(img);
        }
        let ahead = self.movies_ahead.as_ref()?;
        if !ahead.is_current(self.fs.as_ref()) {
            self.movies_ahead = None;
            return None;
        }
        ahead.take_image(path)
    }

    pub fn decode_ahead(&mut self, paths: impl IntoIterator<Item = String>) {
        let mut seen = std::collections::HashSet::new();
        let files: Vec<String> = paths
            .into_iter()
            .map(|p| movie_key(&p))
            .filter(|k| !self.by_path.contains_key(k) && !self.builders.contains_key(k) && seen.insert(k.clone()))
            .take(ahead::MAX_FILES)
            .map(|k| format!("{FE_ROOT}{k}"))
            .collect();
        // PORT(choice): images a movie will load are decoded beforehand on a thread, and the load takes the decoded
        // image instead of reading and decoding the file on the main thread. The game asks for the notifications' icons
        // at its start: the 177 badges' and the geotag's (`assets/notificationIcons/*.dds`, 64 x 64, 0.75 MB of files,
        // 2.92 MB decoded; 84 ms on the thread with the files out of the cache), each loaded by `hud.vm`'s
        // `mcInGameNotification` in the frame its notification shows. A file not in the system's file cache made that
        // frame wait on the disk: the load 6.1-9.3 ms (0.7-1.3 ms of it on the CPU, no page fault), the frame's main
        // thread up to 62 ms, on the development laptop (Mount Eddie's badges, GitHub #95). The image is the one the
        // load decodes (the same file source and decision; a change of the mounted packages, the title update or the
        // content registry discards the decoded images) and shows in the same frame; an image not decoded yet is loaded
        // as before. The console's image creator (0x825A4050) opened the file at the load, on its own file system.
        match Ahead::start(self.fs.clone(), files) {
            Ok(a) => self.ahead = Some(a),
            Err(e) => {
                self.ahead = None;
                self.log.push(format!("images ahead: no thread ({e}); each image is read at its load"));
            }
        }
    }

    fn take_ahead(&mut self, file: &str) -> Option<ImageData> {
        let ahead = self.ahead.as_ref()?;
        if !ahead.is_current(self.fs.as_ref()) {
            self.ahead = None;
            return None;
        }
        ahead.take(file)
    }

    fn parse_movie(&mut self, key: &str, file: &str, data: &[u8], origin: Option<PackageOrigin>) -> Result<MovieId> {
        let parsed = Movie::parse(data).with_context(|| format!("parsing {file}"))?;
        self.add_movie(key, file, parsed, origin)
    }

    fn load_initial_text_images(&mut self, movie: MovieId) {
        let mut srcs: Vec<String> = Vec::new();
        for c in self.movies[movie].chars.values() {
            let Character::EditText(e) = c else { continue };
            let Some(text) = e.initial_text.as_deref().filter(|t| e.flags2 & EditText::HTML != 0 && t.contains('<'))
            else {
                continue;
            };
            let (ch, para) = crate::text::default_formats(e);
            let opts =
                crate::text::HtmlOptions { multiline: e.flags1 & EditText::MULTILINE != 0, ..Default::default() };
            let html = crate::text::read_html(text, &ch, &para, &opts);
            srcs.extend(html.images.iter().map(|i| i.0.src.clone()).filter(|s| s.starts_with("img")));
        }
        self.load_text_images(movie, srcs.iter().map(String::as_str));
    }

    fn add_movie(&mut self, key: &str, file: &str, parsed: Movie, origin: Option<PackageOrigin>) -> Result<MovieId> {
        let key = key.to_string();
        let id = self.movies.len();
        let dir = file.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
        let lag = ssx_core::lag::part(|| format!("{key}: timeline"));
        let mut m = MovieDef {
            path: key.clone(),
            dir: dir.clone(),
            version: parsed.version,
            frame_rate: f32::from(parsed.frame_rate) / 256.0,
            stage: RectF::from_swf(&parsed.frame_size),
            background: None,
            swf_name: parsed.exporter_info().map(|e| e.swf_name.clone()).unwrap_or_default(),
            root: Arc::new(TimelineDef::build(id, 0, parsed.frame_count, &parsed.tags)),
            chars: HashMap::new(),
            exports: HashMap::new(),
            imports: HashMap::new(),
            scaling_grids: HashMap::new(),
        };
        drop(lag);
        let lag = ssx_core::lag::part(|| format!("{key}: tags"));
        // (each sheet's picture, and how many times finer than the sheet it stands in for it is)
        let mut atlases: HashMap<u32, (ImageId, u32)> = HashMap::new();
        for t in &parsed.tags {
            match &t.tag {
                Tag::Shape(s) => drop(m.chars.insert(s.id, Character::Shape(Arc::new(s.clone())))),
                Tag::MorphShape(s) => drop(m.chars.insert(s.id, Character::Morph(Arc::new(s.clone())))),
                Tag::Sprite(s) => {
                    let tl = TimelineDef::build(id, s.id, s.frame_count, &s.tags);
                    m.chars.insert(s.id, Character::Sprite(Arc::new(tl)));
                }
                Tag::EditText(e) => drop(m.chars.insert(e.id, Character::EditText(Arc::new(e.clone())))),
                Tag::Text(s) => drop(m.chars.insert(s.id, Character::Text(Arc::new(s.clone())))),
                Tag::Font(f) => drop(m.chars.insert(f.id, Character::Font(Arc::new(f.clone())))),
                Tag::SetBackgroundColor(c) => m.background = Some(*c),
                Tag::ExportAssets(a) => {
                    for (cid, name) in a {
                        m.exports.entry(name.clone()).or_insert(*cid);
                    }
                }
                Tag::ImportAssets { url, assets, .. } => {
                    for (cid, name) in assets {
                        m.imports.insert(*cid, Import { url: url.clone(), name: name.clone(), target: None });
                    }
                }
                Tag::ScalingGrid { id: cid, splitter } => drop(m.scaling_grids.insert(*cid, RectF::from_swf(splitter))),
                Tag::ExternalImage(e) => {
                    let Some(path) = image::resolve_external(self.fs.as_ref(), &dir, &e.file_name) else {
                        self.log.push(format!("{key}: image {} not found", e.file_name));
                        continue;
                    };
                    let _lag = ssx_core::lag::part(|| format!("image {path}"));
                    let Some(img) = self.image_file(&path) else { continue };
                    let (w, h) = (self.images[img].width, self.images[img].height);
                    let finer = times_finer((w, h), (u32::from(e.target_width), u32::from(e.target_height)));
                    if (w / finer, h / finer) != (u32::from(e.target_width), u32::from(e.target_height)) {
                        self.log.push(format!(
                            "{key}: image {} is {w}×{h}, the tag says {}×{}",
                            e.file_name, e.target_width, e.target_height
                        ));
                    }
                    if e.id & ssx_formats::gfx::scaleform::ExternalImage::EXPORTER_IMAGE != 0 {
                        atlases.insert(e.id, (img, finer));
                    } else {
                        let size = [u32::from(e.target_width), u32::from(e.target_height)];
                        m.chars
                            .insert(e.id as u16, Character::Bitmap(BitmapDef { image: img, rect: [0, 0, w, h], size }));
                    }
                }
                Tag::SubImage(s) => {
                    let atlas = ssx_formats::gfx::scaleform::ExternalImage::EXPORTER_IMAGE | u32::from(s.image);
                    match atlases.get(&atlas) {
                        Some(&(image, finer)) => {
                            let rect = [s.x1, s.y1, s.x2, s.y2].map(u32::from);
                            let size = BitmapDef::of_rect(image, rect).size;
                            let rect = rect.map(|v| v * finer);
                            m.chars.insert(s.id, Character::Bitmap(BitmapDef { image, rect, size }));
                        }
                        None => self.log.push(format!("{key}: sub image {} of a missing atlas", s.id)),
                    }
                }
                _ => {}
            }
        }
        drop(lag);
        self.movies.push(m);
        self.by_path.insert(key.clone(), id);
        if let Some(o) = origin {
            self.package_movies.insert(id, o);
        }
        self.load_initial_text_images(id);
        let mut imports: Vec<(u16, String, String)> =
            self.movies[id].imports.iter().map(|(cid, i)| (*cid, i.url.clone(), i.name.clone())).collect();
        imports.sort();
        for (cid, url, name) in imports {
            self.import_depth += 1;
            let loaded = self.load_movie(&url);
            self.import_depth -= 1;
            let target = match loaded {
                Ok(other) => match self.movies[other].exports.get(&name) {
                    Some(&oid) => Some(CharRef { movie: other, id: oid }),
                    None => {
                        self.log.push(format!("{key}: {url} does not export {name}"));
                        None
                    }
                },
                Err(e) => {
                    self.log.push(format!("{key}: import {name} from {url}: {e:#}"));
                    None
                }
            };
            if let Some(i) = self.movies[id].imports.get_mut(&cid) {
                i.target = target;
            }
        }
        Ok(id)
    }
}

/// How many times finer an equipment icon is drawn from (see `finer`).
const ICON_FINER: u32 = 2;
/// A controller button's picture's texels made this many each way (the disc's are small: drawn larger than they are,
/// they were blocky and soft).
const BUTTON_FINER: u32 = 4;

/// A port addition: a controller button's picture (`button_icons/`, the Xbox's and the PlayStation's) made finer
/// (smoothly, its edges sharpened), to draw at its own size clean and sharp; any other picture as it is.
pub fn sharpen_button_icon(img: ImageData) -> ImageData {
    // (the mods' menus only: off, the game's pictures as they are)
    if !ssx_core::rider_showcase::enabled() {
        return img;
    }
    let is_button = img.source.to_ascii_lowercase().replace('\\', "/").contains("button_icons/");
    // (made finer already, on a loader's thread)
    if !is_button
        || img.source.starts_with(FINER)
        || img.width == 0
        || img.height == 0
        || img.width > 256
        || img.height > 256
    {
        return img;
    }
    let mut out = finer(&img, BUTTON_FINER);
    out.source = format!("{FINER}{}", img.source);
    out
}

const FINER: &str = "made finer: ";

/// An equipment icon's file: for `<picture>~with-<other>~glow.dds` the picture's own, all after its first `~` left out
/// (any other movie's: its own).
pub(super) fn icon_file(key: &str) -> String {
    match key.contains("equipmenticons/") {
        true => match (key.split_once('~'), key.rsplit_once('.')) {
            (Some((base, _)), Some((_, ext))) => format!("{FE_ROOT}{base}.{ext}"),
            _ => format!("{FE_ROOT}{key}"),
        },
        false => format!("{FE_ROOT}{key}"),
    }
}

/// An equipment icon's picture's key, by its own pixels (`icon_finer`).
fn icon_pixels(img: &ImageData) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (img.width, img.height, &img.rgba).hash(&mut h);
    h.finish()
}

/// An equipment icon's picture made finer, and its key, if the menus draw it so.
pub(super) fn icon_finer(img: &ImageData) -> Option<(u64, ImageData)> {
    let small = (1..=256).contains(&img.width) && (1..=256).contains(&img.height);
    (small && ssx_core::icon_studio::enabled()).then(|| (icon_pixels(img), finer(img, ICON_FINER)))
}

/// A picture `k` times finer: each new texel from the 16 old ones round it (Catmull-Rom; colours weighed by their
/// alpha, so edges don't darken), then sharpened a little (an unsharp mask), as smooth as the old picture can give.
fn finer(img: &ImageData, k: u32) -> ImageData {
    let (w, h) = (img.width as i64, img.height as i64);
    let (nw, nh) = (img.width * k, img.height * k);
    let px = |x: i64, y: i64| -> [f32; 4] {
        let (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
        let i = ((y * w + x) * 4) as usize;
        let a = f32::from(img.rgba[i + 3]) / 255.0;
        [
            f32::from(img.rgba[i]) / 255.0 * a,
            f32::from(img.rgba[i + 1]) / 255.0 * a,
            f32::from(img.rgba[i + 2]) / 255.0 * a,
            a,
        ]
    };
    let cubic = |t: f32| -> [f32; 4] {
        let (t2, t3) = (t * t, t * t * t);
        [
            0.5 * (-t3 + 2.0 * t2 - t),
            0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
            0.5 * (-3.0 * t3 + 4.0 * t2 + t),
            0.5 * (t3 - t2),
        ]
    };
    let mut up = vec![[0f32; 4]; (nw * nh) as usize];
    for y in 0..nh {
        let sy = (y as f32 + 0.5) / k as f32 - 0.5;
        let (y0, fy) = (sy.floor() as i64, sy - sy.floor());
        let wy = cubic(fy);
        for x in 0..nw {
            let sx = (x as f32 + 0.5) / k as f32 - 0.5;
            let (x0, fx) = (sx.floor() as i64, sx - sx.floor());
            let wx = cubic(fx);
            let mut c = [0f32; 4];
            for (j, wyj) in wy.iter().enumerate() {
                for (i, wxi) in wx.iter().enumerate() {
                    let p = px(x0 - 1 + i as i64, y0 - 1 + j as i64);
                    let wgt = wxi * wyj;
                    for n in 0..4 {
                        c[n] += p[n] * wgt;
                    }
                }
            }
            up[(y * nw + x) as usize] = c;
        }
    }
    // (sharpened: the picture less a blur of it, a little)
    let blur = |src: &[[f32; 4]], dx: i64, dy: i64| -> Vec<[f32; 4]> {
        const W: [f32; 5] = [0.06, 0.24, 0.4, 0.24, 0.06];
        let mut out = vec![[0f32; 4]; src.len()];
        for y in 0..nh as i64 {
            for x in 0..nw as i64 {
                let mut c = [0f32; 4];
                for (t, wt) in W.iter().enumerate() {
                    let o = t as i64 - 2;
                    let (sx, sy) = ((x + o * dx).clamp(0, nw as i64 - 1), (y + o * dy).clamp(0, nh as i64 - 1));
                    let p = src[(sy * nw as i64 + sx) as usize];
                    for n in 0..4 {
                        c[n] += p[n] * wt;
                    }
                }
                out[(y * nw as i64 + x) as usize] = c;
            }
        }
        out
    };
    let soft = blur(&blur(&up, 1, 0), 0, 1);
    const AMOUNT: f32 = 0.45;
    let mut rgba = vec![0u8; (nw * nh * 4) as usize];
    for (i, (p, b)) in up.iter().zip(&soft).enumerate() {
        let mut c = [0f32; 4];
        for n in 0..4 {
            c[n] = p[n] + (p[n] - b[n]) * AMOUNT;
        }
        let a = c[3].clamp(0.0, 1.0);
        let un = |v: f32| if a > 1e-4 { (v / a).clamp(0.0, 1.0) } else { 0.0 };
        rgba[i * 4] = (un(c[0]) * 255.0).round() as u8;
        rgba[i * 4 + 1] = (un(c[1]) * 255.0).round() as u8;
        rgba[i * 4 + 2] = (un(c[2]) * 255.0).round() as u8;
        rgba[i * 4 + 3] = (a * 255.0).round() as u8;
    }
    ImageData { width: nw, height: nh, rgba, source: img.source.clone() }
}
