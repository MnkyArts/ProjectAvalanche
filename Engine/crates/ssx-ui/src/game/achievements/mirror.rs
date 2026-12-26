use ssx_assets::career::save::achievements::Unlocked;
use ssx_ridernet_proto::EntityId;
use ssx_ridernet_proto::achievements::{self as proto, Sync, Unlock, is_title_id};
use ssx_ridernet_proto::online::{self, Online, Pending, Status};

// PORT(choice): a failed sync is sent again after 60 s (the service's rate for it is one every 10 s with a burst of
// 6); the console's unlocks went to XAM and Xbox Live, which synced them itself.
pub const RETRY_SECONDS: f32 = 60.0;

#[derive(Default)]
pub struct Mirror {
    account: Option<EntityId>,
    due: bool,
    pending: Option<(EntityId, Pending<Sync>)>,
    wait: f32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Synced {
    Nothing,
    Merged { added: Vec<u16>, changed: bool },
    Failed(String),
}

impl Mirror {
    pub fn unlocked(&mut self) {
        self.due = true;
    }

    pub fn update(&mut self, dt: f32, online: &mut dyn Online, me: Option<EntityId>, record: &mut Unlocked) -> Synced {
        self.wait = (self.wait - dt.max(0.0)).max(0.0);
        if let Some((sent_for, pending)) = self.pending.take() {
            return match pending.poll(online) {
                Status::Pending => {
                    self.pending = Some((sent_for, pending));
                    Synced::Nothing
                }
                Status::Ready(Ok(_)) if me != Some(sent_for) => {
                    self.due = true;
                    Synced::Nothing
                }
                Status::Ready(Ok(set)) => {
                    let (added, changed) = record.merge(set.achievements.iter().map(|u| (u.id, u.time)));
                    self.account = Some(sent_for);
                    Synced::Merged { added, changed }
                }
                Status::Ready(Err(e)) => {
                    (self.due, self.wait) = (true, RETRY_SECONDS);
                    Synced::Failed(e.to_string())
                }
            };
        }
        let Some(me) = me else {
            self.account = None;
            return Synced::Nothing;
        };
        if self.account != Some(me) {
            self.due = true;
        }
        if !self.due || self.wait > 0.0 {
            return Synced::Nothing;
        }
        let body = proto::Unlocked {
            achievements: record
                .iter()
                .filter(|(id, _)| is_title_id(*id))
                .map(|(id, time)| Unlock { id, time })
                .collect(),
        };
        match online::send::<Sync>(online, &body) {
            Ok(pending) => {
                self.pending = Some((me, pending));
                self.due = false;
                Synced::Nothing
            }
            Err(e) => {
                (self.due, self.wait) = (true, RETRY_SECONDS);
                Synced::Failed(e.to_string())
            }
        }
    }

    pub fn syncing(&self) -> bool {
        self.pending.is_some()
    }
}

#[cfg(test)]
mod tests;
