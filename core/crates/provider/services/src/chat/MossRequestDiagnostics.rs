//! One diagnostic per physical Moss request. The existing TurnTokenUsage owns
//! settlement, the ledger and retry accounting. No prompt or tool text is logged.
use super::*;
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_store::repository::UsageStatisticsStore::UsageRequestRecord;
use sha2::{Digest, Sha256};
use std::cell::RefCell;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MossBudget {
    pub base: i64,
    pub device_model: i64,
    pub recent: i64,
    pub digest: i64,
    pub memory: i64,
    pub current_input: i64,
    pub tool_definitions: i64,
    pub tool_calls: i64,
    pub tool_results: i64,
    pub attachments: i64,
}

impl MossBudget {
    fn difference(&self, old: &Self) -> Self {
        Self {
            base: self.base - old.base,
            device_model: self.device_model - old.device_model,
            recent: self.recent - old.recent,
            digest: self.digest - old.digest,
            memory: self.memory - old.memory,
            current_input: self.current_input - old.current_input,
            tool_definitions: self.tool_definitions - old.tool_definitions,
            tool_calls: self.tool_calls - old.tool_calls,
            tool_results: self.tool_results - old.tool_results,
            attachments: self.attachments - old.attachments,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MossPrefix {
    pub base: String,
    pub device_model: String,
    pub memory: String,
    pub tool_definitions: String,
}

fn fingerprint(digest: Sha256) -> String {
    format!("{:x}", digest.finalize())[..16].to_owned()
}

pub(super) fn schema_fingerprint(schema: &str) -> String {
    fingerprint(Sha256::new().chain_update(schema.as_bytes()))
}

/// Use the same semantic counters and visible schema as the UI breakdown.
/// These are component estimates, not a second provider token calculation.
pub(super) fn components(history: &[PromptTurn], window: &PreparedRequestWindow) -> (MossBudget, MossPrefix) {
    let counts = window.historyCounts;
    let mut budget = MossBudget {
        tool_definitions: window.schemaTokens,
        tool_calls: counts.toolTokens,
        tool_results: counts.toolResultTokens,
        attachments: counts.fileTokens,
        ..Default::default()
    };
    let mut base = Sha256::new();
    let mut memory = Sha256::new();
    let mut identity = Sha256::new();
    for turn in history {
        match turn.kind {
            PromptTurnKind::SYSTEM => {
                let (rules, notes, runtime) = moss_prompt::sections(turn);
                base.update(rules.as_bytes());
                memory.update(notes.as_bytes());
                identity.update(runtime.as_bytes());
                budget.memory += ChatUtils::estimate_token_count(notes);
                budget.device_model += ChatUtils::estimate_token_count(runtime);
            }
            PromptTurnKind::SUMMARY => budget.digest += ChatUtils::estimate_token_count(&turn.content),
            _ => {}
        }
    }
    if let Some(input) = history.iter().rev().find(|turn|
        turn.kind == PromptTurnKind::USER && !turn.content.trim().is_empty()) {
        budget.current_input = crate::chat::enhance::RequestWindow::estimate_user_turn_file_and_text_tokens(&input.content).1;
    }
    budget.base = (counts.systemPromptTokens - budget.memory - budget.device_model).max(0);
    budget.recent = (counts.conversationTokens - budget.digest - budget.current_input).max(0);
    (budget, MossPrefix {
        base: fingerprint(base), device_model: fingerprint(identity),
        memory: fingerprint(memory), tool_definitions: window.schemaFingerprint.clone(),
    })
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MossTokenCounts {
    pub input: i64,
    pub cached_input: i64,
    pub uncached_input: i64,
    pub output: i64,
}

impl MossTokenCounts {
    fn new(input: i64, cached_input: i64, output: i64) -> Self {
        Self { input, cached_input, uncached_input: (input - cached_input).max(0), output }
    }
}

/// An exact ledger receipt is present only for a successful record write.
/// Missing provider counters remain unknown, independent of local estimates.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MossLedgerReceipt {
    pub id: String,
    pub origin_node_id: String,
    pub created_at_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MossRequestDiagnostics {
    #[serde(flatten)]
    pub identity: MossRequestIdentity,
    pub execution_id: String,
    pub user_timestamp: Option<i64>,
    pub request_index: u32,
    pub source: UsageRequestSource,
    pub unattended: bool,
    pub node_id: Option<String>,
    pub provider_id: String,
    pub model_id: String,
    pub window_estimate: i64,
    pub window_change: Option<i64>,
    pub model_limit: Option<i64>,
    pub remaining_estimate: Option<i64>,
    pub soft_limit: i64,
    pub compacted_results: usize,
    pub estimates: MossBudget,
    pub changes: Option<MossBudget>,
    pub prefix: MossPrefix,
    pub started_at_ms: i64,
    pub first_body_ms: Option<i64>,
    pub duration_ms: i64,
    pub status: UsageRequestStatus,
    pub reason: String,
    pub request: MossTokenCounts,
    pub turn: MossTokenCounts,
    pub reported_usage: Option<ProviderUsageSnapshot>,
    pub ledger: Option<MossLedgerReceipt>,
}

impl MossRequestDiagnostics {
    /// Only the read-only accounting data is model-visible. Do not expose
    /// provider configuration IDs, task association, fingerprints or node IDs.
    pub(super) fn for_model(&self) -> Value {
        json!({
            "scope": "latest_local_foreground_request",
            "model": self.model_id,
            "requestIndex": self.request_index,
            "windowEstimate": self.window_estimate,
            "remainingEstimate": self.remaining_estimate,
            "modelLimit": self.model_limit,
            "requestCounters": self.request,
            "turnCountersThroughRequest": self.turn,
            "reportedUsage": self.reported_usage,
            "status": self.status, "reason": self.reason,
        })
    }
}

tokio::task_local! {
    static RECEIPT: RefCell<Option<MossLedgerReceipt>>;
    static TOOL_USAGE: Value;
}

/// Called at the successful ledger write inside TurnTokenUsage. This scope
/// exists only while settling this single physical request.
pub(crate) fn moss_usage_recorded(row: &UsageRequestRecord) {
    let _ = RECEIPT.try_with(|slot| {
        slot.replace(Some(MossLedgerReceipt {
            id: row.id.clone(), origin_node_id: row.originNodeId.clone(),
            created_at_ms: row.createdAtMs,
        }));
    });
}

pub(super) async fn with_usage<T>(usage: Value, future: impl std::future::Future<Output = T>) -> T {
    TOOL_USAGE.scope(usage, future).await
}

/// Only set inside a foreground Moss tool execution. The runtime's existing
/// memory tool checks the chat, participant and command permissions.
pub fn current_moss_request_usage() -> Option<Value> {
    TOOL_USAGE.try_with(Clone::clone).ok()
}

struct Pending {
    usage: TurnTokenUsage,
    request: Arc<RequestTokenUsage>,
    service: SharedAIServiceHandle,
    diagnostic: MossRequestDiagnostics,
    checkpoints: Vec<(String, Option<i64>)>,
}

#[derive(Default)]
struct State {
    pending: Option<Pending>,
    last: Option<MossRequestDiagnostics>,
}

/// Clones belong to one execution, including its cancellation owner.
#[derive(Clone, Default)]
pub(super) struct Tracker {
    state: Arc<Mutex<State>>,
    settle: Arc<tokio::sync::Mutex<()>>,
}

impl std::fmt::Debug for Tracker {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.debug_struct("MossRequestTracker").finish_non_exhaustive()
    }
}

impl Tracker {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("Moss request state mutex poisoned")
    }

    pub(super) fn last(&self) -> Option<MossRequestDiagnostics> { self.state().last.clone() }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare(
        &self, scope: MossScope, execution_id: &str, identity: MossRequestIdentity,
        node_id: Option<String>, config: &ResolvedModelConfig,
        window: &PreparedRequestWindow, history: &[PromptTurn], estimate: i64,
        compacted: usize, source: UsageRequestSource,
    ) -> MossRequestDiagnostics {
        let (estimates, prefix) = components(history, window);
        let limit = config.context.maxContextTokens;
        let model_limit = (limit > 0).then_some(i64::from(limit));
        let state = self.state();
        let last = state.last.as_ref();
        MossRequestDiagnostics {
            identity, execution_id: execution_id.to_owned(), user_timestamp: None,
            request_index: last.map_or(1, |r| r.request_index + 1),
            source, unattended: scope == MossScope::Background, node_id,
            provider_id: config.providerId.clone(), model_id: config.modelId.clone(),
            window_estimate: estimate, window_change: last.map(|r| estimate - r.window_estimate),
            model_limit, remaining_estimate: model_limit.map(|v| (v - estimate).max(0)),
            soft_limit: scope.soft_limit(limit), compacted_results: compacted,
            changes: last.map(|r| estimates.difference(&r.estimates)), estimates, prefix,
            started_at_ms: 0, first_body_ms: None, duration_ms: 0,
            status: UsageRequestStatus::CANCELLED, reason: "cancelled".into(),
            request: Default::default(), turn: Default::default(), reported_usage: None, ledger: None,
        }
    }

    pub(super) fn start(
        &self, mut diagnostic: MossRequestDiagnostics, service: SharedAIServiceHandle,
        usage: &TurnTokenUsage, request: &Arc<RequestTokenUsage>,
    ) {
        diagnostic.started_at_ms = currentTimeMillis();
        self.state().pending = Some(Pending {
            usage: usage.clone(), request: request.clone(), service, diagnostic, checkpoints: Vec::new(),
        });
    }

    pub(super) fn observe(&self, event: &AiResponseEvent) {
        let mut state = self.state();
        let Some(pending) = state.pending.as_mut() else { return; };
        let report = &mut pending.diagnostic;
        match event {
            AiResponseEvent::Checkpoint(key) => pending.checkpoints.push((key.clone(), report.first_body_ms)),
            AiResponseEvent::Restore(key) => {
                if let Some(i) = pending.checkpoints.iter().rposition(|(id, _)| id == key) {
                    report.first_body_ms = pending.checkpoints[i].1;
                    pending.checkpoints.truncate(i + 1);
                }
            }
            _ if report.first_body_ms.is_none() && has_body(event) => {
                report.first_body_ms = Some((currentTimeMillis() - report.started_at_ms).max(0));
            }
            _ => {}
        }
    }

    /// Cancellations can race the response collector. Keep the pending entry
    /// until settlement has returned so cancellation of the future itself is safe.
    pub(super) async fn finish(
        &self, runtime: &dyn ProviderRuntimeSupport, status: UsageRequestStatus, reason: &'static str,
    ) -> Option<TokenCounts> {
        let _guard = self.settle.lock().await;
        let (usage, request, service) = {
            let state = self.state();
            let pending = state.pending.as_ref()?;
            (pending.usage.clone(), pending.request.clone(), pending.service.clone())
        };
        request.markStatus(status);
        // The provider snapshot has optional fields. Live token counters and
        // the ledger's zero-filled columns cannot tell us what it reported.
        let reported = service.lock().await.reported_token_usage();
        let (tokens, ledger) = RECEIPT.scope(RefCell::new(None), async {
            let tokens = usage.finishRequest(&request, runtime).await;
            (tokens, RECEIPT.with(|slot| slot.take()))
        }).await;
        let mut state = self.state();
        let mut report = state.pending.take().expect("serialized Moss accounting").diagnostic;
        report.duration_ms = (currentTimeMillis() - report.started_at_ms).max(0);
        report.status = status;
        report.reason = reason.to_owned();
        report.reported_usage = reported;
        report.ledger = ledger;
        report.request = MossTokenCounts::new(tokens.input, tokens.cached_input, tokens.output);
        let total = usage.snapshot();
        report.turn = MossTokenCounts::new(total.inputTokens, total.cachedInputTokens, total.outputTokens);
        let record = serde_json::to_string(&report).expect("Moss diagnostic serializes");
        state.last = Some(report);
        drop(state);
        AppLogger::i("MossRequest", &record);
        Some(tokens)
    }
}

fn has_body(event: &AiResponseEvent) -> bool {
    match event {
        AiResponseEvent::Text { kind: MessagePartKind::Markdown, text }
        | AiResponseEvent::TextDelta { kind: MessagePartKind::Markdown, text, .. } => !text.trim().is_empty(),
        AiResponseEvent::Part(part) => part.kind == MessagePartKind::Markdown
            && !part.incomplete && !part.content.trim().is_empty(),
        _ => false,
    }
}

pub(super) fn completion(parts: &[MessagePart]) -> &'static str {
    if parts.iter().any(MessagePart::isValidatedToolCall) { "tool_calls" }
    else if parts.iter().any(|p| p.kind == MessagePartKind::Markdown && !p.content.trim().is_empty()) { "answer" }
    else if parts.iter().any(|p| p.kind == MessagePartKind::Thinking && !p.content.trim().is_empty()) { "thinking_only" }
    else { "empty" }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Model;
    impl crate::chat::llmprovider::AIService::AIService for Model {
        fn provider_model(&self) -> String { "test:model".into() }
    }

    fn sample(tracker: &Tracker, size: i64) -> MossRequestDiagnostics {
        let mut config = model_identity_tests::model_config("provider", "model");
        config.context.maxContextTokens = 32_000;
        config.apiKey = "never-log-provider-credentials".into();
        let history = vec![
            PromptTurn::new(PromptTurnKind::SYSTEM, "private rules"),
            PromptTurn::new(PromptTurnKind::USER, "private conversation"),
        ];
        let mut window = PreparedRequestWindow::for_scope(Some(MossScope::Foreground));
        window.advance(&history, vec![]);
        tracker.prepare(MossScope::Foreground, "execution", MossRequestIdentity {
            turn_id: Some("turn".into()), ..Default::default()
        }, Some("node".into()), &config, &window, &history, size, 0, UsageRequestSource::CHAT_RESPONSE)
    }

    #[test]
    fn restored_drafts_thinking_and_status_do_not_count_as_first_body() {
        let tracker = Tracker::default();
        let usage = TurnTokenUsage::default();
        let service: SharedAIServiceHandle = Arc::new(tokio::sync::Mutex::new(Box::new(Model)));
        let token = usage.beginRequest(service.clone(), FunctionType::CHAT, UsageRequestSource::CHAT_RESPONSE, None);
        tracker.start(sample(&tracker, 9_000), service, &usage, &token);
        let first = || tracker.state().pending.as_ref().unwrap().diagnostic.first_body_ms;
        tracker.observe(&AiResponseEvent::thinking("internal"));
        tracker.observe(&AiResponseEvent::text("  "));
        tracker.observe(&AiResponseEvent::Part(MessagePart::status("s".into(), 0, "working".into(), BTreeMap::new())));
        assert!(first().is_none());
        tracker.observe(&AiResponseEvent::Checkpoint("retry".into()));
        tracker.observe(&AiResponseEvent::text("discarded"));
        assert!(first().is_some());
        tracker.observe(&AiResponseEvent::Restore("retry".into()));
        assert!(first().is_none());
        tracker.observe(&AiResponseEvent::TextDelta {
            kind: MessagePartKind::Markdown, partId: "answer".into(), text: "answer".into(),
        });
        assert!(first().is_some());
    }

    #[test]
    fn estimated_window_request_turn_and_reported_counts_are_distinct() {
        let tracker = Tracker::default();
        let mut first = sample(&tracker, 9000);
        assert_eq!(first.remaining_estimate, Some(23_000));
        assert_eq!(first.request_index, 1);
        assert!(first.changes.is_none() && first.window_change.is_none());
        first.request = MossTokenCounts::new(7500, 5000, 350);
        first.turn = MossTokenCounts::new(24_000, 13_000, 1300);
        let model = first.for_model();
        assert_eq!(model["requestCounters"]["uncachedInput"], 2500);
        assert_eq!(model["turnCountersThroughRequest"]["input"], 24_000);
        assert!(model["reportedUsage"].is_null() && model.get("providerId").is_none());
        first.reported_usage = Some(ProviderUsageSnapshot {
            totalInputTokens: Some(7500), cachedInputTokens: Some(0), ..Default::default()
        });
        assert_eq!(first.for_model()["reportedUsage"]["cachedInputTokens"], 0);
        let log = serde_json::to_string(&first).unwrap();
        assert!(!log.contains("private") && !log.contains("never-log-provider-credentials"));
        tracker.state().last = Some(first);
        let next = sample(&tracker, 8_000);
        assert_eq!(next.window_change, Some(-1000));
        assert_eq!(next.request_index, 2);
        assert_eq!(next.changes, Some(MossBudget::default()));
    }
}
