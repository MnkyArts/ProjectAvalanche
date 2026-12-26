use ssx_assets::career::DropType;
use ssx_assets::career::profile::EventRule;
use ssx_physics::event::Course;
use ssx_physics::session::tombstones::{Mark, OnlineStart, Tombstones};
use ssx_ridernet_proto::geocache::{
    DeleteGeoCache, DropTagsRequest, Flag, GeoCacheGroup, GeoCacheId, GeoCacheIds, GeoCacheType, GetGeoCacheData,
    GetUserGeoCacheData, UserTagsRequest,
};
use ssx_ridernet_proto::online;

use super::drop::DropTags;
use super::{GeoCache, Parts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    pub option_1: u32,
    pub exclude_self: bool,
}

pub fn event_class(event_type: i64) -> u32 {
    match event_type {
        0..=2 => 1,
        3 | 4 | 8 => 2,
        5..=7 => 0,
        _ => 3,
    }
}

pub fn classify(rule: Option<&EventRule>, row: Option<&crate::game::liveevents::cache::Entry>) -> Option<Class> {
    let rule = rule?;
    match rule.drop_type {
        DropType::Explore if event_class(rule.event_type) == 2 => Some(Class { option_1: 0, exclude_self: true }),
        DropType::Custom => row
            .filter(|e| e.score == ssx_ridernet_proto::liveevents::ScoreId::Descended)
            .map(|e| Class { option_1: e.event.get(), exclude_self: false }),
        _ => None,
    }
}

impl GeoCache {
    pub fn drop_record(&mut self, rule: Option<&EventRule>, row: Option<&crate::game::liveevents::cache::Entry>) {
        self.last_drop = rule.map(|r| r.key);
        if let Some(d) = self.drop.as_mut() {
            d.class = classify(rule, row);
        }
    }

    pub(super) fn tombstones_start(&mut self) -> Option<OnlineStart> {
        let d = self.drop.as_mut()?;
        d.attached = true;
        Some(OnlineStart { held: std::mem::take(&mut d.tombstones), entities: self.cap })
    }

    // PORT(choice): the ride's tombstones meet the online manager after each ride step the shell feeds (the shell
    // builds the ride without the UI): the requests go out after the step that made them due, the mark after the
    // results' step, and the answers come into the pool after a step; the console sent them within the update that made
    // them due (0x82448A20 on message 0x679CD6E4 at the simulation's begin, a restart's included; 0x82445AA8 at the
    // loop; 0x82449788 in the results' message) and routed each answer in its online client's callback (0x82441630).
    pub fn tombstone_step(&mut self, p: &mut Parts<'_>, t: &mut Tombstones, course: Option<Course>) {
        let Some(o) = t.online.as_mut() else { return };
        let (ask, mark) = (std::mem::take(&mut o.ask_due), o.mark.take());
        let Some(mut d) = self.drop.take() else { return };
        if ask {
            let band = t.band(course);
            self.ask_tombstones(p, &mut d, band);
        }
        self.poll_answers(p, &mut d, &mut t.pool);
        self.drop = Some(d);
        if let Some(mark) = mark {
            self.leave_tombstone(p, mark);
        }
    }

    fn ask_tombstones(&mut self, p: &mut Parts<'_>, d: &mut DropTags, (min_distance, max_distance): (u32, u32)) {
        let Some(class) = d.class.filter(|_| p.connected) else { return };
        let (track_key, item) = (d.track_key, class.option_1);
        if self.own_id().is_some() {
            let request = UserTagsRequest { track_key, item, min_distance, max_distance };
            match online::send::<GetUserGeoCacheData>(p.online, &request) {
                Ok(sent) => d.tomb_user.push(sent),
                Err(e) => self.notes.push(format!("geocache: the own tombstones not asked: {e}")),
            }
        }
        let exclude_self = class.exclude_self;
        let request = DropTagsRequest::Tombstone { track_key, item, min_distance, max_distance, exclude_self };
        match online::send::<GetGeoCacheData>(p.online, &request) {
            Ok(sent) => d.tomb_drop.push(sent),
            Err(e) => self.notes.push(format!("geocache: the drop's tombstones not asked: {e}")),
        }
    }

    pub(super) fn leave_tombstone(&mut self, p: &mut Parts<'_>, mark: Mark) {
        if let Some(d) = self.drop.as_ref()
            && let Some(class) = d.class
        {
            let [x, y, z] = mark.position;
            let group = GeoCacheGroup {
                kind: GeoCacheType::Tombstone,
                track_key: d.track_key,
                drop_id: d.drop_id,
                option_1: class.option_1,
                option_2: mark.option_2,
                flags: vec![Flag { x, y, z }],
                equipment: None,
            };
            self.send_group(p, group);
        }
        if mark.results {
            self.ask_friends(p);
        }
    }

    pub fn delete_tombstones(&mut self, p: &mut Parts<'_>, known: impl Fn(u32) -> bool) {
        let candidates = std::mem::take(&mut self.tomb_check);
        let ids: Vec<GeoCacheId> = candidates.into_iter().filter(|&(_, eid)| !known(eid)).map(|(id, _)| id).collect();
        if ids.is_empty() || !p.connected {
            return;
        }
        match online::send::<DeleteGeoCache>(p.online, &GeoCacheIds { ids }) {
            Ok(sent) => self.deletes.push(sent),
            Err(e) => self.notes.push(format!("geocache: the tombstones' deletion not sent: {e}")),
        }
    }
}
