use std::sync::{Mutex, PoisonError};

use ssx_ridernet_proto::{Online, Switch};

use super::notifications::Notifications;

pub fn client_build(executable: ssx_physics::executable::Executable) -> ssx_ridernet_proto::build::ClientBuild {
    use ssx_physics::executable::{TITLE_UPDATE_1_02, TITLE_UPDATE_3_02};
    use ssx_ridernet_proto::build::ClientBuild;
    match executable.title_update {
        Some(TITLE_UPDATE_3_02) => ClientBuild::Tu302,
        Some(TITLE_UPDATE_1_02) => ClientBuild::Tu102,
        _ => ClientBuild::Disc,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Session {
    NotSignedIn,
    SignedIn { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignInFailure {
    Cancelled,
    Denied(String),
    TimedOut,
    Unreachable(String),
    NoBrowser(String),
    Failed(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    SignedOut,
    Connecting,
    Connected,
    Unreachable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Account {
    #[default]
    Asking,
    Known,
    NotAnswered,
    Suspended,
}

pub trait RiderNet: Send {
    fn online(&mut self) -> &mut dyn Online;
    fn entered(&mut self) -> Session;
    fn can_sign_in(&self) -> bool;
    fn begin_sign_in(&mut self) -> Result<(), SignInFailure>;
    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>>;
    fn cancel_sign_in(&mut self);
    fn link(&self) -> Link;
    fn connect(&mut self);
    fn frame(&mut self);
    fn notifications(&self) -> &Notifications {
        Notifications::none()
    }
    fn me(&self) -> Option<&ssx_ridernet_proto::session::SessionUser> {
        None
    }
    fn account(&self) -> Account {
        if self.me().is_some() { Account::Known } else { Account::Asking }
    }
    fn suspension(&self) -> Option<&ssx_ridernet_proto::Suspension> {
        None
    }
    fn client_config(&self) -> Option<&ssx_ridernet_proto::util::ClientConfig> {
        None
    }
    fn reset_client_config(&mut self) {}
    fn take_notes(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn datagrams(&self) -> Box<dyn ssx_ridernet_proto::bigworld::Datagrams> {
        Box::new(ssx_ridernet_proto::bigworld::NoDatagrams)
    }
}

#[derive(Debug, Default)]
pub struct NoRiderNet {
    online: Switch,
}

impl RiderNet for NoRiderNet {
    fn online(&mut self) -> &mut dyn Online {
        &mut self.online
    }

    fn entered(&mut self) -> Session {
        Session::NotSignedIn
    }

    fn can_sign_in(&self) -> bool {
        false
    }

    fn begin_sign_in(&mut self) -> Result<(), SignInFailure> {
        Err(SignInFailure::Failed("this program has no RiderNet sign-in".into()))
    }

    fn poll_sign_in(&mut self) -> Option<Result<Session, SignInFailure>> {
        None
    }

    fn cancel_sign_in(&mut self) {}

    fn link(&self) -> Link {
        Link::SignedOut
    }

    fn connect(&mut self) {}

    fn frame(&mut self) {}
}

pub struct Held(Mutex<Box<dyn RiderNet>>);

impl Held {
    pub fn new(ridernet: Box<dyn RiderNet>) -> Self {
        Self(Mutex::new(ridernet))
    }

    pub fn get(&mut self) -> &mut dyn RiderNet {
        &mut **self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Default for Held {
    fn default() -> Self {
        Self::new(Box::new(NoRiderNet::default()))
    }
}
