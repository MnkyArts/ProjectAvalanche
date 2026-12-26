use ssx_assets::career::profile::{ExploreScore, Profile};
use ssx_assets::career::{CareerDb, DropType, Peak, Range};
use ssx_formats::csvdb::GhostRow;
use ssx_ridernet_proto::activityfeed::PostId;
use ssx_ridernet_proto::association::{FriendLists, ListMember};
use ssx_ridernet_proto::liveevents::{EventId, ScoreId};
use ssx_ridernet_proto::wall::LiveEventFinished;
use ssx_ridernet_proto::{AccountName, DropKey, EntityId};

use super::*;
use crate::game::activity::wall::SenderType;
use crate::game::liveevents::cache::Entry as CacheEntry;
use crate::game::loc::Language;

const ME: u64 = 100;
const ALICE: u64 = 200;
const BOB: u64 = 300;
const STRANGER: u64 = 400;
const EXP: u32 = 0x51;
const RACE: u32 = 0x52;
const CUSTOM: u32 = 0x53;
const NOW: u32 = 1_000;

fn member(v: u64, name: &str) -> ListMember {
    ListMember {
        entity: EntityId::new(v).expect("an id"),
        name: AccountName::try_from(name.to_owned()).expect("a name"),
    }
}

fn career() -> CareerDb {
    let mut c = CareerDb::default();
    for (key, ge_drop, event_type, drop_type, title) in [
        (EXP, 7, 2, DropType::Explore, "TXT_DROP_A"),
        (RACE, 8, 6, DropType::Explore, "TXT_DROP_R"),
        (CUSTOM, 9, 2, DropType::Custom, "TXT_DROP_C"),
    ] {
        let mut e = crate::game::activity::tests::event(key, ge_drop, event_type, 0);
        e.drop_type = drop_type;
        e.peak_ref = 0x60;
        c.events.push(e);
        c.event_titles.insert(key, title.into());
    }
    c.peaks.push(Peak {
        key: 0x60,
        name: String::new(),
        range: 0x70,
        title: "TXT_PEAK".into(),
        info: String::new(),
        image: String::new(),
        selectable: true,
        campaign_type: 0,
        unk_flag: false,
        unk_floats: [0.0; 3],
    });
    c.ranges.push(Range {
        key: 0x70,
        name: String::new(),
        title: "TXT_RANGE".into(),
        movie: String::new(),
        unk_index: 0,
        selectable: true,
    });
    for (k, ms) in [45_000, 52_000, 58_000].into_iter().enumerate() {
        c.ghosts.push(GhostRow {
            ui_drop: RACE,
            starting_idx: k as i32,
            ghost_id: k as i32,
            score: ms,
            tuned_score: u32::MAX,
            character: 0,
            catchup: 0,
            splits: [0; 9],
        });
    }
    c
}

struct World {
    wall: Wall,
    friends: Friends,
    profile: Profile,
    career: CareerDb,
    values: UiValues,
    events: EventCache,
    loc: Localization,
}

impl World {
    fn new() -> Self {
        Self::with_time_ago("%1s ago")
    }

    fn with_time_ago(time_ago: &str) -> Self {
        let mut friends = Friends::default();
        friends
            .lists
            .file(FriendLists { friends: vec![member(ALICE, "alice"), member(BOB, "bob")], pending: Vec::new() });
        friends.names.rebuild(&friends.lists);
        let mut values = UiValues::new();
        values.set_int(USER_CONTROLLER_ID, 3);
        values.set_str(USER_GAMERTAG, "me");
        values.set_str(USER_GAMERPIC, "img://me.dds");
        let mut loc = Localization::empty(Language::English);
        for (key, text) in [
            ("TXT_TIME_AGO", time_ago),
            ("TXT_SECOND", "second"),
            ("TXT_SECONDS", "seconds"),
            ("TXT_MINUTE", "minute"),
            ("TXT_MINUTES", "minutes"),
            ("TXT_WALL_EXPLORE_FRIEND_LIKEIT", "%1s likes %2s"),
            ("TXT_WALL_EXPLORE_FRIEND_PLACE_GEOTAG", "%1s tagged %2s"),
            ("TXT_WALL_EXPLORE_FRIEND_NEW_RECORD", "%1s: %2s %3s on %4s"),
            ("TXT_WALL_EXPLORE_FRIEND_BEAT_YOUR_SCORE", "%1s beat your %2s on %3s"),
            ("TXT_WALL_GLOBALEVENT_PLAYER_RESULTS", "%1s|%2s|%3s"),
            ("TXT_GEOTAG_COLLECTED_MULTIPLE", "collected"),
            ("TXT_DROP_A", "Drop A"),
            ("TXT_DROP_R", "Drop R"),
            ("TXT_DROP_C", "Drop C"),
            ("TXT_PEAK", "Peak"),
            ("TXT_RANGE", "Alps"),
        ] {
            loc.add_port_string(key, text).expect("a test string");
        }
        World {
            wall: Wall::default(),
            friends,
            profile: Profile::new(),
            career: career(),
            values,
            events: EventCache::default(),
            loc,
        }
    }

