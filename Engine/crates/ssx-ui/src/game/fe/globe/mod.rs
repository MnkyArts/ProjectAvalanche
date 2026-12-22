pub mod audio;
pub mod clouds;
pub mod levels;
pub mod look;
pub mod markers;
pub mod nodes;
pub mod panel;
pub mod scene;

mod data;
mod drop_panels;
mod scene_link;
mod select;

pub use data::*;
pub use drop_panels::*;
pub use scene_link::*;
pub use select::*;

#[cfg(test)]
pub(crate) use select::tests::event as event_record;

use ssx_assets::career::DropType;
use ssx_assets::career::profile::DropState;
use ssx_assets::career::profile::globe_memory::GlobeLevel;
use ssx_formats::attrib::fnv1;

use super::{FeEnv, FrontEnd, Launch, MovieRequest, screens};
use crate::avm1::Ctx;
use crate::avm1::value::Value;
use crate::game::loc::Localization;
use crate::game::values::UiValues;

pub const TUTORIAL_DROPS: [u32; 2] = [0xC145_699A, 0xB0F3_51A2];
pub const FINAL_DROP: u32 = 0x28F6_34F8;

const DEADLY_DESCENTS: [(u32, &str, &str); 10] = [
    (0x12A3_5AB4, "assets/campaign/image_dd_trees.dds", "TXT_TREES"),
    (0xA0B1_D1B1, "assets/campaign/image_dd_gravity.dds", "TXT_GRAVITY"),
    (0xE0B6_D39E, "assets/campaign/image_dd_ice.dds", "TXT_ICE"),
    (0x8FD3_21EB, "assets/campaign/image_dd_snow.dds", "TXT_AVALANCHE"),
    (0x45D2_75B0, "assets/campaign/image_dd_cold.dds", "TXT_COLD"),
    (0x954D_536D, "assets/campaign/image_dd_thinair.dds", "TXT_THIN_AIR"),
    (0x4A72_8F3A, "assets/campaign/image_dd_rock.dds", "TXT_ROCK"),
    (0x615D_9397, "assets/campaign/image_dd_darkness.dds", "TXT_DARKNESS"),
    (0x65E4_C947, "assets/campaign/image_dd_whiteout.dds", "TXT_WHITEOUT"),
    (0x28F6_34F8, "assets/campaign/image_dd_final.dds", "TXT_SHOWDOWN"),
];

#[derive(Clone, Debug, Default)]
pub struct Globe {
    pub range: u32,
    pub peak: u32,
    pub drop: u32,
    pub input: bool,
    pub provider_node: u32,
    pub provider_is_drop: bool,
    pub provider_selectable: bool,
    pub advance_free: bool,
}

fn world_tour(fe: &FrontEnd) -> bool {
    matches!(fe.screen, 0x42..=0x44)
}

fn mode_events(fe: &FrontEnd) -> Vec<u32> {
    if world_tour(fe) {
        (1..=ssx_assets::career::world_tour::CHAPTERS)
            .flat_map(ssx_assets::career::world_tour::chapter_drops)
            .map(|n| fnv1(n.as_bytes()))
            .collect()
    } else {
        fe.career.events.iter().filter(|e| e.drop_type == DropType::Explore).map(|e| e.key).collect()
    }
}

pub fn default_focus(fe: &mut FrontEnd) {
    let range = child_focus(fe, 0, 0);
    focus_range(fe, range);
}

fn open_drops(fe: &FrontEnd, level: u32, node: u32) -> Vec<u32> {
    let mode = fe.game_mode;
    let mut drops: Vec<(u32, u32, u32, i64)> = fe
        .career
        .events
        .iter()
        .filter(|e| e.drop_type != DropType::None)
        .map(|e| {
            let (peak, range) = fe.career.peak_and_range(e);
            (e.key, peak, range, drop_type_value(e.drop_type))
        })
        .collect();
    drops.sort_unstable();
    drops
        .into_iter()
        .filter(|&(_, peak, range, _)| match level {
            0 => true,
            1 => range == node,
            _ => peak == node,
        })
        .filter(|&(d, _, _, t)| (mode == 4 || t == mode) && (fe.profile.drop_state(d) != DropState::Locked || t == 3))
        // (a port mod: the test peak's events of the kind not shown (Y) are left out)
        .filter(|&(d, ..)| ssx_assets::content::data::dev_peak::shown(d))
        .map(|(d, ..)| d)
        .collect()
}

