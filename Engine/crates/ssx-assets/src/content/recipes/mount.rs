use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ssx_content::glob::Budget;
use ssx_content::limits::MAX_ENTRIES;
use ssx_content::live::view::Subject;
use ssx_content::recipe::cache::RenderCache;
use ssx_content::recipe::{Recipe, RecipeSubject, Target};
use ssx_content::{BASE_NAMESPACE, ContentId, Kind, Layer, Registry, Source};

use super::{Pkg, lock};
use crate::content::GameContent;
use crate::content::characters::RIDER_KINDS;
use crate::content::objects::is_record_kind;

// PORT(choice): 50 000 000 glob steps a package; a package past it has its patterns left out. Measured in the game:
// `equipmenticons/*` over the 5 633 texture ids took 98 021 steps (about 17 an id), three patterns 252 471, so the
// budget holds about 500 such patterns and a hostile one stops within it. The console had no recipes.
const PATTERN_BUDGET: u64 = 50_000_000;

pub struct Declared {
    pub name: String,
    pub priority: i32,
    pub manifest: PathBuf,
    pub overrides: BTreeSet<ContentId>,
    pub renders: Vec<Recipe>,
    pub positions: Vec<(usize, usize)>,
}

impl Declared {
    pub fn of(p: &ssx_content::PackageSource) -> Option<Declared> {
        let m = &p.manifest;
        (!m.renders.is_empty()).then(|| Declared {
            name: m.resource.name.clone(),
            priority: m.resource.priority,
            manifest: p.root.join(ssx_content::manifest::MANIFEST_FILE),
            overrides: m.overrides.keys().cloned().collect(),
            renders: m.renders.clone(),
            positions: m.positions.renders.clone(),
        })
    }
}

fn named_ids(r: &Recipe) -> Vec<&ContentId> {
    let mut out: Vec<&ContentId> = Vec::new();
    if let RecipeSubject::Named(s) = &r.subject {
        match s {
            Subject::Rider { rider, items } => {
                out.push(rider);
                out.extend(items.iter().filter_map(|w| w.base()));
            }
            Subject::Item { item, rider } => out.extend(item.base().into_iter().chain(rider)),
            Subject::Model { model, material } => out.extend(std::iter::once(model).chain(material)),
            Subject::Object { object } => out.push(object),
            Subject::Look { rider, .. } => out.extend(rider),
        }
    }
    if let RecipeSubject::Pictured { wearer: Some(w) } = &r.subject {
        out.push(w);
    }
    out.extend(r.clip.as_ref().map(|c| &c.clip));
    out.extend(&r.lighting);
    out
}

pub struct Expanded {
    pub recipes: Vec<Result<Vec<ContentId>, String>>,
    pub steps: u64,
}

pub fn expand(registry: &Registry, d: &Declared, known: &dyn Fn(&ContentId) -> bool) -> Expanded {
    let textures: Vec<ContentId> = registry.list(Kind::Texture);
    let mut taken: BTreeSet<ContentId> = d.overrides.clone();
    let mut budget = Budget(PATTERN_BUDGET);
    let mut out = Vec::new();
    for r in &d.renders {
        if let Some(missing) = named_ids(r).into_iter().find(|id| !registry.has(id) && !known(id)) {
            out.push(Err(format!("{missing}: no source provides it")));
            continue;
        }
        let ids = match &r.target {
            Target::Id(id) if !registry.has(id) => Err(format!("{id}: no source provides it (nothing to replace)")),
            Target::Id(id) if taken.contains(id) => Err(format!("{id}: the package replaces it otherwise")),
            Target::Id(id) => Ok(vec![id.clone()]),
            Target::Pattern { .. } => {
                let mut ids = Vec::new();
                let mut matched = 0usize;
                let mut exhausted = false;
                for id in &textures {
                    match r.target.matches(id, &mut budget) {
                        Ok(true) => {
                            matched += 1;
                            if !taken.contains(id) {
                                ids.push(id.clone());
                            }
                        }
                        Ok(false) => {}
                        Err(_) => {
                            exhausted = true;
                            break;
                        }
                    }
                }
                match (exhausted, matched, ids.len()) {
                    (true, _, _) => Err(format!("the patterns took more than {PATTERN_BUDGET} matching steps")),
                    (_, 0, _) => Err("the pattern matches no texture".into()),
                    (_, m, 0) => Err(format!("every texture it matches ({m}) the package replaces otherwise")),
                    _ => Ok(ids),
                }
            }
        };
        if let Ok(ids) = &ids {
            taken.extend(ids.iter().cloned());
        }
        out.push(ids);
    }
    let total: usize = d.overrides.len() + out.iter().flatten().map(Vec::len).sum::<usize>();
    if total > MAX_ENTRIES {
        let why = format!("{total} textures and files replaced: at most {MAX_ENTRIES} a package (its [override] cap)");
        out = out.into_iter().map(|_| Err(why.clone())).collect();
    }
    Expanded { recipes: out, steps: PATTERN_BUDGET - budget.0 }
}

