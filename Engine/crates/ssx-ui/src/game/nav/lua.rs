use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::Value as Json;
use ssx_assets::content::GameContent;
use ssx_assets::content::script_overrides::{frontend_actions as chart_actions, frontend_json, frontend_paths};
use ssx_lua::game::batch::Override;
use ssx_lua::game::frontend::thread::{NavThread, Reply, Request};
use ssx_lua::game::frontend::{CHART, Files, Json as LuaJson};

use super::Action;
use crate::fs::FileSource;

#[cfg(test)]
mod tests;

fn normal(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

pub struct FrontScripts {
    scripts: BTreeMap<String, Vec<u8>>,
    pub read: Vec<Override>,
    content: Option<Arc<GameContent>>,
}

impl std::fmt::Debug for FrontScripts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let read: Vec<String> = self.read.iter().map(|o| format!("{}: {}", o.package, o.id)).collect();
        f.debug_struct("FrontScripts").field("scripts", &self.scripts.len()).field("read", &read).finish()
    }
}

impl FrontScripts {
    pub fn read(files: &dyn FileSource) -> Option<FrontScripts> {
        let content = crate::sources::content_of(files)?;
        if !content.frontend_overridden() {
            return None;
        }
        let mut scripts = BTreeMap::new();
        let mut read = Vec::new();
        for path in frontend_paths() {
            let file = format!("data/common/{path}");
            let Some(disc) = files.read(&file) else { continue };
            let r = content.frontend_script(&path, Arc::from(disc));
            read.extend(r.over.clone());
            scripts.insert(normal(&file), r.source.to_vec());
        }
        Some(FrontScripts { scripts, read, content: Some(content) })
    }

    pub fn disc(files: &dyn FileSource) -> FrontScripts {
        let mut scripts = BTreeMap::new();
        for path in frontend_paths() {
            let file = format!("data/common/{path}");
            if let Some(b) = files.read(&file) {
                scripts.insert(normal(&file), b);
            }
        }
        FrontScripts { scripts, read: Vec::new(), content: None }
    }

    #[cfg(test)]
    fn of(scripts: &[(&str, &str)]) -> FrontScripts {
        let scripts = scripts.iter().map(|(p, s)| (normal(p), s.as_bytes().to_vec())).collect();
        FrontScripts { scripts, read: Vec::new(), content: None }
    }

    pub fn refuse(&self, why: &str) {
        if let Some(c) = &self.content {
            c.refuse_frontend(&self.read, why);
        }
    }

    pub fn overrides(&self) -> String {
        let list: Vec<String> = self.read.iter().map(|o| format!("{}'s {}", o.package, o.id)).collect();
        list.join(", ")
    }

    pub fn same(&self, other: &FrontScripts) -> bool {
        self.scripts == other.scripts
    }
}

// PORT(choice): the front end's state reads its 17 scripts below `data/common/fe/lua/` (a client package's override
// in a script's place) and, by `loadjsonfile`, the composed chart at `data\common\fe\ssxgame.nav` (the disc's with the
// port's overlay and the packages' flow); any other file is "Could not find". The console's file provider (0x825A2D10
// over the game's file system) opens any file of the disc; the port's sandbox gives a package's script only what the
// front end's own scripts read. A chart object's members come in name order (the port's JSON reader keeps no file
// order; EAJSON hands them in file order, which only `pairs` over a chart table could see: the nine scripts do not).
struct LuaFiles {
    scripts: Arc<FrontScripts>,
    chart: Mutex<LuaJson>,
}

