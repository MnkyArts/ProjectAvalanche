use anyhow::{Context, Result};
use ssx_assets::port_options::ButtonIcons;
use ssx_formats::t3db::LocStrings;

use super::locale;
use crate::fs::FileSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    English,
    French,
    German,
    Spanish,
    Italian,
    Japanese,
}

impl Language {
    pub const ALL: [Language; 6] = [
        Language::English,
        Language::French,
        Language::German,
        Language::Spanish,
        Language::Italian,
        Language::Japanese,
    ];

    pub fn file(self) -> &'static str {
        ["eng_us", "fre_fr", "ger_de", "spa_es", "ita_it", "jpn_jp"][self as usize]
    }

    pub fn parse(s: &str) -> Option<Language> {
        let s = s.to_ascii_lowercase();
        Language::ALL.into_iter().find(|l| l.file() == s || l.file()[..3] == s || l.file()[4..] == s)
    }

    pub fn font_region(self) -> &'static str {
        if self == Language::Japanese { "jp" } else { "na" }
    }
}

pub const PS3_SUFFIX: &str = "_PS3";

pub struct Localization {
    pub language: Language,
    pub strings: LocStrings,
    settings: [u32; 14],
    pub missing: std::collections::BTreeSet<String>,
    package_hashes: std::collections::HashSet<u32>,
    port_hashes: std::collections::HashSet<u32>,
    pub content: Option<std::sync::Arc<ssx_assets::content::GameContent>>,
    icons: ButtonIcons,
    ps3_wordings: std::collections::HashMap<u32, u32>,
    worded_reads: std::sync::atomic::AtomicU64,
}

impl Localization {
    pub fn load(files: &dyn FileSource, language: Language) -> Result<Self> {
        let path = format!("data/xenon/loc/{}.db", language.file());
        let data = files.read(&path).with_context(|| format!("{path} not found"))?;
        let strings = LocStrings::parse(&data).with_context(|| format!("parsing {path}"))?;
        Ok(Localization {
            language,
            strings,
            settings: locale::settings(language),
            missing: Default::default(),
            package_hashes: Default::default(),
            port_hashes: Default::default(),
            content: None,
            icons: ButtonIcons::default(),
            ps3_wordings: Default::default(),
            worded_reads: Default::default(),
        })
    }

    pub fn content_lang(&self) -> ssx_content::strings::Lang {
        ssx_content::strings::Lang::from_game_file(self.language.file()).unwrap_or(ssx_content::strings::Lang::En)
    }

