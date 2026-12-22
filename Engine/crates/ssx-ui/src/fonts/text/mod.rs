use std::sync::Arc;

use ssx_formats::gfx::shape::ShapeRecord;
use ssx_formats::gfx::text::{EditText, Font};

use crate::geom::RectF;
use crate::library::{BitmapDef, Library, MovieId};

mod breaks;
mod complex;
mod ctype;
mod drawn;
mod format;
mod html;
pub mod isolate;
mod links;
mod style;
mod underline;

pub(crate) use format::round;

pub use complex::MAX_PARAGRAPH_CHARS;
pub use complex::itemize::MAX_CLUSTER_CHARS;
pub use complex::shape::MAX_SHAPED_CHARS;
pub use drawn::Drawn;
pub use html::{Html, HtmlOptions, MAX_TAB_STOPS, MAX_TEXT_IMAGES, decode_entities, parse_html, read_html};
pub use links::{format_range, formats_in, link_ranges, set_formats};
pub use style::{
    Display, Kind as StyleKind, MAX_CSS_UNITS, MAX_FACE_BYTES, MAX_NAME_BYTES, MAX_STYLES, Style, StyleSheet,
    StyleValue, Transformed, c_strtod, css_name, css_units, utf8_units,
};
pub use underline::{Underline, UnderlineMesh};

pub fn script_name(c: char) -> &'static str {
    complex::itemize::script_code(complex::itemize::script_of(c))
}

pub fn needs_complex_layout(text: &str) -> bool {
    let chars: Vec<char> = text.chars().filter(|&c| !isolate::is_mark(c)).collect();
    complex::needs_complex(&chars)
}

pub const GUTTER: f32 = 40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Right,
    Center,
    Justify,
}

