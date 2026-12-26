use std::sync::{Arc, LazyLock};

use ssx_formats::gfx::shape::ShapeRecord;
use ssx_formats::gfx::text::Font;

use super::breaks::{self, is_space};
use super::{
    Align, CharFormat, ImageDesc, ImageFit, ImageRef, Mark, ParaFormat, PlacedGlyph, Row, TextLayout, glyph_index,
    glyph_ink_right, kerning_pair,
};
use crate::library::{Library, MovieId};

pub(crate) fn round(v: f32) -> i32 {
    let d = f64::from(v);
    (if d > 0.0 { d + 0.5 } else { d - 0.5 }) as i32
}

pub(crate) fn half(v: i32) -> i32 {
    v / 2
}

fn unit(font: &Font) -> f32 {
    if font.version == 3 { 0.05 } else { 1.0 }
}

pub(crate) fn advance_units(font: &Font, glyph: Option<usize>) -> f32 {
    let Some(l) = font.layout.as_ref().filter(|l| !l.advances.is_empty()) else { return 512.0 };
    match glyph {
        None => 512.0,
        Some(g) => l.advances.get(g).map_or(0.0, |&a| f32::from(a) * unit(font)),
    }
}

fn line_units(font: &Font) -> (f32, f32, f32) {
    let u = unit(font);
    font.layout
        .as_ref()
        .map_or((0.0, 0.0, 0.0), |l| (f32::from(l.ascent) * u, f32::from(l.descent) * u, f32::from(l.leading) * u))
}

fn kerning_units(font: &Font, prev: u16, cur: u16) -> f32 {
    font.layout.as_ref().and_then(|l| kerning_pair(&l.kerning, prev, cur)).map_or(0.0, |k| f32::from(k.2) * unit(font))
}

pub(crate) fn stored_px(px: f32) -> f32 {
    let p = f64::from(px);
    let sixteenths = (p * 16.0) as i64;
    if p < 256.0 && sixteenths & 0xF != 0 { (sixteenths & 0xFFF) as f32 * 0.0625 } else { ((p as i64) & 0xFFF) as f32 }
}

pub(super) fn line_metrics(font: &Font, scale: f32) -> (f32, f32, f32) {
    let (a, d, l) = line_units(font);
    let a = if a == 0.0 { 960.0 } else { a };
    let d = if d == 0.0 { 64.0 } else { d };
    (a * scale, d * scale, l * scale)
}

fn empty_box(font: &Font, glyph: usize, advance: f32) -> bool {
    let Some(shape) = font.glyphs.get(glyph) else { return true };
    let (mut y, mut lo, mut hi) = (0.0f32, f32::INFINITY, f32::NEG_INFINITY);
    let mut points = |v: f32| {
        lo = lo.min(v);
        hi = hi.max(v);
    };
    for r in &shape.records {
        match *r {
            ShapeRecord::StyleChange { move_to: Some((_, my)), .. } => y = my as f32,
            ShapeRecord::StyleChange { .. } => {}
            ShapeRecord::Straight { dy, .. } => {
                points(y);
                y += dy as f32;
                points(y);
            }
            ShapeRecord::Curved { control_dy, anchor_dy, .. } => {
                points(y);
                points(y + control_dy as f32);
                y += control_dy as f32 + anchor_dy as f32;
                points(y);
            }
        }
    }
    let width = glyph_ink_right(font, glyph);
    hi <= lo || (width <= 0.0 && advance <= 0.0)
}

fn empty_font() -> Arc<Font> {
    static EMPTY: LazyLock<Arc<Font>> = LazyLock::new(|| {
        Arc::new(Font {
            version: 2,
            id: 0,
            flags: 0,
            language: 0,
            name: String::new(),
            glyphs: Vec::new(),
            codes: Vec::new(),
            layout: None,
            unk_trailing_layout: None,
        })
    });
    EMPTY.clone()
}

pub(super) fn run_font(lib: &Library, movie: MovieId, font_id: Option<u16>, face: Option<&str>) -> Arc<Font> {
    lib.font_for(movie, font_id, face).unwrap_or_else(empty_font)
}

