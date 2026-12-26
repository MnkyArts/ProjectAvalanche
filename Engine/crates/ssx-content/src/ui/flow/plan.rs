use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::Value as Json;

use super::check::{Known, Provided};
use super::files::{self, Definition, Popup, ViewModel};
use super::json::{self, Read};
use super::nav::Chart;
use super::patch::{self, Patch, Replaced};
use super::{Flow, game_name, is_json, menus, owners, script};
use crate::id::{BASE_NAMESPACE, ContentId, PORT_NAMESPACE, valid_namespace};
use crate::registry::Layer;
use crate::ui::layout::{Layout, Owner};

#[derive(Clone, Debug)]
pub struct Offer {
    pub source: String,
    pub layer: Layer,
    pub priority: i32,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, Default)]
pub struct Base {
    pub view_models: BTreeMap<String, ViewModel>,
    pub definitions: BTreeMap<String, Definition>,
    pub popups: BTreeMap<String, Popup>,
    pub nav: Json,
    pub overlays: Vec<Patch>,
    pub views: BTreeSet<String>,
}

impl Base {
    pub fn add(&mut self, path: &str, bytes: &[u8], mode: Read) -> Result<(), String> {
        let (stem, ext) = path.rsplit_once('.').ok_or_else(|| format!("{path}: not a flow file"))?;
        if ext == "json" && stem.starts_with("views/") {
            let text = std::str::from_utf8(bytes).map_err(|_| format!("{path}: not UTF-8 text"))?;
            let l = Layout::parse(path, text).map_err(|e| e.to_string())?;
            self.views.extend(std::iter::once(l.view).chain(l.also.into_iter().map(|(id, _)| id)));
            return Ok(());
        }
        let name = stem.rsplit('/').next().unwrap_or(stem).to_string();
        let flow = match ext {
            "pop" => Flow::Popup,
            "vm" => Flow::ViewModel,
            "dd" => Flow::Definition,
            "nav" => Flow::Nav,
            "json" if stem.starts_with("nav/") => Flow::NavPatch,
            _ => return Err(format!("{path}: not a flow file")),
        };
        let lim = flow.limits().ok_or_else(|| format!("{path}: not a flow file"))?;
        let root = json::read(bytes, lim, mode).map_err(|e| format!("{path}: {e}"))?.root;
        let at = |e: String| format!("{path}: {e}");
        match flow {
            Flow::Popup => drop(self.popups.insert(name, files::popup(&root).map_err(at)?)),
            Flow::ViewModel => drop(self.view_models.insert(name, files::view_model(&root).map_err(at)?)),
            Flow::Definition => drop(self.definitions.insert(name, files::definition(&root).map_err(at)?)),
            Flow::Nav => self.nav = root,
            _ => self.overlays.push(patch::port(&root).map_err(at)?),
        }
        Ok(())
    }

    pub fn chart(&self) -> Result<Json, String> {
        with_overlays(&self.nav, &self.overlays)
    }
}

#[derive(Clone, Debug)]
pub struct Taken<T> {
    pub id: ContentId,
    pub name: String,
    pub source: String,
    pub layer: Layer,
    pub file: T,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub id: ContentId,
    pub source: String,
    pub layer: Layer,
    pub why: String,
    pub instead: Option<String>,
}

impl Refusal {
    pub fn line(&self) -> String {
        let instead = self.instead.as_ref().map_or(String::new(), |n| format!("; {n} is used instead"));
        format!("content: {} from {} ({}) not used: {}{instead}", self.id, self.source, self.layer, self.why)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub popups: Vec<Taken<Popup>>,
    pub view_models: Vec<Taken<ViewModel>>,
    pub definitions: Vec<Taken<Definition>>,
    pub views: Vec<Taken<Layout>>,
    pub fragments: Vec<Taken<()>>,
    pub whole_nav: Option<Taken<()>>,
    pub nav: Option<Json>,
    pub events: BTreeMap<String, BTreeSet<String>>,
    pub menus: menus::Hidden,
    pub menu_files: Vec<Taken<()>>,
    pub refused: Vec<Refusal>,
}

fn source_refused(o: &Offer) -> Option<String> {
    if o.layer == Layer::Server {
        return Some(
            "a server's front-end flow is not taken: a server's screens wait for their delivery's decision, as its \
             movies"
                .into(),
        );
    }
    if !valid_namespace(&o.source) {
        return Some(format!("{} is no package's name", o.source));
    }
    None
}

fn is_base(id: &ContentId) -> bool {
    matches!(id.namespace(), BASE_NAMESPACE | PORT_NAMESPACE)
}

fn base_instead(id: &ContentId) -> &'static str {
    if id.namespace() == PORT_NAMESPACE { "the port's file" } else { "the disc's file" }
}

