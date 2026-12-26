pub mod check;
pub mod feed;
#[cfg(test)]
mod feed_tests;
pub mod glue;
#[cfg(test)]
mod glue_tests;
pub mod login;
#[cfg(test)]
mod login_tests;
pub mod online;
pub mod reconnect;
pub mod status;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub user: u32,
    pub go_on_logged_in: bool,
    pub skip_dime: bool,
    pub skip_lists: bool,
    pub end_before_events: bool,
    pub skip_store_check: bool,
    pub short_login: bool,
    pub step1_first: bool,
    pub wait_boards: bool,
    pub step1_word: u32,
}

impl Flags {
    pub fn boot(user: u32, onln: bool) -> Self {
        Flags { user, step1_first: true, wait_boards: true, step1_word: if onln { 1 } else { 2 }, ..Flags::default() }
    }

    pub fn start_sign_in(user: u32) -> Self {
        Flags { user, skip_store_check: true, wait_boards: true, ..Flags::default() }
    }

    pub fn feed(user: u32) -> Self {
        Flags {
            user,
            go_on_logged_in: true,
            skip_dime: false,
            skip_lists: true,
            end_before_events: false,
            skip_store_check: true,
            short_login: true,
            step1_first: true,
            wait_boards: true,
            step1_word: 0,
        }
    }

    pub fn results(user: u32, new_friends: bool, results_1bc_clear: bool) -> Self {
        Flags {
            user,
            go_on_logged_in: new_friends,
            skip_dime: true,
            end_before_events: true,
            skip_store_check: true,
            short_login: true,
            step1_first: results_1bc_clear,
            wait_boards: true,
            ..Flags::default()
        }
    }
}

pub const LOGGED_IN: i32 = 6;
pub const CONNECTED: i32 = 4;

