use super::*;

impl EventManager {
    pub fn update(&mut self, timer: &mut crate::death::DeathTimer, i: &EventInputs) -> EventUpdate {
        self.update_with(timer, i, i.dt_s)
    }

    pub fn update_paused(&mut self, timer: &mut crate::death::DeathTimer, i: &EventInputs) -> EventUpdate {
        self.update_with(timer, i, crate::session::LOOP_STEP_S)
    }

    pub(super) fn update_with(
        &mut self,
        timer: &mut crate::death::DeathTimer,
        i: &EventInputs,
        widget_dt_s: f32,
    ) -> EventUpdate {
        use crate::death::DeathTimerEvent;
        let mut out = EventUpdate::default();
        self.feed_racer_points(i);
        if let Some(result) = self.round_over
            && self.result.is_none()
            && self.on_at_round_end()
        {
            self.end_at_limit(i, &mut out, !result);
            (self.request_loop_to_top, self.waiting) = (false, false);
        }
        if self.state == EventState::Running {
            self.heat_clock.advance(i.dt_s);
        }
        match self.state {
            EventState::Running if !self.waiting => {
                self.clock.advance(i.dt_s);
                if i.rewinding && !timer.rewinding {
                    self.rewinds += 1;
                }
                // PORT(choice): a held speed's execution (`rewinds.heldSpeed` ≠ 1) counts in the death timer's
                // rewind time as the game's steps it went back over (`RewindManager::held_steps`): that time is put
                // back on the timer when the rewind ends (0x824C5B0C…) and held against the time since the death for
                // the hint and the way out of it (0x824C5B88…0x824C5C04, `RewoundOutOfDeath`), so it follows how far
                // back the rider is. The event clock above (`EventClock_Advance` 0x82542AC8, the time the player sees
                // and the ghosts' feed) keeps the game's count per execution. The game steps 2 ticks a held
                // execution: a weight of 1.
                let ev = timer.update(i.dt_s * i.rewind_held.unwrap_or(1.0), i.rewinding, i.janked);
                out.timer = Some(ev);
                if ev == DeathTimerEvent::EventEnds {
                    self.end_on_death(timer, i, &mut out);
                }
                if std::mem::take(&mut self.time_up) && self.result.is_none() {
                    self.end_by_time(i, &mut out);
                }
                if !i.rewinding {
                    self.progress_and_finish(i, &mut out);
                }
                self.hud_feed.fed(self.state);
            }
            EventState::DelayedFinish => {
                let ev = timer.countdown(i.dt_s);
                out.timer = Some(ev);
                if ev == DeathTimerEvent::EventEnds {
                    self.end_on_death(timer, i, &mut out);
                }
                self.hud_feed.fed(self.state);
                self.after_finish(i, &mut out);
            }
            EventState::Finished | EventState::LoopOutro => {
                self.hud_feed.fed(self.state);
                self.after_finish(i, &mut out);
            }
            _ => {}
        }
        if !self.waiting {
            self.ghost_clock.advance(i.dt_s);
            out.ghost_clock_ms = Some(self.ghost_clock.ms());
        }
        if self.finish_message.as_mut().is_some_and(|m| m.update(widget_dt_s)) {
            self.finish_message = None;
        }
        out.hint = std::mem::take(&mut timer.ui);
        out
    }

    fn feed_racer_points(&mut self, i: &EventInputs) {
        for (k, r) in i.racers.iter().map_while(Option::as_ref).enumerate() {
            if self.racers.len() <= k {
                self.racers.push(RacerProgress::default());
            }
            self.racers[k].points = r.points;
        }
    }

