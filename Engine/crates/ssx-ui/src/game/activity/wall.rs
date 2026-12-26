use ssx_assets::career::DropType;
use ssx_assets::career::profile::Profile;
use ssx_assets::career::store::StoreItem;
use ssx_ridernet_proto::activityfeed::{
    DeleteWallPosts, GetGameUpdateDescs, OutgoingPost, PostId, PostRef, PostRequest, PostToWall, TouchWallPost,
    WallContent, WallPost,
};
use ssx_ridernet_proto::liveevents::EventId;
use ssx_ridernet_proto::online::{self, Online, Pending, Status};
use ssx_ridernet_proto::wall::{ExploreRecord, GenericDrop, LiveEventFinished};
use ssx_ridernet_proto::{DropKey, EntityId};

use super::equipment;
use super::joined::{self, Joined};
use super::wall_menu::drop_type_value;
use super::welcome::ResultRow;
use crate::game::friends::Friends;
use crate::game::liveevents::cache::EventCache;
use crate::game::liveevents::drops::DropHandle;
use crate::game::records::board::{Boards, EntryValues};

pub const MAX_FEED_ITEMS: usize = 100;
pub const MAX_DEV_ITEMS: usize = 25;
// PORT(choice): at most 1 024 listed results; an entry past them is not listed (its post is still touched, its stat
// still added, its item still made). The console's array grew with every result 0x82457820 appended and nothing in
// the image clears it (the `li r4,0xF` calls: 0x82457820 appends, 0x82614008 and 0x82454910 read); the welcome hub
// reads only its first four entries (0x82614108). The bound keeps a hostile service's pages, sync after sync, from
// growing it.
pub const MAX_LISTED: usize = 1024;

pub fn post_request(post: OutgoingPost, friends: &Friends) -> PostRequest {
    PostRequest { post, targets: friends.post_targets() }
}

pub const BRACKET_STATS: [&str; 4] = [
    ssx_physics::stats::STATS[0x1A].0,
    ssx_physics::stats::STATS[0x1B].0,
    ssx_physics::stats::STATS[0x1C].0,
    ssx_physics::stats::STATS[0x1D].0,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Feed,
    Dev,
    Geotags,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SenderType {
    pub component: u16,
    pub kind: u16,
}

impl SenderType {
    pub const USER: SenderType = SenderType { component: 0x7802, kind: 1 };
    pub const NONE: SenderType = SenderType { component: 0, kind: 0 };
}

// PORT(choice): every service post's sender is a RiderNet account, so its item gets the user type {0x7802, 1}, the words
// the console's user object gives its own id (0x82C0EE00); the port's protocol carries `SEND` as the account's id alone
// (`WallPost::sender`, an `EntityId`), the type is not sent. The console copied the server's `SEND` object id, its
// component and type words with the int64, into the item's +0x330 / +0x332.
pub const POST_SENDER_TYPE: SenderType = SenderType::USER;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub post: PostId,
    pub sender: u64,
    pub sender_type: SenderType,
    pub time: u32,
    pub flag: u8,
    pub payload: Payload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    Text { body: String },
    LikeIt { drop: DropKey, mode: u32 },
    Unk03FF { drop: DropKey, mode: u32, title: String, body: String },
    ExploreRecord { drop: DropKey, board_value: u32, value: u32 },
    LiveEventFinished(LiveEventFinished),
    LiveEventJoined { event: EventId, unk_sprt: u32 },
    GeotagPlaced { drop: DropKey },
    GeotagCollected { text: String, collector: String },
}

impl Payload {
    pub const fn kind(&self) -> u32 {
        match self {
            Self::Text { .. } => 1,
            Self::LikeIt { .. } => 3,
            Self::Unk03FF { .. } => 5,
            Self::ExploreRecord { .. } => 8,
            Self::LiveEventJoined { .. } => super::joined::KIND,
            Self::LiveEventFinished(_) => 0xB,
            Self::GeotagPlaced { .. } => 0xF,
            Self::GeotagCollected { .. } => 0x11,
        }
    }
}