pub fn failure_text(result: u32, xam: u32, ea_server_not_available: bool) -> &'static str {
    match (xam, result) {
        (2, 3) => "TXT_PARENTAL_CONTROL_ENABLED",
        (2, 4) => "TXT_ONLINE_REQUIRED",
        (2, _) if ea_server_not_available => "TXT_FAIL_LOGIN_SERVER_NOT_AVAILABLE",
        (2, _) => "TXT_ONLINE_REQUIRED",
        (_, 2) => "TXT_NOT_SIGN_IN_TO_FIRST_PARTY_NETWORK",
        _ => "TXT_FAILED_SIGN_IN_TO_FIRST_PARTY_NETWORK",
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    pub xam: u32,
    pub live: bool,
    pub status: i32,
    pub events_answered: bool,
    pub store_flag: bool,
    pub pass: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    SaveJob,
    StoreMessage,
    Check(check::Flags),
    ShortLogin,
    Login,
    Entitlements,
    PassMessage,
    Lists,
    ListsTaken,
    Boards { wait: bool },
    Events,
    Sync,
    End { result: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignInOp {
    pub flags: Flags,
    pub state: u32,
    pub result: u32,
    pub pass_wanted: bool,
    pub store_passed: bool,
    pub countdown: u32,
    pub done: bool,
    out: Vec<Request>,
}

impl SignInOp {
    pub fn new(flags: Flags) -> Self {
        SignInOp {
            flags,
            state: 0,
            result: 0,
            pass_wanted: false,
            store_passed: false,
            countdown: 0,
            done: false,
            out: Vec::new(),
        }
    }

    pub fn waits(&self) -> bool {
        !self.done && !matches!(self.state, 0 | 8 | 10)
    }

    fn take(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.out)
    }

    fn end_with(&mut self, result: u32) {
        self.state = 10;
        self.result = result;
    }
}

impl SignInOp {
    pub fn update(&mut self, i: &Inputs) -> Vec<Request> {
        if self.done {
            return Vec::new();
        }
        match self.state {
            10 if self.countdown > 0 => self.countdown -= 1,
            0 => self.dispatch(i),
            8 => {
                if i.status < LOGGED_IN {
                    self.end_with(1);
                } else if self.flags.end_before_events {
                    self.end_with(0);
                } else if i.events_answered {
                    self.dispatch(i);
                }
            }
            10 => {
                self.out.push(Request::End { result: self.result });
                self.done = true;
            }
            _ => {}
        }
        self.take()
    }

    fn dispatch(&mut self, i: &Inputs) {
        self.state = (self.state + 1).min(10);
        match self.state {
            1 => self.step1(i),
            2 => self.step2(i),
            3 => self.step3(i),
            4 => self.step4(i),
            5 => self.step5(i),
            6 => self.step6(i),
            7 => self.step7(i),
            8 => self.out.push(Request::Events),
            9 => self.out.push(Request::Sync),
            _ => {}
        }
    }

    fn step1(&mut self, i: &Inputs) {
        let (xam, live) = (i.xam, i.live);
        if self.flags.step1_first {
            if live && self.flags.step1_word == 1 && xam != 2 {
                self.result = 1;
                return self.dispatch(i);
            }
            if !(xam == 2 && live) {
                self.result = 2;
                return self.dispatch(i);
            }
        }
        if live {
            if xam != 2 && !self.flags.step1_first {
                self.out.push(Request::SaveJob);
                return;
            }
            return self.dispatch(i);
        }
        self.result = 2;
        self.dispatch(i);
    }

    pub fn on_save_job(&mut self, status: u32, i: &Inputs) -> Vec<Request> {
        if status != 0 || i.xam != 2 {
            self.result = 2;
        }
        self.dispatch(i);
        self.take()
    }

    fn step2(&mut self, i: &Inputs) {
        if i.store_flag && !self.flags.skip_store_check {
            self.out.push(Request::StoreMessage);
            return;
        }
        self.after_store(i);
    }

    fn after_store(&mut self, i: &Inputs) {
        self.store_passed = true;
        match self.result {
            0 => self.dispatch(i),
            _ => self.state = 10,
        }
    }

    pub fn on_store_reply(&mut self, i: &Inputs) -> Vec<Request> {
        self.after_store(i);
        self.take()
    }

    fn step3(&mut self, i: &Inputs) {
        let flags = check::Flags {
            user: self.flags.user,
            skip_dime: self.flags.skip_dime,
            config: !i.live || self.flags.short_login,
            apply_tuning: false,
        };
        self.out.push(Request::Check(flags));
    }

    pub fn on_check(&mut self, status: u32, i: &Inputs) -> Vec<Request> {
        if status == 0 && i.live {
            self.dispatch(i);
        } else {
            self.end_with(u32::from(i.live));
            self.countdown = 10;
        }
        self.take()
    }

    fn step4(&mut self, i: &Inputs) {
        if i.status < LOGGED_IN {
            self.out.push(if self.flags.short_login { Request::ShortLogin } else { Request::Login });
        } else if self.flags.go_on_logged_in {
            self.out.push(Request::Entitlements);
            self.dispatch(i);
        } else {
            self.end_with(0);
        }
    }

    pub fn on_short_login(&mut self, status: u32, i: &Inputs) -> Vec<Request> {
        if status != 0 {
            self.end_with(1);
        } else {
            self.out.push(Request::Entitlements);
            self.dispatch(i);
        }
        self.take()
    }

    pub fn on_login(&mut self, status: u32, word: u32, i: &Inputs) -> Vec<Request> {
        if status == 0 {
            self.pass_wanted = matches!(word, 3..=6);
            self.out.push(Request::Entitlements);
            self.dispatch(i);
        } else {
            self.end_with(if status == 6 { 4 } else { 1 });
        }
        self.take()
    }

    fn step5(&mut self, i: &Inputs) {
        if self.pass_wanted && !i.pass {
            self.out.push(Request::PassMessage);
            return;
        }
        self.dispatch(i);
    }

    pub fn on_pass_reply(&mut self, i: &Inputs) -> Vec<Request> {
        self.dispatch(i);
        self.take()
    }

    fn step6(&mut self, i: &Inputs) {
        if self.flags.skip_lists {
            self.dispatch(i);
            self.out.push(Request::ListsTaken);
            return;
        }
        self.out.push(Request::Lists);
    }

    pub fn on_lists(&mut self, i: &Inputs) -> Vec<Request> {
        self.dispatch(i);
        self.out.push(Request::ListsTaken);
        self.take()
    }

    fn step7(&mut self, i: &Inputs) {
        self.out.push(Request::Boards { wait: self.flags.wait_boards });
        if !self.flags.wait_boards {
            self.dispatch(i);
        }
    }

    pub fn on_boards(&mut self, i: &Inputs) -> Vec<Request> {
        self.dispatch(i);
        self.take()
    }

    pub fn on_sync(&mut self, i: &Inputs) -> Vec<Request> {
        self.dispatch(i);
        self.take()
    }
}
