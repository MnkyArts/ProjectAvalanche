use super::check::{self, Check};
use super::{CONNECTED, Flags, Inputs, LOGGED_IN, Request, SignInOp};

fn online(status: i32) -> Inputs {
    Inputs { xam: 2, live: true, status, ..Inputs::default() }
}

fn offline() -> Inputs {
    Inputs { xam: 1, live: false, status: 0, ..Inputs::default() }
}

fn end(op: &mut SignInOp, i: &Inputs) -> (u32, u32) {
    for n in 1..=20 {
        for r in op.update(i) {
            if let Request::End { result } = r {
                return (n, result);
            }
        }
    }
    panic!("no end: {op:?}");
}

#[test]
fn offline_every_creator_ends_at_step_2_with_result_2() {
    for flags in [Flags::boot(0, false), Flags::start_sign_in(0), Flags::results(0, false, true)] {
        let mut op = SignInOp::new(flags);
        assert!(op.update(&offline()).is_empty(), "{flags:?}");
        assert_eq!((op.state, op.result), (10, 2));
        assert_eq!(op.update(&offline()), [Request::End { result: 2 }]);
        assert!(op.done && op.update(&offline()).is_empty());
    }
}

#[test]
fn the_boot_op_connected_runs_its_ten_steps() {
    let mut op = SignInOp::new(Flags::boot(3, true));
    let i = online(CONNECTED);
    let first = op.update(&i);
    assert_eq!(first.len(), 1);
    let Request::Check(flags) = first[0] else { panic!("{first:?}") };
    assert_eq!((op.state, op.result, op.store_passed), (3, 0, true));
    assert_eq!(flags, check::Flags { user: 3, skip_dime: false, config: false, apply_tuning: false });
    assert_eq!(op.on_check(0, &i), [Request::Login]);
    assert_eq!(op.state, 4);
    let logged = online(LOGGED_IN);
    assert_eq!(op.on_login(0, 1, &logged), [Request::Entitlements, Request::Lists]);
    assert_eq!((op.state, op.pass_wanted), (6, false));
    assert_eq!(op.on_lists(&logged), [Request::Boards { wait: true }, Request::ListsTaken]);
    assert_eq!(op.on_boards(&logged), [Request::Events]);
    assert_eq!(op.state, 8);
    assert!(op.update(&logged).is_empty() && op.state == 8, "waits for +0x9C3E9");
    let answered = Inputs { events_answered: true, ..logged };
    assert_eq!(op.update(&answered), [Request::Sync]);
    assert!(op.on_sync(&answered).is_empty());
    assert_eq!(op.state, 10);
    assert_eq!(op.update(&answered), [Request::End { result: 0 }]);
}

#[test]
fn step_1_of_the_boot_op_fails_with_onln_seen_and_live_not_signed_in() {
    let i = Inputs { xam: 1, live: true, status: 0, ..Inputs::default() };
    let mut op = SignInOp::new(Flags::boot(0, true));
    assert!(op.update(&i).is_empty());
    assert_eq!((op.state, op.result), (10, 1));
    let mut op = SignInOp::new(Flags::boot(0, false));
    assert!(op.update(&i).is_empty());
    assert_eq!((op.state, op.result), (10, 2));
}

#[test]
fn step_1_without_its_first_branch_asks_for_the_sign_in_ui_and_its_failure_gives_2() {
    let i = Inputs { xam: 1, live: true, status: 0, ..Inputs::default() };
    let mut op = SignInOp::new(Flags::start_sign_in(0));
    assert_eq!(op.update(&i), [Request::SaveJob]);
    assert!(op.waits());
    assert!(op.on_save_job(1, &i).is_empty());
    assert_eq!((op.state, op.result), (10, 2));
}

