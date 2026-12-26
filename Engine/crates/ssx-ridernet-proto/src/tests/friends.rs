use super::{fits, id, reason, refuses_unknown_field, round_trip, worst_name};
use crate::association::*;
use crate::notifications::Notification;
use crate::{Command, Component, Endpoint, EntityId, Reason, Validate};

fn member(n: u64) -> ListMember {
    ListMember { entity: id(n), name: worst_name(n as usize) }
}

fn update(list: FriendList, by: MemberId) -> UpdateListMembersRequest {
    UpdateListMembersRequest { list, members: vec![by] }
}

#[test]
fn the_three_commands_round_trip() {
    let answer = UpdateListMembersResponse { added: vec![member(2)], removed: Vec::new() };
    round_trip::<AddUsersToList>(&update(FriendList::Friends, MemberId::Name(worst_name(1))), &answer);
    let answer = UpdateListMembersResponse { added: Vec::new(), removed: vec![member(3)] };
    round_trip::<RemoveUsersFromList>(&update(FriendList::Sent, MemberId::Entity(id(3))), &answer);
    let lists = ListMembers { members: (1..=3).map(member).collect() };
    round_trip::<GetListForUser>(&GetListForUserRequest { list: FriendList::Pending }, &lists);
    assert_eq!(AddUsersToList::PATH, "/v1/association/addUsersToList");
    assert_eq!(RemoveUsersFromList::PATH, "/v1/association/removeUsersFromList");
    assert_eq!(GetListForUser::PATH, "/v1/association/getListForUser");
    assert_eq!((AddUsersToList::ID, RemoveUsersFromList::ID, GetListForUser::ID, GetLists::ID), (1, 2, 5, 6));
    let by_name = serde_json::json!({"list": "friends", "members": [{"name": "rider"}]});
    let read: UpdateListMembersRequest = serde_json::from_value(by_name).expect("reads");
    assert_eq!(read, update(FriendList::Friends, MemberId::Name(super::name("rider"))));
    let by_id = serde_json::json!({"list": "pending", "members": [{"entity": 9}]});
    let read: UpdateListMembersRequest = serde_json::from_value(by_id).expect("reads");
    assert_eq!(read, update(FriendList::Pending, MemberId::Entity(id(9))));
}

#[test]
fn a_request_names_exactly_one_member_one_way() {
    let none = UpdateListMembersRequest { list: FriendList::Friends, members: Vec::new() };
    assert!(matches!(reason(&none), Reason::TooFew { .. }));
    let two = UpdateListMembersRequest {
        list: FriendList::Friends,
        members: vec![MemberId::Entity(id(1)), MemberId::Entity(id(2))],
    };
    assert!(matches!(reason(&two), Reason::TooMany { .. }));
    for bad in [
        r#"{"list":"friends","members":[{"entity":1,"name":"x"}]}"#,
        r#"{"list":"friends","members":[{}]}"#,
        r#"{"list":"friends","members":[{"entity":0}]}"#,
        r#"{"list":"friends","members":[{"entity":9223372036854775808}]}"#,
        r#"{"list":"friends","members":[{"name":""}]}"#,
        r#"{"list":"friends","members":[{"name":"seventeen_bytes_x"}]}"#,
        r#"{"list":"friends","members":[{"name":"a\nb"}]}"#,
        r#"{"list":"friends","members":[{"xuid":1}]}"#,
        r#"{"list":"blocked","members":[{"entity":1}]}"#,
        r#"{"list":1,"members":[{"entity":1}]}"#,
        r#"{"list":"friends","members":[{"entity":1}],"muta":true}"#,
        r#"{"list":"friends"}"#,
    ] {
        let read = serde_json::from_str::<UpdateListMembersRequest>(bad);
        assert!(read.is_err(), "{bad}");
    }
    refuses_unknown_field(&update(FriendList::Friends, MemberId::Entity(id(1))), &[]);
    refuses_unknown_field(&GetListForUserRequest { list: FriendList::Sent }, &[]);
    assert!(serde_json::from_str::<GetListForUserRequest>(r#"{"list":"friends","user":2}"#).is_err());
}

#[test]
fn the_bodies_fit_their_limits() {
    let biggest = update(FriendList::Pending, MemberId::Name(worst_name(1)));
    fits(&biggest, AddUsersToList::MAX_REQUEST_BYTES);
    fits(&update(FriendList::Pending, MemberId::Entity(id(EntityId::MAX))), RemoveUsersFromList::MAX_REQUEST_BYTES);
    let widest = |n: u64| ListMember { entity: id(EntityId::MAX - n), name: worst_name(n as usize) };
    let both = UpdateListMembersResponse { added: vec![widest(1)], removed: vec![widest(2)] };
    fits(&both, AddUsersToList::MAX_RESPONSE_BYTES);
    let over = UpdateListMembersResponse { added: vec![widest(1), widest(2)], removed: Vec::new() };
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    let full = ListMembers { members: (0..MAX_SENT as u64).map(widest).collect() };
    let size = fits(&full, GetListForUser::MAX_RESPONSE_BYTES);
    assert!(size > GetListForUser::MAX_RESPONSE_BYTES / 2, "{size}");
    let mut over = full.clone();
    over.members.push(widest(999));
    assert!(matches!(reason(&over), Reason::TooMany { .. }));
    let twice = ListMembers { members: vec![member(1), member(1)] };
    assert!(matches!(reason(&twice), Reason::Inconsistent(_)));
    fits(&GetListForUserRequest { list: FriendList::Pending }, GetListForUser::MAX_REQUEST_BYTES);
}

#[test]
fn the_list_update_notification() {
    let added = ListUpdate {
        list: FriendList::Pending,
        updates: vec![MemberUpdate { update: ListUpdateType::Add, member: member(4) }],
    };
    let notification = Notification::ListMembersUpdated(added.clone());
    assert_eq!((notification.component(), notification.id()), (Component::AssociationLists, 1));
    let bytes = notification.to_json().expect("written");
    assert_eq!(Notification::from_json(&bytes).ok().as_ref(), Some(&notification));
    let json: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
    assert_eq!(json["list_members_updated"]["updates"][0]["update"], "add");
    assert_eq!(notification.kind(), "list_members_updated");
    assert_eq!((ListUpdateType::Add.code(), ListUpdateType::Remove.code()), (1, 2));
    refuses_unknown_field(&added, &[]);
    refuses_unknown_field(&added, &["updates", "0"]);
    let sent = ListUpdate { list: FriendList::Sent, ..added.clone() };
    assert!(matches!(reason(&sent), Reason::Inconsistent(_)));
    assert!(Notification::ListMembersUpdated(sent).to_json().is_err());
    let empty = ListUpdate { list: FriendList::Friends, updates: Vec::new() };
    assert!(matches!(reason(&empty), Reason::TooFew { .. }));
    let mut two = added;
    two.updates.push(MemberUpdate { update: ListUpdateType::Remove, member: member(5) });
    assert!(matches!(reason(&two), Reason::TooMany { .. }));
    assert_eq!(GetListForUserRequest { list: FriendList::Friends }.validate(), Ok(()));
}
