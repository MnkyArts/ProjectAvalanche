use std::sync::Arc;

use super::ctype::{is_alnum, is_space, lower};
use super::html::{decimal, hex, units_to_string};
use super::{Align, CharFormat, ParaFormat};

// PORT(choice): a style sheet from a package's movie is hostile input; the port bounds it: a CSS text of at most
// 131 072 UTF-16 units (a longer one is refused, `parseCSS` returns false and reads nothing), 512 styles a sheet (a
// selector past them is skipped), a selector name of at most 1 024 bytes and a `font-family` value of at most 1 024
// bytes (a longer one is skipped: a SWF font name is at most 255 bytes, the UI8 of `DefineFont2` / `DefineFont3`).
// The console has no bound but its heap; the bounds keep a sheet's reading to about 10^8 steps (its selectors'
// hash chains times its text).
pub const MAX_CSS_UNITS: usize = 1 << 17;
pub const MAX_STYLES: usize = 512;
pub const MAX_NAME_BYTES: usize = 1024;
pub const MAX_FACE_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tag = 0,
    Class = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Inline,
    Block,
    None,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub color: Option<u32>,
    pub face: Option<Arc<str>>,
    pub size: Option<u16>,
    pub letter_spacing: Option<i16>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub kerning: Option<bool>,
    pub align: Option<Align>,
    pub indent: Option<i16>,
    pub left_margin: Option<i16>,
    pub right_margin: Option<i16>,
    pub display: Option<Display>,
}

impl Style {
    pub fn apply_char(&self, cf: &mut CharFormat) {
        if let Some(b) = self.bold {
            cf.bold = b;
        }
        if let Some(i) = self.italic {
            cf.italic = i;
        }
        if let Some(u) = self.underline {
            cf.underline = u;
        }
        if let Some(k) = self.kerning {
            cf.kerning = k;
        }
        if let Some(c) = self.color {
            let byte = |shift: u32| ((c >> shift) & 0xFF) as f32 / 255.0;
            cf.color = [byte(16), byte(8), byte(0), byte(24)];
        }
        if let Some(ls) = self.letter_spacing {
            cf.letter_spacing = f32::from(ls);
        }
        if let Some(s) = self.size {
            cf.size = f32::from(s);
        }
        if let Some(f) = &self.face {
            cf.face = Some(f.to_string());
        }
    }

    pub fn apply_para(&self, pf: &mut ParaFormat, display: &mut Option<Display>) {
        if let Some(a) = self.align {
            pf.align = a;
        }
        if let Some(i) = self.indent {
            pf.indent = f32::from(i) * 20.0;
        }
        if let Some(m) = self.left_margin {
            pf.left_margin = f32::from(m as u16) * 20.0;
        }
        if let Some(m) = self.right_margin {
            pf.right_margin = f32::from(m as u16) * 20.0;
        }
        if self.display.is_some() {
            *display = self.display;
        }
    }
}

#[derive(Clone, Debug)]
struct Key {
    kind: Kind,
    name: String,
    hash: u32,
}

impl Key {
    fn new(kind: Kind, name: &str) -> Key {
        let h = name.bytes().rev().fold(0x1505u32, |h, b| h.wrapping_mul(33) ^ u32::from(b));
        Key { kind, name: name.to_string(), hash: (kind as u32).wrapping_add(h) }
    }

    fn same(&self, other: &Key) -> bool {
        self.kind == other.kind && cstr(&self.name) == cstr(&other.name)
    }
}

#[derive(Clone, Debug)]
struct Slot {
    next: Option<usize>,
    key: Key,
    style: Style,
}

#[derive(Clone, Debug, Default)]
pub struct StyleSheet {
    slots: Vec<Option<Slot>>,
    count: usize,
}

type Setter = Box<dyn Fn(&mut Style)>;

impl StyleSheet {
    fn mask(&self) -> usize {
        self.slots.len().wrapping_sub(1)
    }

    fn find(&self, key: &Key) -> Option<usize> {
        if self.slots.is_empty() {
            return None;
        }
        let natural = key.hash as usize & self.mask();
        let head = self.slots.get(natural)?.as_ref()?;
        if head.key.hash as usize & self.mask() != natural {
            return None;
        }
        let mut at = natural;
        loop {
            let slot = self.slots.get(at)?.as_ref()?;
            if slot.key.hash as usize & self.mask() == natural && slot.key.same(key) {
                return Some(at);
            }
            at = slot.next?;
        }
    }

