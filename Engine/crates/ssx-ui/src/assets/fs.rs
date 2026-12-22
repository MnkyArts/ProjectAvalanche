use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::image::ImageData;

pub const FE_ROOT: &str = "data/common/fe/";

pub trait FileSource: Send + Sync {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn exists(&self, path: &str) -> bool;
    fn list(&self, dir: &str, extension: &str) -> Vec<String>;
    fn image(&self, path: &str) -> Result<ImageData>;
    fn replaced_size(&self, _path: &str) -> Option<(u32, u32)> {
        None
    }
    fn is_content_image(&self, _path: &str) -> bool {
        false
    }
    fn content(&self) -> Option<std::sync::Arc<ssx_assets::content::GameContent>> {
        None
    }
    fn package_origin(&self, _path: &str) -> Option<PackageOrigin> {
        None
    }
    fn port_override(&self, _key: &str) -> Option<(Vec<u8>, PackageOrigin)> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageOrigin {
    pub id: ssx_content::ContentId,
    pub source: String,
}

pub struct Layered {
    layers: Vec<Box<dyn FileSource>>,
}

impl Layered {
    pub fn new(layers: Vec<Box<dyn FileSource>>) -> Result<Self> {
        if layers.is_empty() {
            bail!("a layered source needs a base");
        }
        Ok(Layered { layers })
    }
}

impl FileSource for Layered {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.layers.iter().find_map(|l| l.read(path))
    }

    fn exists(&self, path: &str) -> bool {
        self.layers.iter().any(|l| l.exists(path))
    }

    fn list(&self, dir: &str, extension: &str) -> Vec<String> {
        let all: std::collections::BTreeSet<String> = self.layers.iter().flat_map(|l| l.list(dir, extension)).collect();
        all.into_iter().collect()
    }

    fn image(&self, path: &str) -> Result<ImageData> {
        let (top, base) = self.layers.split_at(self.layers.len() - 1);
        match top.iter().find(|l| l.exists(path)) {
            Some(l) => l.image(path),
            None => base[0].image(path),
        }
    }

    fn replaced_size(&self, path: &str) -> Option<(u32, u32)> {
        let (top, base) = self.layers.split_at(self.layers.len() - 1);
        top.iter().find(|l| l.exists(path)).unwrap_or(&base[0]).replaced_size(path)
    }

    fn is_content_image(&self, path: &str) -> bool {
        self.layers.iter().any(|l| l.is_content_image(path))
    }

    fn content(&self) -> Option<std::sync::Arc<ssx_assets::content::GameContent>> {
        self.layers.iter().find_map(|l| l.content())
    }

    fn package_origin(&self, path: &str) -> Option<PackageOrigin> {
        self.layers.iter().find_map(|l| l.package_origin(path))
    }

    fn port_override(&self, key: &str) -> Option<(Vec<u8>, PackageOrigin)> {
        self.layers.iter().find_map(|l| l.port_override(key))
    }
}

pub struct PackageMovies {
    content: std::sync::Arc<ssx_assets::content::GameContent>,
}

impl PackageMovies {
    pub fn new(content: std::sync::Arc<ssx_assets::content::GameContent>) -> Self {
        PackageMovies { content }
    }

    fn movie(&self, path: &str, port: bool) -> Option<ssx_assets::content::m6::PackageMovie> {
        let id = ssx_content::ui::movie_id(&normalise(path), port)?;
        if self.is_flow_file(&id) {
            return None;
        }
        self.content.package_movie(&id)
    }

    fn is_flow_file(&self, id: &ssx_content::ContentId) -> bool {
        use ssx_content::ui::flow::{Flow, is_json};
        match Flow::of(id) {
            None => false,
            Some(Flow::View) => self.content.with_registry(|r| {
                r.providers(id).next().is_some_and(|(m, src)| {
                    m.layer > ssx_content::Layer::Port
                        && matches!(src.load(id), Ok(ssx_content::Asset::Bytes(b)) if is_json(&b))
                })
            }),
            Some(_) => true,
        }
    }
}

impl FileSource for PackageMovies {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.movie(path, false).map(|m| m.bytes.to_vec())
    }

    fn exists(&self, path: &str) -> bool {
        self.movie(path, false).is_some()
    }

    fn list(&self, _dir: &str, _extension: &str) -> Vec<String> {
        Vec::new()
    }

    fn image(&self, path: &str) -> Result<ImageData> {
        bail!("{path}: a package's images are textures (the disc's source resolves them by id)")
    }

    fn content(&self) -> Option<std::sync::Arc<ssx_assets::content::GameContent>> {
        Some(self.content.clone())
    }

    fn package_origin(&self, path: &str) -> Option<PackageOrigin> {
        let id = ssx_content::ui::movie_id(&normalise(path), false)?;
        if self.is_flow_file(&id) {
            return None;
        }
        self.content.package_movie(&id).map(|m| PackageOrigin { id, source: m.source })
    }

    fn port_override(&self, key: &str) -> Option<(Vec<u8>, PackageOrigin)> {
        let path = format!("{FE_ROOT}{key}");
        let id = ssx_content::ui::movie_id(&path, true)?;
        if self.is_flow_file(&id) {
            return None;
        }
        self.content.package_movie(&id).map(|m| (m.bytes.to_vec(), PackageOrigin { id, source: m.source }))
    }
}

