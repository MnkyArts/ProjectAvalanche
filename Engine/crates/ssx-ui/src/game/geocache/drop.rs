use ssx_assets::career::geotags::{
    STAT_GEOCACHE_COLLECTED_BY_PLAYER_EARNINGS, STAT_GEOCACHE_NUM_COLLECTED, STAT_GEOCACHE_NUM_COLLECTED_FROM_FRIEND,
    STAT_GEOCACHE_TOTAL_EARNINGS,
};
use ssx_assets::career::random::GameRandom;
use ssx_physics::session::geotags::placing::PREVIEW_SCALE;
use ssx_physics::session::geotags::{GeotagRecord, Thinned, thin_with};
use ssx_physics::session::tombstones::TombstoneRecord;
use ssx_ridernet_proto::geocache::{
    DropTagsRequest, GeoCacheCollected, GeoCacheData, GeoCacheDisplayed, GeoCacheGroup, GeoCacheId, GeoCacheList,
    GeoCacheType, GetGeoCacheData, GetUserGeoCacheData, RecordIds,
};
use ssx_ridernet_proto::online::{self, Pending, Status};

use super::thin::{DropRecord, first_wins};
use super::tombstones::Class;
use super::value::Mode;
use super::{GeoCache, Notice, Parts, keeps, ui};

#[derive(Clone, Debug, PartialEq)]
pub struct OwnTag {
    pub id: u64,
    pub group: GeoCacheGroup,
}

impl From<GeoCacheData> for OwnTag {
    fn from(r: GeoCacheData) -> Self {
        OwnTag { id: r.id.get(), group: r.group }
    }
}

pub struct DropTags {
    pub track_key: u32,
    pub drop_id: u32,
    pub list: Vec<DropRecord>,
    pub own: Vec<OwnTag>,
    pub tombstones: Vec<TombstoneRecord>,
    pub attached: bool,
    pub class: Option<Class>,
    requests: Vec<Pending<GetGeoCacheData>>,
    pub(super) tomb_user: Vec<Pending<GetUserGeoCacheData>>,
    pub(super) tomb_drop: Vec<Pending<GetGeoCacheData>>,
    pending: Vec<GeoCacheId>,
    collected: Vec<Pending<GeoCacheCollected>>,
    displayed: Option<Pending<GeoCacheDisplayed>>,
    rng: Box<dyn GameRandom + Send + Sync>,
}

impl GeoCache {
    pub fn drop_load(
        &mut self,
        p: &mut Parts<'_>,
        track_key: u32,
        drop_id: u32,
        disc: Vec<GeotagRecord>,
        rng: Box<dyn GameRandom + Send + Sync>,
    ) {
        let mut d = DropTags {
            track_key,
            drop_id,
            list: Vec::new(),
            own: Vec::new(),
            tombstones: Vec::new(),
            attached: false,
            class: None,
            requests: Vec::new(),
            tomb_user: Vec::new(),
            tomb_drop: Vec::new(),
            pending: Vec::new(),
            collected: Vec::new(),
            displayed: None,
            rng,
        };
        self.in_drop = true;
        self.last_drop = None;
        if p.connected {
            self.refresh_disc_keys();
            self.disc_keys.extend(disc.iter().map(|r| r.key));
            let friends = std::mem::take(&mut self.friends);
            self.friends = self.refuse_disc_keys(friends);
            let of_track = self.friends.iter().filter(|r| r.group.track_key == track_key);
            d.list.extend(of_track.cloned().map(DropRecord::Online));
            self.thin(&mut d);
            let of_drop = self.friends_on_drop(track_key, drop_id);
            if let Some(c) = self.config.as_ref() {
                let count = c.raw.constants.max_drop_tags.saturating_sub(of_drop as u32);
                for request in
                    [DropTagsRequest::Sponsored { track_key, count }, DropTagsRequest::Normal { track_key, count }]
                {
                    if let Ok(sent) = online::send::<GetGeoCacheData>(p.online, &request) {
                        d.requests.push(sent);
                    }
                }
            }
        }
        d.list.extend(disc.into_iter().map(DropRecord::Disc));
        self.thin(&mut d);
        if p.connected {
            self.notes.push(format!("geocache: drop {drop_id} of track {track_key}: {} records", d.list.len()));
        }
        self.drop = Some(d);
    }

