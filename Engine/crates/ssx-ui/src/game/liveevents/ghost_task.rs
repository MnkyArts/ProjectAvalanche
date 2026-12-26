use ssx_ridernet_proto::locker::GhostCategory;

use super::{LiveEvents, Parts};
use crate::game::records::upload::GhostUpload;

#[derive(Debug, Default)]
pub enum GhostTask {
    #[default]
    Idle,
    Recording {
        left: Option<i32>,
    },
    Uploading(GhostUpload),
}

pub fn upload_expiry(left: u32, now: u32) -> i32 {
    if left == 0 { 0 } else { now.wrapping_add(left / 1000).cast_signed() }
}

impl LiveEvents {
    pub(super) fn start_ghost_task(&mut self) {
        self.ghost_task = GhostTask::Recording { left: self.timing.left(self.clock_ms) };
    }

    pub fn awaits_ghost_recording(&self) -> bool {
        matches!(self.ghost_task, GhostTask::Recording { .. })
    }

    // PORT(choice): a recording the port cannot write (`None`: a pose sample without its block) or a file the upload
    // refuses to send ends the upload as the Locker job's failure (status 2), as the Explore task's does; the console's
    // deflate wrote every recording it was given.
    pub fn ghost_recording(&mut self, p: &mut Parts<'_>, file: Option<Vec<u8>>) {
        let GhostTask::Recording { left } = self.ghost_task else { return };
        self.ghost_task = GhostTask::Idle;
        // PORT(choice): with no ping answered since the manager was made the time left is 0, so `EDAT` is 0 (no
        // expiry). The console uploaded bytes no code of its own wrote: the start answer's error sets +0x3F8 alone
        // (0x8242DE4C), a ping's error answer too (0x8241C504 `bne` to 0x8241C5A4, the `stb` at 0x8241C5AC), only a
        // ping's success writes +0x3F4 (0x8241C540); the timer +0x2D8 is made stopped (0x8242F78C…0x8242F79C:
        // 0x82FFA838 with r5 0), so 0x82FEE198 reads 0 and the time left is +0x3F4 itself; the constructor 0x8242F708
        // writes +0x3F0 (0x8242F7F0) and +0x3F8 (0x8242F7FC), not +0x3F4; the manager's 0x458 bytes come from the "FE"
        // category (0x8255DFB8(6) → 0x82361280, vt+0x8 at 0x8239B888), whose allocation clears only with bit 2 of the
        // category's flags (0x82361B14…0x82361B2C, `rlwinm` at 0x82361BDC); that word is 0 from the category's
        // constructor (0x82360464), the boot setup writes the "FE" category's back unchanged (0x82565E4C…0x82565E50,
        // 0x82565E70…0x82565E74; the audio categories take `|= 6` with 0xCD / 0xFE, 0x82565AD4…0x82565AF4), and its
        // heaps FE_SBA and FE_GEN carry no `fill` (the script lines 0x8204D130, 0x8204D178). So the console sent what
        // the heap held there before, which the image does not determine.
        let left = left.map_or(0, i32::cast_unsigned);
        let expires = upload_expiry(left, p.now);
        let Some(file) = file else {
            self.notes.push("liveevents: the ghost task's upload has no recording".into());
            self.ghost_uploaded(p, 2, Some(-1));
            return;
        };
        match GhostUpload::start(p.online, GhostCategory::LiveEvent, expires, file) {
            Ok(job) => {
                self.notes.push(format!("liveevents: the run's ghost uploads (EDAT {expires})"));
                self.ghost_task = GhostTask::Uploading(job);
            }
            Err(e) => {
                self.notes.push(format!("liveevents: the ghost task's upload failed at its start: {e:?}"));
                self.ghost_uploaded(p, 2, Some(-1));
            }
        }
    }

    pub(super) fn ghost_task_frame(&mut self, p: &mut Parts<'_>) {
        self.owner_groups.retain_mut(|group| {
            group.update(p.online);
            group.failed().is_none()
        });
        let GhostTask::Uploading(job) = &mut self.ghost_task else { return };
        let Some(end) = job.update(p.online) else { return };
        let group = job.take_owner_group();
        self.owner_groups.extend(group);
        self.ghost_task = GhostTask::Idle;
        let status = if end.failed { 2 } else { 0 };
        self.notes.push(format!("liveevents: the ghost task ended: status {status}, ghost {}", end.ghost));
        self.ghost_uploaded(p, status, Some(end.ghost));
    }
}

#[cfg(test)]
mod tests;
