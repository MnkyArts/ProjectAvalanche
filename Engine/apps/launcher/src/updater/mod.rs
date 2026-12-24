pub mod net;
mod player;
pub mod start;
pub mod status;
#[cfg(ssx_update_test_server)]
pub mod test_run;
#[cfg(test)]
mod tests;
pub mod trust;
pub mod words;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui;
use ssx_core::layout::Layout;
use ssx_update::disk::{Files, Folder, Patient, Real};
use ssx_update::error::Error;
use ssx_update::fetch::{Times, Watch};
use ssx_update::journal::Change;
use ssx_update::judge::Offer;
use ssx_update::list::BuildList;
use ssx_update::lock::Lock;
use ssx_update::plan::Plan;
use ssx_update::pointer::Setup;
use ssx_update::types::{BuildId, Channel, Platform, Time, Version};
use ssx_update::updater::{Checked, Here, Host as _, Me, Progress, Target, Trust, Unreadable, Updater, unreadable};

use crate::jobs::Background;
use net::Web;
use player::Player;
pub use trust::IN_USE;

#[derive(Debug)]
pub struct Config {
    pub(crate) folder: Folder,
    pub(crate) trust: Trust,
    pub(crate) me: Me,
    player: Player,
}

impl Config {
    pub fn this() -> Result<Self, String> {
        if crate::update::managed_by_recomplauncher() {
            return Err("RecompLauncher installed Project Avalanche and installs its updates.".into());
        }
        let layout = Layout::this().as_ref().map_err(|e| format!("The launcher's own folder cannot be found: {e}."))?;
        let platform = Platform::this().ok_or("No version is published for this system.")?;
        let version = Version::parse(ssx_core::build::VERSION).ok_or("This launcher's version does not read.")?;
        Ok(Self {
            folder: Folder::new(layout.root(), platform),
            trust: trust::trust()?,
            me: Me { version, build: ssx_core::build::this().number(), built: trust::built() },
            player: Player::this(),
        })
    }

    pub(crate) fn updater<'a>(&'a self, net: &'a Web, files: &'a dyn Files) -> Updater<'a> {
        Updater {
            folder: &self.folder,
            disk: Patient::new(files),
            net,
            times: Times::default(),
            trust: &self.trust,
            me: self.me,
            pc: pc(),
        }
    }
}

pub fn signed_setup() -> Result<Setup, String> {
    let config = Config::this()?;
    let web = Web::new(config.trust.addresses)?;
    signed_setup_of(&config, &web)
}

fn signed_setup_of(config: &Config, web: &Web) -> Result<Setup, String> {
    let build = config.me.build.ok_or("A local build has no Setup.")?;
    let id = BuildId { version: config.me.version, build };
    let updater = config.updater(web, &Real);
    for channel in [Channel::Release, Channel::Candidate] {
        updater.check(Some(channel)).map_err(|e| words::of(&e).text)?;
    }
    setup_named(&updater.here().map_err(|e| words::of(&e).text)?, id)
}

fn setup_named(here: &Here, id: BuildId) -> Result<Setup, String> {
    if Updater::withdrawn(here, &id) {
        return Err(format!("Build {} was withdrawn: its Setup is not run.", id.build));
    }
    let named = [Channel::Release, Channel::Candidate].into_iter().filter_map(|channel| here.known.get(&channel));
    let mut of_this = named.map(|news| &news.pointer).filter(|pointer| pointer.id == id).peekable();
    if of_this.peek().is_none() {
        return Err(format!("No signed pointer names build {}, so its Setup cannot be checked.", id.build));
    }
    of_this
        .find_map(|pointer| pointer.setup)
        .ok_or_else(|| format!("The signed pointer of build {} names no Setup.", id.build))
}

