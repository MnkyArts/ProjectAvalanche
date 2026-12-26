use std::collections::BTreeMap;
use std::sync::Arc;

use ssx_script::host::game::reads::{HIDDEN_FIELDS, HUD_OBJECTS, HudView, MAX_ENTRIES, MAX_TEXT, Tier, tier};
use ssx_script::value::NetValue;
use ssx_ui::game::GameUi;
use ssx_ui::game::plain::Plain;
use ssx_ui::game::values::{UiValue, UiValues};

#[derive(Default)]
pub(super) struct HudRead {
    view: Option<Arc<HudView>>,
    seen: Option<(u64, u64)>,
}

impl HudRead {
    pub(super) fn view(&self) -> Option<Arc<HudView>> {
        self.view.clone()
    }

    pub(super) fn observe(&mut self, ui: &GameUi) {
        let seen = (ui.values.writes(), ui.published.serial());
        if self.seen == Some(seen) && self.view.is_some() {
            return;
        }
        // PORT(choice): while the HUD layout screen shows its examples (a six-trick combo of 3,000 points, gear
        // meters), a script reads the slots they lent as they were before: the examples are no ride's values, and the
        // running trick (`onClientTrickUpdate`) comes from this view. The console had no layout screen and no scripts.
        let lent: Vec<_> = ui.hud.lent_values(&ui.values).collect();
        self.view = Some(Arc::new(view_of(&ui.values, &lent, ui.published.objects())));
        self.seen = Some(seen);
    }
}

pub(super) fn view_of<'a>(
    values: &UiValues,
    lent: &[(u16, Option<&UiValue>)],
    objects: impl Iterator<Item = (&'static str, &'a Plain)>,
) -> HudView {
    let registry = values.registry();
    let values = values
        .slots()
        .filter_map(|(id, v)| match lent.iter().find(|l| l.0 == id) {
            Some(&(_, before)) => before.map(|b| (id, b)),
            None => Some((id, v)),
        })
        .filter(|&(id, _)| values.name_of(id).is_some_and(|n| tier(n) != Tier::Never))
        .map(|(id, v)| (id, net(&v.plain())))
        .collect();
    let objects: BTreeMap<_, _> = objects.filter(|(n, _)| HUD_OBJECTS.contains(n)).map(|(n, p)| (n, net(p))).collect();
    HudView { names: registry.names(), values, objects }
}

pub(super) fn net(p: &Plain) -> NetValue {
    match p {
        Plain::Bool(b) => NetValue::Bool(*b),
        Plain::Num(n) => NetValue::Number(if n.is_finite() { *n } else { 0.0 }),
        Plain::Str(s) => NetValue::String(cut(s).as_bytes().to_vec()),
        Plain::List(items) => NetValue::Table(
            items
                .iter()
                .take(MAX_ENTRIES)
                .enumerate()
                .map(|(i, v)| (NetValue::Number((i + 1) as f64), net(v)))
                .collect(),
        ),
        Plain::Record(fields) => NetValue::Table(
            fields
                .iter()
                .filter(|(k, _)| !HIDDEN_FIELDS.contains(k))
                .take(MAX_ENTRIES)
                .map(|(k, v)| (NetValue::String(k.as_bytes().to_vec()), net(v)))
                .collect(),
        ),
    }
}

fn cut(s: &str) -> &str {
    if s.len() <= MAX_TEXT {
        return s;
    }
    let end = (0..=MAX_TEXT).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
    &s[..end]
}