    fn resize(&mut self, size: usize) {
        let size = if size < 8 { 8 } else { size.next_power_of_two() };
        let old = std::mem::replace(&mut self.slots, vec![None; size]);
        self.count = 0;
        for s in old.into_iter().flatten() {
            self.insert(s.key, s.style);
        }
    }

    fn insert(&mut self, key: Key, style: Style) {
        if self.slots.is_empty() {
            self.resize(8);
        } else if self.count.saturating_mul(5) > self.slots.len().saturating_mul(4) {
            self.resize(self.slots.len().saturating_mul(2));
        }
        let mask = self.mask();
        let index = key.hash as usize & mask;
        self.count += 1;
        let Some(natural) = self.slots.get(index).cloned() else { return };
        let Some(natural) = natural else {
            self.slots[index] = Some(Slot { next: None, key, style });
            return;
        };
        let mut blank = index;
        loop {
            blank = (blank + 1) & mask;
            if self.slots.get(blank).is_some_and(Option::is_none) || blank == index {
                break;
            }
        }
        if natural.key.hash as usize & mask == index {
            self.slots[blank] = Some(natural);
            self.slots[index] = Some(Slot { next: Some(blank), key, style });
        } else {
            let mut at = natural.key.hash as usize & mask;
            while let Some(Some(s)) = self.slots.get(at) {
                if s.next == Some(index) {
                    if let Some(Some(s)) = self.slots.get_mut(at) {
                        s.next = Some(blank);
                    }
                    break;
                }
                match s.next {
                    Some(n) => at = n,
                    None => break,
                }
            }
            self.slots[blank] = Some(natural);
            self.slots[index] = Some(Slot { next: None, key, style });
        }
    }

    fn remove(&mut self, key: &Key) {
        let Some(at) = self.find(key) else { return };
        let natural = key.hash as usize & self.mask();
        if at == natural {
            let next = self.slots.get(at).and_then(|s| s.as_ref()).and_then(|s| s.next);
            match next {
                Some(n) => {
                    let moved = self.slots.get_mut(n).and_then(Option::take);
                    self.slots[at] = moved;
                }
                None => self.slots[at] = None,
            }
        } else {
            let next = self.slots.get(at).and_then(|s| s.as_ref()).and_then(|s| s.next);
            let mut prev = natural;
            while let Some(Some(s)) = self.slots.get(prev) {
                if s.next == Some(at) {
                    break;
                }
                match s.next {
                    Some(n) => prev = n,
                    None => return,
                }
            }
            if let Some(Some(p)) = self.slots.get_mut(prev) {
                p.next = next;
            }
            self.slots[at] = None;
        }
        self.count = self.count.saturating_sub(1);
    }

