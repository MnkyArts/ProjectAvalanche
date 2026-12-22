use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use ssx_assets::career::profile::{Profile, update_rider_level};
use ssx_assets::content::GameContent;
use ssx_assets::content::characters::DiscRiders;
use ssx_content::item::generated::GeneratedId;
use ssx_content::live::view::GeneratedLook;
use ssx_content::{ContentId, Kind};
use ssx_script::host::game::items::MadeView;
use ssx_script::host::game::state::{MAX_PROFILE_ITEMS, MAX_PROFILE_RIDERS, ProfileView, RiderProfileView};
use ssx_ui::game::fe::inventory::Inventory;

#[derive(Default)]
enum Index {
    #[default]
    NotAsked,
    Building(std::sync::Mutex<Receiver<Option<Arc<DiscRiders>>>>),
    Ready(Option<Arc<DiscRiders>>),
}

struct Seen {
    credits: i64,
    riders: Vec<(u32, i64, i64)>,
    items: BTreeSet<u32>,
    generated: Vec<u32>,
    made: BTreeMap<ssx_content::item::ItemId, ssx_assets::career::profile::made::MadeItem>,
    worn: BTreeSet<u32>,
    shown: BTreeSet<u32>,
}

fn worn_and_shown(p: &Profile, inv: Option<&Inventory>) -> (BTreeSet<u32>, BTreeSet<u32>) {
    let Some(inv) = inv else {
        let stats = p.last_rider().and_then(|r| p.riders.get(&r));
        let saved = stats
            .into_iter()
            .flat_map(|s| [s.last_suit, s.last_board].into_iter().chain(s.last_gear).chain(s.last_geotags));
        return (saved.filter(|e| e.1 == 1).map(|e| e.0).collect(), BTreeSet::new());
    };
    let worn = inv.equipped.iter().flatten().filter(|e| e.1 == 1).map(|e| e.0).collect();
    (worn, inv.store.offered.iter().flatten().copied().collect())
}

impl Seen {
    fn of(p: &Profile, inv: Option<&Inventory>) -> Self {
        let (worn, shown) = if p.made.is_empty() { Default::default() } else { worn_and_shown(p, inv) };
        Seen {
            credits: p.credits(),
            riders: Self::riders(p).collect(),
            items: p.owned_items.clone(),
            generated: p.generated.keys().copied().collect(),
            made: p.made.clone(),
            worn,
            shown,
        }
    }

    fn riders(p: &Profile) -> impl Iterator<Item = (u32, i64, i64)> + '_ {
        p.riders.iter().map(|(&k, s)| (k, s.money_earned, s.max_purchased_level))
    }

    fn holds(&self, p: &Profile, inv: Option<&Inventory>) -> bool {
        let lists = || {
            let (worn, shown) = worn_and_shown(p, inv);
            worn == self.worn && shown == self.shown
        };
        let made = self.made == p.made && (p.made.is_empty() || lists());
        self.credits == p.credits()
            && self.riders.iter().copied().eq(Self::riders(p))
            && self.items == p.owned_items
            && self.generated.iter().eq(p.generated.keys())
            && made
    }
}

#[derive(Default)]
pub(super) struct ProfileRead {
    index: Index,
    seen: Option<Seen>,
    view: Option<Arc<ProfileView>>,
}

impl ProfileRead {
    pub(super) fn view(&self) -> Option<Arc<ProfileView>> {
        self.view.clone()
    }

    pub(super) fn disc(&self) -> Option<Arc<DiscRiders>> {
        match &self.index {
            Index::Ready(d) => d.clone(),
            _ => None,
        }
    }

    pub(super) fn observe(&mut self, api: u32, fe: Option<&ssx_ui::game::fe::FrontEnd>, content: &Arc<GameContent>) {
        if api < 2 {
            return;
        }
        let polled = match &self.index {
            Index::NotAsked => Some(start(content)),
            Index::Building(rx) => match rx.lock().map(|r| r.try_recv()) {
                Ok(Ok(d)) => Some(Index::Ready(d)),
                Ok(Err(std::sync::mpsc::TryRecvError::Empty)) => None,
                _ => Some(Index::Ready(None)),
            },
            Index::Ready(_) => None,
        };
        if let Some(next) = polled {
            self.index = next;
        }
        let Index::Ready(disc) = &self.index else { return };
        let disc = disc.clone();
        let Some(fe) = fe else {
            (self.seen, self.view) = (None, None);
            return;
        };
        let p = &fe.profile;
        let inv = fe.equipment.inv.as_deref();
        if self.seen.as_ref().is_some_and(|s| s.holds(p, inv)) {
            return;
        }
        let mut added = content.added_by_key();
        for (k, id) in super::career::retro_ids(&fe.career, disc.as_deref()) {
            added.entry(k).or_insert(id);
        }
        let mut view = read(p, &fe.rules, disc.as_deref(), &added);
        view.made = made(p, inv, disc.as_deref(), &added);
        self.view = Some(Arc::new(view));
        self.seen = Some(Seen::of(p, inv));
    }
}

