use std::collections::{BTreeSet, VecDeque};

use ssx_ridernet_proto::wall::LiveEventFinished;

use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::fe::{ActionParam, FeEnv, FrontEnd};
use crate::game::liveevents::cache::EventCache;
use crate::game::loc::Localization;
use crate::game::value_names::ui_key;
use crate::game::values::UiValues;

const FLOW_GLOBAL_EVENTS_MENU_ENABLED: u16 = ui_key("FLOW_GlobalEventsMenuEnabled");

mod execute;
pub mod queue;
pub mod tasks;

pub use execute::{Executed, Gate, flow_saved};

pub const DP: &str = "dp_notification_data";

pub const KIND_BADGE: u32 = 0x14;
pub const KIND_GEOTAG: u32 = 0xE;
pub const KIND_MUSIC: u32 = 0x17;
pub const QUEUE_LIMIT: usize = 25;
pub const QUEUE_KEPT: usize = QUEUE_LIMIT - 1;
pub const MUSIC_DELAY: f32 = 0.5;

// PORT(choice): the port's notices show as the docks' generic notification (style 0: the gamer picture, the header, the
// body; the rider's icon as the picture, the game's generic notification icon for a display notice), non-actionable,
// taken by request 1 as types 7/0xE/0x10/0x14/0x17 are, 6 s, the generic sounds 0x1E/0x1F; a best not kept is held
// until the next dock asks (the results' DockPostGame, not the ride's dock that unloads with the switch), a display
// notice is queued at once for the dock showing or the next one; a design choice to review; the game has no such
// notice (port feature). In the queue a notice carries the sort key 0xFFFFFFFF (+0x338, ascending: behind every record
// with a smaller key, among those with the same key in arrival order), the key most of the game's own builders write
// (the badge 0x82453D88, the DLC 0x82453E90, the damaged pass 0x82454768, the pass notice 0x82454910, the badges'
// summary 0x824571C8), and passes 0x82459AF8 whatever the gate (types 0, 6, 7, 0x12, 0x14, 0x15 and 0x18 only until
// `chapter_2_drop_gen_1` is completed): what the port tells the player is shown in the tutorial too.
pub const KIND_PORT: u32 = 0x100;
pub const KEY_PORT: u32 = u32::MAX;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notification {
    pub kind: u32,
    pub id: i32,
    pub title: String,
    pub message: String,
    pub icon: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub head: Notification,
    pub money: String,
    pub bracket_text: String,
    pub unk_earnings_label: String,
    pub count: u32,
    pub bracket: u32,
    pub post: u32,
    pub sender: u64,
    pub time: u32,
    pub stat: u8,
    pub data: Data,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Data {
    #[default]
    None,
    Drop {
        drop: u32,
        mode: u32,
    },
    Text {
        body: String,
    },
    GeotagPlaced {
        drop: u32,
    },
    Finished(LiveEventFinished),
    Unk03FF {
        drop: u32,
        mode: u32,
        title: String,
        body: String,
    },
    ExploreRecord {
        drop: u32,
        board_value: u32,
        value: u32,
    },
    Hint {
        flag: u32,
    },
    LiveEvent {
        event: u32,
    },
    Joined {
        event: ssx_ridernet_proto::liveevents::EventId,
        unk_sprt: u32,
    },
}

impl Record {
    pub fn keyed(head: Notification, key: u32) -> Record {
        Record { head, time: key, ..Record::default() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Notifications {
    queue: VecDeque<Record>,
    pub current: Option<Record>,
    pub request: u32,
    pub expanded: bool,
    pub live: bool,
    next_id: i32,
    held: Vec<Record>,
    music_timer: f32,
    selections_seen: Option<u32>,
    pub song: Option<ssx_assets::musicbox::NowPlaying>,
    pub song_card_held: bool,
    pub tasks: tasks::Tasks,
}

pub fn style(kind: u32) -> i32 {
    match kind {
        10 | 0xB => 2,
        0x11 => 3,
        0x14 => 1,
        _ => 0,
    }
}

pub fn display_time(kind: u32) -> i32 {
    match kind {
        1 | 4 | 6 | 7 | 0xB | 0xC | 0xD | 0x13 | 0x15 | 0x18 => 10000,
        0x14 | 0x16 | 0x17 => 3000,
        _ => 6000,
    }
}

pub fn sounds(kind: u32) -> (i32, i32) {
    match kind {
        1 | 3 | 4 | 0x13 => (0x20, 0x21),
        8 => (0x22, 0x23),
        9..=0xB => (0x24, 0x25),
        0xE..=0x11 => (0x26, 0x27),
        0x14 => (0x1A, 0x1B),
        0x16 => (0x1C, 0x1D),
        _ => (0x1E, 0x1F),
    }
}

pub fn actionable(kind: u32) -> bool {
    matches!(kind, 2 | 3 | 4 | 6 | 8 | 9 | 10 | 0xC | 0xD | 0xF | 0x13 | 0x15)
}

impl Notifications {
    pub fn music_selected(&mut self) {
        self.music_timer = MUSIC_DELAY;
    }

    pub fn now_playing_step(&mut self, dt: f32) -> Option<ssx_assets::musicbox::NowPlaying> {
        if self.music_timer <= 0.0 {
            return None;
        }
        self.music_timer -= dt;
        if self.music_timer > 0.0 {
            return None;
        }
        // PORT(choice): while a package holds the game's own card off (`music.hideGameCard`, it shows its own) the
        // timer's end is taken as the query's no-answer (armed again 0.5 s later, as 0x8245553C does), so the card of
        // the song then playing comes once no package holds it; the console had no packages.
        let song = self.song.clone().filter(|_| !self.song_card_held);
        self.music_timer = if song.is_some() { 0.0 } else { MUSIC_DELAY };
        song
    }

    pub fn music_selections(&mut self, count: u32) {
        if self.selections_seen.replace(count).is_some_and(|seen| seen != count) {
            self.music_selected();
        }
    }

    pub fn hold(&mut self, n: Notification) {
        self.held.push(Record::keyed(n, KEY_PORT));
        if self.held.len() > QUEUE_KEPT {
            self.held.remove(0);
        }
    }

    pub fn set_request(&mut self, n: u32, hidden: &BTreeSet<u64>) {
        self.request = n;
        if n != 0 {
            for h in std::mem::take(&mut self.held) {
                self.add(h, hidden);
            }
        }
    }
}

fn selectable(
    n: &Record,
    values: &UiValues,
    screen: u32,
    cache: &EventCache,
    career: &ssx_assets::career::CareerDb,
) -> Result<bool, &'static str> {
    Ok(match (n.head.kind, &n.data) {
        (9, Data::Joined { event, .. }) => {
            let Some(e) = cache.get(*event) else { return Ok(false) };
            values.bool(FLOW_GLOBAL_EVENTS_MENU_ENABLED) && e.drop.valid() && career.drop(e.drop.word).is_some()
        }
        (9, _) => return Err("type 9 without the live event's +0x348 (only 0x8245B1C0 makes one)"),
        (0xA, _) => values.bool(FLOW_GLOBAL_EVENTS_MENU_ENABLED),
        (0xF, Data::GeotagPlaced { .. }) => false,
        (6 | 7, _) => screen != crate::game::fe::screens::id::MAIN_MENU,
        _ => true,
    })
}

fn joined_texts(n: &mut Record, fe: &FrontEnd, env: &mut FeEnv) {
    let Data::Joined { event, .. } = n.data else { return };
    let Some(word) = env.live_events.0.get(event).map(|e| e.drop.word) else { return };
    let Some(drop) = fe.career.drop(word) else { return };
    let drop_name = env.loc.text(&drop.title);
    n.head.title = record_text(&env.loc.text("TXT_FRIEND_JOINED_LIVE_EVENT_SUBJECT"), TITLE_MAX);
    let name = fe.friends.names.get(n.sender);
    let controller = i64::from(env.values.int(crate::game::fe::pads::USER_CONTROLLER_ID));
    n.head.icon =
        name.map_or_else(|| GENERIC_ICON.into(), |name| crate::game::friends::screen::picture(controller, name));
    let body = env.loc.format("TXT_FRIEND_JOINED_LIVE_EVENT_BODY", &[name.unwrap_or_default(), &drop_name]);
    n.head.message = record_text(&body, MESSAGE_MAX);
}

pub fn add(fe: &mut FrontEnd, r: Record) {
    let (kind, sender) = (r.head.kind, r.sender);
    if !fe.notifications.add(r, &fe.friends.hidden) {
        fe.note(format!("notification: type {kind:#x} of hidden sender {sender} not queued (0x82453CB0)"));
    }
}

pub fn post_badge(fe: &mut FrontEnd, loc: &mut Localization, b: &ssx_assets::career::profile::BadgeText) {
    let n = Notification {
        kind: KIND_BADGE,
        id: 0,
        title: loc.text(&b.title),
        message: loc.text(&b.description),
        icon: b.icon.clone(),
    };
    fe.note(format!("notification: badge {} ({})", b.name, n.title));
    add(fe, Record::keyed(n, u32::MAX));
}

pub const KIND_BRACKET: u32 = 0xA;

pub fn bracket_record(loc: &mut Localization, event: u32, bracket: u32) -> Record {
    use crate::game::activity::{push::bracket_icon, welcome::bracket_name};
    let n = Notification {
        kind: KIND_BRACKET,
        id: 0,
        title: record_text(&loc.text("TXT_BRACKET_CHANGED_TITLE"), TITLE_MAX),
        message: record_text(&loc.text("TXT_BRACKET_CHANGED_DESC"), MESSAGE_MAX),
        icon: bracket_icon(bracket),
    };
    let bracket_text = loc.text(bracket_name(bracket));
    Record { bracket_text, bracket, data: Data::LiveEvent { event }, ..Record::keyed(n, u32::MAX) }
}

pub fn post_bracket(fe: &mut FrontEnd, loc: &mut Localization, event: u32, bracket: u32) {
    fe.note(format!("notification: event {event}: bracket {bracket} (0x824541E8)"));
    add(fe, bracket_record(loc, event, bracket));
}

pub const GEOTAG_ICON: &str = "assets\\notificationIcons\\notification_geotag.dds";

pub const GENERIC_ICON: &str = "assets\\notificationIcons\\generic.dds";

pub fn ride_icons(rules: &ssx_assets::career::profile::Rules) -> Vec<String> {
    let own = [GEOTAG_ICON.to_string(), GENERIC_ICON.to_string(), MUSIC_ICON.to_string()];
    rules.badge_texts.values().map(|b| b.icon.clone()).chain(own).collect()
}

pub fn post_geotag(fe: &mut FrontEnd, loc: &mut Localization, value: i64, collected: usize, total: usize) {
    let n = geotag_notification(loc, value, collected, total);
    fe.note(format!("notification: geotag collected ({value} credits, {collected} of {total})"));
    add(fe, Record::keyed(n, 0));
}

fn geotag_notification(loc: &mut Localization, value: i64, collected: usize, total: usize) -> Notification {
    use crate::game::loc::{FormatArg, format_positional};
    let title = loc.text("TXT_NOTIFY_GEOTAG_COLLECTED_TITLE");
    let money = loc.currency32(value as i32, true);
    let body = loc.text("TXT_NOTIFY_GEOTAG_OFFLINE_COLLECTED_BODY");
    let args = [FormatArg::Str(&money), FormatArg::Int(collected as i64), FormatArg::Int(total as i64)];
    let message = format_positional(&body, &args);
    Notification { kind: KIND_GEOTAG, id: 0, title, message, icon: GEOTAG_ICON.into() }
}

pub fn post_best_not_kept(
    fe: &mut FrontEnd,
    loc: &mut Localization,
    why: ssx_assets::career::profile::BestNotKept,
    icon: &str,
) {
    use ssx_assets::career::profile::BestNotKept;
    let body = match why {
        BestNotKept::ModStateFull => "TXT_AVA_BEST_NOT_KEPT_FULL",
        BestNotKept::NoEventId => "TXT_AVA_BEST_NOT_KEPT_NO_ID",
    };
    let n = Notification {
        kind: KIND_PORT,
        id: 0,
        title: loc.text("TXT_AVA_BEST_NOT_KEPT_TITLE"),
        message: loc.text(body),
        icon: icon.to_string(),
    };
    fe.note(format!("notification: best not kept ({why:?}), held for the next dock that asks"));
    fe.notifications.hold(n);
}

pub fn post_display_fallback(fe: &mut FrontEnd, loc: &mut Localization, to_window: bool) {
    let body = if to_window { "TXT_AVA_DISPLAY_TO_WINDOW" } else { "TXT_AVA_DISPLAY_TO_BORDERLESS" };
    let n = Notification {
        kind: KIND_PORT,
        id: 0,
        title: loc.text("TXT_AVA_DISPLAY_FALLBACK_TITLE"),
        message: loc.text(body),
        icon: GENERIC_ICON.into(),
    };
    fe.note(format!("notification: a display mode taken out (a window instead: {to_window})"));
    add(fe, Record::keyed(n, KEY_PORT));
}

pub const KIND_HINT: u32 = 0x18;

pub fn post_hint(fe: &mut FrontEnd, loc: &mut Localization, r: &crate::game::fe::hint::Record) {
    let page = r.pages.first().cloned().unwrap_or_default();
    let n = Notification {
        kind: KIND_HINT,
        id: 0,
        title: loc.text(&r.title),
        message: loc.text(&page.body),
        icon: page.images[0].clone(),
    };
    fe.note(format!("notification: tutorial hint {:#010x} ({})", r.key, n.title));
    let flag = ssx_formats::attrib::fnv1(r.title.as_bytes());
    add(fe, Record { data: Data::Hint { flag }, ..Record::keyed(n, 1) });
}

pub const MUSIC_ICON: &str = "assets\\notificationIcons\\music.dds";

fn info_text(text: &str, size: usize) -> String {
    let mut out = String::new();
    for c in text.chars().take(0x7F) {
        let unit = u32::from(c) & 0xFFFF;
        if unit == 0 {
            break;
        }
        // PORT(choice): a unit in U+D800…U+DFFF (a character past U+FFFF whose low 16 bits fall there) becomes
        // U+FFFD; a Rust string holds no lone surrogate. The console wrote the unit's three-byte form (0x82FEE774).
        let c = char::from_u32(unit).unwrap_or(char::REPLACEMENT_CHARACTER);
        if out.len() + c.len_utf8() >= size {
            break;
        }
        out.push(c);
    }
    out
}

pub(crate) const TITLE_MAX: usize = 0x31;
pub(crate) const MESSAGE_MAX: usize = 0xF9;

pub(crate) fn record_text(text: &str, max: usize) -> String {
    use crate::text::isolate;
    let (mut out, mut bytes, mut open) = (String::new(), 0, 0usize);
    for c in text.chars() {
        if isolate::is_mark(c) {
            open = if c == isolate::OPEN { open + 1 } else { open.saturating_sub(1) };
            out.push(c);
            continue;
        }
        // PORT(choice): the cut keeps whole characters (a Rust string holds no partial one); the console's cut at the
        // byte (0x8239E980) could keep the first bytes of a character the text field then shows as it may.
        if bytes + c.len_utf8() > max {
            break;
        }
        bytes += c.len_utf8();
        out.push(c);
    }
    out.extend(std::iter::repeat_n(isolate::CLOSE, open));
    out
}

pub fn song_notification(
    loc: &mut Localization,
    glyphs: Option<&std::collections::BTreeSet<char>>,
    song: &ssx_assets::musicbox::NowPlaying,
) -> Notification {
    let artist = crate::game::fe::ava::shown(&info_text(&song.artist, 0x32), glyphs);
    let title = crate::game::fe::ava::shown(&info_text(&song.title, 0xFA), glyphs);
    Notification {
        kind: KIND_MUSIC,
        id: 0,
        title: record_text(&loc.format("TXT_NOTIFICATON_SONG_ARTIST", &[&artist]), 0x31),
        message: record_text(&loc.format("TXT_NOTIFICATION_SONG_TITLE", &[&title]), 0xF9),
        icon: MUSIC_ICON.into(),
    }
}

pub fn now_playing_update(fe: &mut FrontEnd, loc: &mut Localization, dt: f32) {
    if let Some(song) = fe.notifications.now_playing_step(dt) {
        let n = song_notification(loc, fe.ava.glyphs.as_ref(), &song);
        fe.note(format!("notification: now playing {:#x} ({} - {})", song.id, song.artist, song.title));
        add(fe, Record::keyed(n, 0));
    }
}

pub fn update(fe: &mut FrontEnd, env: &mut FeEnv) {
    let all = match fe.notifications.request {
        1 => false,
        2 => true,
        _ => return,
    };
    if !fe.notifications.live
        || fe.notifications.current.is_some()
        || env.values.int(crate::game::values::id::FLOW_RECEIVE_NOTIFICATIONS) != 1
    {
        return;
    }
    let (ground_done, pass) = execute::gate_inputs(fe);
    let mut gate = Gate {
        ground_done,
        pass,
        hub_status: fe.hub_status,
        front_end: fe.frame_state == crate::game::fe::frame_state::FrameState::FrontEnd,
        named_flags: &mut fe.profile.named_flags,
        events: (&*env.live_events.0, env.live_events.1),
    };
    let (values, screen, cache, career) = (&*env.values, fe.screen, &*env.live_events.0, &fe.career);
    let mut notes = Vec::new();
    let n = &mut fe.notifications;
    let select = &mut |r: &Record| selectable(r, values, screen, cache, career);
    let shown = if n.count(&mut |r| execute::passes(r, &mut gate), &mut notes) > 0 {
        n.publish(all, &mut |r| execute::passes(r, &mut gate), select, &mut notes)
    } else {
        None
    };
    for line in notes {
        fe.note(line);
    }
    if let Some(mut n) = shown {
        joined_texts(&mut n, fe, env);
        fe.note(format!("notification {} published (type {:#x}, +0x338 {:#x})", n.head.id, n.head.kind, n.time));
        fe.notifications.current = Some(n);
        fe.publish.push(DP.into());
    }
}

pub fn action(fe: &mut FrontEnd, env: &mut FeEnv, action: &str, param: &ActionParam) {
    match action {
        "A_NotificationExecute" => {
            if let Some(n) = fe.notifications.current.take() {
                execute::execute(fe, env, &n);
            }
        }
        "A_NotificationRelease" => fe.notifications.current = None,
        "A_NotificationSetRequestType" => {
            let n = param.number as u32;
            if n <= 2 {
                fe.notifications.set_request(n, &fe.friends.hidden);
            }
        }
        "A_NotificationSetExpanded" => fe.notifications.expanded = param.number != 0.0,
        _ => {}
    }
}

pub fn build(fe: &FrontEnd, cx: &mut Ctx) -> Value {
    let o = Value::Object(cx.new_object());
    let r = fe.notifications.current.clone().unwrap_or_default();
    let n = &r.head;
    let (open, close) = sounds(n.kind);
    // PORT(choice): a record whose builder writes no +0x314 / +0x318 (every type but the owner's notice 0x11 and the
    // live event's result 0xB) publishes 0 for `numGeotags` / `bracket`; the console's constructor 0x82464E78 leaves
    // both unwritten, so its record carried whatever that memory (a builder's stack record) held before.
    for (k, v) in [
        ("messagetitle", Value::str(&n.title)),
        ("message", Value::str(&n.message)),
        ("iconurl", Value::str(&n.icon)),
        ("moneyLabel", Value::str("")),
        ("moneyLocalized", Value::str(&r.money)),
        ("bracketLocalized", Value::str(&r.bracket_text)),
        ("numGeotags", Value::Number(f64::from(r.count))),
        ("bracket", Value::Number(f64::from(r.bracket))),
        ("isActionable", Value::Bool(actionable(n.kind))),
        ("openSound", Value::Number(f64::from(open))),
        ("closeSound", Value::Number(f64::from(close))),
        ("style", Value::Number(f64::from(style(n.kind)))),
        ("displayTime", Value::Number(f64::from(display_time(n.kind)))),
    ] {
        let _ = cx.set_member(&o, k, v);
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_notice_has_its_strings_and_icon() {
        let strings: std::collections::HashMap<String, String> =
            serde_json::from_str(include_str!("../../../../../../assets/fe/strings/eng_us.json")).expect("strings");
        for key in ["TXT_AVA_DISPLAY_FALLBACK_TITLE", "TXT_AVA_DISPLAY_TO_BORDERLESS", "TXT_AVA_DISPLAY_TO_WINDOW"] {
            assert!(strings.get(key).is_some_and(|t| !t.is_empty()), "{key}");
        }
        let icons = ride_icons(&ssx_assets::career::profile::Rules::default());
        assert!(icons.iter().any(|i| i == GENERIC_ICON) && icons.iter().any(|i| i == GEOTAG_ICON), "{icons:?}");
    }

    #[test]
    fn a_geotag_s_counts_are_written_by_the_text_s_conversion_without_groups() {
        use crate::game::loc::Language;
        for language in Language::ALL {
            let mut loc = Localization::empty(language);
            loc.add_port_string("TXT_NOTIFY_GEOTAG_OFFLINE_COLLECTED_BODY", "%1s|%2d|%3d").expect("a free key");
            loc.add_port_string("TXT_NOTIFY_GEOTAG_COLLECTED_TITLE", "T").expect("a free key");
            let n = geotag_notification(&mut loc, 1_500, 1_234, 10_000);
            let money = loc.currency32(1_500, true);
            assert_eq!(n.message, format!("{money}|1234|10000"), "{language:?}");
            assert_eq!((n.kind, n.title.as_str(), n.icon.as_str()), (KIND_GEOTAG, "T", GEOTAG_ICON));
            assert_ne!(loc.int(1_234), "1234", "{language:?}: format 5 would have grouped it");
            let n = geotag_notification(&mut loc, 1 << 31, 0, 599);
            assert_eq!(n.message, format!("{}|0|599", loc.currency32(i32::MIN, true)), "{language:?}");
        }
    }

    #[test]
    fn a_selection_posts_the_song_after_half_a_second() {
        use ssx_assets::musicbox::NowPlaying;
        let mut q = Notifications::default();
        q.music_selections(3);
        assert!(q.now_playing_step(1.0).is_none(), "the first report only sets the count");
        q.music_selections(4);
        assert!(q.now_playing_step(0.25).is_none());
        assert!(q.now_playing_step(0.25).is_none(), "no answer: armed again");
        let song = NowPlaying { id: 0x9d, title: "Houdini".into(), artist: "Foster The People".into() };
        q.song = Some(song.clone());
        assert!(q.now_playing_step(0.4).is_none());
        assert_eq!(q.now_playing_step(0.1), Some(song.clone()));
        assert!(q.now_playing_step(1.0).is_none(), "off after the post");
        q.music_selections(5);
        q.song_card_held = true;
        assert!(q.now_playing_step(0.5).is_none(), "held: no card");
        assert!(q.now_playing_step(0.5).is_none(), "held: armed again");
        q.song_card_held = false;
        assert_eq!(q.now_playing_step(0.5), Some(song.clone()), "let go: the card of the song playing");
        assert!(q.now_playing_step(1.0).is_none());

        let mut loc = Localization::empty(crate::game::loc::Language::English);
        loc.add_port_string("TXT_NOTIFICATON_SONG_ARTIST", "ARTIST:  %1s").expect("artist");
        loc.add_port_string("TXT_NOTIFICATION_SONG_TITLE", "TITLE:  %1s").expect("title");
        let strip = crate::text::isolate::strip;
        let n = song_notification(&mut loc, None, &song);
        assert_eq!((n.kind, n.icon.as_str()), (KIND_MUSIC, MUSIC_ICON));
        assert_eq!(
            (strip(&n.title), strip(&n.message)),
            ("ARTIST:  Foster The People".into(), "TITLE:  Houdini".into())
        );
        assert_eq!(
            (display_time(n.kind), sounds(n.kind), actionable(n.kind), style(n.kind)),
            (3000, (0x1E, 0x1F), false, 0)
        );
        q.request = 1;
        q.add(Record::keyed(n, 0), &BTreeSet::new());
        assert_eq!(take(&mut q, &UiValues::new()).map(|n| n.head.kind), Some(KIND_MUSIC), "the ride's dock takes it");
        let long = NowPlaying { id: 1, title: "x".repeat(200), artist: "a".repeat(60) };
        let n = song_notification(&mut loc, None, &long);
        assert_eq!(strip(&n.title), format!("ARTIST:  {}", "a".repeat(40)));
        assert_eq!(strip(&n.message), format!("TITLE:  {}", "x".repeat(0x7F)));
        assert_eq!(
            n.title.matches(crate::text::isolate::OPEN).count(),
            n.title.matches(crate::text::isolate::CLOSE).count()
        );
        assert_eq!(info_text(&"é".repeat(200), 0xFA), "é".repeat(124), "whole characters below 0xFA bytes");
        assert_eq!(info_text("a\u{1D800}b", 0x32), "a\u{FFFD}b", "the low 16 bits a surrogate");
        assert_eq!(info_text("a\u{10000}b", 0x32), "a", "the low 16 bits 0 end the text");
    }

    fn take(q: &mut Notifications, values: &UiValues) -> Option<Record> {
        let all = match q.request {
            1 => false,
            2 => true,
            _ => return None,
        };
        let (mut flags, cache) = (BTreeSet::new(), EventCache::default());
        let mut gate = Gate {
            ground_done: true,
            pass: false,
            hub_status: 0,
            front_end: true,
            named_flags: &mut flags,
            events: (&cache, 0),
        };
        let career = ssx_assets::career::CareerDb::default();
        let select =
            &mut |r: &Record| selectable(r, values, crate::game::fe::screens::id::EXPLORE_DROP, &cache, &career);
        q.publish(all, &mut |r| execute::passes(r, &mut gate), select, &mut Vec::new())
    }

    #[test]
    fn the_record_publishes_its_money_and_bracket_and_the_head_goes_with_it() {
        let v = UiValues::new();
        let mut q = Notifications { request: 2, ..Notifications::default() };
        let head = |kind| Notification { kind, ..Notification::default() };
        let placed = Record { data: Data::GeotagPlaced { drop: 0x51 }, ..Record::keyed(head(0xF), 0) };
        q.add(placed, &BTreeSet::new());
        let owner = Record { money: "$12".into(), count: 3, ..Record::keyed(head(0x11), u32::MAX) };
        q.add(owner, &BTreeSet::new());
        assert_eq!(take(&mut q, &v).map(|n| (n.head.kind, n.money, n.count)), Some((0x11, "$12".into(), 3)));
        assert_eq!(q.queued().iter().map(|r| r.head.kind).collect::<Vec<_>>(), [0x11], "the placed notice unlinked");
        let r = Record::keyed(head(KIND_BADGE), u32::MAX);
        assert_eq!((r.money.as_str(), r.bracket_text.as_str(), r.count, r.bracket, r.sender), ("", "", 0, 0, 0));
    }

    #[test]
    fn the_selection_per_type() {
        use crate::game::fe::screens::id::{EQUIPMENT, MAIN_MENU};
        use crate::game::liveevents::cache::Entry;
        use crate::game::liveevents::drops::DropHandle;
        let mut v = UiValues::new();
        let mut cache = EventCache::default();
        let mut career = ssx_assets::career::CareerDb::default();
        let r = |kind, data| Record { data, ..Record::keyed(Notification { kind, ..Notification::default() }, 0) };
        let id = |n| ssx_ridernet_proto::liveevents::EventId::new(n).expect("an id");
        let joined = r(9, Data::Joined { event: id(7), unk_sprt: 0 });
        let sel =
            |r: &Record, v: &UiValues, s, c: &EventCache, d: &ssx_assets::career::CareerDb| selectable(r, v, s, c, d);
        assert_eq!(sel(&r(0xA, Data::LiveEvent { event: 7 }), &v, EQUIPMENT, &cache, &career), Ok(false));
        assert_eq!(sel(&joined, &v, EQUIPMENT, &cache, &career), Ok(false), "not cached, UI 0xA3 clear");
        v.set_bool(0xA3, true);
        assert_eq!(sel(&r(0xA, Data::LiveEvent { event: 7 }), &v, EQUIPMENT, &cache, &career), Ok(true));
        assert_eq!(sel(&joined, &v, EQUIPMENT, &cache, &career), Ok(false), "not cached (0x82459864)");
        cache.entries.push(Entry::new(id(7)));
        assert_eq!(sel(&joined, &v, EQUIPMENT, &cache, &career), Ok(false), "+0x200 not valid (0x82459890)");
        cache.entries[0].drop = DropHandle { collection: 0xD0D0, run_time: true, word: 0x51 };
        assert_eq!(sel(&joined, &v, EQUIPMENT, &cache, &career), Ok(false), "no ge_drop 0x51 (0x824598B0)");
        career.drops.push(ssx_assets::career::data::Drop {
            key: 0x51,
            track: String::new(),
            track_key: 0,
            peak: String::new(),
            title: "TXT_NM_DRP_X".into(),
            selectable: true,
            difficulty: 0,
        });
        assert_eq!(sel(&joined, &v, EQUIPMENT, &cache, &career), Ok(true), "the generated drop's ge_drop");
        assert!(sel(&r(9, Data::None), &v, EQUIPMENT, &cache, &career).is_err(), "only 0x8245B1C0 makes one");
        v.set_bool(0xA3, false);
        assert_eq!(sel(&joined, &v, EQUIPMENT, &cache, &career), Ok(false), "UI 0xA3 clear (0x82459878)");
        let other = r(9, Data::Joined { event: id(8), unk_sprt: 0 });
        assert_eq!(sel(&other, &v, EQUIPMENT, &cache, &career), Ok(false));
        assert_eq!(sel(&r(0xF, Data::GeotagPlaced { drop: 0x51 }), &v, EQUIPMENT, &cache, &career), Ok(false));
        for kind in [6, 7] {
            assert_eq!(sel(&r(kind, Data::None), &v, MAIN_MENU, &cache, &career), Ok(false));
            assert_eq!(sel(&r(kind, Data::None), &v, EQUIPMENT, &cache, &career), Ok(true));
        }
        for kind in [0xD, 0xE, 0x10, 0x11, 0x13, 0x14, 0x15, 0x17, 0x18, KIND_PORT] {
            assert_eq!(sel(&r(kind, Data::None), &v, MAIN_MENU, &cache, &career), Ok(true), "{kind:#x}");
        }
    }

    #[test]
    fn the_local_records_carry_their_builders_keys() {
        let mut q = Notifications::default();
        let none = BTreeSet::new();
        let head = |kind| Notification { kind, ..Notification::default() };
        q.add(Record::keyed(head(KIND_BADGE), u32::MAX), &none);
        q.add(Record { data: Data::Hint { flag: 9 }, ..Record::keyed(head(KIND_HINT), 1) }, &none);
        q.add(Record::keyed(head(KIND_GEOTAG), 0), &none);
        q.add(Record::keyed(head(KIND_MUSIC), 0), &none);
        q.hold(head(KIND_PORT));
        q.set_request(1, &none);
        let order: Vec<_> = q.queued().iter().map(|r| (r.head.kind, r.time)).collect();
        assert_eq!(
            order,
            [(KIND_GEOTAG, 0), (KIND_MUSIC, 0), (KIND_HINT, 1), (KIND_BADGE, u32::MAX), (KIND_PORT, KEY_PORT)]
        );
    }

    #[test]
    fn the_port_notices_wait_for_a_dock_that_asks() {
        let mut q = Notifications::default();
        let v = UiValues::new();
        let none = BTreeSet::new();
        assert_eq!((style(KIND_BADGE), display_time(KIND_BADGE), sounds(KIND_BADGE)), (1, 3000, (26, 27)));
        assert_eq!(
            (style(KIND_GEOTAG), display_time(KIND_GEOTAG), sounds(KIND_GEOTAG), actionable(KIND_GEOTAG)),
            (0, 6000, (0x26, 0x27), false)
        );
        q.request = 1;
        q.hold(Notification { kind: KIND_PORT, ..Default::default() });
        assert!(take(&mut q, &v).is_none(), "held from the dock that asked before it");
        q.set_request(0, &none);
        assert!(take(&mut q, &v).is_none(), "a provider's reset does not ask");
        q.set_request(1, &none);
        assert_eq!(take(&mut q, &v).map(|n| n.head.kind), Some(KIND_PORT));
        for i in 0..30 {
            q.hold(Notification { kind: KIND_PORT, message: i.to_string(), ..Default::default() });
        }
        q.set_request(2, &none);
        assert_eq!(q.queued().len(), QUEUE_KEPT);
        assert_eq!(q.queued().front().map(|n| n.head.message.as_str()), Some("6"));
        assert_eq!(
            (style(KIND_PORT), display_time(KIND_PORT), sounds(KIND_PORT), actionable(KIND_PORT)),
            (0, 6000, (0x1E, 0x1F), false)
        );
    }

    fn update_on(fe: &mut FrontEnd, values: &mut UiValues) {
        let mut loc = Localization::empty(crate::game::loc::Language::English);
        let (mut nav, mut none) = (Vec::new(), crate::game::ridernet::NoRiderNet::default());
        let live_events = (&mut EventCache::default(), 0);
        update(
            fe,
            &mut FeEnv {
                values,
                loc: &mut loc,
                nav_events: &mut nav,
                nav_idle: true,
                ridernet: &mut none,
                live_events,
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        );
    }

    #[test]
    fn the_update_drops_what_the_gate_refuses() {
        use crate::game::fe::frame_state::FrameState;
        use ssx_assets::career::profile::DropState;
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        let mut values = UiValues::new();
        values.set_int(crate::game::values::id::FLOW_RECEIVE_NOTIFICATIONS, 1);
        fe.construct(&values, "notification");
        fe.notifications.request = 1;
        let head = |kind| Notification { kind, ..Notification::default() };
        add(&mut fe, Record::keyed(head(KIND_GEOTAG), 0));
        add(&mut fe, Record::keyed(head(KIND_MUSIC), 0));
        add(&mut fe, Record::keyed(head(KIND_BADGE), u32::MAX));
        update_on(&mut fe, &mut values);
        assert_eq!(fe.notifications.current.as_ref().map(|r| r.head.kind), Some(KIND_BADGE));
        assert!(fe.notifications.queued().is_empty(), "the pickup and the song refused, the badge the head");
        assert_eq!(fe.log.iter().filter(|l| l.contains("unlinked by 0x82459E20")).count(), 2, "{:#?}", fe.log);
        fe.notifications.current = None;
        fe.profile.drop_states.insert(crate::game::fe::menu::GROUND_TUTORIAL, DropState::Completed);
        add(&mut fe, Record::keyed(head(KIND_GEOTAG), 0));
        update_on(&mut fe, &mut values);
        assert_eq!(fe.notifications.current.take().map(|r| r.head.kind), Some(KIND_GEOTAG));
        let flag = ssx_formats::attrib::fnv1(b"TXT_HINT_TITLE");
        fe.profile.named_flags.insert(flag);
        add(&mut fe, Record { data: Data::Hint { flag }, ..Record::keyed(head(KIND_HINT), 1) });
        fe.frame_state = FrameState::FrontEnd;
        update_on(&mut fe, &mut values);
        assert_eq!(fe.notifications.queued().len(), 1, "kept in the front end; request 1 does not ask for it");
        fe.frame_state = FrameState::Level;
        update_on(&mut fe, &mut values);
        assert!(fe.notifications.queued().is_empty() && fe.notifications.current.is_none());
        assert!(!fe.profile.named_flags.contains(&flag), "the hint's flag erased: shown again");
    }
}
