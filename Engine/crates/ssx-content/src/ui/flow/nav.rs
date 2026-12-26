use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value as Json};

use super::caps;
use super::files::{list, members, name};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Act {
    pub name: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tr {
    pub event: String,
    pub targets: Vec<String>,
    pub actions: Vec<Act>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct St {
    pub name: String,
    pub parallel: bool,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub initial: Vec<String>,
    pub on_enter: Vec<Act>,
    pub on_exit: Vec<Act>,
    pub transitions: Vec<Tr>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    pub states: Vec<St>,
    pub by_name: HashMap<String, usize>,
}

pub fn actions(v: Option<&Json>, what: &str) -> Result<Vec<Act>, String> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let a = v.as_array().ok_or_else(|| format!("{what}: an action list is not an array"))?;
    if a.len() > caps::ACTIONS {
        return Err(format!("{what}: {} actions (at most {})", a.len(), caps::ACTIONS));
    }
    let mut out = Vec::new();
    for x in a {
        let x = x.as_array().filter(|x| !x.is_empty());
        let x = x.ok_or_else(|| format!("{what}: an action is not [name] or [name, [arguments]]"))?;
        let nm = x[0].as_str().filter(|n| super::is_name(n)).ok_or_else(|| format!("{what}: an action's name"))?;
        let mut args = Vec::new();
        if let Some(a) = x.get(1) {
            let a = a.as_array().ok_or_else(|| format!("{what}: {nm}'s arguments are not an array"))?;
            if a.len() > caps::ARGS {
                return Err(format!("{what}: {nm} has {} arguments (at most {})", a.len(), caps::ARGS));
            }
            for s in a {
                args.push(s.as_str().ok_or_else(|| format!("{what}: {nm}'s arguments must be strings"))?.to_string());
            }
        }
        out.push(Act { name: nm.to_string(), args });
    }
    Ok(out)
}

fn names(v: Option<&Json>, what: &str) -> Result<Vec<String>, String> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let a = v.as_array().ok_or_else(|| format!("{what}: not an array"))?;
    if a.len() > caps::TARGETS {
        return Err(format!("{what}: {} targets (at most {})", a.len(), caps::TARGETS));
    }
    a.iter()
        .map(|t| t.as_str().filter(|t| super::is_name(t)).map(str::to_string).ok_or(format!("{what}: not a name")))
        .collect()
}

pub const STATE_MEMBERS: [&str; 7] = ["name", "type", "states", "initial", "onEnter", "onExit", "transitions"];
pub const TRANSITION_MEMBERS: [&str; 3] = ["event", "targets", "actions"];

pub fn transition(t: &Json, what: &str) -> Result<Tr, String> {
    if t.get("cond").is_some() {
        return Err(format!("{what}: a `cond` is Lua code; the port runs none of a package's in the nav"));
    }
    let m = members(t, what, &TRANSITION_MEMBERS)?;
    Ok(Tr {
        event: name(m, "event", what)?.to_string(),
        targets: names(m.get("targets"), &format!("{what}'s targets"))?,
        actions: actions(m.get("actions"), what)?,
    })
}

impl Chart {
    pub fn read(root: &Json) -> Result<Chart, String> {
        let mut c = Chart::default();
        let mut raw: Vec<&Map<String, Json>> = Vec::new();
        let mut todo: Vec<(&Json, Option<usize>, usize)> = vec![(root, None, 1)];
        while let Some((j, parent, depth)) = todo.pop() {
            let m = members(j, "a state", &STATE_MEMBERS)?;
            let nm = name(m, "name", "a state")?.to_string();
            let what = format!("the state {nm}");
            if depth > caps::STATE_DEPTH {
                return Err(format!("{what}: states nested deeper than {}", caps::STATE_DEPTH));
            }
            let parallel = match m.get("type").map(|t| t.as_str()) {
                None | Some(Some("state")) => false,
                Some(Some("parallel")) => true,
                Some(Some("external")) => {
                    return Err(format!("{what}: an external state loads another file (`nav:loader`); not read"));
                }
                Some(_) => return Err(format!("{what}: `type` must be state or parallel")),
            };
            if c.by_name.insert(nm.clone(), c.states.len()).is_some() {
                return Err(format!("two states named {nm}"));
            }
            if c.states.len() >= caps::STATES {
                return Err(format!("more than {} states", caps::STATES));
            }
            let id = c.states.len();
            c.states.push(St {
                name: nm,
                parallel,
                parent,
                children: Vec::new(),
                initial: Vec::new(),
                on_enter: actions(m.get("onEnter"), &what)?,
                on_exit: actions(m.get("onExit"), &what)?,
                transitions: Vec::new(),
            });
            raw.push(m);
            if let Some(p) = parent {
                c.states[p].children.push(id);
            }
            let kids = list(m, "states", &what, caps::CHILDREN)?;
            for k in kids.iter().rev() {
                todo.push((k, Some(id), depth + 1));
            }
        }
        for (i, m) in raw.iter().enumerate() {
            let what = format!("the state {}", c.states[i].name);
            if let Some(init) = m.get("initial") {
                if c.states[i].parallel {
                    return Err(format!("{what}: a parallel state has no initial"));
                }
                let im = members(init, &format!("{what}'s initial"), &["targets"])?;
                let Some(list) = im.get("targets") else {
                    return Err(format!("{what}: its initial has no targets"));
                };
                let targets = names(Some(list), &format!("{what}'s initial"))?;
                if targets.is_empty() {
                    return Err(format!("{what}: its initial's targets are empty"));
                }
                for t in &targets {
                    if !c.by_name.get(t).is_some_and(|k| c.states[*k].parent == Some(i)) {
                        return Err(format!("{what}: its initial target {t} is not a child of its"));
                    }
                }
                c.states[i].initial = targets;
            }
            let ts = list(m, "transitions", &what, caps::TRANSITIONS)?;
            for t in ts {
                let tr = transition(t, &format!("{what}'s transition"))?;
                for target in &tr.targets {
                    let Some(&k) = c.by_name.get(target) else {
                        return Err(format!("{what}: a transition on {} to {target}, which is no state", tr.event));
                    };
                    if c.across_regions(i, k) {
                        return Err(format!(
                            "{what}: {} goes to {target} in another region of a parallel state",
                            tr.event
                        ));
                    }
                }
                c.states[i].transitions.push(tr);
            }
        }
        Ok(c)
    }
}

