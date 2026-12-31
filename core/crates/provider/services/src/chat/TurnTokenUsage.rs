use futures_util::future::BoxFuture;
use std::sync::Arc;

use crate::snapshot::Snapshot;

use super::enhance::MultiServiceManager::SharedAIServiceHandle;
use super::llmprovider::AIService::TokenCounts;
use crate::runtime_support::ProviderRuntimeSupport;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::FunctionType::FunctionType;
use operit_model::ProviderQuota::UsageRequestStatus;
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_store::repository::UsageStatisticsStore::{
    UsageRequestCapture, UsageRequestSource, UsageStatisticsStore,
};
use operit_util::AppLogger::AppLogger;

const TAG: &str = "TurnTokenUsage";

/// Token totals owned by one logical turn, including requests interrupted by cancellation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnTokenSnapshot {
    pub inputTokens: i64,
    pub outputTokens: i64,
    pub cachedInputTokens: i64,
}

/// Shares one turn's accounting with its producer and the message persistence owner.
#[derive(Clone, Debug, Default)]
pub struct TurnTokenUsage(Arc<Snapshot<TurnTokenUsageState>>);

#[derive(Clone, Debug, Default)]
struct TurnTokenUsageState {
    snapshot: TurnTokenSnapshot,
    lastRequestTokens: Option<(i64, i64)>,
}

/// Serializes settlement of a physical request across completion and cancellation.
#[derive(Clone)]
struct RequestExecutionTelemetry {
    startedAtMs: i64,
    firstOutputAtMs: Option<i64>,
    measuredInput: Option<i64>,
    stream: bool,
    status: UsageRequestStatus,
    providerId: String,
    keyId: String,
    keyFingerprint: String,
}

pub(super) struct RequestTokenUsage {
    service: SharedAIServiceHandle,
    functionType: FunctionType,
    source: UsageRequestSource,
    chatId: Option<String>,
    telemetry: Snapshot<RequestExecutionTelemetry>,
    result: tokio::sync::Mutex<Option<RequestSettlement>>,
}

/// Retains settlement across cancellation of the first collector.
struct RequestSettlement {
    tokens: TokenCounts,
    pendingRecord: Option<BoxFuture<'static, Result<(), String>>>,
}

impl RequestSettlement {
    /// Drives any pending ledger write to completion once.
    async fn persist(&mut self) {
        if let Some(record) = &mut self.pendingRecord {
            if let Err(error) = record.await {
                AppLogger::w(TAG, &error);
            }
            self.pendingRecord = None;
        }
    }
}

impl RequestTokenUsage {
    /// Constructs accounting for a physical provider request.
    pub(super) fn new(
        service: SharedAIServiceHandle,
        functionType: FunctionType,
        source: UsageRequestSource,
        chatId: Option<String>,
    ) -> Arc<Self> {
        Arc::new(Self {
            service,
            functionType,
            source,
            chatId,
            telemetry: Snapshot::new(RequestExecutionTelemetry {
                startedAtMs: currentTimeMillis(),
                firstOutputAtMs: None,
                measuredInput: None,
                stream: false,
                status: UsageRequestStatus::COMPLETED,
                providerId: String::new(),
                keyId: String::new(),
                keyFingerprint: String::new(),
            }),
            result: tokio::sync::Mutex::new(None),
        })
    }

    /// Finishes an accounting write already started by a cancelled collector.
    pub(super) async fn finishStartedRecord(&self) {
        if let Some(settlement) = self.result.lock().await.as_mut() {
            settlement.persist().await;
        }
    }

    /// Identifies the service that supplied this request's measurement.
    pub(super) fn service(&self) -> &SharedAIServiceHandle {
        &self.service
    }

    /// Returns a single prompt measurement, excluding aggregate retry charges.
    pub(super) fn measured_input(&self) -> Option<i64> {
        self.telemetry.load().measuredInput
    }

    pub(super) fn markFirstOutput(&self) {
        let firstOutputAtMs = currentTimeMillis();
        self.telemetry.update(|telemetry| {
            if telemetry.firstOutputAtMs.is_none() {
                telemetry.firstOutputAtMs = Some(firstOutputAtMs);
            }
        });
    }

    pub(super) fn setAttribution(
        &self,
        stream: bool,
        providerId: String,
        keyId: String,
        keyFingerprint: String,
    ) {
        self.telemetry.update(|telemetry| {
            telemetry.stream = stream;
            if !providerId.is_empty() {
                telemetry.providerId = providerId.clone();
            }
            if !keyId.is_empty() {
                telemetry.keyId = keyId.clone();
            }
            if !keyFingerprint.is_empty() {
                telemetry.keyFingerprint = keyFingerprint.clone();
            }
        });
    }

