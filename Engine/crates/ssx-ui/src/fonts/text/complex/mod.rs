pub mod itemize;
pub mod lines;
pub mod shape;

use std::sync::Arc;

use harfrust::Language;
use icu_properties::props::Script;
use ssx_formats::gfx::text::Font;

use super::format::{Doc, ParaPlace, round, run_font};
use super::{Align, CharFormat, Mark, Paragraph, PlacedGlyph, em_units, glyph_ink_right, isolate, metrics};
use crate::bidi::{Class, class};
use crate::library::{Library, MovieId};
use crate::ot::Converted;
use shape::Src;

// PORT(choice): 16 384 characters per paragraph (a hostile package movie may set any text; about 6 ms of shaping at the
// measured 0.4 µs per Arabic character); the original has no fallback fonts.
pub const MAX_PARAGRAPH_CHARS: usize = 16_384;

pub struct Field<'a> {
    pub lib: &'a Library,
    pub movie: MovieId,
    pub font_id: Option<u16>,
    pub word_wrap: bool,
    pub width: f32,
}

pub fn game_layout_draws(lib: &Library, runs: &[(Option<Arc<Font>>, &str)], outside: &[bool]) -> bool {
    let mut low = true;
    let mut at = 0;
    for (font, text) in runs {
        for c in text.chars() {
            let out = outside.get(at).copied().unwrap_or(false);
            at += 1;
            if isolate::is_mark(c) {
                continue;
            }
            low &= u32::from(c) < 0x300;
            if let Some(font) = font
                && itemize::df3_glyph(lib, font, c, out).is_none()
                && itemize::ot_draws(lib, c, out)
            {
                return false;
            }
        }
    }
    if low {
        return true;
    }
    let chars: Vec<char> = runs.iter().flat_map(|(_, t)| t.chars()).filter(|&c| !isolate::is_mark(c)).collect();
    !needs_complex(&chars)
}

pub fn needs_complex(chars: &[char]) -> bool {
    !(chars.iter().all(|&c| !itemize::needs_bidi(class::of(c)) && itemize::simple_script(itemize::script_of(c)))
        && itemize::clusters(chars).iter().all(|&(a, b)| b - a == 1))
}

// PORT(choice): the language from the paragraph's kana / Hangul (a name carries no language tag; a Chinese name gets
// the Japanese forms of the shipped font, `locl` decides between them); the player's language setting as a hint is
// round text2's decision; the original has no fallback fonts.
fn language(chars: &[char]) -> Option<Language> {
    let has = |s: Script| chars.iter().any(|&c| itemize::script_of(c) == s);
    let tag = if has(Script::Hiragana) || has(Script::Katakana) {
        "ja"
    } else if has(Script::Hangul) {
        "ko"
    } else {
        return None;
    };
    tag.parse().ok()
}

