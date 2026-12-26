use super::{HudEnv, HudProvider, UiValue, UiValues, id};
use crate::avm1::Ctx;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lent(Vec<(u16, Option<UiValue>, UiValue)>);

impl Lent {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn set(&mut self, values: &mut UiValues, id: u16, v: UiValue) {
        match self.0.iter_mut().find(|e| e.0 == id) {
            Some(e) => e.2 = v.clone(),
            None => self.0.push((id, values.get(id).cloned(), v.clone())),
        }
        values.set(id, v);
    }

    pub fn held<'a>(&'a self, values: &'a UiValues) -> impl Iterator<Item = (u16, Option<&'a UiValue>)> + 'a {
        self.0.iter().filter(move |(id, _, lent)| values.get(*id) == Some(lent)).map(|(id, old, _)| (*id, old.as_ref()))
    }

    pub fn give_back(&mut self, values: &mut UiValues) -> usize {
        let mut n = 0;
        for (id, old, lent) in std::mem::take(&mut self.0) {
            if values.get(id) != Some(&lent) {
                continue;
            }
            let old = old.unwrap_or(match lent {
                UiValue::Bool(_) => UiValue::Bool(false),
                UiValue::Int(_) => UiValue::Int(0),
                UiValue::Float(_) => UiValue::Float(0.0),
                UiValue::Str(_) => UiValue::Str(String::new()),
                UiValue::List(_) => UiValue::List(Vec::new()),
                other => other,
            });
            values.set(id, old);
            n += 1;
        }
        n
    }
}

impl HudProvider {
    // PORT(choice): while the HUD layout screen is up the parts that show only now and then (the finish message, the
    // cutscene prompt, the grab's name and the trick combo, a hint, the gear meters, the race leaderboard) hold an
    // example of what they show, so each has something to place; the values they lent are given back when it closes
    // where nothing wrote them since. The console's HUD has no layout screen.
    pub fn examples(
        &mut self,
        cx: &mut Ctx,
        env: &mut HudEnv,
        records: Option<&crate::game::fe::hint::Records>,
        on: bool,
    ) {
        self.finish.example(cx, env, on);
        self.nis_prompt.example(cx, env, on);
        self.trick_example(env, on);
        self.hint.example(cx, env, records, on);
        self.meters.example(cx, env, on);
        self.dynlb.example(cx, env, on);
    }

    pub fn lent_values<'a>(&'a self, values: &'a UiValues) -> impl Iterator<Item = (u16, Option<&'a UiValue>)> + 'a {
        self.trick_lent.held(values).chain(self.meters.example_lent().held(values))
    }

    fn trick_example(&mut self, env: &mut HudEnv, on: bool) {
        if !on {
            self.trick_frames = 0;
            if !self.trick_lent.is_empty() {
                self.trick_lent.give_back(env.values);
                if !std::mem::take(&mut self.trick_list).is_empty() {
                    self.trick.example_ended();
                }
            }
            return;
        }
        if self.trick_lent.is_empty() && self.trick_frames == 0 && self.trick.is_bound() {
            let v = &*env.values;
            let grab = !(v.bool(id::TRICK_INDICATOR_ACTIVE) && !v.str(id::TRICK_GRAB_NAME).trim().is_empty());
            let combo = !(v.bool(id::COMBO_INDICATOR_ACTIVE)
                && v.int(id::COMBO_LEVEL) > 0
                && !v.list(id::COMBO_TRICK_LIST).is_empty());
            self.trick_frames = 1;
            if !grab && !combo {
                return;
            }
            let (name, list) = longest_tricks(env.loc);
            let (lent, v) = (&mut self.trick_lent, &mut *env.values);
            lent.set(v, id::TRICK_INDICATOR_ACTIVE, UiValue::Bool(true));
            if grab {
                lent.set(v, id::TRICK_GRAB_NAME, UiValue::Str(name));
                lent.set(v, id::TRICK_TIER, UiValue::Int(1));
                lent.set(v, id::TRICK_IS_DUPLICATE, UiValue::Bool(false));
            }
            if combo {
                lent.set(v, id::COMBO_INDICATOR_ACTIVE, UiValue::Bool(true));
                lent.set(v, id::COMBO_LEVEL, UiValue::Int(list.len() as i32));
                lent.set(v, id::COMBO_TOTAL_POINTS, UiValue::Float(3_000.0));
                self.trick_list = list;
            }
        }
        if !self.trick_list.is_empty() && self.trick_frames <= 4 {
            self.trick_frames += 1;
            let list = UiValue::List(self.trick_list.clone());
            self.trick_lent.set(env.values, id::COMBO_TRICK_LIST, list);
        }
    }
}