pub(super) struct Field<'a> {
    pub lib: &'a Library,
    pub movie: MovieId,
    pub font_id: Option<u16>,
    pub width: f32,
    pub word_wrap: bool,
    pub japanese: bool,
    pub font_scale: Option<u16>,
    pub image: &'a dyn Fn(&ImageDesc) -> Option<ImageFit>,
}

pub(super) struct Ch<'p> {
    pub code: u16,
    pub format: &'p CharFormat,
    pub char_index: u32,
    pub outside: bool,
}

const NEWLINE: u16 = 0x0D;
const END: u16 = 0;
const TAB: u16 = 0x09;
const NBSP: u16 = 0xA0;

struct Resolved {
    font: Arc<Font>,
    draw: Option<(Arc<Font>, usize)>,
    px: f32,
    scale: f32,
    advance: f32,
}

impl Field<'_> {
    fn px(&self, cf: &CharFormat) -> f32 {
        let px = cf.size * 0.05;
        match self.font_scale {
            Some(k) => ((f64::from(k) * f64::from(px)) as f32) * 0.05,
            None => px,
        }
    }

    fn resolve(&self, ch: &Ch) -> Resolved {
        let font = run_font(self.lib, self.movie, self.font_id, ch.format.face.as_deref());
        let px = self.px(ch.format);
        let scale = px * 0.019_531_25;
        let (draw, advance) = match ch.code {
            NEWLINE | END => {
                let g = glyph_index(&font, ' ');
                (g.map(|g| (font.clone(), g)), advance_units(&font, g) * scale * 0.5)
            }
            TAB => (None, 0.0),
            code => match char::from_u32(u32::from(code)).and_then(|c| glyph_index(&font, c)) {
                Some(g) => (Some((font.clone(), g)), advance_units(&font, Some(g)) * scale),
                // PORT(choice): a character the run's font lacks takes the first fallback that has it — outside text
                // the disc's other fonts, then the packages' fonts, at the run's size; the console has no fallback
                // fonts and answers GetGlyphIndex -1: a box (0x827246B0), half an em.
                None => match self.fallback(code, ch.outside) {
                    Some((fb, g)) => {
                        let a = advance_units(&fb, Some(g)) * scale;
                        (Some((fb, g)), a)
                    }
                    None => (None, advance_units(&font, None) * scale),
                },
            },
        };
        Resolved { font, draw, px, scale, advance }
    }

    fn fallback(&self, code: u16, outside: bool) -> Option<(Arc<Font>, usize)> {
        let c = char::from_u32(u32::from(code))?;
        outside
            .then(|| self.lib.disc_glyph(c).map(|(f, g)| (f.clone(), g)))
            .flatten()
            .or_else(|| self.lib.fallback_fonts().iter().find_map(|fb| glyph_index(fb, c).map(|g| (fb.clone(), g))))
    }
}

fn tab_advance(px: f32, x: i32) -> f32 {
    let step = ((px * 2.0 + 8.0) * 0.125).floor() * 160.0;
    if step <= 0.0 {
        return 0.0;
    }
    ((x as f32 + step) / step).floor() * step - x as f32
}

pub(crate) fn entry_advance(v: i64) -> i32 {
    let m = (v.unsigned_abs() & 0xFFFF) as i32;
    if v < 0 { -m } else { m }
}

#[derive(Clone)]
struct Entry {
    draw: Option<(Arc<Font>, usize)>,
    font: Arc<Font>,
    px: f32,
    color: [f32; 4],
    char_index: u32,
    advance: i32,
    invisible: bool,
    spacer: bool,
    newline: bool,
    underline: bool,
    url: Option<Arc<str>>,
    chars: u8,
    no_glyph: bool,
    bold: bool,
    italic: bool,
    image: Option<(ImageRef, Option<ImageFit>)>,
}

impl Entry {
    fn mark(&self) -> Mark {
        let ink_right = if self.invisible {
            self.advance as f32
        } else if let Some((_, fit)) = &self.image {
            fit.map_or(0.0, |f| f.width)
        } else {
            match &self.draw {
                Some((f, g)) => glyph_ink_right(f, *g) * self.px * 20.0 / super::em_units(f),
                None => super::missing_box(self.px * 20.0)[2],
            }
        };
        Mark {
            char_index: self.char_index,
            chars: self.chars,
            invisible: self.invisible,
            newline: self.newline,
            underline: self.underline,
            no_glyph: self.no_glyph,
            color: self.color,
            ink_right,
            url: self.url.clone(),
        }
    }
}

