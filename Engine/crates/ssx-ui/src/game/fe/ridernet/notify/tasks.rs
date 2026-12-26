use super::{MESSAGE_MAX, Notification, Record, TITLE_MAX, add, now_playing_update, record_text};
use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::{FormatArg, Localization, format_positional};

#[cfg(test)]
mod tests;

pub const KIND_ADD_FRIENDS: u32 = 0x13;
pub const KIND_BADGES: u32 = 0x15;
pub const ADD_FRIENDS_FIRST: f32 = 60.0;
pub const ADD_FRIENDS_AGAIN: f32 = 10800.0;
pub const BADGES_FIRST: f32 = 600.0;
pub const BADGES_AGAIN: f32 = 7200.0;
pub const BADGES_NO_MANAGER: f32 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tasks {
    pub add_friends: f32,
    pub badges: f32,
}

impl Default for Tasks {
    fn default() -> Self {
        Tasks { add_friends: ADD_FRIENDS_FIRST, badges: BADGES_FIRST }
    }
}

fn due(timer: &mut f32, dt: f32) -> bool {
    if *timer > 0.0 {
        *timer -= dt;
        return false;
    }
    *timer < 0.0
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv, dt: f32) {
    add_friends(fe, env, dt);
    badges(fe, env.loc, dt);
    now_playing_update(fe, env.loc, dt);
}

pub fn add_friends_due<'n>(
    timer: &mut f32,
    dt: f32,
    named: (usize, Option<&'n str>),
    queue_empty: bool,
) -> Option<(&'n str, usize)> {
    if !due(timer, dt) {
        return None;
    }
    let (count, name) = named;
    let name = name.filter(|_| count != 0)?;
    if !queue_empty {
        return None;
    }
    *timer = ADD_FRIENDS_AGAIN;
    Some((name, count))
}

pub fn add_friends_record(loc: &mut Localization, controller: i32, name: &str, count: usize, now: u32) -> Record {
    let title = record_text(&loc.text("TXT_ADD_FRIENDS_NOTIFICATION_TITLE"), TITLE_MAX);
    let body = if count > 1 {
        let others = i64::try_from(count - 1).unwrap_or(i64::MAX);
        format_positional(
            &loc.text("TXT_ADD_FRIENDS_NOTIFICATION_BODY"),
            &[FormatArg::Str(name), FormatArg::Int(others)],
        )
    } else {
        loc.format("TXT_ADD_FRIEND_NOTIFICATION_BODY", &[name])
    };
    let n = Notification {
        kind: KIND_ADD_FRIENDS,
        id: 0,
        title,
        message: record_text(&body, MESSAGE_MAX),
        icon: crate::game::friends::screen::picture(i64::from(controller), name),
    };
    Record::keyed(n, now)
}

fn add_friends(fe: &mut FrontEnd, env: &mut FeEnv, dt: f32) {
    let queue_empty = fe.notifications.queued().is_empty();
    let named = fe.friends.add.first_named();
    let Some((name, count)) = add_friends_due(&mut fe.notifications.tasks.add_friends, dt, named, queue_empty) else {
        return;
    };
    let name = name.to_owned();
    let controller = env.values.int(crate::game::fe::pads::USER_CONTROLLER_ID);
    let r = add_friends_record(env.loc, controller, &name, count, env.live_events.1);
    fe.note(format!("notification: add friends ({count} in the list, the first named {name:?}; 0x82453FA0)"));
    add(fe, r);
}

pub fn badges_due(timer: &mut f32, dt: f32, count: Option<&mut i32>, queue_empty: bool) -> Option<i32> {
    if !due(timer, dt) {
        return None;
    }
    let Some(count) = count else {
        *timer = BADGES_NO_MANAGER;
        return None;
    };
    let n = *count;
    if n <= 0 || !queue_empty {
        return None;
    }
    *timer = BADGES_AGAIN;
    *count = 0;
    Some(n)
}

pub fn badges_record(loc: &mut Localization, count: i32, icon: String) -> Record {
    let (title, body) = if count == 1 {
        (loc.text("TXT_NOTIFICATION_NEW_BADGE_AWARDED_TITLE"), loc.text("TXT_NOTIFICATION_NEW_BADGE_AWARDED_BODY"))
    } else {
        let body = loc.text("TXT_NOTIFICATION_NEW_BADGES_AWARDED_BODY");
        (
            loc.text("TXT_NOTIFICATION_NEW_BADGES_AWARDED_TITLE"),
            format_positional(&body, &[FormatArg::Int(count.into())]),
        )
    };
    let n = Notification {
        kind: KIND_BADGES,
        id: 0,
        title: record_text(&title, TITLE_MAX),
        message: record_text(&body, MESSAGE_MAX),
        icon,
    };
    Record::keyed(n, u32::MAX)
}

pub fn badges_icon(fe: &FrontEnd) -> String {
    let newest = fe.profile.recent_badges.first().and_then(|k| fe.rules.badge_texts.get(k));
    newest.map(|b| b.icon.clone()).unwrap_or_default()
}

fn badges(fe: &mut FrontEnd, loc: &mut Localization, dt: f32) {
    let queue_empty = fe.notifications.queued().is_empty();
    let count = Some(&mut fe.badge_awards);
    let Some(n) = badges_due(&mut fe.notifications.tasks.badges, dt, count, queue_empty) else { return };
    let r = badges_record(loc, n, badges_icon(fe));
    fe.note(format!("notification: {n} badge(s) since the last summary (0x824571C8)"));
    add(fe, r);
}
