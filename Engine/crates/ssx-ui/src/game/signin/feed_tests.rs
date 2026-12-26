use super::feed::{self, FEED_HINT};
use crate::game::fe::hint::{HINT_ID, HINT_NO_INPUT};
use crate::game::fe::{FeEnv, FeMessage, FrontEnd, screens};
use crate::game::liveevents::LiveEvents;
use crate::game::loc::{Language, Localization};
use crate::game::ridernet::NoRiderNet;
use crate::game::values::UiValues;

struct Game {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
    none: NoRiderNet,
}

impl Game {
    fn new() -> Self {
        let fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        let (values, loc) = (UiValues::new(), Localization::empty(Language::English));
        Game { fe, values, loc, nav: Vec::new(), none: NoRiderNet::default() }
    }

    fn call(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv)) {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        f(
            &mut self.fe,
            &mut FeEnv {
                values,
                loc,
                nav_events,
                nav_idle: true,
                ridernet: &mut self.none,
                live_events: (&mut Default::default(), 0),
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        );
    }

    fn run_out(&mut self) -> usize {
        let mut live = LiveEvents::default();
        for n in 1..=600 {
            let (values, loc) = (&mut self.values, &mut self.loc);
            super::glue::game_frame(&mut live, Some(&mut self.fe), &mut self.none, values, loc, 1.0 / 60.0);
            self.call(feed::end);
            if !self.fe.signin.running() {
                return n;
            }
        }
        panic!("the op still runs: {:#?}", self.fe.log);
    }

    fn reposts(&self) -> usize {
        self.fe.log.iter().filter(|l| l.contains("message 0x03C0FC45 → 0x82543A68")).count()
    }
}

#[test]
fn the_feed_s_op_shows_the_sync_hint_without_input_until_its_end() {
    let mut g = Game::new();
    g.call(feed::start);
    assert!(g.fe.signin.running());
    assert_eq!(g.values.int(HINT_ID) as u32, FEED_HINT);
    assert!(g.values.bool(HINT_NO_INPUT));
    assert!(g.fe.messages.contains(&FeMessage::HintShown(1)), "message 0xFCCD4EB8 {{1}}");
    assert!(g.fe.game_actions.iter().any(|(n, p)| n == "HintTutorial" && p.number == 1.0));
    g.call(feed::end);
    assert!(g.values.bool(HINT_NO_INPUT));
    let frames = g.run_out();
    assert!(!g.values.bool(HINT_NO_INPUT));
    assert!(g.fe.log.iter().any(|l| l.contains("the feed's op ended (0x8245F3E0, result 2")), "{:#?}", g.fe.log);
    assert!(frames < 10, "{frames}");
    assert_eq!(g.reposts(), 0);
    assert_eq!(g.values.int(HINT_ID) as u32, FEED_HINT, "the key stays (0x8245F3E0 writes only UI 0x215)");
}

#[test]
fn each_op_s_end_re_posts_the_explore_globe_s_node() {
    let mut g = Game::new();
    (g.fe.screen, g.fe.globe.drop) = (screens::id::EXPLORE_DROP, 0x0053_5D34);
    g.call(feed::start);
    g.call(feed::start);
    g.run_out();
    assert_eq!(g.reposts(), 2, "both ops' ends: {:#?}", g.fe.log);
    assert!(g.fe.log.iter().any(|l| l.contains("SelectedGlobeNodeMessage {3, 0x00535d34}")), "{:#?}", g.fe.log);
    assert!(g.fe.publish.iter().any(|p| p == "dp_drop_metadata"), "the node handler's panels");
    assert!(!g.values.bool(HINT_NO_INPUT));
}
