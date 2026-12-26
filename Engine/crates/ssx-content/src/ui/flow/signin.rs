use super::files::ViewModel;
use super::nav::{Act, Chart};

// PORT(choice): no package's flow opens the disc's EA sign-in screens or its Online Pass screen (their 10 events, the 6
// states that load their 8 view models): the port does not build them, by the user's decision of 2026-12-23, and the
// browser's sign-in to RiderNet's account server is the only one. The console had no packages; its `GoToScreen`
// (0x825A15E8) raised these events with the screens 0x13…0x1C.
pub const EVENTS: [&str; 10] = [
    "go_to_ssx_login",
    "go_to_ssx_privacypolicy_tos_menu",
    "go_to_ssx_privacypolicy_view_legal_document",
    "go_to_ssx_create_account",
    "go_to_info_sharing_option",
    "go_to_ssx_login_error",
    "go_to_ssx_login_info",
    "complete_ssx_login",
    "go_to_getonlinepass",
    "complete_getonlinepass",
];

pub const STATES: [&str; 6] = [
    "SSXBootLogin",
    "SSXReconnectLogin",
    "BootOnlinePass",
    "LoginOnlinePass",
    "WelcomHubOnlinePass",
    "MenuHubOnlinePass",
];

pub const VIEW_MODELS: [&str; 8] = [
    "loginbanner",
    "logininfo",
    "createaccount",
    "infosharingoption",
    "privacypolicytosmenu",
    "viewlegaldocument",
    "loginerror",
    "onlinepass",
];

fn screen_of(c: &Chart, s: usize) -> Option<usize> {
    c.ancestors(s).into_iter().find(|&a| STATES.contains(&c.states[a].name.as_str()))
}

fn opens(a: &Act) -> Option<String> {
    let first = a.args.first()?;
    let hit = match a.name.as_str() {
        "loadView" | "unloadView" => VIEW_MODELS.contains(&first.as_str()),
        "invoke" => EVENTS.contains(&first.as_str()),
        _ => false,
    };
    hit.then(|| format!("{} {first}", a.name))
}

fn by_default(c: &Chart, s: usize) -> Vec<usize> {
    let st = &c.states[s];
    if st.parallel || st.children.is_empty() {
        return st.children.clone();
    }
    if st.initial.is_empty() {
        return vec![st.children[0]];
    }
    st.initial.iter().filter_map(|t| c.by_name.get(t).copied()).collect()
}

const NOT_BUILT: &str = "the disc's EA sign-in and Online Pass screens are not built in the port";

pub fn chart(c: &Chart) -> Result<(), String> {
    if let Some(top) = c.states.first().and_then(|_| screen_of(c, 0)) {
        return Err(format!("the chart starts in {}: {NOT_BUILT}", c.states[top].name));
    }
    for (i, s) in c.states.iter().enumerate() {
        let what = format!("the state {}", s.name);
        if screen_of(c, i).is_none() {
            let acts = s.on_enter.iter().chain(&s.on_exit).chain(s.transitions.iter().flat_map(|t| t.actions.iter()));
            if let Some(o) = acts.filter_map(opens).next() {
                return Err(format!("{what}: {o}: {NOT_BUILT}"));
            }
            if let Some(&k) = by_default(c, i).iter().find(|&&k| screen_of(c, k).is_some()) {
                return Err(format!("{what} enters {} by default: {NOT_BUILT}", c.states[k].name));
            }
        }
        for t in &s.transitions {
            for target in &t.targets {
                let Some(top) = c.by_name.get(target).and_then(|&k| screen_of(c, k)) else { continue };
                if !c.within(i, top) && !EVENTS.contains(&t.event.as_str()) {
                    let screen = &c.states[top].name;
                    return Err(format!("{what}'s transition {} enters {screen}: {NOT_BUILT}", t.event));
                }
            }
        }
    }
    Ok(())
}

pub fn view_model(name: &str, vm: &ViewModel) -> Result<(), String> {
    if VIEW_MODELS.contains(&vm.view.as_str()) && vm.view != name {
        return Err(format!(
            "its view {} is one of the disc's EA sign-in screens, which the port does not build",
            vm.view
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
