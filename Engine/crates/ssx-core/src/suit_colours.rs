//! A port addition (the Custom Event Menus mod): a custom suit's piece's picture told apart into its design's parts by
//! their colours (a jacket's green, its white pattern, its orange zip), and each part coloured anew, its shading and
//! pattern kept (each pixel as much lighter or darker than its part's own colour as it was).

use crate::custom_suits::{FOUND_REGIONS, REGIONS};

/// A picture's design's parts: each one's colour (in Lab), its colour as seen (sRGB) and its lightness (0 to 1, as
/// `luma` has it), and its share of the picture; the most of it first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Regions {
    pub centres: Vec<[f32; 3]>,
    pub colours: Vec<[u8; 3]>,
    pub lightness: Vec<f32>,
    pub shares: Vec<f32>,
}

fn linear(c: u8) -> f32 {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| {
        std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        })
    })[usize::from(c)]
}

/// A colour (sRGB) in Lab (D65).
pub fn lab(p: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (linear(p[0]), linear(p[1]), linear(p[2]));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
    let f = |t: f32| if t > 0.008_856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// How far apart two colours are (Lab): their lightness counted less than their colour (a part's shading, its folds
/// and seams, is the same part).
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dl, da, db) = ((a[0] - b[0]) * 0.45, a[1] - b[1], a[2] - b[2]);
    (dl * dl + da * da + db * db).sqrt()
}

