pub(crate) fn is_space(c: u16) -> bool {
    matches!(c, 0x09 | 0x0D | 0x20 | 0x3000)
}

pub(crate) const MODE_FORMATTER: u32 = 7;
pub(crate) const MODE_JAPANESE: u32 = 2;

fn is_asian(mode: u32, c: u16) -> bool {
    if mode & 4 != 0
        && ((0x1100..0x1200).contains(&c) || (0x3130..0x3190).contains(&c) || (0xAC00..0xD7A4).contains(&c))
    {
        return false;
    }
    (0x1100..0x1200).contains(&c)
        || (0x3000..0xD7B0).contains(&c)
        || (0xF900..0xFB00).contains(&c)
        || (0xFF00..0xFFDD).contains(&c)
}

const PROHIBITED: [(u16, u8); 112] = [
    (0x058A, 1),
    (0x2010, 1),
    (0x2012, 1),
    (0x2013, 1),
    (0x2014, 1),
    (0x2018, 2),
    (0x2019, 1),
    (0x201C, 2),
    (0x201D, 1),
    (0x2024, 1),
    (0x2025, 1),
    (0x2026, 1),
    (0x2027, 1),
    (0x2032, 1),
    (0x2033, 1),
    (0x2035, 2),
    (0x20A7, 2),
    (0x2103, 1),
    (0x2109, 1),
    (0x2116, 2),
    (0x2212, 2),
    (0x2213, 2),
    (0x2122, 1),
    (0x2574, 1),
    (0x266F, 2),
    (0x3001, 1),
    (0x3002, 1),
    (0x3005, 1),
    (0x3008, 2),
    (0x3009, 1),
    (0x300A, 2),
    (0x300B, 1),
    (0x300C, 2),
    (0x300D, 1),
    (0x300E, 2),
    (0x300F, 1),
    (0x3010, 2),
    (0x3011, 1),
    (0x3012, 2),
    (0x3014, 2),
    (0x3015, 1),
    (0x301C, 1),
    (0x301D, 2),
    (0x301E, 1),
    (0x301F, 1),
    (0x3041, 1),
    (0x3043, 1),
    (0x3045, 1),
    (0x3047, 1),
    (0x3049, 1),
    (0x3063, 1),
    (0x3083, 1),
    (0x3085, 1),
    (0x3087, 1),
    (0x308E, 1),
    (0x309B, 1),
    (0x309C, 1),
    (0x309D, 1),
    (0x309E, 1),
    (0x30A1, 1),
    (0x30A3, 1),
    (0x30A5, 1),
    (0x30A7, 1),
    (0x30A9, 1),
    (0x30C3, 1),
    (0x30E3, 1),
    (0x30E5, 1),
    (0x30E7, 1),
    (0x30EE, 1),
    (0x30F5, 1),
    (0x30F6, 1),
    (0x30FB, 1),
    (0x30FC, 1),
    (0x30FD, 1),
    (0x30FE, 1),
    (0xFDFC, 1),
    (0xFE50, 1),
    (0xFE51, 1),
    (0xFE52, 1),
    (0xFE54, 1),
    (0xFE55, 1),
    (0xFE56, 1),
    (0xFE57, 1),
    (0xFE59, 2),
    (0xFE5A, 1),
    (0xFE5B, 2),
    (0xFE5C, 1),
    (0xFE5D, 2),
    (0xFE5E, 1),
    (0xFE6A, 1),
    (0xFF01, 1),
    (0xFF04, 2),
    (0xFF05, 1),
    (0xFF08, 2),
    (0xFF09, 1),
    (0xFF0C, 1),
    (0xFF0E, 1),
    (0xFF1A, 1),
    (0xFF1B, 1),
    (0xFF1F, 1),
    (0xFF20, 2),
    (0xFF3B, 2),
    (0xFF3D, 1),
    (0xFF5B, 2),
    (0xFF5D, 1),
    (0xFF61, 1),
    (0xFF64, 1),
    (0xFFE0, 3),
    (0xFFE1, 2),
    (0xFFE5, 2),
    (0xFFE6, 2),
    (0x0000, 0),
];

fn prohibited(mode: u32, c: u16, bit: u8) -> bool {
    if mode & 2 == 0 {
        return false;
    }
    let (mut lo, mut hi) = (0i32, 0x6F_i32);
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let (code, flags) = PROHIBITED[mid as usize];
        if c == code {
            return flags & bit != 0;
        }
        if c < code {
            hi = mid - 1;
        } else {
            lo = mid + 1;
        }
    }
    false
}

pub(crate) fn is_break(mode: u32, prev: u16, cur: u16) -> bool {
    prev != 0
        && (is_space(prev) || is_asian(mode, cur) || is_asian(mode, prev) || prev == 0x2D)
        && !prohibited(mode, cur, 1)
        && !prohibited(mode, prev, 2)
}

fn skip_forward(text: &[u16], mut p: usize, max: usize) -> Option<usize> {
    while text.get(p).copied().is_some_and(is_space) {
        p += 1;
    }
    if text.get(p) == Some(&0x0A) {
        p += 1;
    }
    (p <= max).then_some(p)
}

fn skip_back(text: &[u16], p: usize) -> Option<usize> {
    let mut k = p as isize;
    while k >= 0 && text.get(k as usize).is_some_and(|&c| is_space(c) || c == 0x0A) {
        k -= 1;
    }
    (k >= 0).then_some(k as usize)
}

pub(crate) fn japanese_line_end(text: &[u16], line_start: usize, chars: usize) -> Option<usize> {
    if chars == 0 {
        return None;
    }
    let t = text.get(line_start..)?;
    let max = t.len().saturating_sub(1);
    let last = chars - 1;
    let mut p = last;
    if p != 0 {
        loop {
            if t.get(p).copied().is_some_and(is_space) {
                match skip_back(t, p) {
                    None => {
                        p = skip_forward(t, p + 1, max).unwrap_or(last);
                        break;
                    }
                    Some(q) => p = q + 1,
                }
            }
            let breaks =
                p != 0 && is_break(MODE_JAPANESE, t.get(p - 1).copied().unwrap_or(0), t.get(p).copied().unwrap_or(0));
            if breaks {
                break;
            }
            p -= 1;
            if p == 0 {
                break;
            }
        }
    }
    if p == 0 {
        return Some(last);
    }
    Some(skip_forward(t, p, max).unwrap_or(last))
}
