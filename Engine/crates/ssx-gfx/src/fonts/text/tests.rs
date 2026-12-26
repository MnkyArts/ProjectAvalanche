use super::*;
use crate::display::tests::{empty_lib, movie};
use crate::geom::Mat2d;
use crate::library::Character;
use ssx_formats::gfx::shape::Shape;
use ssx_formats::gfx::text::FontLayout;
use ssx_formats::gfx::types::Rect;

#[test]
fn html_subset_and_entities() {
    let ch = CharFormat {
        face: None,
        size: 240.0,
        color: [0.0, 0.0, 0.0, 1.0],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    };
    let para = ParaFormat { leading: Some(40.0), ..ParaFormat::default() };
    let src = r##"<p align="right"><font face="DIN Engschrift Std" size="20" color="#FF8000" letterSpacing="1.000000" kerning="1">it&apos;s&nbsp;00</font></p><p align="center">x<br>y</p>"##;
    let p = parse_html(src, &ch, &para, true);
    assert_eq!(p.len(), 4);
    assert!(p[3].runs.is_empty());
    assert_eq!(p[0].format.align, Align::Right);
    let r = &p[0].runs[0];
    assert_eq!(r.text, "it's\u{a0}00");
    assert_eq!(r.format.face.as_deref(), Some("DIN Engschrift Std"));
    assert_eq!((r.format.size, r.format.letter_spacing, r.format.kerning), (400.0, 20.0, true));
    assert_eq!(r.format.color, [1.0, 128.0 / 255.0, 0.0, 1.0]);
    assert_eq!((p[1].runs[0].text.as_str(), p[2].runs[0].text.as_str()), ("x", "y"));
    assert_eq!(p[2].format.align, Align::Center);
    assert_eq!(decode_entities("a &amp; &#65;&#x42; &bogus"), "a & AB &bogus");
}