    pub fn drop_end(&mut self, p: &mut Parts<'_>) {
        self.drop = None;
        self.active.clear();
        self.place.drop_end();
        self.friends.clear();
        if self.dirty {
            self.send_updates(p);
        }
        self.in_drop = false;
        self.place.scale = PREVIEW_SCALE;
        self.place.growing = false;
    }

    pub fn restart(&mut self) {
        self.place.restart();
        if let Some(d) = self.drop.as_mut() {
            d.tombstones.clear();
        }
    }

    pub fn drop_asked(&self) -> bool {
        self.drop.as_ref().is_some_and(|d| !d.requests.is_empty())
    }

    fn thin(&self, d: &mut DropTags) {
        let (own, config) = (self.own_id(), self.config.as_ref());
        thin_with(&mut d.list, self.cap, self.spacing, d.rng.as_mut(), |a, b| first_wins(a, b, own, config));
    }

    pub(super) fn drop_answer(
        &mut self,
        p: &mut Parts<'_>,
        d: &mut DropTags,
        pool: &mut Vec<TombstoneRecord>,
        answer: GeoCacheList,
    ) {
        let own = self.own_id();
        let records = self.refuse_disc_keys(answer.records);
        let mut to_pool = false;
        for r in records.into_iter().filter(|r| keeps(self.config.as_ref(), &r.group)) {
            let (id, kind) = (r.id.get(), r.group.kind);
            to_pool |= kind == GeoCacheType::Tombstone;
            let held = match to_pool {
                true => pool.iter().any(|t| t.id == id),
                false => d.list.iter().any(|o| o.key() == id),
            };
            if held || (kind != GeoCacheType::Tombstone && p.profile.online_geotags.contains(id)) {
                continue;
            }
            if Some(r.owner) == own && kind != GeoCacheType::Tombstone {
                self.own_entry(d, r.into());
            } else if to_pool {
                pool.push(pool_record(r));
            } else {
                d.list.push(DropRecord::Online(r));
            }
        }
        match to_pool {
            true => self.thin_pool(d, pool),
            false => self.thin(d),
        }
    }

    pub(super) fn own_entry(&self, d: &mut DropTags, tag: OwnTag) {
        d.own.push(tag);
        let over = d.own.len().saturating_sub(self.cap);
        d.own.drain(..over);
    }

    pub(super) fn thin_pool(&self, d: &mut DropTags, pool: &mut Vec<TombstoneRecord>) {
        let (own, config) = (self.own_id(), self.config.as_ref());
        thin_with(pool, self.cap, self.spacing, d.rng.as_mut(), |a, b| first_wins(a, b, own, config));
    }

