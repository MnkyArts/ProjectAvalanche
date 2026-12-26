use super::*;

pub(super) fn new_text_state(lib: &Library, movie: MovieId, e: &Arc<EditText>, roots: &[MovieId]) -> TextState {
    let (default_char, default_para) = text::default_formats(e);
    let html = e.flags2 & EditText::HTML != 0;
    let (wrap, multiline) = (e.flags1 & EditText::WORD_WRAP != 0, e.flags1 & EditText::MULTILINE != 0);
    let auto = e.flags2 & EditText::AUTO_SIZE != 0;
    let mut t = TextState {
        def: e.clone(),
        html,
        html_flag: html,
        source: e.initial_text.clone().unwrap_or_default(),
        paragraphs: Vec::new(),
        default_char,
        default_para,
        bounds: RectF::from_swf(&e.bounds),
        layout: TextLayout::default(),
        auto_size: AutoSize::None,
        auto_width: auto && !(wrap && multiline),
        auto_height: auto,
        word_wrap: wrap,
        multiline,
        text_auto_size: TextAutoSize::None,
        corner_stale: false,
        condense_white: false,
        font_scale: None,
        valign: 0,
        style_sheet: None,
        images: Vec::new(),
        links: false,
        link_table: None,
    };
    reparse(&mut t);
    relayout(lib, movie, &mut t, roots);
    t
}

pub(crate) fn mentions_image(s: &str) -> bool {
    s.as_bytes().windows(4).any(|w| w[0] == b'<' && w[1..].eq_ignore_ascii_case(b"img"))
}

pub(super) fn reparse(t: &mut TextState) {
    if t.html {
        let opts = text::HtmlOptions {
            multiline: t.multiline,
            condense_white: t.condense_white,
            sheet: t.style_sheet.as_deref(),
        };
        let html = text::read_html(&t.source, &t.default_char, &t.default_para, &opts);
        (t.paragraphs, t.images, t.links) = (html.paragraphs, html.images, html.links);
    } else {
        t.paragraphs = text::plain(&t.source, &t.default_char, &t.default_para);
        (t.images, t.links) = (Vec::new(), false);
    }
    t.link_table = None;
    if t.style_sheet.is_some() && t.links {
        build_link_table(t);
    }
}

pub(super) fn build_link_table(t: &mut TextState) {
    let links = text::link_ranges(&t.paragraphs)
        .into_iter()
        .map(|(range, _)| Link { saved: text::formats_in(&t.paragraphs, range.clone()), range, active: 0, hovered: 0 })
        .collect();
    t.link_table = Some(LinkTable { links, ..LinkTable::default() });
}

