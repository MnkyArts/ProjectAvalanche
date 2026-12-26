use std::collections::BTreeMap;

use super::{
    ACHIEVEMENT_SIZE, Achievement, ImageName, PNG_SIGNATURE, SECTION_IMAGE, SECTION_METADATA, SECTION_STRINGS,
    SECTION_VERSION, Section, SectionHeader, Spa, StringTable, TitleHeader,
};
use crate::exe::xdbf::Xdbf;
use crate::reader::Reader;
use crate::{Error, Result};

pub const fn fourcc(magic: &[u8; 4]) -> u64 {
    u32::from_be_bytes(*magic) as u64
}

const XTHD: &[u8; 4] = b"XTHD";
const XSTC: &[u8; 4] = b"XSTC";
const XACH: &[u8; 4] = b"XACH";
const XITB: &[u8; 4] = b"XITB";
const XSTR: &[u8; 4] = b"XSTR";

impl<'a> Spa<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        let xdbf = Xdbf::parse(bytes)?;
        let mut title = None;
        let mut language = None;
        let mut achievements = None;
        let mut image_names = None;
        let mut strings = BTreeMap::new();
        let mut images = BTreeMap::new();
        let mut other = Vec::new();
        for entry in &xdbf.entries {
            let body = xdbf.bytes(entry);
            match entry.section {
                SECTION_METADATA => {
                    let (header, rest) = section_header(body, entry.id)?;
                    match &header.magic {
                        XTHD => title = Some(title_header(header, rest)?),
                        XSTC => language = Some((header, read_language(rest)?)),
                        XACH => achievements = Some((header, read_achievements(rest)?)),
                        XITB => image_names = Some((header, read_image_names(rest)?)),
                        _ => other.push(Section { header, body: rest }),
                    }
                }
                SECTION_IMAGE => {
                    if !body.starts_with(PNG_SIGNATURE) {
                        return Err(Error::invalid(format!("SPA picture {:#x} is not a PNG file", entry.id)));
                    }
                    images.insert(entry.id, body);
                }
                SECTION_STRINGS => {
                    let language = u16::try_from(entry.id)
                        .map_err(|_| Error::invalid(format!("SPA string table of language {:#x}", entry.id)))?;
                    let (header, rest) = section_header(body, u64::from(u32::from_be_bytes(*XSTR)))?;
                    strings.insert(language, StringTable { header, strings: read_strings(rest)? });
                }
                other => return Err(Error::invalid(format!("SPA: an entry of section {other}"))),
            }
        }
        let missing = |what: &str| Error::invalid(format!("SPA without its {what} section"));
        let title = title.ok_or_else(|| missing("XTHD"))?;
        let (default_language_header, default_language) = language.ok_or_else(|| missing("XSTC"))?;
        let (achievements_header, achievements) = achievements.ok_or_else(|| missing("XACH"))?;
        let spa = Spa {
            xdbf,
            title,
            default_language_header,
            default_language,
            achievements_header,
            achievements,
            strings,
            images,
            image_names,
            other,
        };
        spa.check_references()?;
        Ok(spa)
    }

    fn check_references(&self) -> Result<()> {
        let default = u16::try_from(self.default_language)
            .ok()
            .and_then(|l| self.strings.get(&l))
            .ok_or_else(|| Error::invalid(format!("SPA: no string table of its language {}", self.default_language)))?;
        let mut ids = std::collections::BTreeSet::new();
        for a in &self.achievements {
            if !ids.insert(a.id) {
                return Err(Error::invalid(format!("SPA: achievement {:#x} twice", a.id)));
            }
            if !self.images.contains_key(&u64::from(a.image)) {
                return Err(Error::invalid(format!(
                    "SPA: achievement {:#x}'s picture {:#x} is missing",
                    a.id, a.image
                )));
            }
            for s in [a.label, a.description, a.unachieved] {
                if !default.strings.contains_key(&s) {
                    return Err(Error::invalid(format!("SPA: achievement {:#x}'s string {s} is missing", a.id)));
                }
            }
        }
        if let Some((_, names)) = &self.image_names {
            let mut named: Vec<u64> = names.iter().map(|n| u64::from(n.image)).collect();
            named.sort_unstable();
            let pictures: Vec<u64> = self.images.keys().copied().collect();
            if named != pictures {
                return Err(Error::invalid("SPA: XITB does not name each picture once"));
            }
        }
        Ok(())
    }

    pub fn string(&self, language: u16, id: u16) -> Option<&str> {
        self.strings.get(&language)?.strings.get(&id).map(String::as_str)
    }

    pub fn achievement(&self, id: u16) -> Option<&Achievement> {
        self.achievements.iter().find(|a| a.id == id)
    }
}