pub struct Disc {
    archives: Vec<PathBuf>,
    root: PathBuf,
}

impl Disc {
    pub fn new(root: &Path) -> Result<Self> {
        let mut archives: Vec<PathBuf> = std::fs::read_dir(root)
            .with_context(|| format!("reading {}", root.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        archives.sort();
        Ok(Disc { archives, root: root.to_path_buf() })
    }

    pub fn find(&self, rel: &str) -> Option<PathBuf> {
        let rel = contained(rel)?;
        ssx_assets::data_roots::find(&self.root, &rel)
    }

    pub fn list(&self, dir: &str, extension: &str) -> Vec<String> {
        let Some(dir) = contained(dir) else { return Vec::new() };
        let mut out = std::collections::BTreeSet::new();
        let mut roots: Vec<PathBuf> = ssx_assets::data_roots::title_update().into_iter().collect();
        roots.extend(ssx_assets::content::dlc::active_roots());
        for root in roots {
            for prefix in [root.clone(), root.join("bootcache")] {
                walk(&prefix.join(&dir), &mut |p| {
                    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
                        && let Ok(rel) = p.strip_prefix(&prefix)
                    {
                        out.insert(rel.to_string_lossy().replace('\\', "/"));
                    }
                });
            }
        }
        for a in &self.archives {
            walk(&a.join(&dir), &mut |p| {
                if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
                    && let Ok(rel) = p.strip_prefix(a)
                {
                    out.insert(rel.to_string_lossy().replace('\\', "/"));
                }
            });
        }
        out.into_iter().collect()
    }
}

fn walk(dir: &Path, f: &mut dyn FnMut(&Path)) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, f);
        } else {
            f(&p);
        }
    }
}

pub fn contained(rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let n = normalise(rel);
    for seg in n.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s if s.contains([':', '\0']) => return None,
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

pub fn normalise(rel: &str) -> String {
    let s = rel.replace('\\', "/").to_lowercase();
    s.trim_start_matches("./").trim_start_matches('/').to_string()
}

impl FileSource for Disc {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.find(path)?).ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.find(path).is_some() || self.is_content_image(path) || is_dev_peak_image(path)
    }

    fn content(&self) -> Option<std::sync::Arc<ssx_assets::content::GameContent>> {
        Some(ssx_assets::content::GameContent::of(&self.root))
    }

    fn is_content_image(&self, path: &str) -> bool {
        // (the test peak's picture is drawn, not read: the menus load it as an image, not a movie file)
        if is_dev_peak_image(path) {
            return true;
        }
        ssx_assets::content::textures::ui_image_id(&normalise(path))
            .is_some_and(|id| ssx_assets::content::GameContent::of(&self.root).has(&id))
    }

    fn list(&self, dir: &str, extension: &str) -> Vec<String> {
        Disc::list(self, dir, extension)
    }

    fn replaced_size(&self, path: &str) -> Option<(u32, u32)> {
        let id = ssx_assets::content::textures::common_texture_id(&normalise(path))?;
        let content = ssx_assets::content::GameContent::of(&self.root);
        if content.winner_layer(&id)? == ssx_content::Layer::Base {
            return None;
        }
        let found = content.base_texture(&id, &ssx_content::texture::Want::PLANE).ok()?;
        found.texture.levels.first().map(|l| (l.width, l.height))
    }

    fn image(&self, path: &str) -> Result<ImageData> {
        let full = normalise(path);
        if is_dev_peak_image(path) {
            return Ok(dev_peak_image(path));
        }
        if !(full.ends_with(".xpr") || full.ends_with(".dds")) {
            bail!("{path}: no reader for this image type");
        }
        let id = ssx_assets::content::textures::ui_image_id(&full)
            .or_else(|| ssx_assets::content::textures::common_texture_id(&full));
        let content = ssx_assets::content::GameContent::of(&self.root);
        if let Some(retro) = retro_portrait(&full)
            && content.has(&retro)
            && let Ok(found) = content.texture(&retro, &ssx_content::texture::Want::PLANE)
            && let Some(level) = found.texture.levels.into_iter().next()
            && let Some(rgba) = level.images.into_iter().next()
        {
            return Ok(ImageData { width: level.width, height: level.height, rgba, source: path.to_string() });
        }
        if let Some(id) = &id {
            content.recipe_wanted(id);
        }
        let overlay = || ssx_assets::data_roots::overlay_only(&full);
        if let Some(file) = overlay_file(id.as_ref().and_then(|id| content.winner_layer(id)), overlay) {
            let texture = ssx_assets::content::textures::decode_path(&file)
                .with_context(|| format!("decoding {} ({path})", file.display()))?;
            let level = texture.levels.into_iter().next().with_context(|| format!("{path}: no level"))?;
            return Ok(ImageData {
                width: level.width,
                height: level.height,
                rgba: level.images.into_iter().next().with_context(|| format!("{path}: no image"))?,
                source: path.to_string(),
            });
        }
        let id = id.with_context(|| format!("{path}: not a texture id"))?;
        let found =
            content.texture(&id, &ssx_content::texture::Want::PLANE).with_context(|| format!("decoding {path}"))?;
        let level = found.texture.levels.into_iter().next().with_context(|| format!("{path}: no level"))?;
        let (width, height) = (level.width, level.height);
        let rgba = level.images.into_iter().next().with_context(|| format!("{path}: no image"))?;
        Ok(ImageData { width, height, rgba, source: path.to_string() })
    }
}

