use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use ssx_ridernet_proto::liveevents::{
    CompetingState, EventData, EventId, EventRequest, EventSettings, MAX_QUERY_TRACKS, PublicEvents, QueryEvent,
    QueryPublicEvents, QueryPublicEventsRequest, ScoreId, SortOrder, SubscribeBrackets, SubscribeEventInfo,
    UnsubscribeBrackets, UnsubscribeEventInfo,
};
use ssx_ridernet_proto::notifications::{EventBrackets, EventInfo};
use ssx_ridernet_proto::online::{self, Online, OnlineError, Pending, RequestId, Status};
use ssx_ridernet_proto::{DropKey, EntityId};

use super::brackets::{NONE, at_least, raw};
use super::drops::{DropHandle, GeneratedDrops, UiDrops};

mod fill;
pub mod presentation;
use super::{Message, lane};
use crate::game::notifications::{Notifications, Subscription};

pub const QUERY_PERIOD_S: f32 = 30.0;
pub const INFO_PERIOD_S: f32 = 2.0;
pub const RESUBSCRIBE_MS: u64 = 1000;

// PORT(choice): the port's limit on a service's answers: at most 1 024 events in the cache; an event beyond them is
// not taken (a note says so). A real game stays far below it: one public event a wanted drop (at most 265 drops in a
// query) and the custom events created or asked by id. The console allocated each entry (0x268 bytes) from the cache's
// allocator (+0x9C3D8, 0x82416878 / 0x82416C98 / 0x82416A70) and wrote through the null pointer of a failed allocation.
pub const MAX_ENTRIES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Generated<'a> {
    Found(&'a Entry),
    Last(&'a Entry),
    Untouched,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub friends: BTreeMap<EntityId, u32>,
    pub character_counts: BTreeMap<u32, u32>,
    pub event: EventId,
    pub name: String,
    pub score: ScoreId,
    pub ascending: bool,
    pub track: DropKey,
    pub duration_ms: u32,
    pub ends_at: u32,
    pub settings: EventSettings,
    pub ride_cost: i32,
    pub entry_fee: i32,
    pub unk_matt: i32,
    pub unk_natt: i16,
    pub pool: i64,
    pub players: u32,
    pub friends_competing: u32,
    pub best: u32,
    pub bracket: u32,
    pub joined: bool,
    pub share: u32,
    pub unk_sprt: u32,
    pub post: u32,
    pub max_gear_level: u8,
    pub public: bool,
    pub presentation: String,
    pub drop: DropHandle,
    pub degs: u8,
    pub h2h_members: u32,
    pub countdown_speed: u32,
}

impl Entry {
    pub fn new(event: EventId) -> Self {
        Entry {
            friends: BTreeMap::new(),
            character_counts: BTreeMap::new(),
            event,
            name: String::new(),
            score: ScoreId::Time,
            ascending: false,
            track: DropKey(0),
            duration_ms: 0,
            ends_at: 0,
            settings: EventSettings::default(),
            ride_cost: 0,
            entry_fee: 0,
            unk_matt: 0,
            unk_natt: 0,
            pool: 0,
            players: 0,
            friends_competing: 0,
            best: NONE,
            bracket: NONE,
            joined: false,
            share: 0,
            unk_sprt: NONE,
            post: NONE,
            max_gear_level: 0,
            public: true,
            presentation: String::new(),
            drop: DropHandle::default(),
            degs: 0,
            h2h_members: 0,
            countdown_speed: ssx_ridernet_proto::heat::CountdownSpeed::Normal.value(),
        }
    }

    pub fn fee(&self) -> u32 {
        self.entry_fee.cast_unsigned()
    }

    pub fn from_record(d: &EventData) -> Self {
        let mut e = Entry::new(d.event);
        e.copy(d);
        e
    }

    fn copy(&mut self, d: &EventData) {
        self.event = d.event;
        self.ends_at = d.ends_at;
        self.players = d.players;
        self.name = d.name.clone();
        self.score = d.win.score;
        self.ascending = d.win.sort == SortOrder::Ascending;
        self.duration_ms = d.duration_ms;
        self.track = d.track;
        self.settings = d.settings.clone();
        self.ride_cost = d.ride_cost;
        self.entry_fee = d.entry_fee;
        self.unk_matt = i32::from(d.unk_matt);
        self.pool = d.pool;
        self.presentation = d.presentation.clone();
        self.max_gear_level = d.max_gear_level;
        self.degs = d.network as u8;
        self.countdown_speed = d.countdown_speed.unwrap_or_default().value();
        self.h2h_members = d.h2h_members.unwrap_or(0);
    }
}

pub struct Frame<'a> {
    pub online: &'a mut dyn Online,
    pub now: u32,
    pub dt: f32,
    pub clock_ms: u64,
    pub messages: &'a mut Vec<Message>,
    pub notifications: &'a Notifications,
    pub drops: &'a mut dyn UiDrops,
}

