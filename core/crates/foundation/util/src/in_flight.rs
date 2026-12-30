//! Per-key ownership shared by download requests and private staging files.
use arc_swap::ArcSwap;
use im::HashMap;
use tokio::sync::watch;

/// Snapshots share unchanged branches. A claim never scans unrelated keys.
#[derive(Default)]
pub struct InFlight(ArcSwap<HashMap<String, watch::Sender<()>>>);

pub struct Claim<'a> {
    registry: &'a InFlight,
    key: String,
}

impl InFlight {
    /// Report whether a writer currently owns this path.
    pub fn contains(&self, key: &str) -> bool {
        self.0.load().contains_key(key)
    }

    /// Claim a free key or subscribe to the exact owner that won the race.
    pub fn claim(&self, key: &str) -> Result<Claim<'_>, watch::Receiver<()>> {
        let (sender, _) = watch::channel(());
        let previous = self.0.rcu(|current| {
            if current.contains_key(key) {
                return current.clone();
            }
            std::sync::Arc::new(current.update(key.to_owned(), sender.clone()))
        });
        match previous.get(key) {
            Some(owner) => Err(owner.subscribe()),
            None => Ok(Claim { registry: self, key: key.to_owned() }),
        }
    }
}

impl Claim<'_> {
    /// Return the exact key registered by this claim.
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl Drop for Claim<'_> {
    /// Removing the sender wakes subscribers on success, error or cancellation.
    fn drop(&mut self) {
        self.registry.0.rcu(|current| current.without(&self.key));
    }
}
