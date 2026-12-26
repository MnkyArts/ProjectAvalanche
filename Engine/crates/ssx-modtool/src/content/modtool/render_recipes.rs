use std::collections::BTreeSet;
use std::path::Path;

use ssx_content::PackageSource;
use ssx_content::check::{Checked, Severity};
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::recipe::RecipeSubject;
use ssx_content::rider::RiderEntry;

use super::check::push;
use crate::career::CareerDb;
use crate::content::GameContent;
use crate::content::recipes::subject::NotPictured;
use crate::content::recipes::{Declared, subject};

const NAMED: usize = 5;

fn meshless_here(content: &GameContent, dir: &Path, big_root: &Path) -> Result<BTreeSet<u32>, String> {
    let mut out = subject::meshless(big_root)?;
    let drawn = content.package_item_keys(&out.iter().copied().collect::<Vec<_>>());
    out.retain(|k| !drawn.contains_key(k));
    let Some(disc) = content.disc_riders() else { return Ok(out) };
    let items: Vec<(u32, &ssx_content::ContentId)> =
        out.iter().filter_map(|k| Some((*k, disc.looks.get(k)?))).collect();
    if items.is_empty() {
        return Ok(out);
    }
    let Ok(source) = PackageSource::open(dir) else { return Ok(out) };
    for (key, id) in items {
        if matches!(source.rider_entry(id), Ok(RiderEntry { model: Some(_), .. })) {
            out.remove(&key);
        }
    }
    Ok(out)
}

pub(super) fn check(c: &mut Checked, m: &Manifest, dir: &Path, big_root: &Path) {
    if m.renders.is_empty() {
        return;
    }
    let declared = Declared {
        name: m.resource.name.clone(),
        priority: m.resource.priority,
        manifest: dir.join(MANIFEST_FILE),
        overrides: m.overrides.keys().cloned().collect(),
        renders: m.renders.clone(),
        positions: m.positions.renders.clone(),
    };
    let own: BTreeSet<_> = m.content_ids().cloned().collect();
    let content = GameContent::of(big_root);
    content.warm_recipes(std::slice::from_ref(&declared));
    let known = |id: &ssx_content::ContentId| own.contains(id) || content.disc_index_has(id);
    let expanded = content.with_registry(|r| crate::content::recipes::expand(r, &declared, &known)).recipes;
    let mut db: Option<Result<CareerDb, String>> = None;
    let mut meshless: Option<Result<std::collections::BTreeSet<u32>, String>> = None;
    for (i, ids) in expanded.into_iter().enumerate() {
        let at = m.positions.renders.get(i).copied().unwrap_or((0, 0));
        let r = &m.renders[i];
        let ids = match ids {
            Ok(ids) => ids,
            Err(why) => {
                push(c, Severity::Error, MANIFEST_FILE, at, format!("[override] {}: render: {why}", r.target));
                continue;
            }
        };
        let RecipeSubject::Pictured { wearer } = &r.subject else {
            let message = format!("[override] {}: render: {} textures, rendered of its subject", r.target, ids.len());
            push(c, Severity::Note, MANIFEST_FILE, at, message);
            continue;
        };
        let db = db.get_or_insert_with(|| CareerDb::load(big_root).map_err(|e| format!("{e:#}")));
        let db = match db {
            Ok(db) => db,
            Err(e) => {
                let message = format!("[override] {}: render: the career's records cannot be read ({e})", r.target);
                push(c, Severity::Error, MANIFEST_FILE, at, message);
                continue;
            }
        };
        let meshless = meshless.get_or_insert_with(|| meshless_here(&content, dir, big_root));
        let meshless = match meshless {
            Ok(m) => &*m,
            Err(e) => {
                let message = format!("[override] {}: render: {e}", r.target);
                push(c, Severity::Error, MANIFEST_FILE, at, message);
                continue;
            }
        };
        let disc = content.disc_riders();
        let (mut none, mut no_model): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for id in &ids {
            match subject::pictured(db, disc.as_deref(), meshless, id, wearer.as_ref()) {
                Ok(_) => {}
                Err(NotPictured::Nothing(why)) => none.push(format!("{id} ({why})")),
                Err(NotPictured::NoModel(why)) => no_model.push(format!("{id} ({why})")),
            }
        }
        let rendered = ids.len() - none.len() - no_model.len();
        let mut message = format!("[override] {}: render: {} textures, {rendered} picture a look", r.target, ids.len());
        let named = |list: &[String]| list.iter().take(NAMED).map(String::as_str).collect::<Vec<_>>().join("; ");
        if !none.is_empty() {
            message.push_str(&format!("; {} picture none and keep their own: {}", none.len(), named(&none)));
        }
        if !no_model.is_empty() {
            let n = no_model.len();
            message.push_str(&format!("; {n} picture a look without a model and keep their own: {}", named(&no_model)));
        }
        let severity = if rendered == 0 { Severity::Warning } else { Severity::Note };
        push(c, severity, MANIFEST_FILE, at, message);
    }
}
