use std::ops::Range;
use std::sync::Arc;

use super::ctype::{is_alnum, is_digit, is_space, lower};
use super::style::{Display, Kind, StyleSheet};
use super::{Align, CharFormat, ImageAlign, ImageDesc, ImageRef, ParaFormat, Paragraph, Run};

const CR: u16 = 0x0D;
const LF: u16 = 0x0A;

fn entity(s: &[u16]) -> Option<(u32, usize)> {
    let named = |name: &str| name.len() <= s.len() && name.bytes().zip(s).all(|(b, &c)| lower(c) == u16::from(b));
    for (name, c) in [("quot;", 0x22), ("apos;", 0x27), ("nbsp;", 0xA0), ("amp;", 0x26), ("lt;", 0x3C), ("gt;", 0x3E)] {
        if named(name) {
            return Some((c, name.len()));
        }
    }
    if s.len() < 2 || s[0] != 0x23 {
        return None;
    }
    let hex = lower(s[1]) == u16::from(b'x');
    let digits = &s[1 + usize::from(hex)..];
    if !hex && !is_digit(digits[0], false) {
        return None;
    }
    let mut value = 0u32;
    let mut n = 0;
    for &c in digits.iter().take_while(|&&c| c != 0x3B) {
        if !is_digit(c, hex) {
            return None;
        }
        value = if hex { value << 4 | digit_value(c) } else { value.wrapping_mul(10).wrapping_add(digit_value(c)) };
        n += 1;
    }
    if value == u32::MAX {
        return None;
    }
    let semi = usize::from(digits.get(n) == Some(&0x3B));
    Some((value, 1 + usize::from(hex) + n + semi))
}

fn digit_value(c: u16) -> u32 {
    let l = u32::from(lower(c));
    if l <= 0x39 { l & 0xF } else { ((l - 1) & 0xF) + 10 }
}

pub fn decode_entities(s: &str) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    let mut out = Vec::with_capacity(units.len());
    let mut i = 0;
    while let Some(&c) = units.get(i) {
        match entity(&units[i + 1..]).filter(|_| c == 0x26) {
            Some((v, n)) => {
                out.push(v as u16);
                i += 1 + n;
            }
            None => {
                out.push(c);
                i += 1;
            }
        }
    }
    units_to_string(&out)
}