/// A pixel's lightness (0 to 1).
pub fn luma(p: &[u8]) -> f32 {
    (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0
}

/// How soft a part's edge is (`distance`): a pixel this much nearer one part than another is about three quarters it.
const EDGE_SOFTNESS: f32 = 3.0;
/// Parts closer than this (`distance`) are one part.
const SAME_PART: f32 = 22.0;
/// A part less than this share of the picture is part of the one nearest it.
const LEAST_SHARE: f32 = 0.03;
const SAMPLES: usize = 40_000;

/// A picture's (RGBA) design's parts, told apart by their colours: at most `REGIONS`, the most of it first.
pub fn regions(px: &[u8]) -> Regions {
    regions_least(px, 1)
}

/// `regions`, with at least `least` parts (as many as it can tell apart at all: its most different colours split
/// however near they are), for a piece that always has that many (goggles: their lens and the rest).
pub fn regions_least(px: &[u8], least: usize) -> Regions {
    let n = px.len() / 4;
    if n == 0 {
        return Regions::default();
    }
    let step = n.div_ceil(SAMPLES).max(1);
    let samples: Vec<([u8; 3], [f32; 3])> = (0..n)
        .step_by(step)
        .map(|i| {
            let p = [px[i * 4], px[i * 4 + 1], px[i * 4 + 2]];
            (p, lab(p))
        })
        .collect();
    // (k-means from a start the same each time: the middle of them all, then each next the one farthest from those
    // so far)
    const K: usize = 6;
    let mean = |v: &[&[f32; 3]]| {
        let k = v.len().max(1) as f32;
        let s = v.iter().fold([0.0f32; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
        [s[0] / k, s[1] / k, s[2] / k]
    };
    let all: Vec<&[f32; 3]> = samples.iter().map(|s| &s.1).collect();
    let mut centres = vec![mean(&all)];
    while centres.len() < K {
        let far = samples
            .iter()
            .map(|s| centres.iter().map(|c| distance(*c, s.1)).fold(f32::MAX, f32::min))
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((i, d)) if d > SAME_PART * 0.5 => centres.push(samples[i].1),
            // (fewer than it must have: its farthest colour another part all the same, if it has another at all)
            Some((i, d)) if centres.len() < least && d > 1.0 => centres.push(samples[i].1),
            _ => break,
        }
    }
    let nearest = |centres: &[[f32; 3]], c: [f32; 3]| {
        centres
            .iter()
            .enumerate()
            .map(|(i, k)| (i, distance(*k, c)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |m| m.0)
    };
    let mut owner = vec![0usize; samples.len()];
    for _ in 0..12 {
        for (o, s) in owner.iter_mut().zip(&samples) {
            *o = nearest(&centres, s.1);
        }
        for (k, c) in centres.iter_mut().enumerate() {
            let mine: Vec<&[f32; 3]> =
                samples.iter().zip(&owner).filter(|(_, o)| **o == k).map(|(s, _)| &s.1).collect();
            if !mine.is_empty() {
                *c = mean(&mine);
            }
        }
    }
    // (parts as near as one part's colours merged; too small ones into the nearest; the most of it first, at most
    // `FOUND_REGIONS`)
    let mut counts = vec![0usize; centres.len()];
    for &o in &owner {
        counts[o] += 1;
    }
    let total = samples.len() as f32;
    loop {
        let live: Vec<usize> = (0..centres.len()).filter(|&k| counts[k] > 0).collect();
        if live.len() <= least.max(1) {
            break;
        }
        let mut merge: Option<(usize, usize)> = None;
        // (the smallest part under its least share, or past `FOUND_REGIONS`: into its nearest)
        let smallest = live.iter().copied().min_by_key(|&k| counts[k]).unwrap_or(0);
        if (counts[smallest] as f32) < total * LEAST_SHARE || live.len() > FOUND_REGIONS {
            let to = live.iter().copied().filter(|&k| k != smallest).min_by(|&a, &b| {
                distance(centres[a], centres[smallest]).total_cmp(&distance(centres[b], centres[smallest]))
            });
            merge = to.map(|t| (smallest, t));
        }
        if merge.is_none() {
            'pairs: for (i, &a) in live.iter().enumerate() {
                for &b in &live[i + 1..] {
                    if distance(centres[a], centres[b]) < SAME_PART {
                        merge = Some(if counts[a] < counts[b] { (a, b) } else { (b, a) });
                        break 'pairs;
                    }
                }
            }
        }
        let Some((from, to)) = merge else { break };
        let (cf, ct) = (counts[from] as f32, counts[to] as f32);
        centres[to] = std::array::from_fn(|j| (centres[to][j] * ct + centres[from][j] * cf) / (ct + cf));
        counts[to] += counts[from];
        counts[from] = 0;
        for o in &mut owner {
            if *o == from {
                *o = to;
            }
        }
    }
    let mut order: Vec<usize> = (0..centres.len()).filter(|&k| counts[k] > 0).collect();
    order.sort_by(|&a, &b| counts[b].cmp(&counts[a]).then(a.cmp(&b)));
    let mut out = Regions::default();
    for &k in &order {
        let mine: Vec<[u8; 3]> = samples.iter().zip(&owner).filter(|(_, o)| **o == k).map(|(s, _)| s.0).collect();
        let m = mine.len().max(1) as f32;
        let sum = mine
            .iter()
            .fold([0.0f32; 3], |a, p| [a[0] + f32::from(p[0]), a[1] + f32::from(p[1]), a[2] + f32::from(p[2])]);
        let colour = sum.map(|v| (v / m).round().clamp(0.0, 255.0) as u8);
        let light = mine.iter().map(|p| luma(p)).sum::<f32>() / m;
        out.centres.push(centres[k]);
        out.colours.push(colour);
        out.lightness.push(light);
        out.shares.push(counts[k] as f32 / total);
    }
    out
}

/// How much each pixel of a picture (RGBA) is of each part of its design (`regions`): `REGIONS` shares a pixel (0 to
/// 255), a pixel between parts (their edges) partly each. Worked out once for a picture, kept: colouring it anew
/// (`recolour_with`) is quick.
pub fn weights(px: &[u8], regions: &Regions) -> Vec<u8> {
    let n = regions.centres.len().min(REGIONS);
    let mut out = vec![0u8; px.len() / 4 * REGIONS];
    let mut w = [0.0f32; REGIONS];
    for (p, o) in px.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<REGIONS>().0) {
        if n <= 1 {
            o[0] = 255;
            continue;
        }
        // (each part's share by how much farther it is than the nearest: a pixel on a part's colour all that part's
        // (none of the others' tint), one halfway between two parts half each (their edges soft))
        let c = lab([p[0], p[1], p[2]]);
        let mut d = [0.0f32; REGIONS];
        for k in 0..n {
            d[k] = distance(regions.centres[k], c);
        }
        let nearest = d[..n].iter().copied().fold(f32::MAX, f32::min);
        let mut sum = 0.0;
        for k in 0..n {
            w[k] = (-(d[k] - nearest) / EDGE_SOFTNESS).exp();
            sum += w[k];
        }
        for k in 0..n {
            o[k] = (w[k] / sum * 255.0).round() as u8;
        }
    }
    out
}

/// A picture (RGBA) coloured anew: each part of its design (`regions`, each pixel's shares of them `weights`) in its
/// colour (none, as it is), each pixel as much lighter or darker than its part's own lightness as it was (its
/// shading and pattern kept). Its alpha as it is.
pub fn recolour_with(px: &mut [u8], regions: &Regions, weights: &[u8], colours: &[Option<[u8; 3]>; REGIONS]) {
    let shade = px.to_vec();
    recolour_shaded(px, &shade, regions, weights, colours);
}

/// A known design's label for a place drawn darker or lighter than the rest of its part (`MATCHED` + the part: Alex's
/// kneepads, much darker than her pads' other places): coloured as that part, as light as the rest of it.
pub const MATCHED: u8 = 128;

/// A known design's places drawn darker or lighter than the rest of their part (labelled `MATCHED` + the part): its
/// picture's shading (a copy of `px`) with them made as light on average as the rest of their part, so a colour on
/// the part comes out alike on them; their labels then the part's. None if it has no such places.
pub fn match_lightness(px: &[u8], labels: &mut [u8]) -> Option<Vec<u8>> {
    let n = px.len() / 4;
    if labels.len() != n || !labels.iter().any(|&l| (MATCHED..MATCHED + 64).contains(&l)) {
        return None;
    }
    let mut sums = [(0f64, 0usize); 256];
    for (p, &l) in px.as_chunks::<4>().0.iter().zip(labels.iter()) {
        sums[usize::from(l)].0 += f64::from(luma(p));
        sums[usize::from(l)].1 += 1;
    }
    let mean = |l: usize| (sums[l].1 > 0).then(|| sums[l].0 / sums[l].1 as f64);
    let mut shade = px.to_vec();
    for (i, l) in labels.iter_mut().enumerate() {
        if !(MATCHED..MATCHED + 64).contains(l) {
            continue;
        }
        let part = *l - MATCHED;
        if let (Some(want), Some(has)) = (mean(usize::from(part)), mean(usize::from(*l)))
            && has > 0.0
        {
            let gain = (want / has).clamp(0.33, 3.0) as f32;
            for v in &mut shade[i * 4..i * 4 + 3] {
                *v = (f32::from(*v) * gain).round().clamp(0.0, 255.0) as u8;
            }
        }
        *l = part;
    }
    Some(shade)
}

/// `recolour_with`, each pixel's lightness taken from its shading (`shade`, as `px` but some places made lighter or
/// darker: `match_lightness`) where it's coloured; where it isn't, as it is.
pub fn recolour_shaded(
    px: &mut [u8],
    shade: &[u8],
    regions: &Regions,
    weights: &[u8],
    colours: &[Option<[u8; 3]>; REGIONS],
) {
    let n = regions.centres.len().min(REGIONS);
    if n == 0 || colours.iter().take(n).all(Option::is_none) || weights.len() != px.len() / 4 * REGIONS {
        return;
    }
    let targets: Vec<Option<[f32; 3]>> = (0..n).map(|k| colours[k].map(|c| c.map(|v| f32::from(v) / 255.0))).collect();
    let mids: Vec<f32> = regions.lightness.iter().map(|l| l.clamp(0.06, 0.94)).collect();
    if shade.len() != px.len() {
        return;
    }
    for ((p, w), sh) in
        px.as_chunks_mut::<4>().0.iter_mut().zip(weights.as_chunks::<REGIONS>().0).zip(shade.as_chunks::<4>().0)
    {
        if (0..n).all(|k| targets[k].is_none() || w[k] == 0) {
            continue;
        }
        let l = luma(sh);
        let mut out = [0.0f32; 3];
        let mut total = 0.0;
        for k in 0..n {
            if w[k] == 0 {
                continue;
            }
            let wk = f32::from(w[k]);
            total += wk;
            match targets[k] {
                Some(t) => {
                    let v = shaded(t, l / mids[k]);
                    for j in 0..3 {
                        out[j] += wk * v[j];
                    }
                }
                None => {
                    for j in 0..3 {
                        out[j] += wk * f32::from(p[j]) / 255.0;
                    }
                }
            }
        }
        if total <= 0.0 {
            continue;
        }
        for j in 0..3 {
            p[j] = (out[j] / total * 255.0).clamp(0.0, 255.0).round() as u8;
        }
    }
}

/// Where a lightness starts rolling off toward white (`shaded`): below it as it is, above it ever slower.
const SHADE_KNEE: f32 = 0.55;

/// A colour (`t`, 0 to 1) on a pixel `r` times as light as its part's own middle (its shading): its lightness `t`'s
/// times `r`, rolled off softly above `SHADE_KNEE` (a light colour keeps its folds' and highlights' detail, never
/// flat white); darker than the colour, the colour darker; lighter than it can be in its own hue, toward white. The
/// lighter the colour picked, the lighter every pixel (no step back anywhere along a brightness slider).
pub fn shaded(t: [f32; 3], r: f32) -> [f32; 3] {
    let tl = 0.299 * t[0] + 0.587 * t[1] + 0.114 * t[2];
    if tl <= 1e-5 {
        return [0.0; 3];
    }
    let x = tl * r.max(0.0);
    let want = if x <= SHADE_KNEE {
        x
    } else {
        SHADE_KNEE + (1.0 - SHADE_KNEE) * (1.0 - (-(x - SHADE_KNEE) / (1.0 - SHADE_KNEE)).exp())
    };
    // (the colour scaled to that lightness; past its brightest in its own hue, its brightest mixed toward white)
    let peak = t[0].max(t[1]).max(t[2]).max(1e-5);
    let scaled = want / tl;
    if scaled * peak <= 1.0 {
        return t.map(|c| c * scaled);
    }
    let top = t.map(|c| c / peak);
    let tl_top = (0.299 * top[0] + 0.587 * top[1] + 0.114 * top[2]).min(0.9999);
    let a = ((want - tl_top) / (1.0 - tl_top)).clamp(0.0, 1.0);
    top.map(|c| c + (1.0 - c) * a)
}

/// `recolour_with`, its shares worked out for it.
pub fn recolour(px: &mut [u8], regions: &Regions, colours: &[Option<[u8; 3]>; REGIONS]) {
    let w = weights(px, regions);
    recolour_with(px, regions, &w, colours);
}

/// A picture's design's parts and each pixel's shares of them: its colours' parts (`regions`, `weights`).
pub fn regions_and_weights(px: &[u8]) -> (Regions, Vec<u8>) {
    regions_and_weights_least(px, 1)
}

/// A picture whose design's parts are solid areas of it (goggles: their lens, and their frame and strap round it), its
/// shares made so: a part's pixels away from its solid areas (thin lines and specks of its colour elsewhere: the
/// frame's light bevels the colour of a light lens) are the part's they lie in, the nearest other part by colour (the
/// frame's bevels the frame's, so a lens coloured doesn't colour them too); and every pixel all one part's. Its solid areas: what's left of each part
/// once a ring of `SOLID_EDGE` of the picture's size is taken off its edges (a thin line gone), its largest piece and
/// any others at least `SOLID_PIECE` of that, grown back as far.
pub fn solidify(px: &[u8], w: u32, h: u32, regions: &Regions, weights: &mut [u8]) {
    let n = regions.centres.len().min(REGIONS);
    let (w, h) = (w as usize, h as usize);
    if n < 2 || w == 0 || h == 0 || weights.len() != w * h * REGIONS || px.len() != w * h * 4 {
        return;
    }
    // (a pixel of no part (its design's none: off the goggles) none's: not the last part's, which would make that
    // part's largest piece the picture's empty rest and its own true place a stray)
    let owner: Vec<u8> =
        weights
            .as_chunks::<REGIONS>()
            .0
            .iter()
            .map(|o| {
                if o[..n].iter().all(|&v| v == 0) { NO_OWNER } else { (0..n).max_by_key(|&k| o[k]).unwrap_or(0) as u8 }
            })
            .collect();
    let r = ((w.min(h) as f32 * SOLID_EDGE).round() as usize).max(1);
    // (a mask's count of set pixels in each square of side 2r+1 round each pixel, by its sums from the corner)
    let window = |mask: &[bool], r: usize| -> Vec<u32> {
        let mut sum = vec![0u32; (w + 1) * (h + 1)];
        for y in 0..h {
            let mut row = 0u32;
            for x in 0..w {
                row += u32::from(mask[y * w + x]);
                sum[(y + 1) * (w + 1) + x + 1] = sum[y * (w + 1) + x + 1] + row;
            }
        }
        let mut out = vec![0u32; w * h];
        for y in 0..h {
            let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
            for x in 0..w {
                let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
                out[y * w + x] =
                    sum[y1 * (w + 1) + x1] + sum[y0 * (w + 1) + x0] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0];
            }
        }
        out
    };
    let full = ((2 * r + 1) * (2 * r + 1)) as u32;
    let mut stray = vec![false; w * h];
    for k in 0..n as u8 {
        let mask: Vec<bool> = owner.iter().map(|&o| o == k).collect();
        let eroded: Vec<bool> = window(&mask, r).into_iter().map(|c| c == full).collect();
        // (its pieces (side by side, not corner to corner) and their sizes)
        let mut label = vec![0u32; w * h];
        let mut sizes: Vec<usize> = vec![0];
        let mut stack = Vec::new();
        for start in 0..w * h {
            if !eroded[start] || label[start] != 0 {
                continue;
            }
            let id = sizes.len() as u32;
            sizes.push(0);
            label[start] = id;
            stack.push(start);
            while let Some(i) = stack.pop() {
                sizes[id as usize] += 1;
                let (x, y) = (i % w, i / w);
                let mut visit = |j: usize| {
                    if eroded[j] && label[j] == 0 {
                        label[j] = id;
                        stack.push(j);
                    }
                };
                if x > 0 {
                    visit(i - 1);
                }
                if x + 1 < w {
                    visit(i + 1);
                }
                if y > 0 {
                    visit(i - w);
                }
                if y + 1 < h {
                    visit(i + w);
                }
            }
        }
        let largest = sizes.iter().copied().max().unwrap_or(0);
        if largest == 0 {
            // (no solid area at all: left as it is)
            continue;
        }
        let kept: Vec<bool> =
            label.iter().map(|&l| l != 0 && sizes[l as usize] as f32 >= largest as f32 * SOLID_PIECE).collect();
        let core = window(&kept, r + 1);
        for i in 0..w * h {
            if mask[i] && core[i] == 0 {
                stray[i] = true;
            }
        }
    }
    // (every pixel all one part's: a shade between two parts' colours (a frame's mid-grey bevel, between a dark frame
    // and a light lens) is the part it's in, none of the other's colour on it)
    for i in 0..w * h {
        if owner[i] == NO_OWNER {
            continue;
        }
        if !stray[i] {
            let k = usize::from(owner[i]);
            let o = &mut weights[i * REGIONS..(i + 1) * REGIONS];
            o.fill(0);
            o[k] = 255;
            continue;
        }
        let k = usize::from(owner[i]);
        let c = lab([px[i * 4], px[i * 4 + 1], px[i * 4 + 2]]);
        let Some(to) = (0..n)
            .filter(|&j| j != k)
            .min_by(|&a, &b| distance(regions.centres[a], c).total_cmp(&distance(regions.centres[b], c)))
        else {
            continue;
        };
        let o = &mut weights[i * REGIONS..(i + 1) * REGIONS];
        o.fill(0);
        o[to] = 255;
    }
}