    pub fn apply_package_strings(&mut self, strings: &[ssx_assets::content::m6::PackageString]) -> Vec<String> {
        let mut refused = Vec::new();
        for s in strings {
            let hash = ssx_formats::t3db::loc_hash(&s.key);
            match self.strings.by_hash.get_mut(&hash) {
                Some((key, text)) if key.eq_ignore_ascii_case(&s.key) => *text = Some(s.text.clone()),
                Some((key, _)) => {
                    refused.push(format!("{} ({}): its key's hash {hash:#010x} is the key {key}'s", s.key, s.source));
                    continue;
                }
                None => drop(self.strings.by_hash.insert(hash, (s.key.clone(), Some(s.text.clone())))),
            }
            self.package_hashes.insert(hash);
        }
        refused
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn empty(language: Language) -> Self {
        Localization {
            language,
            strings: Default::default(),
            settings: locale::settings(language),
            missing: Default::default(),
            package_hashes: Default::default(),
            port_hashes: Default::default(),
            content: None,
            icons: ButtonIcons::default(),
            ps3_wordings: Default::default(),
            worded_reads: Default::default(),
        }
    }

    pub fn text(&mut self, key: &str) -> String {
        match self.lookup(key) {
            Some(t) => t.to_string(),
            None => {
                self.missing.insert(key.to_string());
                key.to_string()
            }
        }
    }

    pub fn add_port_string(&mut self, key: &str, text: &str) -> Result<()> {
        let hash = ssx_formats::t3db::loc_hash(key);
        if self.package_hashes.contains(&hash) || self.port_hashes.contains(&hash) {
            return Ok(());
        }
        if let Some((id, _)) = self.strings.by_hash.get(&hash) {
            anyhow::bail!("the port's string {key} has the hash {hash:#010x} of the table's {id}");
        }
        self.strings.by_hash.insert(hash, (key.to_string(), Some(text.to_string())));
        self.port_hashes.insert(hash);
        self.note_wording(key, hash);
        Ok(())
    }

    pub fn find(&self, key: &str) -> Option<String> {
        self.lookup(key).map(str::to_string)
    }

    // PORT(choice): with the PlayStation 3 button icons a text of the port's that names the pad's buttons in words says
    // Sony's names (Cross, Circle, Square, Triangle, L1, R1, L2, R2, L3, R3, Select, Start, the PS button); the
    // spellings are the PS3 input names this executable carries (ps3_button_cross 0x821B816C, _circle 0x821B8158,
    // _square 0x821B82F8, _triangle 0x821B8320, _l1 0x821B81F4, _r1 0x821B8290, _l2 0x821B8204, _r2 0x821B82A0,
    // _select 0x821B82E4, _start 0x821B830C) and classloader.gfx's CALLOUT_L3 / CALLOUT_R3; the PS button has no name
    // on the disc (Sony's). The disc's six string tables name no button in words (their buttons are ^A^-style
    // tokens, drawn as icons). The console had none of these texts; its PS3 build is not this disc.
    fn lookup(&self, key: &str) -> Option<&str> {
        let hash = ssx_formats::t3db::loc_hash(key);
        if let Some(&ps3) = self.ps3_wordings.get(&hash) {
            self.worded_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let kept = self.package_hashes.contains(&hash) && !self.package_hashes.contains(&ps3);
            if self.icons.is_playstation()
                && !kept
                && let Some((_, t)) = self.strings.by_hash.get(&ps3)
            {
                return Some(t.as_deref().unwrap_or(""));
            }
        }
        self.strings.by_hash.get(&hash).map(|(_, t)| t.as_deref().unwrap_or(""))
    }

    pub fn set_button_icons(&mut self, icons: ButtonIcons) -> bool {
        std::mem::replace(&mut self.icons, icons) != icons
    }

    pub fn button_icons(&self) -> ButtonIcons {
        self.icons
    }

    pub fn worded_reads(&self) -> u64 {
        self.worded_reads.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn note_wording(&mut self, key: &str, hash: u32) {
        if let Some(base) = key.strip_suffix(PS3_SUFFIX).filter(|b| !b.is_empty()) {
            self.ps3_wordings.insert(ssx_formats::t3db::loc_hash(base), hash);
        }
    }

    pub fn format(&mut self, key: &str, args: &[&str]) -> String {
        let t = self.text(key);
        substitute(&t, args)
    }

    pub fn setting(&self, i: usize) -> u32 {
        self.settings[i]
    }

    fn metric(&self) -> bool {
        self.setting(6) == 0x25
    }

    pub fn percent(&self, v: i64) -> String {
        if self.setting(8) == 0x27 { format!("{v} %") } else { format!("{v}%") }
    }

    pub fn int(&self, v: i64) -> String {
        let m = v.wrapping_abs();
        let text = if m < 1_000_000_000 {
            group(&(m as i32).to_string(), self.digit_separator())
        } else {
            self.billions((m as f64) as f32, self.find_billions())
        };
        if v < 0 { format!("-{text}") } else { text }
    }

    pub fn int32(&self, v: i32) -> String {
        let m = v.wrapping_abs();
        let text = if m < 1_000_000_000 {
            group(&m.to_string(), self.digit_separator())
        } else {
            self.billions(f64::from(m) as f32, self.find_billions())
        };
        if v < 0 { format!("-{text}") } else { text }
    }

    pub fn abbreviated_int(&mut self, v: u32) -> String {
        if v < 1_000_000_000 {
            return group(&v.to_string(), self.digit_separator());
        }
        let suffix = self.text("TXT_CURRENCY_BILLIONS");
        self.billions(f64::from(v) as f32, suffix)
    }

    fn digit_separator(&self) -> Option<char> {
        match self.setting(0) {
            0 => Some(','),
            1 => Some('.'),
            2 => Some(' '),
            _ => None,
        }
    }

    fn billions(&self, magnitude: f32, suffix: String) -> String {
        let n = magnitude * f32::from_bits(0x3089_705F);
        format!("{} {suffix}", self.number(f64::from(n), 1))
    }

    fn find_billions(&self) -> String {
        self.find("TXT_CURRENCY_BILLIONS").unwrap_or_else(|| "TXT_CURRENCY_BILLIONS".into())
    }

    pub fn number(&self, v: f64, decimals: u8) -> String {
        let negative = v < 0.0;
        let mut s = fixed(if negative { f64::from((-v) as f32) } else { v }, decimals).into_bytes();
        let (mark, separator) = match self.setting(1) {
            4 => (None, Some(b',')),
            5 => (Some(b','), Some(b'.')),
            6 => (Some(b','), Some(b' ')),
            7 | 8 => (Some(b','), None),
            9 => (Some(b'.'), Some(b' ')),
            _ => (None, None),
        };
        let tail = if decimals == 0 { 0 } else { usize::from(decimals) + 1 };
        if let Some(mark) = mark
            && decimals > 0
        {
            // PORT(choice): the mark is stored only inside the text. 0x8256AD64 / 0x8256ADC0 / 0x8256AE1C / 0x8256AE38
            // store it at the text's end − (decimals + 1) unchecked, which lies before the text's start only for `nan` /
            // `inf` with 3 or more decimals (every caller passes 0 to 2): the console wrote outside the string there.
            if let Some(c) = s.len().checked_sub(tail).and_then(|i| s.get_mut(i)) {
                *c = mark;
            }
        }
        if let Some(separator) = separator {
            let int = s.len().saturating_sub(tail);
            for at in (1..int).rev().filter(|at| (int - at) % 3 == 0) {
                s.insert(at, separator);
            }
        }
        let mut out: String = s.into_iter().map(char::from).collect();
        if negative {
            out.insert(0, '-');
        }
        out
    }

    pub fn speed(&self, metres_per_second: f32) -> String {
        let k = if self.metric() { 3.6 } else { 2.236_936_3 };
        self.int32((metres_per_second * k) as i32)
    }

    pub fn speed_unit(&mut self) -> String {
        let key = if self.metric() { "TXT_UNIT_KILOMETRES_PER_HOUR_ABBR" } else { "TXT_UNIT_MILES_PER_HOUR_ABBR" };
        self.text(key)
    }

    pub fn distance(&self, metres: f32, decimals: u8) -> String {
        let v = match self.setting(6) {
            0x25 => f64::from(metres),
            0x23 | 0x24 => f64::from((f64::from(metres) * f64::from(FEET_PER_METRE)) as f32),
            _ => 0.0,
        };
        self.number(v, decimals)
    }

    pub fn distance_long(&mut self, metres: f32, decimals: u8) -> String {
        let n = self.distance(metres, decimals);
        match self.setting(6) {
            0x25 => self.format("TXT_METER_LONG_LOWER_CAPS", &[&n]),
            0x23 | 0x24 => self.format("TXT_FEET_LONG_LOWER_CAPS", &[&n]),
            _ => String::new(),
        }
    }

    pub fn distance_with_unit(&mut self, metres: f32, decimals: u8) -> String {
        let n = self.distance(metres, decimals);
        match self.setting(6) {
            0x25 => self.format("TXT_METER_SHORT_LOWER_CAPS", &[&n]),
            0x23 | 0x24 => self.format("TXT_FEET_SHORT_LOWER_CAPS", &[&n]),
            _ => String::new(),
        }
    }

    pub fn distance_unit(&mut self) -> String {
        let key = if self.metric() { "TXT_LE_RESULTS_PHRASE_UNIT_METERS" } else { "TXT_LE_RESULTS_PHRASE_UNIT_FEET" };
        self.text(key)
    }

    pub fn currency(&mut self, v: i64, include_symbol: bool) -> String {
        let n = self.int(v);
        if include_symbol { self.with_symbol(n) } else { n }
    }

    pub fn currency32(&mut self, v: i32, include_symbol: bool) -> String {
        let n = self.int32(v);
        if include_symbol { self.with_symbol(n) } else { n }
    }

    fn with_symbol(&mut self, n: String) -> String {
        let symbol = self.text("TXT_DOLLAR");
        match self.setting(11) {
            0x31 => format!("{symbol} {n}"),
            0x32 => format!("{symbol}{n}"),
            0x33 => format!("{n} {symbol}"),
            _ => String::new(),
        }
    }

    pub fn ordinal(&mut self, n: i64) -> String {
        let s = n.to_string();
        let b = s.as_bytes();
        let last = b[b.len() - 1];
        let prev = if b.len() > 1 { b[b.len() - 2] } else { 0 };
        let key = match (prev, last) {
            (b'1', b'1' | b'2' | b'3') => "TXT_LE_RESULTS_ORDINAL_TH",
            (_, b'1') => "TXT_LE_RESULTS_ORDINAL_ST",
            (_, b'2') => "TXT_LE_RESULTS_ORDINAL_ND",
            (_, b'3') => "TXT_LE_RESULTS_ORDINAL_RD",
            _ => "TXT_LE_RESULTS_ORDINAL_TH",
        };
        let suffix = self.text(key);
        format!("{n}{suffix}")
    }

    pub fn race_time(&self, ms: u32) -> String {
        let (m, s, c) = ((ms / 60_000) % 60, (ms / 1000) % 60, (ms / 10) % 100);
        match self.setting(4) {
            0x20 => format!("{m:02}:{s:02},{c:02}"),
            _ => format!("{m:02}:{s:02}.{c:02}"),
        }
    }
}

const FEET_PER_METRE: f32 = f32::from_bits(0x4051_F948);

fn fixed(v: f64, decimals: u8) -> String {
    let mut out = String::new();
    if v.is_sign_negative() {
        out.push('-');
    }
    if v.is_nan() {
        out.push_str("nan");
        return out;
    }
    if v.is_infinite() {
        out.push_str("inf");
        return out;
    }
    let (digits, decpt) = fcvt(v.abs(), decimals);
    let len = digits.len() as i32;
    let digit = |at: i32| usize::try_from(at).ok().and_then(|at| digits.get(at)).map_or('0', |&c| char::from(c));
    if decpt <= 0 {
        out.push('0');
    } else {
        out.extend((0..decpt).map(digit));
    }
    if decpt < len {
        out.push('.');
    }
    out.extend((decpt..decpt + (len - decpt).min(i32::from(decimals))).map(digit));
    out
}

fn fcvt(m: f64, decimals: u8) -> (Vec<u8>, i32) {
    let (significant, mut decpt) = significant_digits(m);
    let asked = i32::from(decimals).min(0x15B - decpt);
    let mut digits = Vec::new();
    if let Ok(n) = usize::try_from(decpt + asked) {
        digits.extend((0..n).map(|i| significant.get(i).copied().unwrap_or(b'0')));
        if significant.get(n).is_some_and(|&c| c >= b'5') && !increment(&mut digits) {
            digits.insert(0, b'1');
            decpt += 1;
        }
    }
    (digits, decpt)
}

fn significant_digits(m: f64) -> (Vec<u8>, i32) {
    if m == 0.0 {
        return (vec![b'0'], 0);
    }
    let bits = m.to_bits();
    let (biased, fraction) = (((bits >> 52) & 0x7FF) as i32, bits & ((1 << 52) - 1));
    let (mantissa, e) = if biased == 0 { (fraction, -1074) } else { (fraction | 1 << 52, biased - 1075) };
    let e = e + mantissa.trailing_zeros() as i32;
    let precision = if e >= 0 { 18 + e as usize * 30_103 / 100_000 } else { 19 + (-e) as usize * 69_898 / 100_000 };
    let (mut digits, mut exponent, mut negative, mut in_exponent) = (Vec::new(), 0i32, false, false);
    for b in format!("{m:.precision$e}").bytes() {
        match b {
            b'e' => in_exponent = true,
            b'-' => negative = true,
            b'0'..=b'9' if in_exponent => exponent = exponent * 10 + i32::from(b - b'0'),
            b'0'..=b'9' => digits.push(b),
            _ => {}
        }
    }
    let mut decpt = if negative { 1 - exponent } else { 1 + exponent };
    if digits.len() > 17 {
        let up = digits[17] >= b'5';
        digits.truncate(17);
        if up && !increment(&mut digits) {
            digits = vec![b'1'];
            decpt += 1;
        }
    }
    while digits.len() > 1 && digits.last() == Some(&b'0') {
        digits.pop();
    }
    (digits, decpt)
}

fn increment(digits: &mut [u8]) -> bool {
    for d in digits.iter_mut().rev() {
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            return true;
        }
    }
    false
}

fn group(digits: &str, sep: Option<char>) -> String {
    let Some(sep) = sep else { return digits.to_string() };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum FormatArg<'a> {
    Int(i64),
    Float(f64),
    Str(&'a str),
}

pub use ssx_formats::t3db::format::{Placeholder, placeholders};

pub fn format_positional(text: &str, args: &[FormatArg]) -> String {
    let found: Vec<(usize, usize, u8, Option<String>, char)> = placeholders(text)
        .into_iter()
        .filter_map(|p| match p {
            Placeholder::Arg { at, len, number, spec, conversion } => Some((at, len, number, spec, conversion)),
            Placeholder::Text { .. } => None,
        })
        .take(9)
        .collect();
    let mut out = String::with_capacity(text.len() + 16);
    let mut from = 0;
    for &(at, len, number, _, _) in &found {
        let first = found.iter().find(|f| f.2 == number).unwrap_or(&found[0]);
        out.push_str(&text[from..at]);
        from = (at + len).min(text.len());
        match args.get(usize::from(number) - 1) {
            Some(arg) => out.push_str(&printf(first.3.as_deref().unwrap_or(""), first.4, Some(arg))),
            None => out.push_str(&text[at..from]),
        }
    }
    out.push_str(&text[from..]);
    out
}

fn printf(spec: &str, conversion: char, arg: Option<&FormatArg>) -> String {
    let b = spec.as_bytes();
    let mut i = 0;
    let (mut left, mut plus, mut space, mut alt, mut zero) = (false, false, false, false, false);
    while let Some(&c) = b.get(i) {
        match c {
            b'-' => left = true,
            b'+' => plus = true,
            b' ' => space = true,
            b'#' => alt = true,
            b'0' => zero = true,
            _ => break,
        }
        i += 1;
    }
    let digits = |i: &mut usize| {
        let s = *i;
        while b.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        spec[s..*i].parse::<usize>().ok()
    };
    let width = digits(&mut i).unwrap_or(0);
    let precision = if b.get(i) == Some(&b'.') {
        i += 1;
        Some(digits(&mut i).unwrap_or(0))
    } else {
        None
    };
    let sign = |neg: bool| {
        if neg {
            "-"
        } else if plus {
            "+"
        } else if space {
            " "
        } else {
            ""
        }
    };
    let (prefix, body, numeric) = match (conversion, arg) {
        (_, Some(FormatArg::Str(t))) if conversion != 's' => (String::new(), t.to_string(), false),
        ('s', Some(FormatArg::Str(t))) => {
            (String::new(), precision.map_or(t.to_string(), |p| t.chars().take(p).collect()), false)
        }
        ('s', _) => (String::new(), String::new(), false),
        ('c', Some(FormatArg::Int(v))) => (String::new(), char::from(*v as u8).to_string(), false),
        ('d', Some(FormatArg::Int(v))) => {
            let v = *v as i32;
            let mut d = v.unsigned_abs().to_string();
            if let Some(p) = precision {
                d = if p == 0 && v == 0 { String::new() } else { format!("{d:0>p$}") };
            }
            (sign(v < 0).to_string(), d, precision.is_none())
        }
        ('u', Some(FormatArg::Int(v))) => {
            let mut d = (*v as u32).to_string();
            if let Some(p) = precision {
                d = if p == 0 && *v as u32 == 0 { String::new() } else { format!("{d:0>p$}") };
            }
            (String::new(), d, precision.is_none())
        }
        ('f', Some(FormatArg::Float(v))) => {
            let p = precision.unwrap_or(6);
            let mut d = format!("{:.p$}", v.abs());
            if alt && p == 0 {
                d.push('.');
            }
            (sign(v.is_sign_negative() && *v != 0.0).to_string(), d, true)
        }
        ('f', Some(FormatArg::Int(v))) => (String::new(), v.to_string(), false),
        ('d' | 'u' | 'c', Some(FormatArg::Float(v))) => (String::new(), v.to_string(), false),
        _ => (String::new(), String::new(), false),
    };
    let len = prefix.chars().count() + body.chars().count();
    let pad = width.saturating_sub(len);
    if left {
        format!("{prefix}{body}{}", " ".repeat(pad))
    } else if zero && numeric {
        format!("{prefix}{}{body}", "0".repeat(pad))
    } else {
        format!("{}{prefix}{body}", " ".repeat(pad))
    }
}

pub fn substitute(text: &str, args: &[&str]) -> String {
    let args: Vec<FormatArg> = args.iter().map(|a| FormatArg::Str(a)).collect();
    format_positional(text, &args)
}

#[rustfmt::skip]
const CAPITALS: [(u8, u8, u16, u16); 216] = [
    (8, 7, 0x00E0, 0x0041), (8, 7, 0x00E1, 0x0041), (8, 7, 0x00E2, 0x0041), (8, 7, 0x00E3, 0x0041),
    (8, 7, 0x00E4, 0x0041), (8, 7, 0x00E5, 0x0041), (8, 7, 0x00E7, 0x0043), (8, 7, 0x00E8, 0x0045),
    (8, 7, 0x00E9, 0x0045), (8, 7, 0x00EA, 0x0045), (8, 7, 0x00EB, 0x0045), (8, 7, 0x00EC, 0x0049),
    (8, 7, 0x00ED, 0x0049), (8, 7, 0x00EE, 0x0049), (8, 7, 0x00EF, 0x0049), (8, 7, 0x00F1, 0x004E),
    (8, 7, 0x00F2, 0x004F), (8, 7, 0x00F3, 0x004F), (8, 7, 0x00F4, 0x004F), (8, 7, 0x00F6, 0x004F),
    (8, 7, 0x00F8, 0x004F), (8, 7, 0x00F9, 0x0055), (8, 7, 0x00FA, 0x0055), (8, 7, 0x00FB, 0x0055),
    (8, 7, 0x00FC, 0x0055), (8, 7, 0x00FD, 0x0059), (8, 7, 0x0105, 0x0041), (8, 7, 0x010D, 0x0043),
    (8, 7, 0x0142, 0x004C), (8, 7, 0x0144, 0x004E), (8, 7, 0x0161, 0x0053), (8, 7, 0x017C, 0x005A),
    (8, 7, 0x0119, 0x0045), (8, 7, 0x017A, 0x005A), (8, 7, 0x011B, 0x0045), (8, 7, 0x017E, 0x005A),
    (8, 7, 0x015F, 0x0053), (8, 7, 0x0148, 0x004E), (8, 7, 0x011F, 0x0047), (8, 7, 0x0107, 0x0043),
    (8, 7, 0x0131, 0x0049), (8, 7, 0x015B, 0x0053), (8, 7, 0x0159, 0x0052), (8, 7, 0x016F, 0x0055),
    (8, 7, 0x0165, 0x0054), (8, 7, 0x0151, 0x004F), (8, 7, 0x0117, 0x0045), (8, 7, 0x0163, 0x0054),
    (8, 7, 0x0103, 0x0041), (8, 7, 0x010F, 0x0044), (8, 7, 0x00C0, 0x0041), (8, 7, 0x00C1, 0x0041),
    (8, 7, 0x00C2, 0x0041), (8, 7, 0x00C3, 0x0041), (8, 7, 0x00C4, 0x0041), (8, 7, 0x00C5, 0x0041),
    (8, 7, 0x00C7, 0x0043), (8, 7, 0x00C8, 0x0045), (8, 7, 0x00C9, 0x0045), (8, 7, 0x00CA, 0x0045),
    (8, 7, 0x00CC, 0x0045), (8, 7, 0x00CC, 0x0049), (8, 7, 0x00CD, 0x0049), (8, 7, 0x00CE, 0x0049),
    (8, 7, 0x00CF, 0x0049), (8, 7, 0x00D1, 0x004E), (8, 7, 0x00D2, 0x004F), (8, 7, 0x00D3, 0x004F),
    (8, 7, 0x00D4, 0x004F), (8, 7, 0x00D6, 0x004F), (8, 7, 0x00D8, 0x004F), (8, 7, 0x00D9, 0x0055),
    (8, 7, 0x00DA, 0x0055), (8, 7, 0x00DB, 0x0055), (8, 7, 0x00DC, 0x0055), (8, 7, 0x00DD, 0x0059),
    (8, 7, 0x0104, 0x0041), (8, 7, 0x010C, 0x0043), (8, 7, 0x0141, 0x004C), (8, 7, 0x0143, 0x004E),
    (8, 7, 0x0160, 0x0053), (8, 7, 0x017B, 0x005A), (8, 7, 0x0118, 0x0045), (8, 7, 0x0179, 0x005A),
    (8, 7, 0x011A, 0x0045), (8, 7, 0x017D, 0x005A), (8, 7, 0x015E, 0x0053), (8, 7, 0x0147, 0x004E),
    (8, 7, 0x011E, 0x0047), (8, 7, 0x0106, 0x0043), (8, 7, 0x015A, 0x0053), (8, 7, 0x0158, 0x0052),
    (8, 7, 0x016E, 0x0055), (8, 7, 0x0164, 0x0054), (8, 7, 0x0150, 0x004F), (8, 7, 0x0116, 0x004F),
    (8, 7, 0x0162, 0x0054), (8, 7, 0x0102, 0x0041), (8, 7, 0x010E, 0x0044), (0, 0, 0x00A0, 0x00A0),
    (0, 0, 0x00A1, 0x00A1), (0, 0, 0x00A3, 0x00A3), (0, 0, 0x00AA, 0x00AA), (0, 0, 0x00B0, 0x00B0),
    (0, 0, 0x00BA, 0x00BA), (0, 0, 0x00BF, 0x00BF), (0, 0, 0x00E6, 0x00C6), (0, 0, 0x00E0, 0x00C0),
    (0, 0, 0x00E1, 0x00C1), (0, 0, 0x00E2, 0x00C2), (0, 0, 0x00E3, 0x00C3), (0, 0, 0x00E4, 0x00C4),
    (0, 0, 0x00E5, 0x00C5), (0, 0, 0x00E7, 0x00C7), (0, 0, 0x00E8, 0x00C8), (0, 0, 0x00E9, 0x00C9),
    (0, 0, 0x00EA, 0x00CA), (0, 0, 0x00EB, 0x00CB), (0, 0, 0x00EC, 0x00CC), (0, 0, 0x00ED, 0x00CD),
    (0, 0, 0x00EE, 0x00CE), (0, 0, 0x00EF, 0x00CF), (0, 0, 0x00F1, 0x00D1), (0, 0, 0x00F2, 0x00D2),
    (0, 0, 0x00F3, 0x00D3), (0, 0, 0x00F4, 0x00D4), (0, 0, 0x00F5, 0x00D5), (0, 0, 0x00F6, 0x00D6),
    (0, 0, 0x00F8, 0x00D8), (0, 0, 0x00F9, 0x00D9), (0, 0, 0x00FA, 0x00DA), (0, 0, 0x00FB, 0x00DB),
    (0, 0, 0x00FC, 0x00DC), (0, 0, 0x00FD, 0x00DD), (0, 0, 0x0105, 0x0104), (0, 0, 0x010D, 0x010C),
    (0, 0, 0x0119, 0x0118), (0, 0, 0x013A, 0x0139), (0, 0, 0x0142, 0x0141), (0, 0, 0x0144, 0x0143),
    (0, 0, 0x0153, 0x0152), (0, 0, 0x0161, 0x0160), (0, 0, 0x0171, 0x0170), (0, 0, 0x017C, 0x017B),
    (0, 0, 0x017A, 0x0179), (0, 0, 0x011B, 0x011A), (0, 0, 0x017E, 0x017D), (0, 0, 0x015F, 0x015E),
    (0, 0, 0x0148, 0x0147), (0, 0, 0x011F, 0x011E), (0, 0, 0x0107, 0x0106), (0, 0, 0x0131, 0x0049),
    (0, 0, 0x015B, 0x015A), (0, 0, 0x0159, 0x0158), (0, 0, 0x016F, 0x016E), (0, 0, 0x0165, 0x0164),
    (0, 0, 0x0151, 0x0150), (0, 0, 0x0117, 0x0116), (0, 0, 0x0163, 0x0162), (0, 0, 0x0103, 0x0102),
    (0, 0, 0x010F, 0x010E), (0, 0, 0x02DD, 0x02DC), (0, 0, 0x2013, 0x2013), (0, 0, 0x2019, 0x2019),
    (0, 0, 0x201C, 0x201C), (0, 0, 0x201D, 0x201D), (0, 0, 0x2026, 0x2026), (0, 0, 0x2122, 0x2122),
    (0, 0, 0x0430, 0x0410), (0, 0, 0x0431, 0x0411), (0, 0, 0x0432, 0x0412), (0, 0, 0x0433, 0x0413),
    (0, 0, 0x0434, 0x0414), (0, 0, 0x0435, 0x0415), (0, 0, 0x0436, 0x0416), (0, 0, 0x0437, 0x0417),
    (0, 0, 0x0438, 0x0418), (0, 0, 0x0439, 0x0419), (0, 0, 0x043A, 0x041A), (0, 0, 0x043B, 0x041B),
    (0, 0, 0x043C, 0x041C), (0, 0, 0x043D, 0x041D), (0, 0, 0x043E, 0x041E), (0, 0, 0x043F, 0x041F),
    (0, 0, 0x0440, 0x0420), (0, 0, 0x0441, 0x0421), (0, 0, 0x0442, 0x0422), (0, 0, 0x0443, 0x0423),
    (0, 0, 0x0444, 0x0424), (0, 0, 0x0445, 0x0425), (0, 0, 0x0446, 0x0426), (0, 0, 0x0447, 0x0427),
    (0, 0, 0x0448, 0x0428), (0, 0, 0x0449, 0x0429), (0, 0, 0x044A, 0x042A), (0, 0, 0x044B, 0x042B),
    (0, 0, 0x044C, 0x042C), (0, 0, 0x044D, 0x042D), (0, 0, 0x044E, 0x042E), (0, 0, 0x044F, 0x042F),
    (0, 0, 0x0451, 0x0401), (0, 0, 0x00E1, 0x00C1), (0, 0, 0x010D, 0x010C), (0, 0, 0x010F, 0x010E),
    (0, 0, 0x00E9, 0x00C9), (0, 0, 0x011B, 0x011A), (0, 0, 0x00ED, 0x00CD), (0, 0, 0x0148, 0x0147),
    (0, 0, 0x00F3, 0x00D3), (0, 0, 0x0159, 0x0158), (0, 0, 0x0161, 0x0160), (0, 0, 0x0165, 0x0164),
    (0, 0, 0x00FA, 0x00DA), (0, 0, 0x016F, 0x016E), (0, 0, 0x00FD, 0x00DD), (0, 0, 0x017E, 0x017D),
];

const CAPITALS_TWO: (u8, u8, char, [char; 2]) = (9, 8, '\u{DF}', ['S', 'S']);

fn capital(c: char, sel: (u32, u32), out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_uppercase());
        return;
    }
    let fits = |s1: u8, s2: u8| (s1 == 0 || u32::from(s1) == sel.0) && (s2 == 0 || u32::from(s2) == sel.1);
    let u = u32::from(c);
    let one = CAPITALS
        .iter()
        .find(|&&(s1, s2, small, cap)| fits(s1, s2) && (u32::from(small) == u || u32::from(cap) == u))
        .and_then(|&(_, _, _, cap)| char::from_u32(u32::from(cap)));
    match one {
        Some(cap) => out.push(cap),
        None => {
            let (s1, s2, small, two) = CAPITALS_TWO;
            if fits(s1, s2) && small == c { out.extend(two) } else { out.push(c) }
        }
    }
}

