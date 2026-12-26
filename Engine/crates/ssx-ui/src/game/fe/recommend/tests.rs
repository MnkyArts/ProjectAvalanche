use std::collections::VecDeque;

use ssx_assets::career::random::{GameRandom, Mt19937};

use super::engine::{self, BUCKET_LEN, CAPS, Candidate, Collector, DropRow, Likes, Objects, PeakDrop, Rival, kind};
use super::feed::Feed;
use crate::game::fe::menus::postrace::next_index;
use crate::game::liveevents::cache::EventCache;
use crate::game::records::rows::{KIND_FRIEND, KIND_OWN, Row};

#[derive(Default)]
struct Script {
    answers: VecDeque<u32>,
    asked: Vec<u32>,
}

impl Script {
    fn new(answers: &[u32]) -> Self {
        Self { answers: answers.iter().copied().collect(), asked: Vec::new() }
    }
}

impl GameRandom for Script {
    fn next_u32(&mut self) -> u32 {
        0
    }
    fn below(&mut self, n: u32) -> u32 {
        self.asked.push(n);
        self.answers.pop_front().unwrap_or(0).min(n.saturating_sub(1))
    }
}

fn first(drop: u32, score: f32) -> Candidate {
    Candidate::new(kind::FIRST_TRACKS, score, drop)
}

fn open(key: u32, cost: u32, required: &[i64]) -> PeakDrop {
    PeakDrop { key, cost, event_type: 0, required: required.to_vec(), open: true, rows: Vec::new() }
}

fn row(kind: u32, entity: u64, value: u32) -> Row {
    Row { entity, value, ..Row::new(kind) }
}

fn every(_: u32) -> bool {
    true
}

fn offline(events: &EventCache) -> Feed<'_> {
    Feed { items: &[], users: &[], own: 0, own_key: 0, now: 0, events, valid: &every }
}

#[test]
fn weights_and_priorities_are_the_tables() {
    let w: Vec<f64> = (0..14).map(engine::weight).collect();
    assert_eq!(w, [0.0, 1.0, 2.0, 1.0, 1.0, 0.0, 3.0, 2.0, 3.0, 1.0, 4.0, 1.0, 1.0, 0.0]);
    assert_eq!(engine::priority(&first(1, 0.25)), 0.25);
    let fav = Candidate::new(kind::FAVORITE, 1.0, 1);
    assert_eq!(engine::priority(&fav), 2.0);
    assert_eq!(CAPS.iter().sum::<usize>(), 39);
}

#[test]
fn a_bucket_keeps_its_best_ten_in_order_ties_first_come() {
    let (mut c, mut o) = (Collector::default(), Objects::default());
    for d in 0..12u32 {
        c.add(first(d, if d % 2 == 0 { 0.5 } else { 0.25 }), &mut o);
    }
    let b = c.bucket(kind::FIRST_TRACKS);
    assert_eq!(b.len(), BUCKET_LEN);
    let drops: Vec<u32> = b.iter().map(|x| x.drop).collect();
    assert_eq!(drops, [0, 2, 4, 6, 8, 10, 1, 3, 5, 7]);
    c.add(first(99, 0.25), &mut o);
    assert!(!c.bucket(kind::FIRST_TRACKS).iter().any(|x| x.drop == 99));
    c.add(first(98, 0.75), &mut o);
    let b = c.bucket(kind::FIRST_TRACKS);
    assert_eq!((b[0].drop, b.len(), b[9].drop), (98, BUCKET_LEN, 5));
}

#[test]
fn a_kind_out_of_the_table_is_not_collected() {
    let (mut c, mut o) = (Collector::default(), Objects::default());
    c.add(Candidate { kind: 13, ..first(1, 1.0) }, &mut o);
    assert!(c.draw(10, &mut Script::default()).is_empty());
}

