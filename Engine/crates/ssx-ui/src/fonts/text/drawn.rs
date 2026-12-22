use super::{PlacedGlyph, TextLayout};

#[derive(Debug)]
pub struct Drawn<'a> {
    pub lines: usize,
    pub glyphs: Vec<&'a PlacedGlyph>,
    pub clip: bool,
}

impl TextLayout {
    pub fn drawn(&self) -> Drawn<'_> {
        let tr = self.text_rect;
        let limit = tr.height() + 20.0;
        let boxes = &self.line_boxes;
        let lines = boxes
            .iter()
            .enumerate()
            .take_while(|&(i, &(top, h))| if i == 0 { top <= limit } else { top + h <= limit })
            .count();
        let mut clip = boxes.first().is_some_and(|&(top, h)| h > 0.0 && top <= limit && limit < top + h);
        let mut ended = u32::MAX;
        let mut glyphs = Vec::with_capacity(self.glyphs.len());
        for gl in &self.glyphs {
            if gl.line as usize >= lines || gl.line == ended {
                continue;
            }
            let right = gl.x + gl.ink_right;
            if right <= tr.x0 && !gl.missing {
                continue;
            }
            if gl.x >= tr.x1 {
                ended = gl.line;
                continue;
            }
            clip |= (gl.x < tr.x0 && tr.x0 < right) || (gl.x < tr.x1 && tr.x1 < right);
            glyphs.push(gl);
        }
        Drawn { lines, glyphs, clip: clip && !self.fits }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{PlacedGlyph, TextLayout};
    use crate::geom::RectF;
    use ssx_formats::gfx::text::Font;

    fn glyph(font: &Arc<Font>, x: f32, ink: f32) -> PlacedGlyph {
        PlacedGlyph {
            font: font.clone(),
            index: 0,
            x,
            y: 300.0,
            scale: 1.0,
            px: 20.0,
            color: [1.0; 4],
            line: 0,
            ink_right: ink,
            advance: ink,
            char_index: 0,
            entry: 0,
            dx: 0.0,
            dy: 0.0,
            nudge: [0.0; 2],
            missing: false,
            faux_bold: false,
            faux_italic: false,
            image: None,
        }
    }

    fn layout(pens: &[f32], fits: bool) -> TextLayout {
        let font = Arc::new(Font {
            version: 2,
            id: 1,
            flags: 0,
            language: 0,
            name: "Box".into(),
            glyphs: Vec::new(),
            codes: Vec::new(),
            layout: None,
            unk_trailing_layout: None,
        });
        TextLayout {
            glyphs: pens.iter().map(|&x| glyph(&font, x, 200.0)).collect(),
            line_boxes: vec![(0.0, 360.0)],
            text_rect: RectF { x0: 40.0, y0: 40.0, x1: 1040.0, y1: 440.0 },
            fits,
            ..TextLayout::default()
        }
    }

    #[test]
    fn a_glyph_across_the_right_edge_clips_and_one_past_it_ends_the_line() {
        let l = layout(&[40.0, 240.0, 440.0, 640.0, 940.0, 1140.0], false);
        let d = l.drawn();
        assert_eq!((d.lines, d.glyphs.len(), d.clip), (1, 5, true));
        let l = layout(&[40.0, 240.0, 440.0, 640.0, 840.0], false);
        assert!(!l.drawn().clip);
        let l = layout(&[40.0, 240.0, 440.0, 640.0, 940.0], true);
        assert!(!l.drawn().clip);
    }

    #[test]
    fn a_glyph_left_of_the_rectangle_is_skipped_and_one_across_its_left_edge_clips() {
        let l = layout(&[-400.0, -100.0, 140.0], false);
        let d = l.drawn();
        assert_eq!((d.glyphs.len(), d.clip), (2, true));
    }
}
