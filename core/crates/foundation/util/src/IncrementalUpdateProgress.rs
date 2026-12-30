//! Throttles real local-work counters without estimating compression time.
use crate::GithubReleaseUtil::{FullUpdateProgressEvent, UpdatePreparationPhase};
use crate::OrderedCallbacks::OrderedCallbacks;
use std::sync::Arc;

type Sample = (UpdatePreparationPhase, u64, u64, u128);
type ProgressConsumer = Box<dyn FnMut(Sample) + Send>;

pub(super) struct PreparationProgress {
    reports: OrderedCallbacks<Sample, ProgressConsumer>,
}

impl PreparationProgress {
    /// Shares one ordered progress stream across parallel Host operations.
    pub(super) fn new(events: Arc<dyn Fn(FullUpdateProgressEvent) + Send + Sync>) -> Self {
        let mut latest: Option<Sample> = None;
        let consume: ProgressConsumer = Box::new(move |(phase, completed, total, now)| {
            if let Some((previous_phase, previous, previous_total, at)) = latest {
                if phase == previous_phase && total == previous_total {
                    if completed <= previous || (completed != total && now.saturating_sub(at) < 250)
                    {
                        return;
                    }
                }
            }
            latest = Some((phase, completed, total, now));
            events(FullUpdateProgressEvent::PreparationProgress {
                phase,
                completedBytes: completed,
                totalBytes: total,
            });
        });
        Self {
            reports: OrderedCallbacks::new(consume),
        }
    }

    /// Emits phase transitions and completion immediately, with at most four intermediate events per second.
    pub(super) fn report(&self, phase: UpdatePreparationPhase, completed: u64, total: u64) {
        self.reports.submit((
            phase,
            completed.min(total),
            total,
            operit_host_api::TimeUtils::currentTimeMillisU128(),
        ));
    }
}
