use ssx_ridernet_proto::association::{ListMember, MemberId};
use ssx_ridernet_proto::{AccountName, EntityId, OnlineError};

use crate::game::fe::ava::keyboard::{self, Outcome as Typed, TextRequest};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::friends::manage::{Action, Outcome};
use crate::game::friends::screen::{Record, STATE_FRIEND, STATE_PENDING, STATE_POTENTIAL, picture};
use crate::game::loc::Localization;
use crate::game::value_names::ui_key;

const USER_ONLINESTATUS: u16 = ui_key("USER_onlinestatus");

const PROVIDER: &str = "activityfeedfriend";
const CARD_FRIEND: &str = "ava_friends_card_friend";
const CARD_PENDING: &str = "ava_friends_card_pending";
const CARD_SENT: &str = "ava_friends_card_sent";
const CARD_POTENTIAL: &str = "ava_friends_card_potential";
const MESSAGE: &str = "ava_friends_message";
pub const REQUEST: &str = "do_ava_friends_request";
pub const ACCEPT: &str = "do_ava_friends_accept";
pub const DECLINE: &str = "do_ava_friends_decline";
pub const WITHDRAW: &str = "do_ava_friends_withdraw";
pub const REMOVE: &str = "do_ava_friends_remove";
pub const CLOSED: &str = "do_ava_friends_closed";
pub const DONE: &str = "do_ava_friends_done";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortRow {
    Sent(ListMember),
    Add,
}

