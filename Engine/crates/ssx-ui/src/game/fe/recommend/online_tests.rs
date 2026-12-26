use ssx_ridernet_proto::activityfeed::PostId;
use ssx_ridernet_proto::liveevents::EventId;
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::engine::{Candidate, Collector, Extra, MAP_CAP, Objects, kind};
use super::events::{self, Maxima};
use super::feed::{self, FLAG_EXPLORE, FLAG_GLOBAL, Feed, WINDOW};
use crate::game::activity::wall::{Item, Payload, SenderType};
use crate::game::liveevents::cache::{Entry, EventCache};
use crate::game::liveevents::drops::DropHandle;
use crate::game::records::rows::{KIND_FRIEND, KIND_OWN, Row};

const ME: u64 = 0x100;
const ANNA: u64 = 11;
const BEN: u64 = 12;
const STRANGER: u64 = 77;
const OWN_KEY: u64 = 0x55;
const NOW: u32 = 1_000_000;
const PER_MS: u32 = 0x30E3_3F38;

fn item(sender: u64, sender_type: SenderType, time: u32, payload: Payload) -> Item {
    Item { post: PostId::new(1).expect("an id"), sender, sender_type, time, flag: 0, payload }
}

fn post(drop: u32, mode: u32) -> Payload {
    Payload::Unk03FF { drop: DropKey(drop), mode, title: "Title".into(), body: "Body".into() }
}

fn like(drop: u32, mode: u32) -> Payload {
    Payload::LikeIt { drop: DropKey(drop), mode }
}

fn record(drop: u32, pscr: u32, scr: u32) -> Payload {
    Payload::ExploreRecord { drop: DropKey(drop), board_value: pscr, value: scr }
}

fn below_100(key: u32) -> bool {
    key < 100
}

fn source<'a>(items: &'a [Item], events: &'a EventCache, own: u64) -> Feed<'a> {
    Feed { items, users: &[ANNA, BEN], own, own_key: OWN_KEY, now: NOW, events, valid: &below_100 }
}

fn walk(src: &Feed<'_>, keys: &[u32], flags: u32) -> (Collector, Objects) {
    let (mut c, mut o) = (Collector::default(), Objects::default());
    feed::walk(src, keys, flags, &|_| None, &mut c, &mut o);
    (c, o)
}

fn drops(c: &Collector, k: u32) -> Vec<u32> {
    c.bucket(k).iter().map(|x| x.drop).collect()
}

#[test]
fn the_age_weight_counts_down_a_window_of_604_800_000() {
    let k = f32::from_bits(PER_MS);
    assert_eq!(feed::recency(NOW, NOW), (WINDOW as f32) * k);
    assert!((feed::recency(NOW, NOW) - 1.0).abs() < 1e-6);
    assert_eq!(feed::recency(NOW, NOW - 3_600), ((WINDOW - 3_600) as f32) * k);
    assert_eq!(feed::recency(WINDOW - 1, 0), k);
    assert_eq!(feed::recency(WINDOW, 0), 0.0);
    assert_eq!(feed::recency(0, 1), 0.0, "a post from the future");
}

#[test]
fn the_walk_takes_the_players_and_the_friends_posts() {
    let cache = EventCache::default();
    let items = [
        item(ME, SenderType::USER, 50, post(1, 0)),
        item(ANNA, SenderType::USER, 50, post(2, 0)),
        item(STRANGER, SenderType::USER, 50, post(3, 0)),
        item(ANNA, SenderType::NONE, 50, post(4, 0)),
    ];
    let (c, _) = walk(&source(&items, &cache, ME), &[1, 2, 3, 4], FLAG_EXPLORE);
    assert_eq!(drops(&c, kind::POST), [1, 2]);
    let (c, _) = walk(&source(&items, &cache, 0), &[1, 2, 3, 4], FLAG_EXPLORE);
    assert_eq!(drops(&c, kind::POST), [2, 4]);
}

