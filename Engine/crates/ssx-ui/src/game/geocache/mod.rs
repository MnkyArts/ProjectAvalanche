pub mod clock;
pub mod disc;
pub mod drop;
pub mod glue;
pub mod grant;
mod items;
pub mod place;
pub mod ride;
pub mod thin;
pub mod tombstones;
pub mod updates;
pub mod value;

#[cfg(test)]
mod active_tests;
#[cfg(test)]
mod friends_tests;
#[cfg(test)]
mod globe_count_tests;
#[cfg(test)]
mod grant_tests;
#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod panel_tests;
#[cfg(test)]
mod placed_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tombstone_tests;

use ssx_assets::career::Profile;
use ssx_physics::session::geotags::placing;
use ssx_ridernet_proto::geocache::{
    DeleteGeoCache, FriendsGeoCacheList, GeoCacheData, GeoCacheGroup, GeoCacheId, GetFriendsGeoCacheData,
    GetGeoCacheConfig, GetGeoCacheUpdates, SetGeoCacheData,
};
use ssx_ridernet_proto::online::{self, Online, Pending, Status};
use ssx_ridernet_proto::session::SessionUser;
use ssx_ridernet_proto::{Empty, EntityId};

use crate::game::values::UiValues;
pub use value::{Config, Mode};

pub mod ui {
    use crate::game::value_names::ui_key;

    pub const ACTIVE_NUMBER: u16 = ui_key("GEOCACHE_ActiveNumber");
    pub const TIME_REMAINING: u16 = ui_key("GEOCACHE_TimeRemaining");
    pub const NUM_COLLECTED: u16 = ui_key("GEOCACHE_NumCollected");
    pub const NUM_SURVIVED: u16 = ui_key("GEOCACHE_NumSurvived");
    pub const COLLECTED_BY: u16 = ui_key("GEOCACHE_CollectedBy");
    pub const COLLECTED_EARNINGS: u16 = ui_key("GEOCACHE_CollectedEarnings");
    pub const SURVIVED_EARNINGS: u16 = ui_key("GEOCACHE_SurvivedEarnings");
    pub const RESULT_LIST: u16 = crate::game::values::id::GEOCACHE_RESULT_LIST;
    pub const REWIND_IS_ACTIVE: u16 = ui_key("HUD_RewindIsActive");
}

pub const DEFAULT_CAP: usize = ssx_assets::career::geotags::RIDE_GEOTAGS;
pub const DEFAULT_SPACING_M: i32 = ssx_physics::session::geotags::MIN_SPACING_M;
pub const FRIENDS_REFRESH_S: f64 = 30.0;
// PORT(choice): 8: an ask with 8 in flight cancels the oldest (its answer is not taken), then sends, restarts the timer
// and empties the list as the console does. The console kept no handle and no count: 0x824444C8 sends at every ask
// and 0x82443698 takes every answer that comes. The port keeps each request to poll it, so their number gets a bound,
// and with it the list: at most 8 answers of at most 128 records each (`MAX_FRIEND_RECORDS`) since the last ask, 1024
// records. The asks are the refresh, more than 30 s after the last ask and only outside a drop (+0xBFF8 at 0x824462BC,
// 0x8244633C), and the results' (0x82449E70), one per finished run, in a drop; a request ends at its 10 000 ms timeout
// at the latest (0x82444620; the transport ends it with `TimedOut`). So a refresh is alone in flight and play has two
// at most (a run's results within 10 s of the refresh before the drop); 8 takes 7 finished runs within 10 s.
pub const MAX_FRIENDS_IN_FLIGHT: usize = 8;
// PORT(choice): 4 096: an answer's active records past them are not kept (its time left is still read from all of
// them) and UI 0xAA shows 4 096. The console's list +0xBD5C is a vector each updates' answer appends to with no bound
// (0x8244581C…0x8244583C: 0x82C01728 a slot, 0x82BFC960 the copy); only the drop's end, the constructor and the
// destructor make it empty (0x82440D74, 0x82443994, 0x82440FA4). Its asks come at the connection's start, after a
// placement and when the countdown ends (+0xBF08 = 1 at 0x82443B64, 0x82448C58, 0x82440C74), and the countdown takes
// the time left the answer names, so answers whose records leave a second each would add 32 records (`MAX_RECORDS`) a
// second outside a drop. With an honest service the asks between two drops' ends are at most one per placement and
// one per expiry besides the drop's end's, and an answer names 32 active tags at most: the service's own limits on a
// player's placements and on a tag's life keep those answers' records below 4 096.
pub const MAX_ACTIVE: usize = 4_096;

