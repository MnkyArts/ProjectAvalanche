pub mod check;
pub mod files;
pub mod json;
pub mod menus;
pub mod nav;
pub mod patch;
pub mod plan;
pub mod port;
pub mod script;
pub mod signin;

#[cfg(test)]
mod tests;

use crate::id::{BASE_NAMESPACE, ContentId, Kind, PORT_NAMESPACE, valid_namespace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Popup,
    ViewModel,
    Definition,
    Nav,
    NavPatch,
    View,
    Menu,
}

impl Flow {
    // PORT(choice): the flow files are `ui` ids by their path below `data/common/fe/`, as the movies are: the disc's
    // 180 (56 popups, 73 view models, 50 data definitions, `ssxgame.nav`) lie in `popups/`, `viewmodels/`,
    // `viewmodels/datadefinitions/` and the folder itself, where no movie lies (the 263 movies: `views/`,
    // `components/`, `gfxfontlib/` …, none named `ssxgame`), so one kind holds both with no id taken twice, and a
    // package's layers, conflicts and `[override]` / `[add]` are the movies'. A nav fragment (`<ns>:ui/nav/<n>`), a
    // layout (`<ns>:ui/views/<n>`, JSON) and a hide file (`<ns>:ui/menus/<menu>`) are a package's own. The console
    // reads these files from its archives (`fecache`, `bootcache`) with no registry.
    pub fn of(id: &ContentId) -> Option<Flow> {
        if id.kind() != Kind::Ui {
            return None;
        }
        let ns = id.namespace();
        let p = id.path();
        let one = |rest: &str| !rest.contains('/');
        if let Some(n) = p.strip_prefix("viewmodels/datadefinitions/") {
            return one(n).then_some(Flow::Definition);
        }
        if let Some(n) = p.strip_prefix("viewmodels/") {
            return one(n).then_some(Flow::ViewModel);
        }
        if let Some(n) = p.strip_prefix("popups/") {
            return one(n).then_some(Flow::Popup);
        }
        if p == "ssxgame" {
            return (ns == BASE_NAMESPACE).then_some(Flow::Nav);
        }
        let own = ns != BASE_NAMESPACE && ns != PORT_NAMESPACE;
        if let Some(n) = p.strip_prefix("nav/") {
            return (own && one(n)).then_some(Flow::NavPatch);
        }
        if let Some(n) = p.strip_prefix("views/") {
            return (own && one(n)).then_some(Flow::View);
        }
        if let Some(n) = p.strip_prefix("menus/") {
            return (own && one(n)).then_some(Flow::Menu);
        }
        None
    }

    pub fn extension(self) -> Option<&'static str> {
        match self {
            Flow::Popup => Some("pop"),
            Flow::ViewModel => Some("vm"),
            Flow::Definition => Some("dd"),
            Flow::Nav => Some("nav"),
            Flow::NavPatch | Flow::View | Flow::Menu => None,
        }
    }

    pub fn takes(self, ext: &str) -> bool {
        self != Flow::View || ext.eq_ignore_ascii_case("json")
    }

    pub fn max_bytes(self) -> u64 {
        let bytes = self.limits().map_or(super::layout::limits::JSON.max_bytes, |l| l.bytes);
        bytes as u64
    }

    pub fn limits(self) -> Option<&'static json::Limits> {
        match self {
            Flow::Popup => Some(&caps::POPUP),
            Flow::ViewModel => Some(&caps::VIEW_MODEL),
            Flow::Definition => Some(&caps::DEFINITION),
            Flow::Nav => Some(&caps::NAV),
            Flow::NavPatch => Some(&caps::NAV_PATCH),
            Flow::Menu => Some(&caps::MENU),
            Flow::View => None,
        }
    }
}

pub fn disc_path(id: &ContentId) -> Option<String> {
    if id.namespace() != BASE_NAMESPACE {
        return None;
    }
    Flow::of(id)?.extension().map(|ext| format!("data/common/fe/{}.{ext}", id.path()))
}

pub fn disc_id(path: &str) -> Option<ContentId> {
    let rest = path.strip_prefix("data/common/fe/")?;
    let (stem, ext) = rest.rsplit_once('.')?;
    let id = ContentId::new(BASE_NAMESPACE, Kind::Ui, stem).ok()?;
    (Flow::of(&id)?.extension() == Some(ext)).then_some(id)
}