#[derive(Debug, Default)]
pub struct EventCache {
    pub entries: Vec<Entry>,
    pub forwarded: Vec<EventBrackets>,
    pub tracks: BTreeSet<u32>,
    pub active: Vec<EventId>,
    pub info_subscribed: Vec<EventId>,
    pub joined: Vec<EventId>,
    pub current: Option<EventId>,
    pub listener: bool,
    query_timer: f32,
    info_timer: f32,
    public_req: Option<(Pending<QueryPublicEvents>, QueryPublicEventsRequest)>,
    stale_public: Vec<(Pending<QueryPublicEvents>, QueryPublicEventsRequest)>,
    asked_last: Option<u32>,
    pub answered: bool,
    pub map: BTreeMap<u32, DropHandle>,
    pub built: bool,
    pub generated: GeneratedDrops,
    dirty: bool,
    resubscribe: bool,
    resubscribe_at: Option<u64>,
    pub brackets_note: Option<Subscription>,
    pub info_note: Option<Subscription>,
    event_reqs: Vec<(EventId, Pending<QueryEvent>)>,
    pub no_completion: NoCompletion,
    pub presentations: presentation::Presentations,
    pub notes: Vec<String>,
}

impl EventCache {
    pub fn get(&self, event: EventId) -> Option<&Entry> {
        self.entries.iter().find(|e| e.event == event)
    }

    pub(crate) fn get_mut(&mut self, event: EventId) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.event == event)
    }

    pub fn want(&mut self, drops: impl IntoIterator<Item = DropKey>) {
        self.tracks.extend(drops.into_iter().map(|d| d.0));
    }

    pub fn renew_after_level(&mut self) {
        self.resubscribe = true;
        self.resubscribe_at = None;
    }

    pub fn tick(&mut self, f: &mut Frame<'_>) {
        self.poll(f);
        if self.resubscribe {
            let at = *self.resubscribe_at.get_or_insert(f.clock_ms);
            if f.clock_ms.saturating_sub(at) <= RESUBSCRIBE_MS {
                return;
            }
            self.subscribe_joined(f.online, f.notifications);
            self.resubscribe = false;
            self.resubscribe_at = None;
        }
        let mut i = 0;
        while i < self.entries.len() {
            if f.now < self.entries[i].ends_at {
                i += 1;
                continue;
            }
            let e = self.entries.remove(i);
            {
                let (_, mut g) = self.split();
                fill::end_entry(&mut g, &e, f.drops);
            }
            // PORT(choice): an expired public entry wants its drop again only when the drop is the game's
            // (0x82EACAF0 / FUN_82EABF40 on `Frame::drops`): 0x82417E68 put every expired public entry's TRCK into the
            // wanted set (+0x9A634), and 0x824160E0 gives a record on a drop that is not the game's ENDT 0, so such a
            // drop (a create's answer names any drop) would be asked for every 30 s for good. The console re-wanted it.
            if e.public && f.drops.lookup(e.track.0).valid() {
                self.tracks.insert(e.track.0);
            }
            self.joined.retain(|&j| j != e.event);
            self.dirty = true;
            f.messages.push(Message::Expired { track: e.track, event: e.event, pool: e.pool, players: e.players });
        }
        if std::mem::take(&mut self.dirty) {
            f.messages.push(Message::DataChanged);
        }
        self.query_timer -= f.dt;
        if self.query_timer < 0.0 && !self.tracks.is_empty() && self.public_req.is_none() {
            let request = QueryPublicEventsRequest { tracks: self.query_tracks() };
            match online::send::<QueryPublicEvents>(f.online, &request) {
                Ok(p) => self.public_req = Some((p, request)),
                Err(e) => self.notes.push(format!("liveevents: the public events not asked: {e}")),
            }
            self.query_timer = QUERY_PERIOD_S;
        }
        self.sync_info(f);
    }

    // PORT(choice): more wanted drops than one query takes (265, every ui_drop collection of the disc; a package's
    // added drops can pass it) are asked in turns of 265, one turn a query (30 s), so every one is asked and the
    // query is always one the service takes. The console named the whole set in one query (0x82417E68; the set
    // +0x9A634 had no cap).
    fn query_tracks(&mut self) -> Vec<DropKey> {
        let after = self.asked_last.filter(|_| self.tracks.len() > MAX_QUERY_TRACKS);
        let tracks: Vec<DropKey> = match after {
            None => self.tracks.iter().take(MAX_QUERY_TRACKS).map(|&t| DropKey(t)).collect(),
            Some(last) => {
                let past = self.tracks.range((Bound::Excluded(last), Bound::Unbounded));
                past.chain(self.tracks.range(..=last)).take(MAX_QUERY_TRACKS).map(|&t| DropKey(t)).collect()
            }
        };
        self.asked_last = tracks.last().map(|d| d.0);
        tracks
    }
}

