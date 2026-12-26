use super::*;

impl GameUi {
    pub fn views_loading(&self) -> bool {
        !self.pending_views.is_empty()
            || !self.due_views.is_empty()
            || !self.loading_views.is_empty()
            || self.nav_wait.is_some()
            || self.relayout.is_some()
            || self.stops.holds_nav()
    }

    fn intro_menu_up(&self) -> bool {
        let Some(fe) = self.fe.as_ref().filter(|f| f.ava.intro.covers()) else { return false };
        if self.views_loading() {
            return false;
        }
        let menu = fe.screen != fe::screens::id::BOOT && !self.nav.is_active("backgroundcontainer_on");
        menu || !fe.popups.stack.is_empty()
    }

    pub fn menus_settled(&self) -> bool {
        use super::fe::{busy, progression};
        let Some(fe) = self.fe.as_ref() else { return false };
        let pending = self.values.int(progression::PENDING_NAVIGATION);
        fe.busy.counts[busy::LEVEL] == 0
            && (pending == 0 || pending as u32 == progression::NO_SCREEN)
            && fe.launch.is_none()
            && !fe.in_drop
            && !self.nav.busy()
            && !self.views_loading()
    }

    pub fn loading_view_names(&self) -> Vec<&str> {
        let waited = match &self.nav_wait {
            Some(NavWait::Enter(v)) | Some(NavWait::Exit { view: v, .. }) => Some(v.as_str()),
            None => None,
        };
        self.pending_views
            .iter()
            .chain(&self.due_views)
            .chain(&self.loading_views)
            .map(String::as_str)
            .chain(waited)
            .chain(self.stops.views())
            .collect()
    }

    pub fn settle_views(
        &mut self,
        vm: &mut Vm,
        lib: &mut Library,
        player: &mut Player,
        dt: f64,
        max_updates: usize,
    ) -> bool {
        for _ in 0..max_updates {
            if !self.views_loading() {
                return true;
            }
            self.update(vm, lib, player, dt);
        }
        !self.views_loading()
    }

    pub fn update(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player, dt: f64) {
        const STEP: f64 = 1.0 / FE_HZ;
        self.ridernet.get().frame();
        for note in self.ridernet.get().take_notes() {
            if let Some(fe) = self.fe.as_mut() {
                fe.note(note);
            }
        }
        if let Some(fe) = self.fe.as_mut() {
            let (live, values, loc) = (&mut self.live_events, &mut self.values, &mut self.loc);
            let frame = super::signin::glue::live_frame(live, fe, self.ridernet.get(), values, loc, dt as f32);
            self.live_heat_xp();
            self.live_posts();
            if let Some(fe) = self.fe.as_mut() {
                let (live, values, loc) = (&mut self.live_events, &mut self.values, &mut self.loc);
                super::signin::glue::online_frame(live, fe, self.ridernet.get(), values, loc, frame);
            }
        }
        if self.fe.as_ref().is_some_and(|f| fe::pads::poll_change(f, &self.values).is_some()) {
            self.fe_call(fe::pads::poll);
        }
        self.reader.frame(dt, STEP);
        self.fe_clock += dt.max(0.0);
        let mut scene = Some(dt);
        let mut steps = 0;
        while self.fe_clock + 1e-9 >= STEP && steps < 2 {
            self.fe_clock -= STEP;
            self.fe_update(vm, lib, player, STEP, scene.take());
            steps += 1;
        }
        if steps == 2 {
            self.fe_clock = self.fe_clock.min(STEP);
        }
        // TODO(guess): a frame with no FE update moves the globe's scene by its own dt, so the scene (and its logic)
        // runs once per drawn frame; the game updates the globe entity in the 30 Hz FE update (0x823F4428 in
        // 0x823D4C80) and draws the last two snapshots interpolated (0x829E1580 / 0x829E17A0, never past the newest):
        // the globe's render state (`GlobeEntity:GlobeRenderObjectState`, vtable 0x821A2848, interpolate +0x28
        // 0x82FD9A20) lerps S and P and blends Q (0x829CD448), takes B's highlight vector normalised and lerps the two
        // cloud transparencies; the mid-ground shares that class, the camera has its own (`CameraRenderObjState`);
        // settle: the scene updated only in the FE update and the drawn frame built from the two snapshots so
        // interpolated (checked in a window: the globe's motion and transitions).
        if let Some(dt) = scene {
            self.fe_call(|fe, env| fe::globe::scene_update(fe, env, dt));
        }
    }