    pub(super) fn progress_and_finish(&mut self, i: &EventInputs, out: &mut EventUpdate) {
        if let Some(c) = self.setup.course {
            let k = c.split_index(i.player_y);
            self.progress = c.progress(i.player_y);
            if self.split < k {
                self.split = k;
                let ms = self.clock.ms();
                self.split_times.push((k, ms));
                out.split = Some((k, ms));
                let race = matches!(self.setup.event_type, Some(EventType::RaceGhosts | EventType::RaceBots));
                if race && k >= 1 && !self.setup.global_event {
                    self.race_split_gap(i, c.start_y, ms);
                }
            }
        }
        let ms = self.clock.ms();
        let course = self.setup.course;
        for (r, p) in i.racers.iter().map_while(Option::as_ref).zip(&mut self.racers) {
            if p.finish_ms.is_some() {
                continue;
            }
            p.clock_ms = ms;
            if let (Some(c), Some(y)) = (course, r.y) {
                p.progress = c.progress(y);
                let k = c.split_index(y);
                if p.split < k {
                    p.split = k;
                    if let Some(at) = usize::try_from(k).ok().and_then(|k| p.split_ms.get_mut(k)) {
                        *at = ms;
                    }
                }
                p.descent = course_descent(&c, y);
                p.descent_lead = p.descent - course_descent(&c, i.player_y);
            }
            if r.touching_end {
                p.finish_ms = Some(ms);
            }
        }
        if (i.health > 0.0 && i.touching_end) || self.crossed_finish_line {
            self.crossed_finish_line = false;
            self.clock.stop();
            self.heat_clock.stop();
            self.finish_ms = Some(self.clock.ms());
            out.crossed = true;
            if self.setup.delayed_finish {
                self.state = EventState::DelayedFinish;
                self.saved_rewind_enabled = Some(i.rewind_enabled);
                out.rewind_enabled = Some(false);
                self.built = Some(self.build_result(i, false));
            } else {
                self.finish_track();
                out.finished = true;
            }
        }
    }

    fn race_split_gap(&mut self, i: &EventInputs, start: f32, ms: u32) {
        let mut low = None::<f32>;
        for y in i.racers.iter().map_while(Option::as_ref).filter_map(|r| r.y) {
            if y < low.unwrap_or(f32::MAX) {
                low = Some(y);
            }
        }
        let Some(low) = low else { return };
        let (ahead, gap) = split_gap(ms as f32, start, i.player_y, low);
        self.split_gap = if ahead { -gap } else { gap };
    }

    pub(super) fn finish_track(&mut self) {
        self.finish_message = Some(FinishMessage::default());
        self.track_finished = true;
        self.state = EventState::Finished;
        self.clock.stop();
        self.heat_clock.stop();
    }

    pub(super) fn after_finish(&mut self, i: &EventInputs, out: &mut EventUpdate) {
        if !i.allow_race_end {
            return;
        }
        if self.state == EventState::DelayedFinish {
            self.finish_track();
            out.finished = true;
            out.rewind_enabled = self.saved_rewind_enabled.take();
            return;
        }
        if self.finish_message.is_some() {
            return;
        }
        if !self.loops_after_finish() {
            self.allow_outro = true;
            self.state = EventState::Results;
            self.result = Some(self.build_result(i, false));
            out.results = true;
            return;
        }
        match self.state {
            EventState::Finished => {
                self.allow_outro = true;
                if i.nis_outro_active {
                    self.allow_outro = false;
                    self.state = EventState::LoopOutro;
                }
            }
            EventState::LoopOutro if !i.nis_outro_active => self.count_loop(out),
            _ => {}
        }
    }

    pub fn loops_after_finish(&self) -> bool {
        self.setup.event_type == Some(EventType::SurviveToDeath) || self.setup.free_ride
    }

    fn count_loop(&mut self, out: &mut EventUpdate) {
        self.loops += 1;
        self.waiting = true;
        self.state = EventState::LoopRestart;
        self.request_loop_to_top = true;
        self.nis_short = true;
        out.looped = true;
    }

    pub(super) fn end_by_time(&mut self, i: &EventInputs, out: &mut EventUpdate) {
        self.end_at_limit(i, out, !self.setup.time_up_result);
    }

    fn end_at_limit(&mut self, i: &EventInputs, out: &mut EventUpdate, failed: bool) {
        self.state = if failed { EventState::Idle } else { EventState::Results };
        if failed {
            self.clock.stop();
            self.heat_clock.stop();
        }
        self.result = Some(self.build_result(i, failed));
        out.results = true;
    }

    fn on_at_round_end(&self) -> bool {
        match self.state {
            EventState::Running => true,
            EventState::Finished | EventState::LoopOutro | EventState::LoopRestart => self.loops_after_finish(),
            EventState::Idle | EventState::DelayedFinish | EventState::Results => false,
        }
    }