pub fn pc() -> Time {
    let pc = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    Time(i64::try_from(pc).unwrap_or(i64::MAX))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    Folder,
    News(Option<Channel>),
    Repair,
    Back,
    Parts(BTreeMap<String, bool>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Update,
    Complete,
    Withdrawn,
    Switch,
    Repair,
    Back,
    Parts,
}

#[derive(Debug)]
pub struct Step {
    pub kind: Kind,
    pub target: Target,
    pub plan: Plan,
    pub label: Option<String>,
    pub notes: Option<String>,
    pub page: Option<url::Url>,
    pub since: Option<Time>,
    pub download: u64,
    pub space: u64,
    pub unreadable: Unreadable,
    pub copy: Option<u64>,
    pub withdrawn: bool,
    here: Here,
}

impl Step {
    pub fn id(&self) -> BuildId {
        self.target.list.id
    }

    pub fn offered(&self) -> bool {
        matches!(self.kind, Kind::Update | Kind::Complete | Kind::Withdrawn)
            && (!self.plan.nothing() || self.writes_a_list())
    }

    pub fn writes_a_list(&self) -> bool {
        self.here.installed.list != Some(ssx_update::types::Hash::of(&self.target.bytes))
    }
}

#[derive(Debug)]
pub struct Looked {
    pub here: Here,
    pub checked: Option<Checked>,
    pub step: Option<Arc<Step>>,
    pub ready: Option<Change>,
    pub problem: Option<Error>,
    pub parts: Vec<Part>,
    pub lacks: usize,
}

impl Looked {
    pub fn installed_pointer(&self) -> Option<&ssx_update::pointer::Pointer> {
        self.here.known.values().map(|news| &news.pointer).find(|pointer| pointer.id == self.here.installed.id)
    }
}

#[derive(Clone, Debug)]
pub struct Part {
    pub id: String,
    pub wanted: bool,
    pub bytes: u64,
}

fn optional_parts(updater: &Updater<'_>, here: &Here) -> Vec<Part> {
    let list = here.list.iter();
    let parts = list.flat_map(|list| list.parts.iter().filter(|part| !part.required).map(move |part| (list, part)));
    let bytes = |list: &BuildList, id: &str| list.files.iter().filter(|f| f.part == id).map(|f| f.size).sum();
    parts
        .map(|(list, part)| Part {
            id: part.id.clone(),
            wanted: updater.wants(here, list, part),
            bytes: bytes(list, &part.id),
        })
        .collect()
}

fn look(config: &Config, web: &Web, goal: &Goal) -> Result<Box<Looked>, Error> {
    let updater = config.updater(web, &Real);
    let here = updater.here()?;
    let ready = updater.work().staged_change().filter(|change| change.before.list == here.installed.list);
    let (parts, lacks) = (optional_parts(&updater, &here), updater.lacks(&here)?.len());
    let mut looked = Looked { here, checked: None, step: None, ready, problem: None, parts, lacks };
    let found = match goal {
        Goal::Folder => Ok(None),
        Goal::News(asked) => {
            let mut checked = updater.check(*asked)?;
            looked.here = updater.here()?;
            let found = news(&updater, &mut looked.here, &mut checked, *asked);
            looked.checked = Some(checked);
            found
        }
        Goal::Repair => updater.itself(&looked.here).map(|target| Some((Kind::Repair, target))),
        Goal::Back => updater.back(&looked.here).map(|target| Some((Kind::Back, target))),
        Goal::Parts(parts) => {
            looked.here.install.set_parts(parts);
            updater.itself(&looked.here).map(|target| Some((Kind::Parts, target)))
        }
    };
    let step =
        found.and_then(|found| found.map(|(kind, target)| step(config, &updater, &looked, kind, target)).transpose());
    match step {
        Ok(step) => looked.step = step.map(Arc::new),
        Err(why) if matches!(goal, Goal::News(_)) => looked.problem = Some(why),
        Err(why) => return Err(why),
    }
    Ok(Box::new(looked))
}

fn news(
    updater: &Updater<'_>,
    here: &mut Here,
    checked: &mut Checked,
    asked: Option<Channel>,
) -> Result<Option<(Kind, Target)>, Error> {
    let news = checked.judged.as_ref().and_then(|judged| judged.news.as_ref());
    let (Some(news), Some(offer)) = (news, checked.offer) else { return Ok(None) };
    let switches = asked.is_some() && asked != here.channel;
    let kind = match offer {
        Offer::Nothing if switches => {
            let lock = Lock::take(updater.folder)?;
            updater.set_channel(&lock, news.pointer.channel)?;
            *here = updater.here()?;
            return Ok(None);
        }
        Offer::Nothing => return Ok(None),
        _ if switches => Kind::Switch,
        Offer::Newer => return Ok(None),
        Offer::Update => Kind::Update,
        Offer::Complete => Kind::Complete,
        Offer::GoBack => Kind::Withdrawn,
    };
    if let Some(why) = checked.unwritten.take() {
        return Err(why);
    }
    Ok(Some((kind, updater.pointed(here, news)?)))
}

fn step(config: &Config, updater: &Updater<'_>, looked: &Looked, kind: Kind, target: Target) -> Result<Step, Error> {
    let here = looked.here.clone();
    let plan = updater.plan(&here, &target)?;
    let news = looked.checked.as_ref().and_then(|checked| checked.judged.as_ref()?.news.as_ref());
    let news = news.filter(|news| news.pointer.id == target.list.id);
    let pointer = news.map(|news| &news.pointer);
    Ok(Step {
        kind,
        label: pointer.map(|pointer| pointer.label.clone()),
        notes: pointer.and_then(|pointer| pointer.notes.clone()),
        page: pointer.and_then(|pointer| pointer.page.clone()),
        since: news.filter(|news| news.expired).map(|news| news.pointer.expires),
        download: plan.download(),
        space: plan.space(updater.folder),
        unreadable: unreadable(&target.list, &config.player.data(&target.list)),
        copy: config.player.copy_for(&target.list),
        withdrawn: Updater::withdrawn(&here, &target.list.id),
        plan,
        target,
        here,
    })
}

#[derive(Debug, Default)]
pub struct Shared {
    received: AtomicU64,
    download: AtomicU64,
    written: AtomicU64,
    stop: AtomicBool,
}

struct Waits<'a>(&'a Shared, &'a egui::Context);

impl Watch for Waits<'_> {
    fn stopped(&self) -> bool {
        self.0.stop.load(Ordering::Relaxed)
    }

    fn received(&self, bytes: u64) {
        self.0.received.fetch_add(bytes, Ordering::Relaxed);
        self.1.request_repaint_after(Duration::from_millis(100));
    }

    fn lost(&self, bytes: u64) {
        self.0.received.fetch_sub(bytes, Ordering::Relaxed);
    }
}

