use ssx_assets::career::CareerDb;
use ssx_assets::career::profile::Profile;
use ssx_formats::attrib::fnv1;
use ssx_physics::executable::Executable;
use ssx_ridernet_proto::activityfeed::{PeekWhileOut, WhileOut, Withdraw};
use ssx_ridernet_proto::testkit::Scripted;
use ssx_ridernet_proto::util::ClientConfig;
use ssx_ridernet_proto::{Endpoint, OnlineError};

use super::welcome::{Hub, Member, Panel, Provider, ResultRow, Selected, bracket_name, event_title, panels, rows};
use super::while_out::{Ctx, Mode, Step, WhileOutJob};
use super::{Counters, Credit, credit, online_pass, stat, ui};
use crate::game::loc::{Language, Localization};
use crate::game::values::UiValues;

fn profile() -> Profile {
    let mut p = Profile::new();
    p.stats.writeable = true;
    p
}

fn stat_of(p: &Profile, name: &str) -> u32 {
    p.stats.records.get(&fnv1(name.as_bytes())).map_or(0, |r| r.value)
}

fn wo(gwin: u32, gchl: u32, gern: u32, leea: u32, gcea: u32) -> WhileOut {
    WhileOut { unk_gwin: gwin, unk_gchl: gchl, unk_gern: gern, unk_leea: leea, unk_gcea: gcea }
}

struct World {
    online: Scripted,
    values: UiValues,
    counters: Counters,
    profile: Profile,
    pass: bool,
    executable: Executable,
}

impl World {
    fn new(pass: bool) -> Self {
        Self {
            online: Scripted::new(),
            values: UiValues::new(),
            counters: Counters::default(),
            profile: profile(),
            pass,
            executable: Executable::DISC,
        }
    }

    fn step(&mut self, job: &mut WhileOutJob) -> Step {
        let mut cx = Ctx {
            online: &mut self.online,
            values: &mut self.values,
            counters: &mut self.counters,
            profile: &mut self.profile,
            pass: self.pass,
            executable: self.executable,
        };
        job.idle(&mut cx);
        job.step(&mut cx)
    }

    fn run(&mut self, job: &mut WhileOutJob) -> Step {
        for _ in 0..20 {
            match self.step(job) {
                Step::Wait => continue,
                other => return other,
            }
        }
        Step::Wait
    }

    fn job(&self, mode: Mode) -> WhileOutJob {
        WhileOutJob::new(mode, &self.values, &self.counters, self.pass, self.executable)
    }
}

#[test]
fn a_writing_save_peeks_books_saves_and_then_withdraws_what_it_was_asked() {
    let mut w = World::new(true);
    w.values.set_int(ui::EVENTS, 300);
    w.values.set_int(ui::GHOST, 40);
    w.counters = Counters { geocache: 1, ghost: 2, events: 3 };
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&wo(250, 7, 60, 500, 9), 0).expect("scripted");
    w.online.answer::<Withdraw>(&wo(250, 7, 40, 300, 0), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::Save);
    let got: Vec<i32> = (0..8).map(|id| w.values.int(id)).collect();
    assert_eq!(got, vec![9, 60, 3, 500, 3, 1, 2, 7]);
    assert_eq!((stat_of(&w.profile, stat::GHOST_NUM_WINS), stat_of(&w.profile, stat::GHOST_NUM_EARNINGS)), (3, 60));
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 500);
    assert_eq!(w.counters, Counters::default());
    assert_eq!(w.step(&mut job), Step::Wait, "the save is under way");
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(0));
    let sent = w.online.sent_request::<Withdraw>(1).expect("sent").expect("reads");
    assert_eq!(sent, wo(250, 7, 40, 300, 0));
    let notes = job.take_notes();
    assert!(notes.iter().any(|n| n == "ECONWOUTEARN live=300 ghost=40 geoc=0 gwin=250 gchl=7"), "{notes:?}");
}

#[test]
fn without_the_pass_leea_is_not_asked_nor_booked() {
    let mut w = World::new(false);
    w.values.set_int(ui::EVENTS, 300);
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&wo(0, 0, 0, 300, 0), 0).expect("scripted");
    w.online.answer::<Withdraw>(&WhileOut::default(), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::Save);
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 0);
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(0));
    assert_eq!(w.online.sent_request::<Withdraw>(1).expect("sent").expect("reads"), WhileOut::default());
    assert!(job.take_notes().iter().all(|n| !n.starts_with("ECONWOUTEARN")), "nothing taken: no event");
}

