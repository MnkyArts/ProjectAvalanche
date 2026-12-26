pub mod catalogue;
pub mod content;
#[cfg(test)]
mod content_tests;
#[cfg(test)]
mod dependency_tests;
pub mod descriptions;
#[cfg(test)]
mod descriptions_tests;
pub mod dime;
mod fifastore;
pub mod installed;
pub mod mainmenu;
pub mod moneypack;
pub mod offer;
pub mod pass;
#[cfg(test)]
mod pass_tests;
mod reader;
#[cfg(test)]
mod reader_tests;
pub mod sort;
#[cfg(test)]
mod tests;
pub mod transaction;

use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::Localization;
use content::TYPE_CONSUMABLE;
use dime::{Answer, Dime};
use transaction::{Post, Transaction, UNIT};

pub const EVENT_STORE: u32 = 0xDEA1_5000;
pub const EVENT_CATALOGUE: u32 = 0xDEA1_5001;
pub const EVENT_RESCAN: u32 = 0xDEA1_5003;
pub const STORE_CHANGED: u32 = 0xEAE4_E621;
pub const DROP_DB_REBUILD: u32 = 0xE8A4_902F;
pub const AUTHENTICATED: i32 = 6;
pub const SCAN_INTERVAL: i32 = 300;
pub const PACKS: &str = "TXT_MP_PACKS";
pub const ALL_PACKS: &str = "TXT_MP_ALL_PACKS";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Purchase,
    Refresh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    DlcTask,
    Post(u32),
}

#[derive(Debug, Default)]
pub struct Economy {
    pub dime: Dime,
    pub scan_count: i32,
    pub dlc_armed: bool,
    pub load_due: bool,
    pub pass: pass::Pass,
    pub gate: bool,
    pub status: i32,
    pub transaction: Transaction,
    op: Option<Op>,
    pub packs: moneypack::MoneyPacks,
    pub offers: offer::OfferOps,
}

pub struct Cx<'a> {
    pub user: i32,
    pub persona: String,
    pub loc: &'a mut Localization,
}

impl<'a> Cx<'a> {
    pub fn of(
        values: &crate::game::values::UiValues,
        ridernet: &dyn crate::game::ridernet::RiderNet,
        loc: &'a mut Localization,
    ) -> Self {
        let user = values.int(crate::game::fe::pads::USER_CONTROLLER_ID);
        let persona = ridernet.me().map(|me| me.name.as_str().to_owned()).unwrap_or_default();
        Cx { user, persona, loc }
    }
}

impl Economy {
    pub fn new(dime: Dime) -> Self {
        Economy { dime, ..Default::default() }
    }

    pub fn state_changed(&mut self, status: i32) {
        self.status = status;
        self.gate = status == AUTHENTICATED;
        if !self.gate {
            self.transaction.reset();
        }
    }

    pub fn store_event(&mut self, id: u32) -> Vec<Effect> {
        match id {
            EVENT_RESCAN => {
                self.scan_count = 0;
                Vec::new()
            }
            EVENT_CATALOGUE if self.dlc_armed => {
                vec![Effect::DlcTask, Effect::Post(DROP_DB_REBUILD), Effect::Post(STORE_CHANGED)]
            }
            EVENT_STORE | EVENT_CATALOGUE => vec![Effect::Post(STORE_CHANGED)],
            _ => Vec::new(),
        }
    }
}

// PORT(choice): the DLC task (0x8249C000 → 0x82529CA0, `DlcTask_Step` 0x8252A600) re-reads the Xbox's content
// packages at run time; the port mounts its DLC once at start (its content roots) and has no Xbox content
// enumeration, so the task answers 0, a compare that finds no package newer than the mounted ones
// (`DlcManager_AddBig` 0x825639B0 returns 2 only for manager +0x2D8 below a package's mountversion).
pub fn dlc_task() -> u32 {
    0
}

pub fn deliver(fe: &mut FrontEnd, cache: &EventCache, loc: &mut Localization, id: u32) {
    for effect in fe.economy.store_event(id) {
        match effect {
            Effect::DlcTask => {
                let status = dlc_task();
                fe.note(format!("{id:#X} → 0x8249DC30: the DLC task 0x8249C000 (no closure) answered {status}"));
            }
            Effect::Post(DROP_DB_REBUILD) => {
                let note = match crate::game::drop_db::controller_rebuild(fe, cache) {
                    Some(flagged) => format!(
                        "{id:#X} → 0x8249DC30: message 0xE8A4902F → 0x824F1980: the drop database rebuilt ({} \
                         records), {flagged} drops flagged (0x89D02FA4) to Profile_UnlockDrop",
                        fe.drop_db.len()
                    ),
                    None => format!("{id:#X} → 0x8249DC30: message 0xE8A4902F, no globe entity"),
                };
                fe.note(note);
            }
            Effect::Post(STORE_CHANGED) => {
                let FrontEnd { feed, economy, signin, .. } = fe;
                let content = &economy.dime.content;
                let note =
                    crate::game::activity::store_changed(&mut feed.sponsored, content, loc, &mut signin.licensed);
                fe.note(format!("{id:#X} → 0x8249DC30: message 0xEAE4E621 → 0x82457D60: {note}"));
            }
            Effect::Post(other) => fe.note(format!("{id:#X} → 0x8249DC30: message {other:#X}")),
        }
    }
}

