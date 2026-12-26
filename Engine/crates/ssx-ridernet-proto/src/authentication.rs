use crate::command::define_command;
use crate::common::Empty;

pub const TIMEOUT_MS: u32 = 10_000;

define_command! {
    Logout: Authentication "authentication", 0x46 "logout",
    Empty => Empty,
    request 64, response 64, timeout TIMEOUT_MS
}