pub fn is_json(bytes: &[u8]) -> bool {
    let b = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    b.iter().find(|c| !c.is_ascii_whitespace()) == Some(&b'{')
}

pub fn is_name(s: &str) -> bool {
    let bare = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    s.len() <= caps::NAME
        && match s.split_once(':') {
            Some((ns, n)) => valid_namespace(ns) && ns != BASE_NAMESPACE && ns != PORT_NAMESPACE && bare(n),
            None => bare(s),
        }
}

pub fn owner(name: &str) -> Option<&str> {
    name.split_once(':').map(|(ns, _)| ns)
}

pub fn reachable(name: &str, ns: &[&str], what: &str) -> Result<(), String> {
    match owner(name) {
        Some(o) if !ns.contains(&o) => Err(format!("{what}: {name} is the package {o}'s")),
        _ => Ok(()),
    }
}

pub fn owners<'a>(id: &'a ContentId, package: &'a str) -> Vec<&'a str> {
    let ns = id.namespace();
    let mut v = vec![package];
    if ns != package && ns != BASE_NAMESPACE && ns != PORT_NAMESPACE {
        v.push(ns);
    }
    v
}

pub fn game_name(id: &ContentId) -> Option<String> {
    let stem = id.path().rsplit('/').next()?;
    let ns = id.namespace();
    let name = if ns == BASE_NAMESPACE || ns == PORT_NAMESPACE { stem.to_string() } else { format!("{ns}:{stem}") };
    is_name(&name).then_some(name)
}

pub mod caps {
    use super::json::Limits;

    // PORT(choice): the caps of a package's flow files are above the disc's largest of each kind (the nav:
    // 174 259 bytes, JSON depth 19, 4 728 values, 137 states 6 deep, 14 children, 32 transitions on a state, 5 actions
    // in a list, 6 arguments, names of 44 bytes; a view model: 158 bytes, depth 2, 7 providers; a data definition:
    // 12 792 bytes, depth 5, 349 values, 26 actions, 18 data, 109 bindings, 5 actions of a datum; a popup: 350 bytes,
    // depth 3, 3 buttons, strings of 47 bytes); a nav fragment and a layout are the port's own formats. The console
    // read only its own files, without caps.
    pub const NAV: Limits = Limits { bytes: 1 << 20, depth: 32, values: 20_000, string: 256 };
    pub const NAV_PATCH: Limits = Limits { bytes: 64 << 10, depth: 32, values: 4096, string: 256 };
    pub const VIEW_MODEL: Limits = Limits { bytes: 4 << 10, depth: 4, values: 64, string: 256 };
    pub const DEFINITION: Limits = Limits { bytes: 64 << 10, depth: 8, values: 2048, string: 256 };
    pub const POPUP: Limits = Limits { bytes: 4 << 10, depth: 4, values: 64, string: 256 };
    pub const MENU: Limits = Limits { bytes: 4 << 10, depth: 4, values: 64, string: 64 };
    pub const NAME: usize = 128;
    pub const STATES: usize = 512;
    pub const STATE_DEPTH: usize = 24;
    pub const CHILDREN: usize = 64;
    pub const TRANSITIONS: usize = 128;
    pub const ACTIONS: usize = 32;
    pub const ARGS: usize = 24;
    pub const TARGETS: usize = 16;
    pub const PATCH_CHANGES: usize = 64;
    // PORT(choice): 128 additions for the overlays the port ships, served from its own files (`overlay.json`
    // had 14 states and 51 transitions on 2026-12-25, `overlay_net.json` 5 and 21); a package's fragment, hostile
    // input, stays at 64. The console had no overlay: its nav was the disc's `ssxgame.nav` alone.
    pub const PORT_OVERLAY_ADDITIONS: usize = 128;
    pub const BUTTONS: usize = 8;
    pub const PROVIDERS: usize = 32;
    pub const DEF_ACTIONS: usize = 128;
    pub const DEF_DATA: usize = 96;
    pub const DEF_BINDINGS: usize = 512;
    pub const DATUM_ACTIONS: usize = 24;
    pub const DEPS: usize = 32;
}