fn drop_type_value(t: DropType) -> i64 {
    match t {
        DropType::Explore => 0,
        DropType::Campaign => 1,
        DropType::Type2 => 2,
        DropType::Custom => 3,
        DropType::None => -1,
    }
}

pub fn child_focus(fe: &mut FrontEnd, level: u32, node: u32) -> u32 {
    if level > 0 && node == 0 {
        return 0;
    }
    if let Some(last) = remembered(fe, level, node) {
        return last;
    }
    let mode = fe.game_mode;
    if mode == 1 {
        let (is_peak, is_range) = (fe.career.peak(node).is_some(), fe.career.range(node).is_some());
        let c = fe.profile.campaign_globe.child(node, is_peak, is_range);
        if c != 0 {
            return c;
        }
    }
    let open = open_drops(fe, level, node);
    let state = |d: u32| fe.profile.drop_state(d);
    let peak_of = |d: u32| fe.career.event(d).map_or(0, |e| fe.career.peak_and_range(e).0);
    let scene = fe.globe_scene.as_ref();
    match level {
        0 => {
            if open.is_empty() {
                return scene.and_then(|s| s.nodes.ranges.keys().next().copied()).unwrap_or(0);
            }
            let mut range = 0;
            for &d in &open {
                range = fe.career.peak(peak_of(d)).map_or(0, |p| p.range);
                if mode != 1 || state(d) != DropState::Completed {
                    break;
                }
            }
            range
        }
        1 => {
            if open.is_empty() {
                return scene.and_then(|s| s.nodes.peaks_of(node).map(|p| p.key).min()).unwrap_or(0);
            }
            let current = scene.map_or(0, |s| s.scene_peak);
            let mut peak = 0;
            for &d in &open {
                let p = peak_of(d);
                if (mode != 1 || state(d) != DropState::Completed) && (peak == 0 || p == current) {
                    peak = p;
                }
            }
            peak
        }
        _ => {
            let current = scene.map_or(0, |s| s.scene_drop);
            let mut drop = open.first().copied().unwrap_or(0);
            for &d in &open {
                let campaign = mode == 1 && fe.career.event(d).is_some_and(|e| e.drop_type == DropType::Campaign);
                let ok = if campaign { state(d) != DropState::Completed } else { state(d) != DropState::Locked };
                if ok && (drop == 0 || current == d) {
                    drop = d;
                }
            }
            drop
        }
    }
}

fn guided(fe: &FrontEnd) -> bool {
    fe.progression.running() || fe.profile.new_game_active()
}

// PORT(choice): with the Menu Settings' switch `globe_memory` on (PR #67) each globe mode (Explore 0, World Tour 1,
// Freeride 2, Global Events 3) keeps the range, peak and drop last focused in it — the stick's picks, a provider's
// selection, the child focus's picks (0x8238E5E0) — and the next child focus of that level gives it back before the
// World Tour's campaign memory (0x82580820) and the open drops, while it is still one to focus there: a range of the
// career the mode's range word opens, a peak of the parent range, an open drop of the parent peak, shown in the World
// Tour; else the console's pick. Not while the progression or the new game's guide leads. Kept per profile in the
// port's state beside the save (`ava:ui/globe_memory`), never in the console save. The console focuses its own pick
// each time.
fn memory_on(switch: bool, guided: bool) -> bool {
    switch && !guided
}

pub(super) fn remember(fe: &mut FrontEnd, level: u32, node: u32) {
    if node == 0 || !memory_on(fe.qol.globe_memory, guided(fe)) {
        return;
    }
    let Some(level) = GlobeLevel::of_child(level) else { return };
    if let Err(why) = fe.profile.remember_globe(fe.game_mode, level, node) {
        fe.note(format!("globe memory: {why}"));
    }
}

fn remembered(fe: &FrontEnd, level: u32, parent: u32) -> Option<u32> {
    if !memory_on(fe.qol.globe_memory, guided(fe)) {
        return None;
    }
    let last = fe.profile.globe_memory(fe.game_mode, GlobeLevel::of_child(level)?);
    memory_pick(&FeNodes(fe), level, parent, last)
}

trait MemoryNodes {
    fn shown(&self, key: u32) -> bool;
    fn open_range(&self, key: u32) -> bool;
    fn peak_range(&self, key: u32) -> Option<u32>;
    fn open_drops(&self, peak: u32) -> Vec<u32>;
}

struct FeNodes<'a>(&'a FrontEnd);

