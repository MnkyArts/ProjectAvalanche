use ssx_formats::gfx::shape::ShapeRecord;
use ssx_formats::gfx::text::Font;

use super::glyph::{Path, Point, paths};

const ITALIC_ANGLE: f32 = 0.25;
const BOLD_WIDTH: f32 = 0.045;
const UNITS: f32 = 1024.0;
const APPROX: f32 = 1.0;
const EPSILON: f32 = 0.01;
const Y_SCALE: f32 = 1000.0;
const Y_UNSCALE: f32 = 0.001;
const MAX_DEPTH: u32 = 12;
// PORT(choice): a mod font's glyph whose faux bold outline would pass 65 536 points (a curve subdivides into up to
// 4 096 lines, every corner gets up to 23 arc points) is drawn as nothing; the game builds any size. The disc has no
// bold or italic text (its one bold run is a space); a glyph of a few hundred edges needs a few thousand points.
pub const MAX_BOLD_POINTS: usize = 1 << 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Faux {
    pub bold: bool,
    pub italic: bool,
}

impl Faux {
    pub fn any(self) -> bool {
        self.bold || self.italic
    }
}

pub fn faux_records(records: &[ShapeRecord], font: &Font, faux: Faux) -> Option<Vec<ShapeRecord>> {
    if !faux.any() {
        return None;
    }
    let to = if font.version == 3 { 0.05f32 } else { 1.0 };
    let back = if font.version == 3 { 20 } else { 1 };
    let src: Vec<Path> = paths(records)
        .into_iter()
        .filter(|p| p.fill0 != p.fill1)
        .map(|p| Path {
            fill0: p.fill0,
            fill1: p.fill1,
            start: (p.start.0 * to, p.start.1 * to),
            edges: p.edges.iter().map(|&(c, a)| (c.map(|c| (c.0 * to, c.1 * to)), (a.0 * to, a.1 * to))).collect(),
        })
        .collect();
    let descent = font.layout.as_ref().map_or(0.0, |l| f32::from(l.descent) * to);
    let m = if faux.italic {
        let t = f64::from(-ITALIC_ANGLE).tan() as f32;
        Shear { t, tx: t * descent }
    } else {
        Shear { t: 0.0, tx: 0.0 }
    };
    let mut w = Writer { out: Vec::new(), cur: (0, 0), start: (0, 0), back };
    if faux.bold {
        if !bold(&src, &m, &mut w) {
            return Some(Vec::new());
        }
    } else {
        for p in &src {
            w.move_to(m.apply(p.start), p.fill0, p.fill1);
            for &(c, a) in &p.edges {
                match c {
                    None => w.line_to(m.apply(a)),
                    Some(c) => w.curve_to(m.apply(c), m.apply(a)),
                }
            }
            w.close();
        }
    }
    Some(w.out)
}

struct Shear {
    t: f32,
    tx: f32,
}

impl Shear {
    fn apply(&self, (x, y): Point) -> Point {
        (self.t.mul_add(y, x) + self.tx, y)
    }
}

struct Writer {
    out: Vec<ShapeRecord>,
    cur: (i32, i32),
    start: (i32, i32),
    back: i32,
}

impl Writer {
    fn unit(v: f32) -> i32 {
        v as i32
    }

    fn move_to(&mut self, (x, y): Point, fill0: u32, fill1: u32) {
        let p = (Self::unit(x), Self::unit(y));
        (self.cur, self.start) = (p, p);
        let k = self.back;
        self.out.push(ShapeRecord::StyleChange {
            move_to: Some((p.0.saturating_mul(k), p.1.saturating_mul(k))),
            fill0: Some(fill0),
            fill1: Some(fill1),
            line: Some(0),
            new_styles: None,
        });
    }

    fn line_to(&mut self, (x, y): Point) {
        let p = (Self::unit(x), Self::unit(y));
        self.straight(p);
    }

    fn straight(&mut self, p: (i32, i32)) {
        let (dx, dy) = (p.0.wrapping_sub(self.cur.0), p.1.wrapping_sub(self.cur.1));
        self.cur = p;
        self.out.push(ShapeRecord::Straight { dx: dx.saturating_mul(self.back), dy: dy.saturating_mul(self.back) });
    }