/// The Enhanced Menus game update: the retro riders' portraits (the DLC's `dlc<rider>` pictures) from the
/// enhanced-menus mod's own, which v0.4.3's packages can't replace by id (the base game has no ids for the DLC's
/// pictures). A full portrait of its own for the card (`locked/`) and every suit's bottom half (`pants/`), and a blank
/// over it for every suit's top half (`jacket/`); none while the mod (its `texture/retro/...`) isn't mounted.
fn retro_portrait(path: &str) -> Option<ssx_content::ContentId> {
    let lower = path.to_ascii_lowercase();
    let at = lower.find("riderportraitslarge/")? + "riderportraitslarge/".len();
    let (folder, file) = lower[at..].split_once('/')?;
    let stem = file.strip_suffix(".dds").or_else(|| file.strip_suffix(".xpr")).unwrap_or(file);
    let rider = stem.split('_').next()?;
    if !rider.starts_with("dlc") || rider.len() <= 3 || !rider.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let name = match folder {
        "locked" | "pants" => rider,
        "jacket" => "blank",
        _ => return None,
    };
    format!("enhanced-menus:texture/retro/{name}").parse().ok()
}

fn overlay_file(winner: Option<ssx_content::Layer>, overlay: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    if winner.is_some_and(|layer| layer > ssx_content::Layer::Base) {
        return None;
    }
    overlay()
}

fn is_dev_peak_image(path: &str) -> bool {
    // (asked for by the menus with their folder in front: `data/common/fe/assets/peak/…`)
    normalise(path).ends_with(ssx_assets::content::data::dev_peak::IMAGE)
}

/// A port mod: the test peak's picture, drawn here (no file has it): "{ }" in white on black, the developers' sign.
fn dev_peak_image(path: &str) -> ImageData {
    const W: u32 = 512;
    const H: u32 = 288;
    const HALF: f32 = 9.0;
    // (the left brace as quadratic curves (start, control, end); the right one is it mirrored. The peak box shows the
    // picture stretched taller than it is and cut off at the bottom: its middle as shown is about 131.5 px down, not
    // 144, so the braces are centred there)
    const LEFT: [[(f32, f32); 3]; 6] = [
        [(218.0, 71.5), (190.0, 71.5), (190.0, 97.5)],
        [(190.0, 97.5), (190.0, 106.5), (190.0, 115.5)],
        [(190.0, 115.5), (190.0, 131.5), (164.0, 131.5)],
        [(164.0, 131.5), (190.0, 131.5), (190.0, 147.5)],
        [(190.0, 147.5), (190.0, 156.5), (190.0, 165.5)],
        [(190.0, 165.5), (190.0, 191.5), (218.0, 191.5)],
    ];
    let mirror = |q: [(f32, f32); 3]| q.map(|(x, y)| (W as f32 - x, y));
    let mut strokes: Vec<((f32, f32), (f32, f32))> = Vec::new();
    for q in LEFT.into_iter().chain(LEFT.map(mirror)) {
        let at = |t: f32| {
            let (u, [a, b, c]) = (1.0 - t, q);
            (u * u * a.0 + 2.0 * u * t * b.0 + t * t * c.0, u * u * a.1 + 2.0 * u * t * b.1 + t * t * c.1)
        };
        for i in 0..12 {
            strokes.push((at(i as f32 / 12.0), at((i + 1) as f32 / 12.0)));
        }
    }
    let distance = |p: (f32, f32), (a, b): ((f32, f32), (f32, f32))| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
    };
    let mut rgba = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            let d = strokes.iter().map(|&s| distance(p, s)).fold(f32::MAX, f32::min);
            let v = ((HALF + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
            rgba.extend_from_slice(&[v, v, v, 255]);
        }
    }
    ImageData { width: W, height: H, rgba, source: path.to_string() }
}

