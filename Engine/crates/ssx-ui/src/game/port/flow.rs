use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value as Json;
use ssx_assets::content::GameContent;
use ssx_content::ui::flow::json::Read;
use ssx_content::ui::flow::plan::{Base, Offer, Plan, Refusal};
use ssx_content::ui::flow::{self, Flow};
use ssx_content::{Asset, ContentId, Kind, Layer};

use super::files::ROOT;
use crate::author::Layout;
use crate::avm1::Vm;
use crate::display::Player;
use crate::fs::{FileSource, PackageOrigin};
use crate::game::GameUi;
use crate::game::fe::popup::PopupDef;
use crate::game::nav::{FrontScripts, Nav};
use crate::game::store::{DataDefinition, ViewModel};
use crate::library::Library;

const FE: &str = "data/common/fe/";

#[derive(Clone, Debug, Default)]
struct Kept {
    view_models: BTreeMap<String, ViewModel>,
    definitions: BTreeMap<String, DataDefinition>,
    popups: Vec<PopupDef>,
}

pub type TakenView = (ContentId, String, Layer, Layout);

#[derive(Default)]
pub struct FlowState {
    base: Option<Arc<Base>>,
    kept: Option<Kept>,
    generation: Option<u64>,
    again: bool,
    applied: Vec<(ContentId, String, Arc<[u8]>)>,
    applied_nav: Option<Json>,
    failed: BTreeMap<(ContentId, String), (Layer, String)>,
    pub views: Vec<TakenView>,
    registered: BTreeSet<String>,
    pending: Option<(Nav, String)>,
    scripts: Option<Arc<FrontScripts>>,
    scripts_told: String,
    told: BTreeSet<String>,
    pub extensions: Vec<(String, String)>,
}

fn offers(content: &GameContent) -> (BTreeMap<ContentId, Vec<Offer>>, Vec<Refusal>) {
    content.with_registry(|r| {
        let mut out: BTreeMap<ContentId, Vec<Offer>> = BTreeMap::new();
        let mut unread = Vec::new();
        for id in r.list_above(Layer::Port, Kind::Ui) {
            let Some(f) = Flow::of(&id) else { continue };
            for (m, src) in r.providers(&id) {
                if m.layer <= Layer::Port {
                    break;
                }
                let why = match src.load(&id) {
                    Ok(Asset::Bytes(bytes)) => {
                        if f == Flow::View && !flow::is_json(&bytes) {
                            continue;
                        }
                        let o = Offer { source: m.name.to_string(), layer: m.layer, priority: m.priority, bytes };
                        out.entry(id.clone()).or_default().push(o);
                        continue;
                    }
                    Ok(_) => "not a file".to_string(),
                    Err(e) => e.to_string(),
                };
                unread.push(Refusal { id: id.clone(), source: m.name.to_string(), layer: m.layer, why, instead: None });
            }
        }
        (out, unread)
    })
}

fn add_all(
    base: &mut Base,
    files: &dyn FileSource,
    root: &str,
    dir: &str,
    ext: &str,
    mode: Read,
    out: &mut Vec<String>,
) {
    for path in files.list(&format!("{root}{dir}"), ext) {
        let Some(rel) = path.strip_prefix(root) else { continue };
        let added = files.read(&path).ok_or_else(|| format!("{path}: not found")).and_then(|b| base.add(rel, &b, mode));
        if let Err(e) = added {
            out.push(format!("flow: {e}"));
        }
    }
}

impl GameUi {
    pub(crate) fn flow_note(&mut self, line: String) {
        if let Some(fe) = self.fe.as_mut() {
            fe.note(&line);
        }
        self.stats.content_notices.push(line);
    }

    fn read_flow_base(&mut self, files: &dyn FileSource) -> Base {
        let mut base = Base::default();
        let mut problems = Vec::new();
        for (dir, ext) in [("viewmodels/", "vm"), ("viewmodels/datadefinitions/", "dd"), ("popups/", "pop")] {
            add_all(&mut base, files, FE, dir, ext, Read::Disc, &mut problems);
        }
        match files.read(Nav::PATH) {
            Some(b) => {
                if let Err(e) = base.add("ssxgame.nav", &b, Read::Disc) {
                    problems.push(format!("flow: {e}"));
                }
            }
            None => problems.push(format!("flow: {} not found", Nav::PATH)),
        }
        if let Some(port) = &self.port {
            for (dir, ext) in [("viewmodels/", "vm"), ("viewmodels/datadefinitions/", "dd"), ("popups/", "pop")] {
                add_all(&mut base, files, ROOT, dir, ext, Read::Strict, &mut problems);
            }
            for rel in ["nav/overlay.json", "nav/overlay_net.json"] {
                let path = format!("{ROOT}{rel}");
                if let Some(b) = files.read(&path)
                    && let Err(e) = base.add(rel, &b, Read::Strict)
                {
                    problems.push(format!("flow: {e}"));
                }
            }
            for l in &port.layouts {
                base.views.insert(l.view.clone());
                base.views.extend(l.also.iter().map(|(id, _)| id.clone()));
            }
        }
        for p in problems {
            self.flow_note(p);
        }
        base
    }

