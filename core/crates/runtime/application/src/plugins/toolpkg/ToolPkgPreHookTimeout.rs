use crate::data::preferences::ApiPreferences::ApiPreferences;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;

/// Tracks one pre-hook deadline shared by all handlers in its dispatch scope.
pub struct ToolPkgPreHookTimeout {
    deadlineMillis: i64,
}

impl ToolPkgPreHookTimeout {
    /// Creates a deadline from the persisted ToolPkg pre-hook timeout preference.
    pub fn fromPreferences(manager: &RuntimePackageManager) -> Result<Self, String> {
        let seconds = ApiPreferences::withStorage(manager.storageHost())
            .getToolPkgPreHookTimeoutSeconds()
            .map_err(|error| format!("Before-hook timeout preference read failed: {error}"))?;
        Ok(Self::fromSeconds(seconds))
    }

    /// Creates a deadline with the supplied whole-second duration.
    pub fn fromSeconds(seconds: i32) -> Self {
        let durationMillis = i64::from(seconds.clamp(1, 60)) * 1000;
        Self {
            deadlineMillis: currentTimeMillis() + durationMillis,
        }
    }

    /// Reports whether a hook stage runs under the shared before-hook deadline policy.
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

    /// Creates a deadline only for explicitly declared pre-action hook stages.
    pub fn forStage(stage: &str, manager: &RuntimePackageManager) -> Result<Option<Self>, String> {
        if Self::stageCreatesDeadline(stage) {
            Self::fromPreferences(manager).map(Some)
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
                    .remainingTimeoutMillis()
                    .ok_or_else(|| manager.reportToolPkgHookTimeout(packageName, hookId, stage))?;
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
                    .await?;
                if budget.remainingTimeoutMillis().is_none() {
                    return Err(manager.reportToolPkgHookTimeout(packageName, hookId, stage));
                }
                Ok(result)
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

    /// Returns the timeout milliseconds derived from the remaining shared deadline.
    #[allow(non_snake_case)]
    pub fn remainingTimeoutMillis(&self) -> Option<u64> {
        let remainingMillis = self.deadlineMillis - currentTimeMillis();
        u64::try_from(remainingMillis)
            .ok()
            .filter(|millis| *millis > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::{currentTimeMillis, ToolPkgPreHookTimeout};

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

    /// Reuses an exhausted deadline without consuming a fresh plugin's budget.
    #[test]
    fn independent_deadlines_and_duration_bounds() {
        let expired = ToolPkgPreHookTimeout {
            deadlineMillis: currentTimeMillis() - 1,
        };
        for (seconds, maximum) in [(0, 1000), (4, 4000), (61, 60000)] {
            let fresh = ToolPkgPreHookTimeout::fromSeconds(seconds);
            let remaining = fresh.remainingTimeoutMillis().unwrap();
            assert!(remaining > 0 && remaining <= maximum);
            assert_eq!(expired.remainingTimeoutMillis(), None);
        }
    }
}
