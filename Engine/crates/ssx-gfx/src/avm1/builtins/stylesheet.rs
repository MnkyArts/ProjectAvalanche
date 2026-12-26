use std::sync::Arc;

use super::{Builder, R};
use crate::avm1::object::{Kind, ObjId, flags};
use crate::avm1::runtime::LoadTarget;
use crate::avm1::value::{Str, Value};
use crate::avm1::{Ctx, Fault};
use crate::text::{StyleSheet, StyleValue, Transformed, css_name};

pub(crate) fn install(b: &mut Builder, textfield: ObjId) -> ObjId {
    let proto = b.obj();
    b.class(textfield, "StyleSheet", ctor, proto);
    b.methods(
        proto,
        &[
            ("parseCSS", parse_css),
            ("setStyle", set_style),
            ("getStyle", get_style),
            ("getStyleNames", get_style_names),
            ("clear", clear),
            ("transform", transform),
            ("load", load),
        ],
    );
    proto
}

fn ctor(cx: &mut Ctx, this: Value, _: &[Value]) -> R {
    if let Some(o) = this.as_object().and_then(|o| cx.vm.heap.get_mut(o)) {
        o.kind = Kind::StyleSheet(Arc::new(StyleSheet::default()));
    }
    Ok(this)
}

fn sheet_of(cx: &Ctx, this: &Value) -> Option<ObjId> {
    let o = this.as_object()?;
    matches!(cx.vm.heap.get(o)?.kind, Kind::StyleSheet(_)).then_some(o)
}

pub(crate) fn with_sheet<T>(cx: &mut Ctx, o: ObjId, f: impl FnOnce(&mut StyleSheet) -> T) -> Option<T> {
    match &mut cx.vm.heap.get_mut(o)?.kind {
        Kind::StyleSheet(s) => Some(f(Arc::make_mut(s))),
        _ => None,
    }
}

pub(crate) fn sheet_table(cx: &Ctx, o: ObjId) -> Option<Arc<StyleSheet>> {
    match &cx.vm.heap.get(o)?.kind {
        Kind::StyleSheet(s) => Some(s.clone()),
        _ => None,
    }
}

fn parse_css(cx: &mut Ctx, this: Value, a: &[Value]) -> R {
    let Some(o) = sheet_of(cx, &this) else { return Ok(Value::Undefined) };
    if a.is_empty() {
        return Ok(Value::Bool(false));
    }
    let css = cx.to_string(&a[0])?;
    Ok(Value::Bool(with_sheet(cx, o, |s| s.parse_css(&css)).unwrap_or(false)))
}

fn set_style(cx: &mut Ctx, this: Value, a: &[Value]) -> R {
    let Some(o) = sheet_of(cx, &this) else { return Ok(Value::Undefined) };
    if a.is_empty() {
        return Ok(Value::Undefined);
    }
    let name = cx.to_string(&a[0])?.to_string();
    if a.len() < 2 || matches!(a[1], Value::Null) {
        if !name.is_empty() {
            with_sheet(cx, o, |s| s.remove_named(&name));
        }
        return Ok(Value::Undefined);
    }
    let Value::Object(style) = &a[1] else { return Ok(Value::Undefined) };
    let names: Vec<Str> = match cx.vm.heap.get(*style) {
        Some(obj) => {
            obj.props.iter().filter(|(_, p)| p.flags & flags::DONT_ENUM == 0).map(|(k, _)| k.clone()).collect()
        }
        None => return Ok(Value::Undefined),
    };
    let mut css = format!("{name}{{");
    for n in names {
        let v = cx.get_member(&a[1], &n)?;
        let v = cx.to_string(&v)?;
        css.push_str(css_name(&n));
        css.push(':');
        css.push_str(&v);
        css.push(';');
        if css.len() > crate::text::MAX_CSS_UNITS * 4 {
            break;
        }
    }
    css.push('}');
    with_sheet(cx, o, |s| s.parse_css(&css));
    Ok(Value::Undefined)
}

fn get_style(cx: &mut Ctx, this: Value, a: &[Value]) -> R {
    let Some(o) = sheet_of(cx, &this) else { return Ok(Value::Undefined) };
    if a.is_empty() {
        return Ok(Value::Null);
    }
    let name = cx.to_string(&a[0])?.to_string();
    let Some(members) = sheet_table(cx, o).and_then(|s| s.get_named(&name).map(|st| st.members())) else {
        return Ok(Value::Null);
    };
    let out = Value::Object(cx.new_object());
    for (k, v) in members {
        let v = match v {
            StyleValue::Str(s) => Value::str(&s),
            StyleValue::Num(n) => Value::Number(n),
        };
        cx.set_member(&out, k, v)?;
    }
    Ok(out)
}

