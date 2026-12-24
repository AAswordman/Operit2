//! Bounded legacy file readers and routing headers for the SQL journal.
use std::io::{self, BufRead, BufReader, Read};

use operit_host_api::RuntimeStorageHost;
use serde::{Deserialize, Serialize};

use crate::PreferenceMerge::PLUGIN_MERGE_DECLARATION_KEY;
use crate::SyncOperationStore::{
    SyncOperationOrder, SyncOperationSemantics,
    SyncOperationStoreError,
};

pub(crate) const JOURNAL_READ_BYTES: usize = 64 * 1024;
const ENCRYPTED_FORMAT: &str = "operit.sync.encrypted_payload";

/// Adapts the portable Host range capability to a bounded sequential reader.
pub(crate) struct JournalReader<'a> {
    host: &'a dyn RuntimeStorageHost,
    path: &'a str,
    offset: u64,
    remaining: u64,
}

impl<'a> JournalReader<'a> {
    pub(crate) fn new(
        host: &'a dyn RuntimeStorageHost,
        path: &'a str,
        offset: u64,
        length: u64,
    ) -> Self {
        Self {
            host,
            path,
            offset,
            remaining: length,
        }
    }
}

impl Read for JournalReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let length = buffer
            .len()
            .min(JOURNAL_READ_BYTES)
            .min(self.remaining.min(usize::MAX as u64) as usize);
        if length == 0 {
            return Ok(0);
        }
        let bytes = self
            .host
            .readBytesRange(self.path, self.offset, length)
            .map_err(io::Error::other)?;
        if bytes.len() > length {
            return Err(io::Error::other(
                "Host returned more journal bytes than requested",
            ));
        }
        buffer[..bytes.len()].copy_from_slice(&bytes);
        self.offset += bytes.len() as u64;
        self.remaining -= bytes.len() as u64;
        Ok(bytes.len())
    }
}

/// Keeps line offsets identical for indexing, diagnostics, and reversible repair.
pub(crate) struct JournalLines<'a> {
    reader: BufReader<JournalReader<'a>>,
    pub(crate) offset: u64,
    pub(crate) line_number: u64,
    pub(crate) bytes: Vec<u8>,
}

impl<'a> JournalLines<'a> {
    pub(crate) fn new(host: &'a dyn RuntimeStorageHost, path: &'a str) -> Self {
        Self {
            reader: BufReader::with_capacity(
                JOURNAL_READ_BYTES,
                JournalReader::new(host, path, 0, u64::MAX),
            ),
            offset: 0,
            line_number: 0,
            bytes: Vec::new(),
        }
    }

    pub(crate) fn next(&mut self) -> Result<bool, SyncOperationStoreError> {
        self.offset += self.bytes.len() as u64;
        self.bytes.clear();
        let count = self.reader.read_until(b'\n', &mut self.bytes)?;
        if count == 0 {
            return Ok(false);
        }
        self.line_number += 1;
        Ok(true)
    }
}

/// Only these small payload fields participate in routing and conflict ordering.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct PayloadRoute {
    pub(crate) encrypted: bool,
    pub(crate) storage_path: Option<String>,
    pub(crate) merge_metadata: bool,
    contract_version: Option<u64>,
    logical_time: Option<i64>,
    initial: bool,
}

/// An immutable location; no JSON business value is retained in an index.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct JournalRecord {
    pub(crate) offset: u64,
    pub(crate) length: u64,
    pub(crate) op_id: String,
    pub(crate) origin_device_id: String,
    pub(crate) sequence: i64,
    pub(crate) domain: String,
    pub(crate) entity_type: String,
    pub(crate) entity_id: String,
    pub(crate) operation: String,
    pub(crate) semantics: SyncOperationSemantics,
    pub(crate) route: PayloadRoute,
    created_at: i64,
}

impl JournalRecord {

    /// Builds indexed SQL routing metadata directly from an already decoded operation.
    pub(crate) fn from_operation(operation: &crate::SyncOperationStore::SyncOperation) -> Self {
        let payload = &operation.payload;
        let merge_key = |value: &serde_json::Value| value.as_str()
            .is_some_and(|key| [PLUGIN_MERGE_DECLARATION_KEY, crate::PluginPreferenceSchema::KEY].contains(&key));
        Self {
            offset: 0, length: 0,
            op_id: operation.opId.clone(), origin_device_id: operation.originDeviceId.clone(),
            sequence: operation.sequence, domain: operation.domain.clone(),
            entity_type: operation.entityType.clone(), entity_id: operation.entityId.clone(),
            operation: operation.operation.clone(), semantics: operation.semantics,
            route: PayloadRoute {
                encrypted: payload["format"].as_str() == Some(ENCRYPTED_FORMAT),
                storage_path: payload["storagePath"].as_str().map(str::to_owned),
                merge_metadata: merge_key(&payload["key"]) || payload["entries"].as_array()
                    .is_some_and(|entries| entries.iter().any(|entry| merge_key(&entry["key"]))),
                contract_version: payload["contractVersion"].as_u64(),
                logical_time: payload["logicalTime"].as_i64(),
                initial: payload["initial"] == serde_json::Value::Bool(true),
            },
            created_at: operation.createdAt,
        }
    }

    /// Derives conflict order from the routing header without opening the payload.
    pub(crate) fn order(&self) -> Result<SyncOperationOrder, SyncOperationStoreError> {
        let created_at = match (self.domain.as_str(), self.route.contract_version) {
            ("preferences", Some(1)) => self.route.logical_time.ok_or_else(|| {
                SyncOperationStoreError::Message(format!(
                    "Missing preference logical time op={}",
                    self.op_id
                ))
            })?,
            ("runtime_file", _) if self.route.initial => 1,
            _ => self.created_at,
        };
        Ok(SyncOperationOrder {
            createdAt: created_at,
            originDeviceId: self.origin_device_id.clone(),
            sequence: self.sequence,
        })
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    /// Check SQL header routing and ordering against the original operation.
    #[test]
    fn decoded_operation_headers_match_legacy_routing() {
        let path = "runtime/config/test.preferences.json";
        for (domain, payload, storage_path, merge, encrypted) in [
            ("preferences", serde_json::json!({"storagePath":path, "contractVersion":1,
                "logicalTime":9,"entries":[{"key":PLUGIN_MERGE_DECLARATION_KEY}]}), Some(path), true, false),
            ("runtime_file", serde_json::json!({"format":ENCRYPTED_FORMAT,"initial":true}), None, false, true),
            ("preferences", serde_json::Value::Null, None, false, false),
        ] {
            let operation = crate::SyncOperationStore::SyncOperation {
                opId: "source:1".into(), originDeviceId: "source".into(), sequence: 1, domain: domain.into(),
                entityType: "transaction".into(), entityId: "test".into(), operation: "commit".into(),
                semantics: SyncOperationSemantics::Transaction, payload, createdAt: 3, schemaVersion: 1,
            };
            let header = JournalRecord::from_operation(&operation);
            assert_eq!(header.route.storage_path.as_deref(), storage_path);
            assert_eq!(header.route.merge_metadata, merge);
            assert_eq!(header.route.encrypted, encrypted);
            assert_eq!(header.order().unwrap(), SyncOperationOrder::fromOperation(&operation));
        }
    }
}
