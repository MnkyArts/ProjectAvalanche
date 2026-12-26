use super::TextLayout;
use crate::geom::{Mat2d, RectF};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Underline {
    pub x: f32,
    pub y: f32,
    pub len: i32,
    pub color: [f32; 4],
}

impl TextLayout {
    pub fn underlines(&self, lines: usize, rect: RectF) -> Vec<Underline> {
        let mut out = Vec::new();
        for r in self.rows.iter().take(lines) {
            let base = self.text_rect.y0 + r.y as f32 + r.baseline as f32;
            let y = ((r.height - r.baseline) as f32).mul_add(0.5, base);
            let (mut cur, mut start, mut len) = ((false, [0.0f32; 4]), 0.0f32, 0i32);
            let x0 = self.text_rect.x0 + r.x as f32;
            let mut pen = 0i64;
            for (adv, m) in r.advances.iter().zip(&r.marks) {
                let at = x0 + pen as f32;
                pen += i64::from(*adv);
                if at + m.ink_right <= rect.x0 && !m.no_glyph {
                    continue;
                }
                if at >= rect.x1 {
                    break;
                }
                let key = if m.underline { (true, m.color) } else { (false, [0.0; 4]) };
                if m.underline && m.invisible {
                    continue;
                }
                if key == cur {
                    if key.1 != [0.0; 4] {
                        len = len.wrapping_add(*adv);
                    }
                } else {
                    if cur.1 != [0.0; 4] {
                        out.push(Underline { x: start, y, len, color: cur.1 });
                    }
                    (start, len) = (at, *adv);
                }
                cur = if m.underline { key } else { (false, [0.0; 4]) };
            }
            if cur.1 != [0.0; 4] {
                out.push(Underline { x: start, y, len, color: cur.1 });
            }
        }
        out
    }
}

const FIT: f32 = 32764.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnderlineMesh {
    pub vertices: [[f32; 2]; 4],
    pub matrix: Mat2d,
}

impl Underline {
    pub fn mesh(&self, device: &Mat2d) -> Option<UnderlineMesh> {
        let m = device;
        let x1 = self.x + self.len as f32;
        let end = |x: f32| {
            let px = m.a.mul_add(x, m.tx) + m.c * self.y;
            let py = (m.b.mul_add(x, m.ty) + m.d * self.y).floor() + 0.5;
            (px, py)
        };
        let ((sx, sy), (ex, ey)) = (end(self.x), end(x1));
        let (dx, dy) = (ex - sx, ey - sy);
        let dist = dy.mul_add(dy, dx * dx).sqrt();
        if dist <= 0.0 {
            return None;
        }
        let inv = 1.0 / dist;
        let (nx, ny) = ((ey - sy) * inv, (sx - ex) * inv);
        let (ox, oy) = (nx * 0.5, ny * 0.5);
        let corners = [(sx - ox, sy - oy), (sx + ox, sy + oy), (ex - ox, ey - oy), (ex + ox, ey + oy)];
        let back = m.scaleform_inverse();
        let mut b = RectF { x0: 1e30, y0: 1e30, x1: -1e30, y1: -1e30 };
        let local = corners.map(|(x, y)| {
            let p = (back.a.mul_add(x, back.c * y) + back.tx, back.d.mul_add(y, back.b * x) + back.ty);
            if p.0 < b.x0 {
                b.x0 = p.0;
            }
            if p.1 < b.y0 {
                b.y0 = p.1;
            }
            if p.0 > b.x1 {
                b.x1 = p.0;
            }
            if p.1 > b.y1 {
                b.y1 = p.1;
            }
            p
        });
        let (fit, matrix) = if b.x0 < b.x1 && b.y0 < b.y1 {
            let (w, h) = (b.x1 - b.x0, b.y1 - b.y0);
            let from = Mat2d { a: w, c: w, tx: b.x0, b: 0.0, d: h, ty: b.y0 };
            let to = Mat2d { a: FIT + FIT, c: FIT + FIT, tx: -FIT, b: 0.0, d: FIT + FIT, ty: -FIT };
            let fit = from.scaleform_inverse().scaleform_then(&to);
            (fit, fit.scaleform_inverse())
        } else {
            (Mat2d::IDENTITY, Mat2d::IDENTITY)
        };
        let store = |v: f32| {
            let v = if 0.0 <= v { f64::from(v) + 0.5 } else { f64::from(v) - 0.5 };
            f32::from((v as f32).floor() as i32 as i16)
        };
        let vertices = local.map(|(x, y)| {
            let (fx, fy) = (fit.a.mul_add(x, fit.c * y) + fit.tx, fit.b.mul_add(x, fit.d * y) + fit.ty);
            [store(fx), store(fy)]
        });
        Some(UnderlineMesh { vertices, matrix })
    }
}