/// How much is taken off a part's edges to find its solid areas (of the picture's size), and how large another piece
/// of it must be (of its largest) to be one of them.
const SOLID_EDGE: f32 = 0.012;
/// `solidify`'s owner of a pixel of no part.
const NO_OWNER: u8 = u8::MAX;
const SOLID_PIECE: f32 = 0.15;

/// A picture whose design has thin lines drawn on its cloth (Mac's pants' stitched lines, a colour or a lighter or
/// darker shade of the cloth's): its cloth's colours' parts (`regions`), and one more part after them for its lines,
/// its pixels standing out from the cloth just round them (`LINE_RADIUS` of the picture's size; the cloth's folds,
/// wider than that, not lines), whole lines of them (`clean_lines`), their edges soft. No lines found (fewer than `LINE_LEAST` of its cloth), its colours'
/// parts alone (`regions_and_weights`).
pub fn regions_and_weights_lines(px: &[u8], w: u32, h: u32) -> (Regions, Vec<u8>) {
    let (wu, hu) = (w as usize, h as usize);
    let n = wu * hu;
    if n == 0 || px.len() != n * 4 {
        return regions_and_weights(px);
    }
    let labs: Vec<[f32; 3]> = px.as_chunks::<4>().0.iter().map(|p| lab([p[0], p[1], p[2]])).collect();
    let cloth: Vec<f32> = px.as_chunks::<4>().0.iter().map(|p| if luma(p) > 0.03 { 1.0 } else { 0.0 }).collect();
    // (a value's mean over each square of side 2r+1 round each pixel (its sum, and the pixels counted), by its sums
    // from the corner)
    let window = |v: &dyn Fn(usize) -> f32, r: usize| -> Vec<f32> {
        let mut sum = vec![0f64; (wu + 1) * (hu + 1)];
        for y in 0..hu {
            let mut row = 0f64;
            for x in 0..wu {
                row += f64::from(v(y * wu + x));
                sum[(y + 1) * (wu + 1) + x + 1] = sum[y * (wu + 1) + x + 1] + row;
            }
        }
        let mut out = vec![0f32; n];
        for y in 0..hu {
            let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(hu));
            for x in 0..wu {
                let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(wu));
                let s = sum[y1 * (wu + 1) + x1] + sum[y0 * (wu + 1) + x0]
                    - sum[y0 * (wu + 1) + x1]
                    - sum[y1 * (wu + 1) + x0];
                out[y * wu + x] = (s / ((y1 - y0) * (x1 - x0)) as f64) as f32;
            }
        }
        out
    };
    let r = ((wu.min(hu) as f32 * LINE_RADIUS).round() as usize).max(1);
    // (twice: the cloth round a pixel the second time without the lines found the first (a line not making the cloth
    // beside it stand out from a mean with the line in it))
    let mut line = vec![0f32; n];
    for _ in 0..2 {
        let counted: Vec<f32> = (0..n).map(|i| cloth[i] * (1.0 - line[i])).collect();
        let near_cloth = window(&|i| cloth[i], r);
        let near_counted = window(&|i| counted[i], r);
        let round: Vec<Vec<f32>> = (0..3).map(|j| window(&|i| labs[i][j] * counted[i], r)).collect();
        for i in 0..n {
            line[i] = 0.0;
            // (not on the cloth, or at its edge (the black round it no cloth to stand out from): no line)
            let edge = ((near_cloth[i] - 0.9) / 0.07).clamp(0.0, 1.0);
            if cloth[i] == 0.0 || edge == 0.0 || near_counted[i] < 0.2 {
                continue;
            }
            let c = near_counted[i];
            let d: f32 = (0..3).map(|j| (labs[i][j] - round[j][i] / c).powi(2)).sum::<f32>().sqrt();
            let t = ((d - LINE_FROM) / (LINE_TO - LINE_FROM)).clamp(0.0, 1.0);
            line[i] = t * t * (3.0 - 2.0 * t) * edge;
        }
    }
    // (which pixels are lines, whole: those standing out most, joined up, their specks dropped)
    let lines = clean_lines(&line, wu, hu);
    // (their edges soft: each pixel as much a line's as the lines round it are, a little past the line's own)
    let soft = soften(&lines, wu, hu);
    for i in 0..n {
        line[i] = (soft[i] * 1.6).min(1.0) * cloth[i];
    }
    let cloth_n = cloth.iter().sum::<f32>().max(1.0);
    let share = line.iter().sum::<f32>() / cloth_n;
    if !(LINE_LEAST..=LINE_MOST).contains(&share) || cloth_n < n as f32 * 0.05 {
        return regions_and_weights(px);
    }
    // (the cloth's parts from its pixels that aren't lines (nor the black round it, not drawn on the rider))
    let plain: Vec<u8> = px
        .as_chunks::<4>()
        .0
        .iter()
        .zip(&line)
        .zip(&cloth)
        .filter(|((_, l), c)| **l < 0.25 && **c > 0.0)
        .flat_map(|((p, _), _)| p.iter().copied())
        .collect();
    let mut rg = regions(&plain);
    rg.centres.truncate(FOUND_REGIONS - 1);
    rg.colours.truncate(FOUND_REGIONS - 1);
    rg.lightness.truncate(FOUND_REGIONS - 1);
    rg.shares.truncate(FOUND_REGIONS - 1);
    let mut wt = weights(px, &rg);
    // (the lines' part: its colour and lightness from its pixels most a line's)
    let mut sum = [0f32; 3];
    let (mut light, mut count) = (0f32, 0f32);
    for (p, l) in px.as_chunks::<4>().0.iter().zip(&line) {
        if *l >= 0.5 {
            for j in 0..3 {
                sum[j] += f32::from(p[j]) * l;
            }
            light += luma(p) * l;
            count += l;
        }
    }
    let count = count.max(1e-3);
    let colour = sum.map(|v| (v / count).round().clamp(0.0, 255.0) as u8);
    let k = rg.centres.len();
    rg.centres.push(lab(colour));
    rg.colours.push(colour);
    rg.lightness.push(light / count);
    rg.shares.push(share);
    for (o, l) in wt.as_chunks_mut::<REGIONS>().0.iter_mut().zip(&line) {
        if *l <= 0.0 {
            continue;
        }
        let keep = 1.0 - l;
        for v in o.iter_mut() {
            *v = (f32::from(*v) * keep).round() as u8;
        }
        o[k] = (l * 255.0).round() as u8;
    }
    (rg, wt)
}