pub const STAT_COLLECTED_BY_OTHER_EARNINGS: &str = "GeoCacheCollectedByOtherEarnings";
pub const STAT_EXPIRY_EARNINGS: &str = "GeoCacheExpiryEarnings";
pub const STAT_NUM_PLACED: &str = "GeoCacheNumPlaced";
pub const STAT_NUM_SURVIVED: &str = "GeoCacheNumSurvived";
pub const STAT_PLACEMENT_EARNINGS: &str = "GeoCachePlacementEarnings";
pub const STAT_NUM_PLACED_AT_DROP: &str = "GeoCacheNumPlacedAtDrop";

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    CollectedByOthers { count: usize, sum: u32, collector: String, collector_id: u64 },
    Expired { count: usize, sum: u32 },
    Collected { value: u32, owner: String },
    Placed { drop: u32, xp: u32, projected: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    DropLoad { drop: u32, track: String },
    DropEnd,
    Restart,
}

pub fn level_reaches(level: i64, min_rider_level: u32) -> bool {
    (level as i32).wrapping_sub(min_rider_level as i32) >= 0
}

pub fn track_key(track: &str) -> u32 {
    ssx_assets::vault_db::fnv1(&format!("{track}_track"))
}

pub fn drop_key(career: &ssx_assets::career::CareerDb, ui_drop: u32) -> u32 {
    career.event(ui_drop).map_or(0, |e| e.drop)
}

pub fn drop_ids(career: &ssx_assets::career::CareerDb, ui_drop: u32) -> (u32, u32) {
    let track = career.event(ui_drop).and_then(|e| career.drop(e.drop)).map_or("", |d| d.track.as_str());
    (track_key(track), drop_key(career, ui_drop))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscRows {
    pub big_root: std::path::PathBuf,
    pub seed: Option<u32>,
}

pub struct Parts<'a> {
    pub online: &'a mut dyn Online,
    pub values: &'a mut UiValues,
    pub profile: &'a mut Profile,
    pub connected: bool,
}

pub struct GeoCache {
    pub rider_levels: usize,
    was_connected: bool,
    pub dirty: bool,
    pub config: Option<Config>,
    pub cap: usize,
    pub spacing: i32,
    pub user: Option<SessionUser>,
    config_req: Option<Pending<GetGeoCacheConfig>>,
    updates_req: Option<Pending<GetGeoCacheUpdates>>,
    friends_reqs: Vec<Pending<GetFriendsGeoCacheData>>,
    pub friends: Vec<GeoCacheData>,
    pub recount: Option<Vec<(u32, u32)>>,
    friends_at: Option<f64>,
    pub active: Vec<GeoCacheData>,
    pub time_left: i64,
    timer: Option<f64>,
    pub items: Vec<u32>,
    pub updated: bool,
    queued_items: std::collections::BTreeSet<u32>,
    records: Vec<Pending<ssx_ridernet_proto::geocache::AddGeoCacheRecord>>,
    pub in_drop: bool,
    pub last_drop: Option<u32>,
    pub ui_drop: u32,
    tomb_check: Vec<(GeoCacheId, u32)>,
    deletes: Vec<Pending<DeleteGeoCache>>,
    tick: f32,
    clock: f64,
    pub drop: Option<drop::DropTags>,
    pub disc: Option<DiscRows>,
    pub disc_keys: disc::DiscKeys,
    pub place: placing::State,
    placements: Vec<(Pending<SetGeoCacheData>, GeoCacheGroup)>,
    pub item: placing::Item,
    answered: bool,
    pub spent: Vec<(Option<u32>, u32)>,
    pub notices: Vec<Notice>,
    pub notes: Vec<String>,
}