#[derive(Clone, Default)]
struct LineState {
    x: i32,
    trimmed: i32,
    ascent: f32,
    descent: f32,
    leading: f32,
    spacers: u32,
    trailing: u32,
    chars: usize,
    prev: u16,
    adv: f32,
    rounded: i32,
    font: Option<Arc<Font>>,
    kerning: bool,
    newline: bool,
    last: bool,
}

pub(super) struct Doc<'o> {
    pub out: &'o mut TextLayout,
    pub y: i32,
    pub text_width: i32,
}

impl Doc<'_> {
    pub(super) fn place_line(
        &mut self,
        width: f32,
        p: &mut ParaPlace,
        (x11, x12): (i32, i32),
        (ascent, descent, font_leading): (f32, f32, f32),
    ) -> (Row, i32) {
        let leading = round(p.pf.leading.unwrap_or(font_leading));
        let height = round(ascent + descent);
        let (x, w) = match p.pf.align {
            Align::Right => (round(width).wrapping_sub(x12).max(0), x12),
            Align::Center => (p.left.wrapping_add(round((width - p.left as f32) * 0.5 - half(x12) as f32)).max(0), x12),
            Align::Left | Align::Justify => (p.left.wrapping_add(p.indent), x11),
        };
        self.text_width = self.text_width.max(x11.wrapping_add(p.left).wrapping_add(p.indent));
        let (y, align) = (self.y, p.pf.align);
        let row = Row {
            x,
            y,
            width: w,
            height,
            baseline: ascent as i32,
            leading,
            align,
            advances: Vec::new(),
            marks: Vec::new(),
        };
        let below = self.y.wrapping_sub(p.top).wrapping_add(height);
        self.y = self.y.wrapping_add(leading).wrapping_add(height);
        p.indent = 0;
        (row, below)
    }
}

pub(super) fn margin(v: f32) -> i32 {
    v as i32
}