#[test]
fn a_post_needs_its_modes_flag_the_key_and_a_valid_drop() {
    let cache = EventCache::default();
    let one = |payload: Payload, keys: &[u32], flags: u32| {
        let items = [item(ANNA, SenderType::USER, NOW - 60, payload)];
        walk(&source(&items, &cache, ME), keys, flags).0.bucket(kind::POST).to_vec()
    };
    let got = one(post(7, 3), &[7], FLAG_GLOBAL);
    let extra = Extra::Post { title: "Title".into(), body: "Body".into(), time: NOW - 60 };
    let want = Candidate { id: 1, mode: 3, extra, ..Candidate::new(kind::POST, feed::recency(NOW, NOW - 60), 7) };
    assert_eq!(got, [want]);
    assert!(one(post(7, 3), &[7], FLAG_EXPLORE).is_empty());
    assert!(one(post(7, 0), &[7], FLAG_GLOBAL).is_empty());
    assert!(one(post(7, 1), &[7], FLAG_EXPLORE | FLAG_GLOBAL).is_empty(), "MODE 1: neither case");
    assert!(one(post(7, 0), &[8], FLAG_EXPLORE).is_empty());
    assert!(one(post(170, 0), &[170], FLAG_EXPLORE).is_empty(), "an invalid drop");
    assert_eq!(one(post(7, 0), &[7], FLAG_EXPLORE).len(), 1);
}

#[test]
fn a_friends_favourite_of_an_event_takes_the_entrys_drop() {
    let mut cache = EventCache::default();
    let mut e = Entry::new(EventId::new(31).expect("an id"));
    e.drop = DropHandle { collection: 7, run_time: false, word: 0x77 };
    cache.entries.push(e);
    let one = |payload: Payload, keys: &[u32], flags: u32| {
        let items = [item(ANNA, SenderType::USER, NOW - 5, payload)];
        walk(&source(&items, &cache, ME), keys, flags).0.bucket(kind::FRIEND_FAVORITE).to_vec()
    };
    let got = one(like(31, 3), &[7], FLAG_GLOBAL);
    let extra = Extra::Favorite { time: NOW - 5, poster: ANNA };
    let base = Candidate::new(kind::FRIEND_FAVORITE, feed::recency(NOW, NOW - 5), 7);
    assert_eq!(got, [Candidate { id: 1, mode: 3, extra: extra.clone(), ..base.clone() }]);
    assert!(one(like(31, 3), &[8], FLAG_GLOBAL).is_empty(), "the entry's drop not a key");
    assert!(one(like(32, 3), &[7], FLAG_GLOBAL).is_empty(), "no entry has the id");
    assert!(one(like(0, 3), &[0], FLAG_GLOBAL).is_empty(), "id 0 names no event");
    assert!(one(like(31, 3), &[7], FLAG_EXPLORE).is_empty());
    assert_eq!(one(like(7, 0), &[7], FLAG_EXPLORE), [Candidate { id: 1, mode: 0, extra, ..base }]);
    assert!(one(like(7, 0), &[7], FLAG_GLOBAL).is_empty());
}

fn board_row(kind: u32, entity: u64, value: u32, modified: u32) -> Row {
    Row { entity, value, modified, ..Row::new(kind) }
}

fn records(items: &[Item], rows: &[Row], event_type: i64, flags: u32) -> Vec<Candidate> {
    let cache = EventCache::default();
    let (mut c, mut o) = (Collector::default(), Objects::default());
    let boards = |key: u32| (key == 7).then_some((rows, event_type));
    feed::walk(&source(items, &cache, ME), &[7], flags, &boards, &mut c, &mut o);
    c.bucket(kind::FRIEND_RECORD).to_vec()
}

