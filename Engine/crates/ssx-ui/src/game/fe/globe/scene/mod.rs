use ssx_assets::career::globe::{GlobeData, Shot};

use crate::game::liveevents::screen::sums::Sums;

mod camera;
#[cfg(test)]
mod events_tests;
mod frame;
pub mod friends;
#[cfg(test)]
mod friends_tests;
mod math;

use camera::{ScreenDisc, stage_point};

pub use math::*;

pub fn level_of_screen(screen: u16) -> Option<u32> {
    match screen {
        2 => Some(2),
        0x42 | 0xC | 0xF => Some(3),
        0x43 | 0xD | 0x10 => Some(4),
        0x44 | 0xE | 0x11 => Some(5),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GlobeEntry {
    pub key: u32,
    pub kind: i32,
    pub name: String,
    pub content: i32,
    pub x: f32,
    pub y: f32,
    pub opacity: f32,
    pub scale: f32,
    pub win_condition: i32,
    pub selectable: bool,
    pub selected: bool,
    pub recommended: bool,
    pub is_new: bool,
    pub friends: i32,
    pub num_friends: i32,
    pub num_active_events: i32,
    pub is_custom_seed: bool,
    pub has_custom_children: bool,
    pub presentation_icon_url: String,
}

impl Default for GlobeEntry {
    fn default() -> Self {
        GlobeEntry {
            key: 0,
            kind: 0,
            name: String::new(),
            content: -1,
            x: 0.0,
            y: 0.0,
            opacity: 0.0,
            scale: 0.0,
            win_condition: 0,
            selectable: false,
            selected: false,
            recommended: false,
            is_new: false,
            friends: 0,
            num_friends: 0,
            num_active_events: 0,
            is_custom_seed: false,
            has_custom_children: false,
            presentation_icon_url: String::new(),
        }
    }
}

pub fn event_counts(s: &Sums) -> (i32, i32) {
    (s.friends_competing.cast_signed(), s.joined.cast_signed())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MidgroundFrame {
    pub range: u32,
    pub world: M4,
    pub view: M4,
    pub proj: M4,
    pub camera_pos: V3,
    pub highlight: [f32; 4],
    pub highlight_xform: M4,
    pub lighting: u32,
    pub game_time: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlobeFrame {
    pub visible: bool,
    pub view: M4,
    pub proj: M4,
    pub view_inverse: M4,
    pub world_view: M4,
    pub w_inv: M4,
    pub camera_pos: V3,
    pub project_cam: [f32; 4],
    pub globe_r: [f32; 4],
    pub atmos_r: [f32; 4],
    pub highlight_view: V3,
    pub game_time: f32,
    pub midground: Option<MidgroundFrame>,
    pub midground_range: u32,
    pub lighting: u32,
    pub light: crate::game::fe::globe::look::LightState,
    pub postfx: Vec<(String, f32)>,
    pub fade: [f32; 2],
    pub cloud: [f32; 2],
    pub clouds: Vec<crate::game::fe::globe::clouds::CloudDraw>,
}

impl GlobeFrame {
    pub fn drawn(&self) -> bool {
        self.visible || self.midground.is_some()
    }
}

pub fn render_object(radius: f32, atmosphere: f32, rotation: Quat, camera: V3) -> (M4, [f32; 4], [f32; 4], [f32; 4]) {
    let l2 = dot(camera, camera);
    let l = l2.sqrt();
    let z = normalize(camera);
    let x = normalize(cross([0.0, 0.0, -1.0], z));
    let y = cross(z, x);
    let qi = qconj(rotation);
    let [lx, ly, lz] = [qrot(qi, x), qrot(qi, y), qrot(qi, z)];
    let w = [[lx[0], lx[1], lx[2], 0.0], [ly[0], ly[1], ly[2], 0.0], [lz[0], lz[1], lz[2], 0.0], [0.0, 0.0, 0.0, 1.0]];
    let sil = |r: f32| {
        let s = r * l / (l2 - r * r).sqrt();
        [r, s, r * r, s * s]
    };
    (w, [0.0, 0.0, l, l2], sil(radius), sil(atmosphere))
}

pub trait GlobeFlow {
    fn shown(&self, key: u32) -> bool;
    fn focusable(&self, key: u32) -> bool;
    fn range_valid(&self, key: u32) -> bool;
    fn mode(&self) -> i64;
    fn recommended(&self) -> u32;
    fn is_new(&self, key: u32) -> bool;
    fn drop_point(&self, drop: u32) -> (f32, f32);
}

pub trait GlobeReads {
    fn text(&self, key: &str) -> String;
    fn custom_status(&self, drop: u32) -> i64;
    fn parent(&self, drop: u32) -> u32;
    fn drop_valid(&self, drop: u32) -> bool;
    fn range_sums(&self, range: u32) -> Sums;
    fn peak_sums(&self, peak: u32) -> Sums;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SceneEvents {
    pub range: Option<u32>,
    pub peak: Option<u32>,
    pub drop: Option<u32>,
    pub transitioning: bool,
    pub list_type: Option<i32>,
    pub recommendation: Option<bool>,
    pub drop_friends: Option<i32>,
    pub drop_indicator: Option<(f32, f32)>,
    pub transition_finished: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct GlobeScene {
    pub data: GlobeData,
    pub nodes: crate::game::fe::globe::nodes::NodeMap,
    pub inputs: crate::game::fe::globe::nodes::Inputs,
    pub level: Option<u32>,
    pub node: u32,
    pub queue: std::collections::VecDeque<(u32, u32)>,
    pub state: u32,
    pub state_node: u32,
    pub cloud: u32,
    pub cloud_in: f32,
    pub cloud_out: f32,
    pub swap_lighting: bool,
    pub dd: bool,
    pub globe_visible: bool,
    pub midground_visible: bool,
    pub midground_range: u32,
    pub lighting_slot: u32,
    pub transition: i32,
    pub transition_posted: bool,
    pub transition_node: u32,
    pub shots: ShotBlend,
    pub hd: bool,
    pub scene_shot: Option<usize>,
    pub peak_shot: Shot,
    pub drop_shot: Shot,
    pub scene_peak: u32,
    pub scene_drop: u32,
    pub drop_index: usize,
    pub drop_count: usize,
    pub drop_level: bool,
    pub pitch: Spring,
    pub yaw: Spring,
    pub focus: u32,
    pub stick: (f32, f32),
    pub dpad: f32,
    pub follow_focus: bool,
    pub repeat: f32,
    pub peak_focus: u32,
    pub peak_repeat: f32,
    pub drop_focus: u32,
    pub drop_repeat: f32,
    pub highlight: V3,
    pub highlight_off: f32,
    pub highlight_angle: f32,
    pub list: Vec<GlobeEntry>,
    pub rows: Vec<friends::Row>,
    pub menu_name: String,
    pub range_events: std::collections::BTreeMap<u32, (i32, i32)>,
    pub trees: friends::DropTrees,
    pub time: f32,
    pub light: crate::game::fe::globe::look::LightFade,
    pub postfx: crate::game::fe::globe::look::PostFxLayer,
    pub fades: Vec<(i32, f32, f32)>,
    pub sounds: Vec<i32>,
    pub audio: crate::game::fe::globe::audio::FeAudio,
    pub fade_posted: bool,
    pub clouds: crate::game::fe::globe::clouds::CloudTransition,
}

pub const MENU_FOCUS: u32 = 1;

pub const PITCH_CLAMP: f32 = 0.863_938;

impl GlobeScene {
    pub fn new(data: GlobeData) -> Self {
        let inputs = crate::game::fe::globe::nodes::Inputs::default();
        let nodes = crate::game::fe::globe::nodes::NodeMap::build(&data, true, &inputs);
        let trees = friends::DropTrees::build(&data);
        let mut s = GlobeScene {
            data,
            nodes,
            inputs,
            level: None,
            node: 0,
            queue: std::collections::VecDeque::new(),
            state: 0,
            state_node: 0,
            cloud: 0,
            cloud_in: 0.0,
            cloud_out: 0.0,
            swap_lighting: false,
            dd: false,
            globe_visible: true,
            midground_visible: false,
            midground_range: 0,
            lighting_slot: 0,
            transition: 0,
            transition_posted: false,
            transition_node: 0,
            shots: ShotBlend::default(),
            hd: true,
            scene_shot: Some(3),
            peak_shot: Shot::default(),
            drop_shot: Shot::default(),
            scene_peak: 0,
            scene_drop: 0,
            drop_index: 0,
            drop_count: 0,
            drop_level: false,
            pitch: Spring::default(),
            yaw: Spring::default(),
            focus: 0,
            stick: (0.0, 0.0),
            dpad: 0.0,
            follow_focus: true,
            repeat: -1.0,
            peak_focus: 0,
            peak_repeat: -1.0,
            drop_focus: 0,
            drop_repeat: -1.0,
            highlight: [0.0; 3],
            highlight_off: 1.0,
            highlight_angle: 0.0,
            list: Vec::new(),
            rows: Vec::new(),
            menu_name: String::new(),
            range_events: Default::default(),
            trees,
            time: 0.0,
            light: Default::default(),
            postfx: Default::default(),
            fades: Vec::new(),
            sounds: Vec::new(),
            audio: Default::default(),
            fade_posted: false,
            clouds: Default::default(),
        };
        s.clouds = crate::game::fe::globe::clouds::CloudTransition::new(
            s.data
                .globe_particles
                .iter()
                .filter_map(|p| crate::game::fe::globe::clouds::CloudEffect::new(&p.effect))
                .collect(),
        );
        s.shots.current = s.data.globe.scene_shot(3, s.hd).unwrap_or_default();
        s.yaw.x = -0.0;
        s.wrap_yaw();
        s.dd = true;
        s.set_lighting(0, 0.0);
        s
    }

    pub fn set_lighting(&mut self, slot: u32, time: f32) {
        self.lighting_slot = slot;
        let (key, postfx) = match (slot, self.data.range(self.midground_range)) {
            (1, Some(r)) => {
                if self.dd {
                    (r.lighting_dd, r.postfx_dd.clone())
                } else {
                    (r.lighting, r.postfx.clone())
                }
            }
            _ => {
                let g = &self.data.globe;
                (if self.dd { g.lighting_dd } else { g.lighting }, g.postfx.clone())
            }
        };
        if let Some(p) = self.data.lighting.get(&key) {
            self.light.set(key, p, time);
        }
        if !postfx.is_empty() {
            self.postfx.start(&postfx, time, 1.0);
        }
        self.swap_lighting = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_ends_at_the_top() {
        let (lat, lon) = (30f32.to_radians(), 83f32.to_radians());
        let q = globe_rotation(lat, -lon);
        let p = qrot(q, node_direction(lat, lon));
        assert!((p[1] - 1.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn the_spring_settles() {
        let mut s = Spring { omega: 42f32.sqrt(), x: 0.0, v: 0.0, target: 1.0 };
        for _ in 0..300 {
            s.step(1.0 / 30.0);
        }
        assert!((s.x - 1.0).abs() < 1e-4 && s.v.abs() < 1e-3);
    }

    struct Ranges {
        invalid: Vec<u32>,
        new: Vec<u32>,
    }

    impl GlobeFlow for Ranges {
        fn shown(&self, _key: u32) -> bool {
            true
        }
        fn focusable(&self, _key: u32) -> bool {
            true
        }
        fn range_valid(&self, key: u32) -> bool {
            !self.invalid.contains(&key)
        }
        fn mode(&self) -> i64 {
            1
        }
        fn recommended(&self) -> u32 {
            0
        }
        fn is_new(&self, key: u32) -> bool {
            self.new.contains(&key)
        }
        fn drop_point(&self, _drop: u32) -> (f32, f32) {
            (0.0, 0.0)
        }
    }

    const FOCUS: u32 = 1;
    const EAST: u32 = 2;
    const NORTH_EAST: u32 = 3;
    const WEST: u32 = 4;

    fn range_screen() -> GlobeScene {
        let mut data = GlobeData::default();
        data.globe.radius = 1200.0;
        let range = |key, lon: f32, lat: f32| ssx_assets::career::globe::RangeView {
            key,
            lon_lat: [lon, lat],
            ..Default::default()
        };
        data.ranges = vec![
            range(FOCUS, 0.0, 30.0),
            range(EAST, 15.0, 30.0),
            range(NORTH_EAST, 15.0, 38.0),
            range(WEST, -15.0, 30.0),
        ];
        let mut s = GlobeScene::new(data);
        s.level = Some(3);
        s.focus = FOCUS;
        s.pitch.x = 30f32.to_radians();
        s.yaw.x = 0.0;
        s.shots.current = Shot { offset: [0.0, 5000.0, 100.0], look: [0.0; 3], target: [0.0; 3], fov: 0.87 };
        s
    }

    fn listed(s: &GlobeScene, flow: &Ranges) -> Vec<u32> {
        let stage = crate::game::fe::globe::STAGE;
        s.entries(stage, stage.0 / stage.1, flow).iter().map(|e| e.key).collect()
    }

    #[test]
    fn the_range_screens_list_only_the_modes_ranges() {
        let s = range_screen();
        assert_eq!(listed(&s, &Ranges { invalid: vec![], new: vec![] }), vec![FOCUS, EAST, NORTH_EAST, WEST]);
        assert_eq!(listed(&s, &Ranges { invalid: vec![EAST, WEST], new: vec![] }), vec![FOCUS, NORTH_EAST]);
        assert_eq!(listed(&s, &Ranges { invalid: vec![FOCUS], new: vec![] }), vec![EAST, NORTH_EAST, WEST]);
        let mut menu = range_screen();
        menu.level = Some(2);
        assert_eq!(listed(&menu, &Ranges { invalid: vec![FOCUS], new: vec![] }), vec![FOCUS]);
    }

    #[test]
    fn the_range_screens_mark_the_ranges_the_fe_manager_calls_new() {
        let stage = crate::game::fe::globe::STAGE;
        let new = |s: &GlobeScene, flow: &Ranges| -> Vec<(u32, bool)> {
            s.entries(stage, stage.0 / stage.1, flow).iter().map(|e| (e.key, e.is_new)).collect()
        };
        let s = range_screen();
        let flow = Ranges { invalid: vec![WEST], new: vec![EAST, WEST] };
        assert_eq!(new(&s, &flow), vec![(FOCUS, false), (EAST, true), (NORTH_EAST, false)]);
        let flow = Ranges { invalid: vec![], new: vec![FOCUS] };
        assert_eq!(new(&s, &flow), vec![(FOCUS, true), (EAST, false), (NORTH_EAST, false), (WEST, false)]);
        let mut menu = range_screen();
        menu.level = Some(2);
        assert_eq!(new(&menu, &flow), vec![(FOCUS, false)]);
    }

    #[test]
    fn the_stick_picks_past_an_invalid_range() {
        let all = Ranges { invalid: vec![], new: vec![] };
        let mut s = range_screen();
        let stage = crate::game::fe::globe::STAGE;
        let entries = s.entries(stage, stage.0 / stage.1, &all);
        let at = |k: u32| entries.iter().find(|e| e.key == k).map(|e| (e.x, e.y)).unwrap();
        let (focus, east) = (at(FOCUS), at(EAST));
        let (dx, dy) = (east.0 - focus.0, east.1 - focus.1);
        let l = (dx * dx + dy * dy).sqrt();
        s.stick = (dx / l, -dy / l);
        assert_eq!(s.pick(&all), Some(EAST));
        assert_eq!(s.pick(&Ranges { invalid: vec![EAST], new: vec![] }), Some(NORTH_EAST));
        assert_eq!(
            s.pick(&Ranges { invalid: vec![EAST, NORTH_EAST], new: vec![] }),
            None,
            "only the focus is left that way"
        );
    }

    #[test]
    fn the_stick_picks_on_the_globe_its_update_turned() {
        const FAR: u32 = 5;
        let all = Ranges { invalid: vec![], new: vec![] };
        let mut s = range_screen();
        s.data.ranges.retain(|r| r.key == FOCUS);
        s.data.ranges.push(ssx_assets::career::globe::RangeView {
            key: FAR,
            lon_lat: [80.0, 30.0],
            ..Default::default()
        });
        s.rebuild_nodes(crate::game::fe::globe::nodes::Inputs::default());
        s.stick = (1.0, 0.0);
        s.yaw.v = -20.0;
        assert_eq!(s.pick(&all), None, "before the step the far range lies past the reach");
        assert_eq!(s.camera_range(1.0 / 30.0, true, &all), Some(FAR));
        assert_eq!((s.focus, s.repeat), (FAR, 0.225));
    }

    fn opacities(s: &GlobeScene) -> Vec<(u32, f32)> {
        let stage = crate::game::fe::globe::STAGE;
        let all = Ranges { invalid: vec![], new: vec![] };
        s.entries(stage, stage.0 / stage.1, &all).iter().map(|e| (e.key, e.opacity)).collect()
    }

    #[test]
    fn the_billboards_fade_from_where_the_globe_faces_while_it_turns() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let mut s = range_screen();
        let rest = opacities(&s);
        let east = 1.0 - 15f32.to_radians() / 1.586_504;
        assert!(rest.iter().any(|&(k, o)| k == FOCUS && o == 1.0), "{rest:?}");
        assert!(rest.iter().any(|&(k, o)| k == EAST && near(o, east)), "{rest:?}");
        let all = Ranges { invalid: vec![], new: vec![] };
        s.stick = (1.0, 0.0);
        for _ in 0..3 {
            s.camera_range(1.0 / 30.0, true, &all);
        }
        let turning = opacities(&s);
        for &(k, o) in &turning {
            let r = s.data.range(k).unwrap();
            let expected =
                if k == s.focus { 1.0 } else { s.opacity(r.lon_lat[1].to_radians(), r.lon_lat[0].to_radians()) };
            assert!(near(o, expected.max(0.1)) || near(o, expected), "{k}: {o} against {expected} ({turning:?})");
        }
        assert!(turning.iter().any(|&(k, o)| k == WEST && o < 1.0), "{turning:?}");
        let mut s = range_screen();
        s.yaw.x = -15f32.to_radians();
        let facing_east = opacities(&s);
        let west = 1.0 - 30f32.to_radians() / 1.586_504;
        assert!(facing_east.iter().any(|&(k, o)| k == EAST && near(o, 1.0)), "{facing_east:?}");
        assert!(facing_east.iter().any(|&(k, o)| k == WEST && near(o, west)), "{facing_east:?}");
        assert!(facing_east.iter().any(|&(k, o)| k == FOCUS && o == 1.0), "{facing_east:?}");
    }

    #[test]
    fn a_billboards_opacity_has_the_reachs_floor() {
        let mut s = range_screen();
        s.pitch.x = 0.0;
        s.yaw.x = 0.0;
        let disc = ScreenDisc { centre: [0.0, 0.0], depth: 0.5, reach: 100.0 };
        let (inside, outside) = ([3.0, 4.0], [30.0, 40.0]);
        let (lat, lon) = (0.0, 85f32.to_radians());
        assert!(s.opacity(lat, lon) < 0.1);
        assert_eq!(s.billboard_opacity(false, &disc, inside, 0.4, lat, lon), 0.1);
        assert_eq!(s.billboard_opacity(false, &disc, outside, 0.4, lat, lon), s.opacity(lat, lon));
        assert_eq!(s.billboard_opacity(true, &disc, outside, 0.4, lat, lon), 1.0);
        assert_eq!(s.billboard_opacity(true, &disc, inside, 0.6, 0.0, 0.0), 0.0);
        assert_eq!(s.billboard_opacity(false, &disc, inside, 0.6, 0.0, 0.0), 0.0);
        assert_eq!(s.billboard_opacity(false, &disc, inside, 0.4, 0.0, 0.0), 1.0);
    }

    #[test]
    fn the_shot_camera_looks_at_its_target() {
        let s = Shot { offset: [0.0, 5000.0, 100.0], look: [0.0; 3], target: [-1500.0, 500.0, 0.0], fov: 0.87 };
        let c = Camera::from_shot(&s);
        let v = c.view();
        let t = transform(s.target, &v);
        assert!(t[0].abs() < 1e-2 && t[1].abs() < 1e-2 && t[2] < 0.0, "{t:?}");
    }
}
