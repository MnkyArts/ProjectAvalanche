use ssx_ridernet_proto::Suspension;

use crate::game::fe::{FeEnv, FrontEnd};
use crate::game::loc::Localization;

use super::{ACCOUNT, Flow, WAIT_CLOSE};

pub const BANNED: &str = "TXT_ONLINE_ACCOUNT_BANNED";
pub const REASON: &str = "TXT_AVA_RIDERNET_SUSPENDED_REASON";
pub const UNTIL: &str = "TXT_AVA_RIDERNET_SUSPENDED_UNTIL";
pub const PERMANENT: &str = "TXT_AVA_RIDERNET_SUSPENDED_PERMANENT";

pub fn frame(fe: &mut FrontEnd, env: &mut FeEnv) {
    if !fe.signin.account_popup_wanted() {
        return;
    }
    if matches!(fe.ava.ridernet.flow, Flow::SigningIn | Flow::Connecting) && !fe.ava.ridernet.wait_closed {
        env.nav_events.push(WAIT_CLOSE.into());
        fe.busy.set_connecting(env, false);
        fe.ava.ridernet.wait_closed = true;
        return;
    }
    if !env.nav_idle || !fe.popups.stack.is_empty() || !fe.signin.take_account_popup() {
        return;
    }
    let offset = chrono::Local::now().offset().local_minus_utc();
    let text = body(env.loc, env.ridernet.suspension(), offset);
    let glyphs = fe.ava.glyphs.clone();
    env.values.set_str(crate::game::fe::popup::POPUP_BODY, crate::game::fe::ava::shown(&text, glyphs.as_ref()));
    env.nav_events.push(ACCOUNT.into());
    fe.note("ridernet: the account is suspended: its popup is up");
}

pub fn closed(fe: &mut FrontEnd) {
    fe.signin.close_account_popup();
    fe.note("ridernet: the suspension's popup was closed");
}

// PORT(choice): a suspended account's popup puts the staff's reason and the suspension's end (in the PC's local time,
// `YYYY-MM-DD HH:MM` and its offset from UTC) after the disc's `TXT_ONLINE_ACCOUNT_BANNED`, one paragraph (the user's
// decision of 2026-12-25: "we want a custom reason, also like i said temp bans that show until when"); the console's
// `loginerror` screen showed the disc's text alone. Without a suspension at hand (lifted while the popup waited) the
// disc's text stands alone.
pub fn body(loc: &mut Localization, suspension: Option<&Suspension>, offset: i32) -> String {
    let mut text = loc.text(BANNED);
    let Some(suspension) = suspension else { return text };
    text.push(' ');
    text.push_str(&loc.format(REASON, &[&suspension.reason]));
    match suspension.until.map(|until| local(until, offset)) {
        Some(Some(end)) => {
            text.push(' ');
            text.push_str(&loc.format(UNTIL, &[&end]));
        }
        Some(None) => {}
        None => {
            text.push(' ');
            text.push_str(&loc.text(PERMANENT));
        }
    }
    text
}

pub fn local(until: i64, offset: i32) -> Option<String> {
    let zone = chrono::FixedOffset::east_opt(offset)?;
    let at = chrono::DateTime::from_timestamp(until, 0)?.with_timezone(&zone);
    let (sign, minutes) = if offset < 0 { ('-', -offset / 60) } else { ('+', offset / 60) };
    Some(format!("{} (UTC{sign}{:02}:{:02})", at.format("%Y-%m-%d %H:%M"), minutes / 60, minutes % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_is_written_in_the_local_time_with_its_offset() {
        let t = 1_798_859_045;
        assert_eq!(local(t, 0).as_deref(), Some("2027-01-02 03:04 (UTC+00:00)"));
        assert_eq!(local(t, 3_600).as_deref(), Some("2027-01-02 04:04 (UTC+01:00)"));
        assert_eq!(local(t, -(5 * 3_600 + 1_800)).as_deref(), Some("2027-01-01 21:34 (UTC-05:30)"));
        assert_eq!(local(t, 86_400), None, "no offset of a day");
        assert_eq!(local(i64::MAX, 0), None);
    }

    #[test]
    fn the_popup_says_the_reason_and_the_end_or_that_there_is_none() {
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        loc.add_port_string(REASON, "Reason: \"%1s\".").unwrap();
        loc.add_port_string(UNTIL, "The suspension ends on %1s.").unwrap();
        loc.add_port_string(PERMANENT, "The suspension has no end.").unwrap();
        assert_eq!(body(&mut loc, None, 0), BANNED, "lifted meanwhile: the disc's text alone");
        let timed = Suspension { reason: "Boards <b>".into(), until: Some(1_798_859_045) };
        assert_eq!(
            body(&mut loc, Some(&timed), 3_600),
            format!("{BANNED} Reason: \"Boards <b>\". The suspension ends on 2027-01-02 04:04 (UTC+01:00).")
        );
        let lasting = Suspension { reason: "Cheats".into(), until: None };
        let said = body(&mut loc, Some(&lasting), 0);
        assert_eq!(said, format!("{BANNED} Reason: \"Cheats\". The suspension has no end."));
        let unwritable = Suspension { reason: "Cheats".into(), until: Some(i64::MAX) };
        assert_eq!(body(&mut loc, Some(&unwritable), 0), format!("{BANNED} Reason: \"Cheats\"."));
    }
}
