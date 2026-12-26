use super::posts::PassedRow;
use super::rows::{KIND_FRIEND, KIND_OWN, Row, sort_rows};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passed {
    pub row: Row,
    pub place: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub enabled: bool,
    pub gained: i32,
    pub credits: i32,
    pub total: i64,
    pub passed: Vec<Passed>,
    pub friends_passed: u32,
    pub rows: Option<Vec<Row>>,
    pub with_places: bool,
}

impl Outcome {
    pub fn passed_rows(&self) -> Vec<PassedRow> {
        self.passed.iter().map(|p| PassedRow { kind: p.row.kind, entity: p.row.entity }).collect()
    }
}

pub fn old_is_better(ascending: bool, new: u32, old: u32) -> bool {
    if old == u32::MAX {
        return false;
    }
    if new == u32::MAX {
        return true;
    }
    if ascending { old < new } else { new < old }
}

pub fn leaderboard_reward(event_type: i64, mut rows: Vec<Row>, run: Row, ascending: bool, per_place: i32) -> Outcome {
    if !matches!(event_type, 0..=2 | 4..=7) {
        return Outcome::default();
    }
    let mut out = Outcome { enabled: true, ..Outcome::default() };
    let old_place = match rows.iter().position(|r| r.kind == KIND_OWN) {
        Some(k) if old_is_better(ascending, run.value, rows[k].value) => None,
        Some(k) => {
            rows.remove(k);
            Some(k)
        }
        None => Some(rows.len()),
    };
    let Some(old_place) = old_place else {
        out.rows = Some(rows);
        return out;
    };
    rows.push(run);
    sort_rows(&mut rows, ascending, true);
    let new_place = rows.iter().position(|r| r.kind == KIND_OWN).unwrap_or(rows.len());
    let gained = old_place as i64 - new_place as i64;
    out.gained = gained as i32;
    if gained > 0 {
        out.total = i64::from(per_place) * i64::from(out.gained);
        out.credits = out.total as i32;
        out.with_places = true;
        for (place, row) in rows.iter().enumerate().take(old_place + 1).skip(new_place + 1) {
            out.friends_passed += u32::from(row.kind == KIND_FRIEND);
            out.passed.push(Passed { row: row.clone(), place: place as u32 });
        }
    }
    out.rows = Some(rows);
    out
}
