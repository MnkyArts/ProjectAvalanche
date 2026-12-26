use super::*;

impl GlobeScene {
    pub fn rotation(&self) -> Quat {
        globe_rotation(self.pitch.x, self.yaw.x)
    }

    pub fn visible(&self) -> bool {
        self.globe_visible
    }

    pub fn frame(&self, aspect: f32) -> GlobeFrame {
        let cam = Camera::from_shot(&self.shots.current);
        let view = cam.view();
        let q = self.rotation();
        let world = qmat(q);
        let (w_inv, project_cam, globe_r, atmos_r) =
            render_object(self.data.globe.radius, self.data.globe.atmosphere_radius, q, cam.eye);
        let world_view = mmul(&world, &view);
        let hl = self.nodes.ranges.get(&self.focus).map_or([0.0, 1.0, 0.0], |r| {
            let d = node_direction(r.lon_lat[1].to_radians(), r.lon_lat[0].to_radians());
            let v = transform(d, &world_view);
            let o = transform([0.0; 3], &world_view);
            normalize([v[0] - o[0], v[1] - o[1], v[2] - o[2]])
        });
        let game_time = self.time % 8388.0;
        let midground = self.midground_frame(&cam, aspect, game_time);
        GlobeFrame {
            visible: self.visible(),
            view,
            proj: cam.projection(aspect),
            view_inverse: inverse_rigid(&view),
            world_view,
            w_inv,
            camera_pos: cam.eye,
            project_cam,
            globe_r,
            atmos_r,
            highlight_view: hl,
            game_time,
            midground,
            midground_range: self.midground_range,
            lighting: self.lighting(),
            light: self.light.current(),
            postfx: self.postfx.weights(),
            fade: crate::game::fe::fade::Fader::default().presentation(),
            cloud: [self.cloud_in, self.cloud_out],
            clouds: if self.cloud_in > 0.0 || self.cloud_out > 0.0 {
                self.clouds.draws([self.cloud_in, self.cloud_out])
            } else {
                Vec::new()
            },
        }
    }

    pub fn lighting(&self) -> u32 {
        self.light.target.key
    }

    pub(super) fn midground_frame(&self, cam: &Camera, aspect: f32, game_time: f32) -> Option<MidgroundFrame> {
        if !self.midground_visible {
            return None;
        }
        let range = self.nodes.ranges.get(&self.midground_range)?;
        let lighting = self.lighting();
        let (s, c) = self.highlight_angle.sin_cos();
        Some(MidgroundFrame {
            range: range.key,
            world: range.world,
            view: cam.view(),
            proj: cam.projection(aspect),
            camera_pos: cam.eye,
            highlight: [self.highlight[0], self.highlight[1], self.highlight[2], self.highlight_off],
            highlight_xform: [[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [0.0, 0.0, 0.0, 1.0]],
            lighting,
            game_time,
        })
    }

    pub fn friends_of(&self, key: u32) -> i32 {
        self.rows.iter().find(|r| r.key == key).map_or(0, |r| r.count)
    }

    pub fn entries(&self, stage: (f32, f32), aspect: f32, flow: &dyn GlobeFlow) -> Vec<GlobeEntry> {
        match self.level {
            Some(4 | 5) => {
                return self.list.iter().map(|e| GlobeEntry { friends: self.friends_of(e.key), ..e.clone() }).collect();
            }
            None => return Vec::new(),
            _ if !self.visible() => return Vec::new(),
            _ => {}
        }
        let cam = Camera::from_shot(&self.shots.current);
        let q = self.rotation();
        let world_view = mmul(&qmat(q), &cam.view());
        let wvp = mmul(&world_view, &cam.projection(aspect));
        let r = self.data.globe.radius;
        let disc = ScreenDisc::of(&mmul(&cam.view(), &cam.projection(aspect)), r, stage);
        let mut out = Vec::new();
        for range in self.nodes.ranges.values() {
            let focused = range.key == self.focus;
            if self.level == Some(2) && !focused {
                continue;
            }
            if self.level == Some(3) && !flow.range_valid(range.key) {
                continue;
            }
            let (lat, lon) = (range.lon_lat[1].to_radians(), range.lon_lat[0].to_radians());
            let p = scale(node_direction(lat, lon), r);
            let ([x, y], depth) = stage_point(p, &wvp, stage);
            let rz = p[0] * world_view[0][2] + p[1] * world_view[1][2] + p[2] * world_view[2][2];
            let scale_v = (rz / r).min(0.5);
            let is_new = self.level == Some(3) && flow.is_new(range.key);
            let range_screens = self.level == Some(3);
            let (num_friends, num_active_events) =
                if range_screens { self.range_events.get(&range.key).copied().unwrap_or((0, 0)) } else { (0, 0) };
            out.push(GlobeEntry {
                key: range.key,
                kind: 1,
                name: if range_screens { range.title.clone() } else { self.menu_name.clone() },
                content: if range_screens { range.content } else { -1 },
                x,
                y,
                opacity: if self.level == Some(2) {
                    1.0
                } else {
                    self.billboard_opacity(focused, &disc, [x, y], depth, lat, lon)
                },
                scale: scale_v,
                win_condition: 7,
                selectable: !range_screens || range.selectable,
                selected: focused,
                is_new,
                friends: self.friends_of(range.key),
                num_friends,
                num_active_events,
                presentation_icon_url: if range_screens { range.icon.clone() } else { String::new() },
                ..Default::default()
            });
        }
        out
    }

    pub(super) fn billboard_opacity(
        &self,
        focused: bool,
        disc: &ScreenDisc,
        at: [f32; 2],
        depth: f32,
        lat: f32,
        lon: f32,
    ) -> f32 {
        if !disc.in_front(depth) {
            return 0.0;
        }
        if focused {
            return 1.0;
        }
        let floor = if disc.distance2(at) < disc.reach { 0.1 } else { 0.0 };
        self.opacity(lat, lon).max(floor)
    }

    pub(super) fn opacity(&self, lat: f32, lon: f32) -> f32 {
        let pi = std::f32::consts::PI;
        let dlat = (self.pitch.x - lat).abs();
        let mut cur_lon = -self.yaw.x;
        if cur_lon < -pi {
            cur_lon += std::f32::consts::TAU;
        }
        let dlon = if lat <= -std::f32::consts::FRAC_PI_2 || lat >= std::f32::consts::FRAC_PI_2 {
            0.0
        } else {
            let mut d = (cur_lon - lon).abs();
            while d >= pi {
                d -= std::f32::consts::TAU;
            }
            d.abs()
        };
        let a = dlat / std::f32::consts::FRAC_PI_2;
        let b = dlon / 1.586_504;
        (1.0 - (a * a + b * b).sqrt()).max(0.0)
    }
}
