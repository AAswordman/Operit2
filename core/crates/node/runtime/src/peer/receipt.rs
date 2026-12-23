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

type Fields = BTreeMap<String, CoreValue>;

/// Link decodes snapshots and owned values directly into the same clock shape.
/// Only ranges change on the wire. All other fields belong to this particular call.
#[derive(Deserialize)]
struct Clock<R> {
    ranges: R,
    #[serde(flatten)]
    fields: Fields,
}

/// Read the full receipt once, without building an intermediate Link tree for snapshot ranges.
fn encode(value: CoreValue, base: Option<&Base>) -> Result<(Fields, Arc<Base>)> {
    let Clock { ranges, mut fields } = fromCoreValue(value).map_err(invalid)?;
    let current = Base::new(SyncReceipt { ranges })?;
    let patch = Patch::between(base, &current);
    fields.insert("ranges".into(), toCoreValue(patch).map_err(invalid)?);
    Ok((fields, current))
}

/// Restore the ordinary application clock before any local consumer can inspect it.
fn decode(value: CoreValue, base: Option<&Base>) -> Result<(Fields, Arc<Base>)> {
    let Clock { ranges, mut fields }: Clock<Patch> = fromCoreValue(value).map_err(invalid)?;
    let current = ranges.apply(base)?;
    fields.insert("ranges".into(), toCoreValue(&current.receipt.ranges).map_err(invalid)?);
    Ok((fields, current))
}

/// Pass the nested export clock through the same codec used for a syncClock reply.
fn transformQuery(
    args: CoreValue,
    transform: impl FnOnce(CoreValue) -> Result<(Fields, Arc<Base>)>,
) -> Result<(CoreValue, Arc<Base>)> {
    let mut args = operit_rslink_runtime::object_args(args).map_err(invalid)?;
    let clock = args.remove("clock").ok_or_else(|| invalid("Missing synchronization field: clock"))?;
    let (fields, current) = transform(clock)?;
    args.insert("clock".into(), CoreValue::Map(fields));
    Ok((CoreValue::Map(args), current))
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
        let query = if method == PeerSyncMethod::SyncClock {
            route.payload.args = toCoreValue(bases.clock.as_ref().map(|b| &b.hash)).map_err(invalid)?;
            None
        } else {
            let (args, query) = transformQuery(route.payload.args, |clock| encode(clock, bases.query.as_deref()))?;
            route.payload.args = args;
            Some(query)
        };
        let value = self.forwardCall(None, route).await.result?;
        if let Some(query) = query {
            self.receipts.peers.lock().await.entry(key).or_default().query = Some(query);
            return Ok(value);
        }
        let (mut fields, clock) = decode(value, bases.clock.as_deref())?;
        let known: Option<String> = fromCoreValue(
            fields.remove("queryBase").ok_or_else(|| invalid("Missing query base"))?,
        ).map_err(invalid)?;
        let mut peers = self.receipts.peers.lock().await;
        let pair = peers.entry(key).or_default();
        pair.clock = Some(clock);
        if pair.query.as_ref().map(|b| &b.hash) != known.as_ref() {
            pair.query = None;
        }
        Ok(CoreValue::Map(fields))
    }

    /// Only the authorized destination decodes a query or produces a clock patch, never a relay.
    pub(super) async fn receiveReceipt(&self, method: PeerSyncMethod, route: Route) -> Result<CoreValue> {
        let (key, bases) = self.receiptBases(&route).await?;
        let mut request = route.payload;
        let (base, query) = if method == PeerSyncMethod::SyncClock {
            let known: Option<String> = fromCoreValue(request.args).map_err(invalid)?;
            request.args = CoreValue::Null;
            (bases.clock.as_deref().filter(|b| Some(&b.hash) == known.as_ref()), None)
        } else {
            let (args, query) = transformQuery(request.args, |clock| decode(clock, bases.query.as_deref()))?;
            request.args = args;
            (None, Some(query))
        };
        let value = self.dispatchPeerSyncCall(method, request).await.result?;
        if let Some(query) = query {
            self.receipts.peers.lock().await.entry(key).or_default().query = Some(query);
            return Ok(value);
        }
        let (mut fields, clock) = encode(value, base)?;
        fields.insert(
            "queryBase".into(),
            toCoreValue(bases.query.as_ref().map(|b| &b.hash)).map_err(invalid)?,
        );
        self.receipts.peers.lock().await.entry(key).or_default().clock = Some(clock);
        Ok(CoreValue::Map(fields))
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
            let expected = serde_json::json!({"ranges":receipt.ranges,"pending":i});
            let reply = operit_rslink_runtime::to_core_reply_value(&expected).unwrap();
            let (fields, sent) = encode(reply, base.as_deref()).unwrap();
            let bytes = encodeLink(CoreValue::Map(fields)).unwrap();
            println!("receipt frame {i}: {} bytes", bytes.len());
            if i == 0 {
                assert!(bytes.len() > 500_000);
            } else {
                assert!(bytes.len() < 256);
            }
            let wire = decodeLink(&bytes).unwrap();
            let (fields, received) = decode(wire, base.as_deref()).unwrap();
            assert_eq!(fromCoreValue::<serde_json::Value>(CoreValue::Map(fields)).unwrap(), expected);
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
