use std::ops::Range;
use std::sync::Arc;

use super::{CharFormat, Paragraph, Run, TextLayout};

pub fn link_ranges(paras: &[Paragraph]) -> Vec<(Range<u32>, Arc<str>)> {
    let mut out: Vec<(Range<u32>, Arc<str>)> = Vec::new();
    let mut open: Option<(Range<u32>, Arc<str>)> = None;
    for_each_char(paras, |at, cf| {
        let Some(url) = cf.url.as_ref().filter(|u| !u.is_empty()) else { return };
        match &mut open {
            Some((r, u)) if r.end == at && **u == **url => r.end = at + 1,
            _ => {
                if let Some(o) = open.replace((at..at + 1, url.clone())) {
                    out.push(o);
                }
            }
        }
    });
    out.extend(open);
    out
}

fn for_each_char(paras: &[Paragraph], mut f: impl FnMut(u32, &CharFormat)) {
    let mut at = 0u32;
    for (i, p) in paras.iter().enumerate() {
        for r in &p.runs {
            for _ in r.text.chars() {
                f(at, &r.format);
                at = at.saturating_add(1);
            }
        }
        if i + 1 < paras.len() {
            f(at, &p.end);
            at = at.saturating_add(1);
        }
    }
}

pub fn formats_in(paras: &[Paragraph], range: Range<u32>) -> Vec<(u32, CharFormat)> {
    let mut out: Vec<(u32, CharFormat)> = Vec::new();
    for_each_char(paras, |at, cf| {
        if !range.contains(&at) {
            return;
        }
        match out.last_mut() {
            Some((n, last)) if last == cf => *n += 1,
            _ => out.push((1, cf.clone())),
        }
    });
    out
}

pub fn set_formats(paras: &mut [Paragraph], at: u32, spans: &[(u32, CharFormat)]) {
    let mut start = at;
    for (n, cf) in spans {
        let end = start.saturating_add(*n);
        format_range(paras, start..end, &mut |c| *c = cf.clone());
        start = end;
    }
}

pub fn format_range(paras: &mut [Paragraph], range: Range<u32>, f: &mut dyn FnMut(&mut CharFormat)) {
    if range.is_empty() {
        return;
    }
    let count = paras.len();
    let mut at = 0u32;
    for (i, p) in paras.iter_mut().enumerate() {
        let len = p.runs.iter().map(|r| r.text.chars().count()).sum::<usize>();
        let len = u32::try_from(len).unwrap_or(u32::MAX);
        let end = at.saturating_add(len);
        if range.start < end && at < range.end {
            let (a, b) = (range.start.saturating_sub(at), range.end.min(end) - at);
            p.runs = split_runs(std::mem::take(&mut p.runs), a..b, f);
        }
        if i + 1 < count && range.contains(&end) {
            f(&mut p.end);
        }
        at = end.saturating_add(1);
        if at >= range.end {
            break;
        }
    }
}

fn split_runs(runs: Vec<Run>, range: Range<u32>, f: &mut dyn FnMut(&mut CharFormat)) -> Vec<Run> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut at = 0u32;
    for r in runs {
        let n = u32::try_from(r.text.chars().count()).unwrap_or(u32::MAX);
        let (lo, hi) = (range.start.clamp(at, at + n) - at, range.end.clamp(at, at + n) - at);
        if lo == hi {
            out.push(r);
        } else {
            let byte = |k: u32| r.text.char_indices().nth(k as usize).map_or(r.text.len(), |(b, _)| b);
            let (b0, b1) = (byte(lo), byte(hi));
            let mut mid = Run { text: r.text[b0..b1].to_string(), format: r.format.clone() };
            f(&mut mid.format);
            if b0 > 0 {
                out.push(Run { text: r.text[..b0].to_string(), format: r.format.clone() });
            }
            out.push(mid);
            if b1 < r.text.len() {
                out.push(Run { text: r.text[b1..].to_string(), format: r.format });
            }
        }
        at = at.saturating_add(n);
    }
    out
}

impl TextLayout {
    pub fn link_at(&self, x: f32, y: f32) -> Option<(u32, Arc<str>)> {
        let (px, py) = (x - self.text_rect.x0, y - self.text_rect.y0);
        let row = self.rows.iter().find(|r| {
            let top = r.y as f32;
            top <= py && py < top + r.height as f32 + r.leading as f32
        })?;
        let lx = px - row.x as f32;
        if lx < 0.0 || lx > row.width as f32 {
            return None;
        }
        let mut pen = 0.0f32;
        for (a, m) in row.advances.iter().zip(&row.marks) {
            pen += *a as f32;
            if pen > lx {
                return m.url.clone().filter(|u| !u.is_empty()).map(|u| (m.char_index, u));
            }
        }
        None
    }
}