impl Align {
    pub fn from_swf(a: u8) -> Align {
        match a {
            1 => Align::Right,
            2 => Align::Center,
            3 => Align::Justify,
            _ => Align::Left,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharFormat {
    pub face: Option<String>,
    pub size: f32,
    pub color: [f32; 4],
    pub letter_spacing: f32,
    pub kerning: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub url: Option<Arc<str>>,
    pub image: Option<ImageRef>,
}

impl CharFormat {
    pub fn links(&self) -> bool {
        self.url.as_deref().is_some_and(|u| !u.is_empty())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageAlign {
    #[default]
    Baseline,
    Right,
    Left,
}

#[derive(Debug, PartialEq)]
pub struct ImageDesc {
    pub src: String,
    pub id: String,
    pub width: u32,
    pub height: u32,
    pub vspace: i32,
    pub hspace: i32,
    pub align: ImageAlign,
}

#[derive(Clone, Debug)]
pub struct ImageRef(pub Arc<ImageDesc>);

impl PartialEq for ImageRef {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageFit {
    pub bitmap: BitmapDef,
    pub width: f32,
    pub height: f32,
    pub fx: f32,
    pub fy: f32,
    pub base_line_y: f32,
}

impl ImageFit {
    pub fn new(bitmap: BitmapDef, desc: &ImageDesc) -> Option<ImageFit> {
        let (w, h) = (bitmap.size[0], bitmap.size[1]);
        // PORT(choice): an image of no pixels is not drawn and keeps the descriptor's own size (unresolved); the
        // console divides by its zero size (an infinite scale). No image of the disc or of a test movie is empty.
        if w == 0 || h == 0 {
            return None;
        }
        let width = if desc.width == 0 { w.wrapping_mul(20) } else { desc.width };
        let height = if desc.height == 0 { h.wrapping_mul(20) } else { desc.height };
        let fx = width as f32 / w as f32;
        let fy = (f64::from(height) / f64::from(h)) as f32;
        let base_line_y =
            (f64::from((f64::from(h) * 20.0 + f64::from(desc.vspace)) as f32) * f64::from(0.05f32)) as f32;
        Some(ImageFit { bitmap, width: width as f32, height: height as f32, fx, fy, base_line_y })
    }

    pub fn ty(&self) -> f32 {
        -self.base_line_y * self.fy
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParaFormat {
    pub align: Align,
    pub block_indent: Option<f32>,
    pub left_margin: f32,
    pub right_margin: f32,
    pub indent: f32,
    pub leading: Option<f32>,
    pub bullet: Option<bool>,
    pub tab_stops: Option<Arc<[u32]>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub format: CharFormat,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paragraph {
    pub format: ParaFormat,
    pub runs: Vec<Run>,
    pub end: CharFormat,
}

fn whole_px(twips: f32) -> f32 {
    f32::from((twips * 0.05) as i16) * 20.0
}

pub fn default_formats(e: &EditText) -> (CharFormat, ParaFormat) {
    let [r, g, b, a] = e.color.map_or([0.0, 0.0, 0.0, 1.0], |c| [c.r, c.g, c.b, c.a].map(|v| f32::from(v) / 255.0));
    let ch = CharFormat {
        face: None,
        size: f32::from(e.font_height.unwrap_or(240)),
        color: [r, g, b, a],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    };
    let para = ParaFormat {
        align: Align::from_swf(e.layout.map_or(0, |l| l.align)),
        block_indent: None,
        left_margin: e.layout.map_or(0.0, |l| whole_px(f32::from(l.left_margin))),
        right_margin: e.layout.map_or(0.0, |l| whole_px(f32::from(l.right_margin))),
        indent: e.layout.map_or(0.0, |l| whole_px(f32::from(l.indent))),
        leading: e.layout.map(|l| whole_px(f32::from(l.leading))),
        bullet: None,
        tab_stops: None,
    };
    (ch, para)
}

pub fn plain(text: &str, ch: &CharFormat, para: &ParaFormat) -> Vec<Paragraph> {
    text.replace("\r\n", "\n")
        .split(['\r', '\n'])
        .map(|line| Paragraph {
            format: para.clone(),
            runs: vec![Run { text: line.to_string(), format: ch.clone() }],
            end: ch.clone(),
        })
        .collect()
}

pub fn glyph_ink_right(font: &Font, index: usize) -> f32 {
    let Some(shape) = font.glyphs.get(index) else { return 0.0 };
    let (mut x, mut right) = (0.0f32, f32::NEG_INFINITY);
    for r in &shape.records {
        match *r {
            ShapeRecord::StyleChange { move_to: Some((mx, _)), .. } => x = mx as f32,
            ShapeRecord::StyleChange { .. } => {}
            ShapeRecord::Straight { dx, .. } => {
                right = right.max(x).max(x + dx as f32);
                x += dx as f32;
            }
            ShapeRecord::Curved { control_dx, anchor_dx, .. } => {
                let (p0, p1, p2) = (x, x + control_dx as f32, x + (control_dx + anchor_dx) as f32);
                right = right.max(p0).max(p2);
                let d = p0 - 2.0 * p1 + p2;
                if d != 0.0 {
                    let t = (p0 - p1) / d;
                    if (0.0..=1.0).contains(&t) {
                        right = right.max((1.0 - t) * (1.0 - t) * p0 + 2.0 * t * (1.0 - t) * p1 + t * t * p2);
                    }
                }
                x = p2;
            }
        }
    }
    if right.is_finite() { right } else { 0.0 }
}

pub fn glyph_ink_y(font: &Font, index: usize) -> Option<(f32, f32)> {
    let shape = font.glyphs.get(index)?;
    let (mut y, mut lo, mut hi) = (0.0f32, f32::INFINITY, f32::NEG_INFINITY);
    let mut take = |v: f32| {
        lo = lo.min(v);
        hi = hi.max(v);
    };
    for r in &shape.records {
        match *r {
            ShapeRecord::StyleChange { move_to: Some((_, my)), .. } => y = my as f32,
            ShapeRecord::StyleChange { .. } => {}
            ShapeRecord::Straight { dy, .. } => {
                take(y);
                y += dy as f32;
                take(y);
            }
            ShapeRecord::Curved { control_dy, anchor_dy, .. } => {
                let (p0, p1, p2) = (y, y + control_dy as f32, y + (control_dy + anchor_dy) as f32);
                take(p0);
                take(p2);
                let d = p0 - 2.0 * p1 + p2;
                if d != 0.0 {
                    let t = (p0 - p1) / d;
                    if (0.0..=1.0).contains(&t) {
                        take((1.0 - t) * (1.0 - t) * p0 + 2.0 * t * (1.0 - t) * p1 + t * t * p2);
                    }
                }
                y = p2;
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

const CENTRED_SIGN: char = '\u{221E}';
const SIGN_SCALE: f32 = 1.55;
const SIGN_GAP_EM: f32 = 0.12;

// TODO(guess): a port choice — an infinity sign beside a symbol (the bank's credit sign with infinite credits) is drawn
// centred on that symbol's height rather than on the baseline, SIGN_SCALE times its size and SIGN_GAP_EM of an em
// further from the symbol.
// (only with the Enhanced Menus mod on: else placed as the game has it)
fn centre_signs(paras: &[Paragraph], glyphs: &mut [PlacedGlyph]) {
    if !ssx_core::rider_showcase::enabled() {
        return;
    }
    let chars: Vec<char> =
        paras.iter().flat_map(|p| p.runs.iter().flat_map(|r| r.text.chars()).chain(std::iter::once('\n'))).collect();
    let char_of = |g: &PlacedGlyph| chars.get(g.char_index as usize).copied();
    let centre = |g: &PlacedGlyph| glyph_ink_y(&g.font, g.index).map(|(a, b)| g.y + (a + b) / 2.0 * g.scale);
    for i in 0..glyphs.len() {
        if char_of(&glyphs[i]) != Some(CENTRED_SIGN) {
            continue;
        }
        let line = glyphs[i].line;
        let symbol = |j: usize| {
            let g = &glyphs[j];
            let c = char_of(g)?;
            (g.line == line && !c.is_alphanumeric() && !c.is_whitespace() && c != CENTRED_SIGN)
                .then(|| centre(g))
                .flatten()
        };
        let before = (0..i).rev().take_while(|&j| glyphs[j].line == line).find_map(symbol);
        let after = || (i + 1..glyphs.len()).take_while(|&j| glyphs[j].line == line).find_map(symbol);
        let target = before.or_else(after);
        if target.is_some() {
            let g = &mut glyphs[i];
            let em = g.scale * em_units(&g.font);
            let grown = g.ink_right * (SIGN_SCALE - 1.0);
            g.scale *= SIGN_SCALE;
            g.ink_right *= SIGN_SCALE;
            g.advance *= SIGN_SCALE;
            let shift = if before.is_some() { em * SIGN_GAP_EM } else { -(grown + em * SIGN_GAP_EM) };
            g.x += shift;
            g.nudge[0] += shift / g.scale;
        }
        if let (Some(t), Some(c)) = (target, centre(&glyphs[i])) {
            let g = &mut glyphs[i];
            g.y += t - c;
            g.nudge[1] += (t - c) / g.scale;
        }
    }
}

pub(crate) const MISSING_GLYPH_EM: f32 = 0.5;

pub fn em_units(font: &Font) -> f32 {
    if font.version == 3 { 20480.0 } else { 1024.0 }
}

#[derive(Clone, Debug)]
pub struct PlacedGlyph {
    pub font: Arc<Font>,
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub px: f32,
    pub color: [f32; 4],
    pub line: u32,
    pub ink_right: f32,
    pub advance: f32,
    pub char_index: u32,
    pub entry: u32,
    pub dx: f32,
    pub dy: f32,
    /// A move off the glyph's place in the line, in its font's units (times `scale`): the infinity sign centred on the
    /// symbol beside it (`centre_signs`), kept when the line is placed again (`place`, after a field's resize).
    pub nudge: [f32; 2],
    pub missing: bool,
    pub faux_bold: bool,
    pub faux_italic: bool,
    pub image: Option<ImageFit>,
}

impl PlacedGlyph {
    fn new(font: Arc<Font>, index: Option<usize>, px: f32, color: [f32; 4], at: (u32, u32, u32), advance: i32) -> Self {
        let (line, entry, char_index) = at;
        let scale = px * 20.0 / em_units(&font);
        let ink_right = match index {
            Some(g) => glyph_ink_right(&font, g) * scale,
            None => missing_box(px * 20.0)[2],
        };
        PlacedGlyph {
            font,
            index: index.unwrap_or(usize::MAX),
            x: 0.0,
            y: 0.0,
            scale,
            px,
            color,
            line,
            ink_right,
            advance: advance as f32,
            char_index,
            entry,
            dx: 0.0,
            dy: 0.0,
            nudge: [0.0; 2],
            missing: index.is_none(),
            faux_bold: false,
            faux_italic: false,
            image: None,
        }
    }
}

pub fn missing_box(h: f32) -> [f32; 4] {
    let (half, quarter) = (h * 0.5, h * 0.25);
    let eighth = half * 0.25;
    [quarter * 0.5, -half - eighth, quarter * 1.5, -eighth]
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub baseline: i32,
    pub leading: i32,
    pub align: Align,
    pub advances: Vec<i32>,
    pub marks: Vec<Mark>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub char_index: u32,
    pub chars: u8,
    pub invisible: bool,
    pub newline: bool,
    pub underline: bool,
    pub no_glyph: bool,
    pub color: [f32; 4],
    pub ink_right: f32,
    pub url: Option<Arc<str>>,
}

#[derive(Clone, Debug, Default)]
pub struct TextLayout {
    pub glyphs: Vec<PlacedGlyph>,
    pub text_width: f32,
    pub text_height: f32,
    pub lines: usize,
    pub rows: Vec<Row>,
    pub line_boxes: Vec<(f32, f32)>,
    pub text_rect: RectF,
    pub fits: bool,
    pub pending: bool,
}

pub fn place(l: &mut TextLayout) {
    let (x0, y0) = (l.text_rect.x0, l.text_rect.y0);
    let mut pens: Vec<Vec<i64>> = Vec::with_capacity(l.rows.len());
    for r in &l.rows {
        let mut pen = Vec::with_capacity(r.advances.len());
        let mut x = 0i64;
        for &a in &r.advances {
            pen.push(x);
            x += i64::from(a);
        }
        pens.push(pen);
    }
    for g in &mut l.glyphs {
        let line = g.line as usize;
        let Some(r) = l.rows.get(line) else { continue };
        if let Some(&p) = pens.get(line).and_then(|p| p.get(g.entry as usize)) {
            g.dx = p as f32;
        }
        g.x = x0 + r.x as f32 + g.dx + g.nudge[0] * g.scale;
        g.y = y0 + r.y as f32 + r.baseline as f32 - g.dy + g.nudge[1] * g.scale;
    }
    l.lines = l.rows.len();
    l.line_boxes = l.rows.iter().map(|r| (r.y as f32, r.height as f32)).collect();
}

pub fn last_visible_line(rows: &[Row], height: f32) -> usize {
    let limit = height + 20.0;
    let fits = |i: usize, r: &Row| {
        let edge = if i == 0 { r.y } else { r.y.saturating_add(r.height) };
        f64::from(edge) as f32 <= limit
    };
    rows.iter().enumerate().take_while(|&(i, r)| fits(i, r)).last().map_or(0, |(i, _)| i)
}

pub fn min_line_height(l: &TextLayout) -> i32 {
    l.rows.iter().map(|r| r.height).min().unwrap_or(0)
}

pub fn scale_lines(l: &mut TextLayout, k: f64) {
    let s = |v: i32| (f64::from(v) * k) as i32;
    for r in &mut l.rows {
        (r.leading, r.width, r.height, r.x, r.y) = (s(r.leading), s(r.width), s(r.height), s(r.x), s(r.y));
        r.baseline = i32::from((f64::from(r.baseline as u16) * k) as i64 as u16);
        for a in &mut r.advances {
            *a = format::entry_advance(i64::from(s(*a)));
        }
        for m in &mut r.marks {
            m.ink_right = (f64::from(m.ink_right) * k) as f32;
        }
    }
    for g in &mut l.glyphs {
        let px = format::stored_px((f64::from(g.px) * k) as f32);
        let ratio = if g.px != 0.0 { px / g.px } else { 0.0 };
        g.px = px;
        if g.entry != u32::MAX {
            g.advance = (f64::from(g.advance) * k) as i32 as f32;
        } else {
            // PORT(choice): a line of the port's shaped layout (`complex`) scales its pen offsets with the glyphs;
            // the console's line buffer has only the formatter's entries.
            (g.dx, g.dy, g.advance) = (g.dx * k as f32, g.dy * k as f32, g.advance * k as f32);
        }
        (g.scale, g.ink_right) = (g.scale * ratio, g.ink_right * ratio);
    }
}

pub fn glyph_index(font: &Font, ch: char) -> Option<usize> {
    let code = u32::from(ch);
    if code > 0xFFFF {
        return None;
    }
    let code = code as u16;
    font.codes.binary_search(&code).ok().or_else(|| font.codes.iter().position(|&c| c == code))
}

fn kerning_pair(table: &[(u16, u16, i16)], a: u16, b: u16) -> Option<&(u16, u16, i16)> {
    let at = table.partition_point(|k| (k.0, k.1) < (a, b));
    table.get(at).filter(|k| (k.0, k.1) == (a, b))
}

pub(crate) fn metrics(font: &Font, size: f32) -> (f32, f32, f32) {
    format::line_metrics(font, size * 0.05 * 0.019_531_25)
}

pub fn layout(
    lib: &Library,
    movie: MovieId,
    font_id: Option<u16>,
    paras: &[Paragraph],
    bounds: RectF,
    word_wrap: bool,
) -> TextLayout {
    layout_with(lib, movie, font_id, paras, bounds, word_wrap, &LayoutOptions::default())
}

pub struct LayoutOptions<'a> {
    pub font_scale: Option<u16>,
    pub image: &'a dyn Fn(&ImageDesc) -> Option<ImageFit>,
}

impl Default for LayoutOptions<'_> {
    fn default() -> Self {
        LayoutOptions { font_scale: None, image: &|_| None }
    }
}

pub fn layout_with(
    lib: &Library,
    movie: MovieId,
    font_id: Option<u16>,
    paras: &[Paragraph],
    bounds: RectF,
    word_wrap: bool,
    opts: &LayoutOptions,
) -> TextLayout {
    let text_rect =
        RectF { x0: bounds.x0 + GUTTER, y0: bounds.y0 + GUTTER, x1: bounds.x1 - GUTTER, y1: bounds.y1 - GUTTER };
    let mut out = TextLayout { text_rect, ..TextLayout::default() };
    let width = text_rect.x1 - text_rect.x0;
    let field = format::Field {
        lib,
        movie,
        font_id,
        width,
        word_wrap,
        japanese: lib.japanese_wrap(),
        font_scale: opts.font_scale,
        image: opts.image,
    };
    let shaped = complex::Field { lib, movie, font_id, word_wrap, width };
    let mut doc = format::Doc { out: &mut out, y: 0, text_width: 0 };
    let mut text_height = 0;
    let mut char_base = 0u32;
    for (pi, para) in paras.iter().enumerate() {
        let last = pi + 1 == paras.len();
        let runs: Vec<(Option<Arc<Font>>, &str)> = para
            .runs
            .iter()
            .map(|r| (Some(format::run_font(lib, movie, font_id, r.format.face.as_deref())), r.text.as_str()))
            .collect();
        let count: usize = para.runs.iter().map(|r| r.text.chars().count()).sum();
        let outside = isolate::outside(runs.iter().flat_map(|(_, t)| t.chars()));
        let top = doc.y;
        let below = if complex::game_layout_draws(lib, &runs, &outside) {
            let chars = characters(para, &outside, char_base, last);
            field.paragraph(&chars, &para.format, &mut doc)
        } else {
            complex::paragraph(&shaped, para, char_base, &mut doc)
        };
        if count + usize::from(!last) != 0 {
            text_height = top.wrapping_add(below);
        }
        char_base = char_base.saturating_add(u32::try_from(count).unwrap_or(u32::MAX)).saturating_add(1);
    }
    let text_width = doc.text_width;
    (out.text_width, out.text_height) = (text_width as f32, text_height as f32);
    place(&mut out);
    centre_signs(paras, &mut out.glyphs);
    out
}

fn characters<'p>(para: &'p Paragraph, outside: &[bool], char_base: u32, last: bool) -> Vec<format::Ch<'p>> {
    let mut chars = Vec::new();
    let mut at = char_base;
    let mut flags = outside.iter().copied();
    for run in &para.runs {
        for c in run.text.chars() {
            let (index, outside) = (at, flags.next().unwrap_or(false));
            at = at.saturating_add(1);
            if isolate::is_mark(c) {
                continue;
            }
            let mut units = [0u16; 2];
            for &code in c.encode_utf16(&mut units).iter() {
                chars.push(format::Ch { code, format: &run.format, char_index: index, outside });
            }
        }
    }
    let code = if last { 0 } else { 0x0D };
    chars.push(format::Ch { code, format: &para.end, char_index: at, outside: false });
    chars
}

#[cfg(test)]
pub(crate) mod tests;
