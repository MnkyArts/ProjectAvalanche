use ssx_ridernet_proto::EntityId;
use ssx_ridernet_proto::liveevents::{BracketInfo, BracketPlayer};

pub const NONE: u32 = u32::MAX;

pub fn raw(score: Option<u32>) -> u32 {
    score.unwrap_or(NONE)
}

pub fn at_least(ascending: bool, a: u32, b: u32) -> bool {
    if b == NONE {
        true
    } else if a == NONE {
        false
    } else if ascending {
        a <= b
    } else {
        b <= a
    }
}

pub fn beats(ascending: bool, a: u32, b: u32) -> bool {
    if a == NONE {
        false
    } else if b == NONE {
        true
    } else if ascending {
        a < b
    } else {
        b < a
    }
}

pub fn bracket_of(ascending: bool, brackets: &[BracketInfo], score: u32) -> u32 {
    let Some(first) = brackets.first() else { return NONE };
    if score == NONE {
        return NONE;
    }
    if beats(ascending, score, raw(first.top.score)) {
        return 0;
    }
    let found = brackets
        .iter()
        .position(|b| at_least(ascending, raw(b.top.score), score) && at_least(ascending, score, raw(b.bottom.score)));
    count(found.unwrap_or(brackets.len()))
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(NONE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Next {
    pub bracket: u32,
    pub score: u32,
    pub earnings: u32,
}

impl Default for Next {
    fn default() -> Self {
        Next { bracket: 0, score: NONE, earnings: 0 }
    }
}

pub fn next(ascending: bool, brackets: &[BracketInfo], index: usize, best: u32, share: u32) -> Option<Next> {
    if index == 0 {
        return Some(Next { bracket: 0, score: best, earnings: share });
    }
    let above = brackets.get(index - 1)?;
    let bracket = bracket_of(ascending, brackets, raw(above.bottom.score));
    // PORT(choice): when the bracket above has no BTM score (0x8241C818 answers 0xFFFFFFFF) or its score falls between
    // brackets (the bracket count), the port shows no next bracket (the caller shows 0x8241D610's reset values: 0,
    // none, 0). The console indexed the list with that value (0x8241E048 stores it to +0x2B4, 0x8241E054…0x8241E060
    // `slwi` / `lwzx` without a bound: brackets[-1] or brackets[count]) and read whatever lay beside the vector.
    let b = brackets.get(usize::try_from(bracket).ok()?)?;
    Some(Next { bracket, score: raw(b.bottom.score), earnings: b.pot })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub score: u32,
    pub pot: u32,
    pub bracket: i32,
    pub account: Option<EntityId>,
}

fn row(p: &BracketPlayer, pot: u32, bracket: usize) -> Row {
    let name = p.name.as_ref().map(|n| n.as_str().to_owned()).unwrap_or_default();
    let bracket = i32::try_from(bracket).unwrap_or(i32::MAX);
    Row { name, score: raw(p.score), pot, bracket, account: p.account }
}

pub fn player_rows(brackets: &[BracketInfo], user_bracket: u32, best: u32, own_name: &str) -> Vec<Row> {
    let mut rows = Vec::with_capacity(brackets.len() + 2);
    if user_bracket == NONE {
        rows.extend(brackets.iter().enumerate().map(|(i, b)| row(&b.bottom, b.pot, i)));
        rows.push(Row { name: own_name.to_owned(), score: 0, pot: 0, bracket: -1, account: None });
        return rows;
    }
    let mut placed = false;
    for (i, b) in brackets.iter().enumerate() {
        if usize::try_from(user_bracket).is_ok_and(|u| u == i) {
            if i == 0 && best != raw(b.top.score) {
                rows.push(row(&b.top, b.pot, i));
            }
            let index = i32::try_from(i).unwrap_or(i32::MAX);
            rows.push(Row { name: own_name.to_owned(), score: best, pot: b.pot, bracket: index, account: None });
            placed = true;
        } else {
            rows.push(row(if placed { &b.top } else { &b.bottom }, b.pot, i));
        }
    }
    rows
}

pub fn ladder(brackets: &[BracketInfo]) -> Vec<Row> {
    brackets.iter().enumerate().map(|(i, b)| row(&b.bottom, b.pot, i)).collect()
}

pub fn projected(ascending: bool, ladder: &[Row], current: u32) -> u32 {
    let n = ladder.iter().take_while(|r| if ascending { r.score <= current } else { current <= r.score }).count();
    count(n)
}

pub fn leader(ascending: bool, brackets: &[BracketInfo], best: u32) -> Option<&BracketPlayer> {
    let first = brackets.first()?;
    if best == NONE {
        return brackets.last().map(|b| &b.bottom);
    }
    let mut leader = &first.top;
    for b in brackets {
        if at_least(ascending, best, raw(b.bottom.score)) && !beats(ascending, best, raw(b.top.score)) {
            break;
        }
        leader = &b.bottom;
    }
    Some(leader)
}