impl EventCache {
    fn poll(&mut self, f: &mut Frame<'_>) {
        if let Some((pending, _)) = &self.public_req
            && let Status::Ready(end) = pending.poll(f.online)
            && let Some((_, asked)) = self.public_req.take()
        {
            self.public_answer(f, end, &asked);
        }
        let mut i = 0;
        while i < self.stale_public.len() {
            let Status::Ready(end) = self.stale_public[i].0.poll(f.online) else {
                i += 1;
                continue;
            };
            let (_, asked) = self.stale_public.remove(i);
            if let Some(current) = self.public_req.take() {
                self.stale_public.push(current);
            }
            self.public_answer(f, end, &asked);
        }
        let named = self.entries.iter().map(|e| e.presentation.as_str());
        self.dirty |= self.presentations.poll(f.online, named);
        let mut ended = Vec::new();
        self.event_reqs.retain(|&(event, req)| match req.poll(f.online) {
            Status::Ready(end) => {
                ended.push((event, end));
                false
            }
            Status::Pending => true,
        });
        for (event, end) in ended {
            self.event_answer(f, event, end);
        }
        self.no_completion.take(f.online);
    }

    fn public_answer(
        &mut self,
        f: &mut Frame<'_>,
        end: Result<PublicEvents, OnlineError>,
        asked: &QueryPublicEventsRequest,
    ) {
        self.answered = true;
        let end = end.and_then(|answer| match answer.answers(asked) {
            Ok(()) => Ok(answer),
            Err(e) => Err(OnlineError::InvalidAnswer(format!("queryPublicEvents: {e}"))),
        });
        match end {
            Ok(answer) => self.public_events(f, answer),
            Err(e) => self.notes.push(format!("liveevents: no public events: {e}")),
        }
    }

    fn public_events(&mut self, f: &mut Frame<'_>, answer: PublicEvents) {
        for d in answer.events {
            let i = match self.entries.iter().position(|e| e.event == d.event) {
                Some(i) => i,
                None if self.room(d.event) => {
                    self.entries.push(Entry::new(d.event));
                    self.dirty = true;
                    self.entries.len() - 1
                }
                None => continue,
            };
            self.tracks.remove(&d.track.0);
            let (entries, mut g) = self.split();
            if let Some(e) = entries.get_mut(i) {
                e.public = true;
                fill::fill(&mut g, e, f, &d);
            }
        }
    }

    fn room(&mut self, event: EventId) -> bool {
        if self.entries.len() < MAX_ENTRIES {
            return true;
        }
        self.notes.push(format!("liveevents: event {} not cached: {MAX_ENTRIES} events held", event.get()));
        false
    }

    pub fn query_event(&mut self, online: &mut dyn Online, event: EventId, track: DropKey, ends_at: u32, fee: i32) {
        if !self.room(event) {
            return;
        }
        let mut e = Entry::new(event);
        e.track = track;
        e.ends_at = ends_at;
        e.entry_fee = fee;
        e.unk_matt = 0x7FFF;
        e.unk_natt = 1;
        e.public = false;
        self.entries.push(e);
        match online::send::<QueryEvent>(online, &EventRequest { event }) {
            Ok(p) => self.event_reqs.push((event, p)),
            Err(err) => self.notes.push(format!("liveevents: event {} not asked: {err}", event.get())),
        }
    }

    fn event_answer(&mut self, f: &mut Frame<'_>, event: EventId, end: Result<EventData, OnlineError>) {
        match end {
            Ok(d) => {
                let (entries, mut g) = self.split();
                let found = entries.iter_mut().find(|e| e.event == d.event);
                let filled = found.is_some();
                if let Some(e) = found {
                    fill::fill(&mut g, e, f, &d);
                }
                self.dirty |= filled;
            }
            Err(OnlineError::Refused(a)) if a.code.blaze_code() == INVALID_EVENT_ID => {
                if let Some(e) = self.get_mut(event) {
                    e.ends_at = 0;
                }
                f.messages.push(Message::EventGone { event });
            }
            Err(e) => self.notes.push(format!("liveevents: event {} not answered: {e}", event.get())),
        }
    }