/// A picture's lines found: its pixels standing out (`line`) much, and those beside them standing out some; pieces
/// of them too small to be lines (specks of the cloth's weave) dropped; small gaps in them filled.
fn clean_lines(line: &[f32], w: usize, h: usize) -> Vec<bool> {
    let n = w * h;
    let least = ((n as f32 / (1024.0 * 1024.0)) * 60.0).max(8.0) as usize;
    let mut piece = vec![0u32; n];
    let mut out = vec![false; n];
    let mut stack = Vec::new();
    let mut members = Vec::new();
    let mut id = 0u32;
    for start in 0..n {
        if line[start] <= 0.3 || piece[start] != 0 {
            continue;
        }
        id += 1;
        piece[start] = id;
        stack.push(start);
        members.clear();
        let mut strong = false;
        while let Some(i) = stack.pop() {
            members.push(i);
            strong |= line[i] >= 0.8;
            let (x, y) = (i % w, i / w);
            for (dx, dy) in [(-1i32, -1i32), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if line[j] > 0.3 && piece[j] == 0 {
                    piece[j] = id;
                    stack.push(j);
                }
            }
        }
        if strong && members.len() >= least {
            for &i in &members {
                out[i] = true;
            }
        }
    }
    // (gaps filled: grown a pixel, then a pixel taken back off)
    let grow = |m: &[bool], to: bool| -> Vec<bool> {
        (0..n)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                let mut any = false;
                let mut all = true;
                for ny in y.saturating_sub(1)..(y + 2).min(h) {
                    for nx in x.saturating_sub(1)..(x + 2).min(w) {
                        any |= m[ny * w + nx];
                        all &= m[ny * w + nx];
                    }
                }
                if to { any } else { all }
            })
            .collect()
    };
    grow(&grow(&out, true), false)
}

