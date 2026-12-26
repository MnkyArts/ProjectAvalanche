use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use ssx_formats::spa::Spa;
use ssx_formats::xex::{self, Xex};

use super::setup::{EXECUTABLE, disc_root};

// PORT(choice): the copy of default.xex is read whole only up to 64 MiB (the disc's is 9 580 544 bytes; its image
// 0x1A00000) and its pictures only up to 256 × 256 pixels (the 50 are 64 × 64); the console's XAM read the title's
// table from the running title's resource.
pub const MAX_EXECUTABLE_BYTES: u64 = 64 << 20;
pub const MAX_PICTURE_SIDE: u32 = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleAchievement {
    pub id: u16,
    pub gamerscore: u16,
    pub names: BTreeMap<u16, String>,
    pub picture: Picture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleAchievements {
    pub title_id: u32,
    pub default_language: u16,
    pub achievements: BTreeMap<u16, TitleAchievement>,
}

pub fn executable_path(data: &Path) -> PathBuf {
    disc_root(data).join(EXECUTABLE)
}

impl TitleAchievements {
    pub fn load(data: &Path) -> Result<Self> {
        let path = executable_path(data);
        let file = match ssx_files::open_plain(&path) {
            Ok(Some(f)) => f,
            Ok(None) => bail!("{}: not a plain file", path.display()),
            Err(e) => return Err(anyhow::anyhow!("{}: {}", path.display(), e.io())),
        };
        let mut bytes = Vec::new();
        file.take(MAX_EXECUTABLE_BYTES + 1).read_to_end(&mut bytes).with_context(|| path.display().to_string())?;
        ensure!(
            bytes.len() as u64 <= MAX_EXECUTABLE_BYTES,
            "{}: more than {MAX_EXECUTABLE_BYTES} bytes",
            path.display()
        );
        Self::from_executable(&bytes).with_context(|| path.display().to_string())
    }

    pub fn from_executable(bytes: &[u8]) -> Result<Self> {
        let x = Xex::parse(bytes)?;
        let image = x.image(&xex::RETAIL_KEY)?;
        x.verify_page_digests(&image.data)?;
        let resources = x.resources()?;
        let [res] = resources.as_slice() else { bail!("{} resources, the title has one", resources.len()) };
        let table = Self::from_spa(x.resource_data(res, &image.data)?)?;
        ensure!(res.name == format!("{:08X}", table.title_id), "the resource {} holds another title", res.name);
        Ok(table)
    }

    pub fn from_spa(bytes: &[u8]) -> Result<Self> {
        let spa = Spa::parse(bytes)?;
        let default_language = u16::try_from(spa.default_language).context("XSTC: the default language")?;
        let mut achievements = BTreeMap::new();
        for a in &spa.achievements {
            let names = spa
                .strings
                .iter()
                .filter_map(|(&lang, table)| Some((lang, table.strings.get(&a.label)?.clone())))
                .collect();
            let png = spa.images.get(&u64::from(a.image)).context("the picture is checked by the parse")?;
            let picture = decode(png).with_context(|| format!("achievement {:#04x}: its picture", a.id))?;
            achievements.insert(a.id, TitleAchievement { id: a.id, gamerscore: a.gamerscore, names, picture });
        }
        Ok(TitleAchievements { title_id: spa.title.title_id, default_language, achievements })
    }

    pub fn name(&self, id: u16, language: u16) -> Option<&str> {
        let a = self.achievements.get(&id)?;
        a.names.get(&language).or_else(|| a.names.get(&self.default_language)).map(String::as_str)
    }

    pub fn compare(&self, registered: impl IntoIterator<Item = u16>) -> (Vec<u16>, Vec<u16>) {
        let registered: std::collections::BTreeSet<u16> = registered.into_iter().collect();
        let table_only = self.achievements.keys().filter(|id| !registered.contains(id)).copied().collect();
        let manager_only = registered.iter().filter(|id| !self.achievements.contains_key(id)).copied().collect();
        (table_only, manager_only)
    }
}

fn decode(png_bytes: &[u8]) -> Result<Picture> {
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(png_bytes),
        png::Limits { bytes: (MAX_PICTURE_SIDE * MAX_PICTURE_SIDE * 8) as usize },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    let (width, height) = (reader.info().width, reader.info().height);
    ensure!(width <= MAX_PICTURE_SIDE && height <= MAX_PICTURE_SIDE, "{width} × {height} pixels");
    let mut buf = vec![0; reader.output_buffer_size().context("the picture's size")?];
    let frame = reader.next_frame(&mut buf)?;
    let data = buf.get(..frame.buffer_size()).context("the frame")?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        other => bail!("decoded as {other:?}"),
    };
    ensure!(rgba.len() == (width * height * 4) as usize, "{} bytes for {width} × {height}", rgba.len());
    Ok(Picture { width, height, rgba })
}

#[cfg(test)]
mod tests;
