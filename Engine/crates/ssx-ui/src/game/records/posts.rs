use ssx_assets::career::Profile;
use ssx_ridernet_proto::activityfeed::{OutgoingPost, PostAnswer, PostRequest, PostToWall};
use ssx_ridernet_proto::online::{self, Online, Pending, Status};
use ssx_ridernet_proto::wall::ExploreRecord;
use ssx_ridernet_proto::{EntityId, Invalid, Reason};

use super::Failure;
use super::board::{Boards, EntryValues};
use super::feed_list;
use super::report::{ReportResult, RunReport};
use crate::game::activity::wall::{Wall, post_request};
use crate::game::friends::Friends;

pub const STAT_GHOST_NUM_UPLOADED: &str = ssx_physics::stats::STATS[0x17].0;

pub const PAST_ROW_KIND: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassedRow {
    pub kind: u32,
    pub entity: u64,
}

pub struct Parts<'a> {
    pub online: &'a mut dyn Online,
    pub me: Option<EntityId>,
    pub now: u32,
    pub feed: &'a mut Wall,
    pub boards: &'a mut Boards,
    pub profile: &'a mut Profile,
    pub friends: &'a Friends,
}

pub fn on_result(result: ReportResult, run: &RunReport, passed: &[PassedRow], parts: Parts<'_>) -> Option<RecordPost> {
    if result.error() != 0 || !run.better {
        return None;
    }
    let Parts { online, me, now, feed, boards, profile, friends } = parts;
    let post = RecordPost::send(online, friends, run, passed);
    let poster = me.map_or(0, EntityId::get);
    feed_list::insert_record(feed, feed_list::record_item(poster, now, run.track, run.board_value, run.score));
    if let Some(me) = me {
        let values = EntryValues { value: run.score, modified: now, wall: run.equip_wall_id, ghost: run.ghost };
        boards.put(run.track, me.get(), run.timed, values, 0);
    }
    profile.add_persistent_stat(STAT_GHOST_NUM_UPLOADED, 1);
    Some(post)
}

#[derive(Debug)]
pub struct RecordPost {
    pending: Option<Pending<PostToWall>>,
    end: Option<Result<PostAnswer, Failure>>,
}

impl RecordPost {
    fn send(online: &mut dyn Online, friends: &Friends, run: &RunReport, passed: &[PassedRow]) -> Self {
        let request = Self::request(run, passed, friends);
        match request.and_then(|r| online::send::<PostToWall>(online, &r).map_err(Failure::from)) {
            Ok(pending) => Self { pending: Some(pending), end: None },
            Err(failure) => Self { pending: None, end: Some(Err(failure)) },
        }
    }

    pub fn request(run: &RunReport, passed: &[PassedRow], friends: &Friends) -> Result<PostRequest, Failure> {
        let past = passed
            .iter()
            .filter(|row| row.kind == PAST_ROW_KIND)
            .map(|row| EntityId::new(row.entity).ok_or(Invalid { field: "unk_past", reason: Reason::OutOfRange }))
            .collect::<Result<Vec<_>, Invalid>>()
            .map_err(|why| Failure::Unsendable(why.to_string()))?;
        let record = ExploreRecord {
            drop: run.track,
            unk_pscr: run.board_value,
            unk_scr: run.score,
            unk_ghst: run.ghost,
            unk_past: past,
            unk_ewid: run.equip_wall_id,
        };
        Ok(post_request(OutgoingPost::ExploreRecord(record), friends))
    }

    pub fn update(&mut self, online: &mut dyn Online) {
        if let Some(pending) = self.pending
            && let Status::Ready(end) = pending.poll(online)
        {
            self.pending = None;
            self.end = Some(end.map_err(Failure::from));
        }
    }

    pub fn end(&self) -> Option<&Result<PostAnswer, Failure>> {
        self.end.as_ref()
    }

    pub fn cancel(self, online: &mut dyn Online) {
        if let Some(pending) = self.pending {
            pending.cancel(online);
        }
    }
}