    pub fn get(&self, kind: Kind, name: &str) -> Option<&Style> {
        let key = Key::new(kind, name);
        self.find(&key).and_then(|at| self.slots.get(at)).and_then(|s| s.as_ref()).map(|s| &s.style)
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn clear(&mut self) {
        self.slots = Vec::new();
        self.count = 0;
    }

    pub fn names(&self) -> Vec<String> {
        let dot = |s: &Slot| if s.key.kind == Kind::Class { format!(".{}", s.key.name) } else { s.key.name.clone() };
        self.slots.iter().flatten().map(dot).collect()
    }

    pub fn remove_named(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        let kind = if name.starts_with('.') { Kind::Class } else { Kind::Tag };
        self.remove(&Key::new(kind, name));
    }

    pub fn get_named(&self, name: &str) -> Option<&Style> {
        let (kind, rest) = selector(name);
        self.get(kind, rest)
    }

    fn select(&mut self, kind: Kind, name: &str) -> Option<Key> {
        if name.len() > MAX_NAME_BYTES {
            return None;
        }
        let key = Key::new(kind, name);
        match self.find(&key) {
            Some(at) => {
                if let Some(Some(s)) = self.slots.get_mut(at) {
                    s.style = Style::default();
                }
            }
            None if self.count >= MAX_STYLES => return None,
            None => self.insert(key.clone(), Style::default()),
        }
        Some(key)
    }

    fn style_mut(&mut self, key: &Key) -> Option<&mut Style> {
        let at = self.find(key)?;
        self.slots.get_mut(at)?.as_mut().map(|s| &mut s.style)
    }
}

fn selector(name: &str) -> (Kind, &str) {
    match name.strip_prefix('.') {
        Some(rest) => (Kind::Class, rest),
        None => (Kind::Tag, name),
    }
}

fn cstr(s: &str) -> &str {
    s.split('\0').next().unwrap_or("")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Ident = 0,
    Quoted = 1,
    Space = 2,
    Number = 3,
    Hash = 4,
    Comma = 5,
    Open = 6,
    Close = 7,
    Semi = 8,
    Colon = 9,
    End = 10,
    Other = 11,
}

#[derive(Clone, Copy, Debug)]
struct Token {
    kind: Tok,
    start: usize,
    len: usize,
}

fn is_css_digit(c: u16) -> bool {
    matches!(
        c,
        0x30..=0x39
            | 0xB2..=0xB3
            | 0xB9
            | 0x660..=0x669
            | 0x6F0..=0x6F9
            | 0x966..=0x96F
            | 0x9E6..=0x9EF
            | 0xA66..=0xA6F
            | 0xAE6..=0xAEF
            | 0xB66..=0xB6F
            | 0xBE7..=0xBEF
            | 0xC66..=0xC6F
            | 0xCE6..=0xCEF
            | 0xD66..=0xD6F
            | 0xE50..=0xE59
            | 0xED0..=0xED9
            | 0xF20..=0xF29
            | 0x1040..=0x1049
            | 0x1369..=0x1371
            | 0x17E0..=0x17E9
            | 0x1810..=0x1819
            | 0xFF10..=0xFF19
    )
}

fn is_css_alpha(c: u16) -> bool {
    is_alnum(c) && !is_css_digit(c)
}

fn is_css_hex(c: u16) -> bool {
    matches!(c, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66 | 0xFF10..=0xFF19 | 0xFF21..=0xFF26 | 0xFF41..=0xFF46)
}

struct Lexer<'s> {
    s: &'s [u16],
    pos: usize,
    last: usize,
    done: bool,
}

impl Lexer<'_> {
    fn next(&mut self) -> Token {
        let end = Token { kind: Tok::End, start: 0, len: 0 };
        if self.done {
            return end;
        }
        // PORT(choice): the next token starts at the text's end at the latest; the console's tokenizer starts it
        // after the last token's length, which for a quoted string without its closing quote (counted as if it had
        // one) is one unit past the text, and from there reads past its buffer until a unit happens to stop it.
        self.pos = (self.pos + self.last).min(self.s.len());
        self.last = 0;
        let Some(&c) = self.s.get(self.pos) else {
            self.done = true;
            return end;
        };
        let run = |from: usize, ok: &dyn Fn(u16) -> bool| self.s[from..].iter().take_while(|&&c| ok(c)).count();
        let p = self.pos;
        let (kind, len) = if is_space(c) {
            (Tok::Space, 1 + run(p + 1, &is_space))
        } else if is_css_alpha(c) || c == 0x5F || c == 0x2E {
            (Tok::Ident, 1 + run(p + 1, &|c| is_alnum(c) || c == 0x2D || c == 0x5F))
        } else if c == 0x22 {
            (Tok::Quoted, 2 + run(p + 1, &|c| c != 0x22))
        } else if is_css_digit(c) {
            (Tok::Number, 1 + run(p + 1, &|c| is_css_digit(c) || c == 0x2E))
        } else if c == 0x23 {
            (Tok::Hash, 1 + run(p + 1, &is_css_hex))
        } else {
            let kind = match c {
                0x2C => Tok::Comma,
                0x3A => Tok::Colon,
                0x3B => Tok::Semi,
                0x7B => Tok::Open,
                0x7D => Tok::Close,
                _ => Tok::Other,
            };
            (kind, 1)
        };
        self.last = len;
        Token { kind, start: p, len }
    }
}

impl Token {
    fn units<'s>(&self, s: &'s [u16], unquote: bool) -> &'s [u16] {
        let (a, b) =
            if unquote { (self.start + 1, self.start + self.len - 1) } else { (self.start, self.start + self.len) };
        let (a, b) = (a.min(s.len()), b.min(s.len()));
        s.get(a..b.max(a)).unwrap_or(&[])
    }
}

fn keyword(v: &[u16], lit: &str, cap: usize) -> bool {
    let n = v.len().min(cap);
    n == lit.len() && v.iter().zip(lit.bytes()).all(|(&c, b)| lower(c) == u16::from(b))
}

impl StyleSheet {
    pub fn parse_css(&mut self, css: &str) -> bool {
        let unit = |c: char| if u32::from(c) > 0xFFFE { 0xFFFD } else { u32::from(c) as u16 };
        let units: Vec<u16> = css.chars().take(MAX_CSS_UNITS + 1).map(unit).collect();
        self.parse_css_units(&units)
    }

