//! Read bounded path acknowledgements without inspecting business traffic.
use super::wire;

pub(super) struct Trace {
    step: u8,
    missing: Option<&'static str>,
}

impl Trace {
    /// Ordinary relay connections never carry ICE negotiation messages.
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            step: if enabled { 0 } else { 8 },
            missing: None,
        }
    }

    /// Observe only the bounded acknowledgement slots of the ICE preamble.
    /// Stop before Link data. Never deserialize descriptions or log arbitrary input.
    pub(super) fn observe(&mut self, caller: bool, bytes: &[u8]) -> Option<(&'static str, bool)> {
        use wire::{IceOutcome as O, PathMessage as P};
        if self.step == 8 {
            return None;
        }
        let n = self.step;
        self.step = 8;
        if n >= 8
            || caller != ((n % 2 == 0) ^ (n >= 4))
            || bytes.len() < 4
            || bytes[..4] != ((bytes.len() - 4) as u32).to_be_bytes()
        {
            return None;
        }
        if n % 4 != 3 {
            if n == 0 && &bytes[4..] == br#"{"type":"offer","description":null}"# {
                self.missing = Some("offerUnavailable");
            }
            if n == 1
                && self.missing.is_none()
                && &bytes[4..] == br#"{"type":"answer","description":null}"#
            {
                self.missing = Some("answerUnavailable");
            }
            self.step = n + 1;
            return None;
        }
        if bytes.len() > 128 {
            return None;
        }
        let outcome = match serde_json::from_slice::<P>(&bytes[4..]).ok()? {
            P::Selected { direct } if n == 3 => {
                return Some((
                    if direct {
                        "direct"
                    } else {
                        self.missing.unwrap_or("legacyRelay")
                    },
                    false,
                ))
            }
            P::Verdict { outcome } => outcome,
            _ => return None,
        };
        if n == 3 && outcome != O::Direct {
            self.step = 4;
        }
        Some((
            match outcome {
                O::Direct => "direct",
                O::OfferUnavailable => "offerUnavailable",
                O::AnswerUnavailable => "answerUnavailable",
                O::InvalidAnswer => "invalidAnswer",
                O::OpenFailed => "openFailed",
                O::OpenTimeout => "openTimeout",
                O::ReceiverFailed => "receiverFailed",
                O::ReceiverTimeout => "receiverTimeout",
            },
            n == 7,
        ))
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;
    use crate::monitor;
    use serde_json::json;
    use wire::{IceOutcome as O, PathMessage as P};

    /// A reverse acknowledgement is delivered by the original caller.
    #[test]
    fn reverse_stats_stop_before_link_frames() {
        let mut trace = Trace::new(true);
        let mut monitor = monitor::Monitor::default();
        monitor.enabled = true;
        let id = monitor.open("group", None, None, "dialIce");
        monitor.connected(id, None, "ice");
        for (caller, outcome) in [(true, O::OpenTimeout), (false, O::Direct)] {
            let frames = [
                P::Offer {
                    description: Some("private".into()),
                },
                P::Answer {
                    description: Some("private".into()),
                },
                P::Verdict { outcome },
                P::Verdict { outcome },
            ];
            for (i, frame) in frames.iter().enumerate() {
                let result = trace.observe(caller ^ (i % 2 == 1), &wire::encode(frame).unwrap());
                assert_eq!(result.is_some(), i == 3);
                if let Some((code, last)) = result {
                    monitor.decision(id, code, last);
                }
            }
        }
        let data = monitor.details();
        assert_eq!(data["paths"], json!({"openTimeout":1,"reverse":1}));
        assert_eq!(data["sessions"][0]["session"]["mode"], "direct");
        assert!(!data.to_string().contains("private"));
        assert_eq!(trace.step, 8);
    }

    /// A legacy peer may decline before either endpoint has usable candidates.
    #[test]
    fn legacy_decline_has_no_second_round() {
        let mut trace = Trace::new(true);
        for (i, frame) in [
            P::Offer {
                description: Some("offer".into()),
            },
            P::Answer { description: None },
            P::Select { direct: false },
            P::Selected { direct: false },
        ]
        .iter()
        .enumerate()
        {
            let decision = trace.observe(i % 2 == 0, &wire::encode(frame).unwrap());
            assert_eq!(decision, (i == 3).then_some(("answerUnavailable", false)));
        }
        assert_eq!(trace.step, 8);
    }

    /// Count one relay decision, but preserve both failure stages.
    #[test]
    fn two_failed_rounds_count_one_relay() {
        let mut monitor = monitor::Monitor::default();
        monitor.enabled = true;
        let id = monitor.open("group", None, None, "dialIce");
        monitor.connected(id, None, "ice");
        monitor.decision(id, "openTimeout", false);
        monitor.decision(id, "receiverFailed", true);
        monitor.decision(id, "direct", true);
        assert_eq!(
            monitor.details()["paths"],
            json!({"openTimeout":1,"receiverFailed":1,"relay":1})
        );
    }
}
