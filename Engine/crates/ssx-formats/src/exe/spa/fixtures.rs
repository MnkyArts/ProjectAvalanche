use super::parse::fourcc;
use super::{ACHIEVEMENT_SIZE, PNG_SIGNATURE, SECTION_IMAGE, SECTION_METADATA, SECTION_STRINGS};

#[derive(Clone, Debug)]
pub struct FixtureAchievement {
    pub id: u16,
    pub name: &'static str,
    pub gamerscore: u16,
    pub image: u32,
}

#[derive(Clone, Debug)]
pub struct Fixture {
    pub title_id: u32,
    pub default_language: u32,
    pub achievements: Vec<FixtureAchievement>,
    pub languages: Vec<u16>,
    pub images: Vec<(u32, Vec<u8>)>,
    pub spare_entries: u32,
    pub spare_free: u32,
}

impl Default for Fixture {
    fn default() -> Self {
        Fixture {
            title_id: 0x4541_096D,
            default_language: 1,
            achievements: vec![
                FixtureAchievement { id: 7, name: "First", gamerscore: 10, image: 4 },
                FixtureAchievement { id: 9, name: "Third", gamerscore: 25, image: 5 },
            ],
            languages: vec![1, 3],
            images: vec![(4, png(1)), (5, png(2))],
            spare_entries: 2,
            spare_free: 3,
        }
    }
}

pub fn png(marker: u8) -> Vec<u8> {
    let mut p = PNG_SIGNATURE.to_vec();
    p.extend_from_slice(&[0, 0, 0, 0, marker]);
    p
}

pub fn string_id(place: usize, k: usize) -> u16 {
    (100 + 3 * place + k) as u16
}

pub fn name_in(name: &str, language: u16) -> String {
    if language == 1 { name.to_string() } else { format!("{language}:{name}") }
}

fn section(magic: &[u8; 4], size_word: Option<u32>, rest: &[u8]) -> Vec<u8> {
    let mut b = magic.to_vec();
    b.extend_from_slice(&1u32.to_be_bytes());
    let size = size_word.unwrap_or((rest.len() + 8) as u32);
    b.extend_from_slice(&size.to_be_bytes());
    b.extend_from_slice(rest);
    b
}

impl Fixture {
    pub fn entries(&self) -> Vec<(u16, u64, Vec<u8>)> {
        let be16 = |v: u16| v.to_be_bytes();
        let mut xthd = Vec::new();
        for w in [self.title_id, 1, 0x0001_0000, 0x00B0_0000, 0, 0, 0, 0] {
            xthd.extend_from_slice(&w.to_be_bytes());
        }
        let mut xach = be16(self.achievements.len() as u16).to_vec();
        for (place, a) in self.achievements.iter().enumerate() {
            let mut r = Vec::with_capacity(ACHIEVEMENT_SIZE);
            for v in [a.id, string_id(place, 0), string_id(place, 1), string_id(place, 2)] {
                r.extend_from_slice(&be16(v));
            }
            r.extend_from_slice(&a.image.to_be_bytes());
            r.extend_from_slice(&be16(a.gamerscore));
            r.extend_from_slice(&[0, 0, 0, 0, 0, 9]);
            r.resize(ACHIEVEMENT_SIZE, 0);
            xach.extend_from_slice(&r);
        }
        let mut xitb = (self.images.len() as u32).to_be_bytes().to_vec();
        for (id, _) in &self.images {
            let name = format!("ACHIEVEMENT_{id:03}.png");
            xitb.extend_from_slice(&id.to_be_bytes());
            xitb.extend_from_slice(&(name.len() as u32).to_be_bytes());
            xitb.extend_from_slice(name.as_bytes());
        }
        let mut out = vec![
            (SECTION_METADATA, fourcc(b"XTHD"), section(b"XTHD", Some(0), &xthd)),
            (SECTION_METADATA, fourcc(b"XACH"), section(b"XACH", None, &xach)),
            (SECTION_METADATA, fourcc(b"XSTC"), section(b"XSTC", None, &self.default_language.to_be_bytes())),
            (SECTION_METADATA, fourcc(b"XITB"), section(b"XITB", None, &xitb)),
            (SECTION_METADATA, fourcc(b"XGAA"), section(b"XGAA", None, &[0, 0])),
        ];
        for &language in &self.languages {
            let mut strings: Vec<(u16, String)> = vec![(super::TITLE_ID, "Title".to_string())];
            for (place, a) in self.achievements.iter().enumerate() {
                let name = name_in(a.name, language);
                strings.push((string_id(place, 0), name.clone()));
                strings.push((string_id(place, 1), format!("{name} done")));
                strings.push((string_id(place, 2), format!("{name} to do")));
            }
            let mut body = be16(strings.len() as u16).to_vec();
            for (id, text) in &strings {
                body.extend_from_slice(&be16(*id));
                body.extend_from_slice(&be16(text.len() as u16));
                body.extend_from_slice(text.as_bytes());
            }
            out.push((SECTION_STRINGS, u64::from(language), section(b"XSTR", None, &body)));
        }
        for (id, bytes) in &self.images {
            out.push((SECTION_IMAGE, u64::from(*id), bytes.clone()));
        }
        out
    }

    pub fn bytes(&self) -> Vec<u8> {
        build(&self.entries(), self.spare_entries, self.spare_free)
    }
}

pub fn build(entries: &[(u16, u64, Vec<u8>)], spare_entries: u32, spare_free: u32) -> Vec<u8> {
    let (entry_used, free_used) = (entries.len() as u32, 1u32);
    let mut out = b"XDBF".to_vec();
    for w in [0x0001_0000, entry_used + spare_entries, entry_used, free_used + spare_free, free_used] {
        out.extend_from_slice(&w.to_be_bytes());
    }
    let mut data = Vec::new();
    for (section, id, bytes) in entries {
        out.extend_from_slice(&section.to_be_bytes());
        out.extend_from_slice(&id.to_be_bytes());
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        data.extend_from_slice(bytes);
    }
    out.resize(out.len() + spare_entries as usize * super::super::xdbf::ENTRY_SIZE, 0);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.resize(out.len() + spare_free as usize * super::super::xdbf::FREE_SIZE, 0);
    out.extend_from_slice(&data);
    out
}