#[test]
fn logged_in_step_4_ends_with_0_unless_go_on() {
    let i = online(LOGGED_IN);
    let mut op = SignInOp::new(Flags::start_sign_in(0));
    let Request::Check(_) = op.update(&i)[0] else { panic!() };
    assert!(op.on_check(0, &i).is_empty());
    assert_eq!((op.state, op.result), (10, 0));
    let mut op = SignInOp::new(Flags::results(0, true, true));
    let Request::Check(flags) = op.update(&i)[0] else { panic!() };
    assert!(flags.skip_dime && flags.config);
    assert_eq!(op.on_check(0, &i), [Request::Entitlements, Request::Lists]);
    assert_eq!(op.on_lists(&i), [Request::Boards { wait: true }, Request::ListsTaken]);
    assert_eq!(op.on_boards(&i), [Request::Events]);
    assert_eq!(end(&mut op, &i), (2, 0));
}

#[test]
fn a_failed_check_ends_after_the_countdown_with_the_live_bit() {
    let i = online(CONNECTED);
    let mut op = SignInOp::new(Flags::boot(0, true));
    let _ = op.update(&i);
    assert!(op.on_check(1, &i).is_empty());
    assert_eq!((op.state, op.result, op.countdown), (10, 1, 10));
    assert_eq!(end(&mut op, &i), (11, 1));
}

#[test]
fn a_failed_login_gives_4_for_status_6_else_1_and_state_8_needs_the_login() {
    for (status, result) in [(6, 4), (1, 1)] {
        let i = online(CONNECTED);
        let mut op = SignInOp::new(Flags::boot(0, true));
        let _ = op.update(&i);
        let _ = op.on_check(0, &i);
        assert!(op.on_login(status, 0, &i).is_empty());
        assert_eq!((op.state, op.result), (10, result));
    }
    let i = Inputs { pass: true, ..online(LOGGED_IN) };
    let mut op = SignInOp::new(Flags::boot(0, true));
    let _ = op.update(&i);
    let _ = op.on_check(0, &online(CONNECTED));
    assert_eq!(op.on_login(0, 4, &i), [Request::Entitlements, Request::Lists], "the pass held");
    assert!(op.pass_wanted, "a word 3 to 6");
    let _ = op.on_lists(&i);
    let _ = op.on_boards(&i);
    assert_eq!(end(&mut op, &online(CONNECTED)), (2, 1), "the link lost at state 8");
}

#[test]
fn step_5_waits_for_the_pass_only_when_wanted_and_not_held() {
    let i = online(CONNECTED);
    let mut op = SignInOp::new(Flags::boot(0, true));
    let _ = op.update(&i);
    let _ = op.on_check(0, &i);
    assert_eq!(op.on_login(0, 3, &i), [Request::Entitlements, Request::PassMessage]);
    assert_eq!(op.on_pass_reply(&i), [Request::Lists]);
}

#[test]
fn the_check_fetches_the_configuration_only_first_since_the_reset() {
    let flags = check::Flags { user: 0, skip_dime: false, config: false, apply_tuning: true };
    let mut c = Check::new(flags, true);
    assert_eq!(c.step(0), Some(check::Request::Config { byte: false }));
    assert_eq!(c.step(0), None, "waits for the fetch");
    c.on_config(0);
    assert_eq!(c.step(0), Some(check::Request::Dime));
    c.on_answer();
    assert_eq!(c.step(0), Some(check::Request::Tuning));
    c.on_answer();
    assert_eq!(c.step(0), Some(check::Request::Dlc));
    c.on_dlc(0);
    assert_eq!(c.step(0), Some(check::Request::DropDb));
    assert_eq!(c.step(0), Some(check::Request::End { result: 0 }));
    assert!(c.done && c.step(0).is_none());
    for (status, result) in [(0, 1), (3, 1), (4, 0), (6, 0)] {
        let mut c = Check::new(flags, false);
        assert_eq!(c.step(status), None);
        assert_eq!(c.step(status), Some(check::Request::End { result }), "status {status}");
    }
    let mut c = Check::new(check::Flags { skip_dime: true, ..flags }, true);
    let _ = c.step(0);
    c.on_config(5);
    assert_eq!(c.step(0), Some(check::Request::DimeSkipped));
    assert_eq!(c.state, 4);
    c.state = 9;
    assert_eq!(c.step(0), Some(check::Request::End { result: 1 }), "a failed fetch");
}
