use quick_xml::Reader;
use quick_xml::events::Event;

use super::catalogue::{self, Catalogue, Kind, strtoul};

pub const FILE: &str = "dimecontentinfo.xml";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Read { marked: usize },
    NewerCatalogue { version: u32, marked: usize },
    Stopped { reason: String, marked: usize },
}

const TAGS: [&str; 7] =
    ["dimeVersion", "titleid", "uniqueDlcId", "uniquePulcId", "name", "contentVersion", "dimeConfigFileVersion"];

pub fn mark(c: &mut Catalogue, doc: &[u8]) -> Outcome {
    // PORT(choice): the file is read only up to the catalogue's bound (256 KiB, `catalogue::MAX_BYTES`), as UTF-8, with
    // XML's five entities and no DOCTYPE; the retail files are under 300 bytes. A package's file is hostile input; the
    // console's reader had no bound.
    if doc.len() > catalogue::MAX_BYTES {
        return Outcome::Stopped { reason: format!("larger than {} bytes", catalogue::MAX_BYTES), marked: 0 };
    }
    let Ok(text) = std::str::from_utf8(doc.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(doc)) else {
        return Outcome::Stopped { reason: "not UTF-8".into(), marked: 0 };
    };
    let mut reader = Reader::from_str(text);
    reader.config_mut().check_end_names = false;
    let mut s = State { flags: [false; TAGS.len()], content_version: 0, pending: String::new(), marked: 0 };
    loop {
        let event = match reader.read_event() {
            Ok(e) => e,
            Err(e) => {
                let reason = format!("at byte {}: {e}", reader.buffer_position());
                return s.text(c).unwrap_or(Outcome::Stopped { reason, marked: s.marked });
            }
        };
        let piece = match &event {
            Event::Text(t) => Some(t.xml10_content().map(|s| s.into_owned()).map_err(|e| e.to_string())),
            Event::CData(t) => Some(t.decode().map(|s| s.into_owned()).map_err(|e| e.to_string())),
            Event::GeneralRef(r) => Some(entity(r)),
            _ => None,
        };
        match piece {
            Some(Ok(text)) => {
                s.pending.push_str(&text);
                continue;
            }
            Some(Err(reason)) => return Outcome::Stopped { reason, marked: s.marked },
            None => {}
        }
        if let Some(outcome) = s.text(c) {
            return outcome;
        }
        match event {
            Event::Start(e) => {
                if let Some(i) = TAGS.iter().position(|t| t.as_bytes() == e.name().as_ref()) {
                    s.flags[i] = true;
                }
            }
            Event::End(_) => s.flags = [false; TAGS.len()],
            Event::DocType(_) => {
                return Outcome::Stopped { reason: "a DOCTYPE (no DTD is read)".into(), marked: s.marked };
            }
            Event::Eof => return Outcome::Read { marked: s.marked },
            _ => {}
        }
    }
}

struct State {
    flags: [bool; TAGS.len()],
    content_version: u32,
    pending: String,
    marked: usize,
}

impl State {
    fn text(&mut self, c: &mut Catalogue) -> Option<Outcome> {
        if self.pending.is_empty() {
            return None;
        }
        let text = std::mem::take(&mut self.pending);
        let i = self.flags.iter().position(|&f| f)?;
        self.flags[i] = false;
        match TAGS[i] {
            "uniqueDlcId" => {
                self.marked += usize::from(install(c, Kind::Dlc, strtoul(&text, 16), self.content_version))
            }
            "uniquePulcId" => {
                self.marked += usize::from(install(c, Kind::Pulc, strtoul(&text, 16), self.content_version));
            }
            "contentVersion" => self.content_version = strtoul(&text, 10),
            "dimeConfigFileVersion" => {
                let version = strtoul(&text, 10);
                if c.file_version < version {
                    return Some(Outcome::NewerCatalogue { version, marked: self.marked });
                }
            }
            _ => {}
        }
        None
    }
}

fn install(c: &mut Catalogue, kind: Kind, id: u32, version: u32) -> bool {
    let Some(e) = c.entries.iter_mut().rev().find(|e| e.kind == kind && e.id == id) else { return false };
    if e.installed_version > version {
        return false;
    }
    e.installed = true;
    e.installed_version = version;
    true
}

fn entity(r: &quick_xml::events::BytesRef<'_>) -> Result<String, String> {
    if let Some(c) = r.resolve_char_ref().map_err(|e| e.to_string())? {
        return Ok(c.to_string());
    }
    let name = r.decode().map_err(|e| e.to_string())?;
    match name.as_ref() {
        "amp" => Ok("&".into()),
        "lt" => Ok("<".into()),
        "gt" => Ok(">".into()),
        "quot" => Ok("\"".into()),
        "apos" => Ok("'".into()),
        other => Err(format!("the entity &{}; (none is expanded)", ssx_core::text::shown_max(other, 40))),
    }
}
