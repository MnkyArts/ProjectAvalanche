use ssx_ridernet_proto::liveevents::BracketInfo;

use super::{LiveEvents, brackets, ui};
use crate::game::values::{UiValue, UiValues};

pub fn publish_rows(values: &mut UiValues, list: &[BracketInfo], user_bracket: u32, best: u32, own_name: &str) {
    let rows = brackets::player_rows(list, user_bracket, best, own_name);
    values.set(ui::BRACKET_PLAYER_SCORE, UiValue::BracketRows(rows));
    values.set(ui::IN_GAME_LEADERBOARD_BRACKETS, UiValue::BracketRows(brackets::ladder(list)));
}

impl LiveEvents {
    pub fn projected_bracket(&self, values: &mut UiValues, current: u32) {
        let ascending = self.record.as_ref().is_some_and(|r| r.ascending);
        let n = brackets::projected(ascending, values.bracket_rows(ui::IN_GAME_LEADERBOARD_BRACKETS), current);
        values.set_int(ui::PROJECTED_BRACKET, n as i32);
    }
}