impl Language {
    pub fn case_selectors(self) -> (u32, u32) {
        match self {
            Language::French => (8, 7),
            Language::German => (9, 8),
            Language::Spanish => (0x13, 0x13),
            Language::Italian => (0xD, 0xC),
            Language::Japanese => (0xE, 0xD),
            Language::English => (0x16, 0x17),
        }
    }
}

impl Localization {
    pub fn text_capitals(&mut self, key: &str) -> String {
        match self.find(key) {
            Some(t) => capitals(&t, self.language.case_selectors()),
            None => self.text(key),
        }
    }
}

pub fn capitals(text: &str, sel: (u32, u32)) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut in_spec, mut no_spec) = (false, false);
    let (mut state, mut count, mut start) = (0u8, 0u32, 0usize);
    let mut prev = '\0';
    for c in text.chars() {
        if !in_spec && !no_spec && c == '%' {
            (in_spec, state, count, start) = (true, 0, 0, out.len());
        }
        no_spec = false;
        if !in_spec {
            capital(c, sel, &mut out);
            prev = c;
            continue;
        }
        let next = match c {
            '#' | '+' | '-' if state == 0 => Some(1),
            '%' if state == 0 && count == 0 => Some(0),
            '%' if state == 0 && count == 1 => Some(7),
            '*' if state <= 1 => Some(2),
            '.' if state <= 2 => Some(4),
            '0'..='9' if state <= 1 => Some(2),
            '0'..='9' if state == 2 || state == 3 => Some(state),
            '0'..='9' if state == 4 => Some(3),
            's' if state == 1 => (prev != ' ').then_some(7),
            'c' | 'd' | 'e' | 'E' | 'f' | 'g' | 'G' | 'i' | 'n' | 'o' | 'p' | 's' | 'u' | 'x' | 'X'
                if matches!(state, 0 | 1 | 2 | 3 | 5) =>
            {
                Some(7)
            }
            'L' | 'h' | 'l' if state <= 3 => Some(5),
            _ => None,
        };
        match next {
            Some(s) => {
                state = s;
                count += 1;
                out.push(c);
                if state == 7 {
                    in_spec = false;
                }
            }
            None => {
                out.truncate(start);
                (in_spec, no_spec) = (false, true);
            }
        }
        prev = c;
    }
    if in_spec {
        out.truncate(start);
    }
    out
}

