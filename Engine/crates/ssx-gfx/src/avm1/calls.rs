use super::Ctx;
use super::value::Value;

pub const ARG_BYTES: usize = 1024;

const NAV_EVENTS: [(&str, i32); 7] = {
    use super::runtime::nav::*;
    [
        ("kNavSysInit", SYS_INIT),
        ("kNavChangeView", CHANGE_VIEW),
        ("kNavPostOnEnterView", POST_ON_ENTER_VIEW),
        ("kNavPostOnExitView", POST_ON_EXIT_VIEW),
        ("kNavLoadView", LOAD_VIEW),
        ("kNavUnloadView", UNLOAD_VIEW),
        ("kNavViewReady", VIEW_READY),
    ]
};

pub fn framework_movie(path: &str) -> bool {
    matches!(path, "bootstrapper.gfx" | "application.gfx" | "classloader.gfx" | "ux/classloader.gfx")
}

fn framework_event_named(names: &std::collections::BTreeSet<String>, e: f64) -> bool {
    NAV_EVENTS.iter().any(|&(name, value)| f64::from(value) == e && names.contains(name))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Arg {
    Str,
    StrOrNone,
    Num,
    NumOrNone,
    Any,
}

fn contract(object: &str, method: &str) -> Option<&'static [Arg]> {
    use Arg::*;
    Some(match (object, method) {
        ("LocalDataStore", "Subscribe" | "Unsubscribe" | "BindData" | "UnbindData") => &[Str, Str],
        ("Dispatcher", "DispatchEvent" | "DispatchQueryEvent") => &[NumOrNone, StrOrNone],
        ("Dispatcher", "DataAction") => &[Str, Str, Any],
        ("Dispatcher", "Action") => &[Str, Any],
        ("Dispatcher", "RegisterNavActionHandler" | "UnRegisterNavActionHandler") => &[StrOrNone],
        ("InputProvider", "Subscribe" | "Unsubscribe") => &[Str],
        ("ResourceHandler", "AcquireResource") => &[Str, Num, Str],
        _ => return None,
    })
}

fn kind(v: &Value) -> &'static str {
    match v {
        Value::Undefined => "undefined",
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Object(_) => "an object",
    }
}