    fn curve_to(&mut self, c: Point, a: Point) {
        let (c, a) = ((Self::unit(c.0), Self::unit(c.1)), (Self::unit(a.0), Self::unit(a.1)));
        let k = self.back;
        self.out.push(ShapeRecord::Curved {
            control_dx: c.0.wrapping_sub(self.cur.0).saturating_mul(k),
            control_dy: c.1.wrapping_sub(self.cur.1).saturating_mul(k),
            anchor_dx: a.0.wrapping_sub(c.0).saturating_mul(k),
            anchor_dy: a.1.wrapping_sub(c.1).saturating_mul(k),
        });
        self.cur = a;
    }

    fn close(&mut self) {
        if self.cur != self.start {
            self.straight(self.start);
        }
    }
}

fn bold(src: &[Path], m: &Shear, w: &mut Writer) -> bool {
    let forward = orientation(src);
    let width = ((f64::from(BOLD_WIDTH) * f64::from(UNITS)) as f32) * 0.5;
    let tol = UNITS * 0.015625;
    let mut st = Stroker { v: Vec::new(), width, over: false };
    let mut out = Outlines::default();
    for p in src {
        let mut f = Feeder { st: &mut st, last: (0.0, 0.0) };
        f.add(m.apply(p.start));
        for &(c, a) in &p.edges {
            match c {
                None => f.add(m.apply(a)),
                Some(c) => f.curve(m.apply(c), m.apply(a), tol),
            }
        }
        st.close();
        st.generate(&mut out, forward);
        if st.over || out.over {
            return false;
        }
    }
    for ring in &out.rings {
        let Some((&first, rest)) = ring.split_first() else { continue };
        let un = |(x, y): Point| (x, y * Y_UNSCALE);
        w.move_to(un(first), 1, 0);
        for &p in rest {
            w.line_to(un(p));
        }
        w.close();
    }
    true
}

fn orientation(src: &[Path]) -> bool {
    let (mut lo, mut hi) = ((1e10f32, 1e10f32), (-1e10f32, -1e10f32));
    let (mut best_lo, mut best_hi) = (lo, hi);
    let mut positive = true;
    let cross = |a: Point, b: Point, sum: f32| {
        let t = a.1 * b.0;
        a.0.mul_add(b.1, -t) + sum
    };
    for p in src {
        let mut grow = |q: Point| {
            lo = (lo.0.min(q.0), lo.1.min(q.1));
            hi = (hi.0.max(q.0), hi.1.max(q.1));
        };
        let (mut prev, mut area) = (p.start, 0.0f32);
        for &(c, a) in &p.edges {
            let first = c.unwrap_or(a);
            grow(first);
            area = cross(prev, first, area);
            prev = first;
            if c.is_some() {
                grow(a);
                area = cross(prev, a, area);
                prev = a;
            }
        }
        if prev != p.start {
            grow(p.start);
            area = cross(prev, p.start, area);
        }
        if lo.0 < best_lo.0 || lo.1 < best_lo.1 || best_hi.0 < hi.0 || best_hi.1 < hi.1 {
            positive = 0.0 < area;
            (best_lo, best_hi) = (lo, hi);
        }
    }
    positive
}

struct Feeder<'a> {
    st: &'a mut Stroker,
    last: Point,
}

