use serde::{Deserialize, Serialize};

use crate::command::define_command;
use crate::common::{AccountName, Empty, EntityId, Invalid, Reason, Validate, check_len, check_unique, invalid};

// PORT(choice): at most 100 friends: RiderNet's friend list is the port's own; the console's came from the Xbox Live
// friends list, which held at most 100. The game's lists set no cap of their own (GetListsRequest MXRC default
// 0xFFFFFFFF, not written).
pub const MAX_FRIENDS: usize = 100;
// PORT(choice): at most 100, the friends' cap: the pending list is the port's own as well; the console filled it from
// the Xbox friends enumeration (0x828AA3A8).
pub const MAX_PENDING: usize = 100;
// PORT(choice): at most 100, the pending list's cap, so one account's open requests are bounded as the requests waiting
// for it are; the console's sent requests were Xbox Live's.
pub const MAX_SENT: usize = 100;
// PORT(choice): exactly one: the port's screens act on one player at a time, so a request is done or refused whole
// (the response's LMID / REM never hold a part). UpdateListMembersRequest BIDL is a list with no count in the image
// (0x82C06E90 fills it from the BlazeSDK method's argument).
pub const MEMBERS_PER_UPDATE: usize = 1;

pub const FRIEND_LIST_TYPE: u32 = 1;
pub const PENDING_LIST_NAME: &str = "pendingFriendList";

define_command! {
    GetLists: AssociationLists "association", 6 "getLists",
    Empty => FriendLists,
    request 64, response 32_768, timeout 10_000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FriendLists {
    pub friends: Vec<ListMember>,
    pub pending: Vec<ListMember>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListMember {
    pub entity: EntityId,
    pub name: AccountName,
}

impl Validate for FriendLists {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("friends", &self.friends, MAX_FRIENDS)?;
        check_len("pending", &self.pending, MAX_PENDING)?;
        let friends: Vec<EntityId> = self.friends.iter().map(|member| member.entity).collect();
        check_unique("friends.entity", &friends)?;
        let pending: Vec<EntityId> = self.pending.iter().map(|member| member.entity).collect();
        check_unique("pending.entity", &pending)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FriendList {
    Friends,
    Pending,
    // PORT(choice): a third list, the account's own open requests, so a player sees and withdraws them; the game reads
    // only the two lists above (0x828AA3A8). On the console Xbox Live's roster held a sent request.
    Sent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberId {
    Entity(EntityId),
    Name(AccountName),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateListMembersRequest {
    pub list: FriendList,
    pub members: Vec<MemberId>,
}

impl Validate for UpdateListMembersRequest {
    fn validate(&self) -> Result<(), Invalid> {
        if self.members.len() < MEMBERS_PER_UPDATE {
            return Err(invalid("members", Reason::TooFew { min: MEMBERS_PER_UPDATE, got: self.members.len() }));
        }
        check_len("members", &self.members, MEMBERS_PER_UPDATE)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateListMembersResponse {
    pub added: Vec<ListMember>,
    pub removed: Vec<ListMember>,
}

impl Validate for UpdateListMembersResponse {
    fn validate(&self) -> Result<(), Invalid> {
        check_len("added", &self.added, MEMBERS_PER_UPDATE)?;
        check_len("removed", &self.removed, MEMBERS_PER_UPDATE)
    }
}

define_command! {
    AddUsersToList: AssociationLists "association", 1 "addUsersToList",
    UpdateListMembersRequest => UpdateListMembersResponse,
    request 128, response 256, timeout 10_000
}

define_command! {
    RemoveUsersFromList: AssociationLists "association", 2 "removeUsersFromList",
    UpdateListMembersRequest => UpdateListMembersResponse,
    request 128, response 256, timeout 10_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetListForUserRequest {
    pub list: FriendList,
}

impl Validate for GetListForUserRequest {
    fn validate(&self) -> Result<(), Invalid> {
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListMembers {
    pub members: Vec<ListMember>,
}

impl Validate for ListMembers {
    fn validate(&self) -> Result<(), Invalid> {
        const _: () = assert!(MAX_FRIENDS == MAX_PENDING && MAX_PENDING == MAX_SENT, "one cap for every list");
        check_len("members", &self.members, MAX_FRIENDS)?;
        let ids: Vec<EntityId> = self.members.iter().map(|member| member.entity).collect();
        check_unique("members.entity", &ids)
    }
}

define_command! {
    GetListForUser: AssociationLists "association", 5 "getListForUser",
    GetListForUserRequest => ListMembers,
    request 64, response 8192, timeout 10_000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListUpdate {
    pub list: FriendList,
    pub updates: Vec<MemberUpdate>,
}

impl Validate for ListUpdate {
    fn validate(&self) -> Result<(), Invalid> {
        if self.list == FriendList::Sent {
            return Err(invalid("list", Reason::Inconsistent("the game has no list of sent requests")));
        }
        if self.updates.len() < MEMBERS_PER_UPDATE {
            return Err(invalid("updates", Reason::TooFew { min: MEMBERS_PER_UPDATE, got: self.updates.len() }));
        }
        check_len("updates", &self.updates, MEMBERS_PER_UPDATE)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberUpdate {
    pub update: ListUpdateType,
    pub member: ListMember,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListUpdateType {
    Add,
    Remove,
}

impl ListUpdateType {
    pub const fn code(self) -> u32 {
        match self {
            Self::Add => 1,
            Self::Remove => 2,
        }
    }
}