#[test]
fn a_friends_record_above_the_players_needs_both_rows_in_order() {
    let rows = [board_row(KIND_FRIEND, ANNA, 900, 0), board_row(KIND_OWN, OWN_KEY, 800, 10)];
    let one = |sender: u64, payload: Payload, time: u32, rows: &[Row], event_type: i64| {
        records(&[item(sender, SenderType::USER, time, payload)], rows, event_type, FLAG_EXPLORE)
    };
    let extra = Extra::Record { time: 20, value: 900, own: 800, poster: ANNA };
    let want = Candidate { id: 1, extra, ..Candidate::new(kind::FRIEND_RECORD, feed::recency(NOW, 20), 7) };
    assert_eq!(one(ANNA, record(7, 700, 900), 20, &rows, 0), [want]);
    assert!(one(ANNA, record(7, 700, 900), 10, &rows, 0).is_empty(), "TIME not after the row's");
    assert!(one(ANNA, record(7, 850, 900), 20, &rows, 0).is_empty(), "the player's value not above PSCR");
    assert!(one(ANNA, record(7, 700, 800), 20, &rows, 0).is_empty(), "SCR not above the player's");
    assert!(one(BEN, record(7, 700, 900), 20, &rows, 0).is_empty(), "no row of the poster");
    let after = [board_row(KIND_OWN, OWN_KEY, 800, 10), board_row(KIND_FRIEND, ANNA, 900, 0)];
    assert!(one(ANNA, record(7, 700, 900), 20, &after, 0).is_empty(), "the friend's row after the player's");
    assert!(one(ANNA, record(7, 700, 900), 20, &rows[..1], 0).is_empty(), "no row of the player");
    assert!(one(ANNA, record(170, 700, 900), 20, &rows, 0).is_empty(), "not a key");
    let timed = [board_row(KIND_FRIEND, ANNA, 700, 0), board_row(KIND_OWN, OWN_KEY, 800, 10)];
    assert_eq!(one(ANNA, record(7, 900, 700), 20, &timed, 6).len(), 1);
    assert!(one(ANNA, record(7, 700, 900), 20, &rows, 6).is_empty(), "higher is not better on a time");
    let unplayed = [board_row(KIND_FRIEND, ANNA, 900, 0), board_row(KIND_OWN, OWN_KEY, u32::MAX, 0)];
    assert!(one(ANNA, record(7, 700, 900), 20, &unplayed, 0).is_empty());
    let items = [item(ANNA, SenderType::USER, 20, record(7, 700, 900))];
    assert!(records(&items, &rows, 0, FLAG_GLOBAL).is_empty());
}

#[test]
fn the_players_own_record_is_not_a_rival() {
    let cache = EventCache::default();
    let rows = [board_row(KIND_FRIEND, OWN_KEY, 900, 0), board_row(KIND_OWN, OWN_KEY, 800, 10)];
    let items = [item(OWN_KEY, SenderType::USER, 20, record(7, 700, 900))];
    let (mut c, mut o) = (Collector::default(), Objects::default());
    let boards = |_: u32| Some((&rows[..], 0));
    feed::walk(&source(&items, &cache, OWN_KEY), &[7], FLAG_EXPLORE, &boards, &mut c, &mut o);
    assert!(c.is_empty());
}

fn entry(drop: u32) -> Entry {
    let mut e = Entry::new(EventId::new(drop + 1000).expect("an id"));
    e.drop = DropHandle { collection: drop, run_time: false, word: 0x77 };
    e
}

fn friend(id: u64) -> EntityId {
    EntityId::new(id).expect("an id")
}

#[test]
fn the_maxima_take_the_largest_of_each_column() {
    let mut a = entry(1);
    (a.pool, a.players) = (100, 5);
    a.friends.insert(friend(ANNA), 1);
    a.friends.insert(friend(BEN), 1);
    let mut b = entry(2);
    (b.pool, b.players) = (-5, 9);
    let row = Maxima::of(4_500, [&a, &b]);
    assert_eq!(row, Maxima { bank: 4_500, players: 9, friends: 2, pool: 100 });
    let mut c = entry(3);
    c.pool = -7;
    assert_eq!(Maxima::of(0, [&c]), Maxima::default(), "a negative pot never above 0");
}