    pub fn take_stops(&mut self, vm: &mut Vm, lib: &mut Library, player: &mut Player) {
        let stops = vm.take_stops();
        if stops.is_empty() {
            return;
        }
        let framework =
            stops.iter().any(|s| lib.origin(s.movie).is_some() && stops::is_framework(&lib.movie(s.movie).path));
        let containers = if framework { Vec::new() } else { self.view_containers(vm, lib, player) };
        for stop in stops {
            let path = lib.movie(stop.movie).path.clone();
            let line = match lib.origin(stop.movie).cloned() {
                Some(o) => {
                    if let Some(content) = lib.files().content() {
                        content.refuse_movie(&o.id, &o.source, &stop.why);
                    }
                    let key = format!("{}{path}", crate::fs::FE_ROOT);
                    lib.forget_movies(|k| k == key);
                    let then = if framework {
                        let keys: Vec<String> = stops::importers(lib, stop.movie)
                            .into_iter()
                            .map(|m| format!("{}{}", crate::fs::FE_ROOT, lib.movie(m).path))
                            .collect();
                        lib.forget_movies(|k| keys.iter().any(|x| x == k));
                        self.stops.ask_reboot();
                        "the UI's stack is made anew from the disc's framework, its screens come back in it".to_string()
                    } else {
                        self.recover(vm, lib, player, &stop, &containers)
                    };
                    format!("ui: the movie {} of {} ({path}) stopped: {}; {then}", o.id, o.source, stop.why)
                }
                None => format!("ui: the movie {path} stopped: {}", stop.why),
            };
            self.stop_note(line);
        }
    }