impl Files for LuaFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.scripts.scripts.get(&normal(path)).cloned()
    }

    fn json(&self, path: &str) -> Option<Result<LuaJson, String>> {
        let chart = || self.chart.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        (normal(path) == normal(CHART)).then(|| Ok(chart()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LuaBreach {
    pub why: String,
}

impl LuaBreach {
    fn of(b: ssx_lua::game::frontend::driver::Breach) -> LuaBreach {
        match b.limit {
            Some(k) => LuaBreach { why: format!("its {} limit broken", k.text()) },
            None => LuaBreach { why: b.message },
        }
    }
}

#[derive(Debug)]
pub struct LuaNav {
    thread: NavThread,
    files: Arc<LuaFiles>,
    handed: VecDeque<Action>,
    unfinished: u32,
    async_pending: bool,
    rest: (Vec<usize>, bool),
    since_rest: Vec<String>,
    usage: LuaUsage,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LuaUsage {
    pub memory: usize,
    pub work: u64,
    pub waiting: usize,
    pub waiting_text: usize,
}

impl std::fmt::Debug for LuaFiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LuaFiles")
    }
}

struct Taken {
    handed: Vec<Action>,
    done: u32,
    config: Vec<String>,
}

impl LuaNav {
    fn spawn(scripts: Arc<FrontScripts>, chart: &Json) -> Result<(LuaNav, Taken), LuaBreach> {
        let files = Arc::new(LuaFiles { scripts, chart: Mutex::new(frontend_json(chart)) });
        let (thread, first) = NavThread::spawn(files.clone(), chart_actions(chart))
            .map_err(|_| LuaBreach { why: "no thread for the front end's Lua could be had".into() })?;
        let mut n = LuaNav {
            thread,
            files,
            handed: VecDeque::new(),
            unfinished: 0,
            async_pending: false,
            rest: (Vec::new(), false),
            since_rest: Vec::new(),
            usage: LuaUsage::default(),
        };
        let taken = n.take(first)?;
        Ok((n, taken))
    }

    fn ask(&mut self, r: Request) -> Result<Taken, LuaBreach> {
        let reply = self.thread.call(r);
        self.take(reply)
    }

    fn take(&mut self, r: Reply) -> Result<Taken, LuaBreach> {
        let step = r.step.map_err(LuaBreach::of)?;
        let config = r.configuration.map_err(|why| LuaBreach { why })?;
        self.async_pending = r.async_pending;
        let u = &mut self.usage;
        u.memory = u.memory.max(r.memory);
        u.work = u.work.max(r.work);
        u.waiting = u.waiting.max(r.waiting);
        u.waiting_text = u.waiting_text.max(r.waiting_text);
        let handed = step.handed.into_iter().map(|h| Action { name: h.name, args: h.args }).collect();
        Ok(Taken { handed, done: step.done, config })
    }

    fn at_rest(&self, awaiting: bool) -> bool {
        !awaiting && self.handed.is_empty() && self.unfinished == 0 && !self.async_pending
    }
}

impl super::Nav {
    pub fn scripts(&self) -> Option<&Arc<FrontScripts>> {
        self.scripts.as_ref()
    }

    pub fn use_scripts(&mut self, scripts: Option<Arc<FrontScripts>>) -> Result<(), String> {
        if !self.started {
            self.lua = None;
            self.scripts = scripts;
            return Ok(());
        }
        if self.busy() || !self.internal.is_empty() {
            return Err("the nav is processing an event".into());
        }
        self.lua = None;
        self.scripts = scripts;
        let Some(scripts) = self.scripts.clone() else { return Ok(()) };
        let names: Vec<String> = self.config.iter().map(|&s| self.states[s].name.clone()).collect();
        match LuaNav::spawn(scripts, &self.chart) {
            Ok((lua, taken)) => {
                self.lua = Some(Box::new(lua));
                self.lua_took(Ok(taken));
                self.lua_ask(Request::SetConfiguration(names));
            }
            Err(b) => self.lua_breach(b),
        }
        Ok(())
    }

    pub fn take_breach(&mut self) -> Option<String> {
        self.breach.take()
    }

    pub fn lua_usage(&self) -> LuaUsage {
        self.lua.as_ref().map_or(LuaUsage::default(), |l| l.usage)
    }

    pub fn lua_runs(&self) -> bool {
        self.lua.is_some()
    }

    pub(super) fn lua_start(&mut self) {
        let Some(scripts) = self.scripts.clone() else { return };
        match LuaNav::spawn(scripts, &self.chart) {
            Ok((lua, taken)) => {
                self.lua = Some(Box::new(lua));
                self.lua_took(Ok(taken));
            }
            Err(b) => return self.lua_breach(b),
        }
        self.started = true;
        self.lua_event(None);
        while self.lua.is_some()
            && let Some(e) = self.external.pop_front()
        {
            self.lua_event(Some(e));
        }
    }

    pub(super) fn lua_event(&mut self, event: Option<String>) {
        let Some(lua) = self.lua.as_mut() else { return };
        lua.unfinished += 1;
        let r = match event {
            None => Request::Start,
            Some(e) => {
                self.log.push(format!("{e}: to the front end's Lua"));
                lua.since_rest.push(e.clone());
                Request::Event(e)
            }
        };
        self.lua_ask(r);
    }

    pub(super) fn lua_next(&mut self) -> Option<Option<Action>> {
        if !self.started && self.scripts.is_some() && self.lua.is_none() && !self.states.is_empty() {
            self.lua_start();
        }
        let lua = self.lua.as_mut()?;
        if lua.handed.is_empty() && lua.async_pending {
            self.lua_ask(Request::Settle);
        }
        let a = self.lua.as_mut()?.handed.pop_front();
        self.awaiting.clone_from(&a);
        Some(a)
    }

    pub(super) fn lua_complete(&mut self) {
        if self.lua.is_some() {
            self.lua_ask(Request::Complete);
        }
    }

    pub(super) fn lua_busy(&self) -> Option<bool> {
        self.lua.as_ref().map(|l| !l.at_rest(self.awaiting.is_some()))
    }

    pub(super) fn lua_set_configuration(&mut self) {
        if self.lua.is_some() {
            let names: Vec<String> = self.config.iter().map(|&s| self.states[s].name.clone()).collect();
            self.lua_ask(Request::SetConfiguration(names));
        }
    }

    pub(super) fn lua_reload(&mut self) {
        let Some(lua) = self.lua.as_mut() else { return };
        *lua.files.chart.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = frontend_json(&self.chart);
        let names: Vec<String> = self.config.iter().map(|&s| self.states[s].name.clone()).collect();
        self.lua_ask(Request::Reload(chart_actions(&self.chart)));
        self.lua_ask(Request::SetConfiguration(names));
    }

    fn lua_ask(&mut self, r: Request) {
        let Some(lua) = self.lua.as_mut() else { return };
        let taken = lua.ask(r);
        self.lua_took(taken);
    }

    fn lua_took(&mut self, taken: Result<Taken, LuaBreach>) {
        let t = match taken {
            Ok(t) => t,
            Err(b) => return self.lua_breach(b),
        };
        let mut config = Vec::with_capacity(t.config.len());
        let mut seen = vec![false; self.states.len()];
        for name in &t.config {
            match self.by_name.get(name) {
                Some(&k) if seen[k] => {}
                Some(&k) => {
                    seen[k] = true;
                    config.push(k);
                }
                None => {
                    let why = format!("its configuration names {name}, which the chart does not have");
                    return self.lua_breach(LuaBreach { why });
                }
            }
        }
        self.config = config;
        let awaiting = self.awaiting.is_some();
        let Some(lua) = self.lua.as_mut() else { return };
        lua.handed.extend(t.handed);
        lua.unfinished = lua.unfinished.saturating_sub(t.done);
        if lua.at_rest(awaiting) {
            let mut rest = self.config.clone();
            rest.sort_unstable();
            lua.rest = (rest, self.started);
            lua.since_rest.clear();
        }
    }
}

impl super::Nav {
    // PORT(choice): a breach of the front end's Lua (an error, a broken limit) hands the chart to the port's
    // interpreter at the scripts' last rest, the events since then raised again (an action the scripts had the host
    // perform for them is performed again as the port's interpreter takes them: a view loaded twice, a popup pushed
    // twice), and refuses the package's front-end overrides; the console calls `nav:start` / `nav:event` unprotected
    // (`lua_call` 0x82A95828 in 0x82F9A8B0), so an error reaches `luaD_throw` (0x82A99CA8) with no handler: the state's
    // panic function (0x8312F128, `lua_settop(L, 0)`) and then `exit(1)` (0x82355240): the game ends.
    pub(super) fn lua_breach(&mut self, b: LuaBreach) {
        let lua = self.lua.take();
        if let Some(s) = self.scripts.take() {
            s.refuse(&b.why);
        }
        self.breach = Some(format!("nav: the front end's Lua stopped ({}); the port's interpreter goes on", b.why));
        let Some(lua) = lua else { return };
        let LuaNav { rest: (config, started), since_rest, .. } = *lua;
        self.config = config;
        self.started = started;
        self.busy = false;
        self.todo.clear();
        self.internal.clear();
        let mut external: VecDeque<String> = since_rest.into();
        external.append(&mut self.external);
        self.external = external;
    }
}
