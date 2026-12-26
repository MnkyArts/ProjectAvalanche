use std::collections::BTreeSet;

use super::*;
use crate::game::fe::notify::{Data, KIND_BRACKET, Notifications, bracket_record, post_bracket};
use crate::game::liveevents::cache::{Entry, EventCache};
use crate::game::loc::Language;
use crate::game::ridernet::NoRiderNet;
use crate::game::values::UiValues;
use ssx_ridernet_proto::liveevents::EventId;

fn strings() -> Localization {
    let mut loc = Localization::empty(Language::English);
    for (key, text) in [
        ("TXT_ADD_FRIENDS_NOTIFICATION_TITLE", "Expand your SSX Network"),
        ("TXT_ADD_FRIENDS_NOTIFICATION_BODY", "Add %1s and %2d other Rivals."),
        ("TXT_ADD_FRIEND_NOTIFICATION_BODY", "Add %1s as a Rival."),
        ("TXT_NOTIFICATION_NEW_BADGE_AWARDED_TITLE", "New Badge Awarded"),
        (
            "TXT_NOTIFICATION_NEW_BADGE_AWARDED_BODY",
            "You just earned a new Badge!  View your Badges in the Badge screen.",
        ),
        ("TXT_NOTIFICATION_NEW_BADGES_AWARDED_TITLE", "New Badges Awarded"),
        (
            "TXT_NOTIFICATION_NEW_BADGES_AWARDED_BODY",
            "%1d new Badges have been awarded.  View your Badges in the Badge screen.",
        ),
        ("TXT_BRACKET_CHANGED_TITLE", "Global Event Bracket Changed"),
        ("TXT_BRACKET_CHANGED_DESC", "Your New Bracket:"),
        ("TXT_BRACKETNAME_2", "Gold"),
        ("TXT_BRACKETNAME_NONE", "DNP"),
    ] {
        loc.add_port_string(key, text).expect("a test string");
    }
    loc
}

#[test]
fn the_timers_count_down_and_stop_on_0() {
    let t = Tasks::default();
    assert_eq!((t.add_friends, t.badges), (60.0, 600.0));
    let mut timer = 1.0;
    assert!(!due(&mut timer, 0.75) && timer == 0.25);
    assert!(!due(&mut timer, 0.25) && timer == 0.0, "the step that reaches 0 is not due");
    for _ in 0..3 {
        assert!(!due(&mut timer, 1.0) && timer == 0.0, "at 0 exactly: never again");
    }
    let mut timer = 0.25;
    assert!(!due(&mut timer, 0.5) && timer == -0.25);
    assert!(due(&mut timer, 0.5) && timer == -0.25, "below 0: due, the timer kept");
}

#[test]
fn the_add_friends_task_needs_a_named_entry_and_an_empty_queue() {
    let mut timer = -1.0;
    assert_eq!(add_friends_due(&mut timer, 0.1, (0, None), true), None);
    assert_eq!(add_friends_due(&mut timer, 0.1, (3, None), true), None, "no entry has its name yet");
    assert_eq!(add_friends_due(&mut timer, 0.1, (3, Some("bob")), false), None, "the queue holds a record");
    assert_eq!(timer, -1.0);
    assert_eq!(add_friends_due(&mut timer, 0.1, (3, Some("bob")), true), Some(("bob", 3)));
    assert_eq!(timer, ADD_FRIENDS_AGAIN);
    assert_eq!(add_friends_due(&mut timer, 0.1, (3, Some("bob")), true), None, "counting down");
    let mut timer = 0.0;
    assert_eq!(add_friends_due(&mut timer, 0.1, (3, Some("bob")), true), None, "stuck at 0");
}

#[test]
fn the_add_friends_record_names_the_first_and_counts_the_others() {
    let mut loc = strings();
    let one = add_friends_record(&mut loc, 2, "bob", 1, 1_700_000_000);
    assert_eq!((one.head.kind, one.time, one.sender), (KIND_ADD_FRIENDS, 1_700_000_000, 0));
    assert_eq!(
        (one.head.title.as_str(), one.head.message.as_str()),
        ("Expand your SSX Network", "Add bob as a Rival.")
    );
    assert_eq!(one.head.icon, "img://gamerpic://2_bob_1.dds");
    let many = add_friends_record(&mut loc, 0, "bob", 25, 7);
    assert_eq!(many.head.message, "Add bob and 24 other Rivals.");
    let long = "n".repeat(300);
    let r = add_friends_record(&mut loc, 0, &long, 2, 7);
    assert_eq!(r.head.message.len(), MESSAGE_MAX, "the cutting setter 0x82465458");
    assert!(matches!(r.data, Data::None));
}

#[test]
fn the_badges_task_needs_a_count_and_an_empty_queue() {
    let mut timer = -1.0;
    assert_eq!(badges_due(&mut timer, 0.1, None, true), None);
    assert_eq!(timer, BADGES_NO_MANAGER);
    let (mut timer, mut count) = (-1.0, 0);
    assert_eq!(badges_due(&mut timer, 0.1, Some(&mut count), true), None);
    count = -3;
    assert_eq!(badges_due(&mut timer, 0.1, Some(&mut count), true), None, "read signed");
    count = 2;
    assert_eq!(badges_due(&mut timer, 0.1, Some(&mut count), false), None, "the queue holds a record");
    assert_eq!((timer, count), (-1.0, 2));
    assert_eq!(badges_due(&mut timer, 0.1, Some(&mut count), true), Some(2));
    assert_eq!((timer, count), (BADGES_AGAIN, 0));
}

