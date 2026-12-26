use ssx_ridernet_proto::activityfeed::{DevWalls, GetDevWalls, GetWallPosts, PostType, WallPosts, WallQuery};
use ssx_ridernet_proto::online::{self, Online, Pending, Status};
use ssx_ridernet_proto::{Empty, EntityId, OnlineError};

use super::wall::{List, Reader, Wall};

pub const ERR_AUTHENTICATION_REQUIRED: u32 = 0x4004_0000;
pub const ERR_DISCONNECTED: u32 = 0x4006_0000;
pub const ERR_CANCELED: u32 = 0x4009_0000;
pub const SDK_ERR_NOT_CONNECTED: u32 = 0x8006_0000;

// PORT(choice): the port's transport ends that have no Blaze code map to the SDK's codes they stand for: offline (no
// connection for the request) to SDK_ERR_NOT_CONNECTED (0x80060000), an answer that breaks its type or does not fit
// its query, and a request not in flight, to ERR_SYSTEM (0x40010000, the code the service's own refusals carry); a
// refusal gives its Blaze code, the timeout ERR_TIMEOUT. The console's BlazeSDK handed its own connection codes; the
// sync's handlers end the op on ERR_DISCONNECTED, ERR_TIMEOUT and SDK_ERR_NOT_CONNECTED and count any other error down.
pub(crate) fn status(e: &OnlineError) -> u32 {
    match e {
        OnlineError::Refused(a) => a.code.blaze_code(),
        OnlineError::TimedOut => ssx_ridernet_proto::error::ERR_TIMEOUT,
        OnlineError::Offline => SDK_ERR_NOT_CONNECTED,
        OnlineError::InvalidAnswer(_) | OnlineError::UnknownRequest => ssx_ridernet_proto::error::ERR_SYSTEM,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Start,
    DevWalls,
    Walls,
    Pages,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Handler {
    Dev,
    Joined { own: bool },
    Kinds,
    History,
}

#[derive(Debug)]
struct Request {
    pending: Pending<GetWallPosts>,
    query: WallQuery,
    handler: Handler,
}

#[derive(Debug)]
pub struct SyncOp {
    state: State,
    dev_walls: Option<Pending<GetDevWalls>>,
    dev_ready: bool,
    requests: Vec<Request>,
    kinds: u32,
    dev: u32,
    joined: u32,
    result: u32,
    pub notes: Vec<String>,
}

impl SyncOp {
    pub fn start(wall: &mut Wall) -> Self {
        wall.clear_lists();
        SyncOp {
            state: State::Start,
            dev_walls: None,
            dev_ready: false,
            requests: Vec::new(),
            kinds: 0,
            dev: 0,
            joined: 0,
            result: 0,
            notes: Vec::new(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn update(&mut self, wall: &mut Wall, r: &mut Reader<'_>) -> Option<u32> {
        self.poll(wall, r);
        match self.state {
            State::Start => {
                self.state = State::DevWalls;
                match online::send::<GetDevWalls>(r.online, &Empty {}) {
                    Ok(pending) => self.dev_walls = Some(pending),
                    Err(e) => self.notes.push(format!("feed sync: getDevWalls not sent: {e}")),
                }
                None
            }
            State::DevWalls => {
                if self.dev_ready {
                    self.state = State::Walls;
                }
                None
            }
            State::Walls => {
                self.state = State::Pages;
                self.ask_walls(wall, r);
                None
            }
            State::Pages => {
                let none_left = self.kinds == 0 && self.dev == 0 && self.joined == 0;
                if none_left || self.requests.is_empty() {
                    self.state = State::End;
                }
                None
            }
            State::End => {
                if let Some(pending) = self.dev_walls.take() {
                    pending.cancel(r.online);
                }
                for request in self.requests.drain(..) {
                    request.pending.cancel(r.online);
                }
                Some(self.result)
            }
        }
    }

    fn ask_walls(&mut self, wall: &Wall, r: &mut Reader<'_>) {
        for &dev in &wall.dev_walls {
            self.ask(r.online, dev_page(dev, 0), Handler::Dev);
        }
        let kinds = [PostType::ExploreRecord, PostType::LikeIt, PostType::EquipmentUpdate];
        let members: Vec<EntityId> = r.friends.lists.friends.iter().flatten().map(|m| m.entity).collect();
        for member in members {
            self.joined_pages(r.online, member, 0, false);
            self.ask(r.online, query(member, &kinds, 0, 50, 0), Handler::Kinds);
        }
        if let Some(own) = r.own {
            self.joined_pages(r.online, own, 0, true);
            let own_kinds = [PostType::ExploreRecord, PostType::Unk03FE];
            self.ask(r.online, query(own, &own_kinds, 0, 50, 0), Handler::Kinds);
        }
    }

    fn joined_pages(&mut self, online: &mut dyn Online, wall: EntityId, page: u32, own: bool) {
        let types: &[PostType] =
            if own { &[PostType::LiveEventJoined, PostType::LiveEventFinished] } else { &[PostType::LiveEventJoined] };
        self.ask(online, query(wall, types, 0, 50, page), Handler::Joined { own });
        if own && page == 0 {
            self.ask(online, query(wall, &[PostType::LiveEventFinished], 2, 10, 0), Handler::History);
        }
    }

    fn ask(&mut self, online: &mut dyn Online, query: WallQuery, handler: Handler) {
        match online::send::<GetWallPosts>(online, &query) {
            Ok(pending) => {
                self.requests.push(Request { pending, query, handler });
                *self.count(handler) += 1;
            }
            Err(e) => {
                self.notes.push(format!("feed sync: page {} of wall {} not asked: {e}", query.page, query.wall.get()));
            }
        }
    }

    fn count(&mut self, handler: Handler) -> &mut u32 {
        match handler {
            Handler::Dev => &mut self.dev,
            Handler::Joined { .. } | Handler::History => &mut self.joined,
            Handler::Kinds => &mut self.kinds,
        }
    }
}

fn query(wall: EntityId, types: &[PostType], unk_stat: u32, page_size: u32, page: u32) -> WallQuery {
    WallQuery { wall, types: types.to_vec(), unk_stat, page_size, page }
}

fn dev_page(wall: EntityId, page: u32) -> WallQuery {
    query(wall, &[PostType::EquipmentUpdate, PostType::Unk03F6], 0, 10, page)
}

pub const FULL_PAGE: usize = 10;

// PORT(choice): 21 pages of a developer wall per sync, 336 for the 16 walls one sync reads at most (MAX_DEV_WALLS):
// an honest service's developer wall, in the two kinds its page asks for (0x409 and 0x3F6), comes back short by
// page 20 (the service keeps each kind on a wall within a limit of its own, below this bound); a full page 20 is a
// hostile service's, after which the sync asks no more of that wall. This and the store's
// MAX_GRANTED_STOCK (16 · 21 · 10) bound what a sync grants. The console asked the next page while one came back with
// ten posts (0x82509770: the answer's list 0x28 bytes, `PIDX` + 1 into 0x82509580), with no limit of its own.
pub const MAX_DEV_PAGES: u32 = 21;

impl SyncOp {
    fn poll(&mut self, wall: &mut Wall, r: &mut Reader<'_>) {
        if let Some(pending) = self.dev_walls
            && let Status::Ready(end) = pending.poll(r.online)
        {
            self.dev_walls = None;
            self.dev_walls_answer(wall, r.own, end);
        }
        let mut i = 0;
        while i < self.requests.len() {
            match self.requests[i].pending.poll(r.online) {
                Status::Pending => i += 1,
                Status::Ready(end) => {
                    let request = self.requests.remove(i);
                    self.page_answer(wall, r, request, end);
                }
            }
        }
    }

    fn dev_walls_answer(&mut self, wall: &mut Wall, own: Option<EntityId>, end: Result<DevWalls, OnlineError>) {
        match end {
            Err(e) => {
                self.result = status(&e);
                self.state = State::End;
            }
            Ok(answer) if own.is_some() => {
                self.dev_ready = true;
                wall.dev_walls = answer.walls;
            }
            // PORT(choice): the developer walls answered without the account's id (`/v1/session` not answered yet) end
            // the op with ERR_AUTHENTICATION_REQUIRED (0x40040000) instead of holding it in state 1. 0x82509458 returns
            // without a state change when the hub has no local user (0x8250949C-0x825094B4: 0x8289E780 null or its
            // first word 0), and nothing else moves state 1 on, so the sign-in op would wait at its step 9 for good;
            // on the console the case did not arise, its Blaze login filling that user before any online op ran. The
            // port signs in apart from `/v1/session`.
            Ok(_) => {
                self.notes.push("feed sync: the developer walls came without a local user".into());
                self.result = ERR_AUTHENTICATION_REQUIRED;
                self.state = State::End;
            }
        }
    }

    fn page_answer(
        &mut self,
        wall: &mut Wall,
        r: &mut Reader<'_>,
        request: Request,
        end: Result<WallPosts, OnlineError>,
    ) {
        let Request { query, handler, .. } = request;
        let end = end.and_then(|answer| match answer.answers(&query) {
            Ok(()) => Ok(answer),
            Err(e) => Err(OnlineError::InvalidAnswer(format!("getWallPosts: {e}"))),
        });
        match end {
            Ok(WallPosts { posts }) => {
                let full = posts.len() == FULL_PAGE;
                let next = query.page.saturating_add(1);
                match handler {
                    Handler::Dev => {
                        wall.read(r, &posts, List::Dev);
                        if full && next < MAX_DEV_PAGES {
                            self.ask(r.online, dev_page(query.wall, next), Handler::Dev);
                        } else if full {
                            let wall = query.wall.get();
                            self.notes.push(format!(
                                "feed sync: page {next} of developer wall {wall} not asked (at most {MAX_DEV_PAGES})"
                            ));
                        }
                    }
                    Handler::Joined { own } => {
                        wall.read(r, &posts, List::Feed);
                        if full {
                            self.joined_pages(r.online, query.wall, next, own);
                        }
                    }
                    Handler::Kinds => wall.read(r, &posts, List::Feed),
                    Handler::History => wall.read_history(&posts, List::Feed),
                }
            }
            Err(e) => {
                let code = status(&e);
                self.notes.push(format!("feed sync: page {} of wall {}: {code:#010x}", query.page, query.wall.get()));
                if matches!(code, ERR_DISCONNECTED | ssx_ridernet_proto::error::ERR_TIMEOUT | SDK_ERR_NOT_CONNECTED) {
                    self.result = code;
                    self.state = State::End;
                    return;
                }
            }
        }
        let count = self.count(handler);
        *count = count.saturating_sub(1);
    }
}