/// Lines' edges soft: each pixel the lines' share of the pixels round it, the nearer ones counted more.
fn soften(lines: &[bool], w: usize, h: usize) -> Vec<f32> {
    let k = [1.0f32, 2.0, 1.0];
    let mut across = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            let mut t = 0.0;
            for (j, kv) in k.iter().enumerate() {
                let nx = x as i32 + j as i32 - 1;
                if nx >= 0 && (nx as usize) < w {
                    s += kv * f32::from(u8::from(lines[y * w + nx as usize]));
                    t += kv;
                }
            }
            across[y * w + x] = s / t;
        }
    }
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            let mut t = 0.0;
            for (j, kv) in k.iter().enumerate() {
                let ny = y as i32 + j as i32 - 1;
                if ny >= 0 && (ny as usize) < h {
                    s += kv * across[ny as usize * w + x];
                    t += kv;
                }
            }
            out[y * w + x] = s / t;
        }
    }
    out
}

/// How far round a pixel the cloth it's on is (of the picture's size), how much a pixel stands out from it (Lab) to
/// start being a line and to be all a line, and the least and most of the cloth that are lines for it to have them.
const LINE_RADIUS: f32 = 3.0 / 1024.0;
const LINE_FROM: f32 = 4.0;
const LINE_TO: f32 = 10.0;
const LINE_LEAST: f32 = 0.015;
const LINE_MOST: f32 = 0.3;