pub fn breadcrumb_capitals(text: &str) -> String {
    capitals(text, (0, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capitals_as_the_string_manager_makes_them() {
        let b = breadcrumb_capitals;
        assert_eq!(b("Whitehorn Mountain"), "WHITEHORN MOUNTAIN");
        assert_eq!(b("Mont Blanc · Aiguille du Goûter"), "MONT BLANC · AIGUILLE DU GOÛTER");
        assert_eq!(b("Großglockner"), "GROßGLOCKNER");
        assert_eq!(b("Эльбрус ёлка ı"), "ЭЛЬБРУС ЁЛКА I");
        assert_eq!(b("ΑΒΓ αβγ 富士山"), "ΑΒΓ αβγ 富士山");
        assert_eq!(b("score %1s of %-5.2f"), "SCORE %1s OF %-5.2f");
        assert_eq!(b("100%% sure"), "100%% SURE");
        assert_eq!(b("50% off"), "50OFF");
        assert_eq!(b("a %"), "A ");
        let fr = Language::French.case_selectors();
        assert_eq!(capitals("Aiguille du Goûter Ì", fr), "AIGUILLE DU GOUTER E");
        assert_eq!(capitals("Großglockner", Language::German.case_selectors()), "GROSSGLOCKNER");
        assert_eq!(capitals("Großglockner é", Language::English.case_selectors()), "GROßGLOCKNER É");
    }

    fn loc(language: Language) -> Localization {
        Localization {
            language,
            strings: Default::default(),
            settings: locale::settings(language),
            missing: Default::default(),
            package_hashes: Default::default(),
            port_hashes: Default::default(),
            content: None,
            icons: ButtonIcons::default(),
            ps3_wordings: Default::default(),
            worded_reads: Default::default(),
        }
    }

    #[test]
    fn formats() {
        let mut en = loc(Language::English);
        assert_eq!(en.int(1_234_567), "1,234,567");
        assert_eq!(en.int(-5), "-5");
        assert_eq!(en.number(1234.5, 1), "1,234.5");
        assert_eq!(en.race_time(83_456), "01:23.45");
        assert_eq!(en.speed(10.0), "36");
        assert_eq!(en.text("TXT_NOT_THERE"), "TXT_NOT_THERE");
        let fr = loc(Language::French);
        assert_eq!(fr.number(1234.5, 1), "1 234,5");
        let de = loc(Language::German);
        assert_eq!(de.int(1234), "1.234");
        assert_eq!(de.race_time(83_456), "01:23,45");
        assert_eq!(substitute("%1s behind %2s", &["2.5", "Zoe"]), "2.5 behind Zoe");
        assert_eq!(substitute("%2s vor %1s", &["Zoe", "2,5"]), "2,5 vor Zoe");
        assert_eq!(substitute("100% %1S", &["x"]), "100% x");
        assert_eq!(substitute("%%1s and %%", &["a"]), "%a and %%");
        assert_eq!(substitute("%1s %3s", &["a"]), "a %3s");
        use super::FormatArg::{Float, Int, Str};
        assert_eq!(format_positional("%1[02]d:%2[02]d", &[Int(5), Int(7)]), "05:07");
        assert_eq!(format_positional("%1[.1]f km", &[Float(2.26)]), "2.3 km");
        assert_eq!(format_positional("%1d / %1[05]d", &[Int(42)]), "42 / 42");
        assert_eq!(format_positional("%1u%2c", &[Int(-1), Int(65)]), "4294967295A");
        assert_eq!(format_positional("%1[-4]s|", &[Str("ab")]), "ab  |");
        assert_eq!(format_positional("%d %1x %0s %1[2d", &[Int(1)]), "%d %1x %0s %1[2d");
        assert_eq!(Language::parse("ger_de"), Some(Language::German));
        assert_eq!(Language::parse("jpn"), Some(Language::Japanese));
    }

    #[test]
    fn ordinals_and_currency() {
        let mut en = loc(Language::English);
        assert_eq!(en.ordinal(1), "1TXT_LE_RESULTS_ORDINAL_ST");
        assert_eq!(en.ordinal(12), "12TXT_LE_RESULTS_ORDINAL_TH");
        assert_eq!(en.ordinal(23), "23TXT_LE_RESULTS_ORDINAL_RD");
        assert_eq!(en.ordinal(10), "10TXT_LE_RESULTS_ORDINAL_TH");
        assert_eq!(en.currency(7500, true), "TXT_DOLLAR7,500");
        assert_eq!(en.currency(7500, false), "7,500");
        let mut de = loc(Language::German);
        assert_eq!(de.currency(7500, true), "7.500 TXT_DOLLAR");
    }

    #[test]
    fn abbreviated_ints() {
        let mut en = loc(Language::English);
        assert_eq!(en.abbreviated_int(999_999_999), "999,999,999");
        assert_eq!(en.abbreviated_int(1_000_000_000), "1.0 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.abbreviated_int(u32::MAX), "4.3 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.abbreviated_int(-1i32 as u32), "4.3 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.abbreviated_int(i32::MIN as u32), "2.1 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.abbreviated_int(1_050_000_000), "1.0 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.abbreviated_int(1_150_000_000), "1.1 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.int(999_999_999), "999,999,999");
        assert_eq!(en.int(1_500_000_000), "1.5 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.int(-2_000_000_000), "-2.0 TXT_CURRENCY_BILLIONS");
        let mut de = loc(Language::German);
        assert_eq!(de.abbreviated_int(1234), "1.234");
        assert_eq!(de.abbreviated_int(1_000_000_000), "1,0 TXT_CURRENCY_BILLIONS");
    }

    #[test]
    fn formats_5_and_6_in_every_languages_column() {
        let by_language = [
            (
                Language::English,
                [
                    "TXT_DOLLAR1,234,567",
                    "TXT_DOLLAR-1.5 TXT_CURRENCY_BILLIONS",
                    "3.0 TXT_CURRENCY_BILLIONS",
                    "--2,147,483,648",
                    "-2.1 TXT_CURRENCY_BILLIONS",
                ],
            ),
            (
                Language::French,
                [
                    "1 234 567 TXT_DOLLAR",
                    "-1,5 TXT_CURRENCY_BILLIONS TXT_DOLLAR",
                    "3,0 TXT_CURRENCY_BILLIONS",
                    "--2 147 483 648",
                    "-2,1 TXT_CURRENCY_BILLIONS",
                ],
            ),
            (
                Language::German,
                [
                    "1.234.567 TXT_DOLLAR",
                    "-1,5 TXT_CURRENCY_BILLIONS TXT_DOLLAR",
                    "3,0 TXT_CURRENCY_BILLIONS",
                    "--2.147.483.648",
                    "-2,1 TXT_CURRENCY_BILLIONS",
                ],
            ),
            (
                Language::Spanish,
                [
                    "1 234 567 TXT_DOLLAR",
                    "-1,5 TXT_CURRENCY_BILLIONS TXT_DOLLAR",
                    "3,0 TXT_CURRENCY_BILLIONS",
                    "--2 147 483 648",
                    "-2,1 TXT_CURRENCY_BILLIONS",
                ],
            ),
            (
                Language::Italian,
                [
                    "TXT_DOLLAR 1.234.567",
                    "TXT_DOLLAR -1,5 TXT_CURRENCY_BILLIONS",
                    "3,0 TXT_CURRENCY_BILLIONS",
                    "--2.147.483.648",
                    "-2,1 TXT_CURRENCY_BILLIONS",
                ],
            ),
            (
                Language::Japanese,
                [
                    "TXT_DOLLAR 1,234,567",
                    "TXT_DOLLAR -1.5 TXT_CURRENCY_BILLIONS",
                    "3.0 TXT_CURRENCY_BILLIONS",
                    "--2,147,483,648",
                    "-2.1 TXT_CURRENCY_BILLIONS",
                ],
            ),
        ];
        for (language, expected) in by_language {
            let mut l = loc(language);
            let got = [
                l.currency32(1_234_567, true),
                l.currency(-1_500_000_000, true),
                l.abbreviated_int(3_000_000_000),
                l.int32(i32::MIN),
                l.int(i64::from(i32::MIN)),
            ];
            assert_eq!(got, expected.map(String::from), "{language:?}");
            assert_eq!(
                (l.int(i64::MIN), l.currency32(-7, false), l.int(999)),
                ("-0".into(), "-7".into(), "999".into())
            );
        }
        let en = loc(Language::English);
        assert_eq!(en.int((1 << 60) + (1 << 36) + 1), "1,152,921,472.0 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.int(i64::MAX), "9,223,371,776.0 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.int(-999_999_999), "-999,999,999");
        assert_eq!(en.int32(i32::MAX), "2.1 TXT_CURRENCY_BILLIONS");
        assert_eq!(en.speed(-10.0), "-36");
    }

    #[test]
    fn numbers_as_the_crt_writes_them() {
        let en = loc(Language::English);
        assert_eq!(en.number(0.0, 0), "0");
        assert_eq!(en.number(0.0, 2), "0.00");
        assert_eq!(en.number(0.125, 2), "0.13");
        assert_eq!(en.number(0.625, 2), "0.63");
        assert_eq!(en.number(2.5, 0), "3");
        assert_eq!(en.number(0.5, 0), "1");
        assert_eq!(en.number(1.5, 0), "2");
        assert_eq!(en.number(-2.5, 0), "-3");
        assert_eq!(en.number(f64::from(999.995f32), 2), "999.99");
        assert_eq!(en.number(999.995, 2), "1,000.00");
        assert_eq!(en.number(0.4, 0), "0");
        assert_eq!(en.number(0.1, 0), "0");
        assert_eq!(en.number(0.05, 0), "0.");
        assert_eq!(en.number(0.09, 0), "0.");
        assert_eq!(en.number(-0.001, 2), "-0.00");
        assert_eq!(en.number(-0.4, 0), "-0");
        assert_eq!(en.number(-0.0, 2), "-0.00");
        assert_eq!(en.number(-0.0, 0), "-0");
        assert_eq!(en.number(f64::NAN, 2), "nan");
        assert_eq!(en.number(f64::NEG_INFINITY, 2), "-inf");
        assert_eq!(en.number(0.005_000_000_1, 2), "0.01");
        assert_eq!(en.number(-0.005_000_000_1, 2), "-0.00");
        assert_eq!(en.number(2f64.powi(40), 0), "1,099,511,627,776");
        assert_eq!(en.number(123_456_789_012_345_678_901.0, 0), "123,456,789,012,345,680,000");
    }

    #[test]
    fn number_marks_by_setting() {
        let v = 1_234_567.891;
        let mut l = loc(Language::English);
        for (setting, two, none) in [
            (4, "1,234,567.89", "1,234,568"),
            (5, "1.234.567,89", "1.234.568"),
            (6, "1 234 567,89", "1 234 568"),
            (7, "1234567,89", "1234568"),
            (8, "1234567,89", "1234568"),
            (9, "1 234 567.89", "1 234 568"),
            (3, "1234567.89", "1234568"),
            (10, "1234567.89", "1234568"),
        ] {
            l.settings[1] = setting;
            assert_eq!((l.number(v, 2), l.number(v, 0)), (two.to_string(), none.to_string()), "setting {setting}");
        }
        assert_eq!(loc(Language::German).number(-1234.5, 1), "-1.234,5");
        assert_eq!(loc(Language::French).number(999.0, 2), "999,00");
        assert_eq!(loc(Language::Spanish).number(1000.0, 2), "1 000,00");
        assert_eq!(loc(Language::Italian).number(12.345, 1), "12,3");
        assert_eq!(loc(Language::Japanese).number(4389.83, 2), "4,389.83");
        assert_eq!(loc(Language::German).number(f64::NAN, 2), ",an");
        assert_eq!(loc(Language::German).number(f64::NAN, 3), "nan");
        assert_eq!(loc(Language::German).number(f64::INFINITY, 0), "inf");
    }

    #[test]
    fn distances_by_unit() {
        let mut l = loc(Language::English);
        for (k, t) in [
            ("TXT_METER_SHORT_LOWER_CAPS", "%1s m"),
            ("TXT_METER_LONG_LOWER_CAPS", "%1s meters"),
            ("TXT_FEET_SHORT_LOWER_CAPS", "%1s ft"),
            ("TXT_FEET_LONG_LOWER_CAPS", "%1s feet"),
        ] {
            l.add_port_string(k, t).expect("a free key");
        }
        assert_eq!(l.distance(328.115, 2), "328.11");
        assert_eq!(l.distance(328.115, 0), "328");
        assert_eq!(l.distance_with_unit(55_468.37, 2), "55,468.37 m");
        assert_eq!(l.distance_with_unit(2349.0, 0), "2,349 m");
        assert_eq!(l.distance_long(1.125, 2), "1.13 meters");
        for unit in [0x23, 0x24] {
            l.settings[6] = unit;
            assert_eq!(l.distance(1.0, 2), "3.28");
            assert_eq!(l.distance(100.0, 0), "328");
            assert_eq!(l.distance_with_unit(1000.0, 2), "3,280.84 ft");
            assert_eq!(l.distance_long(0.0, 0), "0 feet");
        }
        l.settings[6] = 0x26;
        assert_eq!(l.distance(328.115, 2), "0.00");
        assert_eq!(l.distance_with_unit(328.115, 2), "");
        assert_eq!(l.distance_long(328.115, 0), "");
    }

    #[test]
    fn a_ps3_wording_reads_with_that_set() {
        let mut l = loc(Language::English);
        l.add_port_string("TXT_AVA_T", "Press Y, %1s").unwrap();
        l.add_port_string("TXT_AVA_T_PS3", "Press Triangle, %1s").unwrap();
        l.add_port_string("TXT_AVA_U", "Press Y").unwrap();
        l.add_port_string("TXT_AVA_U_PS3", "Press Triangle").unwrap();
        l.add_port_string("TXT_AVA_PLAIN", "plain").unwrap();
        assert_eq!(l.button_icons(), ButtonIcons::Xbox360);
        assert_eq!(l.format("TXT_AVA_T", &["go"]), "Press Y, go");
        assert_eq!((l.text("TXT_AVA_PLAIN"), l.worded_reads()), ("plain".to_string(), 1));
        assert!(l.set_button_icons(ButtonIcons::PlayStation3));
        assert!(!l.set_button_icons(ButtonIcons::PlayStation3));
        assert_eq!(l.format("TXT_AVA_T", &["go"]), "Press Triangle, go");
        assert_eq!(l.find("TXT_AVA_U").as_deref(), Some("Press Triangle"));
        assert_eq!((l.text("TXT_AVA_PLAIN"), l.worded_reads()), ("plain".to_string(), 3));
        let package = |key: &str, text: &str| ssx_assets::content::m6::PackageString {
            key: key.into(),
            text: text.into(),
            source: "p".into(),
        };
        let refused = l.apply_package_strings(&[
            package("TXT_AVA_T", "Hold Y, %1s"),
            package("TXT_AVA_U", "Hold Y"),
            package("TXT_AVA_U_PS3", "Hold Triangle"),
        ]);
        assert!(refused.is_empty());
        assert_eq!(l.format("TXT_AVA_T", &["go"]), "Hold Y, go");
        assert_eq!(l.text("TXT_AVA_U"), "Hold Triangle");
        assert!(l.set_button_icons(ButtonIcons::Xbox360));
        assert_eq!((l.text("TXT_AVA_T"), l.text("TXT_AVA_U")), ("Hold Y, %1s".to_string(), "Hold Y".to_string()));
        assert_eq!(l.worded_reads(), 7);
        l.add_port_string("TXT_AVA_V", "v").unwrap();
        l.add_port_string("_PS3", "w").unwrap();
        assert!(l.set_button_icons(ButtonIcons::PlayStation3));
        assert_eq!((l.text("TXT_AVA_V"), l.text("")), ("v".to_string(), String::new()));
        assert!(l.missing.contains(""));
    }
}