#[test]
fn html_color_keeps_the_alpha() {
    let ch = CharFormat {
        face: None,
        size: 240.0,
        color: [0.0, 0.0, 0.0, 0.6],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    };
    let para = ParaFormat { leading: None, ..ParaFormat::default() };
    let p = parse_html(r##"<font color="#dbf0f8">x0</font>"##, &ch, &para, true);
    assert_eq!(p[0].runs[0].format.color, [219.0 / 255.0, 240.0 / 255.0, 248.0 / 255.0, 0.6]);
    let p = parse_html(r##"<font alpha="#4C" color="#FF0000">a</font>"##, &ch, &para, true);
    assert_eq!(p[0].runs[0].format.color, [1.0, 0.0, 0.0, 76.0 / 255.0]);
    let p = parse_html(r##"<font color="FF0000">b</font><font color="#GG0000">c</font>"##, &ch, &para, true);
    assert_eq!(p[0].runs.len(), 1);
    assert_eq!((p[0].runs[0].text.as_str(), p[0].runs[0].format.color), ("bc", ch.color));
}

#[test]
fn glyph_ink_right_edge() {
    let f = test_font();
    assert_eq!(glyph_ink_right(&f, 0), 0.0);
    assert_eq!(glyph_ink_right(&f, 1), 512.0);
    assert_eq!(glyph_ink_right(&f, 7), 0.0);
}

pub(crate) fn test_font() -> Font {
    let shape = crate::display::tests::rect_shape(0, 512, 700).shape;
    Font {
        version: 2,
        id: 50,
        flags: 0x80,
        language: 0,
        name: "Test".into(),
        glyphs: vec![Shape::default(), Shape { styles: Default::default(), records: shape.records }],
        codes: vec![u16::from(b' '), u16::from(b'A')],
        layout: Some(FontLayout {
            ascent: 800,
            descent: 200,
            leading: 0,
            advances: vec![300, 600],
            bounds: vec![Rect::default(); 2],
            kerning: Vec::new(),
        }),
        unk_trailing_layout: None,
    }
}

#[test]
fn alignment_and_word_wrap() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    let font = Arc::new(test_font());
    let mut def = lib.movie(m).clone();
    def.path = "fonts.gfx".into();
    def.chars.insert(50, Character::Font(font.clone()));
    let m = lib.insert_movie(def);
    let ch = CharFormat {
        face: None,
        size: 1024.0,
        color: [1.0; 4],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    };
    let para = |align| ParaFormat { align, leading: Some(100.0), ..ParaFormat::default() };
    let bounds = RectF::new(0.0, 0.0, 2080.0, 5000.0);
    let l = layout(&lib, m, Some(50), &plain("AA", &ch, &para(Align::Right)), bounds, false);
    assert_eq!(l.glyphs.len(), 2);
    assert_eq!(l.glyphs[0].x, 2040.0 - 1200.0);
    assert_eq!(l.glyphs[0].y, 40.0 + 800.0);
    let l = layout(&lib, m, Some(50), &plain("AA", &ch, &para(Align::Center)), bounds, false);
    assert_eq!(l.glyphs[0].x, 40.0 + (2000.0 - 1200.0) / 2.0);
    let l = layout(&lib, m, Some(50), &plain("AA AA AA", &ch, &para(Align::Left)), bounds, true);
    assert_eq!(l.lines, 3);
    assert_eq!(l.glyphs[2].x, 40.0);
    assert_eq!(l.glyphs[2].y, 40.0 + 800.0 + 200.0 + 100.0 + 800.0);
    assert_eq!(l.text_width, 1500.0);
    assert_eq!(l.text_height, 3.0 * 1000.0 + 2.0 * 100.0);
}

#[test]
fn the_discs_texts_keep_the_games_layout() {
    for t in
        ["\u{f8ff}4,500", "Zoë Łódź €™ – “quoted”…", "Γεια Привет", "ラドクリフ、五輪代表", "1\u{a0}000", "\u{2009}et"]
    {
        assert!(!super::needs_complex_layout(t), "{t:?}");
    }
    for t in ["שלום", "e\u{301}", "नमस्ते", "สวัสดี", "١٢٣"] {
        assert!(super::needs_complex_layout(t), "{t:?}");
    }
}

#[test]
fn only_outside_text_takes_the_fallback_fonts() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    let mut def = lib.movie(m).clone();
    def.path = "fonts.gfx".into();
    def.chars.insert(50, Character::Font(Arc::new(test_font())));
    let m = lib.insert_movie(def);
    let ch = CharFormat {
        face: None,
        size: 1024.0,
        color: [1.0; 4],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    };
    let para = ParaFormat { leading: None, ..ParaFormat::default() };
    let bounds = RectF::new(0.0, 0.0, 20_000.0, 5000.0);
    let l = layout(&lib, m, Some(50), &plain("A\u{416}A", &ch, &para), bounds, false);
    assert_eq!(l.glyphs.len(), 3);
    assert!(l.glyphs[1].missing && !l.glyphs[0].missing && !l.glyphs[2].missing);
    assert_eq!(l.glyphs[2].x - l.glyphs[0].x, 600.0 + 512.0);
    let l = layout(&lib, m, Some(50), &plain("A\tA", &ch, &para), bounds, false);
    assert_eq!(l.glyphs.len(), 2);
    assert_eq!(l.glyphs[1].x - l.glyphs[0].x, 2080.0);
    let l = layout(&lib, m, Some(50), &plain("A\u{5E9}A", &ch, &para), bounds, false);
    assert_eq!(l.glyphs.len(), 3);
    let at = |i: u32| l.glyphs.iter().find(|g| g.char_index == i).map(|g| g.x);
    assert!(l.glyphs.iter().any(|g| g.missing && g.char_index == 1));
    assert_eq!(at(2).zip(at(0)).map(|(b, a)| b - a), Some(600.0 + 512.0));
    let l = layout(&lib, m, Some(50), &plain(&isolate::wrap("A\u{416}A"), &ch, &para), bounds, false);
    assert!(!l.pending);
    assert_eq!(l.glyphs.len(), 3);
    assert!(l.glyphs[2].x - l.glyphs[0].x > 600.0);
}

#[test]
fn the_disc_fallbacks_map_answers_as_the_scan() {
    let font = |codes: Vec<u16>| Arc::new(Font { codes, ..test_font() });
    let fonts = vec![
        font(vec![0x41, 0x42, 0x416]),
        font(vec![0x5E9, 0x41, 0x30, 0x5E9]),
        font(vec![0xD800, 0x416, 0x4E00, 0x43]),
    ];
    let map = crate::library::first_glyphs(&fonts);
    let scan = |c: char| fonts.iter().enumerate().find_map(|(i, f)| super::glyph_index(f, c).map(|g| (i, g)));
    let found = |c: char| u16::try_from(u32::from(c)).ok().and_then(|code| map.get(&code).copied());
    for c in ['A', 'B', 'C', '0', '\u{416}', '\u{5E9}', '\u{4E00}', 'Z', '\u{FFFF}', '\u{1F600}', '\u{10000}'] {
        assert_eq!(found(c), scan(c), "{c:?}");
    }
    assert_eq!(found('\u{416}'), Some((0, 2)));
    assert_eq!(found('\u{5E9}'), scan('\u{5E9}'));
    assert_eq!(map.len(), 7);
}

#[test]
fn the_formatters_numbers() {
    use super::format::{entry_advance, half, stored_px};
    assert_eq!((round(2.5), round(-2.5), round(2.499), round(-0.4)), (3, -3, 2, 0));
    assert_eq!((half(-3), half(3)), (-1, 1));
    assert_eq!((stored_px(12.3), stored_px(12.0), stored_px(300.7)), (12.25, 12.0, 300.0));
    assert_eq!((entry_advance(-70_000), entry_advance(65_537)), (-(70_000 & 0xFFFF), 1));
    assert_eq!(missing_box(1024.0), [128.0, -640.0, 384.0, -128.0]);
}

#[test]
fn line_breaks_and_the_prohibition_table() {
    use super::breaks::{MODE_FORMATTER as F, MODE_JAPANESE as J, is_break, japanese_line_end};
    let a = u16::from(b'a');
    assert!(is_break(F, 0x20, a) && is_break(F, u16::from(b'-'), a));
    assert!(!is_break(F, a, u16::from(b'b')) && !is_break(F, 0, a) && !is_break(F, 0xA0, a));
    assert!(is_break(F, 0x3042, 0x3044));
    assert!(!is_break(F, 0x3042, 0x3001) && !is_break(F, 0x300C, 0x3042) && !is_break(F, 0x20, 0x2026));
    assert!(is_break(F, 0x20, 0x2122));
    assert!(!is_break(F, a, 0xAC00) && is_break(J, a, 0xAC00));
    assert_eq!(japanese_line_end(&[0x3042, 0x3044, 0x3002, 0x3046], 0, 2), Some(1));
    assert_eq!(japanese_line_end(&[0x3042], 0, 0), None);
}

fn test_lib(font: Font) -> (crate::library::Library, crate::library::MovieId) {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    let mut def = lib.movie(m).clone();
    def.path = "fonts.gfx".into();
    def.chars.insert(50, Character::Font(Arc::new(font)));
    let m = lib.insert_movie(def);
    (lib, m)
}

fn unit_format() -> CharFormat {
    CharFormat {
        face: None,
        size: 1024.0,
        color: [1.0; 4],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    }
}

#[test]
fn kerning_spacing_and_the_metrics_fallback() {
    let mut f = test_font();
    if let Some(l) = f.layout.as_mut() {
        l.kerning = vec![(0x41, 0x41, -100)];
    }
    let (lib, m) = test_lib(f);
    let para = ParaFormat::default();
    let bounds = RectF::new(0.0, 0.0, 20_000.0, 5000.0);
    let x1 = |ch: &CharFormat| {
        let l = layout(&lib, m, Some(50), &plain("AA", ch, &para), bounds, false);
        l.glyphs[1].x - l.glyphs[0].x
    };
    assert_eq!(x1(&unit_format()), 600.0);
    assert_eq!(x1(&CharFormat { kerning: true, ..unit_format() }), 500.0);
    assert_eq!(x1(&CharFormat { letter_spacing: 50.0, ..unit_format() }), 640.0);
    let (lib, m) = test_lib(Font { layout: None, ..test_font() });
    let l = layout(&lib, m, Some(50), &plain("AA", &unit_format(), &para), bounds, false);
    assert_eq!(l.glyphs[1].x - l.glyphs[0].x, 512.0);
    assert_eq!((l.rows[0].height, l.rows[0].baseline), (1024, 960));
    let ch = CharFormat { face: Some("no such face".into()), ..unit_format() };
    let l = layout(&lib, m, None, &plain("AB", &ch, &para), bounds, false);
    assert!(l.glyphs.len() == 2 && l.glyphs.iter().all(|g| g.missing));
    assert_eq!(l.glyphs[1].x - l.glyphs[0].x, 512.0);
}

#[test]
fn wrap_and_justify() {
    let (lib, m) = test_lib(test_font());
    let ch = unit_format();
    let para = |align| ParaFormat { align, ..ParaFormat::default() };
    let bounds = RectF::new(0.0, 0.0, 2080.0, 50_000.0);
    let l = layout(&lib, m, Some(50), &plain("AAAA", &ch, &para(Align::Left)), bounds, true);
    assert_eq!(l.glyphs.iter().map(|g| g.line).collect::<Vec<_>>(), [0, 0, 0, 1]);
    let narrow = RectF::new(0.0, 0.0, 580.0, 50_000.0);
    let l = layout(&lib, m, Some(50), &plain("A", &ch, &para(Align::Left)), narrow, true);
    assert_eq!((l.rows.len(), l.rows[0].height, l.glyphs[0].line), (2, 0, 1));
    let l = layout(&lib, m, Some(50), &plain("A A AAA", &ch, &para(Align::Justify)), bounds, true);
    assert_eq!(l.glyphs[1].x - l.glyphs[0].x, 1370.0);
    assert_eq!(l.glyphs[3].x - l.glyphs[2].x, 600.0);
}

#[test]
fn empty_text_visible_lines_and_scaling() {
    let (lib, m) = test_lib(test_font());
    let l = layout(
        &lib,
        m,
        Some(50),
        &plain("", &unit_format(), &ParaFormat::default()),
        RectF::new(0.0, 0.0, 2080.0, 5000.0),
        false,
    );
    assert_eq!((l.rows.len(), l.rows[0].height, l.text_height), (1, 1000, 0.0));
    let row = |y: i32, height: i32| Row { y, height, ..Row::default() };
    let rows = [row(0, 100), row(100, 100), row(200, 100)];
    assert_eq!(
        (last_visible_line(&rows, 170.0), last_visible_line(&rows, 180.0), last_visible_line(&rows, 280.0)),
        (0, 1, 2)
    );
    assert_eq!(last_visible_line(&[row(30, 100)], 0.0), 0);
    let mut l = layout(
        &lib,
        m,
        Some(50),
        &plain("AA", &unit_format(), &ParaFormat::default()),
        RectF::new(0.0, 0.0, 20_000.0, 5000.0),
        false,
    );
    assert_eq!(min_line_height(&l), 1000);
    scale_lines(&mut l, 0.5);
    place(&mut l);
    assert_eq!((l.rows[0].height, l.rows[0].baseline, l.rows[0].advances[0]), (500, 400, 300));
    assert_eq!(l.glyphs[1].x - l.glyphs[0].x, 300.0);
    assert_eq!(l.glyphs[0].px, 25.5625);
}

#[test]
fn the_html_readers_rules() {
    let ch = CharFormat {
        face: None,
        size: 240.0,
        color: [0.0, 0.0, 0.0, 1.0],
        letter_spacing: 0.0,
        kerning: false,
        bold: false,
        italic: false,
        underline: false,
        url: None,
        image: None,
    };
    let para = ParaFormat::default();
    let read = |s: &str, multiline: bool| parse_html(s, &ch, &para, multiline);
    let texts = |p: &[Paragraph]| -> Vec<String> {
        p.iter().map(|p| p.runs.iter().map(|r| r.text.as_str()).collect()).collect()
    };
    assert_eq!(texts(&read("a<br>b<p>c</p>", false)), ["abc"]);
    assert_eq!(texts(&read("a<br>b", true)), ["a", "b"]);
    assert_eq!(texts(&read("<p>a<p/>b</p>", true)), ["a", "b", ""]);
    assert_eq!(texts(&read("a\r\nb", true)), ["a", "", "b"]);
    assert_eq!(texts(&read("<foo>x</foo>y", true)), ["xy"]);
    let size = |s: &str| read(s, true)[0].runs[0].format.size;
    assert_eq!(size(r#"<font size="4000">a</font>"#), 65535.0);
    assert_eq!(size(r#"<font size="-3">a</font>"#), 240.0);
    assert_eq!(size(r#"<font size="12px">a</font>"#), 240.0);
    assert_eq!(read(r#"<font letterSpacing="1.25">a</font>"#, true)[0].runs[0].format.letter_spacing, 30.0);
    assert_eq!(texts(&read("<font size=20>a</font>b", true)), [""]);
    assert_eq!(texts(&read("a<!-- b", true)), ["a"]);
    let p = read(r#"<textformat leftmargin="10" leading="-2" indent="-5"><p>a</p></textformat>"#, true);
    assert_eq!((p[0].format.left_margin, p[0].format.leading, p[0].format.indent), (200.0, Some(-40.0), -100.0));
    assert_eq!(read(r#"<P ALIGN="CENTER">x</P>"#, true)[0].format.align, Align::Center);
    assert_eq!(decode_entities("&LT;&Amp;&#x41;&#66;&amp"), "<&AB&amp");
}

#[test]
fn the_html_readers_images_links_bullets_and_styles() {
    let ch = unit_format();
    let para = ParaFormat::default();
    let mut sheet = StyleSheet::default();
    assert!(sheet.parse_css(".hot { color: #FF0000; } p { text-align: center; }"));
    let opts = HtmlOptions { multiline: true, condense_white: false, sheet: Some(&sheet) };
    let src = concat!(
        r#"<p><a href="asfunction:f,1"><span class="hot">go</span></a></p><li>one</li>"#,
        r#"<img src="pic" width="10" height="5" id="i1" vspace="2">"#
    );
    let h = read_html(src, &ch, &para, &opts);
    assert!(h.links, "an <a href> was read");
    assert_eq!(h.images.len(), 1);
    let img = &h.images[0].0;
    assert_eq!((img.src.as_str(), img.id.as_str(), img.width, img.height, img.vspace), ("pic", "i1", 200, 100, 40));
    let runs: Vec<&Run> = h.paragraphs.iter().flat_map(|p| &p.runs).collect();
    let go = runs.iter().find(|r| r.text == "go").expect("the link's run");
    assert_eq!(go.format.url.as_deref(), Some("asfunction:f,1"));
    assert_eq!(&go.format.color[..3], &[1.0, 0.0, 0.0], "the class's colour");
    assert_eq!(h.paragraphs[0].format.align, Align::Center, "the p selector");
    assert!(h.paragraphs.iter().any(|p| p.format.bullet == Some(true) && p.runs.iter().any(|r| r.text == "one")));
    assert!(runs.iter().any(|r| r.format.image.is_some()), "the image's character");
    let h = read_html("<textformat tabstops=\"[100, 250]\">a\tb</textformat>", &ch, &para, &opts);
    assert_eq!(h.paragraphs[0].format.tab_stops.as_deref(), Some(&[100u32, 250][..]));
    let c = HtmlOptions { multiline: true, condense_white: true, sheet: None };
    let h = read_html("a  \n\t b", &ch, &para, &c);
    let text: String = h.paragraphs.iter().flat_map(|p| &p.runs).map(|r| r.text.as_str()).collect();
    assert_eq!(text, "a b");
}

#[test]
fn the_text_readers_bounds() {
    let ch = unit_format();
    let para = ParaFormat::default();
    let opts = HtmlOptions { multiline: true, ..HtmlOptions::default() };
    let many: String = (0..300).map(|i| format!("<img src='p{i}'>")).collect();
    assert_eq!(read_html(&many, &ch, &para, &opts).images.len(), MAX_TEXT_IMAGES);
    let stops = (0..2000).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let h = read_html(&format!("<textformat tabstops=\"[{stops}]\">x</textformat>"), &ch, &para, &opts);
    let got = h.paragraphs.iter().find_map(|p| p.format.tab_stops.clone()).expect("the stops");
    assert_eq!(got.len(), MAX_TAB_STOPS);
    let h = read_html("<textformat tabstops='[10,x,30]'>y</textformat>", &ch, &para, &opts);
    let got = h.paragraphs.iter().find_map(|p| p.format.tab_stops.clone()).expect("the stops");
    assert_eq!(&got[..], &[10, 0, 0], "a bad character ends the reading: the stops not read are 0");
    for junk in ["<", "<a", "<a href=", "<img src", "<p class='", "&#x", "&#", "<li><li></li>", "</p></p></font>"] {
        let _ = read_html(junk, &ch, &para, &opts);
    }
    let mut s = StyleSheet::default();
    assert!(!s.parse_css(&"a".repeat(MAX_CSS_UNITS + 1)), "too long: refused");
    assert!(s.is_empty());
    let styles: String = (0..600).map(|i| format!(".c{i}{{color:#000000}}")).collect();
    s.parse_css(&styles);
    assert_eq!(s.len(), MAX_STYLES);
    s.clear();
    s.parse_css(&format!(".{}{{color:#000000}}", "n".repeat(MAX_NAME_BYTES + 1)));
    assert!(s.is_empty(), "a name past the bound is skipped");
    for junk in ["{".repeat(5000), "}".repeat(5000), "a{b:".repeat(2000), ".{;:}".into(), "\u{0}{}".into()] {
        s.parse_css(&junk);
    }
    assert_eq!(css_units(&[0xFF, 0xFE, b'a', 0]), vec![u16::from(b'a')], "UTF-16 by its mark");
    assert_eq!(css_units(&[0xEF, 0xBB, 0xBF, b'b']), vec![u16::from(b'b')], "UTF-8 past its mark");
}

#[test]
fn underline_runs_and_their_stroke() {
    let mut lib = empty_lib();
    let m = movie(&mut lib, vec![vec![]]);
    let mut def = lib.movie(m).clone();
    def.path = "fonts.gfx".into();
    def.chars.insert(50, Character::Font(Arc::new(test_font())));
    let m = lib.insert_movie(def);
    let under = CharFormat { underline: true, ..unit_format() };
    let red = CharFormat { color: [1.0, 0.0, 0.0, 1.0], ..under.clone() };
    let para = ParaFormat { leading: Some(100.0), ..ParaFormat::default() };
    let paras = vec![Paragraph {
        format: para.clone(),
        runs: vec![
            Run { text: "AA ".into(), format: under.clone() },
            Run { text: "A".into(), format: red },
            Run { text: "A".into(), format: unit_format() },
            Run { text: "A".into(), format: under.clone() },
        ],
        end: under,
    }];
    let bounds = RectF::new(0.0, 0.0, 20_000.0, 5000.0);
    let l = layout(&lib, m, Some(50), &paras, bounds, false);
    let u = l.underlines(l.lines, l.text_rect);
    let got: Vec<(f32, f32, i32, f32)> = u.iter().map(|u| (u.x, u.y, u.len, u.color[1])).collect();
    assert_eq!(got, [(40.0, 940.0, 1200, 1.0), (1540.0, 940.0, 600, 0.0), (2740.0, 940.0, 600, 1.0)]);
    let device = Mat2d { a: 0.05, d: 0.05, tx: 0.5, ty: 0.5, ..Mat2d::IDENTITY };
    let mesh = u[0].mesh(&device).expect("a stroke");
    let screen: Vec<(f32, f32)> = mesh.vertices.iter().map(|v| device.mul(&mesh.matrix).apply(v[0], v[1])).collect();
    for (got, want) in screen.iter().zip([(2.5, 48.0), (2.5, 47.0), (62.5, 48.0), (62.5, 47.0)]) {
        assert!((got.0 - want.0).abs() < 2e-3 && (got.1 - want.1).abs() < 2e-3, "{got:?} {want:?}");
    }
    assert!(mesh.vertices.iter().all(|v| v[0].abs() <= 32765.0 && v[1].abs() <= 32765.0), "{:?}", mesh.vertices);

    assert_eq!(Underline { len: 0, ..u[0] }.mesh(&device), None, "no length: nothing");
    let flat = Mat2d { d: 0.0, ..device };
    let _ = u[0].mesh(&flat);
}