#[test]
fn the_five_kinds_test_the_entry_against_the_maxima() {
    let row = Maxima { bank: 1_000, players: 8, friends: 4, pool: 400 };
    let mut e = entry(7);
    (e.pool, e.players, e.entry_fee, e.friends_competing) = (100, 2, 500, 2);
    e.friends.insert(friend(BEN), 1);
    e.friends.insert(friend(ANNA), 1);
    let got = |k: u32, e: &Entry| events::candidate(k, &row, e).map(|c| (c.score, c.mode, c.drop, c.extra));
    assert_eq!(got(kind::LARGEST_POT, &e), Some((0.25, 3, 7, Extra::Pot { pool: 100 })));
    assert_eq!(got(kind::MOST_USERS, &e), Some((0.25, 3, 7, Extra::Users { players: 2 })));
    assert_eq!(got(kind::AFFORDABLE, &e), None, "a fee");
    assert_eq!(got(kind::STANDING, &e), None, "not joined");
    let joined = Extra::Joined { author: ANNA, friends: 2 };
    assert_eq!(got(kind::FRIENDS_JOINED, &e), Some((0.5, 3, 7, joined)));
    for k in [0, 1, 2, 8, 9, 10, 11, 12, 13] {
        assert_eq!(got(k, &e), None, "kind {k}");
    }
    let dear = Entry { entry_fee: 1_000, ..e.clone() };
    assert!([3, 4, 7].iter().all(|&k| got(k, &dear).is_none()));
    let free = Entry { entry_fee: 0, ..e.clone() };
    assert_eq!(got(kind::AFFORDABLE, &free), Some((0.0, 3, 7, Extra::Fee { fee: 0 })));
    let mine = Entry { joined: true, ..free.clone() };
    assert!([3, 4, 5, 7].iter().all(|&k| got(k, &mine).is_none()));
    let standing = Extra::Standing { pool: 100, friends: 2, author: ANNA };
    assert_eq!(got(kind::STANDING, &mine), Some((0.5, 3, 7, standing)));
    let alone = Entry { friends_competing: 0, ..mine.clone() };
    let standing = Extra::Standing { pool: 100, friends: 0, author: 0 };
    assert_eq!(got(kind::STANDING, &alone), Some((0.0, 3, 7, standing)));
    let many = Entry { friends_competing: 9, ..mine.clone() };
    assert_eq!(got(kind::STANDING, &many).map(|c| c.0), Some(1.0));
    let empty = Maxima { friends: 0, ..row };
    assert_eq!(events::candidate(kind::STANDING, &empty, &mine), None);
    assert_eq!(events::candidate(kind::FRIENDS_JOINED, &empty, &e).map(|c| c.score), Some(0.0));
    let bare = Entry { pool: 0, players: 0, friends: Default::default(), ..e.clone() };
    assert!([3, 4, 7].iter().all(|&k| got(k, &bare).is_none()));
    let gone = Entry { drop: DropHandle::default(), ..free };
    assert!((3..=7).all(|k| got(k, &gone).is_none()));
}

#[test]
fn an_events_best_kind_goes_in_and_the_others_wait_for_the_sweep() {
    let mut e = entry(7);
    (e.pool, e.players, e.friends_competing) = (10, 2, 1);
    e.friends.insert(friend(ANNA), 1);
    let items = [item(ANNA, SenderType::USER, NOW, post(7, 3))];
    let cache = EventCache::default();
    let src = source(&items, &cache, ME);
    let lookup = |key: u32| (key == 7).then_some(&e);
    let (mut c, mut o) = (Collector::default(), Objects::default());
    events::global(&src, &[7, 8], 50, &lookup, &mut c, &mut o);
    assert_eq!(drops(&c, kind::FRIENDS_JOINED), [7]);
    assert!([3, 4, 5, 6].iter().all(|&k| c.bucket(k).is_empty()));
    assert_eq!(drops(&c, kind::POST), [7], "the feed's walk with the flags 2");
    assert_eq!(o.len(), 5);
    o.sweep();
    assert!(o.is_empty());
}

#[test]
fn the_best_keeps_the_lower_kind_on_a_tie() {
    let (mut c, mut o) = (Collector::default(), Objects::default());
    assert_eq!(c.best(), None);
    c.add(Candidate::new(kind::FRIENDS_JOINED, 0.0, 2), &mut o);
    c.add(Candidate::new(kind::LARGEST_POT, 1.0, 1), &mut o);
    assert_eq!(c.best().map(|b| b.kind), Some(kind::LARGEST_POT));
    c.add(Candidate::new(kind::STANDING, 0.0, 3), &mut o);
    assert_eq!(c.best().map(|b| b.kind), Some(kind::STANDING), "3.0");
}