#[test]
fn a_3_02_save_asks_the_counters_and_books_the_withdrawn_events() {
    let mut w = World::new(true);
    w.executable = Executable::TITLE_UPDATE_3_02;
    w.values.set_int(ui::EVENTS, 300);
    w.values.set_int(ui::GHOST, 40);
    w.values.set_int(ui::GEOCACHE, 30);
    w.counters = Counters { geocache: 5, ghost: 6, events: 200 };
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&wo(250, 7, 60, 500, 9), 0).expect("scripted");
    w.online.answer::<Withdraw>(&wo(250, 7, 6, 180, 5), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::Save);
    let got: Vec<i32> = (0..8).map(|id| w.values.int(id)).collect();
    assert_eq!(got, vec![9, 60, 3, 500, 200, 5, 6, 7], "the peek's writes as the disc's");
    assert_eq!((stat_of(&w.profile, stat::GHOST_NUM_WINS), stat_of(&w.profile, stat::GHOST_NUM_EARNINGS)), (3, 60));
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 0, "nothing booked at the save");
    assert_eq!(w.counters, Counters::default(), "the counters cleared");
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(0));
    let sent = w.online.sent_request::<Withdraw>(1).expect("sent").expect("reads");
    assert_eq!(sent, wo(250, 7, 6, 200, 5));
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 180, "the answer's LEEA");
    let notes = job.take_notes();
    assert!(notes.iter().any(|n| n == "ECONWOUTEARN live=180 ghost=6 geoc=5 gwin=250 gchl=7"), "{notes:?}");
}

#[test]
fn a_3_02_withdraw_books_only_its_answer_and_1_02_books_at_the_save() {
    let mut w = World::new(false);
    w.executable = Executable::TITLE_UPDATE_3_02;
    w.counters = Counters { events: 300, ..Counters::default() };
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&wo(0, 0, 0, 300, 0), 0).expect("scripted");
    w.online.answer::<Withdraw>(&WhileOut::default(), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::Save);
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(0));
    assert_eq!(w.online.sent_request::<Withdraw>(1).expect("sent").expect("reads"), WhileOut::default());
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 0);
    let mut w = World::new(true);
    w.executable = Executable::TITLE_UPDATE_3_02;
    w.counters = Counters { events: 300, ..Counters::default() };
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&wo(0, 0, 0, 300, 0), 0).expect("scripted");
    w.online.fail(Withdraw::PATH, OnlineError::TimedOut, 0);
    assert_eq!(w.run(&mut job), Step::Save);
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(3));
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 0);
    let mut w = World::new(true);
    w.executable = Executable::TITLE_UPDATE_1_02;
    w.values.set_int(ui::EVENTS, 300);
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&wo(0, 0, 0, 120, 0), 0).expect("scripted");
    w.online.answer::<Withdraw>(&wo(0, 0, 0, 120, 0), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::Save);
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 120);
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(0));
    assert_eq!(stat_of(&w.profile, stat::NUM_EARNINGS_FROM_GLOBAL_EVENTS), 120, "nothing at the answer");
}

#[test]
fn the_sign_in_s_job_peeks_only_and_failures_end_it_as_the_console() {
    let mut w = World::new(true);
    let mut job = w.job(Mode::Read);
    w.online.answer::<PeekWhileOut>(&wo(0, 0, 5, 0, 0), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::End(0));
    assert_eq!(w.online.sent().len(), 1, "no withdraw");
    let mut job = w.job(Mode::Write);
    w.online.fail(PeekWhileOut::PATH, OnlineError::Offline, 0);
    w.counters = Counters { events: 4, ..Counters::default() };
    assert_eq!(w.run(&mut job), Step::Save);
    assert_eq!(w.counters.events, 4, "a failed peek clears nothing");
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(2));
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&WhileOut::default(), 0).expect("scripted");
    assert_eq!(w.run(&mut job), Step::Save);
    job.saved(false);
    assert_eq!(w.run(&mut job), Step::End(1));
    let mut job = w.job(Mode::Write);
    w.online.answer::<PeekWhileOut>(&WhileOut::default(), 0).expect("scripted");
    w.online.fail(Withdraw::PATH, OnlineError::TimedOut, 0);
    assert_eq!(w.run(&mut job), Step::Save);
    job.saved(true);
    assert_eq!(w.run(&mut job), Step::End(3));
}