pub fn join(dir: &str, url: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    let url = url.replace('\\', "/");
    for seg in url.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_relative_urls() {
        assert_eq!(join("views/hud", "../components/HUD/x.swf"), "views/components/HUD/x.swf");
        assert_eq!(join("", "components/a.swf"), "components/a.swf");
        assert_eq!(normalise("Data\\Common\\FE\\x.GFX"), "data/common/fe/x.gfx");
    }

    #[test]
    fn paths_stay_inside_their_root() {
        assert_eq!(
            contained("data/common/fe/views/../components/a.gfx").as_deref(),
            Some("data/common/fe/components/a.gfx")
        );
        assert_eq!(contained("./data//x.gfx").as_deref(), Some("data/x.gfx"));
        for bad in ["../../etc/passwd", "data/../../x", "c:/windows/x", "data/a:b", "data/x\0y", "/../x"] {
            assert_eq!(contained(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_package_above_the_base_wins_over_an_overlay_file() {
        use ssx_content::Layer;
        let file = || Some(PathBuf::from("dlc/data/common/fe/x.dds"));
        assert_eq!(overlay_file(Some(Layer::ClientMods), file), None);
        assert_eq!(overlay_file(Some(Layer::Server), file), None);
        assert_eq!(overlay_file(Some(Layer::Port), file), None);
        assert_eq!(overlay_file(Some(Layer::Base), file), file());
        assert_eq!(overlay_file(None, file), file());
        assert_eq!(overlay_file(Some(Layer::Base), || None), None);
    }

    fn dds_dxt1(colour: u16) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(b"DDS ");
        let mut header = [0u32; 31];
        header[0] = 124;
        header[1] = 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000;
        header[2] = 4;
        header[3] = 4;
        header[4] = 8;
        header[6] = 1;
        header[18] = 32;
        header[19] = 0x4;
        header[20] = u32::from_le_bytes(*b"DXT1");
        header[26] = 0x1000;
        for v in header {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(&colour.to_le_bytes());
        d.extend_from_slice(&0u16.to_le_bytes());
        d.extend_from_slice(&[0; 4]);
        d
    }

    fn png_rgba(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        let mut writer = e.write_header().expect("a PNG header");
        writer.write_image_data(&rgba.repeat((w * h) as usize)).expect("the PNG's pixels");
        drop(writer);
        out
    }

    #[test]
    fn disc_image_takes_a_packages_override_over_a_dlc_file() {
        let base = std::env::temp_dir().join(format!("ssx-ui-d1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (big, dlc, pkg) = (base.join("big"), base.join("dlc"), base.join("pkg"));
        for dir in [big.join("data0"), dlc.join("data/common/fe"), pkg.clone()] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(dlc.join("data/common/fe/d1pic.dds"), dds_dxt1(0xf800)).unwrap();
        std::fs::write(
            pkg.join("resource.toml"),
            "[resource]\nname = \"d1-test\"\nversion = \"1.0.0\"\napi = 1\n[override]\n\"ssx:texture/fe/d1pic\" = \"pic.png\"\n",
        )
        .unwrap();
        std::fs::write(pkg.join("pic.png"), png_rgba(4, 4, [0, 0, 255, 255])).unwrap();
        ssx_assets::data_roots::set_overlays(vec![dlc.clone()]);
        let disc = Disc::new(&big).unwrap();
        let before = disc.image("data/common/fe/d1pic.dds").unwrap();
        assert_eq!(&before.rgba[..4], &[255, 0, 0, 255], "the DLC's file without a package");
        let content = ssx_assets::content::GameContent::of(&big);
        let source = ssx_content::package::PackageSource::open(&pkg).unwrap();
        let id: ssx_content::ContentId = "ssx:texture/fe/d1pic".parse().unwrap();
        content.swap_dev_package(None, source, [id].into());
        let after = disc.image("data/common/fe/d1pic.dds").unwrap();
        assert_eq!((after.width, after.height), (4, 4));
        assert_eq!(&after.rgba[..4], &[0, 0, 255, 255], "the package's override over the DLC's file");
        ssx_assets::data_roots::set_overlays(Vec::new());
        let _ = std::fs::remove_dir_all(&base);
    }
}
