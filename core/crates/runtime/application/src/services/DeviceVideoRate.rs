//! Single-viewer bitrate policy adapted from RustDesk 1.5.3 video_qos.rs.
//! https://github.com/rustdesk/rustdesk/blob/1.5.3/src/server/video_qos.rs
//! Keeps its excess-delay thresholds, confirmation, three-second adjustment
//! interval, dynamic-screen recovery and 150 kbps recovery step. The existing
//! retirement acknowledgements replace TestDelay; they include decoder input
//! consumption and must not be described as network RTT or display latency.
use std::collections::VecDeque;

const ADJUST_MS: u64 = 3000;
const PROBE_MS: u64 = 1000;
const MIN_KBPS: u32 = 256;

struct Probe {
    sequence: u64,
    sent_ms: u64,
    braked: bool,
}

/// Tracks one outstanding delay sample without retaining video payloads.
pub(super) struct VideoRate {
    limit: u32,
    bitrate: u32,
    adjusted_ms: u64,
    next_probe_ms: u64,
    probe: Option<Probe>,
    baseline: Option<u64>,
    baseline_samples: VecDeque<u64>,
    delays: VecDeque<u64>,
    bad_samples: u8,
    frames: VecDeque<u64>,
}

impl VideoRate {
    /// Starts at the requested budget; later feedback can only probe up to this cap.
    pub(super) fn new(limit: u32, now_ms: u64) -> Self {
        Self {
            limit,
            bitrate: limit,
            adjusted_ms: now_ms,
            next_probe_ms: now_ms,
            probe: None,
            baseline: None,
            baseline_samples: VecDeque::new(),
            delays: VecDeque::new(),
            bad_samples: 0,
            frames: VecDeque::new(),
        }
    }

    /// Applies a user cap without erasing congestion history on each feedback message.
    pub(super) fn set_limit(&mut self, limit: u32) {
        self.limit = limit;
        self.bitrate = self.bitrate.min(limit);
    }

    /// Returns the current encoder target in decimal kilobits per second.
    pub(super) fn bitrate(&self) -> u32 {
        self.bitrate
    }

    /// Sizes receiver credits from settled delivery delay rather than accumulated congestion.
    pub(super) fn window_packets(&self, fps: u32) -> usize {
        let budget_ms = self.baseline.unwrap_or(100).saturating_add(80).min(1000);
        ((u64::from(fps) * budget_ms + 999) / 1000).clamp(2, 32) as usize
    }

    /// Marks admitted packets so the probe traverses the same reliable video queue.
    pub(super) fn sent(&mut self, sequence: u64, now_ms: u64) {
        if self.frames.len() == 3 {
            self.frames.pop_front();
        }
        self.frames.push_back(now_ms);
        if self.probe.is_none() && now_ms >= self.next_probe_ms {
            self.probe = Some(Probe {
                sequence,
                sent_ms: now_ms,
                braked: false,
            });
            self.next_probe_ms = now_ms.saturating_add(PROBE_MS);
        }
    }

    /// Uses fresh cumulative progress once; repeated heartbeats cannot mint good samples.
    pub(super) fn acknowledged(&mut self, sequence: u64, now_ms: u64) {
        if !self
            .probe
            .as_ref()
            .is_some_and(|probe| sequence >= probe.sequence)
        {
            self.tick(now_ms);
            return;
        }
        let probe = self.probe.take().expect("acknowledged probe exists");
        // A late reply for an already braked probe must not age the path baseline
        // or charge the same stalled delivery again.
        if probe.braked {
            return;
        }
        let delay = now_ms.saturating_sub(probe.sent_ms);
        self.update_baseline(delay);
        if self.delays.len() == 2 {
            self.delays.pop_front();
        }
        self.delays.push_back(delay);
        if delay.saturating_sub(self.baseline.unwrap_or(delay)) >= 150 {
            self.bad_samples = self.bad_samples.saturating_add(1);
        } else {
            self.bad_samples = 0;
        }
        let excess = self.average_excess();
        if self.bad_samples >= 2 {
            self.reduce(excess, now_ms);
        } else if self.bad_samples == 0
            && excess < 150
            && now_ms.saturating_sub(self.adjusted_ms) >= ADJUST_MS
        {
            // RustDesk only restores quality on a dynamic screen (>2 frames/s).
            let dynamic = self.frames.len() == 3 && now_ms.saturating_sub(self.frames[0]) < 1000;
            if dynamic {
                let percent = if excess < 50 {
                    15
                } else if excess < 100 {
                    10
                } else {
                    5
                };
                let step = (self.bitrate * percent / 100).clamp(1, 150);
                self.bitrate = self.bitrate.saturating_add(step).min(self.limit);
                self.adjusted_ms = now_ms;
            }
        }
    }