#[test]
fn the_credit_counts_its_kind_and_pays_the_profile() {
    let (mut values, mut counters, mut p) = (UiValues::new(), Counters::default(), profile());
    let start = p.credits();
    values.set_int(ui::EVENTS, 10);
    for (category, amount) in [(0, 5), (1, 7), (2, 11), (3, 13)] {
        credit(&mut values, &mut counters, Some(&mut p), Credit { category, unk_word1: u32::MAX, amount });
    }
    assert_eq!(counters, Counters { geocache: 7, ghost: 5, events: 11 });
    assert_eq!((values.int(ui::GEOCACHE), values.int(ui::GHOST), values.int(ui::EVENTS)), (7, 5, 21));
    assert_eq!(p.credits(), start + 36, "every category is paid");
    assert_eq!(crate::game::bank::adjustment(&values), 36);
    credit(&mut values, &mut counters, None, Credit { category: 0, unk_word1: 0, amount: 1 });
    assert_eq!((counters.ghost, crate::game::bank::adjustment(&values)), (6, 36), "no profile: counted, not paid");
}

fn row(bracket: i32, earned: i32) -> ResultRow {
    ResultRow { post: 1, drop: 2, bracket, earned }
}

#[test]
fn the_hub_pays_the_listed_results_within_leea_and_the_rest_as_one_row() {
    let mut values = UiValues::new();
    values.set_int(ui::EVENTS, 500);
    values.set_int(ui::EVENTS_PAID, 50);
    let listed = [row(0, 100), row(5, 900), row(1, 0), row(2, 150), row(3, 999)];
    let got = rows(&listed, &values);
    assert_eq!(got, vec![row(0, 100), row(2, 150), ResultRow { post: 0, drop: 0, bracket: -1, earned: 200 }]);
    values.set_int(ui::EVENTS, 120);
    let got = rows(&[row(0, 100), row(1, 100), row(2, 100)], &values);
    assert_eq!(got, vec![row(0, 100), row(1, 100)], "the third starts past UI 3; no rest");
    assert!(rows(&[], &UiValues::new()).is_empty());
}

#[test]
fn the_hub_s_panels_pay_once_selected_and_the_results_only_with_the_pass() {
    let mut values = UiValues::new();
    for (id, v) in [(ui::GEOCACHE, 30), (ui::GHOST, 20), (ui::EVENTS, 300), (ui::GHOST_PAID, 20)] {
        values.set_int(id, v);
    }
    let listed = [row(0, 100), row(1, 50)];
    let shown: Vec<Panel> = panels(&values, &rows(&listed, &values)).into_iter().collect();
    assert_eq!(shown, vec![Panel::Geocache, Panel::Events, Panel::Exit], "UI 1 = UI 6: no ghosts' panel");
    for pass in [true, false] {
        let (mut v, mut counters, mut p) = (values.clone(), Counters::default(), profile());
        let start = p.credits();
        let mut hub = Hub::new(&listed, &v);
        assert_eq!(hub.select(&mut v, &mut counters, &mut p, pass), Selected::PanelDone);
        assert_eq!(p.credits(), start + 30);
        assert_eq!(hub.select(&mut v, &mut counters, &mut p, pass), Selected::NextRow);
        assert_eq!(hub.select(&mut v, &mut counters, &mut p, pass), Selected::NextRow);
        assert_eq!(hub.select(&mut v, &mut counters, &mut p, pass), Selected::PanelDone);
        assert_eq!(p.credits(), start + 30 + if pass { 300 } else { 0 });
        assert_eq!(counters.events, if pass { 300 } else { 0 });
        assert_eq!(hub.select(&mut v, &mut counters, &mut p, pass), Selected::Exit);
        assert_eq!(v.int(0x11), 1);
        assert_eq!(hub.select(&mut v, &mut counters, &mut p, pass), Selected::Nothing);
    }
}

#[test]
fn the_pass_is_there_when_the_service_clears_the_key() {
    let clear = ClientConfig { onlinepass_enabled: Some(false), ..ClientConfig::default() };
    let set = ClientConfig { onlinepass_enabled: Some(true), ..ClientConfig::default() };
    assert!(online_pass(Some(&clear)));
    assert!(!online_pass(Some(&set)));
    assert!(!online_pass(Some(&ClientConfig::default())), "left out: the game's 1");
    assert!(!online_pass(None));
}

fn member(p: &Provider, key: &str) -> Option<Member> {
    p.panel.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())
}