// PORT(choice): a lone surrogate (an entity's value, a unit the game keeps) becomes U+FFFD — a Rust string holds no
// lone surrogates; no font of the disc has either, so both draw as the missing glyph's box (0x827246B0).
pub(super) fn units_to_string(units: &[u16]) -> String {
    char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

pub(super) fn hex(v: &[u16]) -> Option<u32> {
    if v.is_empty() || !v.iter().all(|&c| is_digit(c, true)) {
        return None;
    }
    Some(v.iter().fold(0u32, |acc, &c| acc << 4 | digit_value(c)))
}

fn integer(v: &[u16]) -> Option<i32> {
    let (sign, digits) = match v.first() {
        None => return None,
        Some(0x2D) => (-1i32, &v[1..]),
        Some(0x2B) => (1, &v[1..]),
        Some(_) => (1, v),
    };
    let mut n = 0i32;
    for &c in digits {
        if !is_digit(c, false) {
            return None;
        }
        n = n.wrapping_mul(10).wrapping_add(i32::from(c) - 0x30);
    }
    Some(sign.wrapping_mul(n))
}

pub(super) fn decimal(v: &[u16]) -> Option<f32> {
    let (sign, rest) = match v.first() {
        None => return None,
        Some(0x2D) => (-1.0f64, &v[1..]),
        Some(0x2B) => (1.0, &v[1..]),
        Some(_) => (1.0, v),
    };
    let point = rest.iter().position(|&c| c == 0x2E || c == 0x2C).unwrap_or(rest.len());
    let mut whole = 0.0f64;
    for &c in &rest[..point] {
        if !is_digit(c, false) {
            return None;
        }
        whole = whole * 10.0 + f64::from(i32::from(c) - 0x30);
    }
    let mut fraction = 0.0f64;
    for &c in rest.get(point + 1..).unwrap_or(&[]) {
        if !is_digit(c, false) {
            return None;
        }
        fraction = (f64::from(i32::from(c) - 0x30) + fraction) * 0.1;
    }
    Some((sign * (whole + fraction)) as f32)
}

const TAGS: [(&str, Tag, bool); 13] = [
    ("A", Tag::A, false),
    ("B", Tag::B, false),
    ("BR", Tag::Br, true),
    ("FONT", Tag::Font, false),
    ("I", Tag::I, false),
    ("IMG", Tag::Img, true),
    ("LI", Tag::Li, false),
    ("P", Tag::P, false),
    ("SBR", Tag::Br, true),
    ("SPAN", Tag::Span, false),
    ("TAB", Tag::Tab, true),
    ("TEXTFORMAT", Tag::TextFormat, false),
    ("U", Tag::U, false),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    A,
    B,
    Br,
    Font,
    I,
    Img,
    Li,
    P,
    Span,
    Tab,
    TextFormat,
    U,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attr {
    Align,
    Alpha,
    BlockIndent,
    Center,
    Color,
    Face,
    Href,
    Indent,
    Justify,
    Kerning,
    Leading,
    Left,
    LeftMargin,
    LetterSpacing,
    Right,
    RightMargin,
    Size,
    Baseline,
    Class,
    Height,
    Hspace,
    Id,
    Src,
    TabStops,
    Target,
    Vspace,
    Width,
}

const ATTRS: [(&str, Attr); 27] = [
    ("ALIGN", Attr::Align),
    ("ALPHA", Attr::Alpha),
    ("BASELINE", Attr::Baseline),
    ("BLOCKINDENT", Attr::BlockIndent),
    ("CENTER", Attr::Center),
    ("CLASS", Attr::Class),
    ("COLOR", Attr::Color),
    ("FACE", Attr::Face),
    ("HEIGHT", Attr::Height),
    ("HREF", Attr::Href),
    ("HSPACE", Attr::Hspace),
    ("ID", Attr::Id),
    ("INDENT", Attr::Indent),
    ("JUSTIFY", Attr::Justify),
    ("KERNING", Attr::Kerning),
    ("LEADING", Attr::Leading),
    ("LEFT", Attr::Left),
    ("LEFTMARGIN", Attr::LeftMargin),
    ("LETTERSPACING", Attr::LetterSpacing),
    ("RIGHT", Attr::Right),
    ("RIGHTMARGIN", Attr::RightMargin),
    ("SIZE", Attr::Size),
    ("SRC", Attr::Src),
    ("TABSTOPS", Attr::TabStops),
    ("TARGET", Attr::Target),
    ("VSPACE", Attr::Vspace),
    ("WIDTH", Attr::Width),
];

fn named(text: &[u16], name: &str) -> bool {
    text.len() == name.len() && name.bytes().zip(text).all(|(b, &c)| lower(c) == u16::from(b.to_ascii_lowercase()))
}

fn tag(name: &[u16]) -> Option<(Tag, bool)> {
    TAGS.iter().find(|t| named(name, t.0)).map(|t| (t.1, t.2))
}

fn attr(name: &[u16]) -> Option<Attr> {
    ATTRS.iter().find(|a| named(name, a.0)).map(|a| a.1)
}

fn same_name(a: &[u16], b: &[u16]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for (&x, &y) in a.iter().zip(b) {
        let (x, y) = (lower(x), lower(y));
        if x != y {
            return false;
        }
        if x == 0 {
            break;
        }
    }
    true
}

const END: u32 = 1;
const TAG: u32 = 2;
const TEXT: u32 = 3;
const CLOSE: u32 = 4;
const SLASH: u32 = 6;
const ATTR: u32 = 7;
const VALUE: u32 = 8;
const TAG_END: u32 = 9;
const READ: u32 = 0x8000;
const SELF_CLOSE: u32 = 0x8005;

struct Lexer<'s> {
    s: &'s [u16],
    pos: usize,
    next: usize,
    cur: u32,
    state: u32,
    entities: bool,
}

impl<'s> Lexer<'s> {
    fn new(s: &'s [u16]) -> Self {
        let mut l = Lexer { s, pos: 0, next: 0, cur: 0, state: 0, entities: false };
        l.advance();
        l
    }

    fn more(&self) -> bool {
        self.pos < self.s.len()
    }

    fn at(&self, c: u8) -> bool {
        self.cur == u32::from(c)
    }

    fn advance(&mut self) {
        self.pos = self.next;
        if self.entities && self.s.get(self.pos) == Some(&0x26) {
            self.entity();
        } else if let Some(&c) = self.s.get(self.pos) {
            (self.cur, self.next) = (u32::from(c), self.pos + 1);
        }
    }

    fn entity(&mut self) {
        let p = self.pos;
        (self.cur, self.next) = (0x26, p + 1);
        if let Some((v, n)) = self.s.get(p + 1..).and_then(entity) {
            (self.cur, self.next) = (v, p + 1 + n);
        }
    }

    fn decoded(&self) -> bool {
        self.entities && self.s.get(self.pos) == Some(&0x26)
    }

    fn space(&self) -> bool {
        is_space(self.cur as u16)
    }

    fn skip_space(&mut self) {
        while self.more() && self.space() {
            self.advance();
        }
    }

    fn name(&mut self) -> Range<usize> {
        let start = self.pos;
        while self.more() && !(matches!(self.cur, 0x3D | 0x3E | 0x3C | 0x2F) || self.space()) {
            self.advance();
        }
        start..self.pos
    }

    fn tag_name(&mut self) -> Range<usize> {
        let name = self.name();
        if self.at(b'>') {
            self.state = READ | TAG;
            self.advance();
        } else {
            self.state = if self.at(b'/') { SLASH } else { ATTR };
            self.skip_space();
        }
        name
    }

    fn close_name(&mut self) -> Range<usize> {
        let name = self.name();
        if self.at(b'>') {
            self.state = READ | CLOSE;
            self.advance();
        } else {
            self.state = END;
        }
        name
    }

    fn skip_attr(&mut self) {
        if self.state == ATTR {
            self.skip_space();
            while self.more() && is_alnum(self.cur as u16) && !self.at(b'=') {
                self.advance();
            }
            if !self.more() {
                self.state = END;
                return;
            }
            if self.at(b'=') {
                self.advance();
                self.skip_space();
                self.state = VALUE;
            } else {
                self.state = if self.at(b'/') || self.at(b'>') { TAG_END } else { END };
            }
        }
        if self.state != VALUE {
            return;
        }
        let q = self.cur;
        if q == 0x22 || q == 0x27 {
            loop {
                self.advance();
                if !self.more() {
                    self.state = END;
                    return;
                }
                if self.cur == q {
                    break;
                }
            }
            self.advance();
            self.skip_space();
            self.state = if self.at(b'>') || self.at(b'/') { TAG_END } else { ATTR };
            return;
        }
        self.state = END;
    }

    fn next_attr(&mut self) -> Option<Range<usize>> {
        if self.state == END {
            return None;
        }
        if self.state == VALUE {
            self.skip_attr();
        }
        let mut found = None;
        while self.state == ATTR && self.more() {
            let name = self.name();
            self.skip_space();
            if self.more() {
                if self.at(b'=') {
                    self.advance();
                    self.skip_space();
                    found = Some(name);
                    self.state = VALUE;
                } else {
                    self.skip_attr();
                }
            }
        }
        if !self.more() {
            self.state = END;
        }
        found
    }

    fn start_entities(&mut self) {
        let was = std::mem::replace(&mut self.entities, true);
        if !was && self.s.get(self.pos) == Some(&0x26) {
            self.entity();
        }
    }

    fn take(&self, start: usize, copy: &mut Option<Vec<u16>>) {
        if self.decoded() {
            copy.get_or_insert_with(|| self.s[start..self.pos].to_vec()).push(self.cur as u16);
        } else if let Some(c) = copy {
            c.extend_from_slice(&self.s[self.pos..self.next.max(self.pos)]);
        }
    }

    fn value(&mut self) -> Option<Vec<u16>> {
        let mut out = None;
        if self.state == VALUE {
            let q = self.cur;
            if q == 0x22 || q == 0x27 {
                self.advance();
                let start = self.pos;
                let mut copy = None;
                self.start_entities();
                while self.more() && self.cur != q {
                    self.take(start, &mut copy);
                    self.advance();
                }
                self.entities = false;
                let value = copy.unwrap_or_else(|| self.s[start..self.pos].to_vec());
                if self.more() {
                    self.advance();
                    self.skip_space();
                    self.state = if self.at(b'>') || self.at(b'/') { TAG_END } else { ATTR };
                    out = Some(value);
                } else {
                    self.state = END;
                }
            } else {
                self.state = END;
            }
        }
        if !self.more() {
            self.state = END;
        }
        out
    }

    fn text(&mut self, condense: bool) -> Option<Vec<u16>> {
        if self.state != TEXT {
            return None;
        }
        let start = self.pos;
        let mut copy = None;
        self.start_entities();
        while self.more() && !(self.at(b'<') && !self.decoded()) {
            if condense && self.space() {
                copy.get_or_insert_with(|| self.s[start..self.pos].to_vec()).push(0x20);
                self.skip_space();
                continue;
            }
            self.take(start, &mut copy);
            self.advance();
        }
        self.entities = false;
        self.state = READ | TEXT;
        Some(copy.unwrap_or_else(|| self.s[start..self.pos].to_vec()))
    }

    fn skip_comment(&mut self) {
        let mut dashes = 0;
        loop {
            if self.cur == 0 || dashes == 3 {
                if self.more() && dashes == 3 {
                    self.advance();
                }
                return;
            }
            // PORT(choice): the text's end ends the comment; the console's reader (0x8272ABB8) never reaches its
            // end test there — its next unit stays the last one — and loops forever on an unclosed comment.
            if !self.more() {
                return;
            }
            self.advance();
            if self.at(b'-') {
                dashes = (dashes + 1).min(2);
            } else if self.at(b'>') {
                if dashes == 2 {
                    dashes = 3;
                }
            } else {
                dashes = 0;
            }
        }
    }

    fn next_token(&mut self) -> u32 {
        if self.state == END {
            return END;
        }
        if self.state & READ == 0 {
            match self.state {
                TAG => {
                    while self.more() && !matches!(self.cur, 0x3D | 0x3E | 0x3C | 0x2F) && !self.space() {
                        self.advance();
                    }
                    self.close_tag();
                }
                TEXT => {
                    while self.more() && !self.at(b'<') {
                        self.advance();
                    }
                    self.state = READ | TEXT;
                }
                CLOSE => {
                    while self.more() && !self.at(b'>') {
                        self.advance();
                    }
                    if self.at(b'>') {
                        self.advance();
                        self.state = READ | CLOSE;
                    } else {
                        self.state = END;
                    }
                }
                ATTR | VALUE => {
                    while matches!(self.state, ATTR | VALUE) {
                        self.skip_attr();
                    }
                    self.close_tag();
                }
                TAG_END => self.close_tag(),
                _ => {}
            }
        }
        if self.state == END {
            return END;
        }
        let mut kind = 0;
        while kind == 0 && self.more() {
            if self.cur == 0 {
                kind = END;
            } else if self.at(b'/') && matches!(self.state, TAG_END | SLASH) {
                self.advance();
                if self.at(b'>') {
                    self.advance();
                    kind = SELF_CLOSE;
                } else {
                    kind = END;
                }
            } else if self.at(b'<') {
                self.advance();
                if self.at(b'!') {
                    self.skip_comment();
                } else if self.at(b'/') {
                    self.advance();
                    kind = CLOSE;
                } else {
                    kind = TAG;
                }
            } else {
                kind = TEXT;
            }
        }
        self.state = if kind == 0 { READ } else { kind };
        self.state
    }

    fn close_tag(&mut self) {
        if self.at(b'>') {
            self.advance();
            self.state = READ | TAG;
        }
    }
}

struct Para {
    format: ParaFormat,
    units: Vec<(u16, usize)>,
    end: Option<usize>,
}

struct Text {
    formats: Vec<CharFormat>,
    paras: Vec<Para>,
}

impl Text {
    fn format(&mut self, f: &CharFormat) -> usize {
        if self.formats.last() == Some(f) {
            return self.formats.len() - 1;
        }
        self.formats.push(f.clone());
        self.formats.len() - 1
    }

    fn len(&self, i: usize) -> usize {
        self.paras.get(i).map_or(0, |p| p.units.len())
    }

    fn total_len(&self) -> usize {
        self.paras.iter().map(|p| p.units.len()).sum()
    }

    fn append(&mut self, text: &[u16], cf: &CharFormat, pf: &ParaFormat, set_format: bool) {
        let f = self.format(cf);
        let mut rest = text;
        let mut first = true;
        let mut last = 0u16;
        loop {
            match self.paras.last_mut() {
                Some(p) if first => {
                    p.end = None;
                    if p.units.is_empty() && set_format {
                        p.format = pf.clone();
                    }
                }
                _ => self.paras.push(Para { format: pf.clone(), units: Vec::new(), end: None }),
            }
            first = false;
            let mut n = 0;
            while let Some(&c) = rest.get(n) {
                last = c;
                if c == 0 {
                    break;
                }
                n += 1;
                if c == CR || c == LF {
                    break;
                }
            }
            if let Some(p) = self.paras.last_mut() {
                p.units.extend(rest[..n].iter().map(|&c| (if c == LF { CR } else { c }, f)));
            }
            rest = &rest[n..];
            if last == LF {
                last = CR;
            }
            if rest.is_empty() || last == 0 {
                break;
            }
        }
        if last == CR {
            self.paras.push(Para { format: pf.clone(), units: Vec::new(), end: None });
        }
        self.terminate(f);
    }

    fn delete(&mut self, at: usize, len: usize) {
        let mut pos = 0usize;
        let mut i = 0usize;
        let mut left = len;
        while left > 0 && i < self.paras.len() {
            let n = self.paras[i].units.len();
            if at >= pos + n {
                pos += n;
                i += 1;
                continue;
            }
            let from = at.max(pos) - pos;
            let take = left.min(n - from);
            let had_newline = self.paras[i].units.last().is_some_and(|u| u.0 == CR);
            self.paras[i].units.drain(from..from + take);
            left -= take;
            if had_newline && self.paras[i].units.last().is_none_or(|u| u.0 != CR) && i + 1 < self.paras.len() {
                let next = self.paras.remove(i + 1);
                self.paras[i].units.extend(next.units);
                self.paras[i].end = next.end;
                continue;
            }
            pos += self.paras[i].units.len();
            i += 1;
        }
        if let Some(p) = self.paras.last_mut() {
            p.end = None;
            let f = p.units.last().map_or(0, |u| u.1);
            self.terminate(f);
        }
    }

    fn terminate(&mut self, f: usize) {
        if let Some(p) = self.paras.last_mut()
            && p.end.is_none()
            && p.units.last().is_none_or(|u| u.0 != CR)
        {
            p.end = Some(p.units.last().map_or(f, |u| u.1));
        }
    }

    fn into_paragraphs(self) -> Vec<Paragraph> {
        let Text { formats, paras } = self;
        let fmt = |i: usize| formats.get(i).or(formats.first()).cloned();
        paras
            .into_iter()
            .filter_map(|p| {
                let (body, end) = match p.units.split_last() {
                    Some((&(CR, f), body)) => (body, f),
                    _ => (&p.units[..], p.end.or(p.units.last().map(|u| u.1)).unwrap_or(0)),
                };
                let mut runs: Vec<Run> = Vec::new();
                for chunk in body.chunk_by(|a, b| a.1 == b.1) {
                    let units: Vec<u16> = chunk.iter().map(|u| u.0).collect();
                    runs.push(Run { text: units_to_string(&units), format: fmt(chunk[0].1)? });
                }
                Some(Paragraph { format: p.format, runs, end: fmt(end)? })
            })
            .collect()
    }
}

struct Entry {
    name: Range<usize>,
    tag: Option<Tag>,
    open_len: usize,
    cf: CharFormat,
    pf: ParaFormat,
    display: Option<Display>,
}

#[derive(Clone, Copy, Default)]
pub struct HtmlOptions<'a> {
    pub multiline: bool,
    pub condense_white: bool,
    pub sheet: Option<&'a StyleSheet>,
}

