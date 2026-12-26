use ssx_ridernet_proto::session::SessionUser;

use super::*;
use crate::game::fe::ridernet::friend_card::{CLOSED, Card, Origin, REMOVE, REQUEST, Stage};

const USER_GAMERTAG: u16 = 0x22B;
const ME: u64 = 100;
const ALICE2: u64 = 201;
const BOB: u64 = 300;
const PIA: u64 = 500;
const SAM: u64 = 601;
const CARL: u64 = 403;
const NAMELESS: u64 = 404;

fn member(id: u64, name: &str) -> ListMember {
    ListMember {
        entity: EntityId::new(id).expect("an id"),
        name: AccountName::try_from(name.to_owned()).expect("a name"),
    }
}

fn wall() -> Screen {
    let mut s = Screen::new();
    s.fe.ava.hub.on = true;
    for (key, text) in crate::game::port::builtin_strings().expect("the port's strings") {
        s.loc.add_port_string(&key, &text).expect("a port string");
    }
    s.net.me = Some(SessionUser { id: EntityId::new(ME).expect("an id"), name: member(ME, "ann").name });
    s.values.set_str(USER_GAMERTAG, "ann");
    let friends = vec![member(ALICE, "alice"), member(ALICE2, "alice"), member(BOB, "ann")];
    s.fe.friends.lists.file(FriendLists { friends, pending: vec![member(PIA, "pia")] });
    s.fe.friends.names.rebuild(&s.fe.friends.lists);
    s.fe.friends.manage.sent = Some(vec![member(SAM, "sam")]);
    for (k, sender) in [ALICE, ALICE2, BOB].into_iter().enumerate() {
        s.post_from(List::Feed, sender, 500 - k as u32, Payload::Text { body: "hi".into() });
    }
    for (k, (sender, collector)) in
        [(PIA, "pia"), (SAM, "sam"), (CARL, "carl"), (NAMELESS, ""), (ME, "me")].into_iter().enumerate()
    {
        let payload = Payload::GeotagCollected { text: "g".into(), collector: collector.into() };
        s.post_from(List::Geotags, sender, 450 - k as u32, payload);
    }
    s.call(activate);
    s
}

fn profile_of(k: u32) -> Screen {
    let mut s = wall();
    s.fe.wall_menu.selected = k;
    s.call(publish_rows);
    s.act("A_OnlineViewProfile");
    s
}

fn body(s: &Screen) -> String {
    s.values.str(crate::game::fe::popup::POPUP_BODY).to_string()
}

#[test]
fn the_card_of_the_selected_entrys_author_opens_by_its_account_id() {
    for (k, name, popup, id) in [
        (1, "alice", "ava_friends_card_friend", ALICE),
        (2, "alice", "ava_friends_card_friend", ALICE2),
        (3, "ann", "ava_friends_card_friend", BOB),
        (4, "pia", "ava_friends_card_pending", PIA),
        (5, "sam", "ava_friends_card_sent", SAM),
        (6, "carl", "ava_friends_card_potential", CARL),
    ] {
        let s = profile_of(k);
        assert!(s.logged(&format!("wall menu: message 0x6E033C40 {{{name}}}")), "{k}");
        assert_eq!(s.nav.last().map(String::as_str), Some(popup), "{k}");
        let card = &s.fe.friend_screen.card;
        assert_eq!((card.stage, card.name.as_str(), card.origin), (Stage::Open, name, Origin::Wall), "{k}");
        assert_eq!(card.id.map(|i| i.get()), Some(id), "{k}");
        assert!(body(&s).contains(name), "{k}: {}", body(&s));
        assert!(s.fe.friends.card, "the card's guide mark (+0x1FF8)");
    }
}

#[test]
fn the_cards_actions_go_to_the_entrys_account() {
    let mut s = profile_of(2);
    s.call(|fe, env| fe.nav_action(env, REMOVE, &[]));
    assert!(s.logged("friends: Remove(EntityId(201))"), "{:#?}", s.fe.log);
    assert_eq!(s.fe.friend_screen.card.stage, Stage::Busy);
    let mut s = profile_of(6);
    s.call(|fe, env| fe.nav_action(env, REQUEST, &[]));
    assert!(s.logged("friends: Request(Entity(EntityId(403)))"), "{:#?}", s.fe.log);
}

#[test]
fn no_card_without_a_name_or_for_the_player() {
    for (k, why) in [(0, "Browse Globe"), (7, "no name"), (8, "own entry")] {
        let s = profile_of(k);
        assert_eq!(s.fe.friend_screen.card.stage, Stage::Idle, "{why}");
        assert!(!s.nav.iter().any(|e| e.starts_with("ava_friends")), "{why}");
        assert!(!s.fe.friends.card, "{why}");
    }
    assert!(!profile_of(7).logged("0x6E033C40"));
    assert!(profile_of(8).logged("wall menu: the player's own entry: no card"));
}

#[test]
fn no_card_offline_or_without_the_ports_layer() {
    let mut s = wall();
    s.act("A_ToggleNextItem");
    s.values.set_int(ONLINE_STATUS, 0);
    s.act("A_OnlineViewProfile");
    assert!(s.logged("message 0x6E033C40 {alice}"));
    assert_eq!((s.fe.friend_screen.card.stage, s.fe.friends.card), (Stage::Idle, false));
    s.call(update);
    assert!(s.fe.wall_menu.gamertag.is_empty() && s.fe.wall_menu.rows[2].gamertag.is_none());
    let mut s = wall();
    s.fe.ava.hub.on = false;
    s.act("A_ToggleNextItem");
    s.act("A_OnlineViewProfile");
    assert_eq!(s.fe.friend_screen.card.stage, Stage::Idle);
}

#[test]
fn the_walls_card_ends_with_the_wall_and_the_friends_pages_does_not() {
    let mut s = profile_of(1);
    s.call(deactivate);
    assert_eq!(s.fe.friend_screen.card.stage, Stage::Idle);
    assert!(s.logged("friends: the card ended with the screen or the session"));
    let mut s = wall();
    let row = Card { stage: Stage::Open, name: "zed".into(), id: None, origin: Origin::Row };
    s.fe.friend_screen.card = row;
    s.call(deactivate);
    assert_eq!(s.fe.friend_screen.card.stage, Stage::Open);
    s.call(|fe, env| fe.nav_action(env, REQUEST, &[]));
    assert_eq!(s.fe.friend_screen.card.stage, Stage::Idle);
    assert!(!s.logged("friends: Request("));
    let mut s = profile_of(4);
    s.call(|fe, env| fe.nav_action(env, CLOSED, &[]));
    assert_eq!(s.fe.friend_screen.card.stage, Stage::Idle);
}