    pub(crate) fn follow_flow(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player) {
        let Some(mut st) = self.fe.as_mut().map(|f| std::mem::take(&mut f.flow)) else { return };
        let breach = self.nav.take_breach();
        if let Some(line) = &breach {
            self.flow_note(line.clone());
        }
        if let Some(content) = crate::sources::content_of(lib.files()) {
            let generation = content.generation();
            let decide = st.generation != Some(generation) || st.again;
            if decide {
                st.generation = Some(generation);
                st.again = false;
                self.decide_flow(&mut st, &content, lib.files());
            }
            if decide || breach.is_some() {
                let read = FrontScripts::read(lib.files());
                if !matches!((&read, &st.scripts), (Some(a), Some(b)) if a.same(b)) {
                    st.scripts = read.map(Arc::new);
                }
            }
        }
        self.take_pending_nav(&mut st);
        self.take_front_scripts(&mut st);
        self.register_package_views(&mut st, vm, lib, player);
        if let Some(fe) = self.fe.as_mut() {
            fe.flow = st;
        }
    }
}

impl GameUi {
    fn decide_flow(&mut self, st: &mut FlowState, content: &GameContent, files: &dyn FileSource) {
        let (mut offers, mut refused) = offers(content);
        for ((id, source), (layer, why)) in &st.failed {
            if let Some(list) = offers.get_mut(id)
                && list.iter().any(|o| o.source == *source)
            {
                list.retain(|o| o.source != *source);
                let r =
                    Refusal { id: id.clone(), source: source.clone(), layer: *layer, why: why.clone(), instead: None };
                refused.push(r);
            }
        }
        offers.retain(|_, l| !l.is_empty());
        if offers.is_empty() && refused.is_empty() && st.applied.is_empty() && st.applied_nav.is_none() {
            return;
        }
        let base = match &st.base {
            Some(b) => b.clone(),
            None => {
                let b = Arc::new(self.read_flow_base(files));
                st.base = Some(b.clone());
                b
            }
        };
        let plan = Plan::build(&base, &offers);
        for r in refused.iter().chain(&plan.refused) {
            let line = r.line();
            if st.told.insert(line.clone()) {
                self.flow_note(line);
            }
        }
        let mut taken: Vec<(ContentId, String, Layer)> = Vec::new();
        taken.extend(plan.views.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        taken.extend(plan.definitions.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        taken.extend(plan.popups.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        taken.extend(plan.view_models.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        taken.extend(plan.whole_nav.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        taken.extend(plan.fragments.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        taken.extend(plan.menu_files.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer)));
        let bytes = |id: &ContentId, source: &str| {
            let offer = offers.get(id).and_then(|l| l.iter().find(|o| o.source == source));
            offer.map_or_else(|| Arc::from(&[][..]), |o| o.bytes.clone())
        };
        let now: Vec<(ContentId, String, Arc<[u8]>)> =
            taken.iter().map(|(i, s, _)| (i.clone(), s.clone(), bytes(i, s))).collect();
        if now == st.applied && plan.nav == st.applied_nav {
            return;
        }
        for (id, source, layer) in &taken {
            let line = format!("content: {id} from {source} ({layer}) taken");
            if st.told.insert(line.clone()) {
                self.flow_note(line);
            }
        }
        self.apply_flow(st, &plan);
        if plan.nav != st.applied_nav {
            let chart = match &plan.nav {
                Some(c) => Ok(c.clone()),
                None => base.chart(),
            };
            match chart.map_err(anyhow::Error::msg).and_then(|c| Nav::from_json(&c)) {
                Ok(n) => st.pending = Some((n, String::new())),
                Err(e) => self.flow_note(format!("flow: the statechart does not build: {e:#}; the nav stays as it is")),
            }
        }
        st.applied = now;
        st.applied_nav = plan.nav;
    }

    fn apply_flow(&mut self, st: &mut FlowState, plan: &Plan) {
        let kept = st
            .kept
            .get_or_insert_with(|| Kept {
                view_models: self.store.view_models.clone(),
                definitions: self.store.definitions.clone(),
                popups: self.fe.as_ref().map(|f| f.popups.defs.clone()).unwrap_or_default(),
            })
            .clone();
        self.store.view_models = kept.view_models;
        self.store.definitions = kept.definitions;
        for t in &plan.definitions {
            self.store.put_definition(&t.name, &t.file);
        }
        for t in &plan.view_models {
            self.store.put_view_model(&t.name, &t.file);
            for (_, p) in st.extensions.iter().filter(|(vm, _)| *vm == t.name) {
                if !t.file.providers.contains(p) {
                    let _ = self.store.extend_view_model(&t.name, p);
                }
            }
        }
        if let Some(fe) = self.fe.as_mut() {
            fe.popups.defs = kept.popups;
            for t in &plan.popups {
                fe.popups.put(&t.name, &t.file);
            }
        }
        st.views = plan.views.iter().map(|t| (t.id.clone(), t.source.clone(), t.layer, t.file.clone())).collect();
        self.script_definitions_changed();
        if let Some(fe) = self.fe.as_mut() {
            fe.hidden = plan.menus.iter().map(|(m, e)| (*m, e.keys().copied().collect())).collect();
        }
        for line in ssx_content::ui::flow::menus::notices(&plan.menus) {
            if st.told.insert(line.clone()) {
                self.flow_note(line);
            }
        }
    }

    fn take_front_scripts(&mut self, st: &mut FlowState) {
        let same = match (self.nav.scripts(), &st.scripts) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if same || self.nav_wait.is_some() {
            return;
        }
        match self.nav.use_scripts(st.scripts.clone()) {
            Ok(()) => {
                st.scripts_told.clear();
                let line = match &st.scripts {
                    Some(s) => format!("nav: the front end's Lua runs the chart ({})", s.overrides()),
                    None => "nav: the port's interpreter runs the chart".to_string(),
                };
                self.flow_note(line);
            }
            Err(why) => {
                if !self.nav.busy() && why != st.scripts_told {
                    self.flow_note(format!("nav: the front end's scripts wait: {why}"));
                    st.scripts_told = why;
                }
            }
        }
    }

    fn take_pending_nav(&mut self, st: &mut FlowState) {
        let Some((new, told)) = st.pending.take() else { return };
        if self.nav_wait.is_some() {
            st.pending = Some((new, told));
            return;
        }
        match self.nav.rebase(&new) {
            Ok(()) => {
                if !told.is_empty() {
                    self.flow_note("flow: the packages' statechart taken".into());
                }
            }
            Err(why) => {
                let busy = self.nav.busy();
                if !busy && why != told {
                    self.flow_note(format!("flow: the packages' statechart waits: {why}"));
                }
                st.pending = Some((new, if busy { told } else { why }));
            }
        }
    }
}

impl GameUi {
    fn register_package_views(&mut self, st: &mut FlowState, vm: &mut Vm, lib: &mut Library, player: &mut Player) {
        let todo: Vec<TakenView> = st.views.iter().filter(|v| !st.registered.contains(&v.3.view)).cloned().collect();
        if todo.is_empty() {
            return;
        }
        let Some(app) = self.handler.as_deref().and_then(|h| h.strip_suffix(".mFrameworkEventHandler")) else {
            return;
        };
        let app = app.to_string();
        let installed = vm.get_path(lib, player, "_global.Avalanche").is_some_and(|v| !v.is_nullish());
        let classes = if installed { Ok(()) } else { super::install_classes(&mut vm.ctx(lib, player)) };
        for (id, source, layer, l) in todo {
            let origin = PackageOrigin { id: id.clone(), source: source.clone() };
            let done = classes
                .as_ref()
                .map_err(|e| anyhow::anyhow!("the Avalanche classes: {e:#}"))
                .and_then(|()| super::register_view(vm, lib, player, &app, &l, Some(origin)));
            match done {
                Ok(()) => {
                    st.registered.insert(l.view.clone());
                    self.flow_note(format!("flow: view {} registered ({})", l.view, crate::author::movie_url(&l.view)));
                }
                Err(e) => {
                    st.failed.insert((id, source), (layer, format!("its view does not register: {e:#}")));
                    st.again = true;
                }
            }
        }
    }
}