#[test]
fn the_map_caps_at_400_and_destroys_what_the_collector_turns_away() {
    let mut o = Objects::default();
    let made: Vec<u32> = (0..MAP_CAP as u32).filter_map(|d| o.make(Candidate::new(0, 0.5, d))).map(|c| c.id).collect();
    assert_eq!((made.first(), made.last(), o.len()), (Some(&1), Some(&400), MAP_CAP));
    assert_eq!(o.make(Candidate::new(0, 0.5, 999)), None);
    o.destroy(5);
    assert_eq!(o.make(Candidate::new(0, 0.5, 999)).map(|c| c.id), Some(401));
    let (mut c, mut o) = (Collector::default(), Objects::default());
    for d in 0..10 {
        let x = o.make(Candidate::new(kind::FIRST_TRACKS, 0.5, d)).expect("below the cap");
        c.add(x, &mut o);
    }
    let low = o.make(Candidate::new(kind::FIRST_TRACKS, 0.25, 10)).expect("below the cap");
    c.add(low.clone(), &mut o);
    assert_eq!((o.get(low.id), o.len()), (None, 10));
    let high = o.make(Candidate::new(kind::FIRST_TRACKS, 0.75, 11)).expect("below the cap");
    c.add(high.clone(), &mut o);
    assert_eq!((o.get(high.id), o.get(10), o.len()), (Some(&high), None, 10));
}

#[test]
fn the_sweep_takes_the_uncounted_objects() {
    let mut o = Objects::default();
    let a = o.make(Candidate::new(kind::FAVORITE, 1.0, 1)).expect("made");
    let b = o.make(Candidate::new(kind::FAVORITE, 1.0, 2)).expect("made");
    o.hold(a.id);
    o.sweep();
    assert_eq!((o.get(a.id).is_some(), o.get(b.id).is_some()), (true, false));
    o.release(0);
    o.sweep();
    assert!(o.get(a.id).is_some(), "an id the map lacks lowers nothing");
    o.release(a.id);
    o.sweep();
    assert!(o.is_empty());
}

mod cards {
    use ssx_assets::career::{CareerDb, DropType, Event, Peak};
    use ssx_ridernet_proto::association::ListMember;

    use super::*;
    use crate::game::fe::FrontEnd;
    use crate::game::fe::recommend::{Entry as Card, fill};
    use crate::game::loc::{Language, Localization};
    use crate::game::values::UiValues;