/// A picture whose design's parts are known (`labels`: each pixel's part, 255 for none: a part of it no colour is put
/// on, its buckles and prints), and which of its pixels are seen on the rider (`seen`; all, if not known): its parts
/// as `REGIONS` at most, those most seen first; a part hardly seen (the colour round the picture's pieces, off the
/// rider) one of none, its pixels the first part's; past `REGIONS`, the least seen into the one it's most like. Each
/// pixel all its part's (none of any, for a part of none).
pub fn regions_from_labels(px: &[u8], labels: &[u8], seen: Option<&[bool]>) -> (Regions, Vec<u8>) {
    let n = px.len() / 4;
    if labels.len() != n || n == 0 {
        return (regions(px), weights(px, &regions(px)));
    }
    let is_seen = |i: usize| seen.is_none_or(|s| s.get(i).copied().unwrap_or(true));
    let mut counts = [0usize; 256];
    let mut total = 0usize;
    for (i, &l) in labels.iter().enumerate() {
        if is_seen(i) {
            counts[usize::from(l)] += 1;
            total += 1;
        }
    }
    let total = total.max(1);
    // (the parts seen enough, most first)
    let mut parts: Vec<u8> =
        (0..255u8).filter(|&l| counts[usize::from(l)] as f32 >= (total as f32 * LABEL_LEAST).max(16.0)).collect();
    parts.sort_by(|a, b| counts[usize::from(*b)].cmp(&counts[usize::from(*a)]).then(a.cmp(b)));
    let mean = |which: &dyn Fn(u8) -> bool| -> Option<([u8; 3], f32)> {
        let (mut s, mut l, mut c) = ([0f64; 3], 0f64, 0f64);
        for (i, p) in px.as_chunks::<4>().0.iter().enumerate() {
            if is_seen(i) && which(labels[i]) {
                for j in 0..3 {
                    s[j] += f64::from(p[j]);
                }
                l += f64::from(luma(p));
                c += 1.0;
            }
        }
        (c > 0.0).then(|| (s.map(|v| (v / c).round().clamp(0.0, 255.0) as u8), (l / c) as f32))
    };
    // (past `REGIONS`: the least seen into the kept one its colour is nearest)
    let mut into: [Option<usize>; 256] = [None; 256];
    let kept = parts.len().min(REGIONS);
    for (k, &l) in parts.iter().enumerate().take(kept) {
        into[usize::from(l)] = Some(k);
    }
    let colour_of: Vec<[f32; 3]> = parts.iter().map(|&l| mean(&|x| x == l).map_or([0.0; 3], |m| lab(m.0))).collect();
    for k in kept..parts.len() {
        let to = (0..kept)
            .min_by(|&a, &b| distance(colour_of[a], colour_of[k]).total_cmp(&distance(colour_of[b], colour_of[k])));
        into[usize::from(parts[k])] = to;
    }
    // (parts hardly seen: the first part's; none at all (255): none)
    for l in 0..255usize {
        if into[l].is_none() && counts[l] > 0 || into[l].is_none() && seen.is_some() {
            into[l] = Some(0);
        }
    }
    if kept == 0 {
        return (regions(px), weights(px, &regions(px)));
    }
    let mut out = Regions::default();
    for k in 0..kept {
        let members: Vec<u8> =
            (0..255u8).filter(|&l| into[usize::from(l)] == Some(k) && counts[usize::from(l)] > 0).collect();
        let Some((colour, light)) = mean(&|x| members.contains(&x)) else {
            continue;
        };
        out.centres.push(lab(colour));
        out.colours.push(colour);
        out.lightness.push(light);
        out.shares.push(members.iter().map(|&l| counts[usize::from(l)]).sum::<usize>() as f32 / total as f32);
    }
    let mut wt = vec![0u8; n * REGIONS];
    for (o, &l) in wt.as_chunks_mut::<REGIONS>().0.iter_mut().zip(labels) {
        if l == 255 {
            continue;
        }
        if let Some(k) = into[usize::from(l)].filter(|&k| k < out.centres.len()) {
            o[k] = 255;
        }
    }
    (out, wt)
}

/// A part seen less than this share of a picture's seen pixels is one of none (`regions_from_labels`).
const LABEL_LEAST: f32 = 0.002;