    pub(super) fn poll_answers(&mut self, p: &mut Parts<'_>, d: &mut DropTags, pool: &mut Vec<TombstoneRecord>) {
        let mut answers = Vec::new();
        let mut i = 0;
        while i < d.requests.len() {
            match d.requests[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = d.requests.remove(i);
                    answers.push(end.map_err(|e| format!("the drop's tags not answered: {e}")));
                }
            }
        }
        let mut i = 0;
        while i < d.tomb_user.len() {
            match d.tomb_user[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = d.tomb_user.remove(i);
                    answers.push(end.map_err(|e| format!("the own tombstones not answered: {e}")));
                }
            }
        }
        let mut i = 0;
        while i < d.tomb_drop.len() {
            match d.tomb_drop[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = d.tomb_drop.remove(i);
                    answers.push(end.map_err(|e| format!("the drop's tombstones not answered: {e}")));
                }
            }
        }
        for answer in answers {
            match answer {
                Ok(list) => self.drop_answer(p, d, pool, list),
                Err(e) => self.notes.push(format!("geocache: {e}")),
            }
        }
    }

    pub(super) fn poll_drop(&mut self, p: &mut Parts<'_>) {
        let Some(mut d) = self.drop.take() else { return };
        if !d.attached {
            let mut pool = std::mem::take(&mut d.tombstones);
            self.poll_answers(p, &mut d, &mut pool);
            d.tombstones = pool;
        }
        let mut i = 0;
        while i < d.collected.len() {
            match d.collected[i].poll(p.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let _answered = d.collected.remove(i);
                    if let Ok(answered) = end {
                        super::remove_answered(&mut d.list, &answered.ids, Thinned::key);
                    }
                }
            }
        }
        if let Some(Status::Ready(_)) = d.displayed.as_ref().map(|r| r.poll(p.online)) {
            d.displayed = None;
        }
        self.drop = Some(d);
    }

    pub fn announcing(&self) -> bool {
        self.drop.as_ref().is_some_and(|d| !d.pending.is_empty() || !d.collected.is_empty())
    }

    pub fn spawned(&self) -> Vec<DropRecord> {
        self.drop.as_ref().map(|d| d.list.iter().take(self.cap).cloned().collect()).unwrap_or_default()
    }

    pub fn drop_setup(&mut self, p: &mut Parts<'_>) {
        let Some(d) = self.drop.as_mut() else { return };
        let ids: Vec<GeoCacheId> = d.list.iter().filter_map(|r| r.online().map(|r| r.id)).collect();
        if p.connected && !ids.is_empty() {
            let count = ids.len();
            match online::send::<GeoCacheDisplayed>(p.online, &RecordIds { ids }) {
                Ok(sent) => d.displayed = Some(sent),
                Err(e) => self.notes.push(format!("geocache: {count} shown tags not reported: {e}")),
            }
        }
    }

    pub(super) fn announce(&mut self, p: &mut Parts<'_>) {
        let Some(d) = self.drop.as_mut() else { return };
        if d.pending.is_empty() {
            return;
        }
        let ids = std::mem::take(&mut d.pending);
        let count = ids.len();
        match online::send::<GeoCacheCollected>(p.online, &RecordIds { ids }) {
            Ok(sent) => d.collected.push(sent),
            Err(e) => self.notes.push(format!("geocache: {count} picked-up tags not announced: {e}")),
        }
    }

    pub fn pickup(&mut self, p: &mut Parts<'_>, id: GeoCacheId, rider_level: usize) -> Option<u32> {
        let d = self.drop.as_mut()?;
        let at = d.list.iter().position(|r| r.online().is_some_and(|r| r.id == id))?;
        let record = d.list[at].online()?.clone();
        let value = self.config.as_ref().and_then(|c| c.value(Mode::Finder, &record, rider_level))?;
        let mut list = p.values.ints(ui::RESULT_LIST).to_vec();
        list.push(i64::from(value));
        p.values.set(ui::RESULT_LIST, crate::game::values::UiValue::Ints(list));
        let friend = self.friends.iter().any(|f| f.owner == record.owner);
        p.profile.add_persistent_stat(STAT_GEOCACHE_TOTAL_EARNINGS, value);
        p.profile.add_persistent_stat(STAT_GEOCACHE_COLLECTED_BY_PLAYER_EARNINGS, value);
        p.profile.add_persistent_stat(STAT_GEOCACHE_NUM_COLLECTED, 1);
        p.profile.add_persistent_stat(STAT_GEOCACHE_NUM_COLLECTED_FROM_FRIEND, u32::from(friend));
        super::place::pay_credits(p, value);
        d.pending.push(id);
        self.notices.push(Notice::Collected { value, owner: record.owner_name.as_str().to_owned() });
        if record.group.kind != GeoCacheType::Tombstone {
            p.profile.online_geotags.insert(id.get());
        }
        d.list.remove(at);
        self.notes.push(format!("geocache: tag {} picked up: {value} credits", id.get()));
        Some(value)
    }
}

pub(super) fn pool_record(r: GeoCacheData) -> TombstoneRecord {
    let f = r.group.flags.first().map_or([0.0; 3], |f| [f.x, f.y, f.z]);
    TombstoneRecord {
        id: r.id.get(),
        name: r.owner_name.as_str().to_owned(),
        name_is_text_id: false,
        kind: r.group.kind as u32,
        distance_m: r.group.option_2,
        position: f,
        owner: r.owner.get(),
        age_s: r.age_s,
        displayed: r.displayed,
    }
}