    pub(super) fn markStatus(&self, status: UsageRequestStatus) {
        self.telemetry.update(|telemetry| {
            telemetry.status = status;
        });
    }
}

impl std::fmt::Debug for RequestTokenUsage {
    /// Prints request identity without requiring the provider service to implement Debug.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RequestTokenUsage")
            .field("source", &self.source)
            .field("chatId", &self.chatId)
            .finish_non_exhaustive()
    }
}

impl TurnTokenUsage {
    /// Returns this turn's settled totals, independently of any newer turn.
    pub fn snapshot(&self) -> TurnTokenSnapshot {
        self.0.load().snapshot.clone()
    }

    /// Sets explicit totals when resuming an already-accounted turn.
    pub(super) fn setSnapshot(&self, snapshot: TurnTokenSnapshot) {
        self.0.update(|state| {
            state.lastRequestTokens = Some((snapshot.inputTokens, snapshot.outputTokens));
            state.snapshot = snapshot.clone();
        });
    }

    /// Clears displayed totals without detaching an active request from its turn owner.
    pub(super) fn reset(&self) {
        self.0.update(|state| {
            state.snapshot = TurnTokenSnapshot::default();
            state.lastRequestTokens = None;
        });
    }

    /// Returns the latest settled physical request's input and output counters.
    pub(super) fn perRequestTokens(&self) -> Option<(i64, i64)> {
        self.0.load().lastRequestTokens
    }

    /// Registers a request while its provider handle is locked and its execution is active.
    #[cfg(test)]
    pub(super) fn beginRequest(
        &self,
        service: SharedAIServiceHandle,
        functionType: FunctionType,
        source: UsageRequestSource,
        chatId: Option<String>,
    ) -> Arc<RequestTokenUsage> {
        let request = RequestTokenUsage::new(service, functionType, source, chatId);
        self.resetRequestTokens();
        request
    }

    /// Clears the completed request totals as the next physical request starts.
    pub(super) fn resetRequestTokens(&self) {
        self.0.update(|state| state.lastRequestTokens = None);
    }

    /// Records one physical request once, even when cancellation races its collector.
    pub(super) async fn finishRequest(
        &self,
        request: &RequestTokenUsage,
        runtime: Arc<dyn ProviderRuntimeSupport>,
    ) -> TokenCounts {
        self.settleRequest(request, |providerModel, tokens, reportedUsage| {
            let telemetry = request.telemetry.load();
            let completedAtMs = currentTimeMillis();
            let functionType = request.functionType.clone();
            let source = request.source.clone();
            let chatId = request.chatId.clone();
            Box::pin(async move {
                let reportedUsage = reportedUsage.as_ref();
                if reportedUsage.is_some() {
                    if let Err(error) = runtime.updateTokensForProviderModel(
                        &providerModel,
                        tokens.input,
                        tokens.output,
                        tokens.cached_input,
                    ).await {
                        AppLogger::w(
                            TAG,
                            &format!(
                                "Failed to update cumulative token usage for {providerModel}: {error}"
                            ),
                        );
                    }
                }
                let totalDurationMs = (completedAtMs - telemetry.startedAtMs).max(0);
                let waitDurationMs = telemetry
                    .firstOutputAtMs
                    .map(|first| (first - telemetry.startedAtMs).max(0))
                    .unwrap_or(totalDurationMs);
                let outputDurationMs = telemetry
                    .firstOutputAtMs
                    .map(|first| (completedAtMs - first).max(0))
                    .unwrap_or(0);
                let pricing = match providerModel.split_once(':') {
                    Some((_, modelId)) => runtime
                        .resolvedModelConfig(&telemetry.providerId, modelId)
                        .await
                        .ok()
                        .and_then(|config| operit_model::ProviderQuota::resolve_effective_model_pricing_now(&config)),
                    None => None,
                };
                let (estimatedCost, currency) = match pricing.as_ref().and_then(|pricing| {
                    reportedUsage.and_then(|usage| usage.estimated_cost(pricing))
                        .map(|cost| (cost, operit_model::ProviderQuota::pricing_currency_code(&pricing.currency).to_string()))
                }) {
                    Some(cost) => cost,
                    None => (0.0, String::new()),
                };
                runtime.recordProviderModelRequest(UsageRequestCapture {
                        reportedUsage: reportedUsage.cloned(),
                        providerModel: providerModel.clone(),
                        functionType,
                        source,
                        chatId,
                        inputTokens: tokens.input,
                        outputTokens: tokens.output,
                        cachedInputTokens: tokens.cached_input,
                        cacheWriteTokens: reportedUsage.and_then(|u| u.cacheWriteTokens).unwrap_or(0),
                        reasoningTokens: reportedUsage.and_then(|u| u.reasoningTokens).unwrap_or(0),
                        waitDurationMs,
                        outputDurationMs,
                        totalDurationMs,
                        status: telemetry.status,
                        originNodeId: String::new(),
                        providerId: telemetry.providerId.clone(),
                        keyId: telemetry.keyId.clone(),
                        keyFingerprint: telemetry.keyFingerprint.clone(),
                        estimatedCost,
                        currency,
                        stream: telemetry.stream,
                    })
                    .await
                    .map_err(|error| format!("Failed to record request usage for {providerModel}: {error}"))
                    .map(|_| ())
            })
        })
        .await
    }

