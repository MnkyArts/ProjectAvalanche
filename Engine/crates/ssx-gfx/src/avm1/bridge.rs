use std::collections::BTreeMap;

use super::builtins::{Builder, R, arg};
use super::object::{Kind, ObjId, Property, flags};
use super::value::Value;
use super::{Ctx, Fault};
use crate::library::MovieId;

pub mod caps {
    // PORT(choice): one call carries at most 64 values, 64 KiB of strings and numbers (a remote event's size,
    // `ssx_script::value::ValueLimits::REMOTE`), strings of 64 KiB, tables nested 16 deep (`NetValue`'s caps), 4 096
    // table entries; a movie's calls carry at most 1 MiB a frame (a local event's size, `ValueLimits::LOCAL`); 4 096
    // calls wait for the game at most; a movie registers 256 callbacks, names of 128 bytes. The calls a frame are the
    // sandbox's own count (`sandbox::caps::CALLS_PER_FRAME`, shared with the four bridge objects). The console's
    // handler had no caps: the game installed none and no disc movie calls it.
    pub const ARGS: usize = 64;
    pub const CALL_BYTES: usize = 64 << 10;
    pub const STRING_BYTES: usize = 64 << 10;
    pub const DEPTH: usize = 16;
    pub const ENTRIES: usize = 4096;
    pub const FRAME_BYTES: u64 = 1 << 20;
    pub const QUEUED: usize = 4096;
    pub const CALLBACKS: usize = 256;
    pub const NAME_BYTES: usize = 128;
    // PORT(choice): at most 64 refusals wait for the game's log between two takes (the game takes them each frame);
    // past that a refusal is only counted (`Bridge::refused`) and noted in the diagnostics; the console had no bridge
    // to refuse anything.
    pub const NOTED: usize = 64;
}

#[derive(Clone, Debug, PartialEq)]
pub enum BridgeValue {
    Nil,
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<BridgeValue>),
    Map(Vec<(String, BridgeValue)>),
}