    pub fn parse_css_units(&mut self, units: &[u16]) -> bool {
        if units.len() > MAX_CSS_UNITS {
            return false;
        }
        let s = units;
        let mut lx = Lexer { s, pos: 0, last: 0, done: false };
        let (mut state, mut reuse) = (0u8, false);
        let mut tok = Token { kind: Tok::Other, start: 0, len: 0 };
        let (mut sel, mut prop) = ((0usize, 0usize), (0usize, 0usize));
        let (mut pseudo, mut started) = (false, false);
        let mut values: Vec<Token> = Vec::new();
        let mut block: Vec<Key> = Vec::new();
        loop {
            if state == 4 {
                break;
            }
            if reuse {
                reuse = false;
            } else {
                tok = lx.next();
            }
            if tok.kind == Tok::End {
                state = 3;
            }
            match state {
                0 => {
                    if tok.kind == Tok::Ident {
                        if pseudo {
                            sel.1 += tok.len;
                        } else {
                            sel = (tok.start, tok.len);
                            tok = lx.next();
                            if tok.kind == Tok::Colon {
                                pseudo = true;
                                sel.1 += tok.len;
                                continue;
                            }
                            reuse = true;
                        }
                        let name = s.get(sel.0..sel.0 + sel.1).unwrap_or(&[]);
                        self.selector(name, &mut block);
                        if reuse {
                            reuse = false;
                        } else {
                            tok = lx.next();
                        }
                        if tok.kind == Tok::Space {
                            tok = lx.next();
                        }
                        match tok.kind {
                            Tok::Comma => pseudo = false,
                            Tok::Open => (state, pseudo) = (1, false),
                            _ => state = 4,
                        }
                    } else if tok.kind != Tok::Space || pseudo {
                        state = 4;
                    }
                }
                1 => {
                    if tok.kind == Tok::Ident {
                        prop = (tok.start, tok.len);
                        tok = lx.next();
                        if tok.kind == Tok::Space {
                            tok = lx.next();
                        }
                        state = if tok.kind == Tok::Colon { 2 } else { 4 };
                    } else if tok.kind == Tok::Close {
                        block.clear();
                        state = 0;
                    } else if tok.kind != Tok::Space {
                        state = 4;
                    }
                }
                2 => {
                    let name = s.get(prop.0..prop.0 + prop.1).unwrap_or(&[]);
                    match tok.kind {
                        Tok::Close => {
                            self.property(s, name, &values, &block);
                            block.clear();
                            (started, state) = (false, 0);
                        }
                        Tok::Semi => {
                            self.property(s, name, &values, &block);
                            (started, state) = (false, 1);
                        }
                        _ => {
                            if !started {
                                values.clear();
                                started = true;
                                if tok.kind == Tok::Space {
                                    tok = lx.next();
                                }
                            }
                            values.push(tok);
                        }
                    }
                }
                _ => break,
            }
        }
        state == 3
    }

    fn selector(&mut self, name: &[u16], block: &mut Vec<Key>) {
        let (kind, rest) = match name.split_first() {
            Some((&0x2E, rest)) => (Kind::Class, rest),
            _ => (Kind::Tag, name),
        };
        let name = units_to_string(rest);
        if let Some(key) = self.select(kind, &name)
            && !block.iter().any(|k| k.same(&key))
        {
            block.push(key);
        }
    }
}

