//! The JSONL journal owns record locations and routing metadata, never payload trees.
//! Every reader uses bounded Host ranges; payloads are opened only by their owner.
use std::io::{self, BufRead, BufReader, Read};

use operit_host_api::RuntimeStorageHost;
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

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

#[derive(Default)]
struct RouteFields<'a> {
    format: Option<&'a RawValue>,
    storage_path: Option<&'a RawValue>,
    key: Option<&'a RawValue>,
    entries: Option<&'a RawValue>,
    contract_version: Option<&'a RawValue>,
    logical_time: Option<&'a RawValue>,
    initial: Option<&'a RawValue>,
}

impl<'de> Deserialize<'de> for RouteFields<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = RouteFields<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("payload routing fields")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = RouteFields::default();
                while let Some(key) = map.next_key::<String>()? {
                    // Like Value, payload objects use their last duplicate key.
                    match key.as_str() {
                        "format" => fields.format = map.next_value()?,
                        "storagePath" => fields.storage_path = map.next_value()?,
                        "key" => fields.key = map.next_value()?,
                        "entries" => fields.entries = map.next_value()?,
                        "contractVersion" => fields.contract_version = map.next_value()?,
                        "logicalTime" => fields.logical_time = map.next_value()?,
                        "initial" => fields.initial = map.next_value()?,
                        _ => {
                            map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(fields)
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

/// Validate Value's number/depth rules without allocating its object/array tree.
struct ValidatePayload;
impl<'de> DeserializeSeed<'de> for ValidatePayload {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        struct Value;
        impl<'de> Visitor<'de> for Value {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<(), E> {
                Ok(())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<(), E> {
                Ok(())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<(), E> {
                Ok(())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<(), E> {
                Ok(())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<(), E> {
                Ok(())
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
                Ok(())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
                while seq.next_element_seed(ValidatePayload)?.is_some() {}
                Ok(())
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
                while map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                    map.next_value_seed(ValidatePayload)?;
                }
                Ok(())
            }
        }
        deserializer.deserialize_any(Value)
    }
}

struct ValidateOperationPayload;
impl<'de> DeserializeSeed<'de> for ValidateOperationPayload {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        struct Operation;
        impl<'de> Visitor<'de> for Operation {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a synchronization operation")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
                while let Some(key) = map.next_key::<String>()? {
                    if key == "payload" {
                        map.next_value_seed(ValidatePayload)?;
                    } else {
                        map.next_value::<serde::de::IgnoredAny>()?;
                    }
                }
                Ok(())
            }
        }
        deserializer.deserialize_map(Operation)
    }
}

fn string_field(raw: Option<&RawValue>) -> Option<String> {
    raw.and_then(|value| serde_json::from_str(value.get()).ok())
}

struct MergeEntries;
impl<'de> DeserializeSeed<'de> for MergeEntries {
    type Value = bool;
    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<bool, D::Error> {
        struct Entries;
        impl<'de> Visitor<'de> for Entries {
            type Value = bool;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("preference transaction entries")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<bool, A::Error> {
                let mut found = false;
                while let Some(raw) = entries.next_element::<&RawValue>()? {
                    let fields =
                        serde_json::from_str::<RouteFields<'_>>(raw.get()).unwrap_or_default();
                    found |=
                        string_field(fields.key).as_deref().is_some_and(|key| [PLUGIN_MERGE_DECLARATION_KEY,crate::PluginPreferenceSchema::KEY].contains(&key));
                }
                Ok(found)
            }
        }
        deserializer.deserialize_seq(Entries)
    }
}

impl PayloadRoute {
    fn parse(raw: &RawValue) -> Self {
        let fields = serde_json::from_str::<RouteFields<'_>>(raw.get()).unwrap_or_default();
        let encrypted = string_field(fields.format).as_deref() == Some(ENCRYPTED_FORMAT);
        let merge_entries = fields.entries.is_some_and(|entries| {
            MergeEntries
                .deserialize(&mut serde_json::Deserializer::from_str(entries.get()))
                .unwrap_or(false)
        });
        Self {
            encrypted,
            storage_path: string_field(fields.storage_path),
            merge_metadata: string_field(fields.key).as_deref().is_some_and(|key| [PLUGIN_MERGE_DECLARATION_KEY,crate::PluginPreferenceSchema::KEY].contains(&key))
                || merge_entries,
            contract_version: fields
                .contract_version
                .and_then(|v| serde_json::from_str(v.get()).ok()),
            logical_time: fields
                .logical_time
                .and_then(|v| serde_json::from_str(v.get()).ok()),
            initial: fields.initial.is_some_and(|v| v.get() == "true"),
        }
    }

}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordFields<'a> {
    op_id: String,
    origin_device_id: String,
    sequence: i64,
    domain: String,
    entity_type: String,
    entity_id: String,
    operation: String,
    semantics: SyncOperationSemantics,
    #[serde(borrow)]
    payload: &'a RawValue,
    created_at: i64,
    // Required even though the index does not need to retain it.
    #[serde(rename = "schemaVersion")]
    _schema_version: i32,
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

    pub(crate) fn parse(bytes: &[u8], offset: u64) -> Result<Self, serde_json::Error> {
        let fields: RecordFields<'_> = serde_json::from_slice(bytes)?;
        // Validate in the enclosing operation so payload recursion has exactly
        // the same limit as decoding SyncOperation, including its outer object.
        ValidateOperationPayload.deserialize(&mut serde_json::Deserializer::from_slice(bytes))?;
        Ok(Self {
            offset,
            length: bytes.len() as u64,
            op_id: fields.op_id,
            origin_device_id: fields.origin_device_id,
            sequence: fields.sequence,
            domain: fields.domain,
            entity_type: fields.entity_type,
            entity_id: fields.entity_id,
            operation: fields.operation,
            semantics: fields.semantics,
            route: PayloadRoute::parse(fields.payload),
            created_at: fields.created_at,
        })
    }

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

    /// SQL headers preserve legacy routing and business order without rescanning payload contents.
    #[test]
    fn decoded_operation_headers_match_legacy_routing() {
        for payload in [serde_json::json!({"storagePath":"runtime/config/test.preferences.json",
            "contractVersion":1,"logicalTime":9,"entries":[{"key":PLUGIN_MERGE_DECLARATION_KEY}]}),
            serde_json::json!({"format":ENCRYPTED_FORMAT,"initial":true}), serde_json::json!(null)] {
            let operation = crate::SyncOperationStore::SyncOperation {
                opId:"source:1".into(),originDeviceId:"source".into(),sequence:1,domain:"preferences".into(),
                entityType:"transaction".into(),entityId:"test".into(),operation:"commit".into(),
                semantics:SyncOperationSemantics::Transaction,payload,createdAt:3,schemaVersion:1,
            };
            let legacy = JournalRecord::parse(&serde_json::to_vec(&operation).unwrap(),0).unwrap();
            let current = JournalRecord::from_operation(&operation);
            let mut legacy = serde_json::to_value(legacy).unwrap();
            legacy["length"] = serde_json::json!(0);
            assert_eq!(serde_json::to_value(current).unwrap(),legacy);
        }
    }
}