fn read_json(flow: Flow, bytes: &[u8]) -> Result<Json, String> {
    let lim = flow.limits().ok_or("a layout is read by its own reader")?;
    json::read(bytes, lim, Read::Strict).map(|p| p.root)
}

fn choose<'o, T>(
    refused: &mut Vec<Refusal>,
    id: &ContentId,
    offers: &'o [Offer],
    fallback: Option<&str>,
    mut read: impl FnMut(&Offer) -> Result<T, String>,
) -> Option<(T, &'o Offer)> {
    for (i, o) in offers.iter().enumerate() {
        let why = match source_refused(o).map_or_else(|| read(o), Err) {
            Ok(t) => return Some((t, o)),
            Err(why) => why,
        };
        let instead = offers.get(i + 1).map(|n| n.source.clone()).or_else(|| fallback.map(str::to_string));
        refused.push(Refusal { id: id.clone(), source: o.source.clone(), layer: o.layer, why, instead });
    }
    None
}

fn name_of(id: &ContentId) -> Result<String, String> {
    game_name(id).ok_or_else(|| format!("{}: a flow file's name is [A-Za-z0-9_] (no `.` or `-`)", id.path()))
}

fn layout(id: &ContentId, bytes: &[u8]) -> Result<(String, Layout), String> {
    let name = name_of(id)?;
    if !is_json(bytes) {
        return Err("a view's file is a movie (.swf / .gfx) or a layout (JSON)".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "a layout is UTF-8 text".to_string())?;
    let l = Layout::parse_for(id.as_str(), text, Owner::Package(id.namespace())).map_err(|e| e.to_string())?;
    if l.view != name {
        return Err(format!("its view is {}, the id's is {name}", l.view));
    }
    Ok((name, l))
}

pub fn read_alone(id: &ContentId, bytes: &[u8], package: &str) -> Result<(), String> {
    let ns = owners(id, package);
    match Flow::of(id).ok_or("not a flow file's id")? {
        Flow::View => layout(id, bytes).map(drop),
        Flow::Definition if !is_base(id) => script::read(id, bytes, package).map(drop),
        Flow::Definition => files::definition(&read_json(Flow::Definition, bytes)?).map(drop),
        Flow::Popup => {
            let p = files::popup(&read_json(Flow::Popup, bytes)?)?;
            if is_base(id) { super::check::popup_texts(&p) } else { super::check::popup(&p, &ns, None) }
        }
        Flow::ViewModel => files::view_model(&read_json(Flow::ViewModel, bytes)?).map(drop),
        Flow::Nav => Chart::read(&read_json(Flow::Nav, bytes)?).map(drop),
        Flow::NavPatch => patch::parse(&read_json(Flow::NavPatch, bytes)?, &ns).map(drop),
        Flow::Menu => menus::read(id, bytes, package).map(drop).map_err(|r| r.line()),
    }
}

impl Plan {
    pub fn build(base: &Base, offers: &BTreeMap<ContentId, Vec<Offer>>) -> Plan {
        let mut plan = Plan::default();
        let mut known = Known::default();
        for (n, vm) in &base.view_models {
            known.view_models.insert(n.clone(), vm.view.clone());
            known.views.insert(vm.view.clone());
        }
        known.views.extend(base.views.iter().cloned());
        for (n, p) in &base.popups {
            known.popups.insert(n.clone(), p.buttons.iter().map(|(_, e)| e.clone()).collect());
        }
        for (n, d) in &base.definitions {
            known.providers.insert(n.clone(), Provided::of(d));
        }
        let of = |f: Flow| offers.iter().filter(move |(id, _)| Flow::of(id) == Some(f));
        let fallback = |id: &ContentId, has: bool| (is_base(id) && has).then(|| base_instead(id));
        let missing = |id: &ContentId, what: &str, name: &str| {
            let whose = if id.namespace() == PORT_NAMESPACE { "the port" } else { "the disc" };
            format!("{whose} has no {what} {name} to replace")
        };
        for (id, list) in of(Flow::View) {
            let found = choose(&mut plan.refused, id, list, None, |o| layout(id, &o.bytes));
            if let Some(((name, l), o)) = found {
                known.views.insert(name.clone());
                plan.views.push(Taken { id: id.clone(), name, source: o.source.clone(), layer: o.layer, file: l });
            }
        }
        let mut own: BTreeMap<String, usize> = BTreeMap::new();
        for (id, list) in of(Flow::Definition).filter(|(id, _)| !is_base(id)) {
            let found = choose(&mut plan.refused, id, list, None, |o| {
                let (name, d) = script::read(id, &o.bytes, &o.source)?;
                let n = own.get(&o.source).copied().unwrap_or(0);
                if n >= script::caps::PROVIDERS {
                    return Err(format!("the package's providers are {} at most", script::caps::PROVIDERS));
                }
                Ok((name, d))
            });
            if let Some(((name, d), o)) = found {
                *own.entry(o.source.clone()).or_default() += 1;
                known.providers.insert(name.clone(), Provided::of(&d));
                let actions = d.actions.iter().chain(d.data.iter().flat_map(|x| x.actions.iter()));
                known.provider_actions.extend(actions.map(|a| a.action.clone()));
                let (source, layer) = (o.source.clone(), o.layer);
                plan.definitions.push(Taken { id: id.clone(), name, source, layer, file: d });
            }
        }
        for (id, list) in of(Flow::Definition).filter(|(id, _)| is_base(id)) {
            let has = game_name(id).is_some_and(|n| base.definitions.contains_key(&n));
            let found = choose(&mut plan.refused, id, list, fallback(id, has), |o| {
                let name = name_of(id)?;
                let b = base.definitions.get(&name).ok_or_else(|| missing(id, "data definition", &name))?;
                let d = files::definition(&read_json(Flow::Definition, &o.bytes)?)?;
                super::check::definition(&d, &Provided::of(b))?;
                Ok((name, d))
            });
            if let Some(((name, d), o)) = found {
                plan.definitions.push(Taken {
                    id: id.clone(),
                    name,
                    source: o.source.clone(),
                    layer: o.layer,
                    file: d,
                });
            }
        }
        for (id, list) in of(Flow::Popup) {
            let has = game_name(id).is_some_and(|n| base.popups.contains_key(&n));
            let found = choose(&mut plan.refused, id, list, fallback(id, has), |o| {
                let name = name_of(id)?;
                let b = match base.popups.get(&name) {
                    Some(b) => Some(b.buttons.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>()),
                    None if is_base(id) => return Err(missing(id, "popup", &name)),
                    None => None,
                };
                let p = files::popup(&read_json(Flow::Popup, &o.bytes)?)?;
                super::check::popup(&p, &owners(id, &o.source), b.as_deref())?;
                Ok((name, p))
            });
            if let Some(((name, p), o)) = found {
                known.popups.insert(name.clone(), p.buttons.iter().map(|(_, e)| e.clone()).collect());
                plan.popups.push(Taken { id: id.clone(), name, source: o.source.clone(), layer: o.layer, file: p });
            }
        }
        for (id, list) in of(Flow::ViewModel) {
            let has = game_name(id).is_some_and(|n| base.view_models.contains_key(&n));
            let found = choose(&mut plan.refused, id, list, fallback(id, has), |o| {
                let name = name_of(id)?;
                if is_base(id) && !base.view_models.contains_key(&name) {
                    return Err(missing(id, "view model", &name));
                }
                let vm = files::view_model(&read_json(Flow::ViewModel, &o.bytes)?)?;
                known.view_model(&vm, &owners(id, &o.source), is_base(id))?;
                super::signin::view_model(&name, &vm)?;
                Ok((name, vm))
            });
            if let Some(((name, vm), o)) = found {
                known.view_models.insert(name.clone(), vm.view.clone());
                plan.view_models.push(Taken {
                    id: id.clone(),
                    name,
                    source: o.source.clone(),
                    layer: o.layer,
                    file: vm,
                });
            }
        }
        plan.build_menus(offers);
        plan.build_nav(base, offers, &mut known);
        plan
    }

    fn build_menus(&mut self, offers: &BTreeMap<ContentId, Vec<Offer>>) {
        let mut ids: Vec<(&ContentId, &Vec<Offer>)> =
            offers.iter().filter(|(id, _)| Flow::of(id) == Some(Flow::Menu)).collect();
        ids.sort_by_cached_key(|(id, list)| fragment_order(id, list));
        for (id, list) in ids {
            let before = &self.menus;
            let found = choose(&mut self.refused, id, list, None, |o| {
                let h = menus::read(id, &o.bytes, &o.source).map_err(|r| r.line())?;
                let mut joined = before.clone();
                menus::join(&mut joined, &o.source, &h)?;
                Ok((h, joined))
            });
            let Some(((h, joined), o)) = found else { continue };
            self.menus = joined;
            for (pos, why) in h.unknown {
                let why = format!("{pos}: {why}");
                self.refused.push(Refusal {
                    id: id.clone(),
                    source: o.source.clone(),
                    layer: o.layer,
                    why,
                    instead: None,
                });
            }
            let name = name_of(id).unwrap_or_default();
            self.menu_files.push(Taken { id: id.clone(), name, source: o.source.clone(), layer: o.layer, file: () });
        }
    }
}

fn with_overlays(chart: &Json, overlays: &[Patch]) -> Result<Json, String> {
    let mut j = chart.clone();
    for o in overlays {
        j = o.apply(&j, PORT_NAMESPACE, &mut Replaced::new())?;
    }
    Ok(j)
}

fn fragment_order(id: &ContentId, offers: &[Offer]) -> (std::cmp::Reverse<(Layer, i32)>, String, ContentId) {
    let first = offers.first().map_or((Layer::Base, 0), |o| (o.layer, o.priority));
    (std::cmp::Reverse(first), offers.first().map(|o| o.source.clone()).unwrap_or_default(), id.clone())
}

impl Plan {
    fn build_nav(&mut self, base: &Base, offers: &BTreeMap<ContentId, Vec<Offer>>, known: &mut Known) {
        let nav_offers: Vec<(&ContentId, &Vec<Offer>)> =
            offers.iter().filter(|(id, _)| matches!(Flow::of(id), Some(Flow::Nav | Flow::NavPatch))).collect();
        if nav_offers.is_empty() {
            return;
        }
        let before = Chart::read(&base.nav).and_then(|_| {
            let j = with_overlays(&base.nav, &base.overlays)?;
            Ok((Chart::read(&j)?, j))
        });
        let (with_port, mut chart) = match before {
            Ok(b) => b,
            Err(e) => {
                for (id, list) in nav_offers {
                    let why = format!("the statechart before the packages does not read: {e}");
                    let r = list.iter().map(|o| Refusal {
                        id: id.clone(),
                        source: o.source.clone(),
                        layer: o.layer,
                        why: why.clone(),
                        instead: None,
                    });
                    self.refused.extend(r);
                }
                return;
            }
        };
        known.add_chart_actions(&with_port);
        let whole = BASE_NAMESPACE.to_string() + ":ui/ssxgame";
        if let Some(list) = ContentId::parse(&whole).ok().and_then(|id| offers.get_key_value(&id)) {
            let (id, list) = list;
            let found = choose(&mut self.refused, id, list, Some("the disc's file"), |o| {
                let root = read_json(Flow::Nav, &o.bytes)?;
                Chart::read(&root)?;
                let j = with_overlays(&root, &base.overlays)
                    .map_err(|e| format!("the port's states do not apply over it: {e}"))?;
                known.whole_chart(&Chart::read(&j)?, &with_port)?;
                Ok(j)
            });
            if let Some((j, o)) = found {
                chart = j;
                self.whole_nav = Some(Taken {
                    id: id.clone(),
                    name: "ssxgame".into(),
                    source: o.source.clone(),
                    layer: o.layer,
                    file: (),
                });
            }
        }
        let mut fragments: Vec<(&ContentId, &Vec<Offer>)> =
            nav_offers.into_iter().filter(|(id, _)| Flow::of(id) == Some(Flow::NavPatch)).collect();
        fragments.sort_by_cached_key(|(id, list)| fragment_order(id, list));
        let mut replaced = Replaced::new();
        for (id, list) in fragments {
            let found = choose(&mut self.refused, id, list, None, |o| {
                let ns = owners(id, &o.source);
                let p = patch::parse(&read_json(Flow::NavPatch, &o.bytes)?, &ns)?;
                let mut r = replaced.clone();
                let new = p.apply(&chart, &o.source, &mut r)?;
                known.patch(&p, &Chart::read(&new)?, &ns)?;
                Ok((new, r, name_of(id)?))
            });
            if let Some(((new, r, name), o)) = found {
                chart = new;
                replaced = r;
                self.fragments.push(Taken { id: id.clone(), name, source: o.source.clone(), layer: o.layer, file: () });
            }
        }
        if self.whole_nav.is_none() && self.fragments.is_empty() {
            return;
        }
        if let Ok(c) = Chart::read(&chart) {
            for e in c.events() {
                if let Some(o) = super::owner(e) {
                    self.events.entry(o.to_string()).or_default().insert(e.to_string());
                }
            }
        }
        self.nav = Some(chart);
    }
}