impl StyleSheet {
    fn property(&mut self, s: &[u16], name: &[u16], values: &[Token], block: &[Key]) {
        let Some(first) = values.first() else { return };
        let tok = if first.kind == Tok::Space {
            match values.get(1) {
                Some(t) => *t,
                None => return,
            }
        } else {
            *first
        };
        let word = || match tok.kind {
            Tok::Ident => Some(tok.units(s, false)),
            Tok::Quoted if tok.len > 2 => Some(tok.units(s, true)),
            _ => None,
        };
        let number = || (tok.kind == Tok::Number).then(|| decimal(tok.units(s, false)).unwrap_or(0.0));
        let name = units_to_string(name);
        let set: Option<Setter> = match cstr(&name) {
            "color" if tok.kind == Tok::Hash && tok.len == 7 => {
                let rgb = hex(s.get(tok.start + 1..tok.start + 7).unwrap_or(&[])).unwrap_or(0) & 0xFF_FFFF;
                let set = move |st: &mut Style| st.color = Some(st.color.unwrap_or(0xFF00_0000) & 0xFF00_0000 | rgb);
                Some(Box::new(set) as Setter)
            }
            "display" => word().map(|v| {
                let d = if keyword(v, "inline", 6) {
                    Display::Inline
                } else if keyword(v, "block", 5) {
                    Display::Block
                } else if keyword(v, "none", 4) {
                    Display::None
                } else {
                    Display::Inline
                };
                Box::new(move |st: &mut Style| st.display = Some(d)) as Setter
            }),
            "font-family" => self.font_family(s, values).map(|f| {
                let f: Arc<str> = Arc::from(f);
                Box::new(move |st: &mut Style| st.face = Some(f.clone())) as Setter
            }),
            "font-size" => number().filter(|v| *v != 0.0).map(|v| {
                let t = if f64::from(v) >= f64::from(3276.8f32) { 0xFFFF } else { (f64::from(v) * 20.0) as i64 as u16 };
                Box::new(move |st: &mut Style| st.size = Some(t)) as Setter
            }),
            "font-style" => word().and_then(|v| {
                let i = if keyword(v, "normal", 6) {
                    false
                } else if keyword(v, "italic", 6) {
                    true
                } else {
                    return None;
                };
                Some(Box::new(move |st: &mut Style| st.italic = Some(i)) as Setter)
            }),
            "font-weight" => word().and_then(|v| {
                let b = if keyword(v, "normal", 6) {
                    false
                } else if keyword(v, "bold", 4) {
                    true
                } else {
                    return None;
                };
                Some(Box::new(move |st: &mut Style| st.bold = Some(b)) as Setter)
            }),
            "kerning" => word().and_then(|v| {
                let k = if keyword(v, "true", 4) {
                    true
                } else if keyword(v, "false", 5) {
                    false
                } else {
                    return None;
                };
                Some(Box::new(move |st: &mut Style| st.kerning = Some(k)) as Setter)
            }),
            "letter-spacing" => number().filter(|v| *v != 0.0).map(|v| {
                let t = (f64::from(v) * 20.0) as i32 as i16;
                Box::new(move |st: &mut Style| st.letter_spacing = Some(t)) as Setter
            }),
            "margin-left" => number().filter(|v| *v != 0.0).map(|v| {
                let m = v as i64 as i16;
                Box::new(move |st: &mut Style| st.left_margin = Some(m)) as Setter
            }),
            "margin-right" => number().filter(|v| *v != 0.0).map(|v| {
                let m = v as i64 as i16;
                Box::new(move |st: &mut Style| st.right_margin = Some(m)) as Setter
            }),
            "text-align" => word().and_then(|v| {
                let a = if keyword(v, "left", 4) {
                    Align::Left
                } else if keyword(v, "center", 6) {
                    Align::Center
                } else if keyword(v, "right", 5) {
                    Align::Right
                } else if keyword(v, "justify", 7) {
                    Align::Justify
                } else {
                    return None;
                };
                Some(Box::new(move |st: &mut Style| st.align = Some(a)) as Setter)
            }),
            "text-decoration" => word().and_then(|v| {
                let u = if keyword(v, "none", 4) {
                    false
                } else if keyword(v, "underline", 9) {
                    true
                } else {
                    return None;
                };
                Some(Box::new(move |st: &mut Style| st.underline = Some(u)) as Setter)
            }),
            "text-indent" => number().filter(|v| *v != 0.0).map(|v| {
                let i = v as i32 as i16;
                Box::new(move |st: &mut Style| st.indent = Some(i)) as Setter
            }),
            _ => None,
        };
        if let Some(set) = set {
            for k in block {
                if let Some(st) = self.style_mut(k) {
                    set(st);
                }
            }
        }
    }

