use crate::CoreCommandOutput;
use operit_node_runtime::RuntimeRemoteLinkService::RuntimeRemoteLinkService;

/// Runs diagnosis against the owner's current authority and application records.
pub(super) async fn run(
    service: &RuntimeRemoteLinkService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let repair = args.iter().any(|arg| arg == "--repair");
    if args.iter().any(|arg| arg != "--repair") || args.len() > 1 {
        return Err("usage: operit2 cli link doctor [--repair]".into());
    }
    let diagnosis = operit_node_runtime::SpaceDoctor::diagnose(service, repair).await;
    let report = diagnosis.map_err(|error| format!("space diagnosis failed: {error}"))?;
    if output.isJsonMode() {
        output.writeJson(serde_json::json!(&report));
        return Ok(());
    }
    output.push_stdout_line(format!(
        "Space: {} ({}) revision {}",
        report.spaceName, report.spaceId, report.spaceRevision
    ));
    output.push_stdout_line(format!(
        "Policy replay: {} · members records={} replay={}",
        if report.policyReadable {
            "readable"
        } else {
            "UNREADABLE"
        },
        report.recordMembers.len(),
        report.replayMembers.len()
    ));
    for journal in &report.journals {
        output.push_stdout_line(format!(
            "Journal {}: {} lines, {} decoded, {} findings",
            journal.deviceId,
            journal.totalLines,
            journal.decodedLines,
            journal.findings.len()
        ));
    }
    output.push_stdout_line(format!(
        "Projection: {} entries, {} journal-only, {} projection-only",
        report.projection.projectionEntries,
        report.projection.journalOnlyOperationIds.len(),
        report.projection.projectionOnlyOperationIds.len()
    ));
    for pair in &report.pairs {
        output.push_stdout_line(format!(
            "Peer {}: member={} online={} inbound={} outbound={}",
            pair.deviceId, pair.member, pair.online, pair.pairedInbound, pair.pairedOutbound
        ));
    }
    if report.findings.is_empty() {
        output.push_stdout_line("Findings: none");
    } else {
        for finding in &report.findings {
            output.push_stdout_line(format!(
                "[{}] {}: {}",
                finding.severity, finding.check, finding.summary
            ));
        }
    }
    output.push_stdout_line(format!(
        "Counters: divergences={} quarantined={} repairs={} failed={} reconciles={} rounds={} incomplete={}",
        report.counters.divergencesDetected, report.counters.linesQuarantined,
        report.counters.repairsRun, report.counters.repairsFailed,
        report.counters.reconcileExchanges, report.counters.reconcileRounds,
        report.counters.reconcileIncomplete
    ));
    if let Some(repair) = &report.repair {
        output.push_stdout_line(format!(
            "Repair: selfcheck={} quarantined={} restoredFromBackup={} ({})",
            repair.selfcheckPassed,
            repair.linesQuarantined,
            repair.restoredFromBackup,
            repair.detail
        ));
        for backup in &repair.backupPaths {
            output.push_stdout_line(format!("  backup: {backup}"));
        }
    }
    Ok(())
}
