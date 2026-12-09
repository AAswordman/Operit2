//! Shared Space eligibility; transport credentials and local execution stay with their owners.
use operit_link::CoreLinkError;
use operit_store::CoreSpaceStore::CoreSpaceStore;
use operit_store::NetworkControlStore::NetworkControlStore;

/// Pairing alone cannot authorize a Space entry. Both endpoints must
/// be admitted and active in the same initialized control projection.
pub(crate) fn spaceChannelScope(
    controlStore: &NetworkControlStore,
    local: &str,
    peer: &str,
) -> Result<Option<String>, CoreLinkError> {
    controlStore.withCurrentSpaceIdState(|spaceId, control| -> Result<Option<String>, String> {
        if peer == local || !control.initialized || control.spaceId != spaceId {
            return Ok(None);
        }
        for node in [local, peer] {
            if !controlStore.memberInSpace(node, spaceId)?
                || !control.memberNodeIds.contains(node)
                || control.disconnectedNodeIds.contains(node)
            {
                return Ok(None);
            }
        }
        Ok(Some(spaceId.to_owned()))
    }).map_err(CoreLinkError::internal)?.map_err(CoreLinkError::internal)
}

/// One control projection is used for target, first-hop and transit eligibility.
#[cfg(feature = "full")]
pub(crate) struct RoutingPolicy {
    pub(crate) space: operit_store::CoreSpaceStore::CoreSpace,
    pub(crate) blocked: std::collections::BTreeSet<String>,
    transit: std::collections::BTreeSet<String>,
}

#[cfg(feature = "full")]
impl RoutingPolicy {
    pub(crate) fn load(store: &NetworkControlStore) -> Result<Self, String> {
        let (space, blocked, transit) = store.routingPolicySnapshot()?;
        Ok(Self { space, blocked, transit })
    }

    pub(crate) fn routePlan(
        &self,
        local: &str,
        store: &CoreSpaceStore,
        target: &str,
        peers: &std::collections::BTreeSet<String>,
    ) -> Result<Option<operit_store::CoreSpaceStore::CoreSpaceRoutePlan>, String> {
        if target == local || self.blocked.contains(target) || !self.space.members.iter().any(|node| node == target) {
            return Ok(None);
        }
        store.routePlanInSpace(
            &self.space,
            target.to_owned(),
            peers.difference(&self.blocked).cloned().collect(),
            self.transit.difference(&self.blocked).cloned().collect(),
        )
    }
}