#[test]
fn the_welcome_provider_builds_each_panel_and_adds_up_what_it_showed() {
    let mut values = UiValues::default();
    values.set_int(ui::EVENTS, 500);
    values.set_int(ui::EVENTS_PAID, 100);
    values.set_int(ui::GHOST, 40);
    values.set_int(ui::GHOST_WINS, 3);
    let mut loc = Localization::empty(Language::English);
    let (mut counters, mut prof) = (Counters::default(), profile());
    let mut p = Provider { exiting: true, select: true, collected: 7, ..Default::default() };
    p.activate(&[], &values);
    assert!(p.active && !p.exiting && !p.select);
    assert_eq!(p.hub.panels, [Panel::Ghost, Panel::Events, Panel::Exit]);
    assert_eq!(p.hub.rows, vec![ResultRow { post: 0, drop: 0, bracket: -1, earned: 400 }]);
    p.build(&values, &mut loc, &CareerDb::default(), false);
    let str_of = |t: &str| Some(Member::Str(t.into()));
    assert_eq!(member(&p, "iPanelType"), Some(Member::Int(0)));
    assert_eq!(member(&p, "eventAdvance"), str_of("A_ActivityFeedSelectItem"));
    assert_eq!(member(&p, "strHeading"), str_of("TXT_GHOST_EARNINGS_COLON"));
    assert_eq!(member(&p, "iNumTableRows"), Some(Member::Int(1)));
    assert_eq!(member(&p, "strTableLabel0"), str_of("TXT_GHOST_WINS_COLON"));
    assert_eq!(member(&p, "strTableValue0"), Some(Member::Int(3)));
    assert_eq!(member(&p, "strEarning"), Some(Member::Str(loc.currency32(40, true))));
    assert_eq!(member(&p, "iEventEarningCollected"), Some(Member::Int(40)));
    assert_eq!(member(&p, "strAccumulatedEarningCollected"), Some(Member::Str(loc.currency32(40, true))));
    assert_eq!(member(&p, "iEventEarningOnlinePass"), Some(Member::Int(0)));
    assert_eq!(p.hub.select(&mut values, &mut counters, &mut prof, false), Selected::PanelDone);
    p.build(&values, &mut loc, &CareerDb::default(), false);
    assert_eq!(member(&p, "iPanelType"), Some(Member::Int(2)));
    assert_eq!(member(&p, "strHeading"), str_of("TXT_LE_RESULTS_LIFETIME_EARNINGS 1/1"));
    assert_eq!(member(&p, "hideBracketInfo"), Some(Member::Bool(true)));
    assert_eq!(member(&p, "strEarning"), Some(Member::Str(loc.currency32(400, true))));
    assert_eq!(member(&p, "iEventEarningCollected"), Some(Member::Int(0)));
    assert_eq!(member(&p, "iEventEarningOnlinePass"), Some(Member::Int(400)));
    assert_eq!(member(&p, "strAccumulatedEarningOnlinePass"), Some(Member::Str(loc.currency32(400, true))));
    assert_eq!((p.collected, p.with_pass), (40, 400));
    assert_eq!(p.hub.select(&mut values, &mut counters, &mut prof, false), Selected::PanelDone);
    assert_eq!(counters.events, 0, "nothing paid without the pass");
    p.build(&values, &mut loc, &CareerDb::default(), false);
    assert_eq!(p.panel.len(), 2);
    assert_eq!(member(&p, "iPanelType"), Some(Member::Int(4)));
    assert_eq!(p.hub.select(&mut values, &mut counters, &mut prof, false), Selected::Exit);
    assert!(p.hub.panels.is_empty());
}

