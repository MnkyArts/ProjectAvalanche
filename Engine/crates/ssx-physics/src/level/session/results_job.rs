use crate::stats::StatsStore;

#[derive(Clone, Debug)]
pub struct ProcessedResults {
    pub request: u32,
    pub track_bonuses: Vec<String>,
    pub stats: StatsStore,
}

#[derive(Clone, Debug, Default)]
pub enum ResultsJob {
    #[default]
    Idle,
    Queued,
    Requested,
    Online,
    Answered(u32),
    Processed(Box<ProcessedResults>),
    Taken,
}

impl ResultsJob {
    pub fn queue(&mut self) {
        if matches!(self, ResultsJob::Idle) {
            *self = ResultsJob::Queued;
        }
    }

    pub fn pass(&mut self, stats: &StatsStore, live: bool) -> bool {
        let request = match self {
            ResultsJob::Queued => {
                *self = if live { ResultsJob::Online } else { ResultsJob::Requested };
                return false;
            }
            ResultsJob::Requested => 2,
            ResultsJob::Answered(result) => *result,
            ResultsJob::Idle | ResultsJob::Online | ResultsJob::Processed(_) | ResultsJob::Taken => return false,
        };
        let processed = ProcessedResults { request, track_bonuses: stats.track_bonuses(), stats: stats.clone() };
        *self = ResultsJob::Processed(Box::new(processed));
        true
    }

    pub fn waits_online(&self) -> bool {
        matches!(self, ResultsJob::Online)
    }

    // PORT(choice): the op runs in the UI's frame (`ssx_ui::game::signin::glue`) and the results object in the
    // session's job pass, so the op's end is handed over and the next pass completes the request; the console ran both
    // in the FE meta manager's job list (0x8241B960), the op's update calling 0x8251D858 in the pass it ended.
    pub fn answer(&mut self, result: u32) {
        if matches!(self, ResultsJob::Online) {
            *self = ResultsJob::Answered(result);
        }
    }

    pub fn pending(&self) -> bool {
        matches!(self, ResultsJob::Queued | ResultsJob::Requested | ResultsJob::Online | ResultsJob::Answered(_))
    }

    pub fn done(&self) -> bool {
        matches!(self, ResultsJob::Processed(_) | ResultsJob::Taken)
    }

    pub fn processed(&self) -> Option<&ProcessedResults> {
        match self {
            ResultsJob::Processed(p) => Some(p),
            _ => None,
        }
    }

    pub fn take_processed(&mut self) -> Option<ProcessedResults> {
        match std::mem::replace(self, ResultsJob::Taken) {
            ResultsJob::Processed(p) => Some(*p),
            other => {
                *self = other;
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssx_lua::game::objectives::fnv1;

    #[test]
    fn the_second_pass_after_the_results_processes_them() {
        let mut job = ResultsJob::default();
        let mut stats = StatsStore::default();
        assert!(!job.pass(&stats, false) && !job.pending(), "no results, nothing to do");
        job.queue();
        assert!(job.pending() && !job.done());
        assert!(!job.pass(&stats, false), "F + 1: the request sent");
        assert!(job.pending());
        stats.award_track_bonus("TrackBonus_12", true);
        assert!(job.pass(&stats, false), "F + 2: the request completed");
        assert!(job.done() && !job.pending());
        stats.award_track_bonus("TrackBonus_1", true);
        assert!(!job.pass(&stats, false), "processed once");
        assert_eq!(job.processed().map(|p| p.track_bonuses.clone()), Some(vec!["TrackBonus_12".to_string()]));
        let p = job.take_processed().expect("processed");
        assert_eq!(p.track_bonuses, ["TrackBonus_12"]);
        assert!(p.stats.awarded(fnv1(b"TrackBonus_12"), 0));
        assert!(!p.stats.awarded(fnv1(b"TrackBonus_1"), 0), "what the pass read, not what came after");
        assert!(job.take_processed().is_none() && job.done());
        job.queue();
        assert!(!job.pending(), "a run's results are processed once");
        assert_eq!(p.request, 2, "the offline request's result");
    }

    #[test]
    fn an_online_request_waits_for_the_ops_end() {
        let mut job = ResultsJob::default();
        let stats = StatsStore::default();
        job.queue();
        assert!(!job.pass(&stats, true) && job.waits_online());
        for _ in 0..5 {
            assert!(!job.pass(&stats, true) && job.pending(), "the op runs");
        }
        job.answer(0);
        assert!(!job.waits_online() && job.pending());
        assert!(job.pass(&stats, true));
        assert_eq!(job.take_processed().map(|p| p.request), Some(0));
        job.answer(1);
        assert!(job.done(), "an answer without a waiting request changes nothing");
    }
}