fn post(fe: &mut FrontEnd, cache: &EventCache, cx: &mut Cx<'_>, why: &str, events: Vec<pass::Event>) {
    for note in std::mem::take(&mut fe.economy.dime.notes) {
        fe.note(note);
    }
    for pass::Event { id, value } in events {
        if id == pass::CATALOGUE_LOADED {
            fe.note(format!("DIME's pass ({why}): {id:#X} {{{value}}}: no listener registers the id"));
            continue;
        }
        if id == pass::STATE_CHANGED && value != pass::SCAN_CONTENT {
            fe.note(format!(
                "DIME's pass ({why}): {id:#X} {{{value}}} → DoNotifyDimeStateChange: nothing (0x83136414)"
            ));
            continue;
        }
        if id == pass::STATE_CHANGED {
            let content::CartCleared { result, user } = fe.economy.dime.clear_cart(cx.user);
            fe.note(format!(
                "DIME's pass ({why}): {id:#X} {{{value}}} → DoNotifyDimeStateChange: ClearCart (0x83130F58) for user \
                 {user}: {result}"
            ));
            continue;
        }
        fe.economy.dime.update_content(cx.user, &cx.persona);
        fe.note(format!("DIME's pass ({why}): {id:#X} {{{value}}}"));
        deliver(fe, cache, cx.loc, id);
    }
}

// PORT(choice): the descriptions are written after the pass's store events. On the console the DIME thread posted its
// pass right after the parse's 0xD14DE001, while the loader still had to take the 0xDEA14000 from the store's queue,
// open the file (state 6) and see it read on a later tick of the operation queue (state 7, 0x825280D0) before its
// 0xDEA10001 reached DIME slot +0xC0: two threads, in the order a console's timing gave them.
pub fn load(fe: &mut FrontEnd, cache: &EventCache, cx: &mut Cx<'_>, signed_in: bool) {
    fe.economy.load_due = false;
    let Economy { pass, dime, .. } = &mut fe.economy;
    let file = dime.file;
    let ready = pass.rest != pass::Rest::Initial;
    dime.answer = None;
    let events = pass.load(&mut || dime.load(ready), signed_in);
    let answer = dime.answer;
    if !file {
        fe.note("0x8249BE40: the catalogue loader read no dimecfg.xml (its state 10, +0x60 1): no pass");
    }
    let catalogue = events.iter().any(|e| e.id == EVENT_CATALOGUE);
    post(fe, cache, cx, "the catalogue load", events);
    for note in std::mem::take(&mut fe.economy.dime.notes) {
        fe.note(note);
    }
    if answer != Some(0) {
        return;
    }
    let described = fe.economy.dime.describe(crate::game::locale::Indices::of(cx.loc.language).b());
    for note in std::mem::take(&mut fe.economy.dime.notes) {
        fe.note(note);
    }
    if !described {
        return;
    }
    if catalogue {
        fe.note("0x825281A0 (state 8): the loader had its 0xDEA15001 (+0x64): no request");
    } else {
        let done = fe.economy.pass.refresh_request();
        fe.note(format!("0x825281A0 (state 8): no 0xDEA15001 during the load: 0xDEA10002 → 0x83136140: {done:?}"));
    }
}

