use std::collections::BTreeMap;

use super::xdbf::Xdbf;

pub const SECTION_METADATA: u16 = 1;
pub const SECTION_IMAGE: u16 = 2;
pub const SECTION_STRINGS: u16 = 3;
pub const SECTION_VERSION: u32 = 1;
pub const ACHIEVEMENT_SIZE: usize = 0x24;
pub const TITLE_ID: u16 = 0x8000;
pub const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionHeader {
    pub magic: [u8; 4],
    pub version: u32,
    pub size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleHeader {
    pub header: SectionHeader,
    pub title_id: u32,
    pub title_type: u32,
    pub version: [u16; 4],
    pub flags: u32,
    pub unk_reserved: [u32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Achievement {
    pub id: u16,
    pub label: u16,
    pub description: u16,
    pub unachieved: u16,
    pub image: u32,
    pub gamerscore: u16,
    pub unk_0e: u16,
    pub flags: u32,
    pub unk_14: [u32; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringTable {
    pub header: SectionHeader,
    pub strings: BTreeMap<u16, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageName {
    pub image: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section<'a> {
    pub header: SectionHeader,
    pub body: &'a [u8],
}

#[derive(Clone, Debug)]
pub struct Spa<'a> {
    pub xdbf: Xdbf<'a>,
    pub title: TitleHeader,
    pub default_language_header: SectionHeader,
    pub default_language: u32,
    pub achievements_header: SectionHeader,
    pub achievements: Vec<Achievement>,
    pub strings: BTreeMap<u16, StringTable>,
    pub images: BTreeMap<u64, &'a [u8]>,
    pub image_names: Option<(SectionHeader, Vec<ImageName>)>,
    pub other: Vec<Section<'a>>,
}

#[cfg(any(test, feature = "test-fixtures"))]
pub mod fixtures;
mod parse;

pub use parse::fourcc;

#[cfg(test)]
mod tests;
