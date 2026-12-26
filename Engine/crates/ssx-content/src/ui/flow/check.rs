use std::collections::{BTreeMap, BTreeSet};

use super::caps;
use super::files::{Definition, Popup, ViewModel};
use super::nav::{Act, Chart};
use super::patch::Patch;
use crate::id::{ContentId, Kind};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Provided {
    pub dps: BTreeSet<String>,
    pub actions: BTreeMap<String, BTreeSet<Option<String>>>,
    pub bindings: BTreeSet<String>,
}

impl Provided {
    pub fn of(d: &Definition) -> Provided {
        let mut p = Provided::default();
        for a in d.actions.iter().chain(d.data.iter().flat_map(|x| x.actions.iter())) {
            p.actions.entry(a.action.clone()).or_default().insert(a.argument.clone());
        }
        p.dps = d.data.iter().map(|x| x.dp.clone()).collect();
        p.bindings = d.bindings.iter().map(|(_, b)| b.clone()).collect();
        p
    }
}

#[derive(Clone, Debug, Default)]
pub struct Known {
    pub view_models: BTreeMap<String, String>,
    pub views: BTreeSet<String>,
    pub popups: BTreeMap<String, Vec<String>>,
    pub providers: BTreeMap<String, Provided>,
    pub actions: BTreeSet<String>,
    pub provider_actions: BTreeSet<String>,
}

const VIEW_MODEL_ACTIONS: [&str; 2] = ["loadView", "unloadView"];
const POPUP_ACTIONS: [&str; 2] = ["pushPopup", "popPopup"];

use super::reachable;

impl Known {
    pub fn add_chart_actions(&mut self, chart: &Chart) {
        self.actions.extend(chart.all_actions().map(|a| a.name.clone()));
        self.actions.insert("invoke".into());
    }

    pub fn action(&self, a: &Act, chart: &Chart, ns: &[&str], what: &str) -> Result<(), String> {
        let first = a.args.first().map(String::as_str);
        let what = format!("{what}: {}", a.name);
        if VIEW_MODEL_ACTIONS.contains(&a.name.as_str()) {
            let vm = first.ok_or(format!("{what} names no view model"))?;
            reachable(vm, ns, &what)?;
            return self.view_models.contains_key(vm).then_some(()).ok_or(format!("{what}: no view model {vm}"));
        }
        if POPUP_ACTIONS.contains(&a.name.as_str()) {
            let p = first.ok_or(format!("{what} names no popup"))?;
            reachable(p, ns, &what)?;
            return self.popups.contains_key(p).then_some(()).ok_or(format!("{what}: no popup {p}"));
        }
        if a.name == "invoke" {
            let e = first.ok_or(format!("{what} names no event"))?;
            reachable(e, ns, &what)?;
            return chart.events().contains(e).then_some(()).ok_or(format!("{what}: no transition is on {e}"));
        }
        if super::owner(&a.name).is_some() {
            reachable(&a.name, ns, &what)?;
            if !self.provider_actions.contains(&a.name) {
                return Err(format!("{what}: no data definition of the package declares this action"));
            }
            return Ok(());
        }
        if !self.actions.contains(&a.name) {
            return Err(format!("{what}: the game has no such action"));
        }
        Ok(())
    }

    pub fn view_model(&self, vm: &ViewModel, ns: &[&str], base: bool) -> Result<(), String> {
        reachable(&vm.view, ns, "its view")?;
        if !self.views.contains(&vm.view) {
            return Err(format!("its view {} is no view of the ViewMap's", vm.view));
        }
        for p in &vm.providers {
            reachable(p, ns, "a provider")?;
            if base && super::owner(p).is_some() {
                return Err(format!(
                    "the provider {p} is a package's: the disc's and the port's view models name the game's providers"
                ));
            }
            if !self.providers.contains_key(p) {
                return Err(format!("the provider {p} does not exist (no data definition)"));
            }
        }
        Ok(())
    }
}

pub fn definition(d: &Definition, base: &Provided) -> Result<(), String> {
    for a in d.actions.iter().chain(d.data.iter().flat_map(|x| x.actions.iter())) {
        match base.actions.get(&a.action) {
            None => return Err(format!("the action {}: the provider has no such action", a.action)),
            Some(t) if !t.contains(&a.argument) => {
                let types: Vec<&str> = t.iter().map(|a| a.as_deref().unwrap_or("none")).collect();
                let types = types.join(" or ");
                let this = a.argument.as_deref().unwrap_or("none");
                return Err(format!("the action {}: its argument is {types}, not {this}", a.action));
            }
            Some(_) => {}
        }
    }
    for x in &d.data {
        for dp in std::iter::once(&x.dp).chain(&x.deps) {
            if !base.dps.contains(dp) {
                return Err(format!("the datum {}: the provider has no data object {dp}", x.view));
            }
        }
    }
    for (v, b) in &d.bindings {
        if !base.bindings.contains(b) {
            return Err(format!("the binding {v}: the provider has no binding {b}"));
        }
    }
    Ok(())
}