pub fn paragraph(f: &Field<'_>, para: &Paragraph, char_base: u32, doc: &mut Doc) -> i32 {
    let mut chars: Vec<char> = Vec::new();
    let mut run_of: Vec<usize> = Vec::new();
    let formats: Vec<&CharFormat> = para.runs.iter().map(|r| &r.format).collect();
    let run_fonts: Vec<Option<Arc<Font>>> =
        para.runs.iter().map(|r| Some(run_font(f.lib, f.movie, f.font_id, r.format.face.as_deref()))).collect();
    for (ri, r) in para.runs.iter().enumerate() {
        for c in r.text.chars().take(MAX_PARAGRAPH_CHARS.saturating_sub(chars.len())) {
            chars.push(c);
            run_of.push(ri);
        }
    }
    let run_metrics: Vec<Option<(f32, f32, f32)>> =
        run_fonts.iter().zip(&formats).map(|(fo, fm)| fo.as_ref().map(|fo| metrics(fo, fm.size))).collect();
    let end_metrics = metrics(&run_font(f.lib, f.movie, f.font_id, para.end.face.as_deref()), para.end.size);
    let classes: Vec<Class> = chars.iter().map(|&c| class::of(c)).collect();
    let (levels, bidi_paras) = itemize::levels(&chars, &classes);
    let bidi_on = classes.iter().any(|&c| itemize::needs_bidi(c));
    let outside = isolate::outside(chars.iter().copied());
    let clusters = itemize::itemize(f.lib, &chars, &levels, &run_of, &run_fonts, &outside);
    let text = shape::Text {
        chars: &chars,
        levels: &levels,
        run_of: &run_of,
        formats: &formats,
        run_fonts: &run_fonts,
        language: language(&chars),
    };
    let mut units = shape::units(&text, &clusters);
    let mut brk = lines::breaks(&chars, &classes, &units);
    let mut p = ParaPlace::new(&para.format, doc.y);
    let (left, right, indent) = (p.left as f32, p.right as f32, p.indent as f32);
    let avail = |first: bool| f.width - left - right - if first { indent } else { 0.0 };
    let mut below = 0;
    for line in lines::fill(&text, &clusters, &classes, &mut units, &mut brk, f.word_wrap, avail) {
        let c0 = units.get(line.0).map_or(0, |u| u.start);
        let base = bidi_paras.iter().find(|p| c0 < p.0).or(bidi_paras.last()).map_or(0, |p| p.1);
        let (order, width) = lines::visual(&units, line, &classes, &levels, base, bidi_on);
        // PORT(choice): a line's ascent and descent are its runs' fonts' (a fallback glyph's taller ink, e.g. a
        // Devanagari or Thai mark stack, overhangs the line as the game path's fallback glyphs do); the shipped fonts'
        // own metrics would change line heights between scripts; the original has no fallback fonts.
        let line_metrics = if line.0 == line.1 {
            end_metrics
        } else {
            units[line.0..line.1]
                .iter()
                .filter_map(|u| run_metrics[u.run])
                .fold((0.0f32, 0.0f32, 0.0f32), |m, i| (m.0.max(i.0), m.1.max(i.1), m.2.max(i.2)))
        };
        let w = round(width).wrapping_add(if matches!(p.pf.align, Align::Right | Align::Center) { p.right } else { 0 });
        let (mut row, line_below) = doc.place_line(f.width, &mut p, (w.max(0), w.max(0)), line_metrics);
        below = line_below;
        let line_no = u32::try_from(doc.out.rows.len()).unwrap_or(u32::MAX);
        let converted = lines::convert(&units, &order, f.lib.text_budget());
        let mut pen = 0.0f32;
        for &u in &order {
            let unit = &units[u];
            for (gi, g) in unit.glyphs.iter().enumerate().filter(|_| !unit.space) {
                let (font, index, missing) = match &g.src {
                    Src::Df3(font, index) => (font.clone(), *index, false),
                    Src::Missing(font) => (font.clone(), 0, true),
                    Src::Ot(..) => match converted.get(&(u, gi)) {
                        Some(Some(Converted::Glyph(font))) => (font.clone(), 0, false),
                        Some(Some(Converted::Refused)) => continue,
                        _ => {
                            doc.out.pending = true;
                            continue;
                        }
                    },
                };
                let scale = g.scale;
                let fmt = formats[unit.run];
                let (faux_bold, faux_italic) = (fmt.bold && font.flags & 1 == 0, fmt.italic && font.flags & 2 == 0);
                doc.out.glyphs.push(PlacedGlyph {
                    ink_right: if missing { 0.0 } else { glyph_ink_right(&font, index) * scale },
                    px: scale * em_units(&font) / 20.0,
                    font,
                    index,
                    x: 0.0,
                    y: 0.0,
                    scale,
                    color: unit.color,
                    line: line_no,
                    advance: g.advance,
                    char_index: char_base.saturating_add(u32::try_from(unit.start).unwrap_or(u32::MAX)),
                    entry: u32::MAX,
                    dx: pen + g.dx,
                    dy: g.dy,
                    nudge: [0.0; 2],
                    missing,
                    faux_bold,
                    faux_italic,
                    image: None,
                });
            }
            let fmt = formats[unit.run];
            let next = pen + unit.advance;
            row.advances.push(round(next).wrapping_sub(round(pen)));
            row.marks.push(Mark {
                char_index: char_base.saturating_add(u32::try_from(unit.start).unwrap_or(u32::MAX)),
                chars: u8::try_from(unit.end.saturating_sub(unit.start)).unwrap_or(u8::MAX),
                invisible: unit.space,
                underline: fmt.underline,
                color: unit.color,
                ink_right: unit.advance,
                url: fmt.url.clone(),
                ..Mark::default()
            });
            pen = next;
        }
        doc.out.rows.push(row);
    }
    below
}

#[cfg(test)]
mod tests;
