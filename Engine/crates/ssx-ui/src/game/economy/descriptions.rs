use super::catalogue::{Catalogue, Kind};
use super::reader::{self, Node, Tok};

pub const LOCALES: [&str; 6] = ["eng", "fr", "ger", "sp", "it", "jpn"];

pub fn path(locale: &str) -> String {
    format!("data/common/config/dime_descriptions_{locale}.xml")
}

// PORT(choice): the file is read within the catalogue reader's bounds, and one the reader refuses, or an `<item>` the
// console would have read through address 0 (an absent `id`: 0x82F2F190 answers 0 and 0x8290BAE8 copies it as a C
// string; an absent `name` or `description` of a found item: the length loops 0x8290D40C / 0x8290D448), refuses the
// whole file before anything is written: a mod can replace it, so it is read as hostile. The console had no bounds.
pub fn apply(catalogue: &mut Catalogue, doc: &[u8]) -> Result<usize, String> {
    let toks = reader::read(doc)?;
    let nodes: Vec<Node<'_>> = toks.iter().map(Tok::node).collect();
    let mut writes: Vec<(usize, String, String)> = Vec::new();
    let mut at = 0;
    while at < nodes.len() {
        let node = nodes[at];
        at += 1;
        let Node::Start { empty: false, .. } = node else { continue };
        while at < nodes.len() {
            let node = nodes[at];
            at += 1;
            match node {
                Node::Start { name: "item", attrs, .. } => writes.extend(item_writes(catalogue, attrs)?),
                Node::End("contents") => break,
                _ => {}
            }
        }
    }
    let written = writes.len();
    for (entry, name, description) in writes {
        let e = &mut catalogue.entries[entry];
        e.name = name;
        e.description = description;
    }
    Ok(written)
}

fn item_writes(catalogue: &Catalogue, attrs: &[(String, String)]) -> Result<Vec<(usize, String, String)>, String> {
    let attr = |key: &str| attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
    let id = attr("id").ok_or("an <item> without its id (0x8290BAE8 read address 0)")?;
    let Some(entry) = by_content_id(catalogue, id) else { return Ok(Vec::new()) };
    let name = attr("name").ok_or("a found <item> without its name (0x8290D40C read address 0)")?;
    let description =
        attr("description").ok_or("a found <item> without its description (0x8290D448 read address 0)")?;
    let mut out = vec![(entry, name.to_string(), description.to_string())];
    let e = &catalogue.entries[entry];
    let linked = match (e.kind, e.link) {
        (Kind::Dlc, id) if id != 0 => last(catalogue, Kind::Pulc, id),
        (Kind::Pulc, id) if id != 0 => last(catalogue, Kind::Dlc, id),
        _ => None,
    };
    if let Some(l) = linked {
        out.push((l, name.to_string(), description.to_string()));
    }
    Ok(out)
}

fn by_content_id(catalogue: &Catalogue, id: &str) -> Option<usize> {
    [Kind::Consumable, Kind::Pulc, Kind::Dlc]
        .into_iter()
        .find_map(|kind| catalogue.entries.iter().rposition(|e| e.kind == kind && e.content_id == id.as_bytes()))
}

fn last(catalogue: &Catalogue, kind: Kind, id: u32) -> Option<usize> {
    catalogue.entries.iter().rposition(|e| e.kind == kind && e.id == id)
}
