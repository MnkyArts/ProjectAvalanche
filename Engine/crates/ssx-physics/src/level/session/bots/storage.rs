use ssx_assets::ghosts::GhostReplay;

use super::{BotRequest, GHOST_TYPE_SAVED};

pub const BUFFERS: usize = 6;

pub const RECORDER_BUFFERS: usize = 2;

pub const GHOST_BUFFERS: usize = BUFFERS - RECORDER_BUFFERS;

#[derive(Clone, Debug)]
struct Entry {
    key: (u32, i32),
    replay: GhostReplay,
}

#[derive(Clone, Debug, Default)]
pub struct GhostStorage {
    entries: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no free ghost buffer (the {GHOST_BUFFERS} the recorder leaves of {BUFFERS} are taken)")
    }
}

impl std::error::Error for Full {}

impl GhostStorage {
    pub fn release(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn find(&self, r: &BotRequest) -> Option<&GhostReplay> {
        if r.ghost_type == GHOST_TYPE_SAVED {
            return None;
        }
        self.entries.iter().find(|e| e.key == (r.ghost_type, r.ghost_id)).map(|e| &e.replay)
    }

    pub fn take(&mut self, r: &BotRequest, replay: &GhostReplay) -> Result<(), Full> {
        if self.find(r).is_some() {
            return Ok(());
        }
        if self.entries.len() >= GHOST_BUFFERS {
            return Err(Full);
        }
        self.entries.push(Entry { key: (r.ghost_type, r.ghost_id), replay: replay.clone() });
        Ok(())
    }
}

pub fn enter_list(list: &mut Vec<BotRequest>, r: BotRequest) -> bool {
    let key = (r.ghost_type, r.ghost_id);
    if r.ghost_id == -1 || r.ghost_type == 0 || list.iter().any(|e| (e.ghost_type, e.ghost_id) == key) {
        return false;
    }
    list.push(r);
    true
}
