use std::collections::BTreeMap;

use serde_json::Value as Json;

use super::caps;
use super::files::{list, members, name};
use super::nav::{STATE_MEMBERS, actions, transition};

#[derive(Clone, Debug, PartialEq)]
pub struct Replace {
    pub state: String,
    pub event: String,
    pub targets: Option<Vec<String>>,
    pub actions: Option<Json>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patch {
    pub states: Vec<(String, Json)>,
    pub transitions: Vec<(String, Json)>,
    pub on_enter: Vec<(String, Json)>,
    pub on_exit: Vec<(String, Json)>,
    pub replace: Vec<Replace>,
}

fn own(name: &str, ns: &[&str]) -> bool {
    super::owner(name).is_some_and(|o| ns.contains(&o))
}

fn reachable(name: &str, ns: &[&str], what: &str) -> Result<(), String> {
    super::reachable(name, ns, what)
}

fn state_names(j: &Json, ns: &[&str]) -> Result<(), String> {
    let mut todo = vec![(j, 1usize)];
    while let Some((s, depth)) = todo.pop() {
        if depth > caps::STATE_DEPTH {
            return Err(format!("an added state nests deeper than {}", caps::STATE_DEPTH));
        }
        let m = members(s, "an added state", &STATE_MEMBERS)?;
        let n = name(m, "name", "an added state")?;
        if !own(n, ns) {
            return Err(format!("the added state {n}: a package's states are named `{}:<name>`", ns.join(":…` or `")));
        }
        for t in list(m, "transitions", n, caps::TRANSITIONS)? {
            let tr = transition(t, &format!("the state {n}'s transition"))?;
            reachable(&tr.event, ns, &format!("the state {n}'s transition"))?;
            for target in &tr.targets {
                reachable(target, ns, &format!("the state {n}'s transition {}", tr.event))?;
            }
        }
        for c in list(m, "states", n, caps::CHILDREN)? {
            todo.push((c, depth + 1));
        }
    }
    Ok(())
}

pub fn parse(root: &Json, ns: &[&str]) -> Result<Patch, String> {
    let what = "the nav fragment";
    let m = members(root, what, &["format", "states", "transitions", "onEnter", "onExit", "replace"])?;
    if m.get("format").and_then(Json::as_u64) != Some(1) {
        return Err(format!("{what}: `format` must be 1"));
    }
    let mut p = Patch::default();
    for s in list(m, "states", what, caps::PATCH_CHANGES)? {
        let sm = members(s, "an added state", &["parent", "state"])?;
        let parent = name(sm, "parent", "an added state")?;
        reachable(parent, ns, "an added state's parent")?;
        let state = sm.get("state").filter(|v| v.is_object()).ok_or("an added state: `state` must be an object")?;
        state_names(state, ns)?;
        p.states.push((parent.to_string(), state.clone()));
    }
    for t in list(m, "transitions", what, caps::PATCH_CHANGES)? {
        let tm = members(t, "an added transition", &["state", "transition"])?;
        let state = name(tm, "state", "an added transition")?;
        reachable(state, ns, "an added transition's state")?;
        let raw = tm.get("transition").ok_or("an added transition: `transition` is missing")?;
        let tr = transition(raw, &format!("the transition added to {state}"))?;
        reachable(&tr.event, ns, &format!("the transition added to {state}"))?;
        if !own(state, ns) && !own(&tr.event, ns) {
            return Err(format!(
                "the transition added to {state}: on another's state a package adds transitions on its own events \
                 (`{}:<event>`), not on {}",
                ns.join(":…` or `"),
                tr.event
            ));
        }
        for target in &tr.targets {
            reachable(target, ns, &format!("the transition {} added to {state}", tr.event))?;
        }
        p.transitions.push((state.to_string(), raw.clone()));
    }
    for (key, out) in [("onEnter", &mut p.on_enter), ("onExit", &mut p.on_exit)] {
        for a in list(m, key, what, caps::PATCH_CHANGES)? {
            let am = members(a, &format!("an {key} addition"), &["state", "actions"])?;
            let state = name(am, "state", key)?;
            reachable(state, ns, &format!("an {key} addition's state"))?;
            let acts = am.get("actions").ok_or(format!("an {key} addition: `actions` is missing"))?;
            actions(Some(acts), &format!("the {key} actions added to {state}"))?;
            out.push((state.to_string(), acts.clone()));
        }
    }
    for r in list(m, "replace", what, caps::PATCH_CHANGES)? {
        let rm = members(r, "a replaced transition", &["state", "event", "targets", "actions"])?;
        let state = name(rm, "state", "a replaced transition")?.to_string();
        let event = name(rm, "event", "a replaced transition")?.to_string();
        if super::owner(&state).is_some() {
            return Err(format!("a replaced transition on {state}: only the disc's and the port's states are changed"));
        }
        let targets = rm
            .get("targets")
            .map(|t| -> Result<Vec<String>, String> {
                let tr = transition(&serde_json::json!({"event": event, "targets": t}), "a replaced transition")?;
                tr.targets.iter().try_for_each(|x| reachable(x, ns, "a replaced transition's target"))?;
                Ok(tr.targets)
            })
            .transpose()?;
        let acts = rm.get("actions").cloned();
        if let Some(a) = &acts {
            actions(Some(a), &format!("the actions replacing {state}'s {event}"))?;
        }
        if targets.is_none() && acts.is_none() {
            return Err(format!("the replaced transition {state} {event}: neither `targets` nor `actions`"));
        }
        p.replace.push(Replace { state, event, targets, actions: acts });
    }
    let n = p.states.len() + p.transitions.len() + p.on_enter.len() + p.on_exit.len() + p.replace.len();
    if n > caps::PATCH_CHANGES {
        return Err(format!("{what}: {n} changes (at most {})", caps::PATCH_CHANGES));
    }
    Ok(p)
}

pub fn port(root: &Json) -> Result<Patch, String> {
    let what = "the port's nav overlay";
    let m = members(root, what, &["format", "states", "transitions"])?;
    if m.get("format").and_then(Json::as_u64) != Some(1) {
        return Err(format!("{what}: `format` must be 1"));
    }
    let mut p = Patch::default();
    for s in list(m, "states", what, caps::PORT_OVERLAY_ADDITIONS)? {
        let sm = members(s, "an added state", &["parent", "state"])?;
        let parent = name(sm, "parent", "an added state")?;
        let state = sm.get("state").filter(|v| v.is_object()).ok_or("an added state: `state` must be an object")?;
        name(state.as_object().ok_or("an added state: `state` must be an object")?, "name", "an added state")?;
        p.states.push((parent.to_string(), state.clone()));
    }
    for t in list(m, "transitions", what, caps::PORT_OVERLAY_ADDITIONS)? {
        let tm = members(t, "an added transition", &["state", "transition"])?;
        let state = name(tm, "state", "an added transition")?;
        let raw = tm.get("transition").ok_or("an added transition: `transition` is missing")?;
        transition(raw, &format!("the transition added to {state}"))?;
        p.transitions.push((state.to_string(), raw.clone()));
    }
    if p.states.len() + p.transitions.len() > caps::PORT_OVERLAY_ADDITIONS {
        return Err(format!("{what}: more than {} additions", caps::PORT_OVERLAY_ADDITIONS));
    }
    Ok(p)
}

pub fn find_mut<'a>(root: &'a mut Json, name: &str) -> Option<&'a mut Json> {
    let mut todo = vec![root];
    while let Some(s) = todo.pop() {
        if s.get("name").and_then(Json::as_str) == Some(name) {
            return Some(s);
        }
        if let Some(kids) = s.get_mut("states").and_then(Json::as_array_mut) {
            todo.extend(kids.iter_mut());
        }
    }
    None
}

