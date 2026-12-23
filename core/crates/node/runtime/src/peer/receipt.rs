//! Lossless receipt deltas at the two ends of a routed synchronization call.
//! Bases are compression dictionaries only: never use them to decide what was applied.
use super::*;
use operit_link::{fromCoreValue, toCoreValue};
use operit_store::{SyncOperationStore::SyncReceipt, Transaction::digest};

type Route = RoutedCoreRequest<CoreCallRequest>;
type Result<T> = std::result::Result<T, CoreLinkError>;

/// Reject invalid deltas before they can reach export planning or consistency repair.
fn invalid(error: impl std::fmt::Display) -> CoreLinkError {
    CoreLinkError::new("PEER_SYNC_RECEIPT_INVALID", error.to_string())
}

struct Base {
    hash: String,
    receipt: SyncReceipt,
}

impl Base {
    /// Hash the same validated, ordered ranges on both endpoints, independent of the carrier.
    fn new(receipt: SyncReceipt) -> Result<Arc<Self>> {
        receipt.validate().map_err(invalid)?;
        let hash = digest(&receipt).map_err(invalid)?;
        Ok(Arc::new(Self { hash, receipt }))
    }
}

/// Each changed origin replaces its entire interval list. Null removes the origin;
/// an absent key keeps the base entry. This preserves gaps, rollback and retirement.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Patch {
    base: Option<String>,
    hash: String,
    changes: BTreeMap<String, Option<Vec<[i64; 2]>>>,
}

impl Patch {
    /// Send a snapshot relative to the empty map when establishing a shared dictionary.
    fn between(base: Option<&Base>, current: &Base) -> Self {
        let mut changes = BTreeMap::new();
        let ranges = &current.receipt.ranges;
        for (origin, intervals) in ranges {
            if base.and_then(|b| b.receipt.ranges.get(origin)) != Some(intervals) {
                changes.insert(origin.clone(), Some(intervals.clone()));
            }
        }
        if let Some(old) = base {
            for origin in old.receipt.ranges.keys().filter(|key| !ranges.contains_key(*key)) {
                changes.insert(origin.clone(), None);
            }
        }
        Self {
            base: base.map(|b| b.hash.clone()),
            hash: current.hash.clone(),
            changes,
        }
    }

    /// Require both the exact referenced base and the exact reconstructed receipt.
    fn apply(self, cached: Option<&Base>) -> Result<Arc<Base>> {
        let mut receipt = match self.base {
            None => SyncReceipt::default(),
            Some(hash) => cached
                .filter(|b| b.hash == hash)
                .ok_or_else(|| invalid("Receipt base mismatch"))?
                .receipt
                .clone(),
        };
        for (origin, intervals) in self.changes {
            match intervals {
                Some(value) => {
                    receipt.ranges.insert(origin, value);
                }
                None => {
                    receipt.ranges.remove(&origin);
                }
            }
        }
        let current = Base::new(receipt)?;
        if current.hash != self.hash {
            return Err(invalid("Receipt digest mismatch"));
        }
        Ok(current)
    }
}

/// Keep exactly one clock and one export cursor per ordered pair in the current Space.
#[derive(Default)]
pub(super) struct Channels {
    peers: Mutex<BTreeMap<(String, String, String), Bases>>,
}

#[derive(Clone, Default)]
struct Bases {
    clock: Option<Arc<Base>>,
    query: Option<Arc<Base>>,
}

/// Only ranges are encoded. Message bases, pending work and handoff flags remain fresh.
fn encode(clock: &mut CoreValue, base: Option<&Base>) -> Result<Arc<Base>> {
    let ranges = field(clock, "ranges")?;
    let current = Base::new(SyncReceipt {
        ranges: fromCoreValue(std::mem::replace(ranges, CoreValue::Null)).map_err(invalid)?,
    })?;
    *ranges = toCoreValue(Patch::between(base, &current)).map_err(invalid)?;
    Ok(current)
}

/// Restore the ordinary application clock before any local consumer can inspect it.
fn decode(clock: &mut CoreValue, base: Option<&Base>) -> Result<Arc<Base>> {
    let ranges = field(clock, "ranges")?;
    let patch: Patch = fromCoreValue(std::mem::replace(ranges, CoreValue::Null)).map_err(invalid)?;
    let current = patch.apply(base)?;
    *ranges = toCoreValue(&current.receipt.ranges).map_err(invalid)?;
    Ok(current)
}

/// Resolve a required field without accepting a partial receipt as an empty clock.
fn field<'a>(value: &'a mut CoreValue, key: &str) -> Result<&'a mut CoreValue> {
    let CoreValue::Map(map) = value else {
        return Err(invalid("Expected a synchronization map"));
    };
    map.get_mut(key)
        .ok_or_else(|| invalid(format!("Missing synchronization field: {key}")))
}

impl CoreNodeRouter {
    /// Share dictionaries across router clones but never across route origins or Spaces.
    async fn receiptBases(&self, route: &Route) -> Result<((String, String, String), Bases)> {
        let space = self.spaceStore.space().map_err(CoreLinkError::internal)?;
        if space.spaceId != route.spaceId {
            return Err(invalid("Receipt Space changed"));
        }
        let key = (
            route.spaceId.clone(),
            route.originNodeId.clone(),
            route.targetNodeId.clone(),
        );
        let mut peers = self.receipts.peers.lock().await;
        peers.retain(|(id, from, to), _| {
            *id == space.spaceId && space.members.contains(from) && space.members.contains(to)
        });
        let bases = peers.entry(key.clone()).or_default().clone();
        Ok((key, bases))
    }