impl GeoCache {
    pub fn new(rider_levels: usize) -> Self {
        GeoCache {
            rider_levels,
            was_connected: false,
            dirty: true,
            config: None,
            cap: DEFAULT_CAP,
            spacing: DEFAULT_SPACING_M,
            user: None,
            config_req: None,
            updates_req: None,
            friends_reqs: Vec::new(),
            friends: Vec::new(),
            recount: None,
            friends_at: None,
            active: Vec::new(),
            time_left: 0,
            timer: None,
            items: Vec::new(),
            updated: false,
            queued_items: Default::default(),
            records: Vec::new(),
            in_drop: false,
            last_drop: None,
            ui_drop: 0,
            tomb_check: Vec::new(),
            deletes: Vec::new(),
            tick: 0.0,
            clock: 0.0,
            drop: None,
            disc: None,
            disc_keys: disc::DiscKeys::default(),
            place: placing::State::default(),
            placements: Vec::new(),
            item: placing::Item::default(),
            answered: false,
            spent: Vec::new(),
            notices: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn own_id(&self) -> Option<EntityId> {
        self.user.as_ref().map(|u| u.id)
    }

    pub fn frame(&mut self, p: &mut Parts<'_>, dt: f32) {
        self.clock += f64::from(dt.max(0.0));
        self.poll(p);
        if !p.connected {
            if self.was_connected {
                self.notes.push("geocache: the connection ended".into());
                p.values.set_bool(ui::REWIND_IS_ACTIVE, false);
            }
            self.was_connected = false;
            return;
        }
        if !self.was_connected {
            self.was_connected = true;
            self.connection_started(p);
        }
        self.announce(p);
        if self.in_drop {
            return;
        }
        self.tick += dt;
        if self.tick >= 1.0 {
            self.tick = 0.0;
            self.count_down();
        }
        if self.dirty {
            self.send_updates(p);
        }
        if self.friends_at.is_none_or(|at| self.clock - at > FRIENDS_REFRESH_S) {
            self.ask_friends(p);
        }
    }

    pub(super) fn ask_friends(&mut self, p: &mut Parts<'_>) {
        if !p.connected || self.config.is_none() {
            return;
        }
        self.friends_at = Some(self.clock);
        self.friends.clear();
        if self.friends_reqs.len() >= MAX_FRIENDS_IN_FLIGHT {
            self.friends_reqs.remove(0).cancel(p.online);
        }
        match online::send::<GetFriendsGeoCacheData>(p.online, &Empty {}) {
            Ok(sent) => self.friends_reqs.push(sent),
            Err(e) => self.notes.push(format!("geocache: the friends' tags not asked: {e}")),
        }
    }

    pub fn send_updates(&mut self, p: &mut Parts<'_>) {
        if p.connected {
            if self.config.is_none() && self.config_req.is_none() {
                self.config_req = online::send::<GetGeoCacheConfig>(p.online, &Empty {}).ok();
            }
            if self.updates_req.is_none() {
                self.updates_req = online::send::<GetGeoCacheUpdates>(p.online, &Empty {}).ok();
            }
            self.dirty = false;
        }
        p.values.set_int(ui::ACTIVE_NUMBER, 0);
        p.values.set_str(ui::TIME_REMAINING, "--:--:--");
        p.values.set_str(ui::COLLECTED_BY, "---");
        p.values.set_str(ui::COLLECTED_EARNINGS, "--");
        p.values.set_str(ui::SURVIVED_EARNINGS, "--");
    }

    fn count_down(&mut self) {
        let Some(since) = self.timer else { return };
        let remaining = self.time_left - (self.clock - since).floor() as i64;
        if remaining <= 0 {
            self.dirty = true;
            self.timer = None;
        }
    }

    fn poll(&mut self, p: &mut Parts<'_>) {
        if let Some(Status::Ready(end)) = self.config_req.as_ref().map(|r| r.poll(p.online)) {
            self.config_req = None;
            match end
                .map_err(|e| e.to_string())
                .and_then(|c| Config::accept(c, self.rider_levels).map_err(String::from))
            {
                Ok(c) => {
                    self.cap = c.cap();
                    self.spacing = i32::try_from(c.raw.constants.spacing_m).unwrap_or(i32::MAX);
                    self.config = Some(c);
                }
                Err(e) => self.notes.push(format!("geocache: no configuration: {e}")),
            }
        }
        if let Some(Status::Ready(end)) = self.updates_req.as_ref().map(|r| r.poll(p.online)) {
            self.updates_req = None;
            match end {
                Ok(u) => self.updates(p, u),
                Err(e) => self.notes.push(format!("geocache: no updates: {e}")),
            }
        }
        let mut i = 0;
        while i < self.friends_reqs.len() {
            match self.friends_reqs[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = self.friends_reqs.remove(i);
                    match end {
                        Ok(list) => self.friends_tags(p, list),
                        Err(e) => self.notes.push(format!("geocache: no friends' tags: {e}")),
                    }
                }
            }
        }
        let mut i = 0;
        while i < self.deletes.len() {
            match self.deletes[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = self.deletes.remove(i);
                    match end {
                        Ok(answered) => remove_answered(&mut self.active, &answered.ids, |r| r.id.get()),
                        Err(e) => self.notes.push(format!("geocache: the tombstones' deletion not answered: {e}")),
                    }
                }
            }
        }
        self.poll_records(p);
        self.poll_drop(p);
        self.poll_place(p);
    }