impl MemoryNodes for FeNodes<'_> {
    fn shown(&self, key: u32) -> bool {
        node_shown(self.0, key)
    }
    fn open_range(&self, key: u32) -> bool {
        self.0.career.range(key).is_some() && range_valid(self.0, key)
    }
    fn peak_range(&self, key: u32) -> Option<u32> {
        self.0.career.peak(key).map(|p| p.range)
    }
    fn open_drops(&self, peak: u32) -> Vec<u32> {
        open_drops(self.0, 2, peak)
    }
}

fn memory_pick(n: &impl MemoryNodes, level: u32, parent: u32, last: Option<u32>) -> Option<u32> {
    let last = last?;
    let ok = n.shown(last)
        && match level {
            0 => n.open_range(last),
            1 => n.peak_range(last) == Some(parent),
            2 => n.open_drops(parent).contains(&last),
            _ => false,
        };
    ok.then_some(last)
}

pub fn peak_drops(fe: &FrontEnd) -> Vec<u32> {
    mode_events(fe)
        .into_iter()
        .filter(|k| fe.career.event(*k).is_some_and(|e| fe.career.peak_and_range(e).0 == fe.globe.peak))
        .filter(|&k| ssx_assets::content::data::dev_peak::shown(k))
        .collect()
}

pub fn dpad(fe: &mut FrontEnd, x: f32) {
    if let Some(s) = fe.globe_scene.as_mut() {
        s.dpad = x.clamp(-1.0, 1.0);
    }
}

/// The test peak's path on its drop screen (its markers' places top to bottom, then down to where the snow ends), in the
/// drop screen's own places (`droppos.rnf`'s).
pub fn test_peak_path(fe: &FrontEnd) -> Option<Vec<(f32, f32)>> {
    if !test_peak_drop_screen(fe) {
        return None;
    }
    let points = ssx_assets::content::data::dev_peak::path_points(&fe.career.drop_positions.entries);
    (points.len() >= 2).then_some(points)
}

/// The test peak's markers as drawn (the screen's billboard clips, by drop): each with its place in the drop screen's
/// places (`droppos.rnf`'s), so the path can be drawn where the screen really puts them.
pub fn test_peak_markers(
    fe: &FrontEnd,
    boards: Vec<(u32, crate::display::InstanceId)>,
) -> Vec<((f32, f32), crate::display::InstanceId, bool)> {
    if !test_peak_drop_screen(fe) {
        return Vec::new();
    }
    boards
        .into_iter()
        .filter(|(k, _)| ssx_assets::content::data::dev_peak::is_dev_drop(*k))
        .map(|(k, id)| (drop_panels::drop_point(fe, k), id, k == fe.globe.drop))
        .collect()
}

/// Whether the test peak's drop screen is up (its button bar shows Y "Switch Event").
pub fn test_peak_drop_screen(fe: &FrontEnd) -> bool {
    fe.screen == crate::game::fe::screens::id::EXPLORE_DROP
        && fe.globe.peak == ssx_assets::content::data::dev_peak::PEAK
}

/// A port mod: Y on the test peak's drop screen turns its events from Trick It to Race It and back. True when the
/// press is taken.
pub fn take_test_peak_press(fe: &mut FrontEnd, button: crate::game::input::Button) -> bool {
    use ssx_assets::content::data::dev_peak;
    if button != crate::game::input::Button::DigitalThree
        || fe.screen != crate::game::fe::screens::id::EXPLORE_DROP
        || fe.globe.peak != dev_peak::PEAK
    {
        return false;
    }
    let race = dev_peak::toggle_race_mode();
    fe.note(format!("test peak: {} events (Y)", if race { "Race It" } else { "Trick It" }));
    fe.play_sound(42);
    true
}

/// Up (-1) or down (1) on the d-pad (a port mod: the test peak's drops go down the mountain).
pub fn dpad_y(fe: &mut FrontEnd, y: f32) {
    if let Some(s) = fe.globe_scene.as_mut() {
        s.dpad_y = y.clamp(-1.0, 1.0);
    }
}

pub fn construct(fe: &mut FrontEnd) {
    fe.globe.provider_node = 0;
    fe.globe.provider_is_drop = false;
    fe.globe.provider_selectable = false;
}