impl Feeder<'_> {
    fn add(&mut self, p: Point) {
        self.last = p;
        self.st.add((p.0, p.1 * Y_SCALE));
    }

    fn curve(&mut self, c: Point, a: Point, tol: f32) {
        let s = self.last;
        let (dx, dy) = (a.0 - s.0, a.1 - s.1);
        let t = tol * 0.25;
        let len2 = dy.mul_add(dy, dx * dx);
        let d = (c.0 - a.0).mul_add(dy, -((c.1 - a.1) * dx)).abs();
        if (t * t) * len2 < d * d {
            self.subdivide((t * t, s, c, a), 0);
            return;
        }
        let inside = len2 != 0.0 && {
            let k = (c.1 - s.1).mul_add(dy, (c.0 - s.0) * dx) / len2;
            (0.0..=1.0).contains(&k)
        };
        if !inside {
            let (ex, ey, fx, fy) = (c.0 - s.0, c.1 - s.1, a.0 - c.0, a.1 - c.1);
            let l1 = ey.mul_add(ey, ex * ex).sqrt();
            let l2 = fy.mul_add(fy, fx * fx).sqrt();
            let sum = l2 + l1;
            if sum != 0.0 {
                let k = l1 / sum;
                let (px, py) = (ex.mul_add(k, s.0), ey.mul_add(k, s.1));
                let (qx, qy) = (fx.mul_add(k, c.0), fy.mul_add(k, c.1));
                self.add(((qx - px).mul_add(k, px), (qy - py).mul_add(k, py)));
            }
        }
        self.add(a);
    }

    fn subdivide(&mut self, (tol, mut p1, mut p2, p3): (f32, Point, Point, Point), mut depth: u32) {
        let dist = |p1: Point, p2: Point| {
            let t = (p3.0 - p1.0) * (p2.1 - p3.1);
            (p3.1 - p1.1).mul_add(p2.0 - p3.0, -t).abs()
        };
        let mut d = dist(p1, p2);
        while d != 0.0 {
            let (ex, ey) = (p3.0 - p1.0, p3.1 - p1.1);
            let len2 = ey.mul_add(ey, ex * ex) * tol;
            if d * d <= len2 || depth >= MAX_DEPTH {
                break;
            }
            depth += 1;
            let p12 = ((p1.0 + p2.0) * 0.5, (p1.1 + p2.1) * 0.5);
            let p23 = ((p2.0 + p3.0) * 0.5, (p2.1 + p3.1) * 0.5);
            let p123 = ((p23.0 + p12.0) * 0.5, (p23.1 + p12.1) * 0.5);
            self.subdivide((tol, p1, p12, p123), depth);
            (p1, p2) = (p123, p23);
            d = dist(p1, p2);
        }
        self.add(p3);
    }
}

#[derive(Default)]
struct Outlines {
    rings: Vec<Vec<Point>>,
    cur: Vec<Point>,
    points: usize,
    over: bool,
}

impl Outlines {
    fn add(&mut self, x: f32, y: f32) {
        if self.points >= MAX_BOLD_POINTS {
            self.over = true;
            return;
        }
        self.points += 1;
        self.cur.push((x, y));
    }

