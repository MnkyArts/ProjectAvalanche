use std::collections::BTreeMap;
use std::path::Path;

use ssx_content::check::{Checked, Severity};
use ssx_content::limits::MAX_RECORD_BYTES;
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::path::PackageTree;
use ssx_content::strings::{self, Lang};
use ssx_content::{ContentId, Kind};

use super::check::{push, push_for};
use crate::content::data::events::DiscEvents;
use crate::content::data::places::DiscPlaces;
use crate::content::data::places::added::{self, Input};
use crate::content::data::places::on_map;
use crate::content::data::places::routed::ADDED_KINDS;
use crate::content::data::places::rules::{self, Picture};

struct Read {
    file: String,
    text: String,
    table: toml::Table,
}

pub(super) fn check(c: &mut Checked, m: &Manifest, dir: &Path, big: &Path, patched: &BTreeMap<u32, Vec<String>>) {
    let adds: Vec<(&ContentId, String)> = m
        .add
        .iter()
        .filter(|(id, _)| ADDED_KINDS.contains(&id.kind()))
        .filter_map(|(id, e)| e.files().first().map(|f| (id, f.to_string())))
        .collect();
    if adds.is_empty() {
        return;
    }
    let tree = match PackageTree::open(dir) {
        Ok(t) => t,
        Err(e) => return push(c, Severity::Error, MANIFEST_FILE, (0, 0), e.to_string()),
    };
    let disc = DiscPlaces::load(big).and_then(|p| Ok((p, DiscEvents::load(big)?)));
    let (places, events) = match disc {
        Ok(d) => d,
        Err(e) => {
            let message = format!("the disc's ranges, peaks and events cannot be read ({e:#}): not checked");
            return push(c, Severity::Error, MANIFEST_FILE, (0, 0), message);
        }
    };
    let mut read: BTreeMap<ContentId, Read> = BTreeMap::new();
    for (id, file) in adds {
        if c.findings.iter().any(|x| x.file == file && x.severity == Severity::Error) {
            continue;
        }
        let at = m.positions.entries.get(id).copied().unwrap_or((0, 0));
        let bytes = match tree.read(&file, MAX_RECORD_BYTES) {
            Ok(b) => b,
            Err(e) => {
                push_for(c, id, Severity::Error, &file, (0, 0), e.to_string());
                continue;
            }
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        match text.parse::<toml::Table>() {
            Ok(table) => _ = read.insert(id.clone(), Read { file, text, table }),
            Err(e) => push_for(c, id, Severity::Error, &file, at, format!("{id}: {e}")),
        }
    }
    let mut input = Input::default();
    let pictures = places.peak_pictures();
    for (id, r) in &read {
        match id.kind() {
            Kind::Range => input.ranges.push((id.clone(), r.table.clone())),
            Kind::Peak => {
                picture(c, m, id, r, &places, &pictures);
                input.peaks.push((id.clone(), r.table.clone()))
            }
            Kind::Event => {
                let drop = read.get(&added::drop_of(id)).map(|d| d.table.clone());
                input.events.push((id.clone(), r.table.clone(), drop));
            }
            Kind::Drop => {
                let event = ContentId::new(id.namespace(), Kind::Event, id.path()).ok();
                if !event.is_some_and(|e| read.contains_key(&e)) {
                    let at = m.positions.entries.get(id).copied().unwrap_or((0, 0));
                    let message = format!("{id}: an added drop comes with its event of the same name");
                    push_for(c, id, Severity::Error, MANIFEST_FILE, at, message);
                }
            }
            _ => {}
        }
    }
    named(c, m, &tree, big, &events, &mut input);
    let content = crate::content::GameContent::of(big);
    let unread = crate::content::data::ge_drops::unrouted(|| content.add_drop_facts(&mut input, patched));
    if let Some(why) = unread {
        let message = format!("the disc's ge_drops cannot be read ({why}): the events' ground is not checked");
        push(c, Severity::Error, MANIFEST_FILE, (0, 0), message);
    }
    let (added, refused) = added::build(&places, &events, &input);
    for id in &added.unopened_ranges {
        let at = m.positions.entries.get(id).copied().unwrap_or((0, 0));
        let message = format!(
            "{id}: no event of this package is an Explore drop (type 0) on a peak of it, and Explore's globe opens a \
             range by its Explore drops: it is never chosen there (add a peak of it and an event of type 0 on that peak)"
        );
        push_for(c, id, Severity::Warning, MANIFEST_FILE, at, message);
    }
    for r in refused {
        let at = m.positions.entries.get(&r.id).copied().unwrap_or((0, 0));
        match read.get(&r.id) {
            Some(x) if !r.path.is_empty() => {
                let spans = ssx_content::data::spans::Spans::of(&x.text);
                let shown = ssx_core::text::shown_max(&r.path, ssx_core::text::PATH_CHARS);
                push_for(c, &r.id, Severity::Error, &x.file, spans.find(&r.path), format!("{shown}: {}", r.why));
            }
            _ => push_for(c, &r.id, Severity::Error, MANIFEST_FILE, at, format!("{}: {}", r.id, r.why)),
        }
    }
    titles(c, m, &read);
}

fn titles(c: &mut Checked, m: &Manifest, read: &BTreeMap<ContentId, Read>) {
    let ns = m.resource.name.as_str();
    let named: BTreeMap<ContentId, &ContentId> = read
        .iter()
        .filter(|(id, _)| id.kind() == Kind::Event)
        .filter_map(|(id, r)| Some((rules::title_named(&r.table).filter(|t| t.namespace() == ns)?, id)))
        .collect();
    let mut found = Vec::new();
    for t in c.m6.tables.iter().filter(|t| t.lang != Lang::En) {
        for (title, event) in &named {
            let Some(e) = t.entries.get(title) else { continue };
            if let Err(why) = strings::check_title(&e.text) {
                let message = format!(
                    "{}: {event}'s title: {why}; the game shows its English text in {}",
                    ssx_core::text::quoted(&e.key),
                    t.lang.code()
                );
                found.push(((*event).clone(), t.file.clone(), e.at, message));
            }
        }
    }
    for (event, file, at, message) in found {
        push_for(c, &event, Severity::Warning, &file, at, message);
    }
}

fn title_facts(c: &Checked, id: &ContentId) -> Result<(), String> {
    let en = c.m6.tables.iter().find(|t| t.lang == Lang::En).and_then(|t| Some((t, t.entries.get(id)?)));
    let Some((t, e)) = en else {
        return Err(format!("no English text of it (strings/en.toml: `{} = \"…\"`)", id.path()));
    };
    strings::check_against(&e.text, None)
        .and_then(|()| strings::check_title(&e.text))
        .map_err(|why| format!("its English text ({}, line {}): {why}", t.file, e.at.0))
}

fn picture(
    c: &mut Checked,
    m: &Manifest,
    id: &ContentId,
    r: &Read,
    places: &DiscPlaces,
    pictures: &std::collections::BTreeSet<String>,
) {
    let Some(name) = rules::name_of(places.fields(Kind::Peak), rules::F_PEAK_PICTURE) else { return };
    let value = r.table.get(name).and_then(toml::Value::as_str).unwrap_or_default();
    let why = match rules::picture(value, id, pictures) {
        Picture::Disc => return,
        Picture::Package(tex) if m.entry(&tex).is_some() => return,
        Picture::Package(tex) => format!("{tex} is no texture of this package"),
        Picture::Refused(why) => why,
    };
    let at = ssx_content::data::spans::Spans::of(&r.text).find(name);
    let message = format!("{name}: {why}: the game shows {}", rules::PICTURE_FALLBACK);
    push_for(c, id, Severity::Warning, &r.file, at, message);
}

fn named(c: &Checked, m: &Manifest, tree: &PackageTree, big: &Path, events: &DiscEvents, input: &mut Input) {
    let content = crate::content::GameContent::of(big);
    let ns = m.resource.name.as_str();
    for (_, event, drop) in &input.events {
        let ge = drop.as_ref().map_or("", |d| rules::text(d, &events.drop_fields, rules::F_GE_DROP));
        if let Some(map) = ge.parse::<ContentId>().ok().filter(|id| id.kind() == Kind::Map && id.namespace() == ns) {
            let facts = match c.maps.get(&map) {
                Some((_, mp)) => on_map::map_facts(&content, mp),
                None => Err("no map of that id in this package loads (its own findings say why)".to_string()),
            };
            input.maps.insert(map, facts);
        }
        if let Some(t) = rules::title_named(event).filter(|t| t.namespace() == ns) {
            let facts = title_facts(c, &t);
            input.titles.insert(t, facts);
        }
        for g in on_map::named_ghosts(event).into_iter().filter(|g| g.namespace() == ns) {
            let facts = match m.add.get(&g).and_then(|e| e.files().first().map(|f| f.to_string())) {
                Some(f) => ssx_content::package::read_ghost(tree, &f).and_then(|g| on_map::ghost_facts_of(&g)),
                None => Err("no replay of that id in this package".to_string()),
            };
            input.ghosts.insert(g, facts);
        }
    }
    if !input.ghosts.is_empty() {
        input.disc_ghosts = crate::ghosts::disc_replay_ids(big);
    }
}