    fn post(&mut self, list: List, sender: u64, time: u32, payload: Payload) {
        let post = PostId::new(1).expect("an id");
        self.wall.insert(list, Item { post, sender, sender_type: SenderType::USER, time, flag: 0, payload });
    }

    fn best(&mut self, drop: u32, score: u32, modified: u32) {
        let row = ExploreScore { score, score_modified: modified, ..ExploreScore::default() };
        self.profile.explore_scores.insert(drop, row);
    }

    fn fill(&mut self, mode: i64) -> Vec<Entry> {
        let drops = crate::game::drop_db::DropDb::of(&self.career);
        let s = Sources {
            wall: &self.wall,
            friends: &self.friends,
            profile: &self.profile,
            career: &self.career,
            drops: &drops,
            values: &self.values,
            own: ME,
            now: NOW,
            events: &self.events,
        };
        fill(mode, &s, &mut self.loc)
    }
}

fn text(body: &str) -> Payload {
    Payload::Text { body: body.into() }
}

fn record(drop: u32, board_value: u32, value: u32) -> Payload {
    Payload::ExploreRecord { drop: DropKey(drop), board_value, value }
}

fn collected(text: &str, collector: &str) -> Payload {
    Payload::GeotagCollected { text: text.into(), collector: collector.into() }
}

fn finished(drop: u32, earned: u32, bracket: u32) -> Payload {
    Payload::LiveEventFinished(LiveEventFinished {
        drop: DropKey(drop),
        event: EventId::new(7).expect("an event"),
        score: ScoreId::Views,
        earned,
        bracket,
    })
}

fn kinds(entries: &[Entry]) -> Vec<(i32, u64, u32)> {
    entries.iter().map(|e| (e.kind, e.key, e.time)).collect()
}

#[test]
fn mode_0_lists_the_friends_posts_of_its_kinds_newest_first() {
    let mut w = World::new();
    w.best(EXP, 40, 10);
    w.post(List::Feed, ALICE, 900, text("hello"));
    w.post(List::Feed, ALICE, 800, Payload::LikeIt { drop: DropKey(EXP), mode: 0 });
    w.post(List::Feed, ALICE, 700, Payload::GeotagPlaced { drop: DropKey(EXP) });
    w.post(List::Feed, ALICE, 600, record(EXP, 5, 50));
    w.post(List::Feed, ME, 500, record(EXP, 0, 40));
    w.post(List::Feed, ME, 450, text("mine"));
    w.post(List::Feed, ALICE, 400, finished(EXP, 10, 1));
    let unk = Payload::Unk03FF { drop: DropKey(EXP), mode: 0, title: String::new(), body: String::new() };
    w.post(List::Feed, ALICE, 350, unk);
    w.post(List::Feed, ALICE, 300, Payload::LikeIt { drop: DropKey(CUSTOM), mode: 3 });
    w.post(List::Geotags, ALICE, 850, collected("found it", "alice2"));
    w.post(List::Geotags, STRANGER, 650, collected("tag", "carl"));
    let e = w.fill(0);
    assert_eq!(
        kinds(&e),
        [
            (1, ALICE, 900),
            (0x11, ALICE, 850),
            (3, ALICE, 800),
            (0xF, ALICE, 700),
            (0x11, STRANGER, 650),
            (8, ALICE, 600),
            (8, ME, 500)
        ]
    );
    let alice = "img://gamerpic://3_alice_1.dds";
    assert_eq!((e[0].icon.as_str(), e[0].name.as_str(), e[0].body.as_str()), (alice, "alice", "hello"));
    assert_eq!((e[0].time_ago.as_str(), e[0].title.as_str()), ("1 minute ago", "alice"));
    assert_eq!((e[0].drop, e[0].drop_type), (TEXT_DROP, -1));
    assert_eq!((e[1].icon.as_str(), e[1].name.as_str(), e[1].body.as_str()), (alice, "alice", "found it"));
    assert_eq!((e[1].title.as_str(), e[1].drop, e[1].drop_type), ("collected", TEXT_DROP, -1));
    assert_eq!((e[2].body.as_str(), e[2].drop, e[2].drop_type), ("alice likes Drop A", EXP, 0));
    assert_eq!(e[2].title, "Alps: Peak");
    assert_eq!((e[3].body.as_str(), e[3].drop, e[3].drop_type), ("alice tagged Drop A", EXP, 0));
    assert_eq!((e[4].icon.as_str(), e[4].name.as_str()), (GEOTAG_ICON, "carl"));
    assert_eq!(e[5].body, "alice beat your TXT_SCORE on Drop A");
    assert_eq!((e[6].icon.as_str(), e[6].name.as_str()), ("img://me.dds", "me"));
    assert_eq!(e[6].body, "me: TXT_NEW TXT_SCORE on Drop A");
    assert!(e.iter().all(|e| !e.finished && e.earned == 0 && e.competing == 0));
}

