use ssx_ridernet_proto::association::{
    AddUsersToList, FriendList, GetListForUser, GetListForUserRequest, ListMember, MemberId, RemoveUsersFromList,
    UpdateListMembersRequest, UpdateListMembersResponse,
};
use ssx_ridernet_proto::{AccountName, EntityId, Online, OnlineError, Pending, Status, online};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Request(MemberId),
    Accept(EntityId),
    Decline(EntityId),
    Withdraw(EntityId),
    Remove(EntityId),
}

impl Action {
    fn request(&self) -> (bool, UpdateListMembersRequest) {
        let (add, list, member) = match self {
            Action::Request(member) => (true, FriendList::Friends, member.clone()),
            Action::Accept(id) => (true, FriendList::Friends, MemberId::Entity(*id)),
            Action::Decline(id) => (false, FriendList::Pending, MemberId::Entity(*id)),
            Action::Withdraw(id) => (false, FriendList::Sent, MemberId::Entity(*id)),
            Action::Remove(id) => (false, FriendList::Friends, MemberId::Entity(*id)),
        };
        (add, UpdateListMembersRequest { list, members: vec![member] })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub action: Action,
    pub end: Result<UpdateListMembersResponse, OnlineError>,
}

#[derive(Debug)]
enum InFlight {
    Add(Pending<AddUsersToList>),
    Remove(Pending<RemoveUsersFromList>),
}

#[derive(Debug, Default)]
pub struct Manage {
    flight: Option<(Action, InFlight)>,
    outcome: Option<Outcome>,
    pub sent: Option<Vec<ListMember>>,
    sent_flight: Option<Pending<GetListForUser>>,
    pub sent_changed: bool,
}

impl Manage {
    // PORT(choice): one action in flight at a time: the port's screens wait for its end before the next; Xbox Live's
    // guide did the console's one at a time as well.
    pub fn start(&mut self, online: &mut dyn Online, action: Action) -> bool {
        if self.flight.is_some() {
            return false;
        }
        let (add, request) = action.request();
        let flight = if add {
            online::send::<AddUsersToList>(online, &request).map(InFlight::Add)
        } else {
            online::send::<RemoveUsersFromList>(online, &request).map(InFlight::Remove)
        };
        match flight {
            Ok(flight) => self.flight = Some((action, flight)),
            Err(e) => {
                let end = Err(OnlineError::InvalidAnswer(format!("the request was not sent: {e}")));
                self.outcome = Some(Outcome { action, end });
            }
        }
        true
    }

    pub fn request_by_name(&mut self, online: &mut dyn Online, typed: &str) -> Option<bool> {
        let name = AccountName::try_from(typed.trim().to_owned()).ok()?;
        Some(self.start(online, Action::Request(MemberId::Name(name))))
    }

    pub fn busy(&self) -> bool {
        self.flight.is_some()
    }

    pub fn take_outcome(&mut self) -> Option<Outcome> {
        self.outcome.take()
    }

    pub fn read_sent(&mut self, online: &mut dyn Online) {
        if self.sent_flight.is_none()
            && let Ok(pending) =
                online::send::<GetListForUser>(online, &GetListForUserRequest { list: FriendList::Sent })
        {
            self.sent_flight = Some(pending);
        }
    }

    pub(super) fn poll(&mut self, online: &mut dyn Online) {
        if let Some((action, flight)) = &self.flight {
            let status = match flight {
                InFlight::Add(p) => p.poll(online),
                InFlight::Remove(p) => p.poll(online),
            };
            if let Status::Ready(end) = status {
                self.outcome = Some(Outcome { action: action.clone(), end });
                self.flight = None;
            }
        }
        if let Some(pending) = self.sent_flight
            && let Status::Ready(end) = pending.poll(online)
        {
            self.sent_flight = None;
            if let Ok(list) = end {
                self.sent = Some(list.members);
                self.sent_changed = true;
            }
        }
    }

    pub(super) fn cancel(&mut self, online: &mut dyn Online) {
        if let Some((_, flight)) = self.flight.take() {
            match flight {
                InFlight::Add(p) => p.cancel(online),
                InFlight::Remove(p) => p.cancel(online),
            }
        }
        if let Some(p) = self.sent_flight.take() {
            p.cancel(online);
        }
    }
}