fn section_header(body: &[u8], id: u64) -> Result<(SectionHeader, &[u8])> {
    let mut r = Reader::be(body);
    let header = SectionHeader { magic: r.array()?, version: r.u32()?, size: r.u32()? };
    let name = String::from_utf8_lossy(&header.magic).into_owned();
    if fourcc(&header.magic) != id {
        return Err(Error::invalid(format!("SPA section {name} in the entry of id {id:#x}")));
    }
    if header.version != SECTION_VERSION {
        return Err(Error::invalid(format!("SPA section {name} of version {}", header.version)));
    }
    let size_ok = u64::from(header.size) + 4 == body.len() as u64 || (&header.magic == XTHD && header.size == 0);
    if !size_ok {
        return Err(Error::invalid(format!("SPA section {name}: size word {} for {} bytes", header.size, body.len())));
    }
    Ok((header, &body[12..]))
}

fn at_end(r: &Reader<'_>, what: &str) -> Result<()> {
    match r.remaining() {
        0 => Ok(()),
        n => Err(Error::invalid(format!("SPA {what}: {n} bytes after its end"))),
    }
}

fn title_header(header: SectionHeader, rest: &[u8]) -> Result<TitleHeader> {
    let mut r = Reader::be(rest);
    let (title_id, title_type) = (r.u32()?, r.u32()?);
    let version = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
    let flags = r.u32()?;
    let unk_reserved = [r.u32()?, r.u32()?, r.u32()?];
    at_end(&r, "XTHD")?;
    Ok(TitleHeader { header, title_id, title_type, version, flags, unk_reserved })
}

fn read_language(rest: &[u8]) -> Result<u32> {
    let mut r = Reader::be(rest);
    let language = r.u32()?;
    at_end(&r, "XSTC")?;
    Ok(language)
}

fn read_achievements(rest: &[u8]) -> Result<Vec<Achievement>> {
    let mut r = Reader::be(rest);
    let count = r.u16()? as usize;
    if r.remaining() != count * ACHIEVEMENT_SIZE {
        return Err(Error::invalid(format!("SPA XACH: {count} records in {} bytes", r.remaining())));
    }
    (0..count)
        .map(|_| {
            Ok(Achievement {
                id: r.u16()?,
                label: r.u16()?,
                description: r.u16()?,
                unachieved: r.u16()?,
                image: r.u32()?,
                gamerscore: r.u16()?,
                unk_0e: r.u16()?,
                flags: r.u32()?,
                unk_14: [r.u32()?, r.u32()?, r.u32()?, r.u32()?],
            })
        })
        .collect()
}

fn read_strings(rest: &[u8]) -> Result<BTreeMap<u16, String>> {
    let mut r = Reader::be(rest);
    let count = r.u16()?;
    let mut strings = BTreeMap::new();
    for _ in 0..count {
        let (id, len) = (r.u16()?, r.u16()?);
        let text = std::str::from_utf8(r.bytes(len as usize)?)
            .map_err(|_| Error::invalid(format!("SPA XSTR: string {id} is not UTF-8")))?;
        if strings.insert(id, text.to_owned()).is_some() {
            return Err(Error::invalid(format!("SPA XSTR: string {id} twice")));
        }
    }
    at_end(&r, "XSTR")?;
    Ok(strings)
}

fn read_image_names(rest: &[u8]) -> Result<Vec<ImageName>> {
    let mut r = Reader::be(rest);
    let count = r.u32()?;
    let mut names = Vec::new();
    for _ in 0..count {
        let (image, len) = (r.u32()?, r.u32()?);
        let name = std::str::from_utf8(r.bytes(len as usize)?)
            .map_err(|_| Error::invalid(format!("SPA XITB: the name of picture {image:#x} is not UTF-8")))?;
        names.push(ImageName { image, name: name.to_owned() });
    }
    at_end(&r, "XITB")?;
    Ok(names)
}