    const STRINGS: [(&str, &str); 23] = [
        ("TXT_TEST_DROP", "Alpha"),
        ("TXT_EXPLORE_RIVAL_COLON_NAME", "Beat %1s"),
        ("TXT_RECOMMENDATION_LIVEEVENT_TITLE_LARGESTPOT", "Current Pot %1s"),
        ("TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_LARGESTPOT", "Race %1s to compete for your share %2d SSX Credits."),
        ("TXT_RECOMMENDATION_LIVEEVENT_TITLE_MOSTUSERS", "%1d Riders"),
        ("TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_MOSTUSERS", "Race %1s to compete against %2d other Riders."),
        ("TXT_RECOMMENDATION_LIVEEVENT_FREE", "Free Event"),
        ("TXT_RECOMMENDATION_LIVEEVENT_TITLE_AFFORDABLE", "Drop Cost %1s"),
        ("TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_AFFORDABLE", "Join event %1s for %2s"),
        ("TXT_RECOMMENDATION_LIVEEVENT_TITLE_UPGRADEYOURSTANDING", "Competing in Event"),
        (
            "TXT_RECOMMENDATION_LIVEEVENT_DESCRIPTION_UPGRADEYOURSTANDING",
            "Race %1s to increase your share %2d SSX Credits.",
        ),
        ("TXT_RECOMMENDATION_LIVEEVENT_YOUANDFREINDCOMPETING", "You and %1s competing"),
        ("TXT_RECOMMENDATION_LIVEEVENT_YOUANDFREINDSCOMPETING", "You and %1d Friends Competing"),
        ("TXT_RECOMMENDATION_FRIEND_TITLE_JOINED_LIVEEVENT", "%1s competing"),
        ("TXT_RECOMMENDATION_FRIENDS_TITLE_JOINED_LIVEEVENT", "%1d Friends Competing"),
        ("TXT_RECOMMENDATION_FRIEND_LIKETRACK", "%1s Favorite"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_LIKETRACK", "%1s added %2s as a Favorite %3s ago"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATSCORE", "%1s beat your Score by %2s points on %3s %4s ago"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_BEATTIME", "%1s beat your Time by %2s on %3s %4s ago"),
        ("TXT_RECOMMENDATION_FRIEND_DESCRIPTION_DESCENT", "%1s has descended %2s farther than you on %3s,  %4s ago"),
        ("TXT_MINUTES", "minutes"),
        ("TXT_SECOND", "second"),
        ("TXT_HOURS", "hours"),
    ];

    const PEAK: u32 = 0x60;
    const RANGE: u32 = 0x70;

    pub(super) fn front_end() -> (FrontEnd, UiValues, Localization) {
        let ev = |key, event_type| Event {
            peak_ref: PEAK,
            ..crate::game::liveevents::drops::record(key, 0x77, DropType::Custom, event_type, 0)
        };
        let titles = [0x10, 0x11, 0x12].map(|k| (k, "TXT_TEST_DROP".to_owned())).into();
        let peak = Peak {
            key: PEAK,
            name: String::new(),
            range: RANGE,
            title: String::new(),
            info: String::new(),
            image: String::new(),
            selectable: true,
            campaign_type: 0,
            unk_flag: false,
            unk_floats: [0.0; 3],
        };
        let career = CareerDb {
            events: vec![ev(0x10, 0), ev(0x11, 6), ev(0x12, 3)],
            event_titles: titles,
            peaks: vec![peak],
            ..Default::default()
        };
        let mut fe = FrontEnd::without_data(career);
        let anna = ListMember { entity: friend(ANNA), name: AccountName::from_username("anna").expect("a name") };
        fe.friends.lists.friends = Some(vec![anna].into());
        fe.friends.names.rebuild(&fe.friends.lists);
        let mut values = UiValues::new();
        values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 3);
        values.set_str(0x22B, "Me");
        let mut loc = Localization::empty(Language::English);
        for (key, text) in STRINGS {
            loc.add_port_string(key, text).expect("a string");
        }
        (fe, values, loc)
    }

    fn card(c: Candidate) -> Card {
        let (fe, values, mut loc) = front_end();
        fill(&fe, &values, &mut loc, NOW, &Candidate { id: 9, ..c })
    }

    fn online(k: u32, drop: u32, mode: i64, extra: Extra) -> Candidate {
        Candidate { mode, extra, ..Candidate::new(k, 0.5, drop) }
    }

    fn texts(c: &Card) -> (&str, &str, &str) {
        (c.title.as_str(), c.body.as_str(), c.drop_body.as_str())
    }

    fn who(c: &Card) -> (&str, u64, &str) {
        (c.picture.as_str(), c.friend, c.gamertag.as_str())
    }

    #[test]
    fn the_events_pot_riders_and_fee_cards() {
        let (_, _, mut l) = front_end();
        let c = card(online(kind::LARGEST_POT, 0x10, 3, Extra::Pot { pool: 500 }));
        let title = format!("Current Pot {}", l.currency(500, true));
        let body = "Race Alpha to compete for your share 500 SSX Credits.";
        assert_eq!(texts(&c), (title.as_str(), body, ""));
        assert_eq!((who(&c), c.id, c.title_icon.as_str()), (("", 0, ""), 9, super::super::title_icon(0)));
        let c = card(online(kind::LARGEST_POT, 0x10, 3, Extra::Pot { pool: 0x1_0000_0005 }));
        assert_eq!(c.body, "Race Alpha to compete for your share 5 SSX Credits.");
        let c = card(online(kind::MOST_USERS, 0x10, 3, Extra::Users { players: 3 }));
        assert_eq!(texts(&c), ("3 Riders", "Race Alpha to compete against 3 other Riders.", ""));
        let c = card(online(kind::AFFORDABLE, 0x10, 3, Extra::Fee { fee: 0 }));
        let body = format!("Join event Alpha for {}", l.currency32(0, true));
        assert_eq!(texts(&c), ("Free Event", body.as_str(), ""));
        let c = card(online(kind::AFFORDABLE, 0x10, 3, Extra::Fee { fee: 250 }));
        assert_eq!(c.title, format!("Drop Cost {}", l.currency32(250, true)));
    }