#[derive(Clone, Debug, Default)]
pub struct Html {
    pub paragraphs: Vec<Paragraph>,
    pub images: Vec<ImageRef>,
    pub links: bool,
}

// PORT(choice): a text keeps at most 256 `<img>`s (a later one is read and adds nothing), and a TABSTOPS list at most
// 1 024 stops (the rest of its value is not read); a TABSTOPS value with a character that is neither a digit, white
// space, `,` nor `]` ends the list there, its stop 0 (the console's loop 0x8272BB88 at case 10 never moves past such a
// character and hangs; an empty list's one stop is uninitialised heap memory there, 0 here). The console has no
// bounds; a package's movie is hostile input.
pub const MAX_TEXT_IMAGES: usize = 256;
pub const MAX_TAB_STOPS: usize = 1024;

pub fn parse_html(src: &str, ch: &CharFormat, para: &ParaFormat, multiline: bool) -> Vec<Paragraph> {
    read_html(src, ch, para, &HtmlOptions { multiline, ..HtmlOptions::default() }).paragraphs
}

pub fn read_html(src: &str, ch: &CharFormat, para: &ParaFormat, opts: &HtmlOptions) -> Html {
    let multiline = opts.multiline;
    let units: Vec<u16> = src.encode_utf16().collect();
    let mut text = Text { formats: vec![ch.clone()], paras: Vec::new() };
    let mut out = Html::default();
    let mut stack: Vec<Entry> = Vec::new();
    let mut lex = Lexer::new(&units);
    let (mut opened, mut last_cf, mut last_tag) = (0i32, ch.clone(), None::<(Tag, bool)>);
    let mut kind = if units.is_empty() { READ } else { lex.next_token() };
    while kind != READ && kind != END {
        match kind {
            TAG => {
                let name = lex.tag_name();
                let found = tag(&units[name.clone()]);
                last_tag = found;
                match found {
                    Some((Tag::Img, true)) => {
                        let enclosing = stack.last().map(|e| (&e.cf, &e.pf));
                        image_tag(&units, &mut lex, &mut text, &mut out, (ch, para), enclosing);
                    }
                    Some((t, true)) => empty_tag(t, &mut text, &last_cf, (ch, para), multiline),
                    _ => {
                        let (cf, pf, display) = stack
                            .last()
                            .map_or((ch.clone(), para.clone(), None), |e| (e.cf.clone(), e.pf.clone(), e.display));
                        let open_len = text.total_len();
                        let mut e = Entry { name, tag: found.map(|f| f.0), open_len, cf, pf, display };
                        let cx = Open { units: &units, opts, last_cf: &last_cf, para };
                        open_tag(&mut e, &cx, &mut lex, &mut text, &mut opened, &mut out.links);
                        last_cf = e.cf.clone();
                        stack.push(e);
                    }
                }
            }
            TEXT => {
                if let Some(t) = lex.text(opts.condense_white).filter(|t| !t.is_empty()) {
                    let empty = text.paras.last().is_none_or(|p| p.units.is_empty());
                    if !(opts.condense_white && t.len() <= 1 && t[0] == 0x20 && empty) {
                        let (cf, pf) = stack.last().map_or((ch, para), |e| (&e.cf, &e.pf));
                        text.append(&t, cf, pf, true);
                        last_cf = cf.clone();
                    }
                }
            }
            _ => {
                let name = if kind == CLOSE {
                    lex.close_name()
                } else if last_tag.is_some_and(|t| t.1) {
                    0..0
                } else {
                    stack.last().map_or(0..0, |e| e.name.clone())
                };
                let skip = kind == SELF_CLOSE && (last_tag.is_some_and(|t| t.1) || stack.is_empty());
                if !skip && let Some(top) = stack.last() {
                    let mut pop = same_name(&units[name.clone()], &units[top.name.clone()]);
                    if !pop
                        && let Some((t @ (Tag::P | Tag::Li), _)) = tag(&units[name])
                        && opened != 0
                    {
                        while stack.last().is_some_and(|e| e.tag != Some(t)) {
                            stack.pop();
                        }
                        pop = !stack.is_empty();
                    }
                    if pop && let Some(e) = stack.pop() {
                        last_tag = e.tag.map(|t| (t, false));
                        close_tag(&e, kind, opts, &mut text, (&last_cf, para), &mut opened);
                    }
                }
            }
        }
        kind = lex.next_token();
    }
    let (default_cf, default_pf) = stack.last().map_or((ch.clone(), para.clone()), |e| (e.cf.clone(), e.pf.clone()));
    if let Some(top) = stack.last() {
        last_cf = top.cf.clone();
    }
    if text.paras.is_empty() {
        text.paras.push(Para { format: default_pf, units: Vec::new(), end: None });
    }
    let d = text.format(&default_cf);
    text.terminate(d);
    if text.len(text.paras.len() - 1) == 0 {
        let f = text.format(&last_cf);
        for p in text.paras.iter_mut().rev().take_while(|p| p.units.len() <= 1) {
            p.units.iter_mut().for_each(|u| u.1 = f);
            p.end = p.end.map(|_| f);
        }
    }
    out.paragraphs = text.into_paragraphs();
    out
}

