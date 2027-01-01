//! Verifies request budget isolation at the production provider factory boundary.

use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_model::ModelConfigData::{ApiProviderType, ModelRequestSpec, ResolvedModelConfig};
use operit_providers::chat::enhance::MultiServiceManager::MultiServiceManager;
use operit_providers::{chat, runtime_support};
use std::sync::Arc;

#[path = "../../tests/ProviderMediaTestSupport.rs"]
mod fixtures;

/// Fixed clock: a second request in an occupied budget must remain pending.
struct Scheduler;
impl HostRuntimeTaskSchedulerHost for Scheduler {
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        Ok(1000)
    }
    fn scheduleHostRuntimeTask(&self, _: &str, _: HostRuntimeTask) -> HostResult<()> {
        panic!("cold local-model fixture must not run inference")
    }
    fn scheduleHostRuntimeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> {
        panic!("cold local-model fixture must not run inference")
    }
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        _: &str,
        _: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        panic!("cold local-model fixture must not run inference")
    }
    fn scheduleDelayedHostRuntimeTask(
        &self,
        _: &str,
        _: u64,
        _: HostRuntimeTask,
    ) -> HostResult<()> {
        panic!("rate-limiter wait must remain asynchronous")
    }
    fn waitForHostRuntimeDelay(&self, delay_ms: u64) -> HostRuntimeTurnFuture {
        assert_eq!(delay_ms, 60_000);
        Box::pin(std::future::pending())
    }
}

fn install() -> MultiServiceManager {
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(Scheduler));
    MultiServiceManager::new(fixtures::test_runtime_context())
}

fn config(provider: &str, model: &str, limit: i32) -> ResolvedModelConfig {
    ResolvedModelConfig {
        providerId: provider.into(),
        providerName: provider.into(),
        modelId: model.into(),
        apiKey: String::new(),
        apiEndpoint: String::new(),
        apiProviderType: ApiProviderType::LOCAL_MODEL,
        apiProviderTypeId: "LOCAL_MODEL".into(),
        useMultipleApiKeys: false,
        apiKeyPool: Vec::new(),
        currentKeyIndex: 0,
        keyRotationMode: "ROUND_ROBIN".into(),
        httpOptions: Default::default(),
        customHeaders: "{}".into(),
        requestLimitPerMinute: limit,
        maxConcurrentRequests: 0,
        pricing: None,
        context: Default::default(),
        capabilities: Default::default(),
        builtinTools: Vec::new(),
        request: ModelRequestSpec {
            supportsStructuredTools: true,
            ..ModelRequestSpec::default()
        },
        parameters: Vec::new(),
        thinking: Default::default(),
        thinkingLevel: None,
        summary: Default::default(),
        localRuntime: Default::default(),
        priceRate: None,
        rateWindows: Vec::new(),
        pricingFromOverride: false,
    }
}

/// Independent provider configurations can offer exactly the same vendor model id.
#[tokio::test]
async fn providers_with_the_same_model_id_do_not_share_a_rate_window() {
    let manager = install();
    let model = format!("budget-fixture-{}", uuid::Uuid::new_v4());
    let mut first = manager
        .createServiceForConfig(config("provider-a", &model, 1))
        .unwrap();
    let mut second = manager
        .createServiceForConfig(config("provider-b", &model, 1))
        .unwrap();
    let mut same = manager
        .createServiceForConfig(config("provider-a", &model, 1))
        .unwrap();
    drop(
        first
            .send_message(fixtures::send_request(Vec::new()))
            .await
            .unwrap(),
    );
    // The factory produces real cold local-model responses without invoking an inference host.
    let mut independent = second.send_message(fixtures::send_request(Vec::new()));
    assert!(
        matches!(
            futures_util::poll!(&mut independent),
            std::task::Poll::Ready(Ok(_))
        ),
        "another provider spent this provider's request budget"
    );
    let mut shared = same.send_message(fixtures::send_request(Vec::new()));
    assert!(
        futures_util::poll!(&mut shared).is_pending(),
        "same configured model must still share its budget"
    );
}

/// Creating another provider with a different limit must not reset a live request window.
#[tokio::test]
async fn unrelated_provider_limit_does_not_reset_existing_window() {
    let manager = install();
    let model = format!("budget-reset-fixture-{}", uuid::Uuid::new_v4());
    let mut first = manager
        .createServiceForConfig(config("provider-a", &model, 1))
        .unwrap();
    drop(
        first
            .send_message(fixtures::send_request(Vec::new()))
            .await
            .unwrap(),
    );
    let _unrelated = manager
        .createServiceForConfig(config("provider-b", &model, 2))
        .unwrap();
    let mut same = manager
        .createServiceForConfig(config("provider-a", &model, 1))
        .unwrap();
    let mut waiting = same.send_message(fixtures::send_request(Vec::new()));
    assert!(
        futures_util::poll!(&mut waiting).is_pending(),
        "unrelated provider replaced the existing rate window"
    );
}

/// The existing per-model scope inside one provider remains unchanged.
#[tokio::test]
async fn distinct_models_within_one_provider_keep_separate_windows() {
    let manager = install();
    let model = format!("budget-scope-fixture-{}", uuid::Uuid::new_v4());
    let mut first = manager
        .createServiceForConfig(config("provider-a", &model, 1))
        .unwrap();
    let mut second = manager
        .createServiceForConfig(config("provider-a", &format!("{model}-other"), 1))
        .unwrap();
    drop(
        first
            .send_message(fixtures::send_request(Vec::new()))
            .await
            .unwrap(),
    );
    let mut independent = second.send_message(fixtures::send_request(Vec::new()));
    assert!(matches!(
        futures_util::poll!(&mut independent),
        std::task::Poll::Ready(Ok(_))
    ));
}

/// Neither provider ids nor model ids containing ':' should alias another budget.
#[tokio::test]
async fn delimiter_characters_do_not_alias_provider_model_pairs() {
    let manager = install();
    let model = format!("budget-delimiter-{}", uuid::Uuid::new_v4());
    let mut first = manager
        .createServiceForConfig(config("provider:a", &model, 1))
        .unwrap();
    let mut second = manager
        .createServiceForConfig(config("provider", &format!("a:{model}"), 1))
        .unwrap();
    drop(
        first
            .send_message(fixtures::send_request(Vec::new()))
            .await
            .unwrap(),
    );
    let mut independent = second.send_message(fixtures::send_request(Vec::new()));
    assert!(matches!(
        futures_util::poll!(&mut independent),
        std::task::Poll::Ready(Ok(_))
    ));
}