pub fn diagnostic(d: &Declared, i: usize, why: &str) -> String {
    let (line, col) = d.positions.get(i).copied().unwrap_or((0, 0));
    let target = d.renders.get(i).map(|r| r.target.to_string()).unwrap_or_default();
    format!("{}:{line}:{col}: [override] {target}: render: {why}", d.manifest.display())
}

impl GameContent {
    pub fn disc_index_has(&self, id: &ContentId) -> bool {
        if id.namespace() != BASE_NAMESPACE {
            return false;
        }
        match id.kind() {
            k if RIDER_KINDS.contains(&k) => self.disc_riders().is_some_and(|d| d.has(id)),
            Kind::Anim => self.disc_anims().is_some_and(|a| a.has(id)),
            k if is_record_kind(k) => self.disc_records().is_some_and(|r| r.has(id)),
            _ => false,
        }
    }

    pub fn warm_recipes(&self, declared: &[Declared]) {
        let named = declared.iter().flat_map(|d| d.renders.iter().flat_map(named_ids));
        let kinds: BTreeSet<Kind> = named.filter(|id| id.namespace() == BASE_NAMESPACE).map(ContentId::kind).collect();
        if kinds.iter().any(|k| RIDER_KINDS.contains(k)) {
            let _ = self.disc_riders();
        }
        if kinds.contains(&Kind::Anim) {
            let _ = self.disc_anims();
        }
        if kinds.iter().any(|&k| is_record_kind(k))
            && let Some(r) = self.disc_records()
        {
            let _ = r.names();
        }
    }

    pub(in crate::content) fn mount_recipes(
        &self,
        registry: &mut Registry,
        layer: Layer,
        replace: Option<&[String]>,
        declared: Vec<Declared>,
        app_dir: Option<&Path>,
    ) -> BTreeSet<ContentId> {
        let mut notices = Vec::new();
        let mut packages = Vec::new();
        let mut refused = 0u64;
        let mut steps = 0u64;
        for d in declared {
            let mut recipes = Vec::new();
            let mut targets = Vec::new();
            let expanded = expand(registry, &d, &|id| self.disc_index_has(id));
            steps += expanded.steps;
            for (i, ids) in expanded.recipes.into_iter().enumerate() {
                match ids {
                    Ok(ids) => {
                        targets.extend(ids.into_iter().map(|id| (id, recipes.len())));
                        recipes.push(d.renders[i].clone());
                    }
                    Err(why) => {
                        refused += 1;
                        notices.push(format!("content: {}; left out", diagnostic(&d, i, &why)));
                    }
                }
            }
            if !recipes.is_empty() {
                let (name, priority) = (d.name, d.priority);
                packages
                    .push((Pkg { layer, name, priority, recipes, ready: BTreeMap::new(), mounted: false }, targets));
            }
        }
        self.recipes.signatures.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clear();
        let generation = self.generation();
        let mut inner = lock(&self.recipes.inner);
        let was_ready: BTreeSet<ContentId> = inner.packages.iter().flat_map(|p| p.ready.keys().cloned()).collect();
        inner.serial += 1;
        inner.seen = generation;
        if let Some(dir) = app_dir {
            inner.cache = Some(RenderCache::in_app_dir(dir));
        }
        inner.counts.refused += refused;
        let mut kept = Vec::new();
        let mut remap = BTreeMap::new();
        for (i, p) in std::mem::take(&mut inner.packages).into_iter().enumerate() {
            if p.layer != layer || replace.is_some_and(|names| !names.contains(&p.name)) {
                remap.insert(i, kept.len());
                kept.push(p);
            }
        }
        let mut targets: BTreeMap<ContentId, (usize, usize)> = BTreeMap::new();
        for (id, (p, r)) in std::mem::take(&mut inner.targets) {
            if let Some(&np) = remap.get(&p) {
                targets.insert(id, (np, r));
            }
        }
        for (p, ts) in packages {
            let index = kept.len();
            for (id, r) in ts {
                let wins =
                    targets.get(&id).is_none_or(|&(q, _)| (kept[q].layer, kept[q].priority) <= (layer, p.priority));
                if wins {
                    targets.insert(id, (index, r));
                }
            }
            kept.push(p);
        }
        inner.packages = kept;
        inner.targets = targets;
        inner.states.clear();
        inner.checks.clear();
        inner.jobs.clear();
        inner.stores.clear();
        inner.counts.targets = inner.targets.len() as u64;
        let total = inner.targets.len();
        for p in inner.packages.iter_mut() {
            p.ready.clear();
            p.mounted = false;
        }
        drop(inner);
        self.mount_rendered(registry);
        for n in notices {
            self.notice(n);
        }
        if total > 0 {
            self.info(format!(
                "content: render recipes replace {total} textures ({refused} recipes left out; {steps} pattern steps)"
            ));
        }
        was_ready
    }
}