fn array_of<'a>(state: &'a mut Json, key: &str) -> Result<&'a mut Vec<Json>, String> {
    let obj = state.as_object_mut().ok_or("a state is not an object")?;
    obj.entry(key).or_insert_with(|| Json::Array(Vec::new())).as_array_mut().ok_or(format!("`{key}` is not an array"))
}

pub type Replaced = BTreeMap<(String, String), String>;

impl Patch {
    pub fn apply(&self, chart: &Json, source: &str, replaced: &mut Replaced) -> Result<Json, String> {
        let mut c = chart.clone();
        for (parent, state) in &self.states {
            let n = state.get("name").and_then(Json::as_str).unwrap_or_default();
            if find_mut(&mut c, n).is_some() {
                return Err(format!("the state {n} exists already"));
            }
            let p = find_mut(&mut c, parent).ok_or(format!("the added state {n}'s parent {parent} is no state"))?;
            array_of(p, "states")?.push(state.clone());
        }
        for (state, t) in &self.transitions {
            let event = t.get("event").and_then(Json::as_str).unwrap_or_default();
            let s = find_mut(&mut c, state).ok_or(format!("a transition added to {state}, which is no state"))?;
            let list = array_of(s, "transitions")?;
            if list.iter().any(|x| x.get("event").and_then(Json::as_str) == Some(event)) {
                return Err(format!("{state} has a transition on {event} already"));
            }
            list.push(t.clone());
        }
        for (key, adds) in [("onEnter", &self.on_enter), ("onExit", &self.on_exit)] {
            for (state, acts) in adds {
                let s = find_mut(&mut c, state).ok_or(format!("{key} actions added to {state}, which is no state"))?;
                let list = array_of(s, key)?;
                list.extend(acts.as_array().into_iter().flatten().cloned());
                if list.len() > caps::ACTIONS {
                    return Err(format!("{state}'s {key}: more than {} actions", caps::ACTIONS));
                }
            }
        }
        let mut mine = Vec::new();
        for r in &self.replace {
            let key = (r.state.clone(), r.event.clone());
            if let Some(by) = replaced.get(&key) {
                return Err(format!("{} {}: replaced by {by} already", r.state, r.event));
            }
            if mine.contains(&key) {
                return Err(format!("{} {}: replaced twice", r.state, r.event));
            }
            let s =
                find_mut(&mut c, &r.state).ok_or(format!("a replaced transition on {}, which is no state", r.state))?;
            let t = array_of(s, "transitions")?
                .iter_mut()
                .find(|t| t.get("event").and_then(Json::as_str) == Some(r.event.as_str()))
                .ok_or(format!("{} has no transition on {}", r.state, r.event))?;
            let obj = t.as_object_mut().ok_or("a transition is not an object")?;
            if let Some(targets) = &r.targets {
                obj.insert("targets".into(), Json::from(targets.clone()));
            }
            if let Some(a) = &r.actions {
                obj.insert("actions".into(), a.clone());
            }
            mine.push(key);
        }
        for key in mine {
            replaced.insert(key, source.to_string());
        }
        Ok(c)
    }

    pub fn added_states(&self) -> impl Iterator<Item = &str> {
        self.states.iter().filter_map(|(_, s)| s.get("name").and_then(Json::as_str))
    }
}