#[test]
fn an_unknown_sender_ends_the_first_list_and_a_hidden_one_is_passed() {
    let mut w = World::new();
    w.friends.hidden.insert(BOB);
    w.post(List::Feed, ALICE, 900, text("a"));
    w.post(List::Feed, BOB, 850, text("hidden"));
    w.post(List::Feed, STRANGER, 800, text("s"));
    w.post(List::Feed, ALICE, 700, text("after"));
    w.post(List::Geotags, ALICE, 100, collected("g", "x"));
    w.post(List::Geotags, BOB, 90, collected("hidden", "y"));
    let e = w.fill(0);
    assert_eq!(kinds(&e), [(1, ALICE, 900), (0x11, ALICE, 100)]);
    w.friends.hidden.insert(STRANGER);
    assert_eq!(kinds(&w.fill(0)), [(1, ALICE, 900), (1, ALICE, 700), (0x11, ALICE, 100)]);
}

#[test]
fn an_own_collected_geotag_shows_the_own_name_and_picture() {
    let mut w = World::new();
    w.post(List::Geotags, ME, 900, collected("mine", "someone"));
    w.post(List::Geotags, STRANGER, 800, collected("theirs", "carl"));
    w.post(List::Geotags, ALICE, 700, collected("hers", "x"));
    let e = w.fill(0);
    assert_eq!(kinds(&e), [(0x11, ME, 900), (0x11, STRANGER, 800), (0x11, ALICE, 700)]);
    let authors: Vec<(&str, &str)> = e.iter().map(|e| (e.icon.as_str(), e.name.as_str())).collect();
    assert_eq!(authors, [("img://me.dds", "me"), (GEOTAG_ICON, "carl"), ("img://gamerpic://3_alice_1.dds", "alice")]);
    assert_eq!((e[0].body.as_str(), e[0].account, e[0].drop), ("mine", ME, TEXT_DROP));
}

#[test]
fn mode_0_lists_at_most_the_two_lists_items() {
    let mut w = World::new();
    for t in 0..120 {
        w.post(List::Feed, ALICE, t, text("t"));
        w.post(List::Geotags, ALICE, t, collected("g", "x"));
    }
    let e = w.fill(0);
    assert_eq!(e.len(), 198);
    assert!(e.windows(2).all(|p| p[0].time >= p[1].time));
}