impl Chart {
    pub fn ancestors(&self, s: usize) -> Vec<usize> {
        let mut out = vec![s];
        let mut cur = self.states.get(s).and_then(|st| st.parent);
        while let Some(p) = cur.filter(|&p| p < self.states.len() && out.len() < self.states.len()) {
            out.push(p);
            cur = self.states[p].parent;
        }
        out
    }

    pub fn within(&self, a: usize, b: usize) -> bool {
        self.ancestors(a).contains(&b)
    }

    fn across_regions(&self, s: usize, t: usize) -> bool {
        let up = self.ancestors(t);
        let common = self.ancestors(s).into_iter().find(|a| up.contains(a));
        common.is_some_and(|c| self.states[c].parallel && c != s && c != t)
    }

    pub fn state(&self, name: &str) -> Option<&St> {
        self.by_name.get(name).map(|&i| &self.states[i])
    }

    pub fn events(&self) -> BTreeSet<&str> {
        self.states.iter().flat_map(|s| s.transitions.iter().map(|t| t.event.as_str())).collect()
    }

    pub fn all_actions(&self) -> impl Iterator<Item = &Act> {
        self.states.iter().flat_map(|s| {
            s.on_enter.iter().chain(&s.on_exit).chain(s.transitions.iter().flat_map(|t| t.actions.iter()))
        })
    }

    pub fn has_exit(&self, s: usize, top: usize) -> bool {
        let chain = self.ancestors(s);
        let upto = chain.iter().position(|&a| a == top).map_or(chain.len(), |p| p + 1);
        chain[..upto].iter().any(|&a| {
            self.states[a]
                .transitions
                .iter()
                .any(|t| t.targets.iter().any(|n| self.by_name.get(n).is_some_and(|&k| !self.within(k, top))))
        })
    }

    pub fn way_out(&self, s: usize) -> bool {
        self.ancestors(s).iter().any(|&a| {
            self.states[a]
                .transitions
                .iter()
                .any(|t| t.targets.iter().any(|n| self.by_name.get(n).is_some_and(|&k| !self.within(k, s))))
        })
    }

    fn least_common_ancestor(&self, s: usize, targets: &[usize]) -> Option<usize> {
        let ups: Vec<Vec<usize>> = targets.iter().map(|&t| self.ancestors(t)).collect();
        self.ancestors(s).into_iter().skip(1).find(|a| ups.iter().all(|up| up[1..].contains(a)))
    }

    fn exited(&self, s: usize, lca: Option<usize>) -> Vec<usize> {
        let n = self.states.len();
        let up = self.ancestors(s);
        let mut on_path = vec![false; n];
        for &a in &up {
            on_path[a] = true;
        }
        let mut todo: Vec<(usize, bool)> = match lca {
            Some(l) => {
                let whole = self.states[l].parallel;
                let kids = self.states[l].children.iter().copied().filter(|&c| c < n);
                kids.filter(|&c| on_path[c] || whole).map(|c| (c, !on_path[c])).collect()
            }
            None => up.last().map(|&r| (r, false)).into_iter().collect(),
        };
        let (mut seen, mut out) = (vec![false; n], Vec::new());
        while let Some((x, whole)) = todo.pop() {
            if std::mem::replace(&mut seen[x], true) {
                continue;
            }
            out.push(x);
            let st = &self.states[x];
            let all = whole || x == s;
            for &c in st.children.iter().filter(|&&c| c < n) {
                if all || st.parallel || on_path[c] {
                    todo.push((c, all || !on_path[c]));
                }
            }
        }
        out
    }

