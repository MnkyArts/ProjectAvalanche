//! Where a slow frame's time went (`SSX_LAG=<ms>`: each frame longer than that logged with its parts): for finding
//! what makes the menus stutter. Off, it costs a flag's check.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static PARTS: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

fn limit() -> Option<f32> {
    static LIMIT: OnceLock<Option<f32>> = OnceLock::new();
    *LIMIT.get_or_init(|| std::env::var("SSX_LAG").ok().and_then(|v| v.parse().ok()))
}

/// A part of the frame, timed till it's dropped.
pub struct Part(Option<(Instant, String)>);

impl Drop for Part {
    fn drop(&mut self) {
        if let Some((at, name)) = self.0.take() {
            let ms = at.elapsed().as_secs_f32() * 1000.0;
            if ms >= 1.5
                && let Ok(mut p) = PARTS.lock()
            {
                p.push((name, ms));
            }
        }
    }
}

pub fn part<S: Into<String>>(name: impl FnOnce() -> S) -> Part {
    Part(limit().map(|_| (Instant::now(), name().into())))
}

/// A frame's end: its report, if it was slow.
pub fn frame() -> Option<String> {
    let limit = limit()?;
    let parts = std::mem::take(&mut *PARTS.lock().ok()?);
    let last = LAST.lock().ok()?.replace(Instant::now())?;
    let ms = last.elapsed().as_secs_f32() * 1000.0;
    (ms >= limit).then(|| {
        let parts: Vec<String> = parts.iter().map(|(n, t)| format!("{n} {t:.1}")).collect();
        format!("lag: {ms:.1} ms: {}", parts.join(", "))
    })
}

static MARK: Mutex<Option<Instant>> = Mutex::new(None);

/// A stage of the frame's end: its time since the one before.
pub fn mark(name: &str) {
    if limit().is_none() {
        return;
    }
    let Some(last) = MARK.lock().ok().and_then(|mut m| m.replace(Instant::now())) else { return };
    let ms = last.elapsed().as_secs_f32() * 1000.0;
    if ms >= 1.5
        && let Ok(mut p) = PARTS.lock()
    {
        p.push((format!("[{name}]"), ms));
    }
}

pub fn on() -> bool {
    limit().is_some()
}
