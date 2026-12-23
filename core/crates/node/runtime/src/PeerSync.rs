//! Typed peer synchronization protocol. Local management targets are never exposed.
use operit_link::{CoreCallRequest, CoreLinkError, CoreValue};
use serde::{Deserialize, Serialize};

pub(crate) const NODE_SYNC_TARGET: &str = "$node.sync";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SyncRequest { pub limit: usize, pub force: bool }

/// Requests a bounded file stream back to the authenticated route origin.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SendBlobs {
    pub references: Vec<operit_store::RuntimeFileSyncStore::RuntimeFileSyncReference>,
}

/// The complete remote call surface. Unknown methods fail deserialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PeerSyncMethod {
    CoreVersion,
    Protocol,
    DeviceSpace,
    SyncClock,
    SyncClockDigest,
    SyncRequest,
    SyncProgress,
    ObservedSyncProgress,
    SyncConsistency,
    SyncReadSnapshot,
    SyncReadCoverage,
    SyncRepairSnapshot,
    SyncOperationsSince,
    SyncApplyOperations,
    SyncBlobExists,
    SyncReadBlobChunk,
    SyncSendBlobs,
    SyncApplyImmediateBindingOperation,
    SyncPrepareChatFiles,
    SyncChatFileBoundary,
}

impl PeerSyncMethod {
    /// Device-space inspection and immediate execution binding are control-plane
    /// calls, not an invitation to replicate persistent business data.
    pub(crate) fn requiresStorageProvider(self) -> bool {
        matches!(self, Self::SyncClock | Self::SyncClockDigest | Self::SyncOperationsSince
            | Self::SyncApplyOperations | Self::SyncBlobExists | Self::SyncReadBlobChunk | Self::SyncSendBlobs
            | Self::SyncConsistency | Self::SyncReadSnapshot | Self::SyncReadCoverage | Self::SyncRepairSnapshot | Self::SyncRequest | Self::SyncProgress | Self::SyncPrepareChatFiles | Self::SyncChatFileBoundary)
    }

    pub(crate) fn request(self, requestId: String, args: CoreValue) -> CoreCallRequest {
        // This unit enum always serializes to a string under its wire naming convention.
        let name = serde_json::to_value(self).expect("peer sync method must serialize");
        CoreCallRequest::new(
            requestId,
            NODE_SYNC_TARGET,
            name.as_str().expect("peer sync method must be a string"),
            args,
        )
    }

    /// Resolves a wire name without decoding an outgoing operation batch.
    pub(crate) fn named(name: &str) -> Result<Self, CoreLinkError> {
        serde_json::from_value(serde_json::Value::String(name.to_owned())).map_err(|_| {
            CoreLinkError::new("PEER_SYNC_METHOD_DENIED", "Method is not a peer synchronization operation")
        })
    }