#[test]
fn explore_records_beat_the_player_earn_medals_and_are_listed_once() {
    let mut w = World::new();
    w.best(RACE, 60_000, 100);
    w.post(List::Feed, ALICE, 500, record(RACE, 70_000, 55_000));
    w.post(List::Feed, ALICE, 400, record(RACE, 58_000, 59_000));
    w.post(List::Feed, BOB, 300, record(RACE, 0, 50_000));
    w.post(List::Feed, BOB, 200, record(RACE, 0, 51_000));
    w.post(List::Feed, ME, 150, record(RACE, 0, 61_000));
    w.post(List::Feed, ME, 140, record(RACE, 0, 60_000));
    let e = w.fill(0);
    assert_eq!(kinds(&e), [(8, ALICE, 500), (8, BOB, 300), (8, ME, 140)]);
    assert_eq!(e[0].body, "alice beat your TXT_TIME on Drop R");
    assert_eq!(e[1].body, "bob: TXT_SILVER_MEDAL TXT_TIME on Drop R");
    assert_eq!(e[2].body, "me: TXT_NEW TXT_TIME on Drop R");
    w.best(RACE, 60_000, 600);
    assert_eq!(w.fill(0)[0].body, "alice: TXT_BRONZE_MEDAL TXT_TIME on Drop R");
}

#[test]
fn mode_3_lists_the_own_results_of_its_drops() {
    let mut w = World::new();
    w.post(List::Feed, ME, 900, finished(CUSTOM, 1_500, 2));
    w.post(List::Feed, ME, 800, finished(EXP, 10, 1));
    w.post(List::Feed, ALICE, 700, finished(CUSTOM, 20, 1));
    w.post(List::Feed, ME, 600, text("mine"));
    w.post(List::Feed, ME, 550, finished(CUSTOM, 30, 4));
    w.post(List::Geotags, ME, 950, collected("g", "x"));
    let e = w.fill(3);
    assert_eq!(kinds(&e), [(0xB, ME, 900), (0xB, ME, 550)]);
    let earned = w.loc.currency32(1_500, true);
    assert_eq!(e[0].body, format!("TXT_BRACKETNAME_2|{earned}|Drop C"));
    assert_eq!((e[0].icon.as_str(), e[0].name.as_str(), e[0].title.as_str()), ("img://me.dds", "", "Alps: Peak"));
    assert_eq!((e[0].drop, e[0].drop_type), (CUSTOM, -1));
    assert_eq!((e[0].earned, e[0].score_kind, e[0].bracket, e[0].finished), (1_500, 1, 2, true));
}

#[test]
fn mode_3_lists_the_global_events_only_for_the_caches_generated_drops() {
    let mut w = World::new();
    w.loc.add_port_string("TXT_WALL_GLOBALEVENT_YOU_ARE_COMPETING", "in %1s").expect("a test string");
    w.post(List::Feed, ME, 900, finished(CUSTOM, 1, 0));
    let mut c = CacheEntry::new(EventId::new(5).expect("an event"));
    c.joined = true;
    c.drop = crate::game::liveevents::drops::DropHandle { collection: CUSTOM, run_time: false, word: 9 };
    w.events.entries.push(c);
    assert_eq!(kinds(&w.fill(3)), [(0xB, ME, 900)], "the query not answered");
    w.events.answered = true;
    let e = w.fill(3);
    assert_eq!(kinds(&e), [(-1, ME, NOW), (0xB, ME, 900)]);
    assert_eq!((e[0].body.as_str(), e[0].drop, e[0].drop_type), ("in Drop C", CUSTOM, 3));
    w.events.entries[0].drop.collection = EXP;
    assert_eq!(kinds(&w.fill(3)), [(0xB, ME, 900)], "the entry's generated drop is not of the query");
    w.events.entries[0].drop.collection = CUSTOM;
    if let Some(p) = w.career.peaks.iter_mut().find(|p| p.key == 0x60) {
        p.range = 0;
    }
    assert_eq!(kinds(&w.fill(3)), [(0xB, ME, 900)], "the custom drop without a record");
    w.career.peaks[0].range = 0x70;
    w.career.events.retain(|e| e.drop_type != DropType::Custom);
    assert_eq!(w.fill(3), Vec::new(), "no custom drop (and so no result of one)");
    assert_eq!(w.fill(0), Vec::new());
}

