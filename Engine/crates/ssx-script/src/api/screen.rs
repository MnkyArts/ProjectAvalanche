use mlua::Lua;

use super::{ApiError, Args, Ctx, Need, Param, Ret, Sides, Spec, Ty};
use crate::host::game::screen::{
    MAX_COORD, MAX_EVENT, MAX_MESSAGE, MAX_MOVIE, MAX_NAME, MAX_PATH, MAX_REASON, anchor_value,
};
use crate::value::{NetValue, ValueLimits};

const fn spec(name: &'static str, params: &'static [Param], returns: &'static [Ty], call: super::Imp) -> Spec {
    Spec { name, sides: Sides::Client, api: 2, params, rest: None, returns, needs: Need::None, call }
}

const fn p(name: &'static str, ty: Ty) -> Param {
    Param { name, ty }
}

const MOVIE: Ty = Ty::Str { max: MAX_MOVIE };
const PATH: Ty = Ty::Str { max: MAX_PATH };
const ID: Ty = Ty::Int { min: 1, max: 1 << 53 };
const REASON: Ty = Ty::Opt(&Ty::Str { max: MAX_REASON });
const COORD: Ty = Ty::Number { min: -MAX_COORD, max: MAX_COORD };
const EVENT: Ty = Ty::Str { max: MAX_EVENT };

pub const RECORDS: &[(&str, &[(&str, Ty)])] = &[
    ("ScreenRect", &[("x", COORD), ("y", COORD), ("width", COORD), ("height", COORD)]),
    (
        "ScreenAnchor",
        &[
            ("stage", Ty::Record("ScreenRect")),
            ("window", Ty::Opt(&Ty::Record("ScreenRect"))),
            ("visible", Ty::Bool),
            ("alpha", Ty::Number { min: 0.0, max: 1.0 }),
            ("kind", Ty::Enum(&["clip", "list", "grid", "text", "shape", "bitmap"])),
            ("transition", Ty::Enum(&["entering", "shown", "leaving"])),
            ("item", Ty::Opt(&Ty::Int { min: i32::MIN as i64, max: i32::MAX as i64 })),
            ("cell", Ty::Opt(&Ty::Record("ScreenRect"))),
        ],
    ),
    ("ScreenOpenOptions", &[("back", Ty::Opt(&EVENT)), ("message", Ty::Opt(&Ty::Str { max: MAX_MESSAGE }))]),
    ("ScreenPlaceOptions", &[("input", Ty::Opt(&Ty::Bool))]),
];

pub static SPECS: &[Spec] = &[
    spec(
        "screen.anchor",
        &[p("movie", MOVIE), p("path", PATH)],
        &[Ty::Opt(&Ty::Record("ScreenAnchor")), REASON],
        anchor,
    ),
    spec("screen.forget", &[p("movie", MOVIE), p("path", PATH)], &[Ty::Bool], forget),
    spec(
        "screen.place",
        &[
            p("movie", MOVIE),
            p("path", PATH),
            p("draw", Ty::Function),
            p("options", Ty::Opt(&Ty::Record("ScreenPlaceOptions"))),
        ],
        &[Ty::Opt(&ID), REASON],
        place,
    ),
    spec("screen.unplace", &[p("id", ID)], &[Ty::Bool], unplace),
    Spec {
        rest: Some(Ty::Value),
        ..spec("screen.call", &[p("movie", MOVIE), p("name", Ty::Str { max: MAX_NAME })], &[Ty::Opt(&ID), REASON], call)
    },
    spec(
        "screen.open",
        &[p("event", EVENT), p("options", Ty::Opt(&Ty::Record("ScreenOpenOptions")))],
        &[Ty::Opt(&ID), REASON],
        open,
    ),
    spec(
        "screen.setLook",
        &[p("screen", Ty::Enum(ssx_core::screen_look::SCREENS)), p("values", Ty::Value)],
        &[Ty::Bool, REASON],
        set_look,
    ),
];

fn refused(why: &str) -> Vec<Ret> {
    vec![Ret::Nil, Ret::Str(crate::env::cap(why, MAX_REASON))]
}

fn key(a: &Args) -> Result<(String, String), ApiError> {
    let movie = a.str(0).ok_or("no movie")?;
    let path = a.str(1).ok_or("no path")?;
    if !movie.parse::<ssx_content::ContentId>().is_ok_and(|id| id.kind() == ssx_content::Kind::Ui) {
        return Err(format!("{movie} is no ui content id (ns:ui/path)").into());
    }
    ssx_content::ui::anchor::parse_path(path).map_err(|why| format!("the anchor path: {why}"))?;
    Ok((movie.to_string(), path.to_string()))
}

fn anchor(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let k = key(&a)?;
    let host = ctx.host()?;
    let mut w = host.lock();
    let s = &mut w.game.screen_ui;
    if let Err(why) = s.count_read(&ctx.package) {
        return Ok(refused(&why));
    }
    Ok(match s.watch(&ctx.package, k) {
        Err(why) => refused(&why),
        Ok(None) => refused("not read yet: its state comes with onClientAnchorChange"),
        Ok(Some(Ok(v))) => vec![Ret::Value(anchor_value(v)), Ret::Nil],
        Ok(Some(Err(why))) => refused(why),
    })
}

fn forget(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let k = key(&a)?;
    Ok(vec![Ret::Bool(ctx.host()?.lock().game.screen_ui.forget(&ctx.package, &k))])
}

fn place(ctx: &Ctx, lua: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let k = key(&a)?;
    let f = a.func(2).ok_or("no draw function")?;
    let input = matches!(a.field(3, "input"), Some(super::Arg::Bool(true)));
    let cb = super::meta::callback(lua, f)?;
    let host = ctx.host()?;
    let mut w = host.lock();
    Ok(match w.game.screen_ui.place(&ctx.package, k, cb, input) {
        Ok(id) => vec![Ret::Num(id as f64), Ret::Nil],
        Err(why) => refused(&why),
    })
}

