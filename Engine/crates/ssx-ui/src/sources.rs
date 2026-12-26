use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail};

use crate::fs::{FE_ROOT, FileSource, PackageFont, PackageOrigin, UiContent, contained, normalise};
use crate::image::ImageData;

pub struct ContentHandle(pub Arc<ssx_assets::content::GameContent>);

impl UiContent for ContentHandle {
    fn generation(&self) -> u64 {
        self.0.generation()
    }

    fn overlays(&self) -> Vec<PathBuf> {
        ssx_assets::data_roots::overlays()
    }

    fn title_update(&self) -> Option<PathBuf> {
        ssx_assets::data_roots::title_update()
    }

    fn disc_movie_strings(&self, id: &ssx_content::ContentId) -> Option<Arc<std::collections::BTreeSet<String>>> {
        self.0.disc_movie_strings(id)
    }

    fn package_fonts(&self) -> Vec<PackageFont> {
        self.0
            .package_fonts()
            .into_iter()
            .map(|pf| PackageFont { id: pf.id, font: pf.font, replaces: pf.replaces.map(|r| (r.region, r.name)) })
            .collect()
    }

    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) {
        self
    }
}

pub fn content_of(fs: &dyn FileSource) -> Option<Arc<ssx_assets::content::GameContent>> {
    let content = fs.content()?;
    content.as_any().downcast_ref::<ContentHandle>().map(|h| h.0.clone())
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

    fn content(&self) -> Option<Arc<dyn UiContent>> {
        Some(Arc::new(ContentHandle(self.content.clone())))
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

impl FileSource for Disc {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        std::fs::read(self.find(path)?).ok()
    }

    fn exists(&self, path: &str) -> bool {
        self.find(path).is_some() || self.is_content_image(path)
    }

    fn content(&self) -> Option<Arc<dyn UiContent>> {
        let content = ssx_assets::content::GameContent::of(&self.root);
        Some(Arc::new(ContentHandle(content)))
    }

    fn is_content_image(&self, path: &str) -> bool {
        ssx_assets::content::textures::ui_image_id(&normalise(path))
            .is_some_and(|id| ssx_assets::content::GameContent::of(&self.root).has(&id))
    }

    fn list(&self, dir: &str, extension: &str) -> Vec<String> {
        Disc::list(self, dir, extension)
    }

    fn image(&self, path: &str) -> Result<ImageData> {
        let full = normalise(path);
        if !(full.ends_with(".xpr") || full.ends_with(".dds")) {
            bail!("{path}: no reader for this image type");
        }
        let id = ssx_assets::content::textures::ui_image_id(&full)
            .or_else(|| ssx_assets::content::textures::common_texture_id(&full));
        let content = ssx_assets::content::GameContent::of(&self.root);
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

fn overlay_file(winner: Option<ssx_content::Layer>, overlay: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    if winner.is_some_and(|layer| layer > ssx_content::Layer::Base) {
        return None;
    }
    overlay()
}

#[cfg(test)]
mod tests {
    use super::*;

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