pub fn is_text_key(s: &str) -> bool {
    let key = !s.is_empty() && s.len() <= caps::NAME && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    key || ContentId::parse(s).is_ok_and(|id| id.kind() == Kind::String)
}

pub fn popup_texts(p: &Popup) -> Result<(), String> {
    let labels = p.buttons.iter().enumerate().map(|(i, (l, _))| (format!("the button {}'s `label`", i + 1), l));
    let texts = [("`title`".to_string(), &p.title)].into_iter().chain(p.body.iter().map(|b| ("`body`".into(), b)));
    for (what, s) in texts.chain(labels) {
        if !is_text_key(s) {
            crate::strings::check_text(s).map_err(|e| format!("the popup's {what}: {e}"))?;
        }
    }
    Ok(())
}

pub fn popup(p: &Popup, ns: &[&str], base: Option<&[String]>) -> Result<(), String> {
    popup_texts(p)?;
    for (label, event) in &p.buttons {
        let theirs = base.is_some_and(|b| b.contains(event));
        if !theirs && !super::owner(event).is_some_and(|o| ns.contains(&o)) {
            let base = match base {
                Some(b) if !b.is_empty() => format!("the popup's own ({}) or ", b.join(", ")),
                _ => String::new(),
            };
            let own = ns.join(":…` or `");
            return Err(format!(
                "the button {label} raises {event}: a popup's events are {base}the package's (`{own}:…`)"
            ));
        }
    }
    Ok(())
}

impl Known {
    fn actions_of(&self, acts: &[Act], chart: &Chart, ns: &[&str], what: &str) -> Result<(), String> {
        acts.iter().try_for_each(|a| self.action(a, chart, ns, what))
    }

    pub fn patch(&self, p: &Patch, new: &Chart, ns: &[&str]) -> Result<(), String> {
        for top in p.added_states() {
            let &t = new.by_name.get(top).ok_or(format!("the added state {top} is missing"))?;
            for (i, s) in new.states.iter().enumerate().filter(|(i, _)| new.within(*i, t)) {
                let what = format!("the state {}", s.name);
                self.actions_of(&s.on_enter, new, ns, &what)?;
                self.actions_of(&s.on_exit, new, ns, &what)?;
                for tr in &s.transitions {
                    self.actions_of(&tr.actions, new, ns, &format!("{what}'s transition {}", tr.event))?;
                }
                if !new.has_exit(i, t) {
                    return Err(format!(
                        "{what} has no way back: no transition of it (or of the states above it up to \
                                        {top}) leads out of {top}"
                    ));
                }
            }
        }
        for (state, raw) in &p.transitions {
            let tr = super::nav::transition(raw, state)?;
            self.actions_of(&tr.actions, new, ns, &format!("the transition {} added to {state}", tr.event))?;
        }
        for (key, adds) in [("onEnter", &p.on_enter), ("onExit", &p.on_exit)] {
            for (state, acts) in adds {
                let acts = super::nav::actions(Some(acts), state)?;
                self.actions_of(&acts, new, ns, &format!("the {key} actions added to {state}"))?;
            }
        }
        for r in &p.replace {
            let what = format!("the transition {} of {}", r.event, r.state);
            let s = new.state(&r.state).ok_or(format!("{what}: no state"))?;
            let tr = s.transitions.iter().find(|t| t.event == r.event).ok_or(format!("{what}: none"))?;
            self.actions_of(&tr.actions, new, ns, &what)?;
            let i = new.by_name[&r.state];
            if !new.way_out(i) {
                return Err(format!("{what} replaced leaves {} without a way out", r.state));
            }
        }
        if let Some(c) = new.invoke_cycle() {
            return Err(format!("a cycle of internal events (`invoke`): {}", c.join(" → ")));
        }
        super::signin::chart(new)
    }

    pub fn whole_chart(&self, new: &Chart, before: &Chart) -> Result<(), String> {
        for (i, s) in new.states.iter().enumerate() {
            let what = format!("the state {}", s.name);
            self.actions_of(&s.on_enter, new, &[], &what)?;
            self.actions_of(&s.on_exit, new, &[], &what)?;
            for tr in &s.transitions {
                self.actions_of(&tr.actions, new, &[], &format!("{what}'s transition {}", tr.event))?;
            }
            let needs = match before.by_name.get(&s.name) {
                Some(&d) => before.way_out(d),
                None => s.parent.is_some(),
            };
            if needs && !new.way_out(i) {
                return Err(format!("{what} has no way out"));
            }
        }
        if let Some(c) = new.invoke_cycle() {
            return Err(format!("a cycle of internal events (`invoke`): {}", c.join(" → ")));
        }
        super::signin::chart(new)
    }
}

pub fn own_events(chart: &Chart, ns: &str) -> BTreeSet<String> {
    chart.events().into_iter().filter(|e| super::owner(e) == Some(ns)).map(str::to_string).collect()
}
