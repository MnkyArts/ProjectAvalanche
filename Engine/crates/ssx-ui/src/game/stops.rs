use crate::avm1::Vm;
use crate::avm1::runtime::nav as navev;
use crate::avm1::sandbox::Stop;
use crate::avm1::value::Value;
use crate::display::Player;
use crate::library::{Library, MovieId};

use super::input::InputProvider;
use super::store::DataStore;
use super::{GameUi, NavWait};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Asked,
    Loading,
    Entered,
    Leaving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    View,
    Loaded,
    Imported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plan {
    Nothing,
    Serve,
    Reload { then_unload: bool },
}

// PORT(choice): a stopped package movie's view comes back through the framework's own paths — its pending load
// served again (`MovieLoader`'s action still waits for the view's `onLoad`), else `kNavLoadView` again (a view that
// entered has no action left: `Layer._OnMovieLoaded` ran), then `kNavUnloadView` where the nav waited for its exit;
// the console runs no package movies and never stops one.
pub(super) fn plan(phase: Phase, part: Part) -> Plan {
    match (phase, part) {
        (Phase::Asked, _) => Plan::Nothing,
        (_, Part::Loaded) | (Phase::Loading, Part::View) => Plan::Serve,
        (Phase::Loading | Phase::Entered, Part::Imported) | (Phase::Entered, Part::View) => {
            Plan::Reload { then_unload: false }
        }
        (Phase::Leaving, _) => Plan::Reload { then_unload: true },
    }
}

pub(super) fn view_of<'a>(path: &str, containers: &'a [(String, String)]) -> Option<(&'a str, bool)> {
    containers.iter().find_map(|(view, c)| {
        if path == c {
            Some((view.as_str(), true))
        } else {
            path.strip_prefix(c.as_str()).filter(|rest| rest.starts_with('.')).map(|_| (view.as_str(), false))
        }
    })
}

pub(super) fn under(path: &str, container: &str) -> bool {
    path == container || path.strip_prefix(container).is_some_and(|rest| rest.starts_with('.'))
}

pub(super) fn importers(lib: &Library, movie: MovieId) -> Vec<MovieId> {
    let mut found = vec![movie];
    let mut i = 0;
    while i < found.len() {
        let m = found[i];
        for (id, def) in lib.movies().iter().enumerate() {
            if !found.contains(&id) && def.imports.values().any(|imp| imp.target.is_some_and(|t| t.movie == m)) {
                found.push(id);
            }
        }
        i += 1;
    }
    found.remove(0);
    found
}