pub fn provider_update(fe: &mut FrontEnd, env: &mut FeEnv) {
    if fe.game_mode == 2 || !arrived(fe, env) {
        return;
    }
    let entries = entries(fe);
    fe.globe.provider_selectable = false;
    let Some(e) = entries.iter().find(|e| e.selected) else { return };
    let selectable = e.selectable
        && match e.kind {
            1 => range_valid(fe, e.key),
            3 => fe.profile.drop_state(e.key) != DropState::Locked,
            _ => true,
        };
    let changed = e.key != fe.globe.provider_node;
    fe.globe.provider_selectable = selectable;
    fe.globe.provider_node = e.key;
    if !changed {
        return;
    }
    let level = match e.kind {
        1 => Some(0),
        2 => Some(1),
        3 => Some(2),
        _ => None,
    };
    if let Some(level) = level {
        remember(fe, level, e.key);
    }
    fe.globe.provider_is_drop = e.kind == 3;
    fe.note(format!("SelectedGlobeNodeMessage {{{}, {:#010x}}} (the globe's builder)", e.kind, e.key));
    if e.kind == 3 {
        fe.globe.drop = e.key;
    }
    write_panels(fe, env);
}

pub fn mode_name_key(game_mode: i64) -> Option<&'static str> {
    match game_mode {
        1 => Some("TXT_M_GLOBE_CAMPAIGN"),
        2 => Some("TXT_M_GLOBE_FREERIDE"),
        3 => Some("TXT_M_GLOBAL_EVENTS"),
        0 => Some("TXT_M_GLOBE_EXPLORE"),
        _ => None,
    }
}

pub fn activate(fe: &mut FrontEnd, env: &mut FeEnv, _view_model: &str) {
    if fe.screen != screens::id::MAIN_MENU
        && let Some(key) = mode_name_key(fe.game_mode)
    {
        let t = env.loc.text(key);
        env.values.set_str(0x32, t);
    }
    fe.globe.input = true;
    fe.publish.extend(["dp_globe_data".into(), "dp_drop_overlay_data".into(), "dp_drop_metadata".into()]);
}

pub fn activate_modes(fe: &mut FrontEnd, env: &mut FeEnv, _view_model: &str) {
    env.values.set_bool(0xBB, false);
    let _ = fe;
}

pub const DROP_INDICATOR_X: u16 = 0xB5;
pub const DROP_INDICATOR_Y: u16 = 0xB6;

#[cfg(test)]
mod memory_tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Nodes {
        ranges: BTreeMap<u32, bool>,
        peaks: BTreeMap<u32, u32>,
        drops: BTreeMap<u32, Vec<u32>>,
        hidden: Vec<u32>,
    }

    impl MemoryNodes for Nodes {
        fn shown(&self, key: u32) -> bool {
            !self.hidden.contains(&key)
        }
        fn open_range(&self, key: u32) -> bool {
            self.ranges.get(&key).copied().unwrap_or(false)
        }
        fn peak_range(&self, key: u32) -> Option<u32> {
            self.peaks.get(&key).copied()
        }
        fn open_drops(&self, peak: u32) -> Vec<u32> {
            self.drops.get(&peak).cloned().unwrap_or_default()
        }
    }

    #[test]
    fn a_remembered_node_is_given_back_only_while_it_is_still_there() {
        let n = Nodes {
            ranges: [(1, true), (2, false)].into(),
            peaks: [(10, 1), (20, 2)].into(),
            drops: [(10, vec![100, 101])].into(),
            hidden: vec![101],
        };
        assert_eq!(memory_pick(&n, 0, 0, Some(1)), Some(1), "an open range");
        assert_eq!(memory_pick(&n, 0, 0, Some(2)), None, "a range the mode's word does not open");
        assert_eq!(memory_pick(&n, 0, 0, Some(3)), None, "a range that is gone");
        assert_eq!(memory_pick(&n, 1, 1, Some(10)), Some(10), "a peak of the range");
        assert_eq!(memory_pick(&n, 1, 1, Some(20)), None, "a peak of another range");
        assert_eq!(memory_pick(&n, 2, 10, Some(100)), Some(100), "an open drop of the peak");
        assert_eq!(memory_pick(&n, 2, 10, Some(102)), None, "a drop that no longer exists: the console's pick");
        assert_eq!(memory_pick(&n, 2, 20, Some(100)), None, "a drop of another peak");
        assert_eq!(memory_pick(&n, 2, 10, Some(101)), None, "a drop the globe does not show");
        assert_eq!(memory_pick(&n, 2, 10, None), None, "no memory");
        assert_eq!(memory_pick(&n, 3, 10, Some(100)), None, "no such level");
    }

    #[test]
    fn the_globe_memory_is_off_unless_the_switch_is_on_and_the_globe_not_led() {
        assert!(!memory_on(false, false) && !memory_on(false, true) && !memory_on(true, true));
        assert!(memory_on(true, false));
    }
}