    pub(super) fn end_on_death(
        &mut self,
        timer: &mut crate::death::DeathTimer,
        i: &EventInputs,
        out: &mut EventUpdate,
    ) {
        let survive = self.setup.event_type == Some(EventType::SurviveToDeath);
        self.state = if survive { EventState::Results } else { EventState::Idle };
        if !survive {
            self.clock.stop();
            self.heat_clock.stop();
            timer.end_failed();
        }
        self.result = Some(self.build_result(i, !survive));
        out.results = true;
    }

    pub fn descent_mm(&self, descent: f32) -> u32 {
        let own = (descent * 1000.0) as i64 as u32;
        let course = self.setup.course.map_or(0, |c| ((c.start_y - c.end_y) * 1000.0) as i32 as i64);
        ((course * i64::from(self.loops)) as u32).wrapping_add(own)
    }

    pub fn run_value(&self, drop_type: i32, points: f32, descent: f32, player_y: f32) -> u32 {
        match drop_type {
            0..=2 => points as i64 as u32,
            3 | 4 => self.descent_mm(descent),
            5..=7 if race_share(self.score_heights(), player_y) > 0.0 => self.clock.ms(),
            5..=7 => RACE_VALUE_NOT_STARTED,
            _ => 0,
        }
    }

    pub fn score_heights(&self) -> Course {
        self.setup.course.unwrap_or(Course { start_y: self.setup.start_y, end_y: 0.0 })
    }

    pub fn explore_splits(&self) -> Option<[u32; 4]> {
        let r = self.result.as_ref()?;
        let [x, y, z] = self.end_position.map(f32::to_bits);
        Some([r.loops, x, y, z])
    }

    pub(super) fn build_result(&mut self, i: &EventInputs, failed: bool) -> EventResult {
        self.end_position = i.last_safe_ground;
        let (points, time_ms) = (i.points as i64 as u32, self.clock.ms());
        let (points, time_ms) = if failed { (points, time_ms) } else { (result_word(points), result_word(time_ms)) };
        let heat_ms = if failed { 0 } else { result_word(self.heat_clock.ms()) };
        let descent_mm = self.descent_mm(i.descent);
        let value = match self.setup.event_type {
            Some(t) if t.is_race() => time_ms,
            Some(t) if t.is_trick() => points,
            _ => descent_mm,
        };
        let ascending = self.setup.event_type.is_some_and(EventType::ranks_ascending);
        let mut racers = if failed || self.racers.is_empty() {
            Vec::new()
        } else {
            let trick = self.setup.event_type.is_some_and(EventType::is_trick);
            let projected = |v: u32, progress: f32| v.wrapping_add(((1.0 - progress) * v as f32) as u32);
            self.racers
                .iter()
                .map(|r| match (trick, r.finish_ms) {
                    (false, Some(t)) => t,
                    (false, None) => projected(time_ms, r.progress),
                    (true, Some(_)) => r.points.max(0.0) as u32,
                    (true, None) => projected(r.points.max(0.0) as u32, r.progress),
                })
                .collect()
        };
        if ascending {
            racers.sort_unstable();
        } else {
            racers.sort_unstable_by(|a, b| b.cmp(a));
        }
        let Ranking { rivals, rank, medal, place } = self.setup.rank(value, failed, racers);
        EventResult {
            event_type: self.setup.event_type,
            points,
            time_ms,
            descent_mm,
            heat_ms,
            rewinds: self.rewinds,
            loops: self.loops,
            failed,
            value,
            rivals,
            rank,
            medal,
            place,
            geotag_credits: i.geotag_credits,
            geotag_count: i.geotag_count,
        }
    }
}

pub(super) fn result_word(word: u32) -> u32 {
    if word > 0x7FFF_FFFF && word != u32::MAX { 0x7FFF_FFFF } else { word }
}

pub(super) const RACE_VALUE_NOT_STARTED: u32 = 360_000;

pub(super) fn race_share(c: Course, y: f32) -> f32 {
    let r = course_descent(&c, y) / (c.start_y - c.end_y);
    let r = if -r >= 0.0 { 0.0 } else { r };
    if 1.0 - r >= 0.0 { r } else { 1.0 }
}

pub(super) fn course_descent(c: &Course, y: f32) -> f32 {
    let length = c.start_y - c.end_y;
    let d = c.start_y - y;
    let d = if -d >= 0.0 { 0.0 } else { d };
    if length - d >= 0.0 { d } else { length }
}