    fn entered(&self, lca: Option<usize>, targets: &[usize]) -> Vec<bool> {
        let n = self.states.len();
        let (mut enter, mut below, mut seen) = (vec![false; n], vec![false; n], vec![false; n]);
        for &t in targets {
            seen.fill(false);
            self.enter_by_default(t, &mut enter, &mut below, &mut seen);
            for a in self.ancestors(t).into_iter().skip(1).take_while(|&a| Some(a) != lca) {
                self.mark_entered(a, &mut enter, &mut below);
                if self.states[a].parallel {
                    for &c in &self.states[a].children {
                        if c < n && !below[c] {
                            self.enter_by_default(c, &mut enter, &mut below, &mut seen);
                        }
                    }
                }
            }
        }
        enter
    }

    fn enter_by_default(&self, s: usize, enter: &mut [bool], below: &mut [bool], seen: &mut [bool]) {
        let mut todo = vec![s];
        while let Some(x) = todo.pop() {
            if x >= seen.len() || std::mem::replace(&mut seen[x], true) {
                continue;
            }
            self.mark_entered(x, enter, below);
            let st = &self.states[x];
            if st.parallel {
                todo.extend(st.children.iter().rev());
            } else if st.initial.is_empty() {
                todo.extend(st.children.first());
            } else {
                todo.extend(st.initial.iter().rev().filter_map(|t| self.by_name.get(t).copied()));
            }
        }
    }

    fn mark_entered(&self, x: usize, enter: &mut [bool], below: &mut [bool]) {
        enter[x] = true;
        let mut cur = Some(x);
        for _ in 0..below.len() {
            match cur {
                Some(a) if a < below.len() && !below[a] => {
                    below[a] = true;
                    cur = self.states[a].parent;
                }
                _ => break,
            }
        }
    }

    pub fn invokes(&self) -> BTreeMap<&str, BTreeSet<&str>> {
        let events = self.events();
        let raised = |acts: &'_ [Act]| -> Vec<&str> {
            let invoked = acts.iter().filter(|a| a.name == "invoke").filter_map(|a| a.args.first());
            invoked.filter_map(|r| events.get(r.as_str()).copied()).collect()
        };
        let on_enter: Vec<Vec<&str>> = self.states.iter().map(|s| raised(&s.on_enter)).collect();
        let on_exit: Vec<Vec<&str>> = self.states.iter().map(|s| raised(&s.on_exit)).collect();
        let mut g: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (i, s) in self.states.iter().enumerate() {
            for t in &s.transitions {
                let mut edges = raised(&t.actions);
                let targets: Vec<usize> = t
                    .targets
                    .iter()
                    .filter_map(|n| self.by_name.get(n).copied())
                    .filter(|&k| k < self.states.len())
                    .collect();
                if !targets.is_empty() {
                    let lca = self.least_common_ancestor(i, &targets);
                    for x in self.exited(i, lca) {
                        edges.extend(&on_exit[x]);
                    }
                    for (x, _) in self.entered(lca, &targets).iter().enumerate().filter(|(_, e)| **e) {
                        edges.extend(&on_enter[x]);
                    }
                }
                g.entry(t.event.as_str()).or_default().extend(edges);
            }
        }
        g
    }

    pub fn invoke_cycle(&self) -> Option<Vec<String>> {
        let g = self.invokes();
        let mut colour: BTreeMap<&str, u8> = BTreeMap::new();
        for &start in g.keys() {
            if colour.get(start).copied().unwrap_or(0) != 0 {
                continue;
            }
            let mut path: Vec<(&str, Vec<&str>)> = vec![(start, g[start].iter().copied().collect())];
            colour.insert(start, 1);
            while let Some((node, next)) = path.last_mut() {
                let node = *node;
                match next.pop() {
                    Some(n) => match colour.get(n).copied().unwrap_or(0) {
                        1 => {
                            let from = path.iter().position(|(x, _)| *x == n).unwrap_or(0);
                            let mut cycle: Vec<String> = path[from..].iter().map(|(x, _)| x.to_string()).collect();
                            cycle.push(n.to_string());
                            return Some(cycle);
                        }
                        0 => {
                            colour.insert(n, 1);
                            path.push((n, g.get(n).map(|s| s.iter().copied().collect()).unwrap_or_default()));
                        }
                        _ => {}
                    },
                    None => {
                        colour.insert(node, 2);
                        path.pop();
                    }
                }
            }
        }
        None
    }
}