#[test]
fn the_draw_pools_the_capped_heads_and_sorts_by_priority() {
    let (mut c, mut o) = (Collector::default(), Objects::default());
    for d in 0..5u32 {
        c.add(first(d, 1.0 - d as f32 * 0.1), &mut o);
    }
    c.add(Candidate::new(kind::FAVORITE, 1.0, 50), &mut o);
    c.add(Candidate::new(kind::FAVORITE, 1.0, 51), &mut o);
    c.add(Candidate { gear: 2, ..Candidate::new(kind::GEAR, 0.5, 60) }, &mut o);
    c.add(Candidate { gear: 2, ..Candidate::new(kind::GEAR, 0.5, 61) }, &mut o);
    let mut rng = Script::new(&[5, 0, 3, 0, 0, 0]);
    let out = c.draw(10, &mut rng);
    assert_eq!(rng.asked, [6, 5, 4, 3, 2, 1]);
    let drops: Vec<u32> = out.iter().map(|x| x.drop).collect();
    assert_eq!(drops, [51, 50, 60, 0, 1, 2]);
    let mut rng = Script::new(&[5, 0]);
    let drops: Vec<u32> = c.draw(2, &mut rng).iter().map(|x| x.drop).collect();
    assert_eq!((rng.asked.as_slice(), drops.as_slice()), ([6, 5].as_slice(), [60, 0].as_slice()));
}

#[test]
fn first_tracks_scores_by_price_against_the_peaks_highest() {
    assert_eq!(engine::first_tracks_score(10_000, 10_000), (1.0f64 / 10_000.0) as f32);
    assert_eq!(engine::first_tracks_score(10_000, 5_000), (5_001.0f64 / 10_000.0) as f32);
    assert_eq!(engine::first_tracks_score(10_000, 0), 1.0);
    assert_eq!(engine::first_tracks_score(0, 0), 1.0);
    assert_eq!(engine::first_tracks_score(33_554_433, 3), 1.0);
}

fn counted(drops: VecDeque<u32>, counts: [u32; 7]) -> Likes {
    let gear = (0..7).filter(|&t| counts[t] > 0).map(|t| (engine::gear_key(t).expect("a type"), counts[t])).collect();
    Likes { drops, gear }
}

#[test]
fn the_gear_keys_are_the_names_handles() {
    assert_eq!(engine::gear_key(0), Some(crate::game::records::numbers::fnv1(b"TXT_REQUIREDEQUIPMENT_WINGSUIT")));
    assert_eq!(engine::gear_key(7), None);
}

#[test]
fn a_like_rings_five_drops_and_counts_the_gear_below_seven() {
    let mut l = Likes::default();
    for d in 1..=6u32 {
        l.like(d, &[0, 7]);
    }
    l.like(4, &[3, -1]);
    assert_eq!(l.drops, [2, 3, 4, 5, 6]);
    assert_eq!((0..7).map(|t| l.count(t)).collect::<Vec<_>>(), [6, 0, 0, 1, 0, 0, 0]);
    assert_eq!(l.gear.len(), 2, "only the types liked have a node");
}

#[test]
fn the_liked_gear_is_drawn_by_its_running_sum() {
    let l = counted(VecDeque::new(), [0, 2, 0, 3, 0, 0, 1]);
    let pick = |r: u32| l.pick_gear(&mut Script::new(&[r]));
    assert_eq!([pick(0), pick(2), pick(3), pick(5)], [Some(1), Some(1), Some(3), Some(3)]);
    let mut none = Script::default();
    assert_eq!(Likes::default().pick_gear(&mut none), None);
    assert!(none.asked.is_empty());
}

#[test]
fn the_gear_counts_are_32_bit_words() {
    let mut l = counted(VecDeque::new(), [0, 0, 0, 0, 0, 0, 0]);
    l.gear.insert(engine::gear_key(2).expect("a type"), u32::MAX);
    l.like(9, &[2]);
    assert_eq!(l.count(2), 0, "the +1 wraps");
    let wrapped = counted(VecDeque::new(), [0x8000_0000, 0x8000_0000, 0, 0, 0, 0, 0]);
    let mut none = Script::default();
    assert_eq!(wrapped.pick_gear(&mut none), None);
    assert!(none.asked.is_empty());
    let signed = counted(VecDeque::new(), [0x8000_0001, 3, 0, 0, 0, 0, 0]);
    let mut s = Script::new(&[0]);
    assert_eq!(signed.pick_gear(&mut s), Some(1));
    assert_eq!(s.asked, [0x8000_0004]);
}