    fn font_family(&self, s: &[u16], values: &[Token]) -> Option<String> {
        let n = values.len();
        let mut out = String::new();
        let mut i = 0;
        while i < n {
            if !out.is_empty() {
                out.push(',');
            }
            let mut j = i;
            if values[i].kind == Tok::Space {
                j = i + 1;
                if n < i + 2 {
                    return None;
                }
            }
            let tok = values.get(j)?;
            let units = match tok.kind {
                Tok::Ident => tok.units(s, false),
                Tok::Quoted if tok.len >= 3 => tok.units(s, true),
                _ => return None,
            };
            out.push_str(&units_to_string(units));
            if out.len() > MAX_FACE_BYTES {
                return None;
            }
            loop {
                if n <= j {
                    return Some(out);
                }
                j += 1;
                if values[j - 1].kind == Tok::Comma {
                    break;
                }
            }
            i = j;
        }
        Some(out)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum StyleValue {
    Str(String),
    Num(f64),
}

impl Style {
    pub fn members(&self) -> Vec<(&'static str, StyleValue)> {
        use StyleValue::{Num, Str};
        let word = |b: bool, yes: &str, no: &str| Str(if b { yes } else { no }.to_string());
        let mut m = Vec::new();
        if let Some(c) = self.color {
            m.push(("color", Str(format!("#{:02X}{:02X}{:02X}", (c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF))));
        }
        if let Some(f) = &self.face {
            m.push(("fontFamily", Str(f.to_string())));
        }
        if let Some(s) = self.size {
            m.push(("fontSize", Num(f64::from(f32::from(s) * 0.05))));
        }
        if let Some(i) = self.italic {
            m.push(("fontStyle", word(i, "italic", "normal")));
        }
        if let Some(b) = self.bold {
            m.push(("fontWeight", word(b, "bold", "normal")));
        }
        if let Some(k) = self.kerning {
            m.push(("kerning", word(k, "true", "false")));
        }
        if let Some(ls) = self.letter_spacing {
            m.push(("letterSpacing", Num(f64::from(ls / 20))));
        }
        if let Some(v) = self.left_margin {
            m.push(("marginLeft", Num(f64::from(v as u16))));
        }
        if let Some(v) = self.right_margin {
            m.push(("marginRight", Num(f64::from(v as u16))));
        }
        if let Some(a) = self.align {
            let a = match a {
                Align::Left => "left",
                Align::Right => "right",
                Align::Justify => "justify",
                Align::Center => "center",
            };
            m.push(("textAlign", Str(a.to_string())));
        }
        if let Some(u) = self.underline {
            m.push(("textDecoration", word(u, "underline", "none")));
        }
        if let Some(i) = self.indent {
            m.push(("textIndent", Num(f64::from(i))));
        }
        m
    }
}

pub fn css_name(member: &str) -> &str {
    match cstr(member) {
        "fontFamily" => "font-family",
        "fontSize" => "font-size",
        "fontStyle" => "font-style",
        "fontWeight" => "font-weight",
        "letterSpacing" => "letter-spacing",
        "marginLeft" => "margin-left",
        "marginRight" => "margin-right",
        "textAlign" => "text-align",
        "textDecoration" => "text-decoration",
        "textIndent" => "text-indent",
        other => other,
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transformed {
    pub color: Option<u32>,
    pub font: Option<String>,
    pub size: Option<u16>,
    pub italic: Option<bool>,
    pub bold: Option<bool>,
    pub kerning: Option<bool>,
    pub letter_spacing: Option<i16>,
    pub left_margin: Option<i16>,
    pub right_margin: Option<i16>,
    pub indent: Option<i16>,
    pub align: Option<Align>,
    pub underline: Option<bool>,
}

fn prefix(lit: &str, s: &str, cap: usize) -> bool {
    let n = s.len().min(cap);
    let (a, b) = (lit.as_bytes(), s.as_bytes());
    for i in 0..n {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return false;
        }
        if x == 0 {
            break;
        }
    }
    true
}

impl Transformed {
    pub fn member(&mut self, name: &str, value: &str) {
        let v32 = || c_strtod(value) as f32;
        match cstr(name) {
            "color" => {
                // PORT(choice): an empty colour string reads 0; the console's visitor reads from one byte past the
                // string's terminator (`strtoul(s + 1)`), bytes of its heap that the port does not have.
                let rest = value.get(1..).unwrap_or("");
                self.color = Some(c_strtoul_hex(rest) & 0xFF_FFFF);
            }
            "fontFamily" => self.font = Some(value.to_string()),
            "fontSize" => {
                let v = v32();
                self.size = Some(if v >= 3276.8f32 { 0xFFFF } else { (v * 20.0) as i64 as u16 });
            }
            "fontStyle" => {
                if prefix("normal", value, 4) {
                    self.italic = Some(false);
                } else if prefix("italic", value, 9) {
                    self.italic = Some(true);
                }
            }
            "fontWeight" => {
                if prefix("normal", value, 6) {
                    self.bold = Some(false);
                } else if prefix("bold", value, 4) {
                    self.bold = Some(true);
                }
            }
            "kerning" => {
                if prefix("true", value, 4) {
                    self.kerning = Some(false);
                } else if prefix("false", value, 5) {
                    self.kerning = Some(true);
                }
            }
            "letterSpacing" => self.letter_spacing = Some((v32() * 20.0) as i32 as i16),
            "marginLeft" => self.left_margin = Some(v32() as i64 as i16),
            "marginRight" => self.right_margin = Some(v32() as i64 as i16),
            "textAlign" => {
                self.align = if prefix("left", value, 4) {
                    Some(Align::Left)
                } else if prefix("center", value, 6) {
                    Some(Align::Center)
                } else if prefix("right", value, 5) {
                    Some(Align::Right)
                } else if prefix("justify", value, 7) {
                    Some(Align::Justify)
                } else {
                    self.align
                };
            }
            "textDecoration" => {
                if prefix("none", value, 4) {
                    self.underline = Some(false);
                } else if prefix("underline", value, 9) {
                    self.underline = Some(true);
                }
            }
            "textIndent" => self.indent = Some(v32() as i32 as i16),
            _ => {}
        }
    }
}

fn c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

pub fn c_strtod(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = b.iter().take_while(|&&c| c_space(c)).count();
    let start = i;
    if matches!(b.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let int = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    i += int;
    let mut frac = 0;
    if b.get(i) == Some(&b'.') {
        frac = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if int + frac > 0 {
            i += 1 + frac;
        }
    }
    if int + frac == 0 {
        return 0.0;
    }
    if matches!(b.get(i), Some(b'e' | b'E' | b'd' | b'D')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let exp = b.get(j..).map_or(0, |r| r.iter().take_while(|c| c.is_ascii_digit()).count());
        if exp > 0 {
            i = j + exp;
        }
    }
    let t: String =
        s.get(start..i).unwrap_or("").chars().map(|c| if matches!(c, 'd' | 'D') { 'e' } else { c }).collect();
    t.parse::<f64>().unwrap_or(0.0)
}

fn c_strtoul_hex(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut i = b.iter().take_while(|&&c| c_space(c)).count();
    let neg = b.get(i) == Some(&b'-');
    if matches!(b.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    if b.get(i) == Some(&b'0')
        && matches!(b.get(i + 1), Some(b'x' | b'X'))
        && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit)
    {
        i += 2;
    }
    let mut v: u32 = 0;
    let mut over = false;
    for &c in b.get(i..).unwrap_or(&[]).iter().take_while(|c| c.is_ascii_hexdigit()) {
        let d = (c as char).to_digit(16).unwrap_or(0);
        match v.checked_mul(16).and_then(|x| x.checked_add(d)) {
            Some(x) => v = x,
            None => over = true,
        }
    }
    if over {
        u32::MAX
    } else if neg {
        v.wrapping_neg()
    } else {
        v
    }
}

pub fn css_units(bytes: &[u8]) -> Vec<u16> {
    let cap = MAX_CSS_UNITS + 1;
    match bytes {
        [0xFF, 0xFE, rest @ ..] => rest.as_chunks::<2>().0.iter().take(cap).map(|&c| u16::from_le_bytes(c)).collect(),
        [0xFE, 0xFF, rest @ ..] => rest.as_chunks::<2>().0.iter().take(cap).map(|&c| u16::from_be_bytes(c)).collect(),
        [0xEF, 0xBB, 0xBF, rest @ ..] if bytes.len() > 2 => utf8_units(rest, cap),
        _ => utf8_units(bytes, cap),
    }
}

pub fn utf8_units(bytes: &[u8], cap: usize) -> Vec<u16> {
    let at = |i: usize| bytes.get(i).copied().unwrap_or(0);
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() && out.len() < cap {
        let b = at(i);
        i += 1;
        let (n, mut v, min) = match b {
            0x00..=0x7F => {
                out.push(u16::from(b));
                continue;
            }
            _ if b & 0xE0 == 0xC0 => (1, u32::from(b & 0x1F), 0x80),
            _ if b & 0xF0 == 0xE0 => (2, u32::from(b & 0x0F), 0x800),
            _ if b & 0xF8 == 0xF0 => (3, u32::from(b & 0x07), 0x1_0000),
            _ if b & 0xFC == 0xF8 => (4, u32::from(b & 0x03), 0x20_0000),
            _ if b & 0xFE == 0xFC => (5, u32::from(b & 0x01), 0x400_0000),
            _ => {
                out.push(0xFFFD);
                continue;
            }
        };
        let mut unit = None;
        for _ in 0..n {
            let c = at(i);
            if c == 0 {
                unit = Some(0);
                break;
            }
            if c & 0xC0 != 0x80 {
                unit = Some(0xFFFD);
                break;
            }
            v = v << 6 | u32::from(c & 0x3F);
            i += 1;
        }
        let u = unit.unwrap_or(if v < min || v > 0xFFFE { 0xFFFD } else { v as u16 });
        out.push(u);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_css_reads_each_property() {
        let mut s = StyleSheet::default();
        let css = ".a, h1 { color: #12AB34; font-size: 13px; letter-spacing: 1.5; font-weight: bold; \
                   font-style: italic; text-decoration: underline; kerning: false; margin-left: 7; margin-right: 9; \
                   text-indent: 4; text-align: justify; display: none; font-family: \"DIN\", Arial } \
                   .b { color: #123; font-size: 0; COLOR: #FFFFFF; text-align: middle }";
        assert!(s.parse_css(css));
        let a = s.get(Kind::Class, "a").expect("the class, without its dot").clone();
        assert_eq!(s.get(Kind::Tag, "h1"), Some(&a), "both selectors of the block");
        assert_eq!(a.color, Some(0xFF12_AB34), "the RGB over the default's alpha");
        assert_eq!((a.size, a.letter_spacing), (Some(260), Some(30)), "twips");
        assert_eq!((a.bold, a.italic, a.underline, a.kerning), (Some(true), Some(true), Some(true), Some(false)));
        assert_eq!((a.left_margin, a.right_margin, a.indent), (Some(7), Some(9), Some(4)), "whole pixels");
        assert_eq!((a.align, a.display), (Some(Align::Justify), Some(Display::None)));
        assert_eq!(a.face.as_deref(), Some("DIN,Arial"));
        assert_eq!(s.get(Kind::Class, "b"), Some(&Style::default()));
        let mut names = s.names();
        names.sort();
        assert_eq!(names, [".a", ".b", "h1"]);
        assert!(s.parse_css(".a { font-size: 10 }"));
        assert_eq!(s.get(Kind::Class, "a"), Some(&Style { size: Some(200), ..Style::default() }), "emptied first");
        assert_eq!(s.get(Kind::Tag, "h1"), Some(&a), "the other selector keeps its style");
    }

    #[test]
    fn get_style_set_style_and_transform() {
        let mut s = StyleSheet::default();
        assert!(s.parse_css("p { color: #0a0B0c; font-size: 13; letter-spacing: 1.5; margin-left: 7; kerning: true }"));
        let m = s.get(Kind::Tag, "p").expect("p").members();
        use StyleValue::{Num, Str};
        assert_eq!(
            m,
            [
                ("color", Str("#0A0B0C".into())),
                ("fontSize", Num(f64::from(260.0f32 * 0.05))),
                ("kerning", Str("true".into())),
                ("letterSpacing", Num(1.0)),
                ("marginLeft", Num(7.0)),
            ]
        );
        assert_eq!(css_name("marginLeft"), "margin-left");
        assert_eq!(css_name("display"), "display");
        let mut t = Transformed::default();
        for (name, value) in [("color", "#102030"), ("fontSize", "13"), ("kerning", "true"), ("fontStyle", "norm")] {
            t.member(name, value);
        }
        assert_eq!((t.color, t.size, t.kerning, t.italic), (Some(0x10_2030), Some(260), Some(false), Some(false)));
    }

    #[test]
    fn the_style_sheets_bounds() {
        let mut s = StyleSheet::default();
        let many: String = (0..MAX_STYLES + 40).map(|i| format!(".c{i}{{color:#010203}}")).collect();
        assert!(s.parse_css(&many));
        assert_eq!(s.len(), MAX_STYLES);
        assert!(s.get(Kind::Class, &format!("c{}", MAX_STYLES - 1)).is_some());
        assert!(s.get(Kind::Class, &format!("c{MAX_STYLES}")).is_none());
        let mut s = StyleSheet::default();
        let long = "n".repeat(MAX_NAME_BYTES + 1);
        assert!(s.parse_css(&format!("{long} {{ color: #010203 }} ok {{ color: #010203 }}")));
        assert_eq!(s.names(), ["ok"]);
        let mut s = StyleSheet::default();
        let huge = format!("a{{color:#010203}}{}", " ".repeat(MAX_CSS_UNITS));
        assert!(!s.parse_css(&huge));
        assert!(s.is_empty());
    }
}
