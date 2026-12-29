//! Narrow projections for a native-authenticated, active ToolPkg. A claimed
//! package name or chat id in script parameters has no authority here.
use super::*;
use operit_plugin_sdk::js_sdk::results::JsonResultData;
use serde_json::Value;

const DENIED: &str = "仅允许已启用且声明 user_times 的插件在 MOSS 主对话读取发言时间。";
const NARROW: &str = "此插件只声明了受限的 MOSS 输入，不能通过聊天历史接口读取 MOSS 正文。";

fn input_scope(context: &ToolInvocationContext) -> Result<Option<Value>, String> {
    let Some(owner) = context.host().authenticatedExtensionOwner.as_deref() else {
        return Ok(None);
    };
    let registry = context.host().getOrCreatePackageManager();
    let manager = registry.load();
    let plugin = manager
        .getEnabledToolPkgContainerRuntimes()
        .into_iter()
        .find(|p| p.packageName == owner)
        .ok_or(DENIED)?;
    Ok(plugin.manifestExtensions.get("moss_inputs").cloned())
}

fn explicit_times(scope: Option<&Value>) -> bool {
    scope.is_some_and(|v| {
        v.as_array()
            .is_some_and(|entries| matches!(entries.as_slice(),[item] if item=="user_times"))
    })
}

pub(crate) fn history_access(context: &ToolInvocationContext, chat: &str) -> Result<(), String> {
    if chat == MOSS_CHAT_ID && input_scope(context)?.is_some() {
        return Err(NARROW.into());
    }
    Ok(())
}

fn validate(
    chat: Option<&str>,
    background: bool,
    direct: bool,
    empty: bool,
    scope: Option<&Value>,
) -> Result<(), String> {
    if chat != Some(MOSS_CHAT_ID) || background || !direct || !empty || !explicit_times(scope) {
        return Err(DENIED.into());
    }
    Ok(())
}

pub(crate) struct UserTimes;
impl SharedToolExecutor for UserTimes {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        validate(
            context
                .turnSnapshot()
                .and_then(|t| t.callerChatId.as_deref()),
            ToolExecutionManager::background_run().is_some(),
            !check_access,
            request.parameters.is_empty(),
            input_scope(context)?.as_ref(),
        )?;
        Ok(PreparedToolInvocation {
            access: Some(ToolAccessSpec {
                effect: ToolEffect::READ,
                boundary: ToolBoundary::None,
            }),
            invoke: Box::pin(async move {
                let value = context.host().runtimeSupport().moss_user_times();
                vec![match value {
                    Ok(times) if times.len() <= 2 => ToolResult {
                        toolName: request.name.clone(),
                        success: true,
                        error: None,
                        result: ToolResultData::JsonResultData(JsonResultData {
                            value: serde_json::json!(times),
                        }),
                    },
                    Ok(_) => toolErrorResult(&request.toLegacyTool(), DENIED.into()),
                    Err(err) => toolErrorResult(&request.toLegacyTool(), err),
                }]
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moss_user_times_are_sdk_only_and_never_accept_scope_expansion() {
        let declared = serde_json::json!(["user_times"]);
        let valid = Some(&declared);
        assert!(validate(Some(MOSS_CHAT_ID), false, true, true, valid).is_ok());
        for chat in [None, Some("other"), Some("moss-main-branch")] {
            assert!(validate(chat, false, true, true, valid).is_err());
        }
        for (background, direct, empty) in [
            (true, true, true),
            (false, false, true),
            (false, true, false),
        ] {
            assert!(validate(Some(MOSS_CHAT_ID), background, direct, empty, valid).is_err())
        }
        assert!(validate(Some(MOSS_CHAT_ID), false, true, true, None).is_err());
        for extra in [
            serde_json::json!(["user_times", "body"]),
            serde_json::json!(["body"]),
            Value::Null,
        ] {
            assert!(validate(Some(MOSS_CHAT_ID), false, true, true, Some(&extra)).is_err());
        }
    }
}
