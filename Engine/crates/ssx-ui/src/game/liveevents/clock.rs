use crate::game::loc::Localization;

pub fn remaining_ms(ends_at: u32, now: u32) -> u32 {
    if now < ends_at { (ends_at - now).wrapping_mul(1000) } else { 0 }
}

pub fn state(remaining: u32, duration: u32) -> i32 {
    let ratio = remaining as f32 / duration as f32;
    if ratio > 0.2 {
        3
    } else if ratio > 0.05 {
        2
    } else if ratio > 0.0 {
        1
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Short,
    Both,
}

const MS_WEEK: u32 = 604_800_000;
const MS_DAY: u32 = 86_400_000;
const MS_HOUR: u32 = 3_600_000;
const MS_MINUTE: u32 = 60_000;

pub fn countdown(loc: &mut Localization, remaining: u32, style: Style) -> String {
    let weeks = remaining / MS_WEEK;
    let rest = remaining % MS_WEEK;
    let days = rest / MS_DAY;
    let rest = rest % MS_DAY;
    let hours = rest / MS_HOUR;
    let rest = rest % MS_HOUR;
    let minutes = rest / MS_MINUTE;
    let seconds = (rest % MS_MINUTE) / 1000;
    let (first, first_key, second, second_key) = if weeks >= 1 {
        (weeks, "TXT_LE_RESULTS_TIME_W_SHORT_LOW", days, "TXT_LE_RESULTS_TIME_D_SHORT_LOW")
    } else if days >= 1 {
        (days, "TXT_LE_RESULTS_TIME_D_SHORT_LOW", weeks, "TXT_LE_RESULTS_TIME_H_SHORT_LOW")
    } else if hours >= 1 {
        (hours, "TXT_LE_RESULTS_TIME_H_SHORT_LOW", minutes, "TXT_LE_RESULTS_TIME_M_SHORT_LOW")
    } else {
        (minutes, "TXT_LE_RESULTS_TIME_M_SHORT_LOW", seconds, "TXT_LE_RESULTS_TIME_S_SHORT_LOW")
    };
    let first_label = loc.text(first_key);
    match style {
        Style::Both => {
            let second_label = loc.text(second_key);
            format!("{first}{first_label} {second}{second_label}")
        }
        Style::Short => format!("{first}{first_label}"),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    sent_at: Option<u64>,
    pub estimate: Option<i32>,
    answered_at: Option<u64>,
}

impl Timing {
    pub fn sent(&mut self, clock_ms: u64) {
        self.sent_at = Some(clock_ms);
    }

    pub fn answered(&mut self, remaining_ms: u32, clock_ms: u64) {
        let elapsed = self.sent_at.map_or(0, |at| clock_ms.saturating_sub(at));
        let half = (elapsed as u32) / 2;
        self.estimate = Some((remaining_ms as i32).wrapping_sub(half as i32));
        self.answered_at = Some(clock_ms);
    }

    pub fn left(&self, clock_ms: u64) -> Option<i32> {
        let since = self.answered_at.map_or(0, |at| clock_ms.saturating_sub(at));
        self.estimate.map(|e| e.wrapping_sub(since as i32))
    }
}
