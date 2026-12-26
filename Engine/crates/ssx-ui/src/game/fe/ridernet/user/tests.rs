use ssx_ridernet_proto::Online;
use ssx_ridernet_proto::activityfeed::{PeekWhileOut, WhileOut, Withdraw};
use ssx_ridernet_proto::online::Offline;
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::util::ClientConfig;

use super::*;
use crate::game::activity::{Counters, ui};
use crate::game::loc::Language;
use crate::game::notifications::Notifications;
use crate::game::ridernet::{RiderNet, Session, SignInFailure};

struct Fake {
    net: Scripted,
    offline: Option<Offline>,
    table: Notifications,
    config: ClientConfig,
}

impl RiderNet for Fake {
    fn online(&mut self) -> &mut dyn Online {
        match &mut self.offline {
            Some(offline) => offline,
            None => &mut self.net,
        }
    }
    fn entered(&mut self) -> Session {
        Session::SignedIn { name: "ann".into() }
    }
    fn can_sign_in(&self) -> bool {
        true
    }
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        Ok(())
    }
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        None
    }
    fn cancel_sign_in(&mut self) {}
    fn link(&self) -> Link {
        if self.offline.is_some() { Link::SignedOut } else { Link::Connected }
    }
    fn connect(&mut self) {}
    fn frame(&mut self) {}
    fn notifications(&self) -> &Notifications {
        &self.table
    }
    fn client_config(&self) -> Option<&ClientConfig> {
        self.offline.is_none().then_some(&self.config)
    }
}

struct Hub {
    fe: FrontEnd,
    values: UiValues,
    loc: Localization,
    nav: Vec<String>,
    rn: Fake,
}

impl Hub {
    fn new(signed_in: bool) -> Self {
        let mut fe = FrontEnd::without_data(ssx_assets::career::CareerDb::default());
        fe.screen = WELCOME_HUB;
        fe.signin.licensed = signed_in;
        let config = ClientConfig { onlinepass_enabled: Some(false), ..ClientConfig::default() };
        let offline = (!signed_in).then(Offline::default);
        let rn = Fake { net: Scripted::new(), offline, table: Notifications::default(), config };
        let loc = Localization::empty(Language::English);
        Hub { fe, values: UiValues::new(), loc, nav: Vec::new(), rn }
    }

    fn call<R>(&mut self, f: impl FnOnce(&mut FrontEnd, &mut FeEnv) -> R) -> R {
        let (values, loc, nav_events) = (&mut self.values, &mut self.loc, &mut self.nav);
        f(
            &mut self.fe,
            &mut FeEnv {
                values,
                loc,
                nav_events,
                nav_idle: true,
                ridernet: &mut self.rn,
                live_events: (&mut Default::default(), 0),
                geocache: &crate::game::geocache::GeoCache::new(0),
            },
        )
    }

    fn frame(&mut self) {
        self.call(feed_update);
        self.call(savemgr::update);
        if self.fe.savemgr.take_write().is_some() {
            self.fe.savemgr.written(true);
        }
    }

    fn panel_type(&self) -> Option<Member> {
        self.fe.welcome.panel.iter().find(|(k, _)| *k == "iPanelType").map(|(_, v)| v.clone())
    }
}

fn wo(gwin: u32, gchl: u32, gern: u32, leea: u32, gcea: u32) -> WhileOut {
    WhileOut { unk_gwin: gwin, unk_gchl: gchl, unk_gern: gern, unk_leea: leea, unk_gcea: gcea }
}

#[test]
fn the_hub_pays_then_exits_through_its_save_to_the_main_menu() {
    let mut h = Hub::new(true);
    h.values.set_int(ui::EVENTS, 500);
    h.values.set_int(ui::EVENTS_PAID, 100);
    h.call(activate_feed);
    assert_eq!(h.fe.publish, vec!["dp_welcome_screen_data".to_string()]);
    assert_eq!(h.panel_type(), Some(Member::Int(2)), "the results' panel: the balance row");
    h.fe.publish.clear();
    h.call(|fe, env| feed_action(fe, env, "A_ActivityFeedSelectItem"));
    h.frame();
    assert_eq!(h.fe.counters, Counters { events: 400, ..Default::default() }, "the row paid with the pass");
    assert_eq!(crate::game::bank::adjustment(&h.values), 400);
    assert_eq!(h.panel_type(), Some(Member::Int(4)));
    assert_eq!(h.fe.publish, vec!["dp_welcome_screen_data".to_string()], "the exit's panel published");
    let asked = h.values.int(ui::EVENTS) as u32;
    h.rn.net.answer::<PeekWhileOut>(&wo(0, 0, 0, 900, 0), 0).expect("scripted");
    h.rn.net.answer::<Withdraw>(&wo(0, 0, 0, 900, 0), 0).expect("scripted");
    h.call(|fe, env| feed_action(fe, env, "A_ActivityFeedSelectItem"));
    h.frame();
    assert!(h.fe.welcome.exiting && h.fe.exit_save);
    assert_eq!(h.values.int(0x11), 1);
    assert_eq!(h.fe.busy.counts[busy::LEVEL], 1);
    h.call(|fe, env| feed_action(fe, env, "A_ActivityFeedSelectItem"));
    assert!(!h.fe.welcome.select, "ignored while the exit's save runs");
    let mut frames = 0;
    while h.fe.exit_save {
        assert_eq!(h.fe.screen, WELCOME_HUB, "on the hub while the save runs");
        h.frame();
        frames += 1;
        assert!(frames < 60, "the exit's save did not end");
    }
    h.frame();
    assert_eq!(h.fe.screen, MAIN_MENU);
    assert_eq!(h.fe.busy.counts[busy::LEVEL], 0);
    assert!(!h.fe.welcome.exiting);
    assert_eq!(h.values.int(ui::EVENTS), 900);
    assert_eq!(h.fe.counters, Counters::default());
    let sent = h.rn.net.sent_request::<Withdraw>(1).expect("sent").expect("reads");
    assert_eq!(sent.unk_leea, asked.min(900));
    assert_eq!(h.rn.net.unused_scripts(), 0);
    assert!(h.fe.log.iter().any(|l| l.contains("the welcome hub's exit save ended (0x82401CE0)")));
    assert!(h.fe.log.iter().any(|l| l.contains("FEGlobeUiTransRequestMessage (0x628144DE)")));
}

#[test]
fn offline_the_hub_is_its_exit() {
    let mut h = Hub::new(false);
    h.call(activate_feed);
    assert_eq!(h.panel_type(), Some(Member::Int(4)));
    h.call(|fe, env| feed_action(fe, env, "A_ActivityFeedSelectItem"));
    for _ in 0..30 {
        h.frame();
    }
    assert_eq!(h.fe.screen, MAIN_MENU);
    assert!(!h.fe.exit_save && !h.fe.welcome.exiting && !h.fe.savemgr.busy());
    assert!(h.fe.server_activity.is_none());
}