// PORT(choice): the layout screen's trick examples are the longest the HUD can be told: the grab line the longest grab
// name with every part a trick can add (a 1,980 spin, switch, tweaked, two flips), the combo the most rows it shows (6)
// of the next longest, in their short form. The console's HUD has no layout screen.
fn longest_tricks(loc: &mut crate::game::loc::Localization) -> (String, Vec<String>) {
    use crate::game::tricks::{TrickRecordView, trick_name, trick_type_name};
    const COMBO_ROWS: usize = 6;
    let mut grabs: Vec<(usize, u32, bool, bool)> = (2..=13)
        .flat_map(|t| [(t, false, false), (t, true, false), (t, true, true)])
        .map(|(t, a, sa)| (trick_type_name(loc, t, a, sa, "").chars().count(), t, a, sa))
        .collect();
    grabs.sort_by_key(|g| std::cmp::Reverse(g.0));
    let fwd = loc.text("TXT_SSX_TRICK_FLIP_FWD").chars().count();
    let bwd = loc.text("TXT_SSX_TRICK_FLIP_BWD").chars().count();
    let view = |k: usize, &(_, trick, awesome, super_awesome): &(usize, u32, bool, bool)| TrickRecordView {
        trick,
        awesome,
        super_awesome,
        goofy: true,
        tweaked: true,
        spin_fs: if k.is_multiple_of(2) { 1_980.0 } else { 0.0 },
        spin_bs: if k.is_multiple_of(2) { 0.0 } else { 1_980.0 },
        flips_fwd: if fwd >= bwd { 2 } else { 0 },
        flips_bwd: if fwd >= bwd { 0 } else { 2 },
        ..Default::default()
    };
    let grab = grabs.first().map(|g| trick_name(loc, &view(0, g), "", false)).unwrap_or_default();
    let mut list = Vec::new();
    for (k, g) in grabs.iter().enumerate() {
        let name = trick_name(loc, &view(k, g), "", true);
        if !list.contains(&name) {
            list.push(name);
        }
        if list.len() == COMBO_ROWS {
            break;
        }
    }
    list.reverse();
    (grab, list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lent_value_comes_back_unless_written_since() {
        let mut v = UiValues::default();
        v.set_int(id::COMBO_LEVEL, 2);
        let mut lent = Lent::default();
        lent.set(&mut v, id::COMBO_LEVEL, UiValue::Int(6));
        lent.set(&mut v, id::TRICK_GRAB_NAME, UiValue::Str("Indy".into()));
        lent.set(&mut v, id::TRICK_IS_DUPLICATE, UiValue::Bool(true));
        v.set_str(id::TRICK_GRAB_NAME, "Mute");
        let held: Vec<_> = lent.held(&v).map(|(i, old)| (i, old.cloned())).collect();
        assert_eq!(held, [(id::COMBO_LEVEL, Some(UiValue::Int(2))), (id::TRICK_IS_DUPLICATE, None)]);
        assert_eq!(lent.give_back(&mut v), 2);
        assert_eq!(v.int(id::COMBO_LEVEL), 2);
        assert_eq!(v.str(id::TRICK_GRAB_NAME), "Mute");
        assert!(!v.bool(id::TRICK_IS_DUPLICATE));
        assert!(lent.is_empty());
    }

    #[test]
    fn the_combo_example_ends_with_the_combo_shown_again() {
        let mut values = UiValues::default();
        let mut loc = crate::game::loc::Localization::empty(crate::game::loc::Language::English);
        let (mut sounds, mut nav_events) = (Vec::new(), Vec::new());
        let mut env = HudEnv {
            values: &mut values,
            loc: &mut loc,
            event_type: 0,
            sounds: &mut sounds,
            nav_events: &mut nav_events,
            gear: [false; 15],
            icons: Default::default(),
            posts: &mut crate::game::hud::NoHandlers,
        };
        let mut hud = HudProvider::default();
        hud.trick_lent.set(env.values, id::COMBO_INDICATOR_ACTIVE, UiValue::Bool(true));
        hud.trick_lent.set(env.values, id::COMBO_LEVEL, UiValue::Int(6));
        hud.trick_list = vec!["Indy".into()];
        assert!(!hud.trick.list_update_waits());
        hud.trick_example(&mut env, false);
        assert!(hud.trick.list_update_waits(), "the combo is drawn again from the values");
        assert_eq!(env.values.int(id::COMBO_LEVEL), 0);
        assert!(!env.values.bool(id::COMBO_INDICATOR_ACTIVE));
        assert!(hud.trick_lent.is_empty() && hud.trick_list.is_empty());
    }
}