#[test]
fn a_peak_gives_its_favourite_or_gear_drops_then_its_unplayed_ones() {
    let mut drops = vec![open(1, 0, &[0]), open(2, 10_000, &[1]), open(3, 20_000, &[1, 7]), open(4, 5_000, &[1])];
    drops[0].rows = vec![row(KIND_OWN, 5, 500)];
    drops.push(PeakDrop { open: false, ..open(5, 40_000, &[1]) });
    let likes = counted(VecDeque::new(), [0, 1, 0, 0, 0, 0, 0]);
    let (mut c, mut o, cache) = (Collector::default(), Objects::default(), EventCache::default());
    engine::peak(&drops, &offline(&cache), &likes, &mut c, &mut o, &mut Script::default());
    let gear: Vec<u32> = c.bucket(kind::GEAR).iter().map(|x| x.drop).collect();
    assert_eq!(gear, [2, 3, 4]);
    let ft: Vec<(u32, f32)> = c.bucket(kind::FIRST_TRACKS).iter().map(|x| (x.drop, x.score)).collect();
    let s = |cost: u32| engine::first_tracks_score(40_000, cost);
    assert_eq!(ft, [(4, s(5_000)), (2, s(10_000)), (3, s(20_000))]);
    let likes = counted(VecDeque::from([3]), [0, 1, 0, 0, 0, 0, 0]);
    let (mut c, mut o, cache) = (Collector::default(), Objects::default(), EventCache::default());
    engine::peak(&drops, &offline(&cache), &likes, &mut c, &mut o, &mut Script::default());
    let gear: Vec<u32> = c.bucket(kind::GEAR).iter().map(|x| x.drop).collect();
    let fav: Vec<u32> = c.bucket(kind::FAVORITE).iter().map(|x| x.drop).collect();
    assert_eq!((gear.as_slice(), fav.as_slice()), ([2].as_slice(), [3].as_slice()));
}

fn suggestions(peaks: &[Vec<PeakDrop>], current: u32, rng: &mut impl GameRandom) -> (Vec<Candidate>, Objects) {
    let (mut c, mut o, cache) = (Collector::default(), Objects::default(), EventCache::default());
    engine::explore(peaks.iter().map(Vec::as_slice), &offline(&cache), &Likes::default(), &mut c, &mut o, rng);
    let out = engine::listed(&c, &mut o, 10, current, rng);
    (out, o)
}

