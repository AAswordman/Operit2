use super::network_control_ui::{
    network_capabilities, network_device_id, network_device_label_by_id, network_device_labels,
    network_role_id, network_role_summary, new_network_control_id,
};
use crate::CoreCommandOutput;
use operit_node_runtime::RuntimeRemoteLinkService::RuntimeRemoteLinkService;
use operit_store::NetworkControlStore::{NetworkControlIdentityAssignment, NetworkControlRole};

/// Executes policy management on the owner's shared services.
pub(super) async fn run(
    service: &RuntimeRemoteLinkService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    const USAGE: &str =
        "usage: operit2 cli link control <show|bootstrap|audit|identity|device|policy>";
    match args.first().map(String::as_str) {
        Some("show") if args.len() == 1 => {
            let state = service.deviceSpaceControl()?;
            output.setJsonStdout(serde_json::json!(state));
            output.push_stdout_line(format!(
                "Network control: {} · {} identities · {} devices",
                if state.initialized {
                    "ready"
                } else {
                    "not initialized"
                },
                state.roles.len(),
                service.deviceSpaceTopology()?.devices.len(),
            ));
            output.push_stdout_line(format!(
                "Transaction retention: {} days",
                state.transactionRetentionDays(),
            ));
            Ok(())
        }
        Some("bootstrap") if args.len() == 1 => {
            let state = service.bootstrapDeviceSpaceControl().await?;
            output.setJsonStdout(serde_json::json!(state));
            output.push_stdout_line("Network control initialized");
            Ok(())
        }
        Some("audit") if args.len() == 1 => {
            let audit = service.deviceSpaceControlAudit()?;
            output.setJsonStdout(serde_json::json!(audit));
            for record in audit {
                output.push_stdout_line(format!(
                    "{} · {}",
                    if record.accepted {
                        "accepted"
                    } else {
                        "rejected"
                    },
                    record.summary,
                ));
            }
            Ok(())
        }
        Some("identity") => identity(service, &args[1..], output).await,
        Some("device") => device(service, &args[1..], output).await,
        Some("policy") => policy(service, &args[1..], output).await,
        _ => Err(USAGE.to_string()),
    }
}

/// Runs identity definition, assignment, and revocation commands.
async fn identity(
    service: &RuntimeRemoteLinkService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    const USAGE: &str = "usage: operit2 cli link control identity <list|define <name> <all|audit|relay|storage|execute|view|manage-identities|assign-identity|approve|join>...|set <device-name> <identity-name>|clear <device-name>>";
    match args {
        [command] if command == "list" => {
            let state = service.deviceSpaceControl()?;
            output.setJsonStdout(serde_json::json!(state.roles));
            for role in state.roles.values() {
                output.push_stdout_line(format!("{}", network_role_summary(role)));
            }
            Ok(())
        }
        [command, displayName, capabilities @ ..]
            if command == "define" && !capabilities.is_empty() =>
        {
            let roleId = new_network_control_id("role");
            let capabilities = network_capabilities(capabilities)?;
            service
                .defineDeviceSpaceRole(NetworkControlRole {
                    roleId: roleId.clone(),
                    displayName: displayName.clone(),
                    capabilities,
                })
                .await?;
            output.setJsonStdout(serde_json::json!({
                "roleId": roleId,
                "name": displayName,
                "defined": true
            }));
            output.push_stdout_line(format!("Identity created: {displayName}"));
            Ok(())
        }
        [command, deviceName, roleName] if command == "set" => {
            let state = service.deviceSpaceControl()?;
            let topology = service.deviceSpaceTopology()?;
            let deviceId = network_device_id(&topology, deviceName)?;
            let roleId = network_role_id(&state, roleName)?;
            let roleLabel = state
                .roles
                .get(&roleId)
                .map(|role| role.displayName.clone())
                .ok_or_else(|| format!("network role does not exist: {roleName}"))?;
            service
                .setDeviceSpaceIdentity(NetworkControlIdentityAssignment {
                    nodeId: deviceId.clone(),
                    roleId: roleId.clone(),
                })
                .await?;
            output.setJsonStdout(serde_json::json!({
                "deviceId": deviceId,
                "identityId": roleId,
                "set": true
            }));
            output.push_stdout_line(format!("Set identity \"{roleLabel}\" on \"{deviceName}\""));
            Ok(())
        }
        [command, deviceName] if command == "clear" => {
            let topology = service.deviceSpaceTopology()?;
            let deviceId = network_device_id(&topology, deviceName)?;
            service.clearDeviceSpaceIdentity(deviceId.clone()).await?;
            output.setJsonStdout(serde_json::json!({ "deviceId": deviceId, "cleared": true }));
            output.push_stdout_line(format!(
                "Reset identity of \"{deviceName}\" to the default user"
            ));
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    }
}

/// Runs member removal and connection prohibition commands.
async fn device(
    service: &RuntimeRemoteLinkService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    const USAGE: &str = "usage: operit2 cli link control device <list|admit <device-name>|remove <device-name>|disconnect <device-name>>";
    match args {
        [command] if command == "list" => {
            let topology = service.deviceSpaceTopology()?;
            output.setJsonStdout(serde_json::json!(topology.devices));
            for label in network_device_labels(&topology).values() {
                output.push_stdout_line(format!("{label}"));
            }
            Ok(())
        }
        [command, deviceName] if matches!(command.as_str(), "admit" | "remove" | "disconnect") => {
            let topology = service.deviceSpaceTopology()?;
            let deviceId = network_device_id(&topology, deviceName)?;
            let deviceLabel = network_device_label_by_id(&topology, &deviceId)?;
            if command == "admit" {
                service.admitDeviceSpaceMember(deviceId).await?;
            } else if command == "remove" {
                service.removeDeviceSpaceMember(deviceId).await?;
            } else {
                service.disconnectDeviceSpaceNode(deviceId).await?;
            }
            output.setJsonStdout(serde_json::json!({ command: true }));
            output.push_stdout_line(format!("{} device \"{}\"", command, deviceLabel));
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    }
}

/// Lists effective policy values and updates one explicitly named policy.
async fn policy(
    service: &RuntimeRemoteLinkService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    const USAGE: &str = "usage: operit2 cli link control policy <list|set <policy-name> <value>>\n\
        sync.transactionRetentionDays expects a positive integer in days.";
    match args {
        [command] if command == "list" => {
            let policies = service.deviceSpaceControl()?.policies;
            output.setJsonStdout(serde_json::json!(policies));
            for (name, value) in policies {
                output.push_stdout_line(format!("{name}: {value}"));
            }
            Ok(())
        }
        [command, policyId, value] if command == "set" => {
            service
                .updateDeviceSpacePolicy(policyId.clone(), value.clone())
                .await?;
            output.setJsonStdout(serde_json::json!({ "policy": policyId, "updated": true }));
            output.push_stdout_line(format!("Policy updated: {policyId}"));
            Ok(())
        }
        _ => Err(USAGE.to_string()),
    }
}
