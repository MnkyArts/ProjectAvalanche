use ssx_ridernet_proto::liveevents::BracketInfo;

use super::brackets::{NONE, bracket_of};
use super::cache::Entry;
use crate::game::friends::lists::Names;
use crate::game::loc::Localization;
use crate::game::value_names::ui_key;
use crate::game::values::{FriendRow, UiValue, UiValues};

pub const TOP_FRIENDS: u16 = ui_key("LIVEEVENT_TopFriendsList");

pub const ROW_BRACKETS: u32 = 6;

pub fn publish(
    values: &mut UiValues,
    loc: &mut Localization,
    names: &Names,
    record: &Entry,
    brackets: Option<&[BracketInfo]>,
) {
    let controller = values.int(crate::game::fe::pads::USER_CONTROLLER_ID) as u32;
    let kind = super::run::score_kind(record.score) as u32;
    let mut rows = Vec::with_capacity(record.friends.len());
    for (&author, &value) in &record.friends {
        let name = names.get(author.get()).unwrap_or("");
        let mut row = FriendRow {
            icon: format!("img://gamerpic://{controller}_{name}_0.dds"),
            name: name.to_string(),
            value,
            score: crate::game::fe::globe::rival_value(loc, kind, value, false),
            ..FriendRow::default()
        };
        if let Some(b) = brackets {
            let index = bracket_of(record.ascending, b, value);
            if index < ROW_BRACKETS {
                row.bracket = index as i32;
            }
        }
        rows.push(row);
    }
    let ascending = record.ascending;
    rows.sort_by(|a, b| match (a.value == NONE, b.value == NONE) {
        (true, true) => std::cmp::Ordering::Equal,
        (true, false) => std::cmp::Ordering::Greater,
        (false, true) => std::cmp::Ordering::Less,
        (false, false) if ascending => a.value.cmp(&b.value),
        (false, false) => b.value.cmp(&a.value),
    });
    values.set(TOP_FRIENDS, UiValue::Friends(rows));
}