    /// Prevents quick input discards from masquerading as healthy decoder delivery.
    pub(super) fn decoder_overload(&mut self, now_ms: u64) {
        self.bad_samples = self.bad_samples.saturating_add(1);
        self.reduce(300, now_ms);
    }

    /// Brakes an outstanding probe at the second one-second tick beyond two seconds.
    pub(super) fn tick(&mut self, now_ms: u64) {
        let Some(probe) = self.probe.as_ref() else {
            return;
        };
        let elapsed = now_ms.saturating_sub(probe.sent_ms);
        if elapsed < 4000 {
            return;
        }
        let excess = elapsed.saturating_sub(self.baseline.unwrap_or(0));
        if self.reduce(excess, now_ms) {
            self.probe
                .as_mut()
                .expect("outstanding probe exists")
                .braked = true;
        }
    }

    /// Applies RustDesk's confirmed-delay severity steps with its adjustment cooldown.
    fn reduce(&mut self, excess: u64, now_ms: u64) -> bool {
        if now_ms.saturating_sub(self.adjusted_ms) < ADJUST_MS {
            return false;
        }
        let confirmed = self.bad_samples >= 3;
        let percent = if excess < 200 {
            95
        } else if excess < 300 {
            90
        } else if excess < 500 {
            if confirmed { 70 } else { 85 }
        } else if confirmed {
            50
        } else {
            80
        };
        self.bitrate = (self.bitrate * percent / 100).max(MIN_KBPS).min(self.limit);
        self.adjusted_ms = now_ms;
        true
    }

    /// Removes the path baseline from the last two fresh delay measurements.
    fn average_excess(&self) -> u64 {
        if self.delays.is_empty() {
            return 150;
        }
        (self.delays.iter().sum::<u64>() / self.delays.len() as u64)
            .saturating_sub(self.baseline.unwrap_or(0))
    }

