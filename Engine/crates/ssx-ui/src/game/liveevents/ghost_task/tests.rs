use super::*;

#[test]
fn the_expiry_is_the_hubs_seconds_plus_the_time_left_over_1000() {
    assert_eq!(upload_expiry(0, 1_000_000), 0);
    assert_eq!(upload_expiry(999, 1_000_000), 1_000_000, "divwu truncates");
    assert_eq!(upload_expiry(90_500, 1_000_000), 1_000_090);
    assert_eq!(upload_expiry(0xFFFF_FC18, 10), (10u32 + 0xFFFF_FC18 / 1000).cast_signed());
    assert_eq!(upload_expiry(5_000, u32::MAX), 4);
}

#[test]
fn the_task_takes_the_managers_time_left() {
    let mut m = LiveEvents::default();
    m.start_ghost_task();
    assert!(m.awaits_ghost_recording());
    assert!(matches!(m.ghost_task, GhostTask::Recording { left: None }));
    m.timing.sent(1_000);
    m.timing.answered(60_000, 1_400);
    m.clock_ms = 11_400;
    m.start_ghost_task();
    assert!(matches!(m.ghost_task, GhostTask::Recording { left: Some(49_800) }));
}

mod ride {
    use ssx_assets::career::Profile;
    use ssx_physics::event::EventResult;
    use ssx_ridernet_proto::ghost::IMAGE_BYTES;
    use ssx_ridernet_proto::liveevents::{
        BracketInfo, BracketPlayer, CompetingState, EventData, EventId, EventSetting, EventSettings, EventUserData,
        Network, PostResult, ScoreId, SortOrder, StartCompeting, TimingPing, TimingPingResponse, WinCondition,
    };
    use ssx_ridernet_proto::locker::{
        ConfirmUpload, ConfirmUploadAnswer, ContentId, ContentInfo, CreateContent, CreateContentRequest, GhostCategory,
        SetOwnerGroup, SetOwnerGroupRequest,
    };
    use ssx_ridernet_proto::session::SessionUser;
    use ssx_ridernet_proto::testkit::Scripted;
    use ssx_ridernet_proto::{AccountName, BytesMethod, BytesPath, DropKey, Empty, Endpoint, EntityId, OnlineError};

    use super::super::super::cache::Entry;
    use super::super::super::ride_end::{RideEnd, XpBounds};
    use super::super::super::{LiveEvents, Message, Parts, ui};
    use super::super::{GhostTask, upload_expiry};
    use crate::game::loc::{Language, Localization};
    use crate::game::notifications::Notifications;
    use crate::game::values::UiValues;

    const NOW: u32 = 1_000_000;

    struct World {
        online: Scripted,
        values: UiValues,
        profile: Profile,
        notes: Notifications,
        me: SessionUser,
        loc: Localization,
        drops: super::super::super::drops::Records,
        friends: crate::game::friends::Friends,
        wall: crate::game::activity::wall::Wall,
    }

    impl World {
        fn new() -> Self {
            let me = SessionUser {
                id: EntityId::new(7).expect("an id"),
                name: AccountName::try_from("me".to_owned()).expect("a name"),
            };
            World {
                online: Scripted::new(),
                values: UiValues::new(),
                profile: Profile::new(),
                notes: Notifications::default(),
                me,
                loc: Localization::empty(Language::English),
                drops: super::super::super::drops::Records::explore(1..=0x100),
                friends: crate::game::friends::Friends::default(),
                wall: crate::game::activity::wall::Wall::default(),
            }
        }

        fn with<R>(&mut self, f: impl FnOnce(&mut Parts<'_>) -> R) -> R {
            let mut p = Parts {
                online: &mut self.online,
                values: &mut self.values,
                profile: &mut self.profile,
                notifications: &self.notes,
                me: Some(&self.me),
                now: NOW,
                drops: &mut self.drops,
                loc: &mut self.loc,
                event_mode: true,
                friends: &self.friends,
                wall: &mut self.wall,
            };
            f(&mut p)
        }

        fn frames(&mut self, m: &mut LiveEvents, n: usize) {
            for _ in 0..n {
                self.with(|p| m.frame(p, 1.0 / 30.0));
            }
        }

        fn sent(&self, path: &str) -> Option<usize> {
            self.online.sent().iter().position(|s| s.path == path)
        }
    }

