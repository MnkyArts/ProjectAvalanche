use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::Arc;

use bevy::prelude::*;
use ssx_assets::career::profile::made::MadeTexture;
use ssx_assets::career::profile::ops::ItemRef;
use ssx_assets::career::switches;
use ssx_assets::content::GameContent;
use ssx_assets::content::characters::DiscRiders;
use ssx_content::ContentId;
use ssx_content::item::ItemId;
use ssx_content::item::copies;
use ssx_content::item::generated::GeneratedId;
use ssx_content::item::look::{ItemLook, ItemMask};
use ssx_script::host::game::GameFrame;
use ssx_script::host::game::career::{CareerDone, CareerOp, CareerOrder, CareerOrders, MAX_REASON, Named};
use ssx_script::host::game::items::{ItemSpec, LookSpec, MaskSpec, TextureSpec};
use ssx_ui::game::fe::equipment::package as pkg;
use ssx_ui::game::fe::{FeEnv, FrontEnd};

use super::Level2;
use crate::script::ScriptBridge;

mod items;

struct Pending {
    package: String,
    id: u64,
    name: &'static str,
    finish: Finish,
    dropped: bool,
}

enum Finish {
    Create(Box<pkg::MadeOrder>),
    Update { id: ItemId, title: Option<String>, textures: bool, look: Option<Option<ItemLook>> },
}

#[derive(Default)]
pub(in crate::script) struct Career {
    writes: VecDeque<CareerOrder>,
    done: Vec<CareerDone>,
    job: Option<Pending>,
    worker: items::Worker,
}

impl Career {
    pub(in crate::script) fn take(&mut self, o: &mut CareerOrders) {
        if let Some(rules) = o.rules.take() {
            let by: Vec<String> = rules.by.iter().map(|(n, p)| format!("{n} by {p}")).collect();
            info!("scripts: the rule switches: {:?} ({})", rules.switches, by.join(", "));
            switches::set_session(rules);
        }
        self.writes.extend(o.writes.drain(..));
    }

    pub(in crate::script) fn clear(&mut self) {
        self.writes.clear();
        self.done.clear();
        if let Some(p) = &mut self.job {
            p.dropped = true;
        }
        if switches::session() != switches::SessionRules::OFF {
            info!("scripts: the rule switches are off (the scripts are gone)");
            switches::set_session(switches::SessionRules::OFF);
        }
    }

    pub(super) fn fill(&mut self, f: &mut GameFrame) {
        f.career = std::mem::take(&mut self.done);
    }
}

// PORT(choice): the classic riders of the DLC (`dlc…` in the career data) have no id in the disc's index, their records
// naming files only the DLC has, so the scripts know each by one made of its career name (`ssx:character/dlcmac`). The
// console has no scripts.
pub(super) fn retro_ids(db: &ssx_assets::career::CareerDb, disc: Option<&DiscRiders>) -> BTreeMap<u32, ContentId> {
    db.riders
        .iter()
        .filter(|r| disc.and_then(|d| d.id_of(ssx_content::Kind::Character, r.key)).is_none())
        .filter_map(|r| {
            let name =
                [&r.name, &r.portrait].into_iter().map(|n| n.to_ascii_lowercase()).find(|n| n.starts_with("dlc"))?;
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            format!("ssx:character/{name}").parse::<ContentId>().ok().map(|id| (r.key, id))
        })
        .collect()
}

struct Keys {
    disc: Option<Arc<DiscRiders>>,
    added: BTreeMap<u32, ContentId>,
}

impl Keys {
    fn of(content: &GameContent, career: Option<&ssx_assets::career::CareerDb>) -> Keys {
        let disc = content.disc_riders_ready();
        let mut added = content.added_by_key();
        if let Some(db) = career {
            for (k, id) in retro_ids(db, disc.as_deref()) {
                added.entry(k).or_insert(id);
            }
        }
        Keys { disc, added }
    }

    fn key(&self, id: &ContentId) -> Result<u32, String> {
        if let Some((&k, _)) = self.added.iter().find(|(_, v)| *v == id) {
            return Ok(k);
        }
        let Some(disc) = self.disc.as_ref() else {
            return Err(
                "the disc's riders and items are not indexed yet (career.getProfile is nil until they are)".into()
            );
        };
        disc.by_key
            .iter()
            .find(|(_, v)| *v == id)
            .map(|(&(_, k), _)| k)
            .ok_or_else(|| format!("{id}: no such rider or item"))
    }

    fn name(&self, key: u32) -> Option<String> {
        if let Some(id) = self.added.get(&key) {
            return Some(id.to_string());
        }
        self.disc.as_ref()?.by_key.iter().find(|((_, k), _)| *k == key).map(|(_, id)| id.to_string())
    }