fn close_tag(
    e: &Entry,
    kind: u32,
    opts: &HtmlOptions,
    text: &mut Text,
    (last_cf, para): (&CharFormat, &ParaFormat),
    opened: &mut i32,
) {
    let newline = |text: &mut Text| {
        if opts.multiline {
            text.append(&[CR], last_cf, para, false);
        }
    };
    match e.tag {
        Some(Tag::Li) => newline(text),
        Some(Tag::P) => {
            *opened = opened.wrapping_sub(1);
            if kind != SELF_CLOSE {
                newline(text);
            }
        }
        None if opts.sheet.is_some() => match e.display {
            Some(Display::Block) => newline(text),
            Some(Display::None) => {
                let end = text.total_len();
                newline(text);
                text.delete(e.open_len, end.saturating_sub(e.open_len));
            }
            Some(Display::Inline) | None => {}
        },
        _ => {}
    }
}

fn empty_tag(t: Tag, text: &mut Text, last_cf: &CharFormat, (ch, para): (&CharFormat, &ParaFormat), multiline: bool) {
    match t {
        Tag::Br if multiline => text.append(&[CR], last_cf, para, false),
        Tag::Tab => text.append(&[0x09], ch, para, false),
        _ => {}
    }
}

fn image_tag(
    units: &[u16],
    lex: &mut Lexer,
    text: &mut Text,
    out: &mut Html,
    (ch, para): (&CharFormat, &ParaFormat),
    enclosing: Option<(&CharFormat, &ParaFormat)>,
) {
    let mut d = ImageDesc {
        src: String::new(),
        id: String::new(),
        width: 0,
        height: 0,
        vspace: 0,
        hspace: 0,
        align: ImageAlign::Baseline,
    };
    while let Some(name) = lex.next_attr() {
        let Some(a) = attr(&units[name]) else { continue };
        let Some(v) = lex.value() else { continue };
        let int = || integer(&v);
        match a {
            Attr::Align => match attr(&v) {
                Some(Attr::Baseline) => d.align = ImageAlign::Baseline,
                Some(Attr::Left) => d.align = ImageAlign::Left,
                Some(Attr::Right) => d.align = ImageAlign::Right,
                _ => {}
            },
            Attr::Height => {
                if let Some(n) = int().filter(|n| *n >= 0) {
                    d.height = n.wrapping_mul(20) as u32;
                }
            }
            Attr::Width => {
                if let Some(n) = int().filter(|n| *n >= 0) {
                    d.width = n.wrapping_mul(20) as u32;
                }
            }
            Attr::Hspace => {
                if let Some(n) = int() {
                    d.hspace = n.wrapping_mul(20);
                }
            }
            Attr::Vspace => {
                if let Some(n) = int() {
                    d.vspace = n.wrapping_mul(20);
                }
            }
            Attr::Id => d.id = units_to_string(&v),
            Attr::Src => d.src = units_to_string(&v),
            _ => {}
        }
    }
    if out.images.len() >= MAX_TEXT_IMAGES {
        return;
    }
    let image = ImageRef(Arc::new(d));
    out.images.push(image.clone());
    if text.paras.is_empty() {
        text.paras.push(Para { format: para.clone(), units: Vec::new(), end: None });
    }
    let (ecf, epf) = enclosing.unwrap_or((ch, para));
    let mut cf = ch.clone();
    cf.image = Some(image);
    if ecf.links() {
        cf.url = ecf.url.clone();
    }
    text.append(&[0x20], &cf, epf, false);
}