fn unplace(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let id = a.int(0).ok_or("no id")?;
    let id = u64::try_from(id).map_err(|_| "no placement id")?;
    Ok(vec![Ret::Bool(ctx.host()?.lock().game.screen_ui.unplace(&ctx.package, id))])
}

// PORT(choice): `screen.call`'s values are copied as a remote event's are (64 KiB in all, strings of 64 KiB, tables
// nested 16 deep: `ValueLimits::REMOTE`, equal to the movie side's cap on one call,
// `ssx_ui::avm1::bridge::caps::CALL_BYTES`), without elements (a movie has nothing to take one into); the console had
// no packages and no Luau.
const CALL_LIMITS: ValueLimits = ValueLimits { elements: false, ..ValueLimits::REMOTE };

fn call(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let movie = a.str(0).ok_or("no movie")?.to_string();
    let name = a.str(1).ok_or("no name")?.to_string();
    if name.is_empty() {
        return Ok(refused("an empty name"));
    }
    let mut values = Vec::with_capacity(a.rest.len());
    let mut bytes = 0;
    for v in &a.rest {
        let v = super::copy(v, &CALL_LIMITS)?;
        bytes += v.encoded_len();
        values.push(v);
    }
    if bytes > CALL_LIMITS.max_bytes {
        return Ok(refused(&format!("{bytes} bytes of values (at most {})", CALL_LIMITS.max_bytes)));
    }
    let host = ctx.host()?;
    let mut w = host.lock();
    let g = &mut w.game;
    let movies = g.frame.screen_ui.movies.clone();
    Ok(match g.screen_ui.call(&mut g.orders.screen_ui, &movies, &ctx.package, &movie, &name, values) {
        Ok(id) => vec![Ret::Num(id as f64), Ret::Nil],
        Err(why) => refused(&why),
    })
}

fn own_or_disc(name: &str, package: &str) -> bool {
    ssx_content::ui::flow::is_name(name) && ssx_content::ui::flow::owner(name).is_none_or(|o| o == package)
}

fn open(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    let event = a.str(0).ok_or("no event")?;
    if !own_or_disc(event, &ctx.package) {
        return Ok(refused(&format!("{event} is no nav event of the disc's or the package's")));
    }
    let text = |name| match a.field(1, name) {
        Some(super::Arg::Str(s)) => Some(s.as_str()),
        _ => None,
    };
    let (back, message) = (text("back"), text("message"));
    if let Some(b) = back
        && !(own_or_disc(b, &ctx.package) && ssx_content::ui::flow::owner(b).is_some())
    {
        return Ok(refused(&format!("the back event {b} is not one of the package's own")));
    }
    let host = ctx.host()?;
    let mut w = host.lock();
    if w.game.frame.shell.session {
        return Ok(refused("a network session runs"));
    }
    let g = &mut w.game;
    Ok(match g.screen_ui.open(&mut g.orders.screen_ui, &ctx.package, event, back, message) {
        Ok(id) => vec![Ret::Num(id as f64), Ret::Nil],
        Err(why) => refused(&why),
    })
}

// PORT(choice): a look is numbers, colours ({ red, green, blue }, 0 to 1) and tables of texts by name, at most 128, checked
// whole: a value the screen hasn't, or out of its range, refuses the look and changes nothing.
fn set_look(ctx: &Ctx, _: &Lua, a: Args) -> Result<Vec<Ret>, ApiError> {
    use ssx_core::screen_look::{self, Value};
    let screen = a.str(0).ok_or("no screen")?.to_string();
    let no = |why: &str| Ok(vec![Ret::Bool(false), Ret::Str(crate::env::cap(why, MAX_REASON))]);
    let values = super::copy(&a.value(1), &CALL_LIMITS)?;
    let NetValue::Table(t) = values else { return no("the look is not a table") };
    if t.len() > 128 {
        return no("more than 128 values");
    }
    let number = |v: &NetValue| if let NetValue::Number(n) = v { Some(*n as f32) } else { None };
    let mut look = Vec::with_capacity(t.len());
    for (k, v) in &t {
        let NetValue::String(k) = k else { return no("a look's values go by name") };
        let k = String::from_utf8_lossy(k).into_owned();
        let v = match v {
            NetValue::Number(n) => Value::Number(*n as f32),
            NetValue::Table(c) if c.len() == 3 => {
                let part = |i: usize| {
                    c.iter()
                        .find(|(k, _)| matches!(k, NetValue::Number(n) if *n == i as f64))
                        .and_then(|(_, v)| number(v))
                };
                let (Some(r), Some(g), Some(b)) = (part(1), part(2), part(3)) else {
                    return no(&format!("{k}: a colour is {{ red, green, blue }}"));
                };
                Value::Colour([r, g, b])
            }
            NetValue::Table(c) => {
                let text = |v: &NetValue| match v {
                    NetValue::String(s) => Some(String::from_utf8_lossy(s).into_owned()),
                    _ => None,
                };
                let names = c.iter().map(|(k, v)| Some((text(k)?, text(v)?))).collect::<Option<_>>();
                let Some(names) = names else { return no(&format!("{k}: neither a colour nor texts by name")) };
                Value::Names(names)
            }
            _ => return no(&format!("{k}: not a number, a colour or texts by name")),
        };
        look.push((k, v));
    }
    match screen_look::set(&ctx.package, &screen, &look) {
        Ok(_) => Ok(vec![Ret::Bool(true), Ret::Nil]),
        Err(why) => no(&why),
    }
}