#[test]
fn the_ridden_drop_takes_a_draw_but_is_left_out() {
    let peaks = [vec![open(1, 0, &[]), open(2, 0, &[]), open(3, 0, &[])]];
    let mut rng = Script::default();
    let (out, mut o) = suggestions(&peaks, 1, &mut rng);
    assert_eq!(rng.asked, [3, 2, 1]);
    assert_eq!(out.iter().map(|x| x.drop).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(o.len(), 3);
    o.sweep();
    assert_eq!(o.len(), 2);
    assert!(out.iter().all(|c| o.get(c.id) == Some(c)));
    let peaks: Vec<Vec<PeakDrop>> =
        (0..4u32).map(|p| (0..5).map(|d| open(p * 10 + d, d * 5_000, &[])).collect()).collect();
    let run = |seed| suggestions(&peaks, 999, &mut Mt19937::seeded(seed)).0;
    let (a, b) = (run(7), run(7));
    assert_eq!(a, b);
    assert_eq!(a.len(), 3);
}

#[test]
fn x_steps_through_the_list_and_wraps() {
    assert_eq!([next_index(0, 3), next_index(1, 3), next_index(2, 3)], [1, 2, 0]);
    assert_eq!([next_index(0, 1), next_index(0, 0)], [0, 0]);
    assert_eq!([next_index(8, 12), next_index(9, 12)], [9, 0]);
}

const ANNA: u64 = 11;
const BEN: u64 = 12;

fn boarded(key: u32, event_type: i64, rows: Vec<Row>) -> PeakDrop {
    PeakDrop { event_type, rows, ..open(key, 0, &[]) }
}

#[test]
fn the_drops_record_takes_the_row_before_the_players_or_the_last() {
    let d = boarded(7, 2, vec![row(KIND_FRIEND, ANNA, 900), row(KIND_OWN, 1, 800), row(KIND_FRIEND, BEN, 700)]);
    let r = DropRow::of(&d);
    let want = DropRow { key: 7, own: 800, rival: 900, own_at: 1, rival_at: 0, rival_entity: ANNA, event_type: 2 };
    assert_eq!(r, want);
    let d = boarded(7, 2, vec![row(KIND_FRIEND, ANNA, 900), row(KIND_FRIEND, BEN, 700)]);
    let want = DropRow { own: u32::MAX, rival: 700, own_at: -1, rival_at: 1, rival_entity: BEN, ..want };
    assert_eq!(DropRow::of(&d), want);
    let d = boarded(7, 2, vec![row(KIND_OWN, 1, 950), row(KIND_FRIEND, ANNA, 900)]);
    let r = DropRow::of(&d);
    assert_eq!((r.own, r.own_at, r.rival, r.rival_at, r.rival_entity), (950, 0, u32::MAX, -1, 0));
    let r = DropRow::of(&boarded(7, 2, Vec::new()));
    assert_eq!((r.own, r.rival, r.own_at, r.event_type), (u32::MAX, u32::MAX, -1, 9));
}

#[test]
fn the_friend_to_beat_scores_the_distance_to_the_players_value() {
    let base = DropRow { key: 7, own: 800, rival: 900, own_at: 1, rival_at: 0, rival_entity: ANNA, event_type: 2 };
    let c = engine::rival(&base).expect("a rival");
    let fields = Rival { value: 900, at: 0, own: 800, entity: ANNA };
    assert_eq!(c, Candidate { rival: fields, ..Candidate::new(kind::RIVAL, 801.0f32 / 900.0f32, 7) });
    let score = |r: DropRow| engine::rival(&r).map(|c| c.score);
    for t in [0, 1, 4, 5, 7, 8, 9, -1] {
        assert_eq!(score(DropRow { event_type: t, ..base }), None, "event type {t}");
    }
    assert!([3, 6].iter().all(|&t| score(DropRow { event_type: t, ..base }).is_some()));
    assert_eq!(score(DropRow { rival: 0, ..base }), None);
    assert_eq!(score(DropRow { rival: u32::MAX, ..base }), None);
    assert_eq!(score(DropRow { own: u32::MAX, own_at: -1, rival: 700, ..base }), Some(1.0f32 / 700.0f32));
    assert_eq!(score(DropRow { own: 1_000, rival: 100, ..base }), Some(0.01f32));
    assert_eq!(score(DropRow { own: 0x8000_0005, rival: 5, ..base }), Some(1.0));
    let big = DropRow { own: 0x9000_0000 - 10, rival: 0x9000_0000, ..base };
    assert_eq!(score(big), Some(1.0f32 / 0x9000_0000u32 as f32));
}

#[test]
fn a_peak_gives_the_friend_to_beat_of_each_open_drop() {
    let ahead = vec![row(KIND_FRIEND, ANNA, 900), row(KIND_OWN, 1, 800)];
    let behind = vec![row(KIND_FRIEND, BEN, 400)];
    let drops = vec![
        boarded(1, 6, ahead.clone()),
        boarded(2, 3, behind),
        PeakDrop { open: false, ..boarded(3, 2, ahead) },
        boarded(4, 0, vec![row(KIND_FRIEND, ANNA, 50)]),
    ];
    let (mut c, mut o, cache) = (Collector::default(), Objects::default(), EventCache::default());
    engine::peak(&drops, &offline(&cache), &Likes::default(), &mut c, &mut o, &mut Script::default());
    let rivals: Vec<(u32, u64)> = c.bucket(kind::RIVAL).iter().map(|x| (x.drop, x.rival.entity)).collect();
    assert_eq!(rivals, [(1, ANNA), (2, BEN)], "801 / 900 before 1 / 400; event type 0 none");
    let ft: Vec<u32> = c.bucket(kind::FIRST_TRACKS).iter().map(|x| x.drop).collect();
    assert_eq!(ft, [2, 4], "drop 1 has the player's value");
}

mod rival_entry {
    use ssx_assets::career::{CareerDb, DropType};
    use ssx_ridernet_proto::association::ListMember;
    use ssx_ridernet_proto::{AccountName, EntityId};

    use super::*;
    use crate::game::fe::recommend::{Entry, fill, highlight};
    use crate::game::fe::{FeEnv, FrontEnd};
    use crate::game::loc::{Language, Localization};
    use crate::game::ridernet::NoRiderNet;
    use crate::game::values::UiValues;

    const STRINGS: [(&str, &str); 4] = [
        ("TXT_EXPLORE_RIVAL_COLON_NAME", "Beat %1s"),
        ("TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_CHALLENGE_FRIEND_TRICK", "%1s tricked %2s"),
        ("TXT_RECOMMENDATION_EXPLORE_DESCRIPTION_GLOBE_CHALLENGE_FRIEND_RACE", "%1s raced %2s"),
        ("TXT_TEST_DROP", "Alpha"),
    ];

    fn front_end() -> (FrontEnd, UiValues, Localization) {
        let ev = |key, event_type| crate::game::liveevents::drops::record(key, 0x77, DropType::Explore, event_type, 0);
        let titles = [0x10, 0x11, 0x12].map(|k| (k, "TXT_TEST_DROP".to_owned())).into();
        let career = CareerDb {
            events: vec![ev(0x10, 2), ev(0x11, 6), ev(0x12, 3)],
            event_titles: titles,
            ..Default::default()
        };
        let mut fe = FrontEnd::without_data(career);
        let anna = ListMember {
            entity: EntityId::new(ANNA).expect("an id"),
            name: AccountName::from_username("anna").expect("a name"),
        };
        fe.friends.lists.friends = Some(vec![anna].into());
        fe.friends.names.rebuild(&fe.friends.lists);
        let mut values = UiValues::new();
        values.set_int(crate::game::fe::pads::USER_CONTROLLER_ID, 3);
        let mut loc = Localization::empty(Language::English);
        for (key, text) in STRINGS {
            loc.add_port_string(key, text).expect("a string");
        }
        (fe, values, loc)
    }

    fn rival(drop: u32, entity: u64) -> Candidate {
        Candidate { rival: Rival { value: 900, at: 0, own: 800, entity }, ..Candidate::new(kind::RIVAL, 0.5, drop) }
    }

    #[test]
    fn the_entry_names_the_friend_by_the_drops_event_type() {
        let (fe, values, mut loc) = front_end();
        let e = fill(&fe, &values, &mut loc, 0, &rival(0x10, ANNA));
        let pic = "img://gamerpic://3_anna_0.dds";
        assert_eq!((e.title.as_str(), e.body.as_str(), e.picture.as_str()), ("Beat anna", "anna tricked Alpha", pic));
        assert_eq!((e.friend, e.gamertag.as_str()), (ANNA, "anna"));
        assert_eq!(fill(&fe, &values, &mut loc, 0, &rival(0x11, ANNA)).body, "anna raced Alpha");
        assert_eq!(fill(&fe, &values, &mut loc, 0, &rival(0x12, ANNA)).body, "", "event type 3: none");
        let e = fill(&fe, &values, &mut loc, 0, &rival(0x10, BEN));
        let want = ("Beat ", " tricked Alpha", "img://gamerpic://3__0.dds", BEN, "");
        assert_eq!((e.title.as_str(), e.body.as_str(), e.picture.as_str(), e.friend, e.gamertag.as_str()), want);
    }

    #[test]
    fn the_highlight_fills_the_candidate_again() {
        let (mut fe, mut values, mut loc) = front_end();
        let c = fe.recommend.objects.make(rival(0x10, ANNA)).expect("below the cap");
        let stale = Entry { title: "stale".into(), gamertag: "stale".into(), ..fill(&fe, &values, &mut loc, 0, &c) };
        fe.recommend.list = vec![stale];
        let (mut nav, mut rn, mut live) = (Vec::new(), NoRiderNet::default(), Default::default());
        let geocache = crate::game::geocache::GeoCache::new(0);
        let mut env = FeEnv {
            values: &mut values,
            loc: &mut loc,
            nav_events: &mut nav,
            nav_idle: true,
            ridernet: &mut rn,
            live_events: (&mut live, 0),
            geocache: &geocache,
        };
        highlight(&mut fe, &mut env, 0);
        assert_eq!((values.str(0x1C6), values.str(0xCA), values.str(0xC9)), ("Beat anna", "Beat anna", "anna"));
        assert_eq!(
            (values.str(0xC7), values.long(0xC8), values.bool(0x1C3)),
            ("img://gamerpic://3_anna_0.dds", 11, true)
        );
        assert_eq!(fe.recommend.flow_drop, 0x10);
    }
}