    fn event(settings: Vec<EventSetting>, score: ScoreId) -> Entry {
        let sort = if score == ScoreId::Time { SortOrder::Ascending } else { SortOrder::Descending };
        Entry::from_record(&EventData {
            event: EventId::new(12).expect("an id"),
            name: String::new(),
            settings: EventSettings(settings),
            win: WinCondition { score, sort },
            track: DropKey(70),
            duration_ms: 3_600_000,
            ride_cost: 0,
            entry_fee: 0,
            unk_matt: 0,
            presentation: "p".into(),
            max_gear_level: 0,
            network: Network::Everyone,
            pool: 0,
            players: 2,
            ends_at: NOW + 3600,
            countdown_speed: None,
            h2h_members: None,
        })
    }

    fn answer(ghost: Option<i32>) -> CompetingState {
        let player = |name: &str, score: u32, ghost: Option<i32>| BracketPlayer {
            name: Some(AccountName::try_from(name.to_owned()).expect("a name")),
            ghost: ghost.and_then(ContentId::new),
            score: Some(score),
            account: None,
        };
        let bracket = BracketInfo { pot: 0, top: player("top", 1000, Some(40)), bottom: player("lead", 800, ghost) };
        let user = EventUserData { best_score: None, share: 0, bracket: None, joined: true, unk_natt: 0 };
        CompetingState { pool: 0, players: 2, brackets: vec![bracket], ends_at: NOW + 3600, user, h2h_members: None }
    }

    fn started(w: &mut World, m: &mut LiveEvents, entry: &Entry, ghost: Option<i32>) {
        m.select(entry.clone());
        w.online.answer::<StartCompeting>(&answer(ghost), 0).expect("scripted");
        w.online.answer::<TimingPing>(&TimingPingResponse { remaining_ms: 60_000 }, 0).expect("scripted");
        w.with(|p| m.start_ride(p));
        w.frames(m, 1);
    }

    #[test]
    fn a_start_answer_asks_for_the_leaders_ghost_only_through_its_gates() {
        let mut w = World::new();
        let mut m = LiveEvents::default();
        started(&mut w, &mut m, &event(vec![], ScoreId::Views), Some(41));
        let ghost = ContentId::new(41).expect("an id");
        assert!(m.messages.contains(&Message::LeaderGhost { ghost, name: "lead".into() }), "{:?}", m.messages);
        assert!(w.sent(TimingPing::PATH).is_none(), "no ping before the load's end");
        assert!(!m.ready);
        w.with(|p| m.ping(p));
        assert!(w.sent(TimingPing::PATH).is_some(), "0x8241C6E0");
        w.frames(&mut m, 1);
        assert!(m.ready, "the ping's answer lets the ride spawn (0x8241C4E0)");
        for (settings, score, ghost) in [
            (vec![EventSetting::HideLeaderGhost], ScoreId::Views, Some(41)),
            (vec![], ScoreId::Descended, Some(41)),
            (vec![], ScoreId::Views, None),
        ] {
            let mut w = World::new();
            let mut m = LiveEvents::default();
            started(&mut w, &mut m, &event(settings.clone(), score), ghost);
            let asked = m.messages.iter().any(|x| matches!(x, Message::LeaderGhost { .. }));
            assert!(!asked, "{settings:?} {score:?} {ghost:?}");
            assert!(w.sent(TimingPing::PATH).is_some(), "the ping at once");
        }
    }

    #[test]
    fn disallow_rewind_clears_the_players_rewind_value() {
        for (settings, cleared) in [(vec![EventSetting::DisallowRewind], true), (vec![], false)] {
            let mut w = World::new();
            let mut m = LiveEvents::default();
            started(&mut w, &mut m, &event(settings, ScoreId::Views), None);
            let value = Message::PlayerStateValue { index: 0x2C, value: 0 };
            assert_eq!(m.messages.contains(&value), cleared);
        }
    }

