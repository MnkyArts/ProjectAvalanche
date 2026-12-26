use super::*;

pub const SIM_ID_FIELD: &str = "best_sim_content_id";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventOutcome {
    pub event: u32,
    pub rider: u32,
    pub failed: bool,
    pub value: u32,
    pub place: u32,
    pub bot_scores: Vec<u32>,
    pub leaderboard: Vec<u32>,
    pub rewinds: u32,
    pub splits: [u32; 4],
    pub track_bonuses: Vec<String>,
    pub places_passed: u32,
    pub geotag_credits: i64,
    pub event_id: Option<ssx_content::ContentId>,
    pub sim_content_id: Option<String>,
    pub rival: Option<RivalChallenge>,
    pub results_time: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RivalChallenge {
    pub target: u32,
    pub reward: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResultReport {
    pub success: bool,
    pub medal: Option<Medal>,
    pub reward: i64,
    pub bonus: i64,
    pub leaderboard: i64,
    pub total: i64,
    pub level: (i64, i64),
    pub notices: Vec<Notice>,
    pub best_not_kept: Option<BestNotKept>,
    pub keep_ghost: bool,
    pub rival_beaten: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BestNotKept {
    NoEventId,
    ModStateFull,
}

pub fn campaign_success(rule: &EventRule, o: &EventOutcome) -> bool {
    let wt = ssx_rules::results::WorldTourRule { event_type: rule.event_type, places: rule.places, goal: rule.goal };
    wt.won(o.value, o.place, o.failed, &o.bot_scores)
}

pub fn leaderboard_rank(ascending: bool, value: u32, rows: &[u32]) -> usize {
    ssx_rules::results::explore_rank(ascending, value, rows)
}

pub fn is_better(ascending: bool, new: u32, old: u32) -> bool {
    if new == u32::MAX {
        return false;
    }
    if old == u32::MAX {
        return true;
    }
    if ascending { new < old } else { new > old }
}

impl Profile {
    pub fn apply_result(&mut self, rules: &Rules, o: &EventOutcome) -> ResultReport {
        let mut r = ResultReport::default();
        let Some(rule) = rules.event(o.event).cloned() else { return r };
        let had_record = self.explore_scores.contains_key(&o.event);
        match rule.drop_type {
            DropType::Campaign => {
                r.success = campaign_success(&rule, o);
                if r.success && !o.failed {
                    r.reward = rule.reward;
                    if self.drop_state(o.event) == DropState::Completed {
                        r.reward = r.reward.min(CAMPAIGN_REPLAY_CAP);
                    }
                }
                let c = self.drop_counts.entry(o.event).or_default();
                if r.success {
                    c.completions += 1;
                    self.record_drop_stats(rules, o.event, Some((o.rider, o.rewinds)));
                } else {
                    c.failures += 1
                }
                self.globe_last_drop = o.event;
                if r.success && self.drop_state(o.event) == DropState::Unlocked {
                    r.notices = self.complete_campaign_drop(rules, o.event);
                }
                let mut movies = Vec::new();
                self.fire_movies(o.event, Some(r.success), &mut movies);
                r.notices.extend(movies);
            }
            DropType::Explore if !o.failed => {
                if rule.event_type == 3 {
                    r.success = true;
                } else {
                    let rank = leaderboard_rank(rule.ascending(), o.value, &o.leaderboard);
                    r.medal = Medal::from_rank(rank);
                    r.success = r.medal.is_some();
                    if let Some(m) = r.medal {
                        if self.stats.writeable {
                            let counts = self.medals.entry(o.event).or_default();
                            for (k, c) in counts.iter_mut().enumerate() {
                                *c += u32::from(k <= m as usize);
                            }
                        }
                        let tier = rules.explore_rewards.get(rule.reward.clamp(0, 4) as usize);
                        r.reward = tier.map_or(0, |t| t[m as usize]);
                    }
                }
            }
            _ => {}
        }
        if !o.failed {
            let mut paid: Vec<i64> =
                o.track_bonuses.iter().filter_map(|b| rules.track_bonuses.get(b).copied()).collect();
            paid.sort_by(|a, b| b.cmp(a));
            // PORT(choice): the payout's sums are 64-bit and saturate (a package's rewards, a hand-made track bonus):
            // no add of them overflows, and the balance takes the total whole (no credit cap). The console's are
            // 32-bit words (`Results_BonusCredits` 0x825195A0: `add` / `add.` at 0x8251A2B4 / 0x8251A2B8, the total a
            // word stored at 0x8251A2F0), which its 32-bit data never takes past 2³¹ − 1.
            r.bonus = paid.iter().take(PAID_TRACK_BONUSES).fold(0i64, |sum, &b| sum.saturating_add(b));
            if !had_record {
                r.bonus = r.bonus.saturating_add(FIRST_RUN_BONUS);
            } else if rules.track_bonuses.is_empty() {
                r.bonus = r.bonus.saturating_add(REPEAT_BONUS);
            }
            r.bonus = r.bonus.saturating_add(o.geotag_credits);
            if let Some(c) = o.rival
                && is_better(rule.ascending(), o.value, c.target)
            {
                r.rival_beaten = true;
                r.bonus = r.bonus.saturating_add(c.reward);
            }
            if rule.drop_type != DropType::Campaign {
                let per = rules.explore_rewards.get(rule.reward.clamp(0, 4) as usize).map_or(0, |t| t[3]);
                r.leaderboard = per.saturating_mul(i64::from(o.places_passed));
            }
        }
        r.total = r.reward.saturating_add(r.bonus).saturating_add(r.leaderboard);
        if !o.failed && o.geotag_credits > 0 {
            self.add_credits(-o.geotag_credits, true);
        }
        self.add_credits(r.total, true);
        let stats = self.riders.entry(o.rider).or_default();
        let before = update_rider_level(&mut stats.clone(), &rules.level_thresholds, &rules.level_prices).0;
        stats.money_earned = stats.money_earned.saturating_add(r.total);
        r.level = update_rider_level(stats, &rules.level_thresholds, &rules.level_prices);
        if r.level.0 > before {
            r.notices.push(Notice::LevelUp { rider: o.rider, level: r.level.0 });
        }
        let (kept, refused) = self.record_score(&rule, o);
        r.best_not_kept = refused;
        r.keep_ghost = rule.ghost_drop && kept;
        r
    }

    fn record_sim_id(&mut self, o: &EventOutcome) -> Result<(), BestNotKept> {
        use ssx_content::profile_state::StateValue;
        match (&o.event_id, &o.sim_content_id) {
            (Some(id), Some(hex)) => {
                if self.mod_state.set(id, SIM_ID_FIELD, StateValue::Text(hex.clone())) {
                    Ok(())
                } else {
                    Err(BestNotKept::ModStateFull)
                }
            }
            (None, Some(_)) => Err(BestNotKept::NoEventId),
            (Some(id), None) => {
                if let Some(e) = self.mod_state.entries.get_mut(id) {
                    e.remove(SIM_ID_FIELD);
                    if e.is_empty() {
                        self.mod_state.entries.remove(id);
                    }
                }
                Ok(())
            }
            (None, None) => Ok(()),
        }
    }

    fn record_score(&mut self, rule: &EventRule, o: &EventOutcome) -> (bool, Option<BestNotKept>) {
        use std::collections::btree_map::Entry;
        let best = self.explore_scores.get(&o.event).map_or(u32::MAX, |r| r.score);
        let survive = matches!(rule.event_type, 3 | 4);
        let better = is_better(rule.ascending(), o.value, best) && (survive || !o.failed);
        let refused = if better { self.record_sim_id(o).err() } else { None };
        let kept = better && refused.is_none();
        if kept {
            let row = self.explore_scores.entry(o.event).or_default();
            row.score = o.value;
            row.splits = o.splits;
            row.score_modified = o.results_time.unwrap_or(SCORE_MODIFIED_OFFLINE);
        }
        let row = match self.explore_scores.entry(o.event) {
            Entry::Vacant(v) => v.insert(ExploreScore {
                score: u32::MAX,
                splits: [u32::MAX, UNWRITTEN, UNWRITTEN, UNWRITTEN],
                attempts: 1,
                score_modified: UNWRITTEN,
                ..Default::default()
            }),
            Entry::Occupied(e) => {
                let row = e.into_mut();
                if o.rewinds < row.rewinds {
                    row.rewinds = o.rewinds;
                }
                row
            }
        };
        if row.attempts != COUNT_CAP {
            row.attempts = row.attempts.wrapping_add(1);
        }
        if o.failed && row.deaths != COUNT_CAP {
            row.deaths = row.deaths.wrapping_add(1);
        }
        (kept, refused)
    }
}