impl PortRow {
    pub fn record(&self, fe: &FrontEnd, loc: &mut Localization) -> Record {
        match self {
            PortRow::Sent(m) => Record {
                name: m.name.as_str().to_owned(),
                picture: picture(fe.friends.controller, m.name.as_str()),
                id: m.entity.get(),
                state: STATE_PENDING,
                ..Record::default()
            },
            PortRow::Add => {
                Record { name: loc.text("TXT_AVA_FRIENDS_ADD"), state: STATE_POTENTIAL, ..Record::default() }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Open,
    Keyboard,
    Busy,
    Message,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    Row,
    Wall,
    Results,
    Globe,
}

#[derive(Clone, Debug, Default)]
pub struct Card {
    pub stage: Stage,
    pub name: String,
    pub id: Option<EntityId>,
    pub origin: Origin,
}

pub fn rows_activated(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.friend_screen.page || !fe.ava.hub.on {
        return;
    }
    make_rows(fe);
    fe.friends.manage.read_sent(env.ridernet.online());
}

fn make_rows(fe: &mut FrontEnd) {
    // PORT(choice): on the friends page the records are followed by the account's sent requests (`getListForUser` of
    // the sent list) and an "Add a friend" row, so a player with no friends yet has a way to add one; the console's
    // page listed UI 0xA alone and its requests were Xbox Live's.
    let sent = fe.friends.manage.sent.iter().flatten().map(|m| PortRow::Sent(m.clone()));
    fe.friend_screen.port_rows = sent.chain([PortRow::Add]).collect();
}

pub fn open(fe: &mut FrontEnd, env: &mut FeEnv, index: usize, row: &Record) {
    if !fe.ava.hub.on || fe.friend_screen.card.stage != Stage::Idle || fe.friends.manage.busy() {
        return;
    }
    if !fe.friends.open_card(env.values.int(USER_ONLINESTATUS)) {
        return;
    }
    let port = index.checked_sub(fe.friends.records.len()).and_then(|i| fe.friend_screen.port_rows.get(i)).cloned();
    fe.friend_screen.card =
        Card { stage: Stage::Open, name: row.name.clone(), id: EntityId::new(row.id), origin: Origin::Row };
    let popup = match (&port, row.state) {
        (Some(PortRow::Add), _) => {
            let req = TextRequest {
                requester: keyboard::Requester::Provider(PROVIDER),
                title: "TXT_AVA_FRIENDS_ADD_TITLE".into(),
                max_len: ssx_ridernet_proto::AccountName::MAX_BYTES,
                ..TextRequest::default()
            };
            if let Err(e) = keyboard::request(fe, env, req) {
                fe.note(format!("friends: the keyboard refused the request: {e}"));
                close(fe, env);
                return;
            }
            fe.friend_screen.card.stage = Stage::Keyboard;
            return;
        }
        (Some(PortRow::Sent(_)), _) => (CARD_SENT, "TXT_AVA_FRIENDS_CARD_SENT"),
        (None, STATE_FRIEND) => (CARD_FRIEND, "TXT_AVA_FRIENDS_CARD_FRIEND"),
        (None, STATE_PENDING) => (CARD_PENDING, "TXT_AVA_FRIENDS_CARD_PENDING"),
        (None, _) => (CARD_POTENTIAL, "TXT_AVA_FRIENDS_CARD_POTENTIAL"),
    };
    fe.note(format!("friends: the card of {} ({})", ssx_core::text::shown_max(&row.name, 32), popup.0));
    let body = env.loc.format(popup.1, &[&row.name]);
    show(fe, env, popup.0, &body);
}

pub fn open_by_id(fe: &mut FrontEnd, env: &mut FeEnv, id: EntityId, name: &str) {
    open_listed(fe, env, id, name, Origin::Wall);
}

pub fn open_by_globe_id(fe: &mut FrontEnd, env: &mut FeEnv, id: EntityId, name: &str) {
    open_listed(fe, env, id, name, Origin::Globe);
}

fn open_listed(fe: &mut FrontEnd, env: &mut FeEnv, id: EntityId, name: &str, origin: Origin) {
    if !fe.ava.hub.on || fe.friend_screen.card.stage != Stage::Idle || fe.friends.manage.busy() {
        return;
    }
    let listed = |list: Option<&[ListMember]>| list.is_some_and(|l| l.iter().any(|m| m.entity == id));
    let popup = if listed(fe.friends.lists.friends.as_deref()) {
        (CARD_FRIEND, "TXT_AVA_FRIENDS_CARD_FRIEND")
    } else if listed(fe.friends.lists.pending.as_deref()) {
        (CARD_PENDING, "TXT_AVA_FRIENDS_CARD_PENDING")
    } else if listed(fe.friends.manage.sent.as_deref()) {
        (CARD_SENT, "TXT_AVA_FRIENDS_CARD_SENT")
    } else {
        (CARD_POTENTIAL, "TXT_AVA_FRIENDS_CARD_POTENTIAL")
    };
    if !fe.friends.open_card(env.values.int(USER_ONLINESTATUS)) {
        return;
    }
    fe.friend_screen.card = Card { stage: Stage::Open, name: name.to_owned(), id: Some(id), origin };
    let shown = ssx_core::text::shown_max(name, 32);
    let from = if origin == Origin::Globe { "the globe's callout" } else { "the wall menu" };
    fe.note(format!("friends: the card of {shown} ({:#x}, {}) from {from}", id.get(), popup.0));
    let body = env.loc.format(popup.1, &[name]);
    show(fe, env, popup.0, &body);
}

// PORT(choice): a results row gets the port's stand-in for the gamer card, the friends page's card of a player to
// send a request to, whose request names the row's account by its id (`BracketPlayer::account`, the port's own field
// beside the console's NAME, GHST and SCRE; `MemberId::Entity`): the service refuses the player's own
// (CANNOT_INCLUDE_SELF), a friend's (MEMBER_ALREADY_IN_THE_LIST) and an id no account has (USER_NOT_FOUND), accepts a
// request that account sent, and the outcome shows in the message. Only the potential card and the message have their
// popups' transitions on `main`, above the level's results screens (the friend, request and sent cards are on
// `ActivityFeedEnabled`), so no row is matched to the friends lists. The player's own account opens no card, as every
// card acts on another player. The console posted 0x6E033C40 {name, ""} (0x82385650: only with `USER_onlinestatus` 2),
// the Xbox guide's gamer card of that gamertag, one account each, the player's own included.
pub fn open_results(fe: &mut FrontEnd, env: &mut FeEnv, id: EntityId, name: &str) {
    open_potential(fe, env, name, Some(id), Origin::Results);
}

pub fn open_by_globe_name(fe: &mut FrontEnd, env: &mut FeEnv, name: &str) {
    open_potential(fe, env, name, None, Origin::Globe);
}

fn open_potential(fe: &mut FrontEnd, env: &mut FeEnv, name: &str, id: Option<EntityId>, origin: Origin) {
    if !fe.ava.hub.on || fe.friend_screen.card.stage != Stage::Idle || fe.friends.manage.busy() {
        return;
    }
    let from = if origin == Origin::Globe { "the globe's callout" } else { "the results row" };
    let shown = ssx_core::text::shown_max(name, 32).to_string();
    let own = match id {
        Some(id) => env.ridernet.me().is_some_and(|u| u.id == id),
        None => {
            let Ok(account) = AccountName::try_from(name.to_owned()) else {
                fe.note(format!("friends: {from}'s name {shown:?} is no account name: no card"));
                return;
            };
            env.ridernet.me().is_some_and(|u| u.name == account)
        }
    };
    if own {
        fe.note(format!("friends: {from} is the player's own: no card"));
        return;
    }
    if !fe.friends.open_card(env.values.int(USER_ONLINESTATUS)) {
        return;
    }
    fe.friend_screen.card = Card { stage: Stage::Open, name: name.to_owned(), id, origin };
    match id {
        Some(id) => {
            fe.note(format!("friends: the card of {shown} ({:#x}, {CARD_POTENTIAL}) from the results", id.get()))
        }
        None => fe.note(format!("friends: the card of {shown} ({CARD_POTENTIAL}) from {from}")),
    }
    let body = env.loc.format("TXT_AVA_FRIENDS_CARD_POTENTIAL", &[name]);
    show(fe, env, CARD_POTENTIAL, &body);
}

fn show(fe: &mut FrontEnd, env: &mut FeEnv, popup: &str, body: &str) {
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, crate::game::fe::ava::shown(body, glyphs.as_ref()));
    env.nav_events.push(popup.into());
}

pub fn abandon(fe: &mut FrontEnd, env: &mut FeEnv) {
    match fe.friend_screen.card.stage {
        Stage::Idle => return,
        Stage::Keyboard => {
            keyboard::withdraw(fe, env, PROVIDER);
        }
        Stage::Busy => fe.busy.set_connecting(env, false),
        Stage::Open | Stage::Message => {}
    }
    fe.note("friends: the card ended with the screen or the session");
    close(fe, env);
}

pub fn abandon_wall(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.friend_screen.card.origin == Origin::Wall {
        abandon(fe, env);
    }
}

pub fn abandon_results(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.friend_screen.card.origin == Origin::Results {
        abandon(fe, env);
    }
}

pub fn abandon_globe(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.friend_screen.card.origin == Origin::Globe {
        abandon(fe, env);
    }
}

fn close(fe: &mut FrontEnd, env: &mut FeEnv) {
    fe.friend_screen.card = Card::default();
    fe.friends.close_card(env.ridernet.online());
}

pub fn nav_action(fe: &mut FrontEnd, env: &mut FeEnv, name: &str) {
    if name == DONE {
        return message_closed(fe, env);
    }
    if fe.friend_screen.card.stage != Stage::Open {
        return;
    }
    let card = &fe.friend_screen.card;
    let named = card.origin == Origin::Globe;
    let by_name = if named { AccountName::try_from(card.name.clone()).ok() } else { None };
    let action = match (name, card.id, by_name) {
        (CLOSED, ..) => return close(fe, env),
        (REQUEST, Some(id), _) => Action::Request(MemberId::Entity(id)),
        (REQUEST, None, Some(account)) => Action::Request(MemberId::Name(account)),
        (ACCEPT, Some(id), _) => Action::Accept(id),
        (DECLINE, Some(id), _) => Action::Decline(id),
        (WITHDRAW, Some(id), _) => Action::Withdraw(id),
        (REMOVE, Some(id), _) => Action::Remove(id),
        _ => return close(fe, env),
    };
    start(fe, env, action);
}

fn start(fe: &mut FrontEnd, env: &mut FeEnv, action: Action) {
    fe.note(format!("friends: {action:?}"));
    fe.friends.manage.start(env.ridernet.online(), action);
    fe.friend_screen.card.stage = Stage::Busy;
    fe.busy.set_connecting(env, true);
}

pub fn update_card(fe: &mut FrontEnd, env: &mut FeEnv) {
    match fe.friend_screen.card.stage {
        Stage::Keyboard => match keyboard::take_result(fe, PROVIDER) {
            None => {}
            Some(Typed::Cancelled) => close(fe, env),
            Some(Typed::Done(text)) => {
                fe.friend_screen.card.name = text.trim().to_owned();
                match fe.friends.manage.request_by_name(env.ridernet.online(), &text) {
                    Some(_) => {
                        fe.friend_screen.card.stage = Stage::Busy;
                        fe.busy.set_connecting(env, true);
                    }
                    None => {
                        let body = env.loc.text("TXT_AVA_FRIENDS_NOT_A_NAME");
                        fe.friend_screen.card.stage = Stage::Message;
                        show(fe, env, MESSAGE, &body);
                    }
                }
            }
        },
        Stage::Busy => {
            if let Some(outcome) = fe.friends.manage.take_outcome() {
                fe.busy.set_connecting(env, false);
                let body = described(&outcome, &fe.friend_screen.card.name, env.loc);
                fe.note(format!("friends: {:?} ended: {}", outcome.action, outcome.end.is_ok()));
                fe.friend_screen.card.stage = Stage::Message;
                show(fe, env, MESSAGE, &body);
            }
        }
        Stage::Idle | Stage::Open | Stage::Message => {
            if let Some(outcome) = fe.friends.manage.take_outcome() {
                fe.note(format!("friends: {:?} ended after its card: its answer dropped", outcome.action));
            }
        }
    }
    if std::mem::take(&mut fe.friends.manage.sent_changed) && fe.friend_screen.page && fe.ava.hub.on {
        make_rows(fe);
        fe.friends.records_dirty = true;
    }
}

fn message_closed(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.friend_screen.card.stage == Stage::Message {
        close(fe, env);
        if fe.friend_screen.page && fe.ava.hub.on {
            fe.friends.manage.read_sent(env.ridernet.online());
        }
    }
}

fn described(outcome: &Outcome, name: &str, loc: &mut Localization) -> String {
    let key = match (&outcome.action, &outcome.end) {
        (Action::Request(_), Ok(r)) if !r.added.is_empty() => "TXT_AVA_FRIENDS_NOW_FRIENDS",
        (Action::Request(_), Ok(_)) => "TXT_AVA_FRIENDS_REQUEST_SENT",
        (Action::Accept(_), Ok(_)) => "TXT_AVA_FRIENDS_NOW_FRIENDS",
        (Action::Decline(_), Ok(_)) => "TXT_AVA_FRIENDS_DECLINED",
        (Action::Withdraw(_), Ok(_)) => "TXT_AVA_FRIENDS_WITHDRAWN",
        (Action::Remove(_), Ok(_)) => "TXT_AVA_FRIENDS_REMOVED",
        (_, Err(OnlineError::Refused(answer))) => {
            let why = ssx_core::text::shown_max(&answer.message, 120).to_string();
            return loc.format("TXT_AVA_FRIENDS_REFUSED", &[&why]);
        }
        (_, Err(_)) => "TXT_AVA_FRIENDS_NO_ANSWER",
    };
    loc.format(key, &[name])
}
