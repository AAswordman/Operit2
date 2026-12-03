//! One compatibility identity for Core and Edge pairing, routing and synchronization.
use operit_link::CoreLinkError;
use serde::{Deserialize, Serialize};

include!(concat!(env!("OUT_DIR"), "/peer_protocol_identity.rs"));

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerProtocol {
    pub version: u32,
}

impl PeerProtocol {
    pub const MISMATCH: &'static str = "PEER_PROTOCOL_MISMATCH";
    pub const UPGRADE_REQUIRED: &'static str = "PEER_PROTOCOL_UPGRADE_REQUIRED";

    /// Returns the sole compatibility identity published by the revision ledger.
    pub fn current() -> Self {
        Self { version: VERSION }
    }

    /// Only the protocol version controls interoperability. The fingerprint is
    /// checked during compilation and is never embedded in protocol messages.
    pub fn requireCompatible(&self) -> Result<(), CoreLinkError> {
        if self.version != VERSION {
            let mut error = CoreLinkError::new(Self::MISMATCH, Self::MISMATCH);
            error.details = Some(operit_link::toCoreValue(serde_json::json!({
                "localProtocol": VERSION,
                "remoteProtocol": self.version,
            })).expect("protocol diagnostics contain only scalar values"));
            return Err(error);
        }
        Ok(())
    }

    /// Identifies handshake rejections that keep a peer unavailable until renegotiation.
    pub(crate) fn rejectsConnection(error: &CoreLinkError) -> bool {
        matches!(error.code.as_str(), Self::MISMATCH | Self::UPGRADE_REQUIRED)
    }

    /// A handshake error received from the peer describes versions from its
    /// perspective. Present diagnostics relative to this endpoint instead.
    pub(crate) fn receivedRejection(mut error: CoreLinkError) -> CoreLinkError {
        if !Self::rejectsConnection(&error) { return error; }
        let details: serde_json::Value = error.details.take()
            .and_then(|details| operit_link::fromCoreValue(details).ok())
            .unwrap_or(serde_json::Value::Null);
        error.details = operit_link::toCoreValue(Self::receivedProtocolDetails(details)).ok();
        error
    }

    /// The same endpoint orientation applies to mirrored synchronization progress.
    pub(crate) fn receivedProtocolDetails(mut details: serde_json::Value) -> serde_json::Value {
        if !details.is_object() { details = serde_json::json!({}); }
        let remote = details.get("localProtocol").cloned().unwrap_or(serde_json::Value::Null);
        details["localProtocol"] = serde_json::json!(VERSION);
        details["remoteProtocol"] = remote;
        details
    }

    /// Requires every handshake and projection to advertise the unified protocol.
    pub(crate) fn requireAdvertised(protocol: Option<&Self>, phase: &str) -> Result<(), CoreLinkError> {
        let result = protocol.ok_or_else(|| CoreLinkError::new(Self::UPGRADE_REQUIRED, Self::UPGRADE_REQUIRED))
            .and_then(Self::requireCompatible);
        result.map_err(|mut error| {
            operit_util::AppLogger::AppLogger::trace_detail("RuntimePeerService", &format!(
                "protocol.rejected phase={phase:?} localProtocol=v{VERSION} remoteProtocol={:?} code={}",
                protocol.map(|value| value.version), error.code));
            // Presentation belongs to clients; keep diagnostics structured for logs and tooling.
            error.details = Some(operit_link::toCoreValue(serde_json::json!({
                "phase": phase,
                "localProtocol": VERSION,
                "remoteProtocol": protocol.map(|value| value.version),
            })).expect("protocol diagnostics contain only scalar values"));
            error
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_identity_diagnostics_distinguish_request_reply_and_projection() {
        for phase in ["received hello", "received hello reply", "space projection reply"] {
            let failure = PeerProtocol::requireAdvertised(None, phase).unwrap_err();
            assert_eq!(failure.code, "PEER_PROTOCOL_UPGRADE_REQUIRED");
            assert_eq!(failure.message, PeerProtocol::UPGRADE_REQUIRED);
            let details: serde_json::Value = operit_link::fromCoreValue(failure.details.unwrap()).unwrap();
            assert_eq!(details["phase"], phase);
            assert_eq!(details["localProtocol"], VERSION);
            assert!(details["remoteProtocol"].is_null());
        }
        assert!(PeerProtocol::requireAdvertised(Some(&PeerProtocol::current()), "received hello").is_ok());
        let failure = PeerProtocol::requireAdvertised(Some(&PeerProtocol { version: VERSION + 1 }), "received hello reply").unwrap_err();
        assert_eq!(failure.code, "PEER_PROTOCOL_MISMATCH");
        let details: serde_json::Value = operit_link::fromCoreValue(failure.details.unwrap()).unwrap();
        assert_eq!(details["remoteProtocol"], VERSION + 1);
    }

    #[test]
    fn compatibility_requires_only_protocol_version() {
        assert!(PeerProtocol::current().requireCompatible().is_ok());
        let mut peer = PeerProtocol::current();
        peer.version += 1;
        let failure = peer.requireCompatible().unwrap_err();
        assert_eq!(failure.code, PeerProtocol::MISMATCH);
        assert_eq!(failure.message, PeerProtocol::MISMATCH);
        let details: serde_json::Value = operit_link::fromCoreValue(failure.details.unwrap()).unwrap();
        assert_eq!(details["localProtocol"], VERSION);
        assert_eq!(details["remoteProtocol"], peer.version);
        assert_eq!(serde_json::to_value(PeerProtocol::current()).unwrap(), serde_json::json!({"version": VERSION}));
        assert_eq!(PeerProtocol::requireAdvertised(None, "test").unwrap_err().code, "PEER_PROTOCOL_UPGRADE_REQUIRED");
    }

    #[test]
    fn legacy_rejections_keep_unknown_remote_versions_explicit() {
        for details in [None, Some(operit_link::toCoreValue(serde_json::json!("legacy")).unwrap())] {
            let mut error = CoreLinkError::new(PeerProtocol::MISMATCH, PeerProtocol::MISMATCH);
            error.details = details;
            let normalized = PeerProtocol::receivedRejection(error);
            let details: serde_json::Value = operit_link::fromCoreValue(normalized.details.unwrap()).unwrap();
            assert_eq!(details["localProtocol"], VERSION);
            assert!(details["remoteProtocol"].is_null());
        }
        let original = CoreLinkError::new("PEER_REVOKED", "authorization revoked");
        assert_eq!(PeerProtocol::receivedRejection(original.clone()), original);
    }
}

#[cfg(test)]
#[path = "../build.rs"]
mod route_catalog_tests;
