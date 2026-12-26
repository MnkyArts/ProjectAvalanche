use ssx_physics::event::EventResult;
use ssx_ridernet_proto::liveevents::ScoreId;
use ssx_ridernet_proto::util::ClientConfig;

use super::brackets::{NONE, beats};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RideResult {
    pub kind: u32,
    pub score: u32,
    pub descent_mm: u32,
    pub rewinds: u32,
    pub failed: bool,
    pub unk_wegt: u8,
    pub place: u32,
    pub loops: u32,
}

pub fn record_kind(score: ScoreId) -> u32 {
    match score {
        ScoreId::Time => 5,
        ScoreId::Views => 0,
        ScoreId::Descended => 4,
    }
}

pub fn ride_result(score: ScoreId, r: &EventResult, heat: bool) -> RideResult {
    let value = match score {
        ScoreId::Time if heat => r.heat_ms,
        ScoreId::Time => r.time_ms,
        ScoreId::Views => r.points,
        ScoreId::Descended => r.descent_mm,
    };
    RideResult {
        kind: record_kind(score),
        score: value,
        descent_mm: r.descent_mm,
        rewinds: r.rewinds,
        failed: r.failed,
        unk_wegt: 0,
        place: 0,
        loops: r.loops,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RideEnd {
    pub progress: f32,
    pub racer_loops: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XpBounds {
    pub min: i32,
    pub max: i32,
    pub scale: i32,
}

impl Default for XpBounds {
    fn default() -> Self {
        XpBounds { min: 50, max: 5000, scale: 50 }
    }
}

impl XpBounds {
    pub fn of(config: Option<&ClientConfig>) -> Self {
        let d = XpBounds::default();
        let word = |v: Option<u32>, default: i32| v.map_or(default, u32::cast_signed);
        let Some(c) = config else { return d };
        XpBounds {
            min: word(c.min_globalevent_exp, d.min),
            max: word(c.max_globalevent_exp, d.max),
            scale: word(c.globalevent_exp_playerscale, d.scale),
        }
    }
}

fn fctiwz(v: f32) -> i32 {
    if v.is_nan() { i32::MIN } else { v as i32 }
}

fn below(a: f32, b: f32) -> bool {
    let d = a - b;
    d < 0.0 || d.is_nan()
}

pub fn event_xp(b: XpBounds, players: u32, bracket: u32) -> i32 {
    let (min, max) = (b.min as f32, b.max as f32);
    if players == 1 {
        return fctiwz(min);
    }
    let target = match bracket {
        0 => max,
        1 => max / 5.0 * 4.0,
        2 => max / 5.0 * 3.0,
        3 => max / 5.0 * 2.0,
        4 => max / 5.0,
        _ => min,
    };
    scaled_xp(b, players, target)
}

pub fn event_xp_302(b: XpBounds, players: u32, bracket: u32) -> i32 {
    let (min, max) = (b.min as f32, b.max as f32);
    if players == 1 {
        return fctiwz(min);
    }
    let base = match bracket {
        0 => max,
        1 => max * 0.8,
        2 => max * 0.6,
        3 => max * 0.4,
        4 => max * 0.2,
        _ => min,
    };
    scaled_xp(b, players, base)
}

fn scaled_xp(b: XpBounds, players: u32, target: f32) -> i32 {
    let (min, scale) = (b.min as f32, b.scale as f32);
    let count = players as f32;
    let n = if below(count, scale) { count } else { scale };
    let value = target / scale * n;
    let floor = if below(min, value) { value } else { min };
    fctiwz(if below(target, floor) { target } else { floor })
}

pub fn ride_xp(b: XpBounds, players: u32, bracket: u32, drop_type: Option<u32>, ride: RideEnd) -> i32 {
    progress_scaled(event_xp(b, players, bracket), drop_type, ride)
}

pub fn ride_xp_302(b: XpBounds, players: u32, bracket: u32, drop_type: Option<u32>, ride: RideEnd) -> i32 {
    progress_scaled(event_xp_302(b, players, bracket), drop_type, ride)
}

fn progress_scaled(xp: i32, drop_type: Option<u32>, ride: RideEnd) -> i32 {
    if matches!(drop_type, Some(3 | 4)) && ride.racer_loops == 0 {
        let percent = fctiwz(ride.progress * 100.0);
        return xp.wrapping_mul(percent).wrapping_div(100);
    }
    xp
}

pub fn record_code(drop_type: u32, score: u32, best: u32, leader: u32) -> Option<u32> {
    if drop_type == 4 {
        return None;
    }
    let ascending = matches!(drop_type, 5..=7);
    Some(if beats(ascending, score, leader) {
        0
    } else if best != NONE && beats(ascending, best, score) {
        2
    } else {
        1
    })
}

// PORT(choice): GAME.SESS.REND goes to the game's log, not to a telemetry service: the port sends no telemetry. The
// console re-posted it as 0x0D41564E while FMTelemetry+0x70 (the level setup's drop word) was set, with its context
// words gmod, diff, mapv, char, elvl, lprg and time, and its formatter submitted the text through 0x8304FF90.
pub fn telemetry(r: &RideResult, bill: i64, earn: i64, mpur: i64) -> String {
    format!(
        "GAME.SESS.REND etyp={} scor={} dist={} rwnd={} dead={} wegt={} racp={} earn=0 cmon={bill} lmon={earn} \
         pmon={mpur}",
        r.kind,
        r.score,
        r.descent_mm,
        r.rewinds,
        u8::from(r.failed),
        r.unk_wegt,
        r.place,
    )
}