    pub fn generated_entry(&self, drop: &DropHandle, drop_type: ssx_assets::career::DropType) -> Option<&Entry> {
        match self.copy_generated(drop, drop_type) {
            Generated::Found(e) => Some(e),
            Generated::Last(_) | Generated::Untouched => None,
        }
    }

    pub fn copy_generated(&self, drop: &DropHandle, drop_type: ssx_assets::career::DropType) -> Generated<'_> {
        if !self.answered || !drop.valid() || drop_type != ssx_assets::career::DropType::Custom {
            return Generated::Untouched;
        }
        match self.entries.iter().find(|e| e.drop.key() == drop.key()) {
            Some(e) => Generated::Found(e),
            None => self.entries.last().map_or(Generated::Untouched, Generated::Last),
        }
    }

    pub fn insert_created(&mut self, f: &mut Frame<'_>, d: &EventData, joined: bool) -> u32 {
        if !self.room(d.event) {
            return 0;
        }
        let mut e = Entry::new(d.event);
        e.unk_sprt = 0;
        e.joined = joined;
        let (_, mut g) = self.split();
        fill::fill(&mut g, &mut e, f, d);
        let key = e.drop.key();
        self.entries.push(e);
        self.dirty = true;
        key
    }

    pub fn update(&mut self, event: EventId, state: &CompetingState) {
        let Some(e) = self.get_mut(event) else { return };
        let was_joined = e.joined;
        e.unk_natt = state.user.unk_natt;
        e.bracket = raw(state.user.bracket);
        e.best = raw(state.user.best_score);
        e.joined = state.user.joined;
        e.share = state.user.share;
        e.pool = state.pool;
        e.ends_at = state.ends_at;
        e.players = state.players;
        e.h2h_members = state.h2h_members.unwrap_or(0);
        if !was_joined && state.user.joined {
            self.renew_joined(event);
        }
    }

    pub(crate) fn renew_joined(&mut self, event: EventId) {
        if let Err(at) = self.joined.binary_search(&event) {
            self.joined.insert(at, event);
        }
    }
}

const INVALID_EVENT_ID: u32 = 0x0002_0800;

#[derive(Debug, Default)]
pub struct NoCompletion(Vec<RequestId>);

impl NoCompletion {
    pub(super) fn send<E>(&mut self, online: &mut dyn Online, event: EventId, notes: &mut Vec<String>)
    where
        E: ssx_ridernet_proto::Endpoint<Request = EventRequest>,
    {
        match online::send::<E>(online, &EventRequest { event }) {
            Ok(pending) => self.0.push(pending.id()),
            Err(e) => notes.push(format!("liveevents: {} for event {} not sent: {e}", E::PATH, event.get())),
        }
    }

    pub(super) fn take(&mut self, online: &mut dyn Online) {
        self.0.retain(|&id| matches!(online.poll(id), Status::Pending));
    }

    pub fn in_flight(&self) -> usize {
        self.0.len()
    }
}

impl EventCache {
    fn subscribe_joined(&mut self, online: &mut dyn Online, notifications: &Notifications) {
        self.brackets_note = Some(notifications.subscribe(lane::BRACKETS));
        for event in self.joined.clone() {
            self.no_completion.send::<SubscribeBrackets>(online, event, &mut self.notes);
        }
        if let Some(event) = self.current {
            self.no_completion.send::<SubscribeBrackets>(online, event, &mut self.notes);
        }
    }

    pub fn construct(&mut self, notifications: &Notifications) {
        self.info_note = None;
        self.brackets_note = Some(notifications.subscribe(lane::BRACKETS));
    }

    pub fn follow(&mut self, online: &mut dyn Online, notifications: &Notifications, event: Option<EventId>) {
        self.brackets_note = Some(notifications.subscribe(lane::BRACKETS));
        if let Some(old) = self.current.filter(|&c| Some(c) != event)
            && !self.joined.contains(&old)
        {
            self.no_completion.send::<UnsubscribeBrackets>(online, old, &mut self.notes);
        }
        if let Some(event) = event.filter(|&e| self.current != Some(e)) {
            self.no_completion.send::<SubscribeBrackets>(online, event, &mut self.notes);
        }
        self.current = event;
    }

    pub fn follow_matching(&mut self, mut wanted: impl FnMut(&Entry) -> bool) {
        self.active.clear();
        if !self.answered {
            return;
        }
        for e in &self.entries {
            if e.drop.valid()
                && wanted(e)
                && let Err(at) = self.active.binary_search(&e.event)
            {
                self.active.insert(at, e.event);
            }
        }
    }