/// `regions_and_weights_least`, its colours' parts from its pixels seen on the rider alone (`seen`; all, if not
/// known): the colour round its pieces (off the rider) not a part.
pub fn regions_and_weights_seen(px: &[u8], least: usize, seen: Option<&[bool]>) -> (Regions, Vec<u8>) {
    let Some(seen) = seen.filter(|s| s.len() == px.len() / 4 && s.iter().any(|v| *v)) else {
        return regions_and_weights_least(px, least);
    };
    let shown: Vec<u8> =
        px.as_chunks::<4>().0.iter().zip(seen).filter(|(_, s)| **s).flat_map(|(p, _)| p.iter().copied()).collect();
    let r = regions_least(&shown, least);
    let wt = weights(px, &r);
    (r, wt)
}

/// Which pixels of a picture (`w` by `h`) its pieces' triangles (`uvs`, by `triangles`' corners) cover: drawn on the
/// rider, and `grow` pixels round them (what the picture's smoothing reads).
pub fn uv_coverage(uvs: &[[f32; 2]], triangles: &[u32], w: usize, h: usize, grow: usize) -> Vec<bool> {
    let mut out = vec![false; w * h];
    if w == 0 || h == 0 {
        return out;
    }
    for t in triangles.as_chunks::<3>().0 {
        let Some(p) = (0..3).map(|j| uvs.get(t[j] as usize).copied()).collect::<Option<Vec<_>>>() else { continue };
        let p: Vec<[f32; 2]> =
            p.iter().map(|q| [q[0].rem_euclid(1.0) * w as f32, q[1].rem_euclid(1.0) * h as f32]).collect();
        // (a triangle across the picture's edge (its corners wrapped apart): left)
        let (x0, x1) =
            (p.iter().map(|q| q[0]).fold(f32::MAX, f32::min), p.iter().map(|q| q[0]).fold(f32::MIN, f32::max));
        let (y0, y1) =
            (p.iter().map(|q| q[1]).fold(f32::MAX, f32::min), p.iter().map(|q| q[1]).fold(f32::MIN, f32::max));
        if x1 - x0 > w as f32 * 0.5 || y1 - y0 > h as f32 * 0.5 {
            continue;
        }
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        let edge = |a: [f32; 2], b: [f32; 2], x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
        for y in (y0.floor().max(0.0) as usize)..=(y1.ceil() as usize).min(h - 1) {
            for x in (x0.floor().max(0.0) as usize)..=(x1.ceil() as usize).min(w - 1) {
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let e = [edge(p[0], p[1], cx, cy), edge(p[1], p[2], cx, cy), edge(p[2], p[0], cx, cy)];
                let inside = if area >= 0.0 { e.iter().all(|v| *v >= 0.0) } else { e.iter().all(|v| *v <= 0.0) };
                if inside {
                    out[y * w + x] = true;
                }
            }
        }
    }
    // (`grow` pixels round them)
    for _ in 0..grow {
        let was = out.clone();
        for y in 0..h {
            for x in 0..w {
                if was[y * w + x] {
                    continue;
                }
                let near = (x > 0 && was[y * w + x - 1])
                    || (x + 1 < w && was[y * w + x + 1])
                    || (y > 0 && was[(y - 1) * w + x])
                    || (y + 1 < h && was[(y + 1) * w + x]);
                if near {
                    out[y * w + x] = true;
                }
            }
        }
    }
    out
}