    /// Supplies a simple recorder for token settlement tests.
    #[cfg(test)]
    async fn finishRequestWith(
        &self,
        request: &RequestTokenUsage,
        record: impl FnOnce(&str, &TokenCounts) -> Result<(), String>,
    ) -> TokenCounts {
        self.settleRequest(request, |providerModel, tokens, _| {
            Box::pin(std::future::ready(record(&providerModel, &tokens)))
        }).await
    }

    /// Settles one report, resuming any persistence interrupted by a cancelled collector.
    async fn settleRequest(
        &self,
        request: &RequestTokenUsage,
        record: impl FnOnce(String, TokenCounts, Option<ProviderUsageSnapshot>) -> BoxFuture<'static, Result<(), String>>,
    ) -> TokenCounts {
        let mut result = request.result.lock().await;
        if result.is_none() {
            let (providerModel, reportedUsage) = {
                let service = request.service.lock().await;
                (service.provider_model(), service.reported_token_usage())
            };
            let tokens = TokenCounts::from_reported(reportedUsage.as_ref());
            let measured = reportedUsage.as_ref()
                .filter(|usage| usage.attemptCount.is_none_or(|attempts| attempts == 1))
                .and_then(|usage| usage.totalInputTokens)
                .filter(|&input| input > 0);
            request.telemetry.update(|telemetry| telemetry.measuredInput = measured);
            self.0.update(|state| {
                state.snapshot.inputTokens += tokens.input;
                state.snapshot.outputTokens += tokens.output;
                state.snapshot.cachedInputTokens += tokens.cached_input;
                state.lastRequestTokens = reportedUsage
                    .as_ref()
                    .map(|_| (tokens.input, tokens.output));
            });
            *result = Some(RequestSettlement {
                pendingRecord: Some(record(providerModel, tokens.clone(), reportedUsage)),
                tokens,
            });
        }
        let settlement = result.as_mut().expect("request settlement initialized");
        settlement.persist().await;
        settlement.tokens.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::llmprovider::AIService::AIService;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CounterService(Option<Arc<Snapshot<TokenCounts>>>);

    impl AIService for CounterService {
        /// Exposes a local estimate distinct from every server report.
        fn input_token_count(&self) -> i64 {
            90_227
        }

        /// Returns the current request's report independently of the estimate.
        fn reported_token_usage(&self) -> Option<ProviderUsageSnapshot> {
            let counts = self.0.as_ref()?.load();
            Some(ProviderUsageSnapshot {
                totalInputTokens: Some(counts.input),
                cachedInputTokens: Some(counts.cached_input),
                outputTokens: Some(counts.output),
                reasoningIncludedInOutput: true,
                ..Default::default()
            })
        }

        /// Identifies the request's provider for accounting assertions.
        fn provider_model(&self) -> String {
            "TEST:model".into()
        }
    }

    /// Builds independently mutable provider counters without network or storage dependencies.
    fn counterService(
        input: i64,
        output: i64,
        cached: i64,
    ) -> (SharedAIServiceHandle, Arc<Snapshot<TokenCounts>>) {
        let counters = Arc::new(Snapshot::new(TokenCounts {
            input,
            output,
            cached_input: cached,
        }));
        let service: SharedAIServiceHandle = Arc::new(tokio::sync::Mutex::new(Box::new(
            CounterService(Some(counters.clone())),
        )));
        (service, counters)
    }

    /// An unreported tool request must not dilute a previous request's cache hit rate.
    /// Dropping the first collector leaves its ledger write available to the cancellation path.
    #[tokio::test]
    async fn cancelled_collector_resumes_the_same_ledger_write() {
        let usage = TurnTokenUsage::default();
        let service: SharedAIServiceHandle = Arc::new(tokio::sync::Mutex::new(Box::new(CounterService(None))));
        let request = usage.beginRequest(service, FunctionType::CHAT, UsageRequestSource::CHAT_RESPONSE, None);
        let (release, pending) = tokio::sync::oneshot::channel();
        let started = Arc::new(AtomicUsize::new(0));
        let recorded = started.clone();
        let mut first = Box::pin(usage.settleRequest(&request, |_, _, _| {
            Box::pin(async move {
                recorded.fetch_add(1, Ordering::SeqCst);
                pending.await.expect("release the pending ledger write");
                Ok(())
            })
        }));
        assert!(futures_util::poll!(first.as_mut()).is_pending());
        assert_eq!(started.load(Ordering::SeqCst), 1);
        drop(first);
        release.send(()).expect("ledger write remains live");
        request.finishStartedRecord().await;
        usage.finishRequestWith(&request, |_, _| panic!("ledger write already completed")).await;
    }

    #[tokio::test]
    async fn unreported_tool_request_keeps_measured_totals() {
        let usage = TurnTokenUsage::default();
        let (service, _) = counterService(100, 20, 97);
        let first = usage.beginRequest(service, FunctionType::CHAT, UsageRequestSource::CHAT_RESPONSE, None);
        usage.finishRequestWith(&first, |_, _| Ok(())).await;

        let tool = usage.beginRequest(
            Arc::new(tokio::sync::Mutex::new(Box::new(CounterService(None)))),
            FunctionType::CHAT,
            UsageRequestSource::TOOL_RESULT_RESPONSE,
            None,
        );
        usage.settleRequest(&tool, |_, tokens, report| {
            assert!(report.is_none());
            assert_eq!((tokens.input, tokens.output, tokens.cached_input), (0, 0, 0));
            Box::pin(async { Ok(()) })
        }).await;
        assert_eq!(usage.perRequestTokens(), None);
        assert_eq!(usage.snapshot(), TurnTokenSnapshot {
            inputTokens: 100, outputTokens: 20, cachedInputTokens: 97,
        });
    }

    /// Records interrupted first-request usage exactly once when both terminal owners settle it.
    #[tokio::test]
    async fn cancellation_racing_completion_records_request_once() {
        let usage = TurnTokenUsage::default();
        let (service, _) = counterService(120, 35, 40);
        let request = usage.beginRequest(
            service,
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            Some("chat-a".into()),
        );
        let writes = AtomicUsize::new(0);
        let providerLock = request.service.lock().await;
        let record = |provider: &str, tokens: &TokenCounts| {
            assert_eq!(provider, "TEST:model");
            assert_eq!(
                (tokens.input, tokens.output, tokens.cached_input),
                (120, 35, 40)
            );
            writes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        let (cancelled, completed, _) = tokio::join!(
            usage.finishRequestWith(&request, record),
            usage.finishRequestWith(&request, record),
            async {
                tokio::task::yield_now().await;
                drop(providerLock);
            },
        );
        assert_eq!(cancelled, completed);
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert_eq!(
            usage.snapshot(),
            TurnTokenSnapshot {
                inputTokens: 120,
                outputTokens: 35,
                cachedInputTokens: 40
            }
        );
    }

    /// Includes previous tool rounds and the interrupted current request without recounting old usage.
    #[tokio::test]
    async fn interrupted_tool_round_accumulates_all_requests_once() {
        let usage = TurnTokenUsage::default();
        let (service, counters) = counterService(100, 20, 30);
        let first = usage.beginRequest(
            service.clone(),
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            None,
        );
        usage.finishRequestWith(&first, |_, _| Ok(())).await;
        counters.store(TokenCounts {
            input: 150,
            output: 12,
            cached_input: 80,
        });
        let second = usage.beginRequest(
            service,
            FunctionType::CHAT,
            UsageRequestSource::TOOL_RESULT_RESPONSE,
            None,
        );
        usage.finishRequestWith(&second, |_, _| Ok(())).await;
        usage
            .finishRequestWith(&first, |_, _| {
                panic!("settled request must not be recorded again")
            })
            .await;
        usage
            .finishRequestWith(&second, |_, _| {
                panic!("pausing during tools must not recount the last request")
            })
            .await;
        assert_eq!(
            usage.snapshot(),
            TurnTokenSnapshot {
                inputTokens: 250,
                outputTokens: 32,
                cachedInputTokens: 110
            }
        );
        assert_eq!(usage.perRequestTokens(), Some((150, 12)));
    }

    /// Keeps the original turn stable when a newer turn reuses the provider's mutable counters.
    #[tokio::test]
    async fn late_completion_cannot_modify_a_new_turn() {
        let old = TurnTokenUsage::default();
        let new = TurnTokenUsage::default();
        let (service, counters) = counterService(10, 5, 2);
        let first = old.beginRequest(
            service.clone(),
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            None,
        );
        old.finishRequestWith(&first, |_, _| Ok(())).await;
        counters.store(TokenCounts {
            input: 200,
            output: 50,
            cached_input: 20,
        });
        let second = new.beginRequest(
            service,
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            None,
        );
        new.finishRequestWith(&second, |_, _| Ok(())).await;
        old.finishRequestWith(&first, |_, _| {
            panic!("late finalizer must use the recorded result")
        })
        .await;
        assert_eq!(old.snapshot().inputTokens, 10);
        assert_eq!(new.snapshot().inputTokens, 200);
    }

    /// Returns actual usage after storage failure without repeating writes or reading newer counters.
    #[tokio::test]
    async fn failed_persistence_returns_tokens_without_recounting() {
        let usage = TurnTokenUsage::default();
        let (service, counters) = counterService(20, 7, 3);
        let request = usage.beginRequest(
            service,
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            None,
        );
        let tokens = usage
            .finishRequestWith(&request, |_, _| Err("storage unavailable".into()))
            .await;
        assert_eq!(
            (tokens.input, tokens.output, tokens.cached_input),
            (20, 7, 3)
        );
        counters.store(TokenCounts {
            input: 100,
            output: 50,
            cached_input: 10,
        });
        assert_eq!(
            usage
                .finishRequestWith(&request, |_, _| panic!(
                    "a failed write must not be retried implicitly"
                ))
                .await,
            tokens
        );
        assert_eq!(
            usage.snapshot(),
            TurnTokenSnapshot {
                inputTokens: 20,
                outputTokens: 7,
                cachedInputTokens: 3,
            }
        );
        assert_eq!(usage.perRequestTokens(), Some((20, 7)));
    }

    /// Shares successful settlement between cancellation and completion even when recording fails.
    #[tokio::test]
    async fn failed_persistence_racing_completion_settles_once() {
        let usage = TurnTokenUsage::default();
        let (service, _) = counterService(20, 7, 3);
        let request = usage.beginRequest(
            service,
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            None,
        );
        let writes = AtomicUsize::new(0);
        let providerLock = request.service.lock().await;
        let record = |_: &str, _: &TokenCounts| {
            writes.fetch_add(1, Ordering::SeqCst);
            Err("database locked".into())
        };
        let (cancelled, completed, _) = tokio::join!(
            usage.finishRequestWith(&request, record),
            usage.finishRequestWith(&request, record),
            async {
                tokio::task::yield_now().await;
                drop(providerLock);
            },
        );
        assert_eq!(cancelled, completed);
        assert_eq!(
            (completed.input, completed.output, completed.cached_input),
            (20, 7, 3)
        );
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert_eq!(usage.snapshot().inputTokens, 20);
    }

    /// Continues accounting later tool rounds after an earlier telemetry write failed.
    #[tokio::test]
    async fn failed_persistence_does_not_block_the_next_request() {
        let usage = TurnTokenUsage::default();
        let (service, counters) = counterService(20, 7, 3);
        let first = usage.beginRequest(
            service.clone(),
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            None,
        );
        usage
            .finishRequestWith(&first, |_, _| Err("storage unavailable".into()))
            .await;
        counters.store(TokenCounts {
            input: 100,
            output: 50,
            cached_input: 10,
        });
        let second = usage.beginRequest(
            service,
            FunctionType::CHAT,
            UsageRequestSource::TOOL_RESULT_RESPONSE,
            None,
        );
        let tokens = usage.finishRequestWith(&second, |_, _| Ok(())).await;
        assert_eq!(
            (tokens.input, tokens.output, tokens.cached_input),
            (100, 50, 10)
        );
        assert_eq!(
            usage.snapshot(),
            TurnTokenSnapshot {
                inputTokens: 120,
                outputTokens: 57,
                cachedInputTokens: 13,
            }
        );
        assert_eq!(usage.perRequestTokens(), Some((100, 50)));
    }

    /// Starts an unsent turn at zero without inheriting another turn's counters.
    #[test]
    fn unsent_turn_has_no_recorded_request() {
        let usage = TurnTokenUsage::default();
        assert_eq!(usage.snapshot(), TurnTokenSnapshot::default());
        assert_eq!(usage.perRequestTokens(), None);
    }
}