    fn rider(&self, id: Option<&ContentId>) -> Result<u32, String> {
        id.map_or(Ok(0), |id| self.key(id))
    }
}

fn generated_ref(fe: &FrontEnd, g: GeneratedId) -> Result<ItemRef, String> {
    let key = g.key();
    if let Some((id, _)) = fe.profile.made_of_row(key) {
        return Err(format!("{g} is the item {id}: name it by that id"));
    }
    let store = fe.equipment.inv.as_ref().map(|i| &i.store);
    let made = store.and_then(|s| s.stock.iter().flatten().find(|o| o.id == key)).and_then(|o| o.made.as_ref());
    if let Some(id) = made {
        return Err(format!("{g} is the offer of the item {id}: name it by that id"));
    }
    Ok(ItemRef { key, src: 1 })
}

fn write(fe: &mut FrontEnd, env: &mut FeEnv, keys: &Keys, o: &CareerOrder) -> Result<Option<i64>, String> {
    let by = o.package.as_str();
    let name = |k: u32| keys.name(k);
    let e = |e: pkg::PackageError| e.named(&name);
    let named = |fe: &FrontEnd, n: &Named, offer: bool| match n {
        Named::Content(id) => keys.key(id).map(|key| ItemRef { key, src: 0 }),
        Named::Item(id) => pkg::made_ref(fe, id, offer).map_err(e),
        Named::Generated(g) => generated_ref(fe, *g),
    };
    let reason = |n: &Named, err: pkg::PackageError| match n {
        Named::Item(id) => pkg::made_reason(id, err, &name).named(&name),
        Named::Content(_) => err.named(&name),
        Named::Generated(g) => err.named(&|k: u32| if k == g.key() { Some(g.to_string()) } else { name(k) }),
    };
    match &o.op {
        CareerOp::SetCredits(v) => pkg::set_credits(fe, env, *v, by).map(|_| Some(fe.profile.credits())).map_err(e),
        CareerOp::AddCredits(v) => pkg::add_credits(fe, env, *v, by).map(Some).map_err(e),
        CareerOp::SetRiderXp { rider, xp } => {
            pkg::set_rider_xp(fe, keys.rider(rider.as_ref())?, *xp, by).map(Some).map_err(e)
        }
        CareerOp::SetRiderLevel { rider, level } => {
            pkg::set_rider_level(fe, keys.rider(rider.as_ref())?, *level, by).map(Some).map_err(e)
        }
        CareerOp::Grant(Named::Content(id)) => pkg::grant(fe, keys.key(id)?, by).map(|_| None).map_err(e),
        CareerOp::Grant(Named::Item(id)) => pkg::grant_made(fe, id, by).map(|_| None).map_err(e),
        CareerOp::Grant(Named::Generated(g)) => Err(format!("{g}: a generated item is not granted (buy its offer)")),
        CareerOp::Remove(n) => {
            let item = named(fe, n, false)?;
            pkg::remove(fe, item, by).map(|_| None).map_err(|err| reason(n, err))
        }
        CareerOp::Equip { item, slot } => {
            let r = named(fe, item, false)?;
            pkg::equip(fe, env, r, *slot, by).map(|()| None).map_err(|err| reason(item, err))
        }
        CareerOp::Buy(n) => {
            let item = named(fe, n, true)?;
            pkg::buy(fe, env, item, by).map(Some).map_err(|err| reason(n, err))
        }
        CareerOp::Sell(n) => {
            let item = named(fe, n, false)?;
            pkg::sell(fe, env, item, by).map(Some).map_err(|err| reason(n, err))
        }
        CareerOp::BuyLevel { rider } => pkg::buy_level(fe, env, keys.rider(rider.as_ref())?, by).map(Some).map_err(e),
        CareerOp::CreateItem(spec) => {
            let order = made_order(fe, keys, spec)?;
            pkg::create_item(fe, env, order, by).map(|()| None).map_err(e)
        }
        CareerOp::UpdateItem(u) => {
            let change = pkg::ItemChange {
                title: u.title.clone(),
                textures: u.textures.as_ref().map(|_| Vec::new()),
                look: u.look.as_ref().map(|l| l.as_ref().map(items::look_of)),
            };
            pkg::update_item(fe, &u.id, change, by).map(|()| None).map_err(e)
        }
        CareerOp::RemoveMade(id) => pkg::remove_item(fe, env, id, by).map(|_| None).map_err(e),
        CareerOp::OfferItem(id) => pkg::offer_item(fe, env, id, by).map(|_| None).map_err(e),
        CareerOp::Restock(requests) => {
            let orders = requests
                .iter()
                .map(|r| {
                    let design = r.base.as_ref().map(|b| keys.key(b)).transpose()?;
                    Ok(pkg::RestockOrder {
                        kind: usize::try_from(r.kind).map_err(|_| format!("kind {} is not a store kind", r.kind))?,
                        rarity: r.rarity,
                        level: r.level,
                        slot: r.slot,
                        rider: keys.rider(r.rider.as_ref())?,
                        design: design.map(|base_key| pkg::Design { base_key, stats: r.stats.clone() }),
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            pkg::restock(fe, env, &orders, by).map(Some).map_err(e)
        }
    }
}

fn made_order(fe: &FrontEnd, keys: &Keys, spec: &ItemSpec) -> Result<pkg::MadeOrder, String> {
    let base_key = keys.key(&spec.base)?;
    pkg::base_of(fe, base_key).map_err(|e| e.named(&|k| keys.name(k)))?;
    Ok(pkg::MadeOrder {
        id: spec.id.clone(),
        base: spec.base.clone(),
        base_key,
        title: spec.title.clone(),
        rarity: spec.rarity,
        level: spec.level,
        stats: spec.stats.clone(),
        rider: keys.rider(spec.rider.as_ref())?,
        textures: Vec::new(),
        look: spec.look.as_ref().map(items::look_of),
    })
}

fn copies_of(op: &CareerOp) -> Option<(&[TextureSpec], &[MaskSpec])> {
    fn masks(l: Option<&LookSpec>) -> &[MaskSpec] {
        l.map_or(&[], |l| l.masks.as_slice())
    }
    match op {
        CareerOp::CreateItem(s) => Some((s.textures.as_slice(), masks(s.look.as_ref()))),
        CareerOp::UpdateItem(u) => {
            Some((u.textures.as_deref().unwrap_or_default(), masks(u.look.as_ref().and_then(Option::as_ref))))
        }
        _ => None,
    }
    .filter(|(t, m)| !t.is_empty() || !m.is_empty())
}

fn prepare(
    fe: &FrontEnd,
    keys: &Keys,
    views: &super::view::Views,
    content: &Arc<GameContent>,
    save: Option<&Path>,
    o: &CareerOrder,
    (textures, masks): (&[TextureSpec], &[MaskSpec]),
) -> Result<(items::Job, Finish), String> {
    let save = save.ok_or("the profile is not kept in a file: an item's textures are kept beside the save")?;
    let (base, item, finish) = match &o.op {
        CareerOp::CreateItem(spec) => {
            if fe.profile.made.contains_key(&spec.id) {
                return Err(format!("{} exists", spec.id));
            }
            let order = made_order(fe, keys, spec)?;
            (spec.base.clone(), spec.id.clone(), Finish::Create(Box::new(order)))
        }
        CareerOp::UpdateItem(u) => {
            let m = fe.profile.made.get(&u.id).ok_or_else(|| format!("{}: no such item", u.id))?;
            let finish = Finish::Update {
                id: u.id.clone(),
                title: u.title.clone(),
                textures: u.textures.is_some(),
                look: u.look.as_ref().map(|l| l.as_ref().map(items::look_of)),
            };
            (m.base.clone(), u.id.clone(), finish)
        }
        _ => return Err("not an item's textures".into()),
    };
    let b = pkg::base_of(fe, keys.key(&base)?).map_err(|e| e.named(&|k| keys.name(k)))?;
    let rider = (b.rider != 0).then(|| fe.career.riders.iter().find(|r| r.key == b.rider)).flatten();
    let rider = rider.map_or(ssx_assets::character::DEFAULT_CHARACTER.to_string(), |r| r.name.clone());
    let look = items::BaseLook { rider, slot: b.slot, descriptions: b.descriptions };
    let asked = items::asked(views, &o.package, textures, masks)?;
    let (package_named, profile_named) = items::named_copies(&fe.profile.made, &item, &o.package);
    let job = items::Job {
        content: content.clone(),
        folder: copies::folder_of(save),
        base,
        look,
        asked,
        package_named,
        profile_named,
    };
    Ok((job, finish))
}

fn finish(
    fe: &mut FrontEnd,
    env: &mut FeEnv,
    keys: &Keys,
    by: &str,
    f: Finish,
    (textures, masks): (Vec<MadeTexture>, Vec<ItemMask>),
) -> Result<(), String> {
    let e = |e: pkg::PackageError| e.named(&|k| keys.name(k));
    match f {
        Finish::Create(mut order) => {
            order.textures = textures;
            order.look = items::with_masks(order.look.take(), masks);
            pkg::create_item(fe, env, *order, by).map_err(e)
        }
        Finish::Update { id, title, textures: given, look } => {
            let change = pkg::ItemChange {
                title,
                textures: given.then_some(textures),
                look: look.map(|l| items::with_masks(l, masks)),
            };
            pkg::update_item(fe, &id, change, by).map_err(e)
        }
    }
}

pub(in crate::script) fn run(
    mut l2: ResMut<Level2>,
    mut ui: ResMut<crate::shell::game_mode::GameUiRes>,
    live: Option<Res<crate::shell::live::LiveSession>>,
    bridge: Res<ScriptBridge>,
    save: Option<Res<super::files::PlayedSave>>,
) {
    let l2 = &mut *l2;
    if l2.career.writes.is_empty() && l2.career.job.is_none() {
        return;
    }
    let keys = Keys::of(&bridge.content, ui.0.fe.as_ref().map(|fe| &fe.career));
    let save = save.as_deref().map(|s| s.0.as_path());
    let mut items_changed = false;
    if let Some(copied) = l2.career.worker.poll()
        && let Some(p) = l2.career.job.take()
    {
        let mut outcome = Err("there is no front end (no profile)".to_string());
        let mut written = copied.written;
        match copied.textures {
            Err(why) => outcome = Err(why),
            Ok(_) if p.dropped => outcome = Err("the package's scripts are gone".into()),
            Ok(_) if live.is_some() => outcome = Err("the profile is not changed in a network session".into()),
            Ok(copies) => ui.0.fe_call(|fe, env| outcome = finish(fe, env, &keys, &p.package, p.finish, copies)),
        }
        if outcome.is_ok() {
            items_changed = true;
            written.clear();
        }
        if !written.is_empty()
            && let Some(fe) = ui.0.fe.as_mut()
        {
            fe.profile.released_copies.extend(written);
        }
        if !p.dropped {
            report(&mut l2.career.done, p.package, p.id, p.name, outcome.map(|()| None));
        }
    }
    let mut waiting: BTreeSet<String> = l2.career.job.iter().map(|p| p.package.clone()).collect();
    let mut held = VecDeque::new();
    while let Some(o) = l2.career.writes.pop_front() {
        if waiting.contains(&o.package) {
            held.push_back(o);
            continue;
        }
        let name = o.op.name();
        let outcome = if live.is_some() {
            Err("the profile is not changed in a network session".to_string())
        } else if let Some(pictures) = copies_of(&o.op) {
            if l2.career.worker.busy() {
                waiting.insert(o.package.clone());
                held.push_back(o);
                continue;
            }
            let fe = ui.0.fe.as_ref().ok_or("there is no front end (no profile)");
            let prepared = fe
                .map_err(str::to_string)
                .and_then(|fe| prepare(fe, &keys, &l2.views, &bridge.content, save, &o, pictures));
            match prepared.and_then(|(job, finish)| l2.career.worker.start(job).map(|()| finish)) {
                Ok(finish) => {
                    info!("scripts: {} {name} ({}): its textures or look masks are being copied", o.package, o.id);
                    waiting.insert(o.package.clone());
                    l2.career.job = Some(Pending { package: o.package, id: o.id, name, finish, dropped: false });
                    continue;
                }
                Err(why) => Err(why),
            }
        } else {
            let mut outcome = Err("there is no front end (no profile)".to_string());
            ui.0.fe_call(|fe, env| outcome = write(fe, env, &keys, &o));
            outcome
        };
        if outcome.is_ok()
            && matches!(o.op, CareerOp::CreateItem(_) | CareerOp::UpdateItem(_) | CareerOp::RemoveMade(_))
        {
            items_changed = true;
        }
        report(&mut l2.career.done, o.package, o.id, name, outcome);
    }
    l2.career.writes = held;
    if items_changed && let (Some(save), Some(fe)) = (save, ui.0.fe.as_ref()) {
        let n = bridge.content.set_item_textures(&copies::folder_of(save), fe.profile.made_textures());
        info!("scripts: the run-time items' textures: {n} copies mounted");
    }
}

fn report(done: &mut Vec<CareerDone>, package: String, id: u64, name: &str, outcome: Result<Option<i64>, String>) {
    match &outcome {
        Ok(v) => info!("scripts: {package} {name} ({id}): done{}", v.map_or(String::new(), |v| format!(" ({v})"))),
        Err(r) => info!("scripts: {package} {name} ({id}): refused: {r}"),
    }
    let (ok, value, reason) = match outcome {
        Ok(v) => (true, v, None),
        Err(r) => (false, None, Some(ssx_core::text::shown_max(&r, MAX_REASON).to_string())),
    };
    done.push(CareerDone { package, id, ok, value, reason });
}