    #[test]
    fn the_standing_and_friends_cards() {
        let standing = |friends, author| Extra::Standing { pool: 100, friends, author };
        let c = card(online(kind::STANDING, 0x10, 3, standing(1, ANNA)));
        let body = "Race Alpha to increase your share 100 SSX Credits.";
        assert_eq!(texts(&c), ("You and anna competing", body, ""));
        assert_eq!(who(&c), ("", 0, ""));
        assert_eq!(card(online(kind::STANDING, 0x10, 3, standing(0, 0))).title, "Competing in Event");
        assert_eq!(card(online(kind::STANDING, 0x10, 3, standing(3, ANNA))).title, "You and 3 Friends Competing");
        let c = card(online(kind::FRIENDS_JOINED, 0x10, 3, Extra::Joined { author: ANNA, friends: 1 }));
        assert_eq!(texts(&c), ("anna competing", "", ""));
        assert_eq!(who(&c), ("img://gamerpic://3_anna_0.dds", ANNA, "anna"));
        let c = card(online(kind::FRIENDS_JOINED, 0x10, 3, Extra::Joined { author: ANNA, friends: 4 }));
        assert_eq!(c.title, "4 Friends Competing");
    }

    #[test]
    fn the_friends_record_card_counts_by_the_drops_value_kind() {
        let (_, _, mut l) = front_end();
        let rec = |value, own, time| Extra::Record { time, value, own, poster: ANNA };
        let c = card(online(kind::FRIEND_RECORD, 0x10, 0, rec(900, 800, NOW - 7_200)));
        let body = "anna beat your Score by 100 points on Alpha 2 hours ago";
        assert_eq!(texts(&c), ("Beat anna", body, body));
        assert_eq!(who(&c), ("img://gamerpic://3_anna_0.dds", ANNA, "anna"));
        let c = card(online(kind::FRIEND_RECORD, 0x11, 0, rec(700, 800, NOW + 5)));
        let shown = crate::game::leaderboard::value_text(&mut l, 0, 100, true);
        assert_eq!(c.body, format!("anna beat your Time by {shown} on Alpha 1 second ago"));
        let c = card(online(kind::FRIEND_RECORD, 0x12, 0, rec(2_500, 1_000, NOW - 120)));
        let shown = l.distance_long(1.5, 0);
        assert_eq!(c.body, format!("anna has descended {shown} farther than you on Alpha,  2 minutes ago"));
        let c = card(online(kind::FRIEND_RECORD, 0x99, 0, rec(2_500, 1_000, NOW - 120)));
        assert_eq!(texts(&c), ("Beat anna", "", ""));
    }

    #[test]
    fn the_favourite_and_post_cards() {
        let c = card(online(kind::FRIEND_FAVORITE, 0x10, 0, Extra::Favorite { time: NOW - 120, poster: ANNA }));
        let body = "anna added Alpha as a Favorite 2 minutes ago";
        assert_eq!(texts(&c), ("anna Favorite", body, body));
        assert_eq!((who(&c), c.id), (("img://gamerpic://3_anna_0.dds", ANNA, "anna"), 9));
        let extra = Extra::Post { title: "Title".into(), body: "Body".into(), time: NOW };
        let c = card(online(kind::POST, 0x10, 3, extra));
        assert_eq!(texts(&c), ("Title", "Body", "Body"));
        let own = crate::game::records::rows::own_key("Me");
        assert_eq!((who(&c), c.id), (("img://gamerpic://3_Me_0@local.dds", own, "Me"), 0));
    }
}

mod dispatch {
    use super::cards::front_end;
    use super::*;
    use crate::game::fe::recommend;
    use crate::game::fe::{FeEnv, FrontEnd};
    use crate::game::geocache::GeoCache;
    use crate::game::loc::Localization;
    use crate::game::ridernet::NoRiderNet;
    use crate::game::values::UiValues;

