use super::*;

impl FrontEnd {
    pub(super) fn meta_update_first(&mut self, env: &mut FeEnv, dt: f64) {
        flow::level_start_arm(self, env);
        flow::rebuild_post(self, env.live_events.0);
        for (controller, id) in self.achievements.update(crate::game::achievements::unix_now()) {
            self.note(format!("achievement {id:#04x} written for controller {controller}"));
        }
        flow::update(self, env, dt);
        progression::update(self, env, dt as f32);
        user::server_activity(self, env);
        while self.live_event_saves > 0 {
            self.live_event_saves -= 1;
            savemgr::live_event_save(self, env);
        }
        savemgr::update(self, env);
        crate::game::signin::feed::end(self, env);
        crate::game::signin::reconnect::complete(self, env);
        flow::prepare_job_step(self);
        notify::tasks::update(self, env, dt as f32);
        crate::game::economy::update(self, env);
    }

    pub(super) fn meta_update_second(&mut self, env: &mut FeEnv, dt: f64) {
        recommend::sweep(self);
        equipment::inventory_update(self, env);
        flow::level_start_countdown(self);
        if !self.fader_by_ride {
            self.fader.step(dt as f32);
        }
        if self.load_latches.commit_due {
            flow::commit_poll(self, env);
        } else {
            self.mode_meta_update();
        }
        flow::setup_countdown(self);
        if std::mem::take(&mut self.movie_finished_latch) {
            self.note("MovieFinishedPlaybackMessage (0xF7067BBE): A_GameMovie");
            self.game_actions.push(("A_GameMovie".into(), ActionParam::default()));
        }
        if self.game_mode == 1 {
            let paused = self.simulation && self.game_pause.paused;
            self.playtime.meta_update(paused, playtime::time_base());
        }
        if self.economy.load_due && !self.level_start.set_up {
            let signed_in = crate::game::signin::glue::live_bit(env.ridernet.link());
            let mut store = crate::game::economy::Cx::of(env.values, &*env.ridernet, env.loc);
            crate::game::economy::load(self, env.live_events.0, &mut store, signed_in);
        }
        flow::latches(self, env);
        progression::pending_navigation(self, env);
    }
}
