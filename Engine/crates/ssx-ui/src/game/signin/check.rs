#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub user: u32,
    pub skip_dime: bool,
    pub config: bool,
    pub apply_tuning: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Config { byte: bool },
    Dime,
    DimeSkipped,
    Tuning,
    Dlc,
    DropDb,
    End { result: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Load,
    LoadDue,
    DlcArmed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub flags: Flags,
    pub state: u32,
    pub config_status: u32,
    pub dlc_status: u32,
    pub first: bool,
    pub done: bool,
    pub job: Option<(super::login::ConnectJob, u64)>,
}

impl Check {
    pub fn new(flags: Flags, first: bool) -> Self {
        Check { flags, state: 0, config_status: 0, dlc_status: 0, first, done: false, job: None }
    }

    pub fn step(&mut self, status: i32) -> Option<Request> {
        if self.done {
            return None;
        }
        match self.state {
            0 if self.first => {
                self.state = 1;
                Some(Request::Config { byte: self.flags.config })
            }
            0 => {
                self.state = 9;
                self.config_status = u32::from(status < super::CONNECTED);
                None
            }
            2 if !self.flags.skip_dime => {
                self.state = 3;
                Some(Request::Dime)
            }
            2 => {
                self.state = 4;
                Some(Request::DimeSkipped)
            }
            4 => {
                self.state = 5;
                Some(Request::Tuning)
            }
            6 => {
                self.state = 7;
                Some(Request::Dlc)
            }
            8 => {
                self.state = 9;
                Some(Request::DropDb)
            }
            9 => {
                self.done = true;
                let result = u32::from(self.config_status != 0 || self.dlc_status != 0);
                Some(Request::End { result })
            }
            _ => None,
        }
    }

    pub fn on_config(&mut self, status: u32) {
        self.config_status = status;
        self.state += 1;
    }

    pub fn on_dlc(&mut self, status: u32) {
        self.dlc_status = status;
        self.state += 1;
    }

    pub fn on_answer(&mut self) {
        self.state += 1;
    }
}
