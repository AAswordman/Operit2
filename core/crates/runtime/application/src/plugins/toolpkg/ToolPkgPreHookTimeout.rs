use crate::data::preferences::ApiPreferences::ApiPreferences;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;

use std::collections::HashMap;
use tokio::sync::Mutex;

/// Each plugin shares its own allowance across its sequential hooks in one dispatch.
pub struct ToolPkgPreHookTimeout {
    limitMillis: u64,
    remaining: Mutex<HashMap<String, u64>>,
}

impl ToolPkgPreHookTimeout {
    /// Reads the per-plugin allowance from the persisted ToolPkg pre-hook timeout preference.
    pub async fn fromPreferences(manager: &RuntimePackageManager) -> Result<Self, String> {
        let seconds = ApiPreferences::withStorage(manager.storageHost())
            .getToolPkgPreHookTimeoutSeconds().await
            .map_err(|error| format!("Before-hook timeout preference read failed: {error}"))?;
        Ok(Self::fromSeconds(seconds))
    }

    /// Sets the allowance without charging time spent waiting for other plugins.
    pub fn fromSeconds(seconds: i32) -> Self {
        Self {
            limitMillis: seconds.clamp(1, 60) as u64 * 1000,
            remaining: Mutex::new(HashMap::new()),
        }
    }

    /// Reports whether a hook stage runs under the per-plugin timeout policy.
    fn stageCreatesDeadline(stage: &str) -> bool {
        matches!(
            stage,
            "before_process"
                | "before_prepare_history"
                | "before_finalize_prompt"
                | "before_send_to_model"
                | "before_prepare_summary_prompt"
                | "before_compose_system_prompt"
                | "compose_system_prompt_sections"
                | "build_tool_prompt"
                | "before_compose_tool_prompt"
                | "filter_tool_prompt_items"
                | "filter_tool_call_tools"
        )
    }

    /// Creates a budget only for explicitly declared pre-action hook stages.
    pub async fn forStage(stage: &str, manager: &RuntimePackageManager) -> Result<Option<Self>, String> {
        if Self::stageCreatesDeadline(stage) {
            Self::fromPreferences(manager).await.map(Some)
        } else {
            Ok(None)
        }
    }

    /// Executes a hook under its stage policy and propagates notified deadline failures.
    pub async fn runHook(
        budget: Option<&Self>,
        manager: &RuntimePackageManager,
        packageName: &str,
        functionName: &str,
        event: &str,
        stage: &str,
        hookId: &str,
        functionSource: Option<&str>,
        payload: serde_json::Value,
    ) -> Result<Option<String>, String> {
        match budget {
            Some(budget) => {
                let timeout = budget
                    .remainingMillis(packageName, 0).await
                    .ok_or_else(|| manager.reportToolPkgHookTimeout(packageName, hookId, stage))?;
                let started = currentTimeMillis();
                let result = manager
                    .runToolPkgMainHookWithTimeoutMillis(
                        packageName,
                        functionName,
                        event,
                        Some(stage),
                        Some(hookId),
                        functionSource,
                        payload,
                        None,
                        None,
                        None,
                        timeout,
                    )
                    .await;
                let elapsed = currentTimeMillis().saturating_sub(started).max(0) as u64;
                let remaining = budget.remainingMillis(packageName, elapsed).await;
                if remaining.is_none() && result.is_ok() {
                    return Err(manager.reportToolPkgHookTimeout(packageName, hookId, stage));
                }
                result
            }
            None => {
                manager
                    .runToolPkgMainHook(
                        packageName,
                        functionName,
                        event,
                        Some(stage),
                        Some(hookId),
                        functionSource,
                        payload,
                        None,
                        None,
                        None,
                    )
                    .await
            }
        }
    }

    /// Deducts only the current invocation. Never hold the lock across plugin execution.
    async fn remainingMillis(&self, package: &str, elapsed: u64) -> Option<u64> {
        let mut remaining = self.remaining.lock().await;
        let millis = remaining.get(package).copied().unwrap_or(self.limitMillis)
            .saturating_sub(elapsed);
        if elapsed > 0 {
            remaining.insert(package.to_owned(), millis);
        }
        (millis > 0).then_some(millis)
    }
}

#[cfg(test)]
mod tests {
    use super::ToolPkgPreHookTimeout;

    /// Keeps after-event notifications and custom notification stages outside the before-hook deadline policy.
    #[test]
    fn notification_stages_do_not_create_deadlines() {
        for stage in [
            "after_process",
            "after_prepare_history",
            "after_compose_system_prompt",
            "after_compose_tool_prompt",
            "after_generate_summary",
            "custom_notification",
        ] {
            assert!(
                !ToolPkgPreHookTimeout::stageCreatesDeadline(stage),
                "{stage}"
            );
        }
    }

    /// Interleaved plugins cannot consume or refresh each other's allowance.
    #[tokio::test]
    async fn pre_hook_budgets_are_isolated_by_plugin() {
        assert!(ToolPkgPreHookTimeout::stageCreatesDeadline("filter_tool_call_tools"));
        let budget = ToolPkgPreHookTimeout::fromSeconds(4);
        assert_eq!(budget.remainingMillis("a", 3500).await, Some(500));
        assert_eq!(budget.remainingMillis("b", 0).await, Some(4000));
        assert_eq!(budget.remainingMillis("b", 3900).await, Some(100));
        assert_eq!(budget.remainingMillis("a", 0).await, Some(500));
        assert_eq!(budget.remainingMillis("a", 500).await, None);
        assert_eq!(budget.remainingMillis("a", 0).await, None);
        assert_eq!(budget.remainingMillis("b", 0).await, Some(100));
    }

    /// New dispatches start with the configured allowance bounded to 1 to 60 seconds.
    #[tokio::test]
    async fn pre_hook_duration_bounds() {
        for (seconds, maximum) in [(0, 1000), (4, 4000), (61, 60000)] {
            let budget = ToolPkgPreHookTimeout::fromSeconds(seconds);
            assert_eq!(budget.remainingMillis("a", 0).await, Some(maximum));
            assert_eq!(budget.remainingMillis("a", maximum + 1).await, None);
        }
    }
}