    /// The clock round trip negotiates both directions. A successful export acknowledges its cursor.
    pub(super) async fn sendReceipt(&self, method: PeerSyncMethod, mut route: Route) -> Result<CoreValue> {
        let (key, bases) = self.receiptBases(&route).await?;
        if method == PeerSyncMethod::SyncClock {
            route.payload.args = toCoreValue(bases.clock.as_ref().map(|b| &b.hash)).map_err(invalid)?;
            let mut value = self.forwardCall(None, route).await.result?;
            let clock = decode(&mut value, bases.clock.as_deref())?;
            let CoreValue::Map(fields) = &mut value else {
                return Err(invalid("Expected clock"));
            };
            let known = fields
                .remove("queryBase")
                .ok_or_else(|| invalid("Missing query base"))?;
            let mut peers = self.receipts.peers.lock().await;
            let pair = peers.entry(key).or_default();
            pair.clock = Some(clock);
            if !matches!(known, CoreValue::String(hash) if pair.query.as_ref().is_some_and(|b| b.hash == hash))
            {
                pair.query = None;
            }
            Ok(value)
        } else {
            let query = encode(field(&mut route.payload.args, "clock")?, bases.query.as_deref())?;
            let value = self.forwardCall(None, route).await.result?;
            self.receipts.peers.lock().await.entry(key).or_default().query = Some(query);
            Ok(value)
        }
    }

    /// Only the authorized destination decodes a query or produces a clock patch, never a relay.
    pub(super) async fn receiveReceipt(&self, method: PeerSyncMethod, route: Route) -> Result<CoreValue> {
        let (key, bases) = self.receiptBases(&route).await?;
        let mut request = route.payload;
        if method == PeerSyncMethod::SyncClock {
            let known = std::mem::replace(&mut request.args, CoreValue::Null);
            let base = bases
                .clock
                .as_deref()
                .filter(|b| matches!(&known, CoreValue::String(hash) if *hash == b.hash));
            let mut value = self.dispatchPeerSyncCall(method, request).await.result?;
            let clock = encode(&mut value, base)?;
            let CoreValue::Map(fields) = &mut value else {
                return Err(invalid("Expected clock"));
            };
            fields.insert(
                "queryBase".into(),
                toCoreValue(bases.query.as_ref().map(|b| &b.hash)).map_err(invalid)?,
            );
            self.receipts.peers.lock().await.entry(key).or_default().clock = Some(clock);
            Ok(value)
        } else {
            let query = decode(field(&mut request.args, "clock")?, bases.query.as_deref())?;
            let value = self.dispatchPeerSyncCall(method, request).await.result?;
            self.receipts.peers.lock().await.entry(key).or_default().query = Some(query);
            Ok(value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_link::{decodeLink, encodeLink};

    /// Exercise actual MessagePack framing at the observed history cardinality, without user data.
    #[test]
    fn stable_history_is_not_retransmitted() {
        let mut receipt = SyncReceipt::default();
        for i in 0..7378 {
            receipt.observe(&format!("~init:{i:064x}"), 1);
        }
        let mut base = None;
        for i in 0..3 {
            if i == 1 {
                receipt.observe("phone", 9);
            }
            let mut clock = toCoreValue(serde_json::json!({"ranges":receipt.ranges,"pending":i})).unwrap();
            let expected = clock.clone();
            let sent = encode(&mut clock, base.as_deref()).unwrap();
            let bytes = encodeLink(clock).unwrap();
            println!("receipt frame {i}: {} bytes", bytes.len());
            if i == 0 {
                assert!(bytes.len() > 500_000);
            } else {
                assert!(bytes.len() < 256);
            }
            let mut wire = decodeLink(&bytes).unwrap();
            let received = decode(&mut wire, base.as_deref()).unwrap();
            assert_eq!(wire, expected);
            assert_eq!(received.receipt, sent.receipt);
            base = Some(received);
        }
    }

    /// A smaller receipt must not inherit gaps, old origins or acknowledgements from another base.
    #[test]
    fn sparse_replacements_and_removals_require_the_exact_base() {
        let mut before = SyncReceipt::default();
        before.observeRange("phone", 1, 12);
        before.observe("~init:retired", 1);
        let old = Base::new(before).unwrap();
        let mut after = SyncReceipt::default();
        after.observeRange("phone", 1, 3);
        after.observeRange("phone", 7, 9);
        let next = Base::new(after).unwrap();
        let patch = || Patch::between(Some(&old), &next);
        assert_eq!(patch().apply(Some(&old)).unwrap().receipt, next.receipt);
        assert!(patch().apply(None).is_err());
        assert!(patch().apply(Some(&next)).is_err());
        let mut incomplete = patch();
        incomplete.changes.remove("~init:retired");
        assert!(incomplete.apply(Some(&old)).is_err());
        assert_eq!(
            Patch::between(None, &next).apply(Some(&old)).unwrap().receipt,
            next.receipt
        );
    }
}