pub struct Reader<'a> {
    pub online: &'a mut dyn Online,
    pub own: Option<EntityId>,
    pub drops: &'a dyn Fn(DropKey) -> bool,
    pub profile: &'a mut Profile,
    pub friends: &'a mut Friends,
    pub boards: &'a mut Boards,
    pub timed: &'a dyn Fn(DropKey) -> bool,
    pub events: &'a mut EventCache,
    pub store: equipment::Store<'a>,
    pub now: u32,
}

#[derive(Debug, Default)]
pub struct Wall {
    feed: Vec<Item>,
    dev: Vec<Item>,
    geotags: Vec<Item>,
    pub dev_walls: Vec<EntityId>,
    pub listed: Vec<ResultRow>,
    pub equipment_updates: Vec<equipment::Slot>,
    touches: Vec<Pending<TouchWallPost>>,
    posts: Vec<Pending<PostToWall>>,
    deletes: Vec<Pending<DeleteWallPosts>>,
    globe_repost: bool,
    pub sponsored: super::sponsored::Sponsored,
    pub head_to_head: bool,
    pub game_updates: super::game_updates::GameUpdates,
    game_update_requests: Vec<Pending<GetGameUpdateDescs>>,
    pub notes: Vec<String>,
}

impl Wall {
    pub fn items(&self, list: List) -> &[Item] {
        match list {
            List::Feed => &self.feed,
            List::Dev => &self.dev,
            List::Geotags => &self.geotags,
        }
    }

    pub fn clear_lists(&mut self) {
        self.feed.clear();
        self.dev.clear();
    }

    pub fn state_changed(&mut self, status: i32) {
        if status < 6 {
            self.feed.clear();
            self.dev.clear();
            self.geotags.clear();
        }
    }

    pub fn insert(&mut self, list: List, item: Item) {
        let (items, max) = match list {
            List::Feed => (&mut self.feed, MAX_FEED_ITEMS),
            List::Dev => (&mut self.dev, MAX_DEV_ITEMS),
            List::Geotags => (&mut self.geotags, MAX_FEED_ITEMS),
        };
        let at = items.iter().position(|i| i.time < item.time).unwrap_or(items.len());
        items.insert(at, item);
        if items.len() == max {
            items.pop();
        }
    }

    pub fn read(&mut self, r: &mut Reader<'_>, posts: &[WallPost], list: List) {
        for post in posts {
            if let Some(payload) = self.parse(r, post, list) {
                let item = Item {
                    post: post.post,
                    sender: post.sender.get(),
                    sender_type: POST_SENDER_TYPE,
                    time: post.time,
                    flag: post.unk_stat & 3,
                    payload,
                };
                self.insert(list, item);
            }
        }
    }

    fn parse(&mut self, r: &mut Reader<'_>, post: &WallPost, list: List) -> Option<Payload> {
        match &post.content {
            WallContent::LikeIt(GenericDrop { drop, mode }) => {
                (r.drops)(*drop).then_some(Payload::LikeIt { drop: *drop, mode: *mode })
            }
            WallContent::ExploreRecord(record) if r.own.map_or(0, EntityId::get) == post.sender.get() => {
                own_record(r, record)
            }
            WallContent::ExploreRecord(record) => friend_record(self, r, post.sender, post.time, record),
            WallContent::Unk03FE => {
                (!post.title.is_empty() && !post.body.is_empty()).then(|| Payload::Text { body: post.body.clone() })
            }
            WallContent::LiveEventFinished(finished) => {
                self.list_result(r, post.post, finished);
                Some(Payload::LiveEventFinished(*finished))
            }
            WallContent::LiveEventJoined(data) => {
                let mut j = Joined {
                    online: &mut *r.online,
                    events: &mut *r.events,
                    own: r.own,
                    drops: r.drops,
                    race: r.timed,
                    now: r.now,
                };
                let built = joined::joined(self, &mut j, post, data);
                built.then_some(Payload::LiveEventJoined { event: data.event, unk_sprt: data.unk_sprt })
            }
            WallContent::EquipmentUpdate(_) if r.own.map_or(0, EntityId::get) == post.sender.get() => None,
            WallContent::EquipmentUpdate(update) => {
                let grant = equipment::grant(update, r.now, r.store.now_ms)?;
                if list == List::Dev {
                    let note = equipment::grant_to_store(r.profile, &mut r.store, &grant);
                    self.notes.push(note);
                } else {
                    equipment::keep(&mut self.equipment_updates, post.sender, grant);
                }
                None
            }
            WallContent::Unk03FF(GenericDrop { drop, mode }) => {
                self.delete(r.online, post.post);
                (r.drops)(*drop).then(|| Payload::Unk03FF {
                    drop: *drop,
                    mode: *mode,
                    title: post.title.clone(),
                    body: post.body.clone(),
                })
            }
            WallContent::Unk03F6(_) | WallContent::LiveEventStartedCompeting(_) => None,
            WallContent::Message | WallContent::GeotagPlaced(_) => None,
        }
    }

