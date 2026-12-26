use ssx_ridernet_proto::online::{self, Pending};
use ssx_ridernet_proto::stats::{BoardRequest, GetKeyScopesMap, GetStatGroup, GetStatsByGroupAsync};
use ssx_ridernet_proto::{DropKey, Empty, EntityId, Online, Status, Validate};

use super::Failure;
use super::board::{Boards, Columns};

pub const MAX_VIEWS: usize = 10;

#[derive(Debug)]
pub struct BoardFetch {
    stage: Stage,
    tracks: Vec<DropKey>,
    entities: Vec<EntityId>,
    next: usize,
    columns: Columns,
    views: Vec<(DropKey, Pending<GetStatsByGroupAsync>)>,
}

#[derive(Debug)]
enum Stage {
    KeyScopes(Pending<GetKeyScopesMap>),
    Group(Pending<GetStatGroup>),
    Views,
    Ended,
}

impl BoardFetch {
    pub fn start(online: &mut dyn Online, tracks: &[DropKey], entities: &[EntityId]) -> Result<Self, Failure> {
        let mut tracks = tracks.to_vec();
        tracks.sort_unstable();
        tracks.dedup();
        let mut entities = entities.to_vec();
        entities.sort_unstable();
        entities.dedup();
        let check = BoardRequest { entities: entities.clone(), track: DropKey(0) };
        check.validate().map_err(|why| Failure::Unsendable(format!("the board request: {why}")))?;
        let pending = online::send::<GetKeyScopesMap>(online, &Empty {})?;
        Ok(Self {
            stage: Stage::KeyScopes(pending),
            tracks,
            entities,
            next: 0,
            columns: Columns::default(),
            views: Vec::new(),
        })
    }

    pub fn update(&mut self, online: &mut dyn Online, boards: &mut Boards) -> Option<Result<(), Failure>> {
        let end = self.step(online, boards);
        if let Some(Err(_)) = &end {
            self.cancel_views(online);
        }
        if end.is_some() {
            self.stage = Stage::Ended;
        }
        end
    }

    fn step(&mut self, online: &mut dyn Online, boards: &mut Boards) -> Option<Result<(), Failure>> {
        match &self.stage {
            Stage::KeyScopes(pending) => match pending.poll(online) {
                Status::Pending => None,
                Status::Ready(Err(error)) => Some(Err(error.into())),
                Status::Ready(Ok(Empty {})) => match online::send::<GetStatGroup>(online, &Empty {}) {
                    Ok(pending) => {
                        self.stage = Stage::Group(pending);
                        None
                    }
                    Err(error) => Some(Err(error.into())),
                },
            },
            Stage::Group(pending) => match pending.poll(online) {
                Status::Pending => None,
                Status::Ready(Err(error)) => Some(Err(error.into())),
                Status::Ready(Ok(group)) => {
                    self.columns = Columns::new(&group);
                    self.stage = Stage::Views;
                    while self.views.len() < MAX_VIEWS && self.next < self.tracks.len() {
                        if let Err(error) = self.send_view(online) {
                            return Some(Err(error));
                        }
                    }
                    self.views.is_empty().then_some(Ok(()))
                }
            },
            Stage::Views => self.poll_views(online, boards),
            Stage::Ended => None,
        }
    }

    fn poll_views(&mut self, online: &mut dyn Online, boards: &mut Boards) -> Option<Result<(), Failure>> {
        let mut at = 0;
        while at < self.views.len() {
            let (track, pending) = self.views[at];
            match pending.poll(online) {
                Status::Pending => at += 1,
                Status::Ready(Err(error)) => {
                    let _ended = self.views.remove(at);
                    return Some(Err(error.into()));
                }
                Status::Ready(Ok(answer)) => {
                    let _ended = self.views.remove(at);
                    let request = BoardRequest { entities: self.entities.clone(), track };
                    if let Err(why) = answer.answers(&request) {
                        return Some(Err(Failure::answer(why)));
                    }
                    if let Err(error) = boards.keep(track, &self.columns, &answer) {
                        return Some(Err(error.into()));
                    }
                    if let Err(error) = self.send_view(online) {
                        return Some(Err(error));
                    }
                }
            }
        }
        self.views.is_empty().then_some(Ok(()))
    }

    fn send_view(&mut self, online: &mut dyn Online) -> Result<(), Failure> {
        let Some(&track) = self.tracks.get(self.next) else { return Ok(()) };
        let request = BoardRequest { entities: self.entities.clone(), track };
        let pending = online::send::<GetStatsByGroupAsync>(online, &request)?;
        self.next += 1;
        self.views.push((track, pending));
        Ok(())
    }

    pub fn cancel(mut self, online: &mut dyn Online) {
        match std::mem::replace(&mut self.stage, Stage::Ended) {
            Stage::KeyScopes(pending) => pending.cancel(online),
            Stage::Group(pending) => pending.cancel(online),
            Stage::Views | Stage::Ended => {}
        }
        self.cancel_views(online);
    }

    fn cancel_views(&mut self, online: &mut dyn Online) {
        for (_, pending) in self.views.drain(..) {
            pending.cancel(online);
        }
    }
}
