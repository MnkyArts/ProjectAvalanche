use std::any::Any;
use std::collections::BTreeSet;
use std::sync::Arc;

use anyhow::{Result, bail};

use crate::image::ImageData;

pub const FE_ROOT: &str = "data/common/fe/";

pub struct PackageFont {
    pub id: ssx_content::ContentId,
    pub font: Arc<ssx_content::font::Converted>,
    pub replaces: Option<(String, String)>,
}

pub trait UiContent: Send + Sync + 'static {
    fn generation(&self) -> u64;
    fn overlays(&self) -> Vec<std::path::PathBuf>;
    fn title_update(&self) -> Option<std::path::PathBuf>;
    fn disc_movie_strings(&self, id: &ssx_content::ContentId) -> Option<Arc<BTreeSet<String>>>;
    fn package_fonts(&self) -> Vec<PackageFont>;
    fn as_any(&self) -> &(dyn Any + Send + Sync);
}

pub trait FileSource: Send + Sync {
    fn read(&self, path: &str) -> Option<Vec<u8>>;
    fn exists(&self, path: &str) -> bool;
    fn list(&self, dir: &str, extension: &str) -> Vec<String>;
    fn image(&self, path: &str) -> Result<ImageData>;
    fn is_content_image(&self, _path: &str) -> bool {
        false
    }
    fn content(&self) -> Option<Arc<dyn UiContent>> {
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

    fn is_content_image(&self, path: &str) -> bool {
        self.layers.iter().any(|l| l.is_content_image(path))
    }

    fn content(&self) -> Option<Arc<dyn UiContent>> {
        self.layers.iter().find_map(|l| l.content())
    }

    fn package_origin(&self, path: &str) -> Option<PackageOrigin> {
        self.layers.iter().find_map(|l| l.package_origin(path))
    }

    fn port_override(&self, key: &str) -> Option<(Vec<u8>, PackageOrigin)> {
        self.layers.iter().find_map(|l| l.port_override(key))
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
}
