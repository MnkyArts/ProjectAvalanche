use std::collections::BTreeSet;

use ssx_ridernet_proto::{DropKey, EntityId};

use super::board::{Boards, Entry};
use crate::game::friends::lists::{Lists, Names};
use crate::game::friends::sort::sort;

pub const KIND_FRIEND: u32 = 1;
pub const KIND_OWN: u32 = 2;
pub const KIND_GHOST: u32 = 3;
pub const GHOST_TYPE_FRIEND: i32 = 1;
pub const GHOST_TYPE_OWN: i32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: u32,
    pub entity: u64,
    pub ghost_type: i32,
    pub ghost: i32,
    pub value: u32,
    pub modified: u32,
    pub wall: u32,
    pub name: String,
    pub picture: String,
}

impl Row {
    pub fn new(kind: u32) -> Self {
        Row {
            kind,
            entity: 0,
            ghost_type: 0,
            ghost: -1,
            value: u32::MAX,
            modified: 0,
            wall: u32::MAX,
            name: String::new(),
            picture: String::new(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct FriendSource<'a> {
    pub lists: &'a Lists,
    pub names: &'a Names,
    pub hidden: &'a BTreeSet<u64>,
    pub controller: i64,
    pub own: Option<EntityId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnBest {
    pub value: u32,
    pub modified: u32,
    pub key: u64,
    pub name: String,
    pub picture: String,
    pub ghost: Option<(u32, i32)>,
}

pub fn own_key(name: &str) -> u64 {
    u64::from(ssx_formats::attrib::fnv1(name.as_bytes()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    pub own: bool,
    pub friends: bool,
    pub all: bool,
}

pub fn board_entities(lists: &Lists, own: Option<EntityId>) -> Vec<EntityId> {
    let mut ids: Vec<EntityId> = lists.friends.iter().flatten().map(|m| m.entity).chain(own).collect();
    ids.sort();
    ids.dedup();
    ids
}

pub fn row_less(a: &Row, b: &Row, ascending: bool, own_wins_ties: bool) -> bool {
    if a.value == b.value {
        return if own_wins_ties { a.kind == KIND_OWN } else { a.kind != KIND_OWN };
    }
    if a.value == u32::MAX {
        return false;
    }
    if b.value == u32::MAX {
        return true;
    }
    if ascending { a.value < b.value } else { b.value < a.value }
}

// PORT(choice): the sort's partition walks are bounded by the slice (friends::sort); with the tie word 0 two rows of one
// value that are not the player's are each "less" than the other, so the console's unguarded walks of a range of more
// than 28 rows could run past it; the port's stop at the range's ends.
pub fn sort_rows(rows: &mut [Row], ascending: bool, own_wins_ties: bool) {
    sort(rows, |a, b| row_less(a, b, ascending, own_wins_ties));
}

fn sorted_entries(entries: &[Entry], ascending: bool) -> Vec<Entry> {
    let mut out = entries.to_vec();
    sort(&mut out, |x, prev| {
        if x.value == u32::MAX {
            false
        } else if prev.value == u32::MAX {
            true
        } else if ascending {
            x.value < prev.value
        } else {
            prev.value < x.value
        }
    });
    out
}

fn friend_rows(boards: &Boards, drop: DropKey, src: &FriendSource, all: bool, ascending: bool, out: &mut Vec<Row>) {
    let Some(entries) = boards.entries(drop) else { return };
    let own = src.own.map_or(0, EntityId::get);
    for e in sorted_entries(entries, ascending) {
        if e.entity == own {
            continue;
        }
        let skip = src.hidden.contains(&e.entity) || !src.lists.is_friend(e.entity);
        if !all && skip {
            continue;
        }
        let name = src.names.get(e.entity).unwrap_or("").to_owned();
        out.push(Row {
            kind: KIND_FRIEND,
            entity: e.entity,
            ghost_type: GHOST_TYPE_FRIEND,
            ghost: e.ghost,
            value: e.value,
            modified: e.modified,
            wall: e.wall,
            picture: format!("img://gamerpic://{}_{name}_0.dds", src.controller as u32),
            name,
        });
    }
}

fn own_row(best: &OwnBest) -> Row {
    let ghost = best.ghost.filter(|&(value, id)| value == best.value && id != -1);
    Row {
        kind: KIND_OWN,
        entity: best.key,
        ghost_type: ghost.map_or(0, |_| GHOST_TYPE_OWN),
        ghost: ghost.map_or(-1, |(_, id)| id),
        value: best.value,
        modified: best.modified,
        wall: u32::MAX,
        name: best.name.clone(),
        picture: best.picture.clone(),
    }
}

pub fn build(
    ghosts: Vec<Row>,
    boards: &Boards,
    drop: DropKey,
    friends: Option<&FriendSource>,
    own: Option<&OwnBest>,
    take: Take,
    ascending: bool,
) -> Vec<Row> {
    let mut rows = ghosts;
    if take.friends
        && let Some(src) = friends
    {
        friend_rows(boards, drop, src, take.all, ascending, &mut rows);
    }
    if take.own
        && let Some(best) = own
    {
        rows.push(own_row(best));
    }
    sort_rows(&mut rows, ascending, true);
    rows
}

pub fn fallback(rows: &[Row]) -> Option<&Row> {
    let at = match rows.iter().position(|r| r.kind == KIND_OWN) {
        Some(0) => 0,
        Some(k) => k - 1,
        None => rows.len().checked_sub(1)?,
    };
    rows.get(at)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub row: Option<Row>,
    pub clear_friend: bool,
}

pub fn rival_pick(rows: &[Row], drop: DropKey, challenged: u32, friend: u64) -> Pick {
    if challenged == drop.0 {
        let row = rows.iter().find(|r| r.kind == KIND_FRIEND && r.entity == friend).or_else(|| fallback(rows));
        Pick { row: row.cloned(), clear_friend: false }
    } else {
        Pick { row: fallback(rows).cloned(), clear_friend: true }
    }
}

pub fn ghost_request(row: &Row) -> Option<(i32, i32)> {
    (row.ghost_type != 0 && row.ghost != -1).then_some((row.ghost_type, row.ghost))
}