    pub(super) fn fe_update(
        &mut self,
        vm: &mut Vm,
        lib: &mut Library,
        player: &mut Player,
        dt: f64,
        scene: Option<f64>,
    ) {
        let reads = self.frame_state_step();
        let menu_up = self.intro_menu_up();
        let mut nav_events = Vec::new();
        if !self.fe.as_ref().is_some_and(fe::FrontEnd::movie_queued) {
            let icons = self.fe.as_ref().map_or_else(Default::default, |f| f.button_icons);
            self.icons.sync(vm, lib, player, icons);
            if self.loc.set_button_icons(icons)
                && let Some(fe) = self.fe.as_mut()
            {
                let worded = self.store.subscribers.iter().filter(|s| s.worded).map(|s| s.dp.clone());
                fe.publish.extend(worded);
            }
            {
                let mut cx = vm.ctx(lib, player);
                self.take_calls(&mut cx);
            }
            self.take_stops(vm, lib, player);
            let mut cx = vm.ctx(lib, player);
            self.answer_resources(&mut cx);
        }
        let head = self.fe_part(&mut nav_events, |fe, env| fe.update_head(env, dt));
        super::geocache::glue::frame(
            &mut self.geocache,
            self.fe.as_mut(),
            self.ridernet.get(),
            &mut self.values,
            &mut self.loc,
            dt as f32,
            &self.live_events.cache,
        );
        let head = head.and_then(|h| self.fe_part(&mut nav_events, |fe, env| fe.update_head_rest(env, dt, h)));
        if self.fe.as_ref().is_some_and(fe::FrontEnd::movie_queued) {
            self.pointer_lost();
            if let Some(head) = head {
                self.fe_part(&mut nav_events, |fe, env| fe.update_providers(env, dt, head));
            }
            self.fe_globe_and_audio(&mut nav_events, dt, scene, menu_up, false);
            self.game_actions(&mut nav_events);
            for e in nav_events {
                self.nav.raise(&e);
            }
            self.run_nav(vm, lib, player);
            return;
        }
        {
            let mut cx = vm.ctx(lib, player);
            let mut posts = hud::LiveEventPosts { live: &self.live_events, run_value: self.run_value };
            let mut env = HudEnv {
                values: &mut self.values,
                loc: &mut self.loc,
                event_type: self.event_type,
                sounds: &mut self.sounds,
                nav_events: &mut nav_events,
                gear: self.gear,
                icons: self.fe.as_ref().map_or_else(Default::default, |f| f.button_icons),
                posts: &mut posts,
            };
            let examples = self.fe.as_ref().is_some_and(|f| f.ava.hud.open);
            self.hud.examples(&mut cx, &mut env, self.fe.as_ref().map(|f| &f.hints.records), examples);
            let active = |p: &str| self.store.active.iter().any(|x| x == p);
            if self.fe.is_none() || active("hud") {
                self.hud.update(&mut cx, &mut env, dt);
            } else {
                use hud::Component;
                let h = &mut self.hud;
                let hosted: [(&str, &mut dyn Component); 7] = [
                    ("finishmessage", &mut h.finish),
                    ("hudmeters", &mut h.meters),
                    ("boostnotification", &mut h.boost),
                    ("dynamicleaderboard", &mut h.dynlb),
                    ("nisprompt", &mut h.nis_prompt),
                    ("nistitle", &mut h.nis_title),
                    ("eventtimer", &mut h.eventtimer),
                ];
                for (p, c) in hosted {
                    if active(p) {
                        c.update(&mut cx, &mut env, dt);
                    }
                }
            }
            self.hud.hint.update(&mut cx, &mut env, dt, self.fe.as_ref().map(|f| &f.hints.records));
            self.place_hud(&mut cx);
            // PORT(choice): the HUD-only tools (the asset viewer's ride: no front end, no flow) drop them; they run no
            // live event, the only asker (UI 0x188's writer 0x8242AFB0 is the live-event manager's); the console
            // always has the front end
            let screens = std::mem::take(&mut self.hud.screen_requests);
            if let Some(head) = head {
                self.fe_run(&mut nav_events, |fe, env| {
                    for screen in screens {
                        fe::hud_provider::screen(fe, env, screen as i32);
                    }
                    fe.update_providers(env, dt, head);
                });
                // PORT(choice): the `raceresults` provider's update leaves its leaderboard component's update (+0xB4,
                // slot +0xC 0x82623068 with the frame time, 0x825CBDB0…0x825CBDC4) to here, right after the front end's
                // providers and before the managers' calls they made, as the port's providers update without the
                // movies' context; what the providers' part runs after that provider (the unlocks, loading,
                // equipment, pause, tutorial pause, notification, music and wall menu updates, the port's screens and
                // its achievements' notices and mirror) writes none of the six UI values the component reads (0x110,
                // 0x1A2, 0x22B, 0x19F, 0x16D, 0x1A0) and none of its clips. The console's runs inside the provider's
                // update.
                if let Some(fe) = self.fe.as_mut() {
                    let mut posts = hud::LiveEventPosts { live: &self.live_events, run_value: self.run_value };
                    let mut env = HudEnv {
                        values: &mut self.values,
                        loc: &mut self.loc,
                        event_type: self.event_type,
                        sounds: &mut self.sounds,
                        nav_events: &mut nav_events,
                        gear: self.gear,
                        icons: fe.button_icons,
                        posts: &mut posts,
                    };
                    fe::raceresults::leaderboard_update(fe, &mut cx, &mut env);
                }
                self.manager_calls();
                self.fe_globe_and_audio(&mut nav_events, dt, scene, menu_up, true);
            }
            self.game_actions(&mut nav_events);
            self.publish(&mut cx);
            self.tutorial.published();
            self.values.clear_dirty();
        }
        self.port_register(vm, lib, player);
        self.due_views = std::mem::take(&mut self.pending_views);
        if reads && self.fe.as_ref().is_none_or(fe::FrontEnd::reader_reads) {
            let read = self.read_context();
            self.reader.read(read, &mut self.input);
            fe::ava::hud_layout::input::pressed(self.fe.as_mut(), self.input.last_press_device());
            let mut cx = vm.ctx(lib, player);
            self.pointer_read(&mut cx);
            self.stats.inputs += self.input.deliver(&mut cx) as u64;
        } else {
            self.pointer_lost();
        }
        for e in nav_events {
            self.nav.raise(&e);
        }
        self.port_open();
        self.stops_step(vm, lib, player);
        if !self.stops.holds_nav() {
            self.relayout_step(vm, lib, player);
        }
        self.run_nav(vm, lib, player);
        // TODO(guess): the view model's resource load takes one FE update (`due_views`); the game's load (0x825A1D48)
        // hands a request (vtable 0x8205CD1C, callback +4 0x825A27E8: state 1 → 0x825A22D0, state 2 → the providers
        // 0x825A1A88) to the framework's resource manager (the view model's +8 → +0x18, its vt+8), and when that
        // manager calls back — at once for a resident file or in a later service — was not found (its class is reached
        // only through that pointer); settle: the manager's vt+8 and the service that calls the request's +4.
        // (none to a stack the host makes anew after this update: they come back in the new one)
        if !self.stops.reboot_due() {
            for view in std::mem::take(&mut self.due_views) {
                vm.game_event_hosted(lib, player, navev::LOAD_VIEW, Value::str(&view), self.host());
                self.loading_views.push(view);
            }
        }
        self.dimmer_seen(vm, lib, player);
        vm.advance_hosted(lib, player, dt, self.host());
        self.hub_panel(vm, lib, player);
        if let Some(fe) = self.fe.as_mut() {
            fe::ava::mods::overlay::collect(fe, &mut vm.ctx(lib, player));
        }
    }