pub(crate) fn check(cx: &mut Ctx, object: &str, method: &str, a: &[Value]) -> Result<(), String> {
    let Some(args) = contract(object, method) else { return Err("not a call of the game's".into()) };
    for (i, want) in args.iter().enumerate() {
        let v = a.get(i).unwrap_or(&Value::Undefined);
        let ok = match (want, v) {
            (Arg::Str | Arg::StrOrNone, Value::String(s)) => s.len() <= ARG_BYTES,
            (Arg::StrOrNone, Value::Undefined | Value::Null) => true,
            (Arg::Num | Arg::NumOrNone, Value::Number(n)) => n.is_finite(),
            (Arg::NumOrNone, Value::Undefined | Value::Null) => true,
            (Arg::Any, Value::String(s)) => s.len() <= ARG_BYTES,
            (Arg::Any, Value::Number(n)) => n.is_finite(),
            (Arg::Any, _) => true,
            _ => false,
        };
        if !ok {
            let what = match v {
                Value::String(s) if s.len() > ARG_BYTES => {
                    format!("a string of {} bytes (at most {ARG_BYTES})", s.len())
                }
                Value::Number(n) if !n.is_finite() => "a number that is not finite".to_string(),
                other => kind(other).to_string(),
            };
            return Err(format!("argument {} is {what}", i + 1));
        }
    }
    let Some(m) = cx.vm.sandbox.charged else { return Ok(()) };
    let Some(origin) = cx.lib.origin(m).cloned() else { return Ok(()) };
    let read_only = matches!(object, "LocalDataStore" | "InputProvider" | "ResourceHandler");
    if read_only {
        return Ok(());
    }
    let s = |i: usize| match a.get(i) {
        Some(Value::String(s)) => s.to_string(),
        _ => String::new(),
    };
    if method == "DispatchEvent"
        && matches!(a.first(), Some(Value::Number(n)) if *n == f64::from(super::runtime::nav::CHANGE_VIEW))
        && ssx_content::ui::flow::owner(&s(1)).is_some_and(|o| {
            let theirs = o == origin.source || o == origin.id.namespace();
            theirs && o != ssx_content::BASE_NAMESPACE && o != ssx_content::PORT_NAMESPACE
        })
    {
        return Ok(());
    }
    let own = |n: &str| {
        ssx_content::ui::flow::owner(n).is_some_and(|o| {
            (o == origin.source || o == origin.id.namespace())
                && o != ssx_content::BASE_NAMESPACE
                && o != ssx_content::PORT_NAMESPACE
        })
    };
    if (method == "Action" && own(&s(0))) || (method == "DataAction" && own(&s(0)) && own(&s(1))) {
        return Ok(());
    }
    let names = if origin.id.namespace() == ssx_content::BASE_NAMESPACE {
        cx.lib.files().content().and_then(|c| c.disc_movie_strings(&origin.id))
    } else {
        None
    };
    let Some(names) = names else {
        return Err(format!(
            "{} ({}) may not call {object}.{method}: an added movie (or a port view's replacement) makes the read-only \
             calls only",
            origin.id, origin.source
        ));
    };
    let named = |n: &str| names.contains(n);
    let framework = framework_movie(&cx.lib.movie(m).path);
    let ok = match method {
        "DataAction" | "Action" => true,
        "DispatchEvent" | "DispatchQueryEvent" => {
            let e = match a.first() {
                Some(Value::Number(n)) => *n,
                _ => f64::NAN,
            };
            let lifecycle = [super::runtime::nav::POST_ON_ENTER_VIEW, super::runtime::nav::POST_ON_EXIT_VIEW]
                .iter()
                .any(|&k| f64::from(k) == e);
            lifecycle || (framework && framework_event_named(&names, e)) || named(&s(1))
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "{} ({}) may not call {object}.{method} with {:?}: its disc {} code names no such {}",
            origin.id,
            origin.source,
            super::cut(&s(1), 64),
            if framework { "movie's" } else { "screen's" },
            if framework { "framework event or nav event" } else { "nav event" },
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::super::runtime::nav;
    use super::{NAV_EVENTS, framework_event_named, framework_movie};

    fn names(of: &[&str]) -> BTreeSet<String> {
        of.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_framework_replacement_sends_the_events_its_disc_movie_names() {
        let application = names(&["ux", "navigation", "Navigation", "kNavViewReady", ".mFrameworkEventHandler"]);
        assert!(framework_event_named(&application, f64::from(nav::VIEW_READY)));
        for e in [nav::SYS_INIT, nav::CHANGE_VIEW, nav::LOAD_VIEW, nav::UNLOAD_VIEW, 0x2000_0002, 0x2000_0004] {
            assert!(!framework_event_named(&application, f64::from(e)), "{e:#x}");
        }
        assert!(!framework_event_named(&application, f64::NAN));
        let bootstrapper = names(&["Bootstrapper", "LoadSwf", "OnAllSwfsLoaded"]);
        assert!(NAV_EVENTS.iter().all(|&(_, e)| !framework_event_named(&bootstrapper, f64::from(e))));
        let ux = names(&NAV_EVENTS.map(|(n, _)| n));
        assert!(NAV_EVENTS.iter().all(|&(_, e)| framework_event_named(&ux, f64::from(e))));
        assert!(!framework_event_named(&ux, f64::from(0x2000_0002)), "not one of the framework's constants");
        assert!(
            ["bootstrapper.gfx", "application.gfx", "classloader.gfx", "ux/classloader.gfx"].map(framework_movie)
                == [true; 4]
        );
        assert!(!framework_movie("views/hud.gfx") && !framework_movie("ux/application.gfx"));
    }
}
