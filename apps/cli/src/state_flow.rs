use std::collections::BTreeMap;
use operit_link::{CoreEvent, CoreEventKind, CoreRequestId, CoreValue};
use serde::de::DeserializeOwned;

type StateFlowKey = (Option<CoreRequestId>, String, String);

/// Retains complete wire values independently for each StateFlow subscription.
#[derive(Default)]
pub(crate) struct StateFlowValues {
    pub(crate) values: BTreeMap<StateFlowKey, CoreValue>,
}

/// Identifies a protocol error when a delta arrives before its complete snapshot.
pub(crate) const STATE_FLOW_BASE_MISSING_PREFIX: &str = "StateFlow delta has no complete base";

impl StateFlowValues {
    /// Applies one ordered StateFlow event before decoding its complete typed value.
    pub(crate) fn decode<T: DeserializeOwned>(&mut self, event: &CoreEvent) -> Result<Option<T>, String> {
        let key = (event.requestId.clone(), event.target.clone(), event.propertyName.clone());
        let context = format!("requestId={:?} target={} property={} kind={:?}",
            event.requestId.as_ref().map(|id| id.0.as_str()), event.target, event.propertyName, event.kind);
        let value = match event.kind {
            CoreEventKind::Snapshot | CoreEventKind::Changed => event.value.clone(),
            CoreEventKind::Delta => self.values.get(&key)
                .ok_or_else(|| format!("{STATE_FLOW_BASE_MISSING_PREFIX}: {context}"))?
                .applyIncrementalDelta(&event.value)
                .map_err(|error| format!("StateFlow delta failed: {context}: {error}"))?,
            CoreEventKind::Completed => {
                self.values.remove(&key);
                return Ok(None);
            }
        };
        let decoded = operit_link::fromCoreValue(value.clone())
            .map_err(|error| format!("StateFlow decode failed: {context}: {error}"))?;
        self.values.insert(key, value);
        Ok(Some(decoded))
    }

    /// Removes the retained values owned by a cancelled StateFlow subscription.
    pub(crate) fn clear_request(&mut self, requestId: &CoreRequestId) {
        self.values.retain(|(id, _, _), _| id.as_ref() != Some(requestId));
    }
}