fn start(content: &Arc<GameContent>) -> Index {
    if let Some(d) = content.disc_riders_ready() {
        return Index::Ready(Some(d));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let content = content.clone();
    match std::thread::Builder::new().name("script-profile".into()).spawn(move || {
        let _ = tx.send(content.disc_riders());
    }) {
        Ok(_) => Index::Building(std::sync::Mutex::new(rx)),
        Err(e) => {
            bevy::log::warn!("scripts: career.getProfile: no thread for the riders' index ({e})");
            Index::Ready(None)
        }
    }
}

pub(super) fn id_of(
    disc: Option<&DiscRiders>,
    added: &BTreeMap<u32, ContentId>,
    kinds: &[Kind],
    key: u32,
) -> Option<ContentId> {
    kinds.iter().find_map(|&k| disc.and_then(|d| d.id_of(k, key)).cloned()).or_else(|| added.get(&key).cloned())
}

fn read(
    p: &Profile,
    rules: &ssx_assets::career::profile::Rules,
    disc: Option<&DiscRiders>,
    added: &BTreeMap<u32, ContentId>,
) -> ProfileView {
    let mut riders = Vec::new();
    for (&key, stats) in &p.riders {
        if riders.len() == MAX_PROFILE_RIDERS {
            break;
        }
        let Some(id) = id_of(disc, added, &[Kind::Character], key) else { continue };
        let mut s = stats.clone();
        let (level, _) = update_rider_level(&mut s, &rules.level_thresholds, &rules.level_prices);
        let name = rules
            .rider_names
            .get(&key)
            .filter(|n| !n.to_ascii_lowercase().starts_with("dlc"))
            .cloned()
            .unwrap_or_else(|| shown_name(id.path()));
        riders.push(RiderProfileView { id, name, xp: stats.money_earned, level: level.saturating_add(1) });
    }
    let items = p
        .owned_items
        .iter()
        .filter_map(|&k| id_of(disc, added, &[Kind::Gear, Kind::Board], k))
        .take(MAX_PROFILE_ITEMS)
        .collect();
    let generated = p
        .generated
        .values()
        .filter(|r| p.made_of_row(r.equip_id).is_none())
        .map(generated_look)
        .take(MAX_PROFILE_ITEMS)
        .collect();
    ProfileView { credits: p.credits(), riders, items, made: Vec::new(), generated }
}

pub(super) fn generated_look(r: &ssx_assets::career::profile::GeneratedItem) -> GeneratedLook {
    GeneratedLook {
        id: GeneratedId(r.equip_id),
        kind: r.kind,
        slot: r.slot,
        rider: r.charlock,
        descriptions: r.descriptions,
    }
}

fn shown_name(path: &str) -> String {
    match path.strip_prefix("dlc").filter(|b| !b.is_empty() && b.chars().all(|c| c.is_ascii_alphabetic())) {
        Some(base) => {
            let mut c = base.chars();
            let first = c.next().map(|f| f.to_ascii_uppercase()).into_iter();
            format!("Retro {}", first.chain(c).collect::<String>())
        }
        None => path.to_string(),
    }
}

fn made(
    p: &Profile,
    inv: Option<&Inventory>,
    disc: Option<&DiscRiders>,
    added: &BTreeMap<u32, ContentId>,
) -> Vec<MadeView> {
    let (worn, shown) = worn_and_shown(p, inv);
    let offered = |id| inv.and_then(|i| i.store.made_offer(id)).is_some_and(|(_, s)| shown.contains(&s));
    p.made
        .iter()
        .map(|(id, m)| {
            let r = &m.row;
            MadeView {
                id: id.clone(),
                title: m.title.clone(),
                base: m.base.clone(),
                kind: r.kind,
                slot: r.slot,
                level: r.level,
                rarity: r.rarity,
                cost: r.cost,
                stats: r.stats.iter().copied().filter(|s| s.0 != -1).collect(),
                rider: (r.charlock != 0).then(|| id_of(disc, added, &[Kind::Character], r.charlock)).flatten(),
                owned: m.equip_id.is_some(),
                equipped: m.equip_id.is_some_and(|e| worn.contains(&e)),
                offered: offered(id),
                textures: m.looks(),
                look: m.draw(id).look,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