    fn fe_part<R>(
        &mut self,
        nav_events: &mut Vec<String>,
        part: impl FnOnce(&mut fe::FrontEnd, &mut fe::FeEnv) -> R,
    ) -> Option<R> {
        let out = self.fe_run(nav_events, part)?;
        self.manager_calls();
        Some(out)
    }

    fn fe_run<R>(
        &mut self,
        nav_events: &mut Vec<String>,
        part: impl FnOnce(&mut fe::FrontEnd, &mut fe::FeEnv) -> R,
    ) -> Option<R> {
        let fe = self.fe.as_mut()?;
        let (nav_idle, clock) = (self.nav.idle(), super::signin::glue::hub_clock());
        let mut fenv = fe::FeEnv {
            values: &mut self.values,
            loc: &mut self.loc,
            nav_events,
            nav_idle,
            ridernet: self.ridernet.get(),
            live_events: (&mut self.live_events.cache, clock),
            geocache: &self.geocache,
        };
        Some(part(fe, &mut fenv))
    }

    fn manager_calls(&mut self) {
        let Some(fe) = self.fe.as_mut() else { return };
        super::geocache::glue::calls(
            &mut self.geocache,
            fe,
            self.ridernet.get(),
            &mut self.values,
            &self.live_events.cache,
        );
        super::liveevents::front::calls(
            &mut self.live_events,
            fe,
            self.ridernet.get(),
            &mut self.values,
            &mut self.loc,
        );
    }

    fn fe_globe_and_audio(
        &mut self,
        nav_events: &mut Vec<String>,
        dt: f64,
        scene: Option<f64>,
        menu_up: bool,
        providers: bool,
    ) {
        let Some(fe) = self.fe.as_mut() else { return };
        let (nav_idle, clock) = (self.nav.idle(), super::signin::glue::hub_clock());
        let mut fenv = fe::FeEnv {
            values: &mut self.values,
            loc: &mut self.loc,
            nav_events,
            nav_idle,
            ridernet: self.ridernet.get(),
            live_events: (&mut self.live_events.cache, clock),
            geocache: &self.geocache,
        };
        fe::ava::intro::update(fe, &mut fenv, dt, menu_up);
        if providers && self.store.active.iter().any(|p| p == "globe") {
            fe::globe::provider_update(fe, &mut fenv);
        }
        if let Some(dt) = scene {
            fe::globe::scene_update(fe, &mut fenv, dt);
        }
        if providers {
            super::liveevents::front::calls(
                &mut self.live_events,
                fe,
                self.ridernet.get(),
                &mut self.values,
                &mut self.loc,
            );
        }
        fe.music.service_update();
    }

    fn frame_state_step(&mut self) -> bool {
        use input::reader::DEVICES;
        let mut switching = false;
        self.fe_call(|fe, env| switching = fe.frame_state_start(env));
        let Some(fe) = self.fe.as_mut() else {
            self.reader.poll([true; DEVICES]);
            return true;
        };
        if switching || !fe.frame_state.polls() {
            return false;
        }
        let mut connected = [true; DEVICES];
        connected[..input::PADS].copy_from_slice(&fe.pads.connected);
        let polled = *self.reader.poll(connected);
        fe::ava::photo::poll(fe, &polled, (1.0 / FE_HZ) as f32);
        let held = fe::ava::hud_layout::input::held(&polled);
        fe::ava::hud_layout::input::hold(Some(&mut *fe), held, (1.0 / FE_HZ) as f32);
        if fe::frame_state::step(fe, &polled) {
            self.reader.clear_pads();
        }
        true
    }

    fn read_context(&mut self) -> input::reader::ReadContext {
        let search = self.browser_active() || self.mod_menu_search() || self.hud_editor_open();
        let Some(fe) = self.fe.as_mut() else { return input::reader::ReadContext { search, ..Default::default() } };
        let disconnect = fe::pads::disconnect_input(fe, &self.values);
        input::reader::ReadContext { active_pad: fe.pads.active_pad(), disconnect, search }
    }
}