impl Progress for Waits<'_> {
    fn written(&self, bytes: u64) {
        self.0.written.fetch_add(bytes, Ordering::Relaxed);
        self.1.request_repaint_after(Duration::from_millis(100));
    }

    fn download(&self, bytes: u64) {
        self.0.download.store(bytes, Ordering::Relaxed);
    }
}

fn prepare(config: &Config, web: &Web, step: &Step, waits: &Waits<'_>) -> Result<Change, Error> {
    let updater = config.updater(web, &Real);
    if let Some(need) = step.copy {
        let app = config.player.folder();
        let free = ssx_files::free_space(app).map_err(std::io::Error::from)?;
        if free < need {
            return Err(Error::Space { need, free });
        }
    }
    let lock = Lock::take(updater.folder)?;
    updater.prepare(&lock, &step.here, &step.target, &step.plan, waits)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ends {
    Restart,
    Exit,
}

pub enum Installed {
    Restart,
    ByHelper,
    Here,
}

pub enum Work {
    Rest,
    Looking { goal: Goal, job: Background<Result<Box<Looked>, Error>> },
    Preparing { step: Arc<Step>, shared: Arc<Shared>, web: Web, job: Background<Result<Change, Error>> },
    Installing(Background<Result<Installed, Error>>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reached {
    pub received: u64,
    pub download: u64,
    pub fraction: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    Paused,
    Failed(words::Told),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Installing {
    pub id: BuildId,
    pub restarts: bool,
}

pub struct Updates {
    config: Result<Arc<Config>, String>,
    pub work: Work,
    pub looked: Option<Box<Looked>>,
    pub ready: Option<Change>,
    pub told: Option<words::Told>,
    pub parts: BTreeMap<String, bool>,
    pub pick: Option<Channel>,
    pub confirm: Option<Arc<Step>>,
    pub ended: Option<Ended>,
    pub installing: Option<Installing>,
}

impl Updates {
    pub fn new(ctx: &egui::Context, ask: bool) -> Self {
        let mut updates = Self {
            config: Config::this().map(Arc::new),
            work: Work::Rest,
            looked: None,
            ready: None,
            told: start::said_by_the_helper(),
            parts: BTreeMap::new(),
            pick: None,
            confirm: None,
            ended: None,
            installing: None,
        };
        let told = updates.told.take();
        updates.look(ctx, if ask { Goal::News(None) } else { Goal::Folder });
        updates.told = told;
        updates
    }

    pub fn none(&self) -> Option<&str> {
        self.config.as_ref().err().map(String::as_str)
    }

    pub fn look(&mut self, ctx: &egui::Context, goal: Goal) {
        let (Ok(config), Work::Rest) = (&self.config, &self.work) else { return };
        let config = config.clone();
        self.told = None;
        let asks = goal.clone();
        let job = Background::spawn(ctx, move || {
            let web = Web::new(config.trust.addresses).map_err(Error::Refused)?;
            look(&config, &web, &asks)
        });
        self.work = Work::Looking { goal, job };
    }

    pub fn prepare(&mut self, ctx: &egui::Context) {
        let (Ok(config), Work::Rest) = (&self.config, &self.work) else { return };
        let Some(step) = self.looked.as_ref().and_then(|looked| looked.step.clone()) else { return };
        self.told = None;
        let web = match Web::new(config.trust.addresses) {
            Ok(web) => web,
            Err(why) => {
                self.told = Some(words::of(&Error::Refused(why)));
                return;
            }
        };
        self.ended = None;
        let shared = Arc::new(Shared { download: step.download.into(), ..Shared::default() });
        let job = {
            let (config, web, step, shared, ctx2) =
                (config.clone(), web.clone(), step.clone(), shared.clone(), ctx.clone());
            Background::spawn(ctx, move || prepare(&config, &web, &step, &Waits(&shared, &ctx2)))
        };
        self.work = Work::Preparing { step, shared, web, job };
    }

    pub fn pausing(&self) -> bool {
        matches!(&self.work, Work::Preparing { shared, .. } if shared.stop.load(Ordering::Relaxed))
    }

    pub fn pause(&mut self) {
        if let Work::Preparing { shared, web, .. } = &self.work {
            shared.stop.store(true, Ordering::Relaxed);
            web.stop();
        }
    }

    pub fn reached(&self) -> Option<Reached> {
        let Work::Preparing { step, shared, .. } = &self.work else { return None };
        let [received, download, written] =
            [&shared.received, &shared.download, &shared.written].map(|of| of.load(Ordering::Relaxed));
        let write = step.plan.all().map(|comes| comes.file.size).sum::<u64>();
        let (done, all) = (received * 8 + written, download * 8 + write);
        Some(Reached { received, download, fraction: done as f32 / all.max(1) as f32 })
    }

    pub fn discard(&mut self, ctx: &egui::Context) {
        let (Ok(config), Work::Rest, Some(_)) = (&self.config, &self.work, self.ready.take()) else { return };
        let config = config.clone();
        let goal = Goal::Folder;
        let job = Background::spawn(ctx, move || {
            let web = Web::new(config.trust.addresses).map_err(Error::Refused)?;
            let updater = config.updater(&web, &Real);
            updater.discard(&Lock::take(updater.folder)?)?;
            look(&config, &web, &Goal::Folder)
        });
        self.work = Work::Looking { goal, job };
    }

    pub fn busy(&self) -> bool {
        #[cfg(ssx_update_test_server)]
        if test_run::waits() {
            return true;
        }
        matches!(self.work, Work::Looking { .. } | Work::Installing(_))
    }

    pub fn lacks_part(&self, id: &str) -> bool {
        self.looked.iter().flat_map(|looked| &looked.parts).any(|part| part.id == id && !part.wanted)
    }

    pub fn install(&mut self, ctx: &egui::Context) {
        let (Ok(config), Work::Rest, Some(change)) = (&self.config, &self.work, self.ready.take()) else { return };
        self.told = None;
        self.ended = None;
        self.installing = Some(Installing { id: change.after.id, restarts: change.launcher.is_some() });
        let config = config.clone();
        self.work = Work::Installing(Background::spawn(ctx, move || start::install(&config, &change)));
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Ends> {
        let done = match &self.work {
            Work::Rest => return None,
            Work::Looking { job, .. } => job.take().map(Done::Looked),
            Work::Preparing { job, .. } => job.take().map(Done::Prepared),
            Work::Installing(job) => job.take().map(Done::Installed),
        };
        let Some(done) = done else {
            ctx.request_repaint_after(Duration::from_millis(250));
            return None;
        };
        let work = std::mem::replace(&mut self.work, Work::Rest);
        let failed = |why: Error| {
            ssx_core::eprintln!("update: {why}");
            Some(words::of(&why))
        };
        match done {
            Done::Looked(Ok(looked)) => {
                if let Some(checked) = &looked.checked {
                    checked.refused.iter().for_each(|why| ssx_core::eprintln!("update: {why}"));
                }
                if let Work::Looking { goal, .. } = work {
                    self.told = words::looked(&goal, &looked).or(self.told.take());
                }
                self.ready = looked.ready.clone();
                self.parts = looked.parts.iter().map(|part| (part.id.clone(), part.wanted)).collect();
                self.pick = None;
                self.looked = Some(looked);
            }
            Done::Prepared(Ok(change)) => self.ready = Some(change),
            Done::Prepared(Err(why)) => {
                let gone = matches!(why, Error::Download { .. });
                let own =
                    matches!(&work, Work::Preparing { step, .. } if matches!(step.kind, Kind::Repair | Kind::Parts));
                let paused = matches!(why, Error::Stopped);
                let told = failed(why);
                if gone && own {
                    self.look(ctx, Goal::News(None));
                }
                self.ended = match (&told, paused) {
                    (_, true) => Some(Ended::Paused),
                    (Some(told), false) => Some(Ended::Failed(told.clone())),
                    (None, false) => None,
                };
                self.told = told;
            }
            Done::Installed(Ok(Installed::Restart)) => return Some(Ends::Restart),
            Done::Installed(Ok(Installed::ByHelper)) => return Some(Ends::Exit),
            Done::Installed(Ok(Installed::Here)) => {
                self.installing = None;
                self.look(ctx, Goal::Folder);
                self.told = Some(words::installed());
            }
            Done::Installed(Err(why)) => {
                self.installing = None;
                self.told = failed(why);
                self.ended = self.told.clone().map(Ended::Failed);
            }
            Done::Looked(Err(why)) => self.told = failed(why),
        }
        None
    }

    pub fn changing(&self) -> bool {
        matches!(self.work, Work::Installing(_))
    }
}

enum Done {
    Looked(Result<Box<Looked>, Error>),
    Prepared(Result<Change, Error>),
    Installed(Result<Installed, Error>),
}