pub(super) fn is_framework(path: &str) -> bool {
    crate::avm1::calls::framework_movie(path)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Recovery {
    view: String,
    then_unload: bool,
    sent: bool,
    in_turn: bool,
}

#[derive(Default)]
pub(super) struct Stops {
    recoveries: Vec<Recovery>,
    reboot_due: bool,
    pub(super) reboots: u32,
    pub(super) dimmer: dimmer::DimmerView,
}

impl Stops {
    // PORT(choice): the nav and the relayout hold their next action while a stopped movie's view comes back (an
    // unload sent to a view still loading is lost: `ViewManager.UnloadView` calls `GetChild(id).mView.TransitionOut`
    // and the loading container has no `mView`); the console never reloads a view behind the nav's back.
    pub(super) fn holds_nav(&self) -> bool {
        !self.recoveries.is_empty() || self.reboot_due
    }

    pub(super) fn views(&self) -> impl Iterator<Item = &str> {
        self.recoveries.iter().map(|r| r.view.as_str())
    }

    pub(super) fn in_turn(&self, view: &str) -> bool {
        self.recoveries.iter().any(|r| r.view == view && r.in_turn)
    }

    pub(super) fn begin(&mut self, view: &str, then_unload: bool) {
        match self.recoveries.iter_mut().find(|r| r.view == view) {
            Some(r) => {
                r.then_unload |= then_unload;
                r.sent = false;
            }
            None => self.recoveries.push(Recovery { view: view.into(), then_unload, sent: false, in_turn: false }),
        }
    }

    pub(super) fn ask_reboot(&mut self) {
        self.reboot_due = true;
    }

    pub(super) fn reboot_due(&self) -> bool {
        self.reboot_due
    }

    pub(super) fn reboot_refused(&mut self) {
        self.reboot_due = false;
    }

    pub(super) fn rebuild(&mut self, views: &[String]) {
        self.reboot_due = false;
        self.recoveries.clear();
        for v in views {
            if !self.recoveries.iter().any(|r| r.view == *v) {
                self.recoveries.push(Recovery { view: v.clone(), then_unload: false, sent: false, in_turn: true });
            }
        }
    }

    pub(super) fn step(&mut self, ready: bool, loading: impl Fn(&str) -> bool) -> Vec<(i32, String)> {
        let mut out = Vec::new();
        let mut turn_taken = !ready;
        self.recoveries.retain_mut(|r| {
            if r.in_turn {
                if turn_taken {
                    return true;
                }
                turn_taken = true;
            }
            if !r.sent {
                r.sent = true;
                out.push((navev::LOAD_VIEW, r.view.clone()));
                return true;
            }
            if loading(&r.view) {
                return true;
            }
            if r.then_unload {
                out.push((navev::UNLOAD_VIEW, r.view.clone()));
            }
            false
        });
        out
    }
}

impl GameUi {
    fn view_phase(&self, view: &str) -> Phase {
        let has = |list: &[String]| list.iter().any(|v| v == view);
        if has(&self.pending_views) || has(&self.due_views) {
            Phase::Asked
        } else if has(&self.loading_views) {
            Phase::Loading
        } else if matches!(&self.nav_wait, Some(NavWait::Exit { view: v, .. }) if v == view)
            || self.relayout_waits_exit(view)
        {
            Phase::Leaving
        } else {
            Phase::Entered
        }
    }

    pub(super) fn view_containers(&self, vm: &mut Vm, lib: &mut Library, player: &mut Player) -> Vec<(String, String)> {
        let Some(app) = self.handler.as_deref().and_then(|h| h.strip_suffix(".mFrameworkEventHandler")) else {
            return Vec::new();
        };
        let (Some(mount), Some(map)) = (
            vm.peek_path(lib, player, &format!("{app}.mNavigator.mNavigationMountPoint")),
            vm.peek_path(lib, player, &format!("{app}.mNavigator.mViewMapReference.mMap")),
        ) else {
            return Vec::new();
        };
        let mut cx = vm.ctx(lib, player);
        let Some(mount) = cx.display_of(&mount).map(|id| cx.player.path(id)) else { return Vec::new() };
        let mut views: Vec<&str> = self.store.view_models.values().map(|m| m.view.as_str()).collect();
        views.push(super::fe::popup::VIEW);
        views.sort_unstable();
        views.dedup();
        views
            .into_iter()
            .filter_map(|view| match cx.peek_member(&cx.peek_member(&map, view)?, "mLayer")? {
                Value::String(layer) => Some((view.to_string(), format!("{mount}.{layer}.{view}"))),
                _ => None,
            })
            .collect()
    }

    // PORT(choice): a stopped movie's subscriptions under its view's container are dropped (its clips are gone, and the
    // data store would go on delivering their objects to paths that answer no `Publish`); the console's views always
    // run their `Terminate`.
    fn drop_subscribers(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player, container: &str) -> usize {
        let dimmer = super::fe::user::DP_DIMMER;
        let path = self.store.subscribers.iter().find(|s| s.dp == dimmer && under(&s.path, container));
        if let Some(path) = path.map(|s| s.path.clone()) {
            self.dimmer_taken(vm, lib, player, &path);
        }
        drop_under(&mut self.store, &mut self.input, container)
    }

    pub(super) fn dimmer_taken(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player, path: &str) {
        let read = dimmer::read(vm, lib, player, path);
        if !self.stops.dimmer.taken(read) {
            self.stop_note(format!("ui: the dimmer view {path} not read as the class leaves it: its stack comes back"));
        }
    }

    pub(super) fn dimmer_seen(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player) {
        let dimmer = super::fe::user::DP_DIMMER;
        let path = self.store.subscribers.iter().find(|s| s.dp == dimmer).map(|s| s.path.clone());
        let read = path.and_then(|p| dimmer::read(vm, lib, player, &p));
        self.stops.dimmer.seen(read);
    }

    pub(super) fn recover(
        &mut self,
        vm: &mut Vm,
        lib: &mut Library,
        player: &mut Player,
        stop: &Stop,
        containers: &[(String, String)],
    ) -> String {
        let target = vm.package_load_target(lib, player, stop.movie);
        let mut views: Vec<(String, Part, String)> = Vec::new();
        match &target {
            Some(t) => {
                if let Some((view, own)) = view_of(t, containers) {
                    views.push((view.into(), if own { Part::View } else { Part::Loaded }, t.clone()));
                }
            }
            None => {
                for p in &stop.places {
                    if let Some((view, _)) = view_of(p, containers)
                        && !views.iter().any(|(v, _, _)| v == view)
                    {
                        let c = containers.iter().find(|(v, _)| v == view).map(|(_, c)| c.clone()).unwrap_or_default();
                        views.push((view.into(), Part::Imported, c));
                    }
                }
            }
        }
        if views.is_empty() {
            return match vm.reload_stopped(stop.movie) {
                true => "the disc's movie is loaded in its place (its load served again)".into(),
                false => "its clips are off the display list, the disc's movie is loaded next time".into(),
            };
        }
        if views.iter().any(|(_, part, _)| *part == Part::Imported) {
            let keys: Vec<String> = importers(lib, stop.movie)
                .into_iter()
                .map(|m| format!("{}{}", crate::fs::FE_ROOT, lib.movie(m).path))
                .collect();
            lib.forget_movies(|k| keys.iter().any(|x| x == k));
        }
        let mut done = Vec::new();
        let mut served = false;
        for (view, part, clip) in views {
            let dropped = self.drop_subscribers(vm, lib, player, &clip);
            self.hud.view_gone(Some(&clip));
            if let Some(front) = self.fe.as_mut() {
                super::fe::raceresults::leaderboard_view_gone(front, Some(&clip));
            }
            let phase = self.view_phase(&view);
            let what = match plan(phase, part) {
                Plan::Nothing => "its load is still to come".to_string(),
                Plan::Serve => {
                    served = vm.reload_stopped(stop.movie);
                    "the load served again".to_string()
                }
                Plan::Reload { then_unload } => {
                    self.stops.begin(&view, then_unload);
                    let then = if then_unload { ", then unloaded as asked" } else { "" };
                    format!("loaded again through the framework{then}")
                }
            };
            done.push(format!("{view} ({phase:?}, {part:?}): {what}, {dropped} subscriptions under {clip} dropped"));
        }
        if !served {
            vm.drop_stopped_load(stop.movie);
        }
        format!("the disc's view comes back — {}", done.join("; "))
    }

    pub(super) fn stops_step(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player) {
        if self.stops.reboot_due() {
            return;
        }
        let loading = self.loading_views.clone();
        let ready = self.handler.is_some() && self.port.as_ref().is_none_or(|p| p.registered);
        for (event, view) in self.stops.step(ready, |v| loading.iter().any(|x| x == v)) {
            vm.game_event_hosted(lib, player, event, Value::str(&view), self.host());
            let what = if event == navev::LOAD_VIEW {
                self.loading_views.push(view.clone());
                "kNavLoadView"
            } else {
                "kNavUnloadView"
            };
            let why = if self.stops.in_turn(&view) {
                "the new stack's screen comes back"
            } else {
                "a stopped movie's view comes back"
            };
            self.stop_note(format!("ui: {what} {view} ({why})"));
        }
    }

    pub(super) fn stop_note(&mut self, line: String) {
        if let Some(fe) = self.fe.as_mut() {
            fe.note(&line);
        }
        self.stats.content_notices.push(line);
    }
}

fn drop_under(store: &mut DataStore, input: &mut InputProvider, container: &str) -> usize {
    let before = input.subscribers.len();
    input.subscribers.retain(|p| !under(p, container));
    store.retain_subscriptions(|p| !under(p, container)) + before - input.subscribers.len()
}

mod dimmer;
mod reboot;

#[cfg(test)]
mod tests;