#[test]
fn mode_3_lists_a_join_by_the_entrys_generated_drop() {
    use crate::game::liveevents::drops::DropHandle;
    let mut w = World::new();
    for (key, text) in [
        ("TXT_WALL_GLOBALEVENT_FRIEND_CREATED_CUSTOMEVENT", "%1s made %2s"),
        ("TXT_WALL_GLOBALEVENT_FRIEND_JOINED_EVENT", "%1s joined %2s"),
        ("TXT_WALL_GLOBALEVENT_FRIEND_JOINED_CUSTOMEVENT", "%1s joined custom %2s"),
    ] {
        w.loc.add_port_string(key, text).expect("a test string");
    }
    const GENERATED: u32 = 0xBBDB_ABA1;
    let mut g = crate::game::activity::tests::event(GENERATED, 9, 2, 0);
    (g.drop_type, g.peak_ref) = (DropType::Custom, 0x60);
    w.career.runtime_events.push(g);
    w.career.drops.push(ssx_assets::career::data::Drop {
        key: 9,
        track: String::new(),
        track_key: 0,
        peak: String::new(),
        title: "TXT_DROP_C".into(),
        selectable: true,
        difficulty: 0,
    });
    let ev = EventId::new(5).expect("an event");
    let join = |sprt| Payload::LiveEventJoined { event: ev, unk_sprt: sprt };
    w.post(List::Feed, ALICE, 900, join(0));
    assert_eq!(w.fill(3), Vec::new(), "no cache entry (0x8245C228)");
    w.events.entries.push(CacheEntry::new(ev));
    assert_eq!(w.fill(3), Vec::new(), "+0x200 not valid (0x8245C258)");
    w.events.entries[0].drop = DropHandle { collection: GENERATED, run_time: true, word: 9 };
    w.events.entries[0].public = false;
    let e = w.fill(3);
    assert_eq!(kinds(&e), [(9, ALICE, 900)]);
    assert_eq!(
        (e[0].body.as_str(), e[0].title.as_str(), e[0].drop, e[0].drop_type),
        ("alice made Drop C", "Alps: Peak", GENERATED, 3)
    );
    assert_eq!((e[0].icon.as_str(), e[0].name.as_str()), ("img://gamerpic://3_alice_1.dds", "alice"));
    w.wall = Wall::default();
    w.post(List::Feed, ALICE, 900, join(2));
    assert_eq!(w.fill(3)[0].body, "alice joined custom Drop C", "SPRT set, +0x266 clear");
    w.events.entries[0].public = true;
    assert_eq!(w.fill(3)[0].body, "alice joined Drop C", "+0x266 set");
    assert_eq!(w.fill(0), Vec::new(), "mode 0's masks leave kind 9 out");
    if let Some(g) = w.career.runtime_events.first_mut() {
        g.drop_type = DropType::Explore;
    }
    assert_eq!(w.fill(3), Vec::new(), "not of the mode (0x82451460)");
}

#[test]
fn other_modes_list_nothing() {
    let mut w = World::new();
    w.post(List::Feed, ALICE, 900, text("a"));
    for mode in [-1, 1, 2, 4] {
        assert_eq!(w.fill(mode), Vec::new(), "mode {mode}");
    }
}

#[test]
fn the_texts_keep_their_slots_capacity() {
    let mut w = World::with_time_ago(&format!("{}%1s", "t".repeat(70)));
    w.post(List::Feed, ALICE, NOW + 5, text(&"b".repeat(95)));
    let e = w.fill(0);
    assert_eq!(e[0].body.len(), BODY_MAX);
    assert_eq!(e[0].time_ago, "t".repeat(TIME_AGO_MAX));
    let mut w = World::new();
    w.post(List::Feed, ALICE, NOW + 5, text("b"));
    assert_eq!(w.fill(0)[0].time_ago, "1 second ago");
}

#[test]
fn the_score_kind_moves_with_its_entry() {
    let mut w = World::new();
    for (time, score, bracket) in [(500, ScoreId::Time, 3), (900, ScoreId::Descended, 1), (700, ScoreId::Views, 2)] {
        let event = EventId::new(7).expect("an event");
        let f = LiveEventFinished { drop: DropKey(CUSTOM), event, score, earned: 1, bracket };
        w.post(List::Feed, ME, time, Payload::LiveEventFinished(f));
    }
    let e = w.fill(3);
    let got: Vec<(u32, u32, u32)> = e.iter().map(|e| (e.time, e.score_kind, e.bracket)).collect();
    assert_eq!(got, [(900, 2, 1), (700, 1, 2), (500, 0, 3)]);
}

mod global;