pub(super) fn set_style_sheet(t: &mut TextState, sheet: Option<std::sync::Arc<text::StyleSheet>>) {
    t.style_sheet = sheet;
    t.link_table = None;
    let Some(sheet) = t.style_sheet.clone() else { return };
    build_link_table(t);
    let styles: Vec<&text::Style> = ["a", "a:link"].iter().filter_map(|n| sheet.get(text::StyleKind::Tag, n)).collect();
    if styles.is_empty() {
        return;
    }
    let ranges: Vec<std::ops::Range<u32>> =
        t.link_table.iter().flat_map(|l| l.links.iter().map(|k| k.range.clone())).collect();
    for r in ranges.iter().cloned() {
        text::format_range(&mut t.paragraphs, r, &mut |cf| styles.iter().for_each(|s| s.apply_char(cf)));
    }
    if let Some(table) = &mut t.link_table {
        for l in &mut table.links {
            l.saved = text::formats_in(&t.paragraphs, l.range.clone());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEvent {
    Press,
    Release,
    Over,
    Out,
}

pub(super) fn link_event(t: &mut TextState, ev: LinkEvent, at: Option<std::ops::Range<u32>>) -> bool {
    let Some(table) = t.link_table.as_mut() else { return false };
    let overlaps = |r: &std::ops::Range<u32>, a: &std::ops::Range<u32>| r.start < a.end && a.start < r.end;
    let find = |table: &LinkTable| at.as_ref().and_then(|a| table.links.iter().position(|l| overlaps(&l.range, a)));
    let (idx, style) = match ev {
        LinkEvent::Press | LinkEvent::Over => {
            let press = ev == LinkEvent::Press;
            let idx = if table.current == 0 {
                let Some(i) = find(table) else { return false };
                table.current = i + 1;
                i
            } else {
                if (press && table.pressed) || (!press && table.hover) {
                    return false;
                }
                let i = table.current - 1;
                let l = &mut table.links[i];
                let n = if press { &mut l.active } else { &mut l.hovered };
                if *n != 0 {
                    *n += 1;
                    if press {
                        table.pressed = true;
                    } else {
                        table.hover = true;
                    }
                    return false;
                }
                i
            };
            if press {
                table.pressed = true;
            } else {
                table.hover = true;
            }
            let l = &mut table.links[idx];
            if !press && l.active != 0 {
                return false;
            }
            let n = if press { &mut l.active } else { &mut l.hovered };
            *n += 1;
            if *n != 1 {
                return false;
            }
            (idx, Some(if press { "a:active" } else { "a:hover" }))
        }
        LinkEvent::Release | LinkEvent::Out => {
            let release = ev == LinkEvent::Release;
            if table.current == 0 || (release && !table.pressed) || (!release && !table.hover) {
                return false;
            }
            let idx = table.current - 1;
            if release {
                table.pressed = false;
                if !table.hover {
                    table.current = 0;
                }
            } else {
                table.hover = false;
                if !table.pressed {
                    table.current = 0;
                }
            }
            let l = &mut table.links[idx];
            let (n, other) = if release { (&mut l.active, l.hovered) } else { (&mut l.hovered, l.active) };
            if *n == 0 {
                (idx, None)
            } else {
                *n -= 1;
                if *n != 0 {
                    return false;
                }
                (idx, (other != 0).then_some(if release { "a:hover" } else { "a:active" }))
            }
        }
    };
    let Some(l) = t.link_table.as_ref().and_then(|tb| tb.links.get(idx)) else { return false };
    let (range, saved) = (l.range.clone(), l.saved.clone());
    text::set_formats(&mut t.paragraphs, range.start, &saved);
    let sheet = t.style_sheet.clone();
    if let (Some(name), Some(sheet)) = (style, sheet)
        && let Some(state) = sheet.get(text::StyleKind::Tag, name)
    {
        let styles: Vec<&text::Style> = ["a", "a:link"]
            .iter()
            .filter_map(|n| sheet.get(text::StyleKind::Tag, n))
            .chain(std::iter::once(state))
            .collect();
        text::format_range(&mut t.paragraphs, range, &mut |cf| styles.iter().for_each(|s| s.apply_char(cf)));
    }
    true
}

pub(crate) fn link_at(t: &TextState, x: f32, y: f32) -> Option<(std::ops::Range<u32>, std::sync::Arc<str>)> {
    if !t.html || !t.links {
        return None;
    }
    let (at, url) = t.layout.link_at(x, y)?;
    let range = text::link_ranges(&t.paragraphs).into_iter().find(|(r, _)| r.contains(&at)).map(|(r, _)| r)?;
    Some((range, url))
}

impl Player {
    pub fn root_movies(&self) -> Vec<MovieId> {
        self.roots.head_first()
    }

    pub fn relayout_texts(&mut self, lib: &Library) -> usize {
        let roots = self.root_movies();
        let mut n = 0;
        for slot in self.slots.iter_mut() {
            let Some(inst) = slot.instance.as_mut() else { continue };
            let movie = inst.movie;
            if let InstanceKind::EditText(t) = &mut inst.kind {
                relayout(lib, movie, t, &roots);
                n += 1;
            }
        }
        n
    }

    pub fn relayout_pending(&mut self, lib: &Library) -> usize {
        lib.text_budget().refill();
        let roots = self.root_movies();
        let mut n = 0;
        for slot in self.slots.iter_mut() {
            let Some(inst) = slot.instance.as_mut() else { continue };
            let movie = inst.movie;
            if let InstanceKind::EditText(t) = &mut inst.kind
                && t.layout.pending
            {
                relayout(lib, movie, t, &roots);
                n += 1;
            }
        }
        n
    }
}

pub(super) fn relayout(lib: &Library, movie: MovieId, t: &mut TextState, roots: &[MovieId]) {
    let image = |d: &text::ImageDesc| lib.text_image(movie, &d.src, roots).and_then(|b| text::ImageFit::new(b, d));
    let opts = text::LayoutOptions { font_scale: t.font_scale, image: &image };
    t.layout = text::layout_with(lib, movie, t.def.font_id, &t.paragraphs, t.bounds, t.word_wrap, &opts);
    let mut valign = t.valign;
    apply_auto_size(t, valign);
    if t.text_auto_size != TextAutoSize::None {
        if !t.multiline && valign == 0 {
            valign = 3;
        }
        apply_text_auto_size(t);
    }
    if !(t.auto_height || valign == 0) {
        align_vertically(t, valign);
    }
    if t.auto_width || t.text_auto_size != TextAutoSize::None {
        realign(&mut t.layout);
    }
    let (tw, th) = (t.layout.text_width, t.layout.text_height);
    t.layout.fits = t.def.flags1 & EditText::READ_ONLY != 0 && tw <= t.bounds.width() && th <= t.bounds.height();
    text::place(&mut t.layout);
}

fn apply_auto_size(t: &mut TextState, valign: u8) {
    let b = t.bounds;
    let mut nb = b;
    if t.auto_width {
        let w = f64::from(t.layout.text_width) + 80.0;
        let x0 = match t.auto_size {
            AutoSize::Right => (f64::from(b.x1) - w) as f32,
            AutoSize::Center => {
                let half_field = (f64::from(b.x1 - b.x0) * 0.5) as f32;
                (f64::from((f64::from(half_field) - f64::from((w * 0.5) as f32)) as f32) + f64::from(b.x0)) as f32
            }
            AutoSize::Left | AutoSize::None => b.x0,
        };
        (nb.x0, nb.x1) = (x0, (f64::from(x0) + w) as f32);
    }
    if t.auto_height {
        let h = t.layout.text_height + 80.0;
        match valign {
            3 => {
                nb.y0 = ((b.y1 - b.y0) * 0.5 - h * 0.5) + b.y0;
                nb.y1 = nb.y0 + h;
            }
            2 => {
                nb.y0 = b.y1 - h;
                nb.y1 = nb.y0 + h;
            }
            _ => nb.y1 = (f64::from(b.y0) + f64::from(t.layout.text_height) + 80.0) as f32,
        }
    }
    if nb != b {
        t.bounds = nb;
        let g = text::GUTTER;
        t.layout.text_rect = RectF { x0: nb.x0 + g, y0: nb.y0 + g, x1: nb.x1 - g, y1: nb.y1 - g };
    }
}

pub(crate) fn auto_size_flags(t: &mut TextState) {
    let on = t.auto_size != AutoSize::None;
    (t.auto_width, t.auto_height) = (on && !t.word_wrap, on);
}

fn apply_text_auto_size(t: &mut TextState) {
    let b = t.bounds;
    let g = f64::from(text::GUTTER);
    let (top, right, bottom) =
        ((f64::from(b.y0) + g) as f32, (f64::from(b.x1) - g) as f32, (f64::from(b.y1) - g) as f32);
    let left = (f64::from(b.x0) + g) as f32;
    let (aw, ah) = (right - left, bottom - top);
    let (tw, th) = (t.layout.text_width as i32, t.layout.text_height as i32);
    let mut k = match t.text_auto_size {
        TextAutoSize::None => return,
        TextAutoSize::Shrink => {
            let kx = if aw < tw as f32 { f64::from(aw / tw as f32) } else { 1.0 };
            let ky = if ah < th as f32 { f64::from(ah / th as f32) } else { 1.0 };
            kx.min(ky)
        }
        TextAutoSize::Fit => {
            let max = f64::from(f32::MAX);
            let kx = if tw > 19 { f64::from(aw / tw as f32) } else { max };
            let ky = if th > 19 { f64::from(ah / th as f32) } else { max };
            let k = kx.min(ky);
            if k == max { 1.0 } else { k }
        }
    };
    if k == 1.0 {
        return;
    }
    let smallest = text::min_line_height(&t.layout);
    if smallest > 0 && ((f64::from(smallest) * k) as f32) < 120.0 {
        k = f64::from((120.0 / f64::from(smallest)) as f32);
    }
    t.layout.text_width = ((f64::from(tw) * k) as i32) as f32;
    t.layout.text_height = ((f64::from(th) * k) as i32) as f32;
    text::scale_lines(&mut t.layout, k);
}

fn align_vertically(t: &mut TextState, valign: u8) {
    let b = t.bounds;
    let g = f64::from(text::GUTTER);
    let (top0, bottom) = ((f64::from(b.y0) + g) as f32, (f64::from(b.y1) - g) as f32);
    let inset = RectF { x0: (f64::from(b.x0) + g) as f32, y0: top0, x1: (f64::from(b.x1) - g) as f32, y1: bottom };
    let avail = bottom - top0;
    let th = f64::from(t.layout.text_height as u32);
    let tr = t.layout.text_rect;
    let half = |a: f32, h: f64| (f64::from(a) * 0.5 - f64::from((h * 0.5) as f32)) as f32;
    if f64::from(avail) > th {
        let top = match valign {
            1 => top0,
            2 => (f64::from(bottom) - th) as f32,
            3 => (f64::from(half(avail, th)) + f64::from(top0)) as f32,
            _ => tr.y0,
        };
        let rect = if valign == 1 { inset } else { tr };
        t.layout.text_rect = RectF { y0: top, ..rect };
        return;
    }
    if valign != 2 && valign != 3 {
        t.layout.text_rect = RectF { y0: top0, ..inset };
        return;
    }
    let rows = &t.layout.rows;
    let last = text::last_visible_line(rows, tr.height());
    let mut acc = 0.0f32;
    for (n, r) in rows.get(..=last).unwrap_or(&[]).iter().rev().enumerate() {
        let h = r.height.wrapping_add(if n != 0 { r.leading } else { 0 });
        let next = (f64::from(h) + f64::from(acc)) as f32;
        if avail < next {
            break;
        }
        acc = next;
    }
    let top = if valign == 2 {
        (f64::from(bottom) - f64::from(acc)) as f32
    } else {
        (f64::from(half(avail, f64::from(acc))) + f64::from(top0)) as f32
    };
    t.layout.text_rect = RectF { y0: top, ..inset };
}

fn fctiwz(v: f64) -> i32 {
    if v.is_nan() { i32::MIN } else { v as i32 }
}

pub(crate) fn round_half_away(v: f64) -> i32 {
    fctiwz(if v <= 0.0 { v - 0.5 } else { v + 0.5 })
}

pub(crate) fn corner(m: &Mat2d, b: &RectF) -> (i32, i32) {
    let (x0, y0) = (f64::from(b.x0), f64::from(b.y0));
    let x = f64::from(m.a).mul_add(x0, f64::from(m.c) * y0) + f64::from(m.tx);
    let y = f64::from(m.b).mul_add(x0, f64::from(m.d) * y0) + f64::from(m.ty);
    (round_half_away(x), round_half_away(y))
}

pub(crate) fn corner_setter_value(m: &Mat2d, b: &RectF, twips: f64, vertical: bool) -> f64 {
    let f = twips as f32;
    let (ix, iy) = if vertical { (0.0, f) } else { (f, f) };
    let (ox, oy) = inverse_apply(m, ix, iy);
    let w =
        if vertical { m.b.mul_add(ox, m.d * (oy - b.y0)) + m.ty } else { oy.mul_add(m.c, m.a * (ox - b.x0)) + m.tx };
    f64::from(w * 0.05f32)
}

pub(crate) fn inverse_apply(m: &Mat2d, x: f32, y: f32) -> (f32, f32) {
    let inv = m.scaleform_inverse();
    (inv.c.mul_add(y, inv.a * x) + inv.tx, inv.b.mul_add(x, inv.d * y) + inv.ty)
}

pub(crate) fn set_size(lib: &Library, movie: MovieId, t: &mut TextState, vertical: bool, v: f64, roots: &[MovieId]) {
    let mut r = t.bounds;
    let edge = (v * 20.0) as f32;
    if vertical {
        r.y1 = edge + r.y0;
    } else {
        r.x1 = edge + r.x0;
    }
    set_view_rect(lib, movie, t, r, roots);
    t.corner_stale = true;
}

fn set_view_rect(lib: &Library, movie: MovieId, t: &mut TextState, r: RectF, roots: &[MovieId]) {
    let old = t.bounds;
    if r.x0 == old.x0 && r.x1 == old.x1 && r.y0 == old.y0 && r.y1 == old.y1 {
        return;
    }
    let g = text::GUTTER;
    t.bounds = r;
    t.layout.text_rect = RectF { x0: r.x0 + g, y0: r.y0 + g, x1: r.x1 - g, y1: r.y1 - g };
    let size = |a: f32, b: f32| ((b - a) as i64) as u32;
    let (ow, oh, nw, nh) = (size(old.x0, old.x1), size(old.y0, old.y1), size(r.x0, r.x1), size(r.y0, r.y1));
    let fits = t.layout.fits;
    let left_anchor = !matches!(t.auto_size, AutoSize::Right | AutoSize::Center);
    let width_keeps = ow == nw
        || (!t.word_wrap
            && (ow <= nw || !fits)
            && left_anchor
            && t.paragraphs.iter().all(|p| p.format.align == text::Align::Left));
    let height_keeps = if matches!(t.valign, 2 | 3) { oh == nh } else { oh <= nh || !fits };
    if t.text_auto_size == TextAutoSize::None && width_keeps && height_keeps {
        return;
    }
    relayout(lib, movie, t, roots);
}

fn realign(l: &mut TextLayout) {
    let w = l.text_rect.x1 - l.text_rect.x0;
    for r in &mut l.rows {
        r.x = match r.align {
            text::Align::Right => text::round(w).wrapping_sub(r.width).max(0),
            text::Align::Center => text::round((f64::from(w) * 0.5) as f32).wrapping_sub(r.width / 2).max(0),
            _ => continue,
        };
    }
}
