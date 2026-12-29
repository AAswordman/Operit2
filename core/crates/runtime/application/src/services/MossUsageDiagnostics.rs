//! On-demand diagnostic projection for the identity that owns this Core.
//! A gateway file can contain several identities. No raw lines cross Link.
use super::RuntimeToolSupport;
use operit_host_api::RuntimeStorageHost;
use operit_providers::chat::EnhancedAIService::MossRequestDiagnostics;
use operit_store::repository::{
    ChatHistoryManager::MOSS_CHAT_ID,
    UsageStatisticsStore::{UsageRequestRecord, UsageRequestSource, UsageStatisticsStore},
};
use operit_util::AppLogger::AppLogger;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Interval {
    kind: String,
    from_ms: i64,
    through_ms: i64,
}

impl Interval {
    fn read(command: Value) -> Result<Self, String> {
        let range: Self = serde_json::from_value(command)
            .map_err(|_| "请提供诊断的起止时间。".to_owned())?;
        if range.kind != "usage_diagnostics" || range.from_ms < 0 || range.from_ms > range.through_ms {
            return Err("请检查诊断起止时间的顺序。".into());
        }
        Ok(range)
    }

    fn contains(&self, ms: i64) -> bool {
        (self.from_ms..=self.through_ms).contains(&ms)
    }

    fn select(
        &self, local: &str, ledger: &[UsageRequestRecord], lines: Vec<String>,
    ) -> Vec<MossRequestDiagnostics> {
        let rows: HashMap<_, _> = ledger.iter().filter(|row|
            row.chatId.as_deref() == Some(MOSS_CHAT_ID) && row.originNodeId == local
                && self.contains(row.createdAtMs)
        ).map(|row| (row.id.as_str(), row)).collect();
        lines.into_iter().filter_map(|line| {
            // Re-serialize the typed projection. Unknown fields, including tool
            // data and credentials, cannot be forwarded as part of a log line.
            let event: MossRequestDiagnostics = serde_json::from_str(&line).ok()?;
            if event.node_id.as_deref() != Some(local) || event.request_index == 0
                || event.started_at_ms <= 0
                || !matches!(event.source, UsageRequestSource::CHAT_RESPONSE | UsageRequestSource::TOOL_RESULT_RESPONSE)
            {
                return None;
            }
            if let Some(receipt) = &event.ledger {
                let row = rows.get(receipt.id.as_str())?;
                if receipt.origin_node_id != local || receipt.created_at_ms != row.createdAtMs
                    || event.source != row.source || event.status != row.status
                    || event.reported_usage != row.reportedUsage
                {
                    return None;
                }
            } else if !self.contains(event.started_at_ms) {
                return None;
            }
            // Keep duplicates. The consumer treats ambiguous evidence as
            // unverified rather than choosing the most recent log line.
            Some(event)
        }).collect()
    }
}

impl RuntimeToolSupport {
    pub(super) async fn moss_usage_diagnostics(
        &self, storage: Arc<dyn RuntimeStorageHost>, local: &str, command: Value,
    ) -> Result<Value, String> {
        let range = Interval::read(command)?;
        let sqlite = self.hostManager.runtimeSqliteHost.clone().ok_or("本机用量账本不可用。")?;
        let (archived, eviction, lines) = AppLogger::retained_info_records("MossRequest").await?;
        let ledger = UsageStatisticsStore::new(storage, sqlite)
            .chat_requests_between(MOSS_CHAT_ID, range.from_ms, range.through_ms)?;
        Ok(json!({
            "archived": archived,
            "evictionSeen": eviction,
            "records": range.select(local, &ledger, lines),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moss_records_are_local_to_one_ledger_and_one_closed_interval() {
        let query = |from, through| Interval::read(json!({
            "kind":"usage_diagnostics", "fromMs":from, "throughMs":through
        }));
        assert!(query(105,104).is_err());
        assert!(query(-1,100).is_err());
        assert!(Interval::read(json!({"kind":"usage_diagnostics","fromMs":0,"throughMs":1,"path":"log"})).is_err());
        let range = query(100,110).unwrap();
        let row: UsageRequestRecord = serde_json::from_value(json!({
            "id":"r", "createdAtMs":110, "originNodeId":"local", "source":"CHAT_RESPONSE",
            "providerModel":"OPENAI:test", "provider":"OPENAI", "modelName":"test",
            "functionType":"CHAT", "chatId":MOSS_CHAT_ID, "status":"COMPLETED",
            "inputTokens":0, "outputTokens":0, "cachedInputTokens":0,
        })).unwrap();
        let counts = json!({"input":0,"cachedInput":0,"uncachedInput":0,"output":0});
        let sample = json!({
            "executionId":"x", "requestIndex":1, "source":"CHAT_RESPONSE",
            "unattended":false, "nodeId":"local", "providerId":"p", "modelId":"m",
            "windowEstimate":10,"softLimit":100,"compactedResults":0,
            "estimates":operit_providers::chat::EnhancedAIService::MossBudget::default(),
            "prefix":{"base":"a","deviceModel":"b","memory":"c","toolDefinitions":"d"},
            "startedAtMs":90,"durationMs":20,"status":"COMPLETED","reason":"answer",
            "request":counts, "turn":counts,
            "ledger":{"id":"r","originNodeId":"local","createdAtMs":110},
            "toolArguments":"must not be forwarded",
        });
        let mut lines = vec![sample.to_string(), "clipped".into(), sample.to_string()];
        for (key, value) in [("nodeId",json!("other")),("source",json!("MEMORY_ANALYSIS")),
            ("status",json!("CANCELLED")),("reportedUsage", json!({"totalInputTokens":2}))] {
            let mut other = sample.clone();
            other[key] = value;
            lines.push(other.to_string());
        }
        for (key, value) in [("originNodeId",json!("other")), ("createdAtMs",json!(109)), ("id",json!("wrong"))] {
            let mut other = sample.clone();
            other["ledger"][key] = value;
            lines.push(other.to_string());
        }
        let mut standalone = sample.clone();
        standalone["ledger"] = Value::Null;
        lines.push(standalone.to_string());
        standalone["startedAtMs"] = json!(100);
        lines.push(standalone.to_string());
        let result = range.select("local", std::slice::from_ref(&row), lines);
        assert_eq!(result.len(), 3);
        assert!(result[0].ledger.is_some() && result[1].ledger.is_some() && result[2].ledger.is_none());
        assert!(!json!(result).to_string().contains("toolArguments"));
        assert!(query(100,109).unwrap().select("local", &[row.clone()], vec![sample.to_string()]).is_empty());
        let wrong = UsageRequestRecord {chatId: Some("another-chat".into()), ..row};
        assert!(range.select("local", &[wrong], vec![sample.to_string()]).is_empty());
    }
}