impl Field<'_> {
    pub(super) fn paragraph(&self, chars: &[Ch], pf: &ParaFormat, doc: &mut Doc) -> i32 {
        let codes: Vec<u16> = chars.iter().map(|c| c.code).collect();
        let mut p = ParaPlace::new(pf, doc.y);
        let (mut s, mut entries) = (LineState::default(), Vec::<Entry>::new());
        let bullet = (pf.bullet == Some(true)).then(|| self.bullet(chars.first())).flatten();
        if let Some(b) = &bullet {
            (p.left, p.indent) = (700i32.wrapping_add(p.left), -300);
            s.x = 700;
            entries.push(b.clone());
        }
        let stops: &[u32] = pf.tab_stops.as_deref().unwrap_or(&[]);
        let mut stop = 0usize;
        let mut saved: Option<(usize, LineState, usize, usize)> = None;
        let (mut start, mut target) = (0usize, None::<usize>);
        let mut i = 0;
        while let Some(ch) = chars.get(i) {
            if target.is_none() && self.word_wrap && breaks::is_break(breaks::MODE_FORMATTER, s.prev, ch.code) {
                saved = Some((i, s.clone(), entries.len(), stop));
            }
            let image = ch.format.image.as_ref().filter(|_| ch.code != END);
            let r = self.resolve(ch);
            let space = image.is_none() && (ch.code == END || (ch.code != NBSP && is_space(ch.code)));
            let fit = image.and_then(|im| (self.image)(&im.0));
            let image_box = image.map(|im| match fit {
                Some(f) => (f.width, f.height, f.ty()),
                None => (im.0.width as f32, im.0.height as f32, 0.0),
            });
            let kern = match &s.font {
                Some(f) if s.kerning && s.last && image.is_none() => r.scale * kerning_units(f, s.prev, ch.code),
                _ => 0.0,
            };
            let spacing = round(s.adv + kern);
            let mut rounded = match image_box {
                Some((w, _, _)) => round(w),
                None => round(r.advance),
            };
            let w = if space { 0 } else { rounded };
            let mut x = s.x.wrapping_add(spacing);
            let overflow = target.is_none()
                && self.word_wrap
                && !space
                && self.width - (p.right as f32) < x.wrapping_add(w).wrapping_add(p.left).wrapping_add(p.indent) as f32;
            if overflow || target == Some(s.chars) {
                if overflow && self.japanese && s.font.is_some() {
                    let proposed = saved.as_ref().map_or(s.chars, |b| b.1.chars);
                    if let Some(end) = breaks::japanese_line_end(&codes, start, s.chars).map(|e| e.max(1))
                        && end != proposed
                    {
                        (s, saved, target, i) = (LineState::default(), None, Some(end), start);
                        entries.clear();
                        if start == 0
                            && let Some(b) = &bullet
                        {
                            s.x = 700;
                            entries.push(b.clone());
                            stop = 0;
                        }
                        continue;
                    }
                }
                if overflow && let Some((at, snap, kept, k)) = saved.take() {
                    entries.truncate(kept);
                    self.finish(snap, std::mem::take(&mut entries), &mut p, doc);
                    (s, start, i, stop) = (LineState::default(), at, at, k);
                    continue;
                }
                self.finish(std::mem::take(&mut s), std::mem::take(&mut entries), &mut p, doc);
                (start, target, saved, x) = (i, None, None, 0);
            }
            if s.last
                && let Some(last) = entries.last_mut()
            {
                last.advance = entry_advance(i64::from(spacing));
            }
            let mut entry = Entry {
                draw: r.draw.clone(),
                font: r.font.clone(),
                px: stored_px(r.px),
                color: ch.format.color,
                char_index: ch.char_index,
                advance: 0,
                invisible: false,
                spacer: false,
                newline: false,
                underline: ch.format.underline,
                url: ch.format.links().then(|| ch.format.url.clone()).flatten(),
                chars: 1,
                no_glyph: r.draw.is_none(),
                bold: ch.format.bold,
                italic: ch.format.italic,
                image: None,
            };
            let mut advance = r.advance;
            if let (Some(im), Some((_, height, ty))) = (image, image_box) {
                (entry.draw, entry.no_glyph, entry.underline, entry.px) = (None, true, false, 0.0);
                entry.image = Some((im.clone(), fit));
                advance = ((f64::from(rounded) + 40.0) as f32) as i32 as f32;
                s.ascent = s.ascent.max(-ty);
                s.descent = s.descent.max(height + ty);
                (s.trailing, s.trimmed) = (0, x.wrapping_add(w));
            } else if ch.code == NEWLINE || ch.code == END {
                (entry.invisible, entry.newline, rounded, s.newline) = (true, true, 0, true);
                if i == 0 {
                    s.metrics(&r);
                }
            } else {
                if space || ch.code == NBSP {
                    entry.spacer = true;
                    entry.invisible = r.draw.as_ref().is_none_or(|(f, g)| empty_box(f, *g, advance_units(f, Some(*g))));
                    s.spacers = s.spacers.wrapping_add(1);
                }
                if space {
                    s.trailing = s.trailing.wrapping_add(1);
                } else {
                    (s.trailing, s.trimmed) = (0, x.wrapping_add(w));
                }
                s.metrics(&r);
                if ch.code == TAB {
                    advance = match stops.get(stop) {
                        Some(&t) => {
                            stop += 1;
                            let at = (t as i32).wrapping_mul(20);
                            if at > x { (i64::from(at) - i64::from(x)) as f32 } else { advance }
                        }
                        None => tab_advance(r.px, x),
                    };
                }
            }
            entries.push(entry);
            let ls = ch.format.letter_spacing as i16 as i32 / 20;
            s.adv = if ls != 0 { (f64::from(ls) * 20.0 + f64::from(advance)) as f32 } else { advance };
            (s.rounded, s.x, s.prev, s.last) = (rounded, x, ch.code, true);
            if image.is_some() {
                s.kerning = false;
            } else {
                s.kerning = ch.format.kerning;
                s.font = Some(r.font);
            }
            s.chars += 1;
            i += 1;
        }
        self.finish(s, entries, &mut p, doc)
    }

    fn bullet(&self, first: Option<&Ch>) -> Option<Entry> {
        let ch = first?;
        let font = run_font(self.lib, self.movie, self.font_id, ch.format.face.as_deref());
        let draw = glyph_index(&font, '\u{2022}').map(|g| (font.clone(), g)).or_else(|| self.fallback(0x2022, false));
        Some(Entry {
            no_glyph: draw.is_none(),
            draw,
            font,
            px: stored_px(self.px(ch.format) * (2.0f64 / 3.0) as f32),
            color: ch.format.color,
            char_index: ch.char_index,
            advance: 300,
            invisible: false,
            spacer: false,
            newline: false,
            underline: false,
            url: None,
            chars: 0,
            bold: false,
            italic: false,
            image: None,
        })
    }

    fn finish(&self, s: LineState, mut entries: Vec<Entry>, p: &mut ParaPlace, doc: &mut Doc) -> i32 {
        if s.last
            && let Some(last) = entries.last_mut()
        {
            last.advance = entry_advance(i64::from(round(s.adv)));
        }
        let mut x11 = s.x.wrapping_add(if s.font.is_some() { s.rounded } else { round(s.adv) });
        let mut x12 = s.trimmed;
        if matches!(p.pf.align, Align::Right | Align::Center) {
            (x11, x12) = (x11.wrapping_add(p.right), x12.wrapping_add(p.right));
        }
        (x11, x12) = (x11.max(0), x12.max(0));
        let n = s.spacers.wrapping_sub(s.trailing);
        if p.pf.align == Align::Justify && !s.newline && self.word_wrap && n != 0 {
            let z = |v: i32| i64::from(v as u32);
            let extra = z((f64::from(self.width) - 30.0) as i32) - z(p.right) - z(p.left) - z(p.indent) - z(x12);
            if extra > 0 {
                let per = ((extra as u64 & 0xFFFF_FFFF) / u64::from(n)) as i64;
                for e in entries.iter_mut().filter(|e| e.spacer) {
                    e.advance = entry_advance(i64::from(e.advance) + per);
                }
                x11 = x11.wrapping_add(extra as i32);
            }
        }
        let (mut row, below) = doc.place_line(self.width, p, (x11, x12), (s.ascent, s.descent, s.leading));
        let line = u32::try_from(doc.out.rows.len()).unwrap_or(u32::MAX);
        row.advances = entries.iter().map(|e| e.advance).collect();
        row.marks = entries.iter().map(Entry::mark).collect();
        for (k, e) in entries.iter().enumerate().filter(|(_, e)| !e.invisible) {
            let at = (line, u32::try_from(k).unwrap_or(u32::MAX), e.char_index);
            if let Some((_, fit)) = &e.image {
                let Some(fit) = fit else { continue };
                let mut g = PlacedGlyph::new(empty_font(), Some(0), 0.0, e.color, at, e.advance);
                (g.index, g.ink_right, g.image) = (usize::MAX, fit.width, Some(*fit));
                doc.out.glyphs.push(g);
                continue;
            }
            let (font, index) = match &e.draw {
                Some((f, g)) => (f.clone(), Some(*g)),
                None => (e.font.clone(), None),
            };
            let mut g = PlacedGlyph::new(font, index, e.px, e.color, at, e.advance);
            (g.faux_bold, g.faux_italic) = (e.bold && g.font.flags & 1 == 0, e.italic && g.font.flags & 2 == 0);
            doc.out.glyphs.push(g);
        }
        doc.out.rows.push(row);
        below
    }
}

impl LineState {
    fn metrics(&mut self, r: &Resolved) {
        let (a, d, l) = line_metrics(&r.font, r.scale);
        (self.ascent, self.descent, self.leading) = (self.ascent.max(a), self.descent.max(d), self.leading.max(l));
    }
}

pub(super) struct ParaPlace<'p> {
    pub pf: &'p ParaFormat,
    pub left: i32,
    pub right: i32,
    pub indent: i32,
    pub top: i32,
}

impl<'p> ParaPlace<'p> {
    pub(super) fn new(pf: &'p ParaFormat, top: i32) -> Self {
        let left = margin(pf.left_margin).wrapping_add(margin(pf.block_indent.unwrap_or(0.0)));
        ParaPlace { pf, left, right: margin(pf.right_margin), indent: margin(pf.indent), top }
    }
}