    #[test]
    fn the_runs_ghost_is_uploaded_as_a_live_events_and_posted_with_its_id() {
        let mut w = World::new();
        let mut m = LiveEvents::default();
        started(&mut w, &mut m, &event(vec![], ScoreId::Views), None);
        w.frames(&mut m, 1);
        m.state_changed(6, 3);
        w.with(|p| m.finished(p, &run(900), 0, RideEnd::default(), XpBounds::default()));
        assert!(m.messages.contains(&Message::UploadGhost { score: 900, name: "me".into() }), "{:?}", m.messages);
        let GhostTask::Recording { left: Some(left) } = m.ghost_task else { panic!("{:?}", m.ghost_task) };
        assert!((59_000..=60_000).contains(&left), "{left}");
        assert!(w.sent(PostResult::PATH).is_none(), "the post waits for the upload");
        let id = ContentId::new(77).expect("an id");
        let info = ContentInfo { content: id, category: GhostCategory::LiveEvent, size: 0 };
        w.online.answer::<CreateContent>(&info, 0).expect("scripted");
        w.online.reply_bytes(BytesMethod::Put, &BytesPath::locker_content(id), Vec::new(), 0);
        w.online.answer::<ConfirmUpload>(&ConfirmUploadAnswer { content: id }, 0).expect("scripted");
        w.online.answer::<SetOwnerGroup>(&Empty {}, 0).expect("scripted");
        w.online.answer::<PostResult>(&answer(Some(77)), 0).expect("scripted");
        w.with(|p| m.ghost_recording(p, Some(file())));
        assert!(!m.awaits_ghost_recording());
        let at = w.sent(CreateContent::PATH).expect("created");
        let create = w.online.sent_request::<CreateContent>(at).expect("a create").expect("read");
        let expires = upload_expiry(left.cast_unsigned(), NOW);
        assert_eq!(create, CreateContentRequest { category: GhostCategory::LiveEvent, expires });
        w.frames(&mut m, 8);
        let at = w.sent(PostResult::PATH).expect("posted");
        assert_eq!(w.online.sent_request::<PostResult>(at).expect("a post").expect("read").ghost, 77);
        let at = w.sent(SetOwnerGroup::PATH).expect("the owner group asked");
        let group = w.online.sent_request::<SetOwnerGroup>(at).expect("a request").expect("read");
        assert_eq!(group, SetOwnerGroupRequest { content: id, category: GhostCategory::LiveEvent });
        assert!(matches!(m.ghost_task, GhostTask::Idle));
    }

    #[test]
    fn a_failed_upload_ends_the_post_with_code_2() {
        let cases: [(Option<Vec<u8>>, bool); 3] =
            [(Some(file()), true), (Some(b"GCMP".to_vec()), false), (None, false)];
        for (recording, sent) in cases {
            let mut w = World::new();
            let mut m = LiveEvents::default();
            started(&mut w, &mut m, &event(vec![], ScoreId::Views), None);
            m.state_changed(6, 3);
            w.with(|p| m.finished(p, &run(900), 0, RideEnd::default(), XpBounds::default()));
            w.online.fail(CreateContent::PATH, OnlineError::TimedOut, 0);
            w.with(|p| m.ghost_recording(p, recording.clone()));
            w.frames(&mut m, 4);
            assert_eq!(w.sent(CreateContent::PATH).is_some(), sent);
            assert!(w.sent(PostResult::PATH).is_none(), "nothing posted");
            assert!(w.values.bool(ui::POST_COMPLETED) && !w.values.bool(ui::POST_SUCCESSFUL));
            assert_eq!(w.values.int(ui::POST_RESULT), 2);
            assert!(matches!(m.ghost_task, GhostTask::Idle));
        }
    }

    fn run(points: u32) -> EventResult {
        EventResult {
            event_type: None,
            points,
            time_ms: 0,
            descent_mm: 0,
            heat_ms: 0,
            rewinds: 0,
            loops: 0,
            failed: false,
            value: points,
            rivals: Vec::new(),
            rank: None,
            medal: None,
            place: 0,
            geotag_credits: 0,
            geotag_count: 0,
        }
    }

    fn file() -> Vec<u8> {
        let mut file = u32::try_from(IMAGE_BYTES).expect("fits").to_be_bytes().to_vec();
        file.extend_from_slice(b"GCMP");
        file.extend_from_slice(&[0x78, 0xDA, 1, 2, 3, 4, 5]);
        file
    }
}
