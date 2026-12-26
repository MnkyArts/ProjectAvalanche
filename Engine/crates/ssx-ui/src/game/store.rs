use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Context, Result};
use serde_json::Value as Json;
use ssx_physics::executable::Executable;

use crate::fs::FileSource;

mod registered;

#[derive(Clone, Debug, Default)]
pub struct ViewModel {
    pub name: String,
    pub view: String,
    pub providers: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DataDefinition {
    pub actions: Vec<(String, String)>,
    pub data: Vec<(String, String, String)>,
    pub bindings: Vec<(String, String)>,
    pub data_actions: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct Registrant {
    pub view_model: String,
    pub named: Vec<String>,
    pub constructed: Vec<String>,
    entry: Entry,
}

#[derive(Clone, Debug, Default)]
struct Entry {
    data: HashMap<String, String>,
    views: BTreeMap<String, String>,
    actions: HashMap<String, String>,
    data_actions: HashMap<(String, String), String>,
    bindings: HashMap<String, String>,
}

impl Entry {
    fn fill(&mut self, d: &DataDefinition) {
        for (view, action) in &d.actions {
            self.actions.insert(view.clone(), action.clone());
        }
        for (view, dp, _) in &d.data {
            self.data.insert(view.clone(), dp.clone());
            self.views.insert(dp.clone(), view.clone());
        }
        for (data, view, action) in &d.data_actions {
            if let Some((_, dp, _)) = d.data.iter().find(|(v, _, _)| v == data) {
                self.data_actions.insert((dp.clone(), view.clone()), action.clone());
            }
        }
        for (view, binding) in &d.bindings {
            self.bindings.insert(view.clone(), binding.clone());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscription {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subscriber {
    pub path: String,
    pub name: String,
    pub dp: String,
    pub provider: String,
    pub served: bool,
    pub worded: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DataStore {
    pub view_models: BTreeMap<String, ViewModel>,
    pub definitions: BTreeMap<String, DataDefinition>,
    pub active: Vec<String>,
    pub loaded_view_models: Vec<String>,
    pub registrants: Vec<Registrant>,
    pub executable: Executable,
    pub subscriptions: Vec<Subscription>,
    pub subscribers: Vec<Subscriber>,
    pub lenient: Vec<String>,
    pub unresolved: BTreeMap<String, u32>,
}

const VM_DIR: &str = "data/common/fe/viewmodels/";

impl DataStore {
    pub fn load(files: &dyn FileSource, vm_paths: &[String], dd_paths: &[String]) -> Result<Self> {
        let mut s = DataStore::default();
        for p in vm_paths {
            let j = s.read_json(files, p)?;
            let name = p.rsplit('/').next().unwrap_or(p).trim_end_matches(".vm").to_string();
            s.view_models.insert(name.clone(), view_model(&name, &j));
        }
        for p in dd_paths {
            let j = s.read_json(files, p)?;
            let name = p.rsplit('/').next().unwrap_or(p).trim_end_matches(".dd").to_string();
            s.definitions.insert(name, definition(&j));
        }
        Ok(s)
    }

    pub fn add_view_model(&mut self, name: &str, text: &str) -> Result<()> {
        if self.view_models.contains_key(name) {
            anyhow::bail!("the view model {name} exists on the disc");
        }
        let j: Json = serde_json::from_str(text).with_context(|| format!("parsing {name}.vm"))?;
        self.view_models.insert(name.to_string(), view_model(name, &j));
        Ok(())
    }

    pub fn add_definition(&mut self, name: &str, text: &str) -> Result<()> {
        if self.definitions.contains_key(name) {
            anyhow::bail!("the data definition {name} exists on the disc");
        }
        let j: Json = serde_json::from_str(text).with_context(|| format!("parsing {name}.dd"))?;
        self.definitions.insert(name.to_string(), definition(&j));
        Ok(())
    }

    pub fn extend_view_model(&mut self, view_model: &str, provider: &str) -> Result<()> {
        if !self.definitions.contains_key(provider) {
            anyhow::bail!("the provider {provider} has no data definition");
        }
        let vm = self.view_models.get_mut(view_model).with_context(|| format!("no view model {view_model}"))?;
        if vm.providers.iter().any(|p| p == provider) {
            anyhow::bail!("the view model {view_model} names {provider} already");
        }
        vm.providers.push(provider.to_string());
        Ok(())
    }

    pub fn load_files(files: &dyn FileSource) -> Result<Self> {
        let vms = files.list(VM_DIR, "vm");
        let dds = files.list(&format!("{VM_DIR}datadefinitions/"), "dd");
        Self::load(files, &vms, &dds)
    }

    fn read_json(&mut self, files: &dyn FileSource, path: &str) -> Result<Json> {
        let data = files.read(path).with_context(|| format!("{path} not found"))?;
        let (j, stopped) = read_disc(path, &data)?;
        if let Some(why) = stopped {
            self.lenient.push(format!("{path}: {why}"));
        }
        Ok(j)
    }

    pub fn put_view_model(&mut self, name: &str, vm: &ssx_content::ui::flow::files::ViewModel) {
        let v = ViewModel { name: name.to_string(), view: vm.view.clone(), providers: vm.providers.clone() };
        self.view_models.insert(name.to_string(), v);
    }

    pub fn put_definition(&mut self, provider: &str, d: &ssx_content::ui::flow::files::Definition) {
        let def = DataDefinition {
            actions: d.actions.iter().map(|a| (a.view.clone(), a.action.clone())).collect(),
            data: d.data.iter().map(|x| (x.view.clone(), x.dp.clone(), x.kind.clone())).collect(),
            bindings: d.bindings.clone(),
            data_actions: d
                .data
                .iter()
                .flat_map(|x| x.actions.iter().map(|a| (x.view.clone(), a.view.clone(), a.action.clone())))
                .collect(),
        };
        self.definitions.insert(provider.to_string(), def);
    }

    pub fn constructs(&self, view_model: &str) -> Vec<String> {
        if self.loaded_view_models.iter().any(|v| v == view_model) {
            return Vec::new();
        }
        let Some(vm) = self.view_models.get(view_model) else { return Vec::new() };
        let mut out: Vec<String> = Vec::new();
        for p in &vm.providers {
            if !self.active.contains(p) && !out.contains(p) {
                out.push(p.clone());
            }
        }
        out
    }

    pub fn activate(&mut self, view_model: &str) -> Option<&ViewModel> {
        if !self.loaded_view_models.iter().any(|v| v == view_model) {
            let named = self.view_models.get(view_model)?.providers.clone();
            let constructed = self.constructs(view_model);
            self.loaded_view_models.push(view_model.to_string());
            if !named.is_empty() {
                // PORT(choice): one load's `.dd` files fill its entry, and its providers are constructed, in the
                // `.vm`'s order, as the port reads the files at once. The console requests them all (0x825A1F00 → the
                // loader's 0x825A2D88 → 0x82E9C9E0); its loader thread takes the requests by priority and disc position
                // (the heap 0x82E9FA58, its compare 0x82E9C070, the position from 0x8314CBF8), and each poll
                // (0x825A2E78) fills and constructs the finished ones in request order (0x825A27E8 → 0x825A1A88), so
                // files that finish in different polls go in the order they finish. No disc view model names two
                // providers that map one name differently (`raceresults` and `tutorial` map `LevelUp` alike, `hud` and
                // `eventtimer` their timer bindings).
                let mut entry = Entry::default();
                for p in &named {
                    if let Some(d) = self.definitions.get(p) {
                        entry.fill(d);
                    }
                }
                self.active.extend(constructed.iter().cloned());
                self.registrants.push(Registrant { view_model: view_model.to_string(), named, constructed, entry });
                self.reach();
            }
        }
        self.view_models.get(view_model)
    }

    pub fn deactivate(&mut self, view_model: &str) -> Vec<String> {
        let Some(at) = self.loaded_view_models.iter().position(|v| v == view_model) else { return Vec::new() };
        self.loaded_view_models.remove(at);
        let Some(at) = self.registrants.iter().position(|r| r.view_model == view_model) else { return Vec::new() };
        let gone = self.registrants.remove(at);
        let mut released: Vec<String> = Vec::new();
        for p in gone.named {
            if !released.contains(&p) && !self.registrants.iter().any(|r| r.named.contains(&p)) {
                released.push(p);
            }
        }
        self.active.retain(|p| !released.contains(p));
        self.reach();
        released
    }

    #[cfg(test)]
    pub(crate) fn load_for_tests(&mut self, view_model: &str, providers: &[&str]) {
        let providers = providers.iter().map(|p| p.to_string()).collect();
        let vm = ViewModel { name: view_model.to_string(), view: view_model.to_string(), providers };
        self.view_models.insert(view_model.to_string(), vm);
        self.activate(view_model);
    }

    fn entry_find<'a, T>(&'a self, find: impl Fn(&'a Entry) -> Option<T>) -> Option<T> {
        self.registrants.iter().find_map(|r| find(&r.entry))
    }

    fn registrant_find(&self, registers: impl Fn(&str) -> bool) -> Option<String> {
        self.registrants.iter().rev().find_map(|r| r.constructed.iter().rev().find(|p| registers(p)).cloned())
    }

    // PORT(choice): a provider of the port's front-end layer or of a package registers what its `.dd` declares (its
    // actions' names, its bindings, its data objects' actions); it has no constructor on the disc. The game's providers
    // register what their constructors register (`registered`), which is not their `.dd`.
    fn own_definition(&self, provider: &str) -> Option<&DataDefinition> {
        match registered::of(self.executable, provider) {
            Some(_) => None,
            None => self.definitions.get(provider),
        }
    }

    fn registers_action(&self, provider: &str, name: &str) -> bool {
        match registered::of(self.executable, provider) {
            Some(r) => r.actions.contains(&name),
            None => self.own_definition(provider).is_some_and(|d| d.actions.iter().any(|(_, a)| a == name)),
        }
    }

    fn registers_binding(&self, provider: &str, binding: &str) -> bool {
        match registered::of(self.executable, provider) {
            Some(r) => r.bindings.contains(&binding),
            None => self.own_definition(provider).is_some_and(|d| d.bindings.iter().any(|(_, b)| b == binding)),
        }
    }

    fn registers_data_action(&self, provider: &str, dp: &str, action: &str) -> bool {
        match registered::of(self.executable, provider) {
            Some(r) => r.data_actions.contains(&(dp, action)),
            None => self.own_definition(provider).is_some_and(|d| {
                d.data_actions.iter().any(|(data, _, a)| {
                    a == action && d.data.iter().find(|(v, _, _)| v == data).is_some_and(|(_, x, _)| x == dp)
                })
            }),
        }
    }

    pub fn binding(&mut self, name: &str) -> Option<(String, String)> {
        let found = self.binding_live(name);
        if found.is_none() {
            *self.unresolved.entry(format!("binding {name}")).or_default() += 1;
        }
        found
    }

    pub fn binding_live(&self, name: &str) -> Option<(String, String)> {
        let binding = self.entry_find(|e| e.bindings.get(name))?;
        let provider = self.registrant_find(|p| self.registers_binding(p, binding))?;
        Some((provider, binding.clone()))
    }

    pub fn binding_any(&self, name: &str) -> Option<String> {
        self.definitions.values().find_map(|d| d.bindings.iter().find(|(v, _)| v == name).map(|(_, b)| b.clone()))
    }

    pub fn subscribe(&mut self, path: &str, name: &str) -> bool {
        if !self.subscriptions.iter().any(|s| s.path == path && s.name == name) {
            self.subscriptions.push(Subscription { path: path.to_string(), name: name.to_string() });
        }
        self.reach();
        let dp = self
            .entry_find(|e| e.data.get(name))
            .cloned()
            .or_else(|| (name == super::fe::popup::DP_POPUP).then(|| name.to_string()));
        let Some(dp) = dp else {
            *self.unresolved.entry(format!("data {name}")).or_default() += 1;
            return false;
        };
        for s in self.subscribers.iter_mut().filter(|s| s.path == path && s.name == name && s.dp == dp) {
            s.served = false;
        }
        true
    }

    pub fn unsubscribe(&mut self, path: &str, name: &str) {
        self.subscriptions.retain(|s| !(s.path == path && s.name == name));
        self.reach();
    }

    pub fn retain_subscriptions(&mut self, keep: impl Fn(&str) -> bool) -> usize {
        let before = self.subscriptions.len();
        self.subscriptions.retain(|s| keep(&s.path));
        self.reach();
        before - self.subscriptions.len()
    }

    pub fn reach(&mut self) {
        let mut taken: HashSet<&str> = HashSet::new();
        let mut objects: HashMap<&str, Vec<&str>> = HashMap::new();
        for r in &self.registrants {
            for (dp, view) in &r.entry.views {
                if taken.insert(dp.as_str()) {
                    objects.entry(view.as_str()).or_default().push(dp.as_str());
                }
            }
        }
        let popup = super::fe::popup::DP_POPUP;
        let old = std::mem::take(&mut self.subscribers);
        let was: HashMap<(&str, &str, &str), (bool, bool)> =
            old.iter().map(|s| ((s.path.as_str(), s.name.as_str(), s.dp.as_str()), (s.served, s.worded))).collect();
        let mut next: Vec<Subscriber> = Vec::new();
        for sub in &self.subscriptions {
            let reached: Vec<(String, String)> = match objects.get(sub.name.as_str()) {
                Some(dps) => dps.iter().map(|dp| (dp.to_string(), self.holder(dp))).collect(),
                None if sub.name == popup => vec![(popup.to_string(), "popup".to_string())],
                None => Vec::new(),
            };
            for (dp, provider) in reached {
                let (served, worded) =
                    was.get(&(sub.path.as_str(), sub.name.as_str(), dp.as_str())).copied().unwrap_or((true, false));
                next.push(Subscriber { path: sub.path.clone(), name: sub.name.clone(), dp, provider, served, worded });
            }
        }
        self.subscribers = next;
    }

    fn holder(&self, dp: &str) -> String {
        let declares = |p: &&String| self.definitions.get(*p).is_some_and(|d| d.data.iter().any(|x| x.1 == dp));
        self.active.iter().rev().find(declares).cloned().unwrap_or_default()
    }

    pub fn action(&self, name: &str) -> Option<&str> {
        self.entry_find(|e| e.actions.get(name)).map(String::as_str)
    }

    pub fn data_action(&self, data: &str, action: &str) -> Option<(String, String, String)> {
        let dp = self.entry_find(|e| e.data.get(data))?;
        let act = self.entry_find(|e| e.data_actions.get(&(dp.clone(), action.to_string())))?;
        let provider = self.registrant_find(|p| self.registers_data_action(p, dp, act))?;
        Some((provider, dp.clone(), act.clone()))
    }

    pub fn action_provider(&self, name: &str) -> Option<(String, String)> {
        let action = self.action(name)?;
        self.game_action(action)
    }

    pub fn game_action(&self, name: &str) -> Option<(String, String)> {
        let provider = self.registrant_find(|p| self.registers_action(p, name))?;
        Some((provider, name.to_string()))
    }

    pub fn active_bindings(&self) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for r in &self.registrants {
            for view in r.entry.bindings.keys() {
                if !out.contains_key(view)
                    && let Some((_, binding)) = self.binding_live(view)
                {
                    out.insert(view.clone(), binding);
                }
            }
        }
        out
    }
}

fn view_model(name: &str, j: &Json) -> ViewModel {
    let view = j.get("view").and_then(Json::as_str).unwrap_or_default().to_string();
    let providers = j
        .get("dataproviders")
        .and_then(Json::as_array)
        .map(|a| a.iter().filter_map(Json::as_str).map(str::to_string).collect())
        .unwrap_or_default();
    ViewModel { name: name.to_string(), view, providers }
}

fn definition(j: &Json) -> DataDefinition {
    let list = |k: &str| j.get(k).and_then(Json::as_array).cloned().unwrap_or_default();
    let field = |o: &Json, k: &str| o.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    DataDefinition {
        actions: list("actions").iter().map(|o| (field(o, "viewname"), field(o, "actionname"))).collect(),
        data: list("data").iter().map(|o| (field(o, "viewname"), field(o, "dpname"), field(o, "type"))).collect(),
        bindings: list("databindings").iter().map(|o| (field(o, "viewname"), field(o, "bindingname"))).collect(),
        data_actions: list("data")
            .iter()
            .flat_map(|d| {
                let data = field(d, "viewname");
                d.get("actions")
                    .and_then(Json::as_array)
                    .into_iter()
                    .flatten()
                    .map(move |a| (data.clone(), field(a, "viewname"), field(a, "actionname")))
                    .collect::<Vec<_>>()
            })
            .collect(),
    }
}

pub(crate) fn read_disc(path: &str, bytes: &[u8]) -> Result<(Json, Option<String>)> {
    use ssx_content::ui::flow::{caps, json};
    let lim = match path.rsplit_once('.').map(|(_, e)| e) {
        Some("pop") => &caps::POPUP,
        Some("vm") => &caps::VIEW_MODEL,
        Some("dd") => &caps::DEFINITION,
        _ => &caps::NAV,
    };
    let p = json::read(bytes, lim, json::Read::Disc).map_err(|e| anyhow::anyhow!("parsing {path}: {e}"))?;
    Ok((p.root, p.stopped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_port_provider_extends_a_disc_view_model_once() {
        let mut s = DataStore::default();
        s.view_models.insert(
            "mainmenu".into(),
            view_model(
                "mainmenu",
                &serde_json::json!({"view": "mainmenu",
            "dataproviders": ["menuhub"]}),
            ),
        );
        assert!(s.extend_view_model("mainmenu", "avamainmenu").is_err(), "a provider without a definition");
        s.add_definition("avamainmenu", r#"{"actions": [{"viewname": "A_X", "actionname": "A_X"}], "data": []}"#)
            .unwrap();
        assert!(s.add_definition("avamainmenu", "{}").is_err(), "a definition's name is taken once");
        assert!(s.extend_view_model("nomenu", "avamainmenu").is_err());
        s.extend_view_model("mainmenu", "avamainmenu").unwrap();
        assert!(s.extend_view_model("mainmenu", "avamainmenu").is_err());
        assert!(s.extend_view_model("mainmenu", "menuhub").is_err());
        assert_eq!(
            s.activate("mainmenu").map(|v| v.providers.clone()),
            Some(vec!["menuhub".into(), "avamainmenu".into()])
        );
        assert_eq!(s.action_provider("A_X"), Some(("avamainmenu".into(), "A_X".into())));
    }

    #[test]
    fn a_provider_is_constructed_once_while_a_loaded_view_model_names_it() {
        let mut s = DataStore::default();
        for (name, providers) in [("hint", &["hint"][..]), ("equipment", &["equipment", "hint"][..])] {
            let j = serde_json::json!({"view": name, "dataproviders": providers});
            s.view_models.insert(name.into(), view_model(name, &j));
        }
        assert_eq!(s.constructs("equipment"), ["equipment", "hint"]);
        s.activate("equipment");
        assert!(s.constructs("hint").is_empty(), "the equipment's hint provider is the hint's");
        s.activate("hint");
        assert!(s.constructs("hint").is_empty(), "a loaded view model");
        s.deactivate("equipment");
        assert_eq!(s.active, ["hint"]);
        assert_eq!(s.constructs("equipment"), ["equipment"]);
        s.deactivate("hint");
        assert_eq!(s.constructs("hint"), ["hint"]);
        s.activate("hint");
        assert_eq!(s.constructs("equipment"), ["equipment"]);
    }

    #[test]
    fn the_newest_registrant_takes_a_binding_two_register() {
        let mut s = DataStore::default();
        for name in ["hud", "raceresults"] {
            let j = serde_json::json!({"view": name, "dataproviders": [name]});
            s.view_models.insert(name.into(), view_model(name, &j));
        }
        let shared = serde_json::json!({"viewname": "hud_leaderboard", "bindingname": "db_hud_leaderboard"});
        let frame = serde_json::json!({"viewname": "hud_frame", "bindingname": "db_hud_frame"});
        s.definitions.insert("hud".into(), definition(&serde_json::json!({"databindings": [shared, frame]})));
        s.definitions.insert("raceresults".into(), definition(&serde_json::json!({"databindings": [shared]})));
        let at = |s: &mut DataStore, name: &str| s.binding(name).map(|(p, b)| format!("{p}:{b}"));
        for (first, second) in [("hud", "raceresults"), ("raceresults", "hud")] {
            s.activate(first);
            assert_eq!(at(&mut s, "hud_leaderboard"), Some(format!("{first}:db_hud_leaderboard")));
            s.activate(second);
            assert_eq!(at(&mut s, "hud_leaderboard"), Some(format!("{second}:db_hud_leaderboard")), "{first} first");
            assert_eq!(s.active_bindings().get("hud_leaderboard").map(String::as_str), Some("db_hud_leaderboard"));
            assert_eq!(at(&mut s, "hud_frame").as_deref(), Some("hud:db_hud_frame"));
            assert_eq!(s.deactivate(second), [second]);
            assert_eq!(at(&mut s, "hud_leaderboard"), Some(format!("{first}:db_hud_leaderboard")), "{first} first");
            assert_eq!(s.deactivate(first), [first]);
            assert_eq!(at(&mut s, "hud_leaderboard"), None);
        }
        assert_eq!(s.unresolved.get("binding hud_leaderboard"), Some(&2));
        assert_eq!(s.binding_any("hud_leaderboard").as_deref(), Some("db_hud_leaderboard"));
    }

    fn disc_like(vms: &[(&str, &[&str])], dds: &[(&str, serde_json::Value)]) -> DataStore {
        let mut s = DataStore::default();
        for (name, providers) in vms {
            let j = serde_json::json!({"view": name, "dataproviders": providers});
            s.view_models.insert(name.to_string(), view_model(name, &j));
        }
        for (name, j) in dds {
            s.definitions.insert(name.to_string(), definition(j));
        }
        s
    }

    fn act(view: &str, action: &str) -> serde_json::Value {
        serde_json::json!({"viewname": view, "actionname": action})
    }

    #[test]
    fn a_binding_goes_to_the_provider_that_registered_it_not_the_one_whose_dd_maps_it() {
        let timer = serde_json::json!({"viewname": "hud_timer_title", "bindingname": "db_hud_timer_title"});
        let air = serde_json::json!({"viewname": "hud_trick_airindicator", "bindingname": "db_hud_trick_airindicator"});
        let mut s = disc_like(
            &[("hud_eventtimer", &["eventtimer"]), ("hud", &["hud"])],
            &[
                ("eventtimer", serde_json::json!({"databindings": [timer]})),
                ("hud", serde_json::json!({"databindings": [timer, air]})),
            ],
        );
        s.activate("hud");
        assert_eq!(s.binding_live("hud_timer_title"), None, "hud does not register it");
        s.activate("hud_eventtimer");
        s.deactivate("hud");
        s.activate("hud");
        assert_eq!(s.registrants.last().map(|r| r.view_model.as_str()), Some("hud"));
        assert_eq!(s.binding_live("hud_timer_title"), Some(("eventtimer".into(), "db_hud_timer_title".into())));
        assert_eq!(s.binding_live("hud_trick_airindicator"), None);
    }

    #[test]
    fn level_up_goes_to_the_tutorial_provider() {
        let level_up = serde_json::json!({"actions": [act("LevelUp", "A_GameLevelUp")]});
        let mut s = disc_like(
            &[("raceresults", &["raceresults", "tutorial"]), ("hud_tutorialhud_like", &["tutorial"])],
            &[("raceresults", level_up.clone()), ("tutorial", level_up)],
        );
        s.activate("raceresults");
        assert_eq!(s.registrants[0].constructed, ["raceresults", "tutorial"]);
        assert_eq!(s.action_provider("LevelUp"), Some(("tutorial".into(), "A_GameLevelUp".into())));
        s.deactivate("raceresults");
        s.activate("hud_tutorialhud_like");
        s.activate("raceresults");
        assert_eq!(s.registrants[1].constructed, ["raceresults"], "the tutorial provider is held");
        assert_eq!(s.action_provider("LevelUp"), Some(("tutorial".into(), "A_GameLevelUp".into())));
    }

    #[test]
    fn loaded_goes_to_the_equipment_provider_alone() {
        let loaded = serde_json::json!({"actions": [act("Loaded", "Loaded")]});
        let mut s = disc_like(
            &[("dimmer", &["dimmer"]), ("equipmentloading", &["equipmentloading"]), ("equipment", &["equipment"])],
            &[("dimmer", loaded.clone()), ("equipmentloading", loaded.clone()), ("equipment", loaded)],
        );
        s.activate("dimmer");
        s.activate("equipmentloading");
        assert_eq!(s.game_action("Loaded"), None);
        assert_eq!(s.action_provider("Loaded"), None, "a movie's `Loaded` alike");
        s.deactivate("equipmentloading");
        s.activate("equipment");
        assert_eq!(s.game_action("Loaded"), Some(("equipment".into(), "Loaded".into())));
    }

    #[test]
    fn change_gear_goes_to_the_nis_prompt_under_the_pause_menu() {
        let gear = serde_json::json!({"actions": [act("ChangeGear", "A_GameChangeGear")]});
        let mut s = disc_like(
            &[("hud_nisprompt", &["nisprompt"]), ("pausemenu", &["pausemenu"])],
            &[("nisprompt", gear.clone()), ("pausemenu", gear)],
        );
        for (first, second) in [("hud_nisprompt", "pausemenu"), ("pausemenu", "hud_nisprompt")] {
            s.activate(first);
            s.activate(second);
            assert_eq!(s.action_provider("ChangeGear"), Some(("nisprompt".into(), "A_GameChangeGear".into())));
            s.deactivate(second);
            s.deactivate(first);
        }
    }

    #[test]
    fn previous_screen_goes_to_the_newer_of_two_registrants() {
        let back = serde_json::json!({"actions": [act("A_GamePreviousScreen", "A_GamePreviousScreen")]});
        let mut s = disc_like(
            &[("activityfeedfrontpage", &["activityfeed"]), ("activityfeedsettings", &["settings"])],
            &[("activityfeed", back.clone()), ("settings", back)],
        );
        s.activate("activityfeedfrontpage");
        s.activate("activityfeedsettings");
        let to = |s: &DataStore| s.action_provider("A_GamePreviousScreen").map(|(p, _)| p);
        assert_eq!(to(&s).as_deref(), Some("settings"));
        s.deactivate("activityfeedsettings");
        assert_eq!(to(&s).as_deref(), Some("activityfeed"));
        s.activate("activityfeedsettings");
        s.deactivate("activityfeedfrontpage");
        s.activate("activityfeedfrontpage");
        assert_eq!(to(&s).as_deref(), Some("activityfeed"));
    }

    #[test]
    fn the_games_posts_keep_their_names() {
        let hint = serde_json::json!({"actions": [act("HintTutorial", "A_GameHintTutorial")]});
        let mut s = disc_like(&[("hud_tutorialhud_like", &["tutorial"])], &[("tutorial", hint)]);
        s.activate("hud_tutorialhud_like");
        assert_eq!(s.game_action("HintTutorial"), Some(("tutorial".into(), "HintTutorial".into())));
        assert_eq!(s.action("HintTutorial"), Some("A_GameHintTutorial"));
        assert_eq!(s.action_provider("HintTutorial"), None);
        assert_eq!(s.game_action("A_GameHintTutorial"), None);
    }

    #[test]
    fn a_provider_held_by_another_view_model_loses_its_registrations_with_its_registrant() {
        let mut s = disc_like(&[("equipment", &["equipment"]), ("equipmentinventory", &["equipment"])], &[]);
        s.activate("equipment");
        s.activate("equipmentinventory");
        assert!(s.registrants[1].constructed.is_empty());
        assert_eq!(s.game_action("A_LiveEventJoinResult").map(|(p, _)| p).as_deref(), Some("equipment"));
        assert!(s.deactivate("equipment").is_empty(), "held by the inventory");
        assert_eq!(s.active, ["equipment"]);
        assert_eq!(s.game_action("A_LiveEventJoinResult"), None);
        assert_eq!(s.deactivate("equipmentinventory"), ["equipment"]);
        assert!(s.active.is_empty());
        assert_eq!(s.constructs("equipmentinventory"), ["equipment"]);
        s.activate("equipmentinventory");
        assert_eq!(s.game_action("A_LiveEventJoinResult").map(|(p, _)| p).as_deref(), Some("equipment"));
    }

    #[test]
    fn a_view_model_without_providers_has_no_registrant_and_a_twice_named_provider_is_constructed_once() {
        let mut s = disc_like(&[("activityfeedmanual", &[]), ("twice", &["hint", "hint"])], &[]);
        s.activate("activityfeedmanual");
        assert!(s.registrants.is_empty());
        assert_eq!(s.constructs("twice"), ["hint"]);
        s.activate("twice");
        assert_eq!(s.active, ["hint"]);
        assert_eq!(s.deactivate("twice"), ["hint"]);
        assert!(s.deactivate("activityfeedmanual").is_empty());
    }

    #[test]
    fn the_title_update_registers_its_own_names() {
        let globe = serde_json::json!({"data": [{"viewname": "globe_data", "type": "object", "dpname": "dp_globe_data",
            "actions": [act("freeride", "A_GameFreeride")]}]});
        let esrb = serde_json::json!({"databindings": [{"viewname": "boot_esrb", "bindingname": "db_boot_esrb"}]});
        let vms: &[(&str, &[&str])] = &[("game", &["gameactions"]), ("globe", &["globe"]), ("esrb", &["bootflow"])];
        let mut s = disc_like(vms, &[("globe", globe), ("bootflow", esrb)]);
        for vm in ["game", "globe", "esrb"] {
            s.activate(vm);
        }
        for (executable, has) in
            [(Executable::DISC, false), (Executable::TITLE_UPDATE_1_02, false), (Executable::TITLE_UPDATE_3_02, true)]
        {
            s.executable = executable;
            assert_eq!(s.game_action("A_GameHeadToHeadReadyUpToggle").is_some(), has, "{executable:?}");
            assert_eq!(s.data_action("globe_data", "freeride").is_some(), has, "{executable:?}");
            assert_eq!(s.binding_live("boot_esrb").is_some(), has, "{executable:?}");
            assert!(s.game_action("A_GameQuitComplete").is_some(), "both register it");
        }
    }

    fn package(s: &mut DataStore, provider: &str, j: &serde_json::Value) {
        let d = ssx_content::ui::flow::files::definition(j).expect("the package's definition");
        s.put_definition(provider, &d);
    }

    fn bind(view: &str, binding: &str) -> serde_json::Value {
        serde_json::json!({"viewname": view, "bindingname": binding})
    }

    #[test]
    fn a_package_that_maps_a_disc_name_takes_it_only_from_an_older_entry() {
        let mut s = disc_like(
            &[("hud", &["hud"]), ("pkg", &["m:a"]), ("both", &["m:a", "m:b"])],
            &[("hud", serde_json::json!({"databindings": [bind("hud_leaderboard", "db_hud_leaderboard")]}))],
        );
        package(&mut s, "m:a", &serde_json::json!({"databindings": [bind("hud_leaderboard", "m:steal")]}));
        package(&mut s, "m:b", &serde_json::json!({"databindings": [bind("hud_leaderboard", "m:other")]}));
        s.activate("hud");
        s.activate("pkg");
        assert_eq!(s.binding_live("hud_leaderboard"), Some(("hud".into(), "db_hud_leaderboard".into())));
        s.deactivate("hud");
        s.activate("hud");
        assert_eq!(s.binding_live("hud_leaderboard"), Some(("m:a".into(), "m:steal".into())));
        s.deactivate("pkg");
        s.deactivate("hud");
        s.activate("both");
        assert_eq!(s.binding_live("hud_leaderboard"), Some(("m:b".into(), "m:other".into())), "the later file");
    }

    #[test]
    fn a_loop_in_a_packages_names_resolves_in_one_step() {
        let mut s = disc_like(&[("pkg", &["m:a"])], &[]);
        let j = serde_json::json!({"actions": [act("m:x", "m:y"), act("m:y", "m:x")],
            "databindings": [bind("m:a", "m:b"), bind("m:b", "m:a")]});
        package(&mut s, "m:a", &j);
        s.activate("pkg");
        assert_eq!(s.binding_live("m:a"), Some(("m:a".into(), "m:b".into())));
        assert_eq!(s.binding_live("m:b"), Some(("m:a".into(), "m:a".into())));
        assert_eq!(s.action_provider("m:x"), Some(("m:a".into(), "m:y".into())));
        assert_eq!(s.game_action("m:x"), Some(("m:a".into(), "m:x".into())));
    }

    #[test]
    fn packages_definitions_at_the_caps_load_and_past_them_are_refused() {
        use ssx_content::ui::flow::caps;
        let names = |k: &str, n: usize| (0..n).map(|i| format!("m:{k}{i}")).collect::<Vec<_>>().into_iter();
        let def = |p: usize| {
            let actions: Vec<_> = names(&format!("a{p}_"), caps::DEF_ACTIONS).map(|n| act(&n, &n)).collect();
            let data: Vec<_> = names(&format!("d{p}_"), caps::DEF_DATA)
                .map(|n| {
                    let acts: Vec<_> =
                        (0..caps::DATUM_ACTIONS).map(|i| format!("{n}_{i}")).map(|a| act(&a, &a)).collect();
                    serde_json::json!({"viewname": n, "type": "int", "dpname": n, "actions": acts})
                })
                .collect();
            let bindings: Vec<_> = names(&format!("b{p}_"), caps::DEF_BINDINGS).map(|n| bind(&n, &n)).collect();
            serde_json::json!({"actions": actions, "data": data, "databindings": bindings})
        };
        let providers: Vec<String> = (0..caps::PROVIDERS).map(|p| format!("m:p{p}")).collect();
        let refs: Vec<&str> = providers.iter().map(String::as_str).collect();
        let mut s = disc_like(&[("pkg", &refs)], &[]);
        for (p, name) in providers.iter().enumerate() {
            package(&mut s, name, &def(p));
        }
        s.activate("pkg");
        let last = caps::PROVIDERS - 1;
        let (a, d, b) = (caps::DEF_ACTIONS - 1, caps::DEF_DATA - 1, caps::DEF_BINDINGS - 1);
        let p = format!("m:p{last}");
        assert_eq!(s.action_provider(&format!("m:a{last}_{a}")).map(|(x, _)| x), Some(p.clone()));
        assert_eq!(s.binding_live(&format!("m:b{last}_{b}")).map(|(x, _)| x), Some(p.clone()));
        let datum = format!("m:d{last}_{d}");
        let datum_action = format!("{datum}_{}", caps::DATUM_ACTIONS - 1);
        assert_eq!(s.data_action(&datum, &datum_action).map(|(x, _, _)| x), Some(p));
        let mut over = def(0);
        over["databindings"].as_array_mut().expect("bindings").push(bind("m:one_more", "m:one_more"));
        assert!(ssx_content::ui::flow::files::definition(&over).is_err());
    }

    #[test]
    fn a_comma_after_the_last_datum_keeps_the_data() {
        let (j, stopped) =
            read_disc("b.dd", br#"{"actions": [], "data": [{"viewname": "x"}, {"viewname": "y", "dpname": "z"}, ]}"#)
                .unwrap();
        assert!(stopped.is_some());
        assert_eq!(definition(&j).data.len(), 2);
        assert!(read_disc("b.dd", b"nothing").is_err());
    }

    fn datum(view: &str, dp: &str) -> serde_json::Value {
        serde_json::json!({"viewname": view, "type": "object", "dpname": dp})
    }

    #[test]
    fn a_subscriber_of_an_undeclared_object_waits_for_a_load_that_maps_it() {
        let hud = serde_json::json!({"data": [datum("hud_message", "hud_message")]});
        let mut s = disc_like(&[("hud", &["hud"])], &[("hud", hud)]);
        assert!(!s.subscribe("_level0.hud.msg", "hud_message"));
        assert_eq!(s.subscriptions.len(), 1, "recorded");
        assert!(s.subscribers.is_empty(), "no object reaches it");
        assert_eq!(s.unresolved.get("data hud_message"), Some(&1));
        s.activate("hud");
        let one = |s: &DataStore| s.subscribers.iter().map(|x| (x.dp.clone(), x.provider.clone(), x.served)).collect();
        let reached: Vec<(String, String, bool)> = one(&s);
        assert_eq!(reached, [("hud_message".into(), "hud".into(), true)], "the provider's next publish");
        s.deactivate("hud");
        assert!(s.subscribers.is_empty() && s.subscriptions.len() == 1, "released: no object, the subscription stays");
        s.activate("hud");
        assert!(s.subscribe("_level0.hud.msg", "hud_message"));
        assert_eq!(s.subscriptions.len(), 1, "a path once");
        let reached: Vec<(String, String, bool)> = one(&s);
        assert_eq!(reached, [("hud_message".into(), "hud".into(), false)], "its event asks for the object");
        s.unsubscribe("_level0.hud.msg", "hud_message");
        assert!(s.subscribers.is_empty() && s.subscriptions.is_empty());
    }

    #[test]
    fn the_publish_reaches_the_name_the_oldest_entry_gives_the_object() {
        let hud = serde_json::json!({"data": [datum("hud_message", "hud_message")]});
        let mut s = disc_like(&[("hud", &["hud"]), ("pkg", &["m:a"]), ("twice", &["m:b"])], &[("hud", hud)]);
        package(&mut s, "m:a", &serde_json::json!({"data": [datum("my_message", "hud_message")]}));
        package(&mut s, "m:b", &serde_json::json!({"data": [datum("first", "m:x"), datum("second", "m:x")]}));
        for (path, name) in
            [("a", "hud_message"), ("b", "hud_message"), ("c", "my_message"), ("d", "first"), ("e", "second")]
        {
            s.subscribe(path, name);
        }
        let reached = |s: &DataStore| {
            s.subscribers.iter().map(|x| format!("{} {} {}", x.path, x.dp, x.provider)).collect::<Vec<_>>()
        };
        s.activate("hud");
        s.activate("pkg");
        assert_eq!(reached(&s), ["a hud_message m:a", "b hud_message m:a"], "the older entry's name");
        s.deactivate("hud");
        assert_eq!(reached(&s), ["c hud_message m:a"], "the package's entry alone");
        s.activate("twice");
        assert_eq!(reached(&s), ["c hud_message m:a", "e m:x m:b"], "the later datum's name");
    }

    #[test]
    fn the_radio_registers_under_3_02_alone() {
        let mut s = disc_like(&[("radio", &["activityfeedradio"])], &[]);
        s.activate("radio");
        for (executable, has) in
            [(Executable::DISC, false), (Executable::TITLE_UPDATE_1_02, false), (Executable::TITLE_UPDATE_3_02, true)]
        {
            s.executable = executable;
            for action in ["A_ActivityFeedRadioGroupJoin", "A_ActivityFeedRadioItemHighlighted"] {
                let provider = s.game_action(action).map(|(p, _)| p);
                assert_eq!(provider.as_deref(), has.then_some("activityfeedradio"), "{executable:?} {action}");
            }
            for action in
                ["A_ActivityFeedRadioGroupLeave", "A_ActivityFeedRadioGroupCreate", "A_ActivityFeedRadioRefreshList"]
            {
                assert_eq!(s.registers_data_action("activityfeedradio", "dp_radio_state", action), has, "{action}");
            }
        }
    }
}