// PORT(choice): of the pump's four notification classes (0x82906D54…0x82906E6C) the port has no XN_LIVE_CONTENTINSTALLED
// (0x2000007, machine message 5 `CONTENT_INSTALLED_EVENT`) and no XN_SYS_STORAGEDEVICESCHANGED (0xB, message 6
// `STORAGE_DEVICE_CHANGED_EVENT`): it mounts its DLC packages once at its start and reads one file system, so nothing
// installs content or adds a device while it runs. On the console each re-entered state 2 from states 5 and 6, a pass.
pub fn session(
    fe: &mut FrontEnd,
    cache: &EventCache,
    cx: &mut Cx<'_>,
    link: crate::game::ridernet::Link,
    changed: bool,
) {
    let signed_in = crate::game::signin::glue::live_bit(link);
    let e = &mut fe.economy;
    e.pass.observe(signed_in, link == crate::game::ridernet::Link::Connected);
    if changed {
        let Economy { pass, dime, .. } = e;
        let events = pass.user_changed(&mut || dime.scan(), signed_in);
        post(fe, cache, cx, "USER_CHANGED_EVENT", events);
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    for note in std::mem::take(&mut fe.economy.dime.notes) {
        fe.note(note);
    }
    let mut notes = Vec::new();
    let online = crate::game::signin::status::platform_tags(env.ridernet.link()).0;
    fe.economy.step_offers(online, &mut notes);
    for note in notes {
        fe.note(note);
    }
    let signed_in = crate::game::signin::glue::live_bit(env.ridernet.link());
    let Economy { pass, dime, .. } = &mut fe.economy;
    let events = pass.update(&mut || dime.scan(), signed_in);
    let mut cx = Cx::of(env.values, &*env.ridernet, env.loc);
    post(fe, env.live_events.0, &mut cx, "DIME's tick", events);
    fe.economy.transaction.poll(env.ridernet.online(), &mut fe.profile, env.values);
    while let Some(answer) = fe.economy.dime.answers.pop_front() {
        on_answer(fe, env, answer);
    }
    let mut posts = Vec::new();
    if fe.economy.gate {
        let e = &mut fe.economy;
        e.scan_count = e.scan_count.wrapping_sub(1);
        if e.scan_count <= 0 && e.transaction.state() == 0 {
            e.scan_count = SCAN_INTERVAL;
            scan(e, env, &mut posts);
        }
        posts.extend(e.transaction.step(env.ridernet.online(), &mut e.dime, &mut fe.profile, env.values));
    }
    for note in std::mem::take(&mut fe.economy.transaction.notes) {
        fe.note(note);
    }
    for Post::MoneyPack { value, code } in posts {
        moneypack::result(fe, env, value, code);
    }
}

fn scan(e: &mut Economy, env: &mut FeEnv, posts: &mut Vec<Post>) {
    let due: Vec<u32> = e
        .dime
        .category_records(ALL_PACKS)
        .into_iter()
        .filter(|r| r.kind == TYPE_CONSUMABLE && r.count > 0)
        .map(|r| r.id)
        .collect();
    for id in due {
        posts.extend(start(e, env, id));
    }
}

fn start(e: &mut Economy, env: &mut FeEnv, id: u32) -> Option<Post> {
    // PORT(choice): an id with no record ends here with nothing posted (the port's DIME only names its own records);
    // 0x831313D8 has no miss result, so the console read the word past the map's end.
    let record = e.dime.record(id)?;
    if record.kind != TYPE_CONSUMABLE {
        return None;
    }
    if record.count == 0 {
        return Some(Post::MoneyPack { value: 0, code: 9 });
    }
    let count = i32::try_from(record.count).unwrap_or(i32::MAX);
    e.transaction.start(env.ridernet.online(), id, count, count, UNIT);
    None
}

fn on_answer(fe: &mut FrontEnd, env: &mut FeEnv, answer: Answer) {
    let offers = fe.economy.offers_answer(&answer);
    match answer {
        Answer::Purchase { code, id } if fe.economy.op == Some(Op::Purchase) => {
            fe.economy.op = None;
            fe.note(format!("0xDEA14006 {{{code}, {id:#x}}}"));
            if code != 0 {
                moneypack::result(fe, env, 0, 1);
                return;
            }
            if !crate::game::signin::status::platform_tags(env.ridernet.link()).0 {
                moneypack::result(fe, env, 0, 1);
                return;
            }
            fe.economy.op = Some(Op::Refresh);
            fe.economy.dime.refresh();
        }
        Answer::Refresh { code, ids } if fe.economy.op == Some(Op::Refresh) => {
            fe.economy.op = None;
            fe.note(format!("0xDEA14004 {{{code}, {ids:x?}}}"));
            match (code, ids.first()) {
                (0, Some(&first)) => {
                    let post = start(&mut fe.economy, env, first);
                    if let Some(Post::MoneyPack { value, code }) = post {
                        moneypack::result(fe, env, value, code);
                    }
                }
                // PORT(choice): a code 0 with no id ends with nothing posted (the port's DIME never answers one);
                // 0x82394A54 read the first id without testing the count.
                (0, None) => fe.note("0xDEA14004: code 0 without an id"),
                (1, _) => moneypack::result(fe, env, 0, 5),
                _ => moneypack::result(fe, env, 0, 1),
            }
        }
        Answer::Consume { result } => fe.economy.transaction.on_consume(result),
        Answer::CartCleared(content::CartCleared { result, user }) => {
            fe.note(format!("{:#X} {{{result}, {user}}}: no listener registers the id", content::CART_CLEARED));
        }
        _ if offers => {}
        other => fe.note(format!("store answer {other:?} with no op waiting for it")),
    }
}

pub fn select(fe: &mut FrontEnd, env: &mut FeEnv, data: i32) {
    moneypack::waiting_popup(fe);
    if data < 0 {
        moneypack::result(fe, env, 0, 6);
        return;
    }
    fe.economy.op = Some(Op::Purchase);
    let user = env.values.int(crate::game::fe::pads::USER_CONTROLLER_ID);
    fe.economy.dime.clear_cart(user);
    fe.economy.dime.purchase(data as u32, user);
}
