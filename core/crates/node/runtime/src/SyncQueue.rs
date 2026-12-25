//! One serial execution slot per peer. An active pass can cover queued handoffs.
use tokio::sync::{watch, Mutex, MutexGuard};

#[derive(Clone, Copy)]
pub(super) enum Trigger {
    Background,
    Peer,
    Handoff,
    PeerHandoff,
    #[cfg(test)]
    Direct,
}

impl Trigger {
    /// Only explicit requests bypass the idle digest probe.
    pub(super) fn forced(self) -> bool {
        !matches!(self, Self::Background | Self::Peer)
    }

    /// Preserve existing diagnostic labels independently of scheduling decisions.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Background => "change_gate",
            Self::Peer => "peer_request",
            Self::Handoff => "route_change_metadata",
            Self::PeerHandoff => "peer_request_force",
            #[cfg(test)]
            Self::Direct => "direct_request",
        }
    }
}

#[derive(Default)]
pub(super) struct PeerQueue {
    verified: Mutex<u64>,
    requests: watch::Sender<u64>,
}

pub(super) struct Turn<'a> {
    queue: &'a PeerQueue,
    verified: MutexGuard<'a, u64>,
    // Dropping a cancelled or timed-out request releases its priority immediately.
    _handoff: Option<watch::Receiver<u64>>,
}

impl PeerQueue {
    /// Register before queuing so an in-flight exchange sees the demand at its next page.
    pub(super) async fn enter(&self, trigger: Trigger) -> Option<Turn<'_>> {
        let handoff = matches!(trigger, Trigger::Handoff | Trigger::PeerHandoff);
        let mut ticket = 0;
        let request = handoff.then(|| {
            let receiver = self.requests.subscribe();
            self.requests.send_modify(|next| {
                *next += 1;
                ticket = *next;
            });
            receiver
        });
        loop {
            let verified = self.verified.lock().await;
            if handoff {
                if ticket <= *verified {
                    return None;
                }
            } else if self.requests.receiver_count() != 0 {
                drop(verified);
                self.requests.closed().await;
                continue;
            }
            return Some(Turn {
                queue: self,
                verified,
                _handoff: request,
            });
        }
    }
}

impl Turn<'_> {
    /// Capture demand before reading either endpoint, never after verification.
    pub(super) fn boundary(&self) -> u64 {
        *self.queue.requests.borrow()
    }

    /// Give metadata precedence over deferred file bodies while a handoff is waiting.
    pub(super) fn urgent(&self) -> bool {
        self.queue.requests.receiver_count() != 0
    }

    /// Only an exchange verified by both peers may satisfy queued requests.
    pub(super) fn complete(&mut self, boundary: u64) {
        *self.verified = boundary;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Queue background work first; a newer handoff must take the next turn.
    #[tokio::test]
    async fn handoff_precedes_a_queued_background_pass() {
        let queue = PeerQueue::default();
        let active = queue.enter(Trigger::Background).await.unwrap();
        let background = queue.enter(Trigger::Peer);
        let handoff = queue.enter(Trigger::Handoff);
        tokio::pin!(background, handoff);
        tokio::select! {
            biased;
            _ = &mut background => panic!("overlapping background pass"),
            _ = &mut handoff => panic!("overlapping handoff"),
            _ = std::future::ready(()) => {}
        }
        assert!(active.urgent());
        drop(active);
        tokio::select! {
            biased;
            _ = &mut background => panic!("priority inversion"),
            turn = &mut handoff => assert!(turn.unwrap().urgent()),
        }
        assert!(background.await.is_some());
    }

    /// Only requests captured before the verified boundary share its completion.
    #[tokio::test]
    async fn verified_pass_covers_waiting_handoff_and_cancellation_releases_priority() {
        let queue = PeerQueue::default();
        let mut active = queue.enter(Trigger::Background).await.unwrap();
        tokio::select! {
            biased;
            _ = queue.enter(Trigger::Handoff) => panic!("overlap"),
            _ = std::future::ready(()) => {}
        }
        assert!(!active.urgent());
        let waiting = queue.enter(Trigger::PeerHandoff);
        tokio::pin!(waiting);
        tokio::select! {
            biased;
            _ = &mut waiting => panic!("overlap"),
            _ = std::future::ready(()) => {}
        }
        assert!(active.urgent());
        active.complete(active.boundary());
        drop(active);
        assert!(waiting.await.is_none());
        assert!(queue.enter(Trigger::Handoff).await.is_some());
    }
}