    pub fn read_history(&mut self, posts: &[WallPost], list: List) {
        for post in posts {
            if let WallContent::LiveEventFinished(finished) = &post.content {
                let payload = Payload::LiveEventFinished(*finished);
                let item = Item {
                    post: post.post,
                    sender: post.sender.get(),
                    sender_type: POST_SENDER_TYPE,
                    time: post.time,
                    flag: post.unk_stat & 3,
                    payload,
                };
                self.insert(list, item);
            }
        }
    }

    fn list_result(&mut self, r: &mut Reader<'_>, post: PostId, finished: &LiveEventFinished) {
        if self.listed.len() < MAX_LISTED {
            let row = ResultRow {
                post: post.get(),
                drop: finished.drop.0,
                bracket: finished.bracket as i32,
                earned: finished.earned as i32,
            };
            self.listed.push(row);
        }
        self.touch(r.online, post);
        if let Some(stat) = BRACKET_STATS.get(finished.bracket as usize) {
            r.profile.add_persistent_stat(stat, 1);
        }
    }

    fn touch(&mut self, online: &mut dyn Online, post: PostId) {
        match online::send::<TouchWallPost>(online, &PostRef { post }) {
            Ok(pending) => self.touches.push(pending),
            Err(e) => self.notes.push(format!("feed: post {} not touched: {e}", post.get())),
        }
    }

    pub fn like_it(
        &mut self,
        online: &mut dyn Online,
        friends: &Friends,
        drop: DropKey,
        handle: &DropHandle,
        drop_type: DropType,
        live: &EventCache,
    ) -> bool {
        if !handle.valid() {
            return false;
        }
        let (posted, mode) = match drop_type {
            DropType::Custom => match live.generated_entry(handle, drop_type) {
                Some(e) => (DropKey(e.event.get()), 3),
                None => return false,
            },
            t => (drop, drop_type_value(t).cast_unsigned()),
        };
        let request = post_request(OutgoingPost::LikeIt(GenericDrop { drop: posted, mode }), friends);
        match online::send::<PostToWall>(online, &request) {
            Ok(pending) => {
                self.posts.push(pending);
                true
            }
            Err(e) => {
                self.notes.push(format!("feed: the favourite of {:#010x} not posted: {e}", drop.0));
                false
            }
        }
    }

    pub fn geotag_placed(
        &mut self,
        online: &mut dyn Online,
        friends: &Friends,
        drop: DropKey,
        drop_type: DropType,
    ) -> bool {
        let post = GenericDrop { drop, mode: drop_type_value(drop_type).cast_unsigned() };
        let request = post_request(OutgoingPost::GeotagPlaced(post), friends);
        match online::send::<PostToWall>(online, &request) {
            Ok(pending) => {
                self.posts.push(pending);
                true
            }
            Err(e) => {
                self.notes.push(format!("feed: the placement on {:#010x} not posted: {e}", drop.0));
                false
            }
        }
    }