    /// Ages the baseline over 20 fresh replies without absorbing a steadily growing queue.
    fn update_baseline(&mut self, delay: u64) {
        if self.baseline_samples.len() == 20 {
            self.baseline_samples.pop_front();
        }
        self.baseline_samples.push_back(delay);
        let base = self.baseline.unwrap_or(delay).min(delay);
        self.baseline = Some(base);
        if self.baseline_samples.len() < 20 {
            return;
        }
        let older = *self
            .baseline_samples
            .iter()
            .take(10)
            .min()
            .expect("ten older samples");
        let recent = *self
            .baseline_samples
            .iter()
            .skip(10)
            .min()
            .expect("ten recent samples");
        if recent > older.saturating_add(10) {
            return;
        }
        let rise = older.min(recent).saturating_sub(base);
        if rise > 0 {
            self.baseline = Some(base + (rise / 2).clamp(1, 50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends a probe amid active video and acknowledges it using one source clock.
    fn reply(rate: &mut VideoRate, sequence: u64, sent: u64, delay: u64) {
        rate.sent(sequence, sent);
        rate.sent(sequence + 1, sent + 10);
        rate.sent(sequence + 2, sent + 20);
        rate.acknowledged(sequence + 2, sent + delay);
    }

    /// High path latency alone and isolated spikes do not reduce the encoder target.
    #[test]
    fn baseline_and_jitter_do_not_masquerade_as_congestion() {
        let mut rate = VideoRate::new(4000, 0);
        for i in 0..30 {
            reply(
                &mut rate,
                i * 3 + 1,
                i * 2000,
                if i % 3 == 1 { 900 } else { 400 },
            );
        }
        assert_eq!(rate.bitrate(), 4000);
        assert_eq!(rate.baseline, Some(400));
    }

    /// Two elevated replies confirm a cut, later severe congestion cuts harder after cooldown.
    #[test]
    fn confirmed_congestion_reduces_bitrate_without_heartbeat_resets() {
        let mut rate = VideoRate::new(8000, 0);
        reply(&mut rate, 1, 0, 30);
        reply(&mut rate, 4, 1000, 600);
        assert_eq!(rate.bitrate(), 8000);
        reply(&mut rate, 7, 3000, 600);
        assert_eq!(rate.bitrate(), 6400);
        rate.set_limit(8000);
        reply(&mut rate, 10, 4000, 600);
        assert_eq!(rate.bitrate(), 6400);
        reply(&mut rate, 13, 6000, 600);
        assert_eq!(rate.bitrate(), 3200);
    }

    /// Quality restores slowly during motion and stays below the user's selected cap.
    #[test]
    fn recovery_uses_upstream_step_and_respects_manual_cap_changes() {
        let mut rate = VideoRate::new(4000, 0);
        reply(&mut rate, 1, 0, 30);
        reply(&mut rate, 4, 1000, 600);
        reply(&mut rate, 7, 3000, 600);
        assert_eq!(rate.bitrate(), 3200);
        reply(&mut rate, 10, 5000, 30);
        reply(&mut rate, 13, 7000, 30);
        assert_eq!(rate.bitrate(), 3350);
        rate.set_limit(3300);
        assert_eq!(rate.bitrate(), 3300);
        rate.set_limit(3400);
        reply(&mut rate, 16, 11000, 30);
        assert_eq!(rate.bitrate(), 3400);
    }

    /// An idle desktop and duplicate progress cannot trigger reductions or recovery.
    #[test]
    fn idle_and_duplicate_acks_do_not_create_capacity_measurements() {
        let mut rate = VideoRate::new(4000, 0);
        reply(&mut rate, 1, 0, 30);
        reply(&mut rate, 4, 1000, 600);
        reply(&mut rate, 7, 3000, 600);
        for now in 4000..20000 {
            rate.acknowledged(9, now);
        }
        assert_eq!(rate.bitrate(), 3200);
        rate.sent(10, 20000);
        rate.acknowledged(10, 20030);
        rate.sent(11, 24000);
        rate.acknowledged(11, 24030);
        assert_eq!(rate.bitrate(), 3200);
    }

    /// Lost progress brakes while retaining credits; its late reply is not charged twice.
    #[test]
    fn stalled_probe_brakes_and_late_reply_does_not_age_baseline() {
        let mut rate = VideoRate::new(4000, 0);
        reply(&mut rate, 1, 0, 40);
        rate.sent(4, 1000);
        rate.tick(4999);
        assert_eq!(rate.bitrate(), 4000);
        rate.tick(5000);
        assert_eq!(rate.bitrate(), 3200);
        rate.acknowledged(4, 8200);
        assert_eq!(rate.bitrate(), 3200);
        assert_eq!(rate.baseline, Some(40));
        rate.tick(20000);
        assert_eq!(rate.bitrate(), 3200);
    }

    /// Repeated overload cannot cross the host contract's minimum accepted bitrate.
    #[test]
    fn sustained_overload_is_bounded() {
        let mut rate = VideoRate::new(500, 0);
        reply(&mut rate, 1, 0, 30);
        for i in 1..12 {
            reply(&mut rate, i * 3 + 1, i * 4000, 1200);
        }
        assert_eq!(rate.bitrate(), MIN_KBPS);
    }

    /// Fresh settled routes can age an old minimum, while a rising queue cannot.
    #[test]
    fn baseline_expires_only_after_fresh_settled_samples() {
        let mut rate = VideoRate::new(4000, 0);
        rate.update_baseline(20);
        for i in 1..40 {
            rate.update_baseline(20 + i * 20);
        }
        assert_eq!(rate.baseline, Some(20));
        for _ in 0..40 {
            rate.update_baseline(500);
        }
        assert!(rate.baseline.unwrap() > 400);
    }
}
