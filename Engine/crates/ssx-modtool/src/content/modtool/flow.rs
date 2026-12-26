use std::collections::BTreeMap;
use std::path::Path;

use ssx_content::Layer;
use ssx_content::check::{Checked, Severity};
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_content::ui::flow::json::Read;
use ssx_content::ui::flow::plan::{Base, Offer, Plan};
use ssx_content::ui::flow::port;

use super::check::{push, push_for};

pub(crate) fn base(big_root: &Path) -> Result<Base, String> {
    let mut base = Base::default();
    let files = crate::content::files::flow_files(big_root).map_err(|e| format!("{e:#}"))?;
    if !files.keys().any(|p| p.ends_with("/ssxgame.nav")) {
        return Err("data/common/fe/ssxgame.nav is not in the data folder".into());
    }
    let mut problems = Vec::new();
    for (path, file) in &files {
        let rel = path.strip_prefix("data/common/fe/").unwrap_or(path);
        let added = std::fs::read(file)
            .map_err(|e| format!("reading {}: {e}", file.display()))
            .and_then(|bytes| base.add(rel, &bytes, Read::Disc));
        problems.extend(added.err());
    }
    for (path, text, _net) in port::FILES {
        if !path.starts_with("viewmodels/extensions") {
            problems.extend(base.add(path, text.as_bytes(), Read::Strict).err().map(|e| format!("the port's {e}")));
        }
    }
    match problems.len() {
        0 => Ok(base),
        n => Err(format!("{n} files: {}", problems.join("; "))),
    }
}

pub(super) fn check(c: &mut Checked, m: &Manifest, big_root: &Path) {
    let flow = std::mem::take(&mut c.m6.flow);
    if flow.is_empty() {
        return;
    }
    let base = match base(big_root) {
        Ok(b) => b,
        Err(e) => {
            let message =
                format!("the game's front-end files cannot be read ({e}): the flow files are not checked against them");
            push(c, Severity::Error, "", (0, 0), message);
            return;
        }
    };
    let name = &m.resource.name;
    let offers: BTreeMap<_, _> = flow
        .iter()
        .map(|(id, (_, bytes))| {
            let o = Offer {
                source: name.clone(),
                layer: Layer::ClientMods,
                priority: m.resource.priority,
                bytes: bytes.clone(),
            };
            (id.clone(), vec![o])
        })
        .collect();
    let plan = Plan::build(&base, &offers);
    let menu = |id| ssx_content::ui::flow::Flow::of(id) == Some(ssx_content::ui::flow::Flow::Menu);
    for r in plan.refused.iter().filter(|r| r.source == *name && !menu(&r.id)) {
        let at = m.positions.entries.get(&r.id).copied().unwrap_or((0, 0));
        let file = flow.get(&r.id).map_or("", |(f, _)| f.as_str());
        push_for(c, &r.id, Severity::Error, MANIFEST_FILE, at, format!("{}: {file}: {}", r.id, r.why));
    }
    c.m6.flow = flow;
}