    pub fn equipment_update(&mut self, online: &mut dyn Online, friends: &Friends, item: &StoreItem) -> bool {
        let Some(update) = equipment::update_of(item) else { return false };
        let wall = item.wall_id as u32;
        let request = post_request(OutgoingPost::EquipmentUpdate(update), friends);
        match online::send::<PostToWall>(online, &request) {
            Ok(pending) => {
                self.posts.push(pending);
                true
            }
            Err(e) => {
                self.notes.push(format!("feed: the equipment update of wall id {wall:#x} not posted: {e}"));
                false
            }
        }
    }

    pub fn delete(&mut self, online: &mut dyn Online, post: PostId) {
        match online::send::<DeleteWallPosts>(online, &PostRef { post }) {
            Ok(pending) => self.deletes.push(pending),
            Err(e) => self.notes.push(format!("feed: post {} not deleted: {e}", post.get())),
        }
    }

    pub fn put_record(
        &mut self,
        boards: &mut Boards,
        timed: bool,
        sender: u64,
        time: u32,
        record: &ExploreRecord,
        own: Option<EntityId>,
    ) -> u64 {
        let values =
            EntryValues { value: record.unk_scr, modified: time, wall: record.unk_ewid, ghost: record.unk_ghst };
        let bits = boards.put(record.drop, sender, timed, values, own.map_or(0, EntityId::get)).unwrap_or(0);
        self.globe_repost = true;
        bits
    }

    pub fn take_globe_repost(&mut self) -> bool {
        std::mem::take(&mut self.globe_repost)
    }

    pub fn request_game_updates(&mut self, online: &mut dyn Online, lang: u32) {
        match super::game_updates::send(&mut self.game_updates, online, lang) {
            Ok(pending) => self.game_update_requests.push(pending),
            Err(e) => self.notes.push(format!("TU2 0x8241A780: getGameUpdateDescs not sent: {e}")),
        }
    }

    pub fn poll(&mut self, online: &mut dyn Online) {
        self.touches.retain(|p| matches!(p.poll(online), Status::Pending));
        self.posts.retain(|p| matches!(p.poll(online), Status::Pending));
        self.deletes.retain(|p| matches!(p.poll(online), Status::Pending));
        super::game_updates::poll(&mut self.game_updates, &mut self.game_update_requests, online);
    }

    pub fn in_flight(&self) -> bool {
        !self.touches.is_empty()
            || !self.posts.is_empty()
            || !self.deletes.is_empty()
            || !self.game_update_requests.is_empty()
    }

    pub fn cancel(&mut self, online: &mut dyn Online) {
        for p in self.touches.drain(..) {
            p.cancel(online);
        }
        for p in self.posts.drain(..) {
            p.cancel(online);
        }
        for p in self.deletes.drain(..) {
            p.cancel(online);
        }
        for p in self.game_update_requests.drain(..) {
            p.cancel(online);
        }
    }
}

fn own_record(r: &Reader<'_>, record: &ExploreRecord) -> Option<Payload> {
    if !(r.drops)(record.drop) {
        return None;
    }
    let row = r.profile.explore_scores.get(&record.drop.0).filter(|row| row.score != u32::MAX)?;
    (row.score == record.unk_scr).then_some(Payload::ExploreRecord {
        drop: record.drop,
        board_value: record.unk_pscr,
        value: record.unk_scr,
    })
}

fn friend_record(
    wall: &mut Wall,
    r: &mut Reader<'_>,
    sender: EntityId,
    time: u32,
    record: &ExploreRecord,
) -> Option<Payload> {
    if !(r.drops)(record.drop) || r.friends.names.get(sender.get()).is_none() {
        return None;
    }
    wall.put_record(r.boards, (r.timed)(record.drop), sender.get(), time, record, r.own);
    let past: Vec<u64> = record.unk_past.iter().map(|id| id.get()).collect();
    r.friends.offer(r.online, &past, sender.get());
    Some(Payload::ExploreRecord { drop: record.drop, board_value: record.unk_pscr, value: record.unk_scr })
}
