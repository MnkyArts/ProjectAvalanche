use std::borrow::Cow;

use quick_xml::Reader;
use quick_xml::events::{BytesRef, BytesStart, Event};

use super::catalogue::{MAX_BYTES, MAX_DEPTH, MAX_ELEMENTS, MAX_TEXT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Node<'a> {
    Start { name: &'a str, attrs: &'a [(String, String)], empty: bool },
    End(&'a str),
    Text(&'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Tok {
    Start { name: String, attrs: Vec<(String, String)>, empty: bool },
    End(String),
    Text(String),
}

impl Tok {
    pub(super) fn node(&self) -> Node<'_> {
        match self {
            Tok::Start { name, attrs, empty } => Node::Start { name, attrs, empty: *empty },
            Tok::End(name) => Node::End(name),
            Tok::Text(text) => Node::Text(text),
        }
    }
}

fn shown(s: &str) -> String {
    ssx_core::text::shown_max(s, 40).to_string()
}

pub(super) fn entity(r: &BytesRef<'_>) -> Result<char, String> {
    if let Some(c) = r.resolve_char_ref().map_err(|e| e.to_string())? {
        return Ok(c);
    }
    match r.decode().map_err(|e| e.to_string())?.as_ref() {
        "amp" => Ok('&'),
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "quot" => Ok('"'),
        "apos" => Ok('\''),
        other => Err(format!("the entity &{}; (none is expanded)", shown(other))),
    }
}

fn line_ends(s: &str) -> Cow<'_, str> {
    if s.contains('\r') { Cow::Owned(s.replace("\r\n", "\n").replace('\r', "\n")) } else { Cow::Borrowed(s) }
}

fn value(raw: &[u8]) -> Result<String, String> {
    let raw = std::str::from_utf8(raw).map_err(|_| "an attribute value that is not UTF-8")?;
    let five = |name: &str| match name {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        _ => None,
    };
    let text = line_ends(raw);
    let value = quick_xml::escape::unescape_with(&text, five).map_err(|e| format!("{e} (none is expanded)"))?;
    Ok(value.into_owned())
}

fn start(e: &BytesStart<'_>) -> Result<(String, Vec<(String, String)>), String> {
    let name = std::str::from_utf8(e.name().as_ref()).map_err(|_| "a name that is not UTF-8")?.to_string();
    let mut attrs = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|err| format!("an attribute of <{}>: {err}", shown(&name)))?;
        let key = std::str::from_utf8(a.key.as_ref()).map_err(|_| "an attribute name that is not UTF-8")?;
        let value = value(&a.value).map_err(|err| format!("an attribute of <{}>: {err}", shown(&name)))?;
        if value.len() > MAX_TEXT || attrs.len() >= 16 {
            return Err(format!("<{}> has an attribute over {MAX_TEXT} bytes or more than 16", shown(&name)));
        }
        attrs.push((key.to_string(), value));
    }
    Ok((name, attrs))
}

fn push(run: &mut Option<String>, piece: &str) -> Result<(), String> {
    if piece.is_empty() && run.is_none() {
        return Ok(());
    }
    let open = run.get_or_insert_with(String::new);
    if open.len() + piece.len() > MAX_TEXT {
        return Err(format!("a text node of more than {MAX_TEXT} bytes"));
    }
    open.push_str(piece);
    Ok(())
}

// PORT(choice): only one well-formed XML 1.0 document in UTF-8 is read, and anything else refuses the whole file: a
// mod, a package or a server hands it in. The console's reader stopped at its first syntax error or unknown entity
// (answering 0 at 0x82F34148 / 0x82F3416C, which every DIME walker takes for the document's end, so the nodes before
// the error counted), read a DOCTYPE's declarations (0x82F32800), and took an end tag that does not close the open
// element, a second root element and text beside the root as nodes like any other (an end tag is refused only with
// no element open, 0x82F33478…0x82F33484).
// PORT(choice): an empty CDATA section refuses the file. The console's state 3 found nothing to end at `]]>`
// (0x82F33DC0…0x82F33DD0) and went to state 0 with the next character appended to its text buffer
// (0x82F33DD4…0x82F33DE8), so `<a><![CDATA[]]></a>` read the end tag on as text.
pub(super) fn read(doc: &[u8]) -> Result<Vec<Tok>, String> {
    if doc.len() > MAX_BYTES {
        return Err(format!("larger than {MAX_BYTES} bytes"));
    }
    let text = std::str::from_utf8(doc.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(doc)).map_err(|_| "not UTF-8")?;
    let mut reader = Reader::from_str(text);
    let (mut out, mut run, mut open, mut elements, mut rooted) =
        (Vec::new(), None::<String>, Vec::new(), 0usize, false);
    loop {
        let event = reader.read_event().map_err(|e| format!("at byte {}: {e}", reader.buffer_position()))?;
        match &event {
            Event::Text(t) => {
                push(&mut run, &t.xml10_content().map_err(|e| e.to_string())?)?;
                continue;
            }
            Event::GeneralRef(r) => {
                push(&mut run, entity(r)?.encode_utf8(&mut [0u8; 4]))?;
                continue;
            }
            _ => {}
        }
        if let Some(t) = run.take() {
            if open.is_empty() && !t.trim().is_empty() {
                return Err("text outside the root element".into());
            }
            out.push(Tok::Text(t));
        }
        match event {
            Event::Start(_) | Event::Empty(_) if open.is_empty() && rooted => {
                return Err("a second root element".into());
            }
            Event::Start(_) | Event::Empty(_) if open.len() >= MAX_DEPTH || elements >= MAX_ELEMENTS => {
                return Err(format!("deeper than {MAX_DEPTH} levels or more than {MAX_ELEMENTS} elements"));
            }
            Event::Start(e) => {
                let (name, attrs) = start(&e)?;
                (elements, rooted) = (elements + 1, true);
                open.push(name.clone());
                out.push(Tok::Start { name, attrs, empty: false });
            }
            Event::Empty(e) => {
                let (name, attrs) = start(&e)?;
                (elements, rooted) = (elements + 1, true);
                out.push(Tok::Start { name, attrs, empty: true });
            }
            Event::End(e) => {
                let name = std::str::from_utf8(e.name().as_ref()).map_err(|_| "a name that is not UTF-8")?.to_string();
                if open.pop().as_deref() != Some(name.as_str()) {
                    return Err(format!("the end tag </{}> does not close the open element", shown(&name)));
                }
                out.push(Tok::End(name));
            }
            Event::CData(c) => {
                let section = c.xml10_content().map_err(|e| e.to_string())?;
                if section.is_empty() {
                    return Err("an empty CDATA section (0x82F33DD4 read the next character into its text)".into());
                }
                if section.len() > MAX_TEXT {
                    return Err(format!("a text node of more than {MAX_TEXT} bytes"));
                }
                out.push(Tok::Text(section.into_owned()));
                run = Some(String::new());
            }
            Event::DocType(_) => return Err("a DOCTYPE (no DTD is read)".into()),
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            Event::Eof => break,
            Event::Text(_) | Event::GeneralRef(_) => {}
        }
    }
    if !open.is_empty() {
        return Err("the document ends inside an element".into());
    }
    if !rooted {
        return Err("no root element".into());
    }
    Ok(out)
}