    /// Validates the exact peer method and its typed operation envelope.
    pub(crate) fn fromRequest(request: &CoreCallRequest) -> Result<Self, CoreLinkError> {
        let method = Self::named(&request.methodName)?;
        if method == Self::SyncApplyOperations {
            let args: ApplyOperations =
                operit_link::fromCoreValue(request.args.clone()).map_err(|_| {
                    CoreLinkError::new(
                        "PEER_SYNC_INVALID_OPERATIONS",
                        "Remote synchronization requires an operation array",
                    )
                })?;
            let _operations = args.operations;
        }
        match method {
            Self::SyncSendBlobs => {
                let args: SendBlobs = operit_link::fromCoreValue(request.args.clone())
                    .map_err(|e| CoreLinkError::new("PEER_SYNC_INVALID_BLOBS", e.to_string()))?;
                if args.references.len() > 512 {
                    return Err(CoreLinkError::new("PEER_SYNC_INVALID_BLOBS", "Blob manifest exceeds 512 files"));
                }
            },
            Self::SyncPrepareChatFiles | Self::SyncChatFileBoundary => { let _: PrepareChatFiles = operit_link::fromCoreValue(request.args.clone()).map_err(|e| CoreLinkError::new("PEER_SYNC_INVALID_CHAT", e.to_string()))?; },
            Self::SyncReadSnapshot | Self::SyncReadCoverage => {
                let args: ReadSnapshot = operit_link::fromCoreValue(request.args.clone())
                    .map_err(|e| CoreLinkError::new("PEER_SYNC_INVALID_SNAPSHOT", e.to_string()))?;
                if method == Self::SyncReadCoverage && args.superseded.is_some() {
                    return Err(CoreLinkError::new("PEER_SYNC_INVALID_SNAPSHOT", "Coverage has no base"));
                }
            },
            Self::SyncRepairSnapshot => { let _: RepairSnapshot = operit_link::fromCoreValue(request.args.clone()).map_err(|e| CoreLinkError::new("PEER_SYNC_INVALID_SNAPSHOT", e.to_string()))?; },
            _ => {},
        }
        Ok(method)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(non_snake_case, dead_code)]
struct PrepareChatFiles { chatId: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct ReadSnapshot {
    owner: operit_store::Transaction::Owner,
    token: String,
    superseded: Option<operit_store::RuntimeFileSyncStore::RuntimeFileSyncReference>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct RepairSnapshot { owner: operit_store::Transaction::Owner, expected: String,
    reference: operit_store::RuntimeFileSyncStore::FileCorrectionReference }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyOperations {
    operations: Vec<operit_store::SyncOperationStore::SyncOperation>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PeerSyncPushMethod {
    SyncReceiveBlob,
    SyncReceiveBlobs,
}

impl PeerSyncPushMethod {
    pub(crate) fn fromRequest(
        request: &operit_link::CorePushRequest,
    ) -> Result<Self, CoreLinkError> {
        serde_json::from_value(serde_json::Value::String(request.methodName.clone())).map_err(
            |_| {
                CoreLinkError::new(
                    "PEER_SYNC_METHOD_DENIED",
                    "Only synchronization blob pushes are allowed",
                )
            },
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use operit_link::toCoreValue;
    use serde_json::json;

    /// Accepts the operation-only envelope without transport completion semantics.
    #[test]
    fn peer_sync_methods_round_trip_through_standard_link_requests() {
        for method in [
            PeerSyncMethod::CoreVersion,
            PeerSyncMethod::Protocol,
            PeerSyncMethod::DeviceSpace,
            PeerSyncMethod::SyncClock,
            PeerSyncMethod::SyncClockDigest,
            PeerSyncMethod::SyncProgress,
            PeerSyncMethod::SyncOperationsSince,
            PeerSyncMethod::SyncApplyOperations,
            PeerSyncMethod::SyncBlobExists,
            PeerSyncMethod::SyncReadBlobChunk,
            PeerSyncMethod::SyncApplyImmediateBindingOperation,
        ] {
            let request = method.request(
                "test".into(),
                toCoreValue(json!({"operations":[]})).unwrap(),
            );
            assert_eq!(request.target, NODE_SYNC_TARGET);
            assert_eq!(PeerSyncMethod::fromRequest(&request).unwrap(), method);
        }
    }

    #[test]
    fn chat_file_preparation_requires_storage_and_a_typed_chat_argument() {
        for method in [PeerSyncMethod::SyncPrepareChatFiles, PeerSyncMethod::SyncChatFileBoundary] {
        assert!(method.requiresStorageProvider());
        for (args, valid) in [(json!({"chatId":"chat"}), true), (json!({}), false),
            (json!({"chatId":"chat", "roots":["workspaces/other"]}), false)] {
            let request = method.request("test".into(), toCoreValue(args).unwrap());
            assert_eq!(PeerSyncMethod::fromRequest(&request).is_ok(), valid);
        }
        }
    }

    #[test]
    fn coverage_reads_use_the_snapshot_token_and_storage_permission() {
        let owner = json!({"backend":"DataStore","path":"runtime/config/test.preferences.json","format":1,"layout":1});
        for method in [PeerSyncMethod::SyncReadSnapshot, PeerSyncMethod::SyncReadCoverage] {
            assert!(method.requiresStorageProvider());
            let request = method.request("test".into(), toCoreValue(json!({"owner":owner,"token":"captured"})).unwrap());
            assert_eq!(PeerSyncMethod::fromRequest(&request).unwrap(), method);
            for args in [json!({"owner":owner}), json!({"owner":owner,"token":"captured","values":{}})] {
                let request = method.request("test".into(), toCoreValue(args).unwrap());
                assert!(PeerSyncMethod::fromRequest(&request).is_err());
            }
        }
    }

    /// Rejects removed completion fields and unauthorized management or bootstrap overrides.
    #[test]
    fn peer_sync_does_not_expose_management_or_bootstrap_override() {
        let request =
            CoreCallRequest::new("test", NODE_SYNC_TARGET, "startPairing", CoreValue::Null);
        assert!(PeerSyncMethod::fromRequest(&request).is_err());
        for args in [
            json!({}),
            json!({"operations":[],"complete":true}),
            json!({"operations":{"operations":[],"forceApply":true}}),
            json!({"operations":[],"forceApply":true}),
            json!({"operations":[],"spaceMerge":true}),
            json!({"operations":[],"firstJoin":true}),
        ] {
            let request = PeerSyncMethod::SyncApplyOperations
                .request("test".into(), toCoreValue(args).unwrap());
            assert!(PeerSyncMethod::fromRequest(&request).is_err());
        }
    }

    #[test]
    fn peer_sync_push_accepts_only_blob_transfer() {
        let request =
            operit_link::CorePushRequest::new("test", NODE_SYNC_TARGET, "syncReceiveBlob");
        assert_eq!(
            PeerSyncPushMethod::fromRequest(&request).unwrap(),
            PeerSyncPushMethod::SyncReceiveBlob
        );
        let request = operit_link::CorePushRequest::new("test", NODE_SYNC_TARGET, "startListening");
        assert!(PeerSyncPushMethod::fromRequest(&request).is_err());
    }

    /// A transfer can only return a bounded manifest to its authenticated origin.
    #[test]
    fn blob_requests_cannot_override_the_recipient() {
        assert!(PeerSyncMethod::SyncSendBlobs.requiresStorageProvider());
        for (args, valid) in [(json!({"references": []}), true),
            (json!({"references": [], "targetNodeId": "other"}), false),
            (json!({"references": vec![json!({"contentHash":"a", "size":0}); 513]}), false)] {
            let request = PeerSyncMethod::SyncSendBlobs.request("test".into(), toCoreValue(args).unwrap());
            assert_eq!(PeerSyncMethod::fromRequest(&request).is_ok(), valid);
        }
    }
}