impl BridgeValue {
    pub fn size(&self) -> usize {
        match self {
            BridgeValue::Nil | BridgeValue::Bool(_) => 1,
            BridgeValue::Number(_) => 9,
            BridgeValue::String(s) => 5 + s.len(),
            BridgeValue::List(l) => 5 + l.iter().map(|v| 9 + v.size()).sum::<usize>(),
            BridgeValue::Map(m) => 5 + m.iter().map(|(k, v)| 5 + k.len() + v.size()).sum::<usize>(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MovieCall {
    pub movie: MovieId,
    pub name: String,
    pub args: Vec<BridgeValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub movie: Option<MovieId>,
    pub what: String,
}

#[derive(Default)]
pub struct Bridge {
    pub enabled: bool,
    callbacks: BTreeMap<(MovieId, String), (Value, Value)>,
    calls: Vec<MovieCall>,
    pub refused: u64,
    refusals: Vec<Refusal>,
    pub queued: u64,
}

impl Bridge {
    pub fn roots(&self) -> impl Iterator<Item = ObjId> + '_ {
        self.callbacks.values().flat_map(|(t, f)| [t.as_object(), f.as_object()]).flatten()
    }

    pub fn forget(&mut self, gone: impl Fn(MovieId) -> bool) -> usize {
        let before = self.callbacks.len();
        self.callbacks.retain(|(m, _), _| !gone(*m));
        before - self.callbacks.len()
    }

    pub fn names(&self, movie: MovieId) -> Vec<&str> {
        self.callbacks.keys().filter(|(m, _)| *m == movie).map(|(_, n)| n.as_str()).collect()
    }

    pub fn take_calls(&mut self) -> Vec<MovieCall> {
        std::mem::take(&mut self.calls)
    }

    pub fn take_refusals(&mut self) -> Vec<Refusal> {
        std::mem::take(&mut self.refusals)
    }
}

enum Crossing {
    Refused(String),
    Fault(Fault),
}

impl From<Fault> for Crossing {
    fn from(f: Fault) -> Self {
        Crossing::Fault(f)
    }
}

fn refuse(cx: &mut Ctx, what: &str, why: &str) {
    cx.vm.bridge.refused += 1;
    let detail = format!("{what}: {why}");
    cx.vm.diag.note("bridge refused", &detail);
    if cx.vm.bridge.refusals.len() < caps::NOTED {
        let what = ssx_core::text::escape(super::cut(&detail, super::sandbox::caps::DETAIL_BYTES)).into_owned();
        let movie = cx.vm.sandbox.charged;
        cx.vm.bridge.refusals.push(Refusal { movie, what });
    }
}

fn calling_movie(cx: &mut Ctx, what: &str) -> Option<MovieId> {
    let m = cx.vm.sandbox.charged;
    if m.is_none() {
        refuse(cx, what, "a disc movie's code never reaches a package");
    }
    m
}

fn name_of(cx: &mut Ctx, v: &Value) -> Result<Result<String, String>, Fault> {
    let s = cx.to_string(v)?;
    Ok(match s.len() {
        0 => Err("an empty name".to_string()),
        n if n > caps::NAME_BYTES => Err(format!("a name of {n} bytes (at most {})", caps::NAME_BYTES)),
        _ => Ok(s.to_string()),
    })
}

// PORT(choice): `call` returns undefined; the package's Luau answers through a function the movie registered with
// `addCallback`, which `screen.call` invokes a frame later. Scaleform's handler (vt+4, called from 0x827BBAA8)
// answers inside the call, its result left at root+0xC +0x30; the port's scripts run on a thread of their own a frame
// behind the game, so no answer can exist inside the movie's call.
fn ei_call(cx: &mut Ctx, _: Value, a: &[Value]) -> R {
    let Some(movie) = calling_movie(cx, "ExternalInterface.call") else { return Ok(Value::Undefined) };
    if !cx.vm.bridge.enabled {
        cx.vm.diag.note("ExternalInterface", "ExternalInterface.call - handler is not installed.");
        return Ok(Value::Undefined);
    }
    if let Some((m, why)) = cx.vm.sandbox.native_call() {
        cx.vm.sandbox.stop(m, why);
        return Err(Fault::Stopped(m));
    }
    let name = match name_of(cx, &arg(a, 0))? {
        Ok(n) => n,
        Err(why) => {
            refuse(cx, "ExternalInterface.call", &why);
            return Ok(Value::Undefined);
        }
    };
    let values = a.get(1..).unwrap_or_default();
    if values.len() > caps::ARGS {
        refuse(cx, &name, &format!("{} values (at most {})", values.len(), caps::ARGS));
        return Ok(Value::Undefined);
    }
    let mut walk = Walk::default();
    let mut args = Vec::with_capacity(values.len());
    for v in values {
        match from_avm1(cx, v, 0, &mut walk) {
            Ok(b) => args.push(b),
            Err(Crossing::Fault(f)) => return Err(f),
            Err(Crossing::Refused(why)) => {
                refuse(cx, &name, &why);
                return Ok(Value::Undefined);
            }
        }
    }
    cx.walked(walk.entries / 4 + walk.bytes / 64)?;
    enqueue(cx, movie, name, args);
    Ok(Value::Undefined)
}

fn enqueue(cx: &mut Ctx, movie: MovieId, name: String, args: Vec<BridgeValue>) {
    let bytes = args.iter().map(BridgeValue::size).sum::<usize>();
    let charge = cx.vm.sandbox.frame.entry(movie).or_default();
    if bytes > caps::CALL_BYTES {
        refuse(cx, &name, &format!("{bytes} bytes of values (at most {})", caps::CALL_BYTES));
        return;
    }
    if charge.bridge_bytes.saturating_add(bytes as u64) > caps::FRAME_BYTES {
        refuse(cx, &name, &format!("more than {} bytes of calls in one frame", caps::FRAME_BYTES));
        return;
    }
    charge.bridge_bytes += bytes as u64;
    if cx.vm.bridge.calls.len() >= caps::QUEUED {
        refuse(cx, &name, &format!("{} calls wait for the game already", caps::QUEUED));
        return;
    }
    cx.vm.bridge.calls.push(MovieCall { movie, name, args });
    cx.vm.bridge.queued += 1;
}

pub fn view_call(cx: &mut Ctx, movie: MovieId, name: &str, args: Vec<BridgeValue>) {
    if !cx.vm.bridge.enabled {
        cx.vm.diag.note("ExternalInterface", "ExternalInterface.call - handler is not installed.");
        return;
    }
    if cx.lib.origin(movie).is_none() {
        refuse(cx, name, "a view of the port's never reaches a package");
        return;
    }
    if name.is_empty() || name.len() > caps::NAME_BYTES {
        refuse(cx, name, &format!("a name of {} bytes (1 … {})", name.len(), caps::NAME_BYTES));
        return;
    }
    if let Some((m, why)) = cx.vm.sandbox.native_call() {
        cx.vm.sandbox.stop(m, why);
        return;
    }
    enqueue(cx, movie, name.to_string(), args);
}

fn ei_add_callback(cx: &mut Ctx, _: Value, a: &[Value]) -> R {
    if a.len() < 3 {
        return Ok(Value::Undefined);
    }
    let Some(movie) = calling_movie(cx, "ExternalInterface.addCallback") else { return Ok(Value::Bool(false)) };
    let name = match name_of(cx, &a[0])? {
        Ok(n) => n,
        Err(why) => {
            refuse(cx, "ExternalInterface.addCallback", &why);
            return Ok(Value::Bool(false));
        }
    };
    if !cx.is_function(&a[2]) {
        refuse(cx, &name, "addCallback's method is not a function");
        return Ok(Value::Bool(false));
    }
    let key = (movie, name);
    let b = &mut cx.vm.bridge;
    if !b.callbacks.contains_key(&key) && b.callbacks.keys().filter(|(m, _)| *m == movie).count() >= caps::CALLBACKS {
        let why = format!("more than {} callbacks of one movie", caps::CALLBACKS);
        refuse(cx, &key.1, &why);
        return Ok(Value::Bool(false));
    }
    b.callbacks.insert(key, (a[1].clone(), a[2].clone()));
    Ok(Value::Bool(true))
}

fn ei_available(cx: &mut Ctx, _: Value, _: &[Value]) -> R {
    Ok(Value::Bool(cx.vm.bridge.enabled && cx.vm.sandbox.charged.is_some()))
}

pub(crate) fn install(b: &mut Builder, flash: ObjId) {
    let external = b.obj();
    b.value(flash, "external", Value::Object(external));
    let o = b.obj();
    b.methods(o, &[("call", ei_call), ("addCallback", ei_add_callback)]);
    let getter = b.native(ei_available);
    if let Some(obj) = b.heap.get_mut(o) {
        let accessor = Some(Box::new((Value::Object(getter), Value::Null)));
        let p = Property { value: Value::Undefined, flags: flags::DONT_ENUM | flags::DONT_DELETE, accessor };
        obj.props.insert("available".into(), p);
    }
    b.value(external, "ExternalInterface", Value::Object(o));
}

#[derive(Default)]
struct Walk {
    entries: usize,
    bytes: usize,
}

impl Walk {
    fn entry(&mut self) -> Result<(), Crossing> {
        self.entries += 1;
        if self.entries > caps::ENTRIES {
            return Err(Crossing::Refused(format!("more than {} table entries", caps::ENTRIES)));
        }
        Ok(())
    }

    fn string(&mut self, s: &str) -> Result<(), Crossing> {
        if s.len() > caps::STRING_BYTES {
            return Err(Crossing::Refused(format!("a string of {} bytes (at most {})", s.len(), caps::STRING_BYTES)));
        }
        self.bytes += s.len();
        Ok(())
    }
}

fn from_avm1(cx: &mut Ctx, v: &Value, depth: usize, w: &mut Walk) -> Result<BridgeValue, Crossing> {
    let o = match v {
        Value::Undefined | Value::Null => return Ok(BridgeValue::Nil),
        Value::Bool(b) => return Ok(BridgeValue::Bool(*b)),
        Value::Number(n) => return Ok(BridgeValue::Number(*n)),
        Value::String(s) => {
            w.string(s)?;
            return Ok(BridgeValue::String(s.to_string()));
        }
        Value::Object(o) => *o,
    };
    if depth >= caps::DEPTH {
        return Err(Crossing::Refused(format!("tables nested deeper than {}", caps::DEPTH)));
    }
    enum Shape {
        List(Vec<Value>),
        Map(Vec<(String, Value)>),
        Boxed(Value),
    }
    let shape = {
        let Some(obj) = cx.vm.heap.get(o) else { return Ok(BridgeValue::Nil) };
        match &obj.kind {
            Kind::Array(items) if items.len() > caps::ENTRIES => {
                return Err(Crossing::Refused(format!("an array of {} elements", items.len())));
            }
            Kind::Array(items) => Shape::List(items.clone()),
            Kind::Boxed(p) => Shape::Boxed(p.clone()),
            Kind::Plain => {
                let own = obj.props.iter().filter(|(_, p)| p.flags & flags::DONT_ENUM == 0 && p.accessor.is_none());
                let mut members = Vec::new();
                for (k, p) in own {
                    if members.len() >= caps::ENTRIES {
                        return Err(Crossing::Refused(format!("more than {} table entries", caps::ENTRIES)));
                    }
                    members.push((k.to_string(), p.value.clone()));
                }
                Shape::Map(members)
            }
            Kind::Function(_) => return Err(Crossing::Refused("a function cannot cross".into())),
            Kind::Display(_) => return Err(Crossing::Refused("a movie clip or text field cannot cross".into())),
            _ => return Err(Crossing::Refused("a native object cannot cross".into())),
        }
    };
    Ok(match shape {
        Shape::Boxed(p) => from_avm1(cx, &p, depth, w)?,
        Shape::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in &items {
                w.entry()?;
                out.push(from_avm1(cx, item, depth + 1, w)?);
            }
            BridgeValue::List(out)
        }
        Shape::Map(members) => {
            let mut out = Vec::with_capacity(members.len());
            for (k, item) in &members {
                w.entry()?;
                w.string(k)?;
                if cx.is_function(item) {
                    return Err(Crossing::Refused(format!("the member {k} is a function, which cannot cross")));
                }
                out.push((k.clone(), from_avm1(cx, item, depth + 1, w)?));
            }
            BridgeValue::Map(out)
        }
    })
}

impl BridgeValue {
    pub fn check(&self) -> Result<(), String> {
        fn walk(v: &BridgeValue, depth: usize, entries: &mut usize) -> Result<(), String> {
            let long = |s: &str| (s.len() > caps::STRING_BYTES).then(|| format!("a string of {} bytes", s.len()));
            let deep = || (depth >= caps::DEPTH).then(|| format!("tables nested deeper than {}", caps::DEPTH));
            let mut count = |n: usize| {
                *entries += n;
                (*entries > caps::ENTRIES).then(|| format!("more than {} table entries", caps::ENTRIES))
            };
            match v {
                BridgeValue::String(s) => long(s).map_or(Ok(()), Err),
                BridgeValue::List(l) => {
                    if let Some(e) = deep().or_else(|| count(l.len())) {
                        return Err(e);
                    }
                    l.iter().try_for_each(|x| walk(x, depth + 1, entries))
                }
                BridgeValue::Map(m) => {
                    if let Some(e) = deep().or_else(|| count(m.len())) {
                        return Err(e);
                    }
                    m.iter().try_for_each(|(k, x)| long(k).map_or_else(|| walk(x, depth + 1, entries), Err))
                }
                _ => Ok(()),
            }
        }
        walk(self, 0, &mut 0)
    }
}

pub fn copy_in(cx: &mut Ctx, v: &Value) -> Result<BridgeValue, String> {
    let mut walk = Walk::default();
    match from_avm1(cx, v, 0, &mut walk) {
        Ok(_) if walk.bytes > caps::CALL_BYTES => {
            Err(format!("{} bytes of strings (at most {})", walk.bytes, caps::CALL_BYTES))
        }
        Ok(b) => Ok(b),
        Err(Crossing::Refused(why)) => Err(why),
        Err(Crossing::Fault(f)) => Err(format!("the movie's heap: {f:?}")),
    }
}

pub fn copy_out(cx: &mut Ctx, v: &BridgeValue) -> Result<Value, String> {
    to_avm1(cx, v).map_err(|f| format!("the movie's heap: {f:?}"))
}

fn to_avm1(cx: &mut Ctx, v: &BridgeValue) -> Result<Value, Fault> {
    Ok(match v {
        BridgeValue::Nil => Value::Undefined,
        BridgeValue::Bool(b) => Value::Bool(*b),
        BridgeValue::Number(n) => Value::Number(*n),
        BridgeValue::String(s) => {
            cx.made_string(s.len())?;
            Value::str(s)
        }
        BridgeValue::List(l) => {
            let mut items = Vec::with_capacity(l.len());
            for x in l {
                items.push(to_avm1(cx, x)?);
            }
            cx.grew_array(items.len(), items.len())?;
            Value::Object(cx.new_array(items))
        }
        BridgeValue::Map(m) => {
            let o = cx.new_object();
            for (k, x) in m {
                let x = to_avm1(cx, x)?;
                cx.define(o, k, x, 0);
            }
            Value::Object(o)
        }
    })
}

impl super::Vm {
    pub fn movie_invoke(
        &mut self,
        lib: &mut crate::library::Library,
        player: &mut crate::display::Player,
        movie: MovieId,
        name: &str,
        args: &[BridgeValue],
        host: Option<&mut dyn super::NativeHost>,
    ) -> Result<BridgeValue, String> {
        if let Some(why) = self.sandbox.stopped.get(&movie) {
            return Err(format!("the movie was stopped ({why})"));
        }
        if lib.origin(movie).is_none() {
            return Err("not a package's movie".into());
        }
        if player.owned_by(movie) == 0 {
            self.bridge.forget(|m| m == movie);
            return Err("the movie is not on the screen".into());
        }
        let Some((this, func)) = self.bridge.callbacks.get(&(movie, name.to_string())).cloned() else {
            return Err(format!("the movie has no callback {name} (ExternalInterface.addCallback)"));
        };
        if args.len() > caps::ARGS {
            return Err(format!("{} values (at most {})", args.len(), caps::ARGS));
        }
        args.iter().try_for_each(BridgeValue::check)?;
        let bytes = args.iter().map(BridgeValue::size).sum::<usize>();
        if bytes > caps::CALL_BYTES {
            return Err(format!("{bytes} bytes of values (at most {})", caps::CALL_BYTES));
        }
        let mut cx = self.hosted_ctx(lib, player, host.map(|h| h as &mut dyn super::NativeHost));
        if cx.vm.hosted == 0 {
            cx.vm.budget = super::ACTION_BUDGET;
        }
        let outer = cx.vm.sandbox.charged.replace(movie);
        cx.vm.heap.making = Some(movie);
        let making = cx.player.making_for.replace(movie);
        let height = cx.vm.stack.len();
        let r = invoke_in(&mut cx, &this, &func, args);
        cx.vm.stack.truncate(height);
        cx.player.making_for = making;
        cx.vm.sandbox.charged = outer;
        cx.vm.heap.making = outer;
        r.map_err(|e| match e {
            Crossing::Refused(why) => format!("its result: {why}"),
            Crossing::Fault(Fault::Stopped(m)) => {
                format!("the movie was stopped ({})", cx.vm.sandbox.stopped.get(&m).cloned().unwrap_or_default())
            }
            Crossing::Fault(Fault::Throw(v)) => {
                let s = cx.to_string(&v).map(|s| s.to_string()).unwrap_or_default();
                format!("an exception: {}", super::cut(&s, 256))
            }
            Crossing::Fault(Fault::Abort(why)) => format!("aborted: {why}"),
        })
    }

    pub fn take_movie_calls(&mut self) -> Vec<MovieCall> {
        self.bridge.take_calls()
    }
}

fn invoke_in(cx: &mut Ctx, this: &Value, func: &Value, args: &[BridgeValue]) -> Result<BridgeValue, Crossing> {
    let mut values = Vec::with_capacity(args.len());
    for a in args {
        values.push(to_avm1(cx, a)?);
    }
    let r = cx.call(func, this.clone(), &values, Value::Undefined)?;
    let mut walk = Walk::default();
    let out = from_avm1(cx, &r, 0, &mut walk)?;
    cx.walked(walk.entries / 4 + walk.bytes / 64)?;
    if out.size() > caps::CALL_BYTES {
        return Err(Crossing::Refused(format!("{} bytes (at most {})", out.size(), caps::CALL_BYTES)));
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