    fn friends_tags(&mut self, p: &mut Parts<'_>, list: FriendsGeoCacheList) {
        let records = self.refuse_disc_keys(list.records);
        let config = self.config.as_ref();
        let kept = records
            .into_iter()
            .filter(|r| !p.profile.online_geotags.contains(r.id.get()))
            .filter(|r| keeps(config, &r.group));
        self.friends.extend(kept);
        self.recount = Some(self.friends_ids());
    }

    pub fn friends_ids(&self) -> Vec<(u32, u32)> {
        self.friends.iter().map(|r| (r.group.track_key, r.group.drop_id)).collect()
    }

    pub fn friends_on_drop(&self, track_key: u32, drop_id: u32) -> usize {
        self.friends.iter().filter(|r| r.group.track_key == track_key && r.group.drop_id == drop_id).count()
    }
}

pub(super) fn remove_answered<T>(list: &mut Vec<T>, ids: &[GeoCacheId], key: impl Fn(&T) -> u64) {
    for id in ids {
        if let Some(at) = list.iter().position(|r| key(r) == id.get()) {
            list.remove(at);
        }
    }
}

// PORT(choice): without a configuration the manager keeps no online geotag of types 0 and 1 (it has no reward table to
// check a record's level, rarity and sponsor against); the console kept them and valued them with the disc's formula
// 2^level · (rarity + 1) · 100 on their unchecked OPT1 / OPT2 (0x82443F14).
pub fn keeps(config: Option<&Config>, g: &GeoCacheGroup) -> bool {
    g.kind == ssx_ridernet_proto::geocache::GeoCacheType::Tombstone || config.is_some_and(|c| c.fits(g))
}

impl Default for GeoCache {
    fn default() -> Self {
        GeoCache::new(0)
    }
}