fn get_style_names(cx: &mut Ctx, this: Value, _: &[Value]) -> R {
    let Some(o) = sheet_of(cx, &this) else { return Ok(Value::Undefined) };
    let names = sheet_table(cx, o).map(|s| s.names()).unwrap_or_default();
    let items = names.iter().map(|n| Value::str(n)).collect();
    Ok(Value::Object(cx.new_array(items)))
}

fn clear(cx: &mut Ctx, this: Value, _: &[Value]) -> R {
    if let Some(o) = sheet_of(cx, &this) {
        with_sheet(cx, o, StyleSheet::clear);
    }
    Ok(Value::Undefined)
}

fn transform(cx: &mut Ctx, this: Value, a: &[Value]) -> R {
    if sheet_of(cx, &this).is_none() || a.is_empty() {
        return Ok(Value::Undefined);
    }
    let Value::Object(style) = &a[0] else { return Ok(Value::Undefined) };
    let names: Vec<Str> = match cx.vm.heap.get(*style) {
        Some(obj) => {
            obj.props.iter().filter(|(_, p)| p.flags & flags::DONT_ENUM == 0).map(|(k, _)| k.clone()).collect()
        }
        None => return Ok(Value::Undefined),
    };
    let mut t = Transformed::default();
    for n in names {
        let v = cx.get_member(&a[0], &n)?;
        let v = cx.to_string(&v)?;
        t.member(&n, &v);
    }
    let fmt = Value::Object(cx.new_object_with(cx.vm.protos.textformat, Kind::Plain));
    super::movieclip::text_format_ctor(cx, fmt.clone(), &[])?;
    let align = |a: crate::text::Align| match a {
        crate::text::Align::Left => "left",
        crate::text::Align::Right => "right",
        crate::text::Align::Center => "center",
        crate::text::Align::Justify => "justify",
    };
    let fields: [(&str, Option<Value>); 12] = [
        ("color", t.color.map(|c| Value::Number(f64::from(c)))),
        ("font", t.font.as_deref().map(Value::str)),
        ("size", t.size.map(|s| Value::Number(f64::from(f32::from(s) * 0.05)))),
        ("italic", t.italic.map(Value::Bool)),
        ("bold", t.bold.map(Value::Bool)),
        ("kerning", t.kerning.map(Value::Bool)),
        ("letterSpacing", t.letter_spacing.map(|v| Value::Number(f64::from(f32::from(v) * 0.05)))),
        ("leftMargin", t.left_margin.map(|v| Value::Number(f64::from(v)))),
        ("rightMargin", t.right_margin.map(|v| Value::Number(f64::from(v)))),
        ("indent", t.indent.map(|v| Value::Number(f64::from(v)))),
        ("align", t.align.map(|a| Value::str(align(a)))),
        ("underline", t.underline.map(Value::Bool)),
    ];
    for (k, v) in fields {
        if let Some(v) = v {
            cx.set_member(&fmt, k, v)?;
        }
    }
    Ok(fmt)
}

fn load(cx: &mut Ctx, this: Value, a: &[Value]) -> R {
    let Some(o) = sheet_of(cx, &this) else { return Ok(Value::Undefined) };
    if a.is_empty() {
        return Ok(Value::Bool(false));
    }
    let url = cx.to_string(&a[0])?.to_string();
    cx.queue_load(url, LoadTarget::StyleSheet(o), None)?;
    Ok(Value::Bool(true))
}

impl Ctx<'_> {
    pub(crate) fn serve_css(
        &mut self,
        sheet: ObjId,
        url: &str,
        by: Option<crate::library::MovieId>,
    ) -> Result<(), Fault> {
        let ok = match self.lib.css_file(by, url) {
            Ok(bytes) => {
                let units = crate::text::css_units(&bytes);
                with_sheet(self, sheet, |s| s.parse_css_units(&units)).unwrap_or(false)
            }
            Err(why) => {
                self.vm.diag.note("load failed", &why);
                false
            }
        };
        let obj = Value::Object(sheet);
        let f = self.get_member(&obj, "onLoad")?;
        if self.is_function(&f) {
            self.call_top(&f, obj, &[Value::Bool(ok)]);
        }
        Ok(())
    }
}
