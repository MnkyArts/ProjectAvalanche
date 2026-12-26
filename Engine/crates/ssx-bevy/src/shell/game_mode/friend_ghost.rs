use std::time::Instant;

use ssx_assets::ghosts::GhostReplay;
use ssx_physics::session::bots::{GHOST_TYPE_FRIEND, GHOST_TYPE_LIVE_EVENT};
use ssx_ridernet_proto::Online;
use ssx_ridernet_proto::locker::ContentId;
use ssx_ui::game::records::ghost_cache::GhostCache;
use ssx_ui::game::records::ghost_fetch::{Cached, GhostFetch};

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(super) struct FriendFetch {
    pub drop: u32,
    pub id: i32,
    fetch: GhostFetch,
}

impl FriendFetch {
    pub fn start(online: &mut dyn Online, cache: Option<GhostCache>, drop: u32, id: i32) -> Result<Self, String> {
        Self::start_kind(online, cache, GHOST_TYPE_FRIEND, drop, id)
    }

    pub fn start_kind(
        online: &mut dyn Online,
        cache: Option<GhostCache>,
        ghost_type: u32,
        drop: u32,
        id: i32,
    ) -> Result<Self, String> {
        let content = ContentId::new(id).ok_or_else(|| format!("{id} is no Locker content id"))?;
        if ![GHOST_TYPE_FRIEND, GHOST_TYPE_LIVE_EVENT].contains(&ghost_type) {
            return Err(format!("type {ghost_type} is no Locker ghost"));
        }
        let kind = ghost_type.cast_signed();
        let started = match cache {
            Some(cache) => GhostFetch::start_cached(online, Cached { cache, accept: loads }, kind, content),
            None => GhostFetch::start(online, kind, content),
        };
        match started {
            Some(Ok(fetch)) => Ok(Self { drop, id, fetch }),
            Some(Err(e)) => Err(format!("not sent: {e}")),
            None => Err(format!("type {ghost_type} is no Locker ghost")),
        }
    }

    pub fn poll(&mut self, online: &mut dyn Online) -> Option<Result<GhostReplay, String>> {
        self.poll_at(online, Instant::now())
    }

    pub fn poll_at(&mut self, online: &mut dyn Online, now: Instant) -> Option<Result<GhostReplay, String>> {
        let bytes = match self.fetch.update_at(online, now)? {
            Ok(bytes) => bytes,
            Err(e) => return Some(Err(format!("its fetch failed: {e}"))),
        };
        Some(replay(self.id.unsigned_abs(), &bytes).map_err(|e| format!("{e:#}")))
    }

    pub fn cancel(self, online: &mut dyn Online) {
        self.fetch.cancel(online);
    }

    pub fn source(&self) -> String {
        self.fetch.source().map(ToString::to_string).unwrap_or_default()
    }

    #[cfg(test)]
    fn settle_cache(&mut self) -> Option<Result<ssx_ui::game::records::ghost_cache::Pruned, String>> {
        self.fetch.settle_cache()
    }
}

fn loads(bytes: &[u8]) -> Result<(), String> {
    replay(0, bytes).map(|_| ()).map_err(|e| format!("{e:#}"))
}

// PORT(choice): the fetched file, checked by the fetch (its content, category, size and form), is still read as hostile
// input: its `GCMP` is inflated within the replay buffer and the image parsed whole, and a ghost that fails is not drawn
// (logged); the console's `GhostManager_LoadGhostFile` 0x8253F858 takes the bytes as the Locker gave them.
// PORT(choice): another player's upload (or a cache file) is refused as a file that does not read when a value the
// playback computes with is one the recorder never writes: a time of any stream not finite or below 0, a `POSI`
// position or a `GMPY` block's trajectory point not finite or beyond 2^18 m, a `GMPY` trajectory rotation or a `SCOR`
// value not finite (the 727 disc ghosts' 329 230 samples: times 0 … 314.17 s, coordinates within 3 338.3 m, all
// finite). The racer stands on the `GMPY` trajectory the ring reads (`RewindPlayback_GhostPose` 0x82C652B0), not on the
// `POSI` read: the console took a NaN first time as the window's entry 0 and refused the rest (0x8253967C), stopped
// its feed's scan at a NaN or +inf time for good (0x824B601C…0x824B6020, the racer never finished), and lerped an
// infinite time or trajectory into NaN, the racer's position, which the port's grinding player's time scale once
// turned into a panic (rnhostile10, findings 1 and 3).
fn replay(id: u32, bytes: &[u8]) -> anyhow::Result<GhostReplay> {
    let file = ssx_formats::ghost::read_any(bytes)?;
    GhostReplay::from_file(id, &file)
}