    pub fn reset(&mut self, drops: &mut dyn UiDrops) {
        if let Some(current) = self.public_req.take() {
            self.stale_public.push(current);
        }
        self.answered = false;
        self.dirty = true;
        self.resubscribe = false;
        self.resubscribe_at = None;
        self.joined.clear();
        self.current = None;
        self.info_subscribed.clear();
        self.active.clear();
        let entries = std::mem::take(&mut self.entries);
        let (_, mut g) = self.split();
        for e in &entries {
            fill::end_entry(&mut g, e, drops);
        }
        self.tracks.clear();
        self.asked_last = None;
        self.presentations.clear_records();
    }

    pub fn set_active(&mut self, event: EventId) {
        self.active.clear();
        if self.answered && !self.active.contains(&event) {
            self.active.push(event);
        }
    }

    pub fn leave(&mut self, online: &mut dyn Online, notifications: &Notifications) {
        self.active.clear();
        self.info_timer = 0.0;
        self.follow(online, notifications, None);
    }

    pub fn clear_active(&mut self) {
        self.brackets_note = None;
        self.info_note = None;
        self.active.clear();
        self.info_timer = 0.0;
    }

    fn sync_info(&mut self, f: &mut Frame<'_>) {
        self.info_timer -= f.dt;
        if self.info_timer >= 0.0 {
            return;
        }
        if self.active.is_empty() {
            for event in std::mem::take(&mut self.info_subscribed) {
                self.no_completion.send::<UnsubscribeEventInfo>(f.online, event, &mut self.notes);
                self.info_note = None;
            }
        } else {
            for &event in self.info_subscribed.iter().filter(|e| !self.active.contains(e)) {
                self.no_completion.send::<UnsubscribeEventInfo>(f.online, event, &mut self.notes);
            }
            for &event in self.active.iter().filter(|e| !self.info_subscribed.contains(e)) {
                self.no_completion.send::<SubscribeEventInfo>(f.online, event, &mut self.notes);
            }
            if self.info_subscribed.is_empty() {
                self.info_note = Some(f.notifications.subscribe(lane::INFO));
            }
            self.info_subscribed = self.active.clone();
        }
        self.info_timer = INFO_PERIOD_S;
    }
}

impl EventCache {
    pub fn notifications(&mut self, messages: &mut Vec<Message>) {
        while let Some(n) = self.brackets_note.as_mut().and_then(Subscription::take) {
            if let ssx_ridernet_proto::notifications::Notification::BracketInfoUpdated(b) = n {
                self.brackets_updated(b, messages);
            }
        }
        while let Some(n) = self.info_note.as_mut().and_then(Subscription::take) {
            if let ssx_ridernet_proto::notifications::Notification::EventInfoUpdated(i) = n {
                self.info_updated(i, messages);
            }
        }
    }

    pub fn brackets_updated(&mut self, b: EventBrackets, messages: &mut Vec<Message>) {
        self.forwarded.push(b.clone());
        let current = self.current;
        let Some(e) = self.get_mut(b.event) else { return };
        if current == Some(b.event) {
            messages.push(Message::Brackets { event: b.event, brackets: b.brackets.clone() });
        }
        let (old_bracket, old_share) = (e.bracket, e.share);
        let found = b.brackets.iter().position(|x| {
            at_least(e.ascending, raw(x.top.score), e.best) && at_least(e.ascending, e.best, raw(x.bottom.score))
        });
        let index = found.map_or(0, |i| u32::try_from(i).unwrap_or(NONE));
        match found.and_then(|i| b.brackets.get(i)) {
            Some(x) => {
                e.bracket = index;
                e.share = x.pot;
            }
            None => {
                e.bracket = NONE;
                e.share = 0;
            }
        }
        if index != old_bracket || old_share != e.share {
            messages.push(Message::EntryChanged { drop: e.drop.key(), event: b.event });
        }
        if old_bracket < index {
            messages.push(Message::BracketFell { event: b.event, from: old_bracket, to: index });
        }
    }

    pub fn info_updated(&mut self, i: EventInfo, messages: &mut Vec<Message>) {
        let Some(e) = self.get_mut(i.event) else { return };
        e.pool = i.pool;
        e.players = i.players;
        e.h2h_members = i.h2h_members.unwrap_or(0);
        let drop = e.drop.key();
        if self.listener {
            messages.push(Message::InfoUpdated { event: i.event, drop });
        }
        messages.push(Message::EntryChanged { drop, event: i.event });
    }
}
