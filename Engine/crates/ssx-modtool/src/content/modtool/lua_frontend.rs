use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

use ssx_content::ContentId;
use ssx_content::check::{Checked, Severity};
use ssx_content::manifest::{MANIFEST_FILE, Manifest};
use ssx_lua::game::batch::{NoThread, on_script_thread};
use ssx_lua::game::frontend::driver::{Breach, Driver};
use ssx_lua::game::frontend::{self, Files, HARELNAV, Json, PACKAGES};
use ssx_lua::lexer::{Lexer, Tok};

use super::check::{push, push_for};
use crate::content::script_overrides::{FrontEnd, frontend_json, frontend_paths};

pub(super) struct Front<'a> {
    pub id: &'a ContentId,
    pub file: &'a str,
    pub part: FrontEnd,
    pub src: Vec<u8>,
}

fn rel(id: &ContentId) -> &str {
    id.path().strip_prefix("fe/lua/").unwrap_or(id.path())
}

fn chunk_name(id: &ContentId) -> String {
    match rel(id) {
        "nav/harelnav" => HARELNAV.to_string(),
        r => PACKAGES.replace('?', r.strip_prefix("packages/").unwrap_or(r)),
    }
}

fn literal_names(src: &[u8]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut lex = Lexer::new(src);
    let mut toks: Vec<Tok> = Vec::new();
    while let Ok(t) = lex.token() {
        if t.tok == Tok::Eof {
            break;
        }
        toks.push(t.tok);
    }
    for (i, t) in toks.iter().enumerate() {
        let Tok::Name(n) = t else { continue };
        let arg = match (toks.get(i + 1), toks.get(i + 2)) {
            (Some(Tok::Str(s)), _) | (Some(Tok::Char(b'(')), Some(Tok::Str(s))) => s,
            _ => continue,
        };
        let arg = String::from_utf8_lossy(arg).to_ascii_lowercase();
        match n.as_slice() {
            b"require" => {
                out.insert(format!("packages/{}", arg.replace('.', "/")));
            }
            b"dofile" | b"loadfile" => {
                let p = arg.replace('\\', "/");
                if let Some(r) = p.strip_prefix("data/common/fe/lua/").and_then(|r| r.strip_suffix(".lua")) {
                    out.insert(r.to_string());
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Clone)]
struct DryFiles {
    scripts: BTreeMap<String, Vec<u8>>,
    chart: Json,
}

fn normal(path: &str) -> String {
    path.replace('\\', "/").to_ascii_lowercase()
}

impl Files for DryFiles {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.scripts.get(&normal(path)).cloned()
    }

    fn json(&self, path: &str) -> Option<Result<Json, String>> {
        (normal(path) == normal(frontend::CHART)).then(|| Ok(self.chart.clone()))
    }
}

const DRY_ACTIONS: usize = 1 << 16;

fn dry_run(files: DryFiles, actions: &[String]) -> Result<(), String> {
    let mut d = Driver::new(Rc::new(files), actions).map_err(|b| breach_text(&b))?;
    d.start().map_err(|b| breach_text(&b))?;
    for _ in 0..DRY_ACTIONS {
        if d.waiting() == 0 {
            return Ok(());
        }
        d.complete().map_err(|b| breach_text(&b))?;
    }
    Err(format!("its start hands more than {DRY_ACTIONS} actions"))
}

fn breach_text(b: &Breach) -> String {
    match b.limit {
        Some(k) => format!("it breaks its {} limit", k.text()),
        None => format!("it stops with an error: {}", b.message),
    }
}

fn at(p: Option<(u32, u32)>) -> (usize, usize) {
    p.map_or((0, 0), |(l, c)| (l as usize, c as usize))
}

pub(super) fn check(c: &mut Checked, m: &Manifest, big: &Path, overrides: &[Front<'_>]) {
    if overrides.is_empty() {
        return;
    }
    let entry = |id: &ContentId| m.positions.entries.get(id).copied().unwrap_or((0, 0));
    let mut compiled = 0;
    for o in overrides {
        let name = chunk_name(o.id);
        match on_script_thread(|| ssx_lua::parser::parse(&o.src, &name).err()) {
            Ok(None) => compiled += 1,
            Ok(Some(e)) => push_for(c, o.id, Severity::Error, o.file, at(e.1), format!("it does not compile: {}", e.0)),
            Err(NoThread) => {
                let message = "it could not be checked: no thread for its compile could be had (check it again)";
                push_for(c, o.id, Severity::Error, o.file, (0, 0), message.into());
            }
        }
    }
    let named: BTreeSet<String> =
        overrides.iter().filter(|o| o.part == FrontEnd::Runtime).flat_map(|o| literal_names(&o.src)).collect();
    for o in overrides.iter().filter(|o| o.part == FrontEnd::Library && !named.contains(rel(o.id))) {
        let message = format!(
            "{}: a front-end library no script the nav runs requires; it runs only when an override of the same \
             package names it by a literal require, dofile or loadfile, and none does",
            o.id
        );
        push_for(c, o.id, Severity::Error, MANIFEST_FILE, entry(o.id), message);
    }
    let Some(first) = overrides.iter().find(|o| o.part == FrontEnd::Runtime) else { return };
    if compiled < overrides.len() {
        return;
    }
    let mut scripts = BTreeMap::new();
    for path in frontend_paths() {
        let Some(file) = ssx_rules::data_roots::find(big, &format!("data/common/{path}")) else { continue };
        match std::fs::read(&file) {
            Ok(b) => scripts.insert(normal(&format!("data/common/{path}")), b),
            Err(e) => return push(c, Severity::Error, MANIFEST_FILE, (0, 0), format!("{}: {e}", file.display())),
        };
    }
    for o in overrides {
        scripts.insert(normal(&format!("data/common/{}.lua", o.id.path())), o.src.clone());
    }
    let chart = ssx_rules::data_roots::find(big, "data/common/fe/ssxgame.nav")
        .ok_or_else(|| "data/common/fe/ssxgame.nav: the game data has no front-end chart".to_string())
        .and_then(|f| std::fs::read(&f).map_err(|e| format!("{}: {e}", f.display())))
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).map_err(|e| format!("ssxgame.nav: {e}")));
    let chart = match chart {
        Ok(j) => j,
        Err(e) => return push(c, Severity::Error, MANIFEST_FILE, (0, 0), e),
    };
    let actions = crate::content::script_overrides::frontend_actions(&chart);
    let files = DryFiles { scripts, chart: frontend_json(&chart) };
    let outcome = on_script_thread(|| dry_run(files.clone(), &actions));
    let message = match outcome {
        Ok(Ok(())) => return,
        Ok(Err(e)) => format!(
            "the front end's nav with this package's scripts does not start on the disc's chart: {e} (the game \
             refuses the package's front-end scripts and runs the port's nav)"
        ),
        Err(NoThread) => "the nav's start could not be checked: no thread for it could be had (check it again)".into(),
    };
    push_for(c, first.id, Severity::Error, MANIFEST_FILE, entry(first.id), message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_names_are_requires_and_file_loads() {
        let src = br#"require "json" require('a.b') dofile("data\\common\\fe\\lua\\packages/navtester.lua")
            loadfile 'DATA/common/fe/lua/packages/lua2json.lua' print("profiler") require(x .. "y")
            -- require "navmessages"
            local s = [[require "adaptorenums"]]"#;
        let got: Vec<String> = literal_names(src).into_iter().collect();
        assert_eq!(got, ["packages/a/b", "packages/json", "packages/lua2json", "packages/navtester"]);
    }

    #[test]
    fn chunk_names_are_the_games() {
        let id = |p: &str| ContentId::parse(&format!("ssx:script/fe/lua/{p}")).expect("id");
        assert_eq!(chunk_name(&id("nav/harelnav")), "data\\common\\fe\\lua\\nav\\harelnav.lua");
        assert_eq!(chunk_name(&id("packages/nav")), "data\\common\\fe\\lua\\packages/nav.lua");
    }
}