#[test]
fn a_result_row_is_collected_with_the_pass_and_a_listed_one_names_its_event() {
    let mut values = UiValues::default();
    values.set_int(ui::EVENTS, 500);
    let mut loc = Localization::empty(Language::English);
    let mut career = CareerDb::default();
    let mut p = Provider::default();
    p.activate(&[], &values);
    p.build(&values, &mut loc, &career, true);
    assert_eq!(member(&p, "iEventEarningCollected"), Some(Member::Int(500)));
    assert_eq!(member(&p, "iEventEarningOnlinePass"), Some(Member::Int(0)));
    assert_eq!((p.collected, p.with_pass), (500, 0));
    let listed = [ResultRow { post: 9, drop: 0x51, bracket: 1, earned: 100 }];
    p.activate(&listed, &values);
    assert_eq!(p.hub.rows.len(), 2);
    p.build(&values, &mut loc, &career, true);
    let str_of = |t: &str| Some(Member::Str(t.into()));
    assert_eq!(member(&p, "strHeading"), str_of("TXT_ONLINE_PASS_LE_EARNINGS_LABEL_WELCOME 1/2"));
    assert_eq!(member(&p, "iNumTableRows"), Some(Member::Int(0)));
    assert_eq!(member(&p, "iEventMedalType"), Some(Member::Int(3)));
    assert_eq!(member(&p, "strEventTitle"), str_of(":TXT_EVENTTYPE_TRICK_BOTS"));
    assert_eq!(member(&p, "strEventAwardLabel"), str_of("TXT_LE_RESULTS_FINAL_BRACKET"));
    assert_eq!(member(&p, "strEventAwardValue"), str_of("TXT_BRACKETNAME_1"));
    assert_eq!(member(&p, "hideBracketInfo"), None);
    assert_eq!(member(&p, "iEventEarningCollected"), Some(Member::Int(100)));
    career.drops.push(ge_drop(0x77, "TXT_NM_DRP_TEST"));
    career.events.push(event(0x51, 0x77, 6, 0));
    assert_eq!(event_title(&mut loc, &career, 0x51), "TXT_NM_DRP_TEST:TXT_EVENTTYPE_RACE_BOTS");
    career.events[0].custom_status = 2;
    assert_eq!(event_title(&mut loc, &career, 0x51), "TXT_NM_DRP_TEST:TXT_LE_CUSTOM_CREATED");
    career.events[0].custom_status = 0;
    for (event_type, kind) in [(0, "TRICK_BOTS"), (2, "TRICK_BOTS"), (3, "SURVIVE_TO_BOTTOM"), (4, "SURVIVE_TO_BOTTOM")]
    {
        career.events[0].event_type = event_type;
        assert_eq!(event_title(&mut loc, &career, 0x51), format!("TXT_NM_DRP_TEST:TXT_EVENTTYPE_{kind}"));
    }
    career.events[0].event_type = 8;
    assert_eq!(event_title(&mut loc, &career, 0x51), "TXT_NM_DRP_TEST:TXT_UNKNOWN");
    assert_eq!((bracket_name(4), bracket_name(5)), ("TXT_BRACKETNAME_4", "TXT_BRACKETNAME_NONE"));
}

pub(super) fn ge_drop(key: u32, title: &str) -> ssx_assets::career::data::Drop {
    ssx_assets::career::data::Drop {
        key,
        track: String::new(),
        track_key: 0,
        peak: String::new(),
        title: title.into(),
        selectable: true,
        difficulty: 0,
    }
}

pub(super) fn event(key: u32, drop: u32, event_type: i64, custom_status: i64) -> ssx_assets::career::Event {
    ssx_assets::career::Event {
        key,
        name: String::new(),
        drop,
        event_type,
        drop_type: ssx_assets::career::DropType::Explore,
        mode: String::new(),
        slot: String::new(),
        peak_short: String::new(),
        hud_title: String::new(),
        hud_body: String::new(),
        goal_body: String::new(),
        results_title: String::new(),
        results_body: String::new(),
        unlock_text: String::new(),
        deadly_descent: false,
        warning: 0,
        time_of_day: 0,
        cost: 0,
        difficulty: 0,
        reward: 0,
        places: None,
        targets: Vec::new(),
        required: Vec::new(),
        unk_b683b553: Vec::new(),
        rivals: Vec::new(),
        forced: Vec::new(),
        ghost_drop: false,
        unk_89d02fa4: false,
        unk_12bccfb5: 0,
        unk_0b03fc19: None,
        unk_98e9ebcc: Vec::new(),
        custom_status,
        unk_links: [0; 3],
        peak_ref: 0,
        helicopter: 0,
        map_point: [0.0; 2],
        point: [0.0; 3],
    }
}

#[test]
fn a_wrapped_remainder_is_a_debit() {
    let mut values = UiValues::default();
    values.set_int(ui::EVENTS, 100);
    values.set_int(ui::EVENTS_PAID, 300);
    let (mut counters, mut prof) = (Counters::default(), profile());
    prof.add_credits(150 - prof.credits(), false);
    let spent = stat_of(&prof, "LifetimeSpending");
    let mut hub = Hub::new(&[], &values);
    assert_eq!(hub.rows, vec![ResultRow { post: 0, drop: 0, bracket: -1, earned: -200 }]);
    assert_eq!(hub.panels, [Panel::Events, Panel::Exit]);
    assert_eq!(hub.select(&mut values, &mut counters, &mut prof, true), Selected::PanelDone);
    assert_eq!(prof.credits(), 0, "the balance floors at 0");
    assert_eq!(stat_of(&prof, "LifetimeSpending") - spent, 200);
    assert_eq!(stat_of(&prof, "LifetimeEarnings"), 0);
    assert_eq!(values.int(ui::EVENTS), -100, "UI 3 + (−200)");
    assert_eq!(counters.events, (-200i32) as u32);
}
