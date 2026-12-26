use ssx_ridernet_proto::activityfeed::{
    GAME_UPDATE_SLOTS, GameUpdateDescriptions, GameUpdateDescsRequest, GetGameUpdateDescs,
};
use ssx_ridernet_proto::online::{self, Online, OnlineError, Pending, Status};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameUpdates {
    pub image: String,
    pub body: String,
    pub title: String,
    pub descriptions: Vec<String>,
    pub time: u32,
}

impl GameUpdates {
    pub fn clear(&mut self) {
        *self = GameUpdates::default();
    }

    pub fn complete(&mut self, answer: Result<&GameUpdateDescriptions, &OnlineError>) {
        self.clear();
        let Ok(a) = answer else { return };
        if a.descriptions.is_empty() {
            return;
        }
        self.title.clone_from(&a.title);
        self.body.clone_from(&a.body);
        self.image.clone_from(&a.image);
        for d in a.descriptions.iter().take(GAME_UPDATE_SLOTS) {
            if self.time < d.time {
                self.time = d.time;
            }
            self.descriptions.push(d.text.clone());
        }
    }
}

pub fn send(
    updates: &mut GameUpdates,
    online: &mut dyn Online,
    lang: u32,
) -> Result<Pending<GetGameUpdateDescs>, ssx_ridernet_proto::EncodeError> {
    updates.clear();
    online::send::<GetGameUpdateDescs>(online, &GameUpdateDescsRequest { lang })
}

pub fn poll(updates: &mut GameUpdates, requests: &mut Vec<Pending<GetGameUpdateDescs>>, online: &mut dyn Online) {
    requests.retain(|pending| match pending.poll(online) {
        Status::Pending => true,
        Status::Ready(answer) => {
            updates.complete(answer.as_ref());
            false
        }
    });
}
