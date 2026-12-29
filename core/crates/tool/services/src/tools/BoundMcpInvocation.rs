//! A bound MCP call goes through the ordinary lifecycle, access preflight
//! and foreground wait. It never activates the server as a public package.
use super::*;

fn endpoint(name: &str) -> Result<(&str, &str), String> {
    let invalid = "A bound MCP call requires an exact server and tool name.";
    let (server, method) = name.split_once(':').ok_or(invalid)?;
    if method.contains(':')
        || [server, method]
            .iter()
            .any(|part| part.is_empty() || part.trim() != *part)
    {
        return Err(invalid.into());
    }
    Ok((server, method))
}

impl AIToolHandler {
    /// Only native Core callers can supply an authenticated origin. The
    /// application has already checked the binding and live tool schema.
    #[allow(non_snake_case)]
    pub async fn executeBoundMcpInvocation(
        &self,
        request: &ToolCall,
        origin: &str,
    ) -> Result<Vec<ToolResult>, String> {
        endpoint(&request.name)?;
        let context = self.boundMcpContext(origin)?;
        self.executePackageInBackground(
            request,
            ToolExecutionPolicy::Ai,
            context,
            request.name.clone(),
            Some(origin),
        )
        .await
    }

    /// DeviceTools::open captures the authenticated origin on the receiving
    /// invocation. Match it exactly and do not pass its routing state to MCP.
    #[allow(non_snake_case)]
    pub(super) fn boundMcpContext(&self, origin: &str) -> Result<ToolInvocationContext, String> {
        if origin.is_empty()
            || origin.trim() != origin
            || ToolExecutionManager::background_run().is_some()
            || self.authenticatedExtensionOwner.is_some()
        {
            return Err("A bound MCP call requires a foreground device origin.".into());
        }
        let caller = ToolInvocationContext::capture(self.clone());
        let active = ToolExecutionManager::currentToolInvocationContext();
        match (active.as_ref(), caller.turnSnapshot()) {
            (Some(device), None)
                if device.terminal_origin() == Some(origin)
                    && device.host().authenticatedExtensionOwner.is_none() =>
            {
                Ok(ToolInvocationContext::nativeMcp(self.clone()))
            }
            (Some(chat), Some(turn))
                if chat.terminal_origin().is_none()
                    && chat.isAiCall()
                    && turn.callerChatId.as_deref()
                        == Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID) =>
            {
                Ok(caller)
            }
            (None, turn) if turn.is_none_or(|turn| turn.isStandaloneCli()) => {
                Ok(ToolInvocationContext::nativeMcp(self.clone()))
            }
            _ => Err("A nested tool cannot open a device trial.".into()),
        }
    }

    /// Resolve this call directly against the existing MCP manager. Do not
    /// change the ordinary chat's registry or dispatch to a same-named script.
    #[allow(non_snake_case)]
    pub(super) fn boundMcpExecutor(
        &self,
        name: &str,
    ) -> Result<Arc<RegisteredToolExecutor>, String> {
        let (server, _) = endpoint(name)?;
        let host = self.getContext();
        let manager = MCPManager::getInstance(host.clone());
        if !manager.isServerRegistered(server) {
            return Err("The bound MCP service is no longer registered.".into());
        }
        Ok(Arc::new(RegisteredToolExecutor::Asynchronous(Box::new(
            MCPToolExecutor::new(manager, host),
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_tools_are_never_package_proxies_or_builtin_commands() {
        assert_eq!(endpoint("book.club:read").unwrap(), ("book.club", "read"));
        for name in [
            "package_proxy",
            "read_file",
            ":read",
            "x:",
            "x:read:other",
            "x: read",
            "x :read",
        ] {
            assert!(endpoint(name).is_err(), "{name}");
        }
    }
}