struct Open<'a> {
    units: &'a [u16],
    opts: &'a HtmlOptions<'a>,
    last_cf: &'a CharFormat,
    para: &'a ParaFormat,
}

fn open_tag(e: &mut Entry, cx: &Open, lex: &mut Lexer, text: &mut Text, opened: &mut i32, links: &mut bool) {
    let units = cx.units;
    let next = |lex: &mut Lexer| loop {
        let name = lex.next_attr()?;
        if let Some(a) = attr(&units[name])
            && let Some(v) = lex.value()
        {
            return Some((a, v));
        }
    };
    let sheet = cx.opts.sheet;
    let multiline = cx.opts.multiline;
    let style = |e: &mut Entry, kind: Kind, name: &[u16], para: bool| {
        if let Some(st) = sheet.and_then(|sh| sh.get(kind, &units_to_string(name))) {
            if para {
                st.apply_para(&mut e.pf, &mut e.display);
            }
            st.apply_char(&mut e.cf);
        }
    };
    let tag_name = &units[e.name.clone()];
    match e.tag {
        Some(Tag::B) => e.cf.bold = true,
        Some(Tag::I) => e.cf.italic = true,
        Some(Tag::U) => e.cf.underline = true,
        Some(Tag::Font) => {
            while let Some((a, v)) = next(lex) {
                font_attr(&mut e.cf, a, &v);
            }
        }
        Some(Tag::TextFormat) => {
            while let Some((a, v)) = next(lex) {
                textformat_attr(&mut e.pf, a, &v);
            }
        }
        Some(Tag::P) => {
            if text.paras.is_empty() {
                text.paras.push(Para { format: cx.para.clone(), units: Vec::new(), end: None });
            } else if *opened != 0 && multiline {
                text.append(&[CR], cx.last_cf, cx.para, false);
            }
            let at = text.paras.len() - 1;
            style(e, Kind::Tag, tag_name, true);
            while let Some((a, v)) = next(lex) {
                match a {
                    Attr::Align => match attr(&v) {
                        Some(Attr::Left) => e.pf.align = Align::Left,
                        Some(Attr::Right) => e.pf.align = Align::Right,
                        Some(Attr::Center) => e.pf.align = Align::Center,
                        Some(Attr::Justify) => e.pf.align = Align::Justify,
                        _ => {}
                    },
                    Attr::Class => style(e, Kind::Class, &v, true),
                    _ => {}
                }
            }
            if text.len(at) == 0
                && let Some(p) = text.paras.get_mut(at)
            {
                p.format = e.pf.clone();
            }
            *opened = opened.wrapping_add(1);
        }
        Some(Tag::Li) => {
            e.pf.bullet = Some(true);
            if text.paras.is_empty() {
                text.paras.push(Para { format: e.pf.clone(), units: Vec::new(), end: None });
            } else {
                if text.len(text.paras.len() - 1) != 0 && multiline {
                    text.append(&[CR], cx.last_cf, cx.para, false);
                }
                if let Some(p) = text.paras.last_mut() {
                    p.format = e.pf.clone();
                }
            }
            if sheet.is_some_and(|sh| sh.get(Kind::Tag, &units_to_string(tag_name)).is_some()) {
                style(e, Kind::Tag, tag_name, true);
                if let Some(p) = text.paras.last_mut() {
                    p.format = e.pf.clone();
                }
            }
        }
        Some(Tag::A) => {
            while let Some((a, v)) = next(lex) {
                if a == Attr::Href {
                    e.cf.url = Some(Arc::from(units_to_string(&v)));
                    *links = true;
                }
            }
            if let Some(sh) = sheet {
                if let Some(st) = sh.get(Kind::Tag, "a") {
                    st.apply_char(&mut e.cf);
                }
                if e.cf.links()
                    && let Some(st) = sh.get(Kind::Tag, "a:link")
                {
                    st.apply_char(&mut e.cf);
                }
            }
        }
        Some(Tag::Span) => {
            while let Some((a, v)) = next(lex) {
                if a == Attr::Class
                    && let Some(st) = sheet.and_then(|sh| sh.get(Kind::Class, &units_to_string(&v)))
                {
                    st.apply_char(&mut e.cf);
                }
            }
        }
        None => style(e, Kind::Tag, tag_name, true),
        Some(Tag::Br | Tag::Img | Tag::Tab) => {}
    }
}