#[test]
fn the_badges_record_by_its_count() {
    let mut loc = strings();
    let one = badges_record(&mut loc, 1, "badge.dds".into());
    assert_eq!((one.head.kind, one.time), (KIND_BADGES, u32::MAX));
    assert_eq!(
        (one.head.title.as_str(), one.head.message.as_str(), one.head.icon.as_str()),
        ("New Badge Awarded", "You just earned a new Badge!  View your Badges in the Badge screen.", "badge.dds")
    );
    let three = badges_record(&mut loc, 3, String::new());
    assert_eq!(
        (three.head.title.as_str(), three.head.message.as_str()),
        ("New Badges Awarded", "3 new Badges have been awarded.  View your Badges in the Badge screen.")
    );
}

#[test]
fn the_badges_icon_is_the_newest_badges() {
    let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
    assert_eq!(badges_icon(&fe), "");
    let b = |icon: &str| ssx_assets::career::profile::BadgeText { icon: icon.into(), ..Default::default() };
    fe.rules.badge_texts.insert(1, b("one.dds"));
    fe.rules.badge_texts.insert(2, b("two.dds"));
    fe.profile.recent_badges = vec![2, 1];
    assert_eq!(badges_icon(&fe), "two.dds");
    fe.profile.recent_badges = vec![3, 1];
    assert_eq!(badges_icon(&fe), "", "the ring's newest key has no definition");
}

#[test]
fn the_update_posts_the_badges_summary_when_its_timer_runs_out() {
    let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
    let (mut values, mut loc, mut nav, mut none) = (UiValues::new(), strings(), Vec::new(), NoRiderNet::default());
    let mut cache = EventCache::default();
    let mut step = |fe: &mut FrontEnd, dt: f32| {
        let env = &mut FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut none,
            live_events: (&mut cache, 5),
            geocache: &crate::game::geocache::GeoCache::new(0),
        };
        update(fe, env, dt);
    };
    fe.badge_awards = 2;
    step(&mut fe, 599.5);
    step(&mut fe, 1.0);
    assert!(fe.notifications.queued().is_empty(), "the step that crosses 0 is not due");
    step(&mut fe, 1.0);
    let r = fe.notifications.queued().front().expect("the summary");
    assert_eq!(
        (r.head.kind, r.head.message.as_str(), r.time),
        (KIND_BADGES, "2 new Badges have been awarded.  View your Badges in the Badge screen.", u32::MAX)
    );
    assert_eq!((fe.badge_awards, fe.notifications.tasks.badges), (0, BADGES_AGAIN));
    assert!(fe.notifications.tasks.add_friends < 0.0, "due, but the add-friend list is empty");
    fe.badge_awards = 1;
    fe.notifications.tasks.badges = -1.0;
    step(&mut fe, 1.0);
    assert_eq!((fe.notifications.queued().len(), fe.badge_awards), (1, 1), "a record queued: it waits");
}

#[test]
fn the_bracket_record_and_its_replacement() {
    let mut loc = strings();
    let r = bracket_record(&mut loc, 7, 2);
    assert_eq!((r.head.kind, r.time, r.bracket), (KIND_BRACKET, u32::MAX, 2));
    assert_eq!(
        (r.head.title.as_str(), r.head.message.as_str(), r.bracket_text.as_str()),
        ("Global Event Bracket Changed", "Your New Bracket:", "Gold")
    );
    assert_eq!(r.head.icon, crate::game::activity::push::bracket_icon(2));
    assert_eq!(r.data, Data::LiveEvent { event: 7 });
    assert_eq!(bracket_record(&mut loc, 7, 5).bracket_text, "DNP", "above 4: `TXT_BRACKETNAME_NONE`");
    let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
    post_bracket(&mut fe, &mut loc, 7, 1);
    post_bracket(&mut fe, &mut loc, 8, 1);
    post_bracket(&mut fe, &mut loc, 7, 2);
    let queued: Vec<_> = fe.notifications.queued().iter().map(|r| (r.data.clone(), r.bracket)).collect();
    assert_eq!(queued, [(Data::LiveEvent { event: 8 }, 1), (Data::LiveEvent { event: 7 }, 2)]);
}

#[test]
fn the_live_event_records_on_the_cleanup() {
    let mut cache = EventCache::default();
    for (event, ends_at) in [(7, 1_000), (8, 990)] {
        let mut e = Entry::new(EventId::new(event).expect("an id"));
        e.ends_at = ends_at;
        cache.entries.push(e);
    }
    let mut q = Notifications::default();
    let mut loc = strings();
    let none = BTreeSet::new();
    for event in [7, 8, 9, 0, u32::MAX] {
        q.add(bracket_record(&mut loc, event, 1), &none);
    }
    let mut flags = BTreeSet::new();
    let mut gate = super::super::Gate {
        ground_done: true,
        pass: false,
        hub_status: 0,
        front_end: true,
        named_flags: &mut flags,
        events: (&cache, 975),
    };
    let verdicts: Vec<_> = q.queued().iter().map(|r| super::super::execute::passes(r, &mut gate)).collect();
    assert_eq!(
        verdicts,
        [Ok(true), Ok(false), Ok(false), Ok(false), Ok(false)],
        "25 s, 15 s, not cached, 0, the largest"
    );
    let event = |r: &Record| if let Data::LiveEvent { event } = r.data { event } else { 1 };
    let mut notes = Vec::new();
    let mut left = Vec::new();
    for _ in 0..3 {
        q.cleanup(&mut |r| super::super::execute::passes(r, &mut gate), &mut notes);
        left.push(q.queued().iter().map(event).collect::<Vec<_>>());
    }
    assert_eq!(left, [vec![7, 8, 0], vec![7, 8], vec![7]], "{notes:#?}");
}
