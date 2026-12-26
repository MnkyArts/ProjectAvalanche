pub mod board;
pub mod feed_list;
pub mod fetch;
pub mod ghost_cache;
pub mod ghost_fetch;
pub mod numbers;
pub mod passed;
pub mod posts;
pub mod report;
pub mod restart;
pub mod results;
pub mod rows;
pub mod upload;

#[cfg(test)]
mod tests;

use std::fmt;

use ssx_ridernet_proto::{EncodeError, OnlineError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Online(OnlineError),
    Unsendable(String),
}

impl Failure {
    pub(crate) fn answer(why: impl fmt::Display) -> Self {
        Self::Online(OnlineError::InvalidAnswer(why.to_string()))
    }
}

impl From<OnlineError> for Failure {
    fn from(error: OnlineError) -> Self {
        Self::Online(error)
    }
}

impl From<EncodeError> for Failure {
    fn from(error: EncodeError) -> Self {
        Self::Unsendable(error.to_string())
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Online(error) => write!(f, "{error}"),
            Self::Unsendable(why) => write!(f, "not sent: {why}"),
        }
    }
}