    fn finish(&mut self) {
        if self.cur.len() > 2 {
            let (first, last) = (self.cur[0], self.cur[self.cur.len() - 1]);
            if first != last {
                self.cur.push(first);
            }
            self.rings.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}

struct Stroker {
    v: Vec<(f32, f32, f32)>,
    width: f32,
    over: bool,
}

impl Stroker {
    fn add(&mut self, (x, y): Point) {
        if let Some(last) = self.v.last_mut() {
            let (dx, dy) = (x - last.0, y - last.1);
            let d = dy.mul_add(dy, dx * dx).sqrt();
            last.2 = d;
            if d <= 0.0 {
                return;
            }
        }
        if self.v.len() >= MAX_BOLD_POINTS {
            self.over = true;
            return;
        }
        self.v.push((x, y, 0.0));
    }

    fn close(&mut self) {
        let n = self.v.len();
        if n > 1 {
            let (first, last) = (self.v[0], self.v[n - 1]);
            let (dx, dy) = (first.0 - last.0, first.1 - last.1);
            let d = dy.mul_add(dy, dx * dx).sqrt();
            self.v[n - 1].2 = d;
            if d <= 0.0 {
                self.v.pop();
            }
        }
    }

    fn generate(&mut self, out: &mut Outlines, forward: bool) {
        let v = std::mem::take(&mut self.v);
        let n = v.len();
        if n <= 2 || self.over {
            return;
        }
        for k in 0..n {
            if forward {
                let (prev, next) = ((k + n - 1) % n, (k + 1) % n);
                join(self.width, out, (v[prev].2, v[k].2), [v[prev], v[k], v[next]]);
            } else {
                let cur = n - 1 - k;
                let (prev, next) = ((cur + n - 1) % n, (cur + 1) % n);
                join(self.width, out, (v[cur].2, v[prev].2), [v[next], v[cur], v[prev]]);
            }
        }
        out.finish();
    }
}

fn join(w: f32, out: &mut Outlines, (len1, len2): (f32, f32), [v1, v2, v3]: [(f32, f32, f32); 3]) {
    if w == 0.0 {
        out.add(v2.0, v2.1);
        return;
    }
    let (inv1, inv2) = (1.0 / len1, 1.0 / len2);
    let eps = (len1 + len2) * EPSILON;
    let dx1 = (inv1 * w) * (v2.1 - v1.1);
    let dy1 = ((v1.0 - v2.0) * inv1) * w;
    let dy2 = ((v2.0 - v3.0) * inv2) * w;
    let dx2 = (inv2 * (v3.1 - v2.1)) * w;
    let t = (v2.0 - v1.0) * (v3.1 - v2.1);
    let cross = (v3.0 - v2.0).mul_add(v2.1 - v1.1, -t);
    let d = Offsets { dx1, dy1, dx2, dy2 };
    if cross > 0.0 {
        let limit = len1.min(len2) / w;
        miter(w, out, &d, limit, eps, [v1, v2, v3]);
        return;
    }
    let (bx, by) = ((dx2 + dx1) * 0.5, (dy2 + dy1) * 0.5);
    let near = w - by.mul_add(by, bx * bx).sqrt();
    if near < APPROX * 0.125 {
        let (ax, ay) = (v1.0 + dx1, dy1 + v1.1);
        let (bx0, by0) = (v2.0 + dx1, v2.1 + dy1);
        let (cx, cy) = (v2.0 + dx2, v2.1 + dy2);
        let (ex, ey) = (v3.0 + dx2, v3.1 + dy2);
        let (f13, f8, f5, f7) = (ex - cx, by0 - ay, bx0 - ax, ey - cy);
        let den = f7.mul_add(f5, -(f13 * f8));
        if den.abs() < eps {
            out.add(bx0, by0);
        } else {
            let num = (ay - cy).mul_add(f13, -((ax - cx) * f7));
            let k = num / den;
            out.add(f5.mul_add(k, ax), f8.mul_add(k, ay));
        }
        return;
    }
    arc(w, out, (v2.0, v2.1), &d);
}

struct Offsets {
    dx1: f32,
    dy1: f32,
    dx2: f32,
    dy2: f32,
}

fn miter(w: f32, out: &mut Outlines, d: &Offsets, limit: f32, eps: f32, [v1, v2, v3]: [(f32, f32, f32); 3]) {
    let lim = w * limit;
    let (p1x, p1y) = (v1.0 + d.dx1, v1.1 + d.dy1);
    let (p2x, p2y) = (v2.0 + d.dx1, v2.1 + d.dy1);
    let (q1x, q1y) = (v2.0 + d.dx2, v2.1 + d.dy2);
    let (q2x, q2y) = (v3.0 + d.dx2, v3.1 + d.dy2);
    let (f0, f8, f7, f5) = (q2x - q1x, p2y - p1y, q2y - q1y, p2x - p1x);
    let den = f7.mul_add(f5, -(f0 * f8));
    let exceeded = if den.abs() >= eps {
        let num = (p1y - q1y).mul_add(f0, -((p1x - q1x) * f7));
        let k = num / den;
        let (xi, yi) = (f5.mul_add(k, p1x), f8.mul_add(k, p1y));
        let (ex, ey) = (xi - v2.0, yi - v2.1);
        let di = ey.mul_add(ey, ex * ex).sqrt();
        let inside = di <= lim;
        if inside {
            out.add(xi, yi);
        }
        !inside
    } else {
        let side = |p: (f32, f32, f32)| (p.0 - p2x).mul_add(d.dy1, -((p.1 - p2y) * d.dx1)) < 0.0;
        if side(v1) != side(v3) {
            out.add(p2x, p2y);
            false
        } else {
            true
        }
    };
    if exceeded {
        out.add(p2x, p2y);
        out.add(q1x, q1y);
    }
}

fn arc(w: f32, out: &mut Outlines, c: Point, d: &Offsets) {
    let a1 = f64::from(d.dy1).atan2(f64::from(d.dx1)) as f32;
    let mut a2 = f64::from(d.dy2).atan2(f64::from(d.dx2)) as f32;
    let da = (f64::from(w / APPROX.mul_add(0.25, w)).acos() as f32) * 2.0;
    out.add(c.0 + d.dx1, c.1 + d.dy1);
    if a1 > a2 {
        a2 += std::f32::consts::TAU;
    }
    let span = a2 - a1;
    let n = (span / da) as i32;
    let step = span / (n.saturating_add(1)) as f32;
    let mut a = step + a1;
    for _ in 0..n.max(0) {
        let (s, co) = (f64::from(a).sin() as f32, f64::from(a).cos() as f32);
        out.add(w.mul_add(co, c.0), w.mul_add(s, c.1));
        a += step;
    }
    out.add(c.0 + d.dx2, c.1 + d.dy2);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(records: &[ShapeRecord]) -> Vec<Point> {
        paths(records).iter().flat_map(|p| std::iter::once(p.start).chain(p.edges.iter().map(|e| e.1))).collect()
    }

    fn bounds(pts: &[Point]) -> (f32, f32, f32, f32) {
        pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, &(x, y)| {
            (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
        })
    }

    #[test]
    fn faux_italic_shears_about_the_descent() {
        let font = crate::text::tests::test_font();
        let rec = &font.glyphs[1].records;
        assert_eq!(faux_records(rec, &font, Faux::default()), None);
        let out = faux_records(rec, &font, Faux { italic: true, bold: false }).expect("an outline");
        let t = f64::from(-ITALIC_ANGLE).tan() as f32;
        let want: Vec<Point> = points(rec).iter().map(|&(x, y)| ((t.mul_add(y, x) + t * 200.0).trunc(), y)).collect();
        assert_eq!(points(&out), want);
    }

    #[test]
    fn faux_bold_widens_sideways() {
        let font = crate::text::tests::test_font();
        let out = faux_records(&font.glyphs[1].records, &font, Faux { bold: true, italic: false }).expect("an outline");
        let (x0, y0, x1, y1) = bounds(&points(&out));
        assert_eq!((x0, x1), (-23.0, 535.0), "0.045 · 1024 · 0.5 = 23.04, whole units");
        assert!(y0 >= -1.0 && y1 <= 701.0, "{y0} {y1}");
        let both = faux_records(&font.glyphs[1].records, &font, Faux { bold: true, italic: true }).unwrap();
        assert_ne!(points(&both), points(&out), "italic shears the bold outline too");
    }

    #[test]
    fn faux_bold_is_bounded() {
        let font = crate::text::tests::test_font();
        let mut rec = vec![ShapeRecord::StyleChange {
            move_to: Some((0, 0)),
            fill0: None,
            fill1: Some(1),
            line: None,
            new_styles: None,
        }];
        for k in 0..MAX_BOLD_POINTS as i32 {
            rec.push(ShapeRecord::Straight { dx: 3, dy: if k % 2 == 0 { 5 } else { -5 } });
        }
        rec.push(ShapeRecord::Straight { dx: -3 * MAX_BOLD_POINTS as i32, dy: 0 });
        assert_eq!(faux_records(&rec, &font, Faux { bold: true, italic: false }), Some(Vec::new()));
        let dot = vec![
            ShapeRecord::StyleChange {
                move_to: Some((5, 5)),
                fill0: None,
                fill1: Some(1),
                line: None,
                new_styles: None,
            },
            ShapeRecord::Straight { dx: 0, dy: 0 },
            ShapeRecord::Curved { control_dx: 0, control_dy: 0, anchor_dx: 0, anchor_dy: 0 },
        ];
        let _ = faux_records(&dot, &font, Faux { bold: true, italic: true });
    }
}