/// `regions_and_weights` with at least `least` parts (`regions_least`).
pub fn regions_and_weights_least(px: &[u8], least: usize) -> (Regions, Vec<u8>) {
    let r = regions_least(px, least);
    let wt = weights(px, &r);
    (r, wt)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_brighter_colour_is_never_darker_anywhere() {
        for &(h, sat) in &[(0.0f32, 1.0f32), (0.6, 0.5), (0.3, 0.0), (0.15, 0.8)] {
            for &r in &[0.2f32, 0.6, 1.0, 1.4, 2.5] {
                let mut last = [0.0f32; 3];
                for step in 1..=50 {
                    let v = step as f32 / 50.0;
                    let c = crate::board_glow::from_hsv(h, sat, v).map(|x| f32::from(x) / 255.0);
                    let o = shaded(c, r);
                    for j in 0..3 {
                        assert!(o[j] + 0.004 >= last[j], "h {h} s {sat} r {r} v {v}: {o:?} after {last:?}");
                    }
                    last = o;
                }
                // (white on the part's middle short of flat white: room left for its highlights)
                assert!(shaded([1.0; 3], 1.0)[0] < 0.9);
            }
        }
    }

    #[test]
    fn a_small_lens_in_a_picture_mostly_of_no_part_stays_the_lens() {
        // (64 by 64: a frame (part 0) round a lens (part 1) in one corner, the rest no part's)
        let (w, h) = (64u32, 64u32);
        let mut px = vec![0u8; 64 * 64 * 4];
        let mut wt = vec![0u8; 64 * 64 * super::REGIONS];
        for y in 0..24 {
            for x in 0..24 {
                let i = y * 64 + x;
                let lens = (4..20).contains(&x) && (4..20).contains(&y);
                px[i * 4..i * 4 + 3].copy_from_slice(if lens { &[40, 90, 200] } else { &[220, 30, 120] });
                wt[i * super::REGIONS + usize::from(lens)] = 255;
            }
        }
        let regions = Regions {
            centres: vec![lab([220, 30, 120]), lab([40, 90, 200])],
            colours: vec![[220, 30, 120], [40, 90, 200]],
            lightness: vec![0.5, 0.5],
            shares: vec![0.5, 0.5],
        };
        solidify(&px, w, h, &regions, &mut wt);
        let i = 12 * 64 + 12;
        assert_eq!(wt[i * super::REGIONS + 1], 255);
        assert_eq!(wt[i * super::REGIONS], 0);
        // (no part's pixels left none's)
        let j = 50 * 64 + 50;
        assert!(wt[j * super::REGIONS..(j + 1) * super::REGIONS].iter().all(|&v| v == 0));
    }

    use super::*;

    #[test]
    fn matched_places_as_light_as_their_part() {
        // (a part's light places and its dark ones (labelled to be matched to it): coloured alike, as it is if not)
        let (light, dark) = ([[200u8, 200, 200, 255]; 4], [[80u8, 80, 80, 255]; 4]);
        let px: Vec<u8> = light.iter().chain(dark.iter()).flatten().copied().collect();
        let mut labels = vec![0, 0, 0, 0, MATCHED, MATCHED, MATCHED, MATCHED];
        let shade = match_lightness(&px, &mut labels).expect("matched places");
        assert_eq!(labels, vec![0; 8]);
        assert_eq!(&shade[16..19], &[200, 200, 200]);
        let (regions, weights) = regions_from_labels(&shade, &labels, None);
        let mut out = px.clone();
        recolour_shaded(&mut out, &shade, &regions, &weights, &[Some([200, 0, 0]), None, None, None, None]);
        assert_eq!(&out[0..3], &out[16..19]);
        let mut same = px.clone();
        recolour_shaded(&mut same, &shade, &regions, &weights, &[None; REGIONS]);
        assert_eq!(same, px);
        assert!(match_lightness(&px, &mut [0; 8]).is_none());
    }

    fn picture(parts: &[([u8; 3], usize)]) -> Vec<u8> {
        let mut px = Vec::new();
        for (i, (c, n)) in parts.iter().enumerate() {
            for j in 0..*n {
                // (a little shading in each)
                let s = ((j + i) % 7) as u8 * 3;
                px.extend([c[0].saturating_sub(s), c[1].saturating_sub(s), c[2].saturating_sub(s), 255]);
            }
        }
        px
    }

    #[test]
    fn a_jacket_told_apart_and_coloured() {
        let green = [30, 150, 90];
        let white = [235, 238, 236];
        let orange = [240, 120, 20];
        let px = picture(&[(green, 6000), (white, 3000), (orange, 600)]);
        let r = regions(&px);
        assert_eq!(r.colours.len(), 3, "{r:?}");
        assert!(r.colours[0][1] > r.colours[0][0], "green first: {r:?}");
        assert!(r.colours[1][0] > 200, "white second: {r:?}");
        let mut out = px.clone();
        recolour(&mut out, &r, &[Some([200, 20, 20]), None, None, None, None]);
        // (the green now red, the white and orange as they were)
        assert!(out[0] > out[1] && out[0] > 100, "{:?}", &out[..4]);
        let w = 6000 * 4;
        assert!((i32::from(out[w]) - i32::from(px[w])).abs() <= 2);
        let o = 9000 * 4;
        assert!((i32::from(out[o]) - i32::from(px[o])).abs() <= 2);
        assert_eq!(out[3], 255);
    }

    #[test]
    fn a_pants_lines_their_own_part() {
        let (w, h) = (256u32, 256u32);
        let mut px = Vec::new();
        for y in 0..h {
            for x in 0..w {
                // (grey cloth, a little shading across it; a blue line down it and one across it)
                let s = (x / 32) as u8 * 4;
                let c = if x % 64 == 20 || y % 80 == 40 { [40, 90, 200] } else { [90 + s, 92 + s, 95 + s] };
                px.extend([c[0], c[1], c[2], 255]);
            }
        }
        let (r, wt) = regions_and_weights_lines(&px, w, h);
        assert_eq!(r.colours.len(), 2, "{r:?}");
        assert!(r.colours[1][2] > 150, "the line's blue: {r:?}");
        let at = |x: u32, y: u32| &wt[((y * w + x) as usize) * REGIONS..][..REGIONS];
        assert!(at(20, 10)[1] > 200, "{:?}", at(20, 10));
        assert!(at(50, 10)[1] < 20, "{:?}", at(50, 10));
    }

    #[test]
    fn a_known_designs_parts() {
        // (cloth, a line on it, a buckle (none), and the colour round the pieces (not seen))
        let mut px = Vec::new();
        let mut labels = Vec::new();
        let mut seen = Vec::new();
        for i in 0..1000 {
            let (c, l, s) = match i {
                0..600 => ([90u8, 90, 95], 0u8, true),
                600..640 => ([30, 60, 200], 2, true),
                640..700 => ([20, 20, 20], 255, true),
                _ => ([10, 80, 10], 1, false),
            };
            px.extend([c[0], c[1], c[2], 255]);
            labels.push(l);
            seen.push(s);
        }
        let (r, wt) = regions_from_labels(&px, &labels, Some(&seen));
        assert_eq!(r.colours.len(), 2, "{r:?}");
        assert_eq!(r.colours[1], [30, 60, 200]);
        assert_eq!(&wt[610 * REGIONS..611 * REGIONS], &[0, 255, 0, 0, 0]);
        assert_eq!(&wt[650 * REGIONS..651 * REGIONS], &[0, 0, 0, 0, 0]);
        assert_eq!(&wt[800 * REGIONS..801 * REGIONS], &[255, 0, 0, 0, 0]);
    }

    #[test]
    fn a_triangles_coverage() {
        let c = uv_coverage(&[[0.1, 0.1], [0.5, 0.1], [0.1, 0.5]], &[0, 1, 2], 20, 20, 0);
        assert!(c[3 * 20 + 3] && !c[15 * 20 + 15] && !c[9 * 20 + 9]);
    }

    #[test]
    fn one_colour_one_part() {
        let px = picture(&[([40, 40, 45], 5000)]);
        let r = regions(&px);
        assert_eq!(r.colours.len(), 1);
    }
}