fn font_attr(cf: &mut CharFormat, a: Attr, v: &[u16]) {
    match a {
        Attr::Alpha | Attr::Color => {
            let Some(n) = v.split_first().filter(|(c, _)| **c == 0x23).and_then(|(_, h)| hex(h)) else { return };
            let byte = |shift: u32| ((n >> shift) & 0xFF) as f32 / 255.0;
            if a == Attr::Alpha {
                cf.color[3] = byte(0);
            } else {
                cf.color = [byte(16), byte(8), byte(0), cf.color[3]];
            }
        }
        Attr::Face => cf.face = Some(units_to_string(v)),
        Attr::Kerning => {
            if let Some(n) = integer(v).filter(|n| *n >= 0) {
                cf.kerning = n != 0;
            }
        }
        Attr::LetterSpacing => {
            if let Some(f) = decimal(v) {
                cf.letter_spacing = f32::from((f64::from(f) * 20.0) as i32 as i16);
            }
        }
        Attr::Size => {
            if let Some(n) = integer(v).filter(|n| *n >= 0) {
                cf.size = if f64::from(n) >= f64::from(3276.8f32) { 65535.0 } else { f32::from((n * 20) as u16) };
            }
        }
        _ => {}
    }
}

fn textformat_attr(pf: &mut ParaFormat, a: Attr, v: &[u16]) {
    if a == Attr::TabStops {
        pf.tab_stops = Some(tab_stops(v).into());
        return;
    }
    let Some(n) = integer(v) else { return };
    let (unsigned, signed) = (f32::from(n as u16) * 20.0, f32::from(n as i16) * 20.0);
    match a {
        Attr::BlockIndent if n >= 0 => pf.block_indent = Some(unsigned),
        Attr::LeftMargin if n >= 0 => pf.left_margin = unsigned,
        Attr::RightMargin if n >= 0 => pf.right_margin = unsigned,
        Attr::Indent => pf.indent = signed,
        Attr::Leading => pf.leading = Some(signed),
        _ => {}
    }
}

fn tab_stops(v: &[u16]) -> Vec<u32> {
    let mut i = v.iter().take_while(|&&c| is_space(c)).count();
    if v.get(i) == Some(&0x5B) {
        i += 1;
    }
    let count = 1 + v[i.min(v.len())..].iter().take_while(|&&c| c != 0x5D).filter(|&&c| c == 0x2C).count();
    let mut stops = vec![0u32; count.min(MAX_TAB_STOPS)];
    let mut k = 0usize;
    let skip_space = |i: &mut usize| {
        while v.get(*i).is_some_and(|&c| is_space(c)) {
            *i += 1;
        }
    };
    loop {
        if i >= v.len() || v[i] == 0x5D || k >= stops.len() {
            break;
        }
        let mut n = 0u32;
        while let Some(&c) = v.get(i).filter(|&&c| is_digit(c, false)) {
            n = n.wrapping_mul(10).wrapping_add(u32::from(c) - 0x30);
            i += 1;
        }
        skip_space(&mut i);
        stops[k] = n;
        k += 1;
        match v.get(i) {
            Some(&0x2C) => {
                i += 1;
                skip_space(&mut i);
            }
            Some(&c) if is_digit(c, false) => {}
            _ => break,
        }
    }
    stops
}