    fn cache() -> EventCache {
        let mut cache = EventCache::default();
        let mut e = entry(0x10);
        (e.pool, e.players) = (10, 2);
        cache.entries.push(e);
        cache.answered = true;
        cache
    }

    fn with_env(
        fe: &mut FrontEnd,
        values: &mut UiValues,
        loc: &mut Localization,
        cache: &mut EventCache,
        run: impl FnOnce(&mut FrontEnd, &mut FeEnv),
    ) {
        let (mut nav, mut rn) = (Vec::new(), NoRiderNet::default());
        let geocache = GeoCache::new(0);
        let mut env = FeEnv {
            values,
            loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut rn,
            live_events: (cache, NOW),
            geocache: &geocache,
        };
        run(fe, &mut env);
    }

    fn built(cache: &mut EventCache, current: u32, mode: i64, filter: u32) -> (Vec<(u32, u32)>, usize) {
        let (mut fe, mut values, mut loc) = front_end();
        fe.profile.add_credits(1_000, false);
        fe.current_drop = current;
        with_env(&mut fe, &mut values, &mut loc, cache, |fe, env| recommend::build(fe, env, 10, mode, filter));
        let list = fe.recommend.list.iter().map(|e| {
            let c = fe.recommend.objects.get(e.id).expect("a listed card's candidate");
            (c.kind, c.drop)
        });
        (list.collect(), fe.recommend.objects.len())
    }

    #[test]
    fn the_mode_and_the_filter_pick_the_sources() {
        assert_eq!(built(&mut cache(), 0, 0, 1), (Vec::new(), 0));
        assert_eq!(built(&mut cache(), 0, 3, 1), (vec![(kind::LARGEST_POT, 0x10)], 3));
        assert_eq!(built(&mut cache(), 0, 0, 0), (vec![(kind::LARGEST_POT, 0x10)], 3));
        assert_eq!(built(&mut cache(), 0, 7, 0).0, [(kind::LARGEST_POT, 0x10)]);
        assert_eq!(built(&mut cache(), 0x10, 3, 1), (Vec::new(), 3));
        assert_eq!(built(&mut EventCache::default(), 0, 3, 1), (Vec::new(), 0));
    }

    #[test]
    fn the_listed_candidate_lives_until_the_list_is_cleared() {
        let (mut fe, mut values, mut loc) = front_end();
        fe.profile.add_credits(1_000, false);
        let mut cache = cache();
        with_env(&mut fe, &mut values, &mut loc, &mut cache, |fe, env| {
            recommend::build(fe, env, 10, 3, 1);
            recommend::sweep(fe);
            recommend::highlight(fe, env, 0);
        });
        assert_eq!(fe.recommend.objects.len(), 1);
        let pot = format!("Current Pot {}", loc.currency(10, true));
        assert_eq!((values.str(0xCA), values.bool(0x1C3), fe.recommend.flow_drop), (pot.as_str(), false, 0x10));
        recommend::clear(&mut fe);
        recommend::sweep(&mut fe);
        assert!(fe.recommend.objects.is_empty() && fe.recommend.list.is_empty());
    }

    #[test]
    fn a_posts_card_leaves_its_candidate_counted() {
        let (mut fe, mut values, mut loc) = front_end();
        let extra = Extra::Post { title: "Title".into(), body: "Body".into(), time: NOW };
        let c = fe.recommend.objects.make(Candidate { extra, ..Candidate::new(kind::POST, 1.0, 0x10) });
        let c = c.expect("below the cap");
        fe.recommend.objects.hold(c.id);
        let card = recommend::fill(&fe, &values, &mut loc, NOW, &c);
        assert_eq!(card.id, 0);
        fe.recommend.list = vec![card];
        let mut cache = EventCache::default();
        with_env(&mut fe, &mut values, &mut loc, &mut cache, |fe, env| {
            recommend::highlight(fe, env, 0);
            recommend::accept(fe, env, 0);
        });
        assert_eq!((values.str(0xCA), fe.recommend.flow_drop), ("", 0));
        recommend::clear(&mut fe);
        recommend::sweep(&mut fe);
        assert_eq!(fe.recommend.objects.get(c.id), Some(&c));
    }
}
