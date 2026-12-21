//! Owner-approved inputs for MCP calls. No chat history or other server context is shared.
use super::*;
use operit_model::ModelParameter::{ModelParameter, ParameterValueType};
use serde_json::{json, Value};

pub(super) struct SamplingOptions {
    max_tokens: u64,
    temperature: Option<f64>,
}

impl SamplingOptions {
    /// Applies per-call limits without raising an existing user limit.
    pub(super) fn apply(&self, parameters: &mut Vec<ModelParameter<Value>>) {
        let mut limit = self.max_tokens;
        for item in parameters.iter_mut() {
            if matches!(
                item.apiName.as_str(),
                "max_tokens" | "max_completion_tokens" | "max_output_tokens"
            ) {
                if item.isEnabled {
                    if let Some(current) = item.currentValue.as_u64().filter(|n| *n > 0) {
                        limit = limit.min(current);
                    }
                }
            }
        }
        let mut set = |key: &str, value: Value, kind| {
            if let Some(item) = parameters.iter_mut().find(|p| p.apiName == key) {
                item.currentValue = value;
                item.isEnabled = true;
            } else {
                parameters.push(ModelParameter::new(
                    key.into(),
                    key.into(),
                    key.into(),
                    value.clone(),
                    value,
                    true,
                    kind,
                ));
            }
        };
        set("max_tokens", json!(limit), ParameterValueType::INT);
        if let Some(value) = self.temperature {
            set("temperature", json!(value), ParameterValueType::FLOAT);
        }
    }
}

/// Validates the basic sampling capability before asking for consent.
fn sampling_request(params: &Value) -> Result<(RuntimeChatCallRequest, SamplingOptions), String> {
    if params.get("tools").is_some() || params.get("toolChoice").is_some() {
        return Err("MCP sampling tools are not supported".into());
    }
    let max_tokens = params["maxTokens"]
        .as_u64()
        .filter(|v| *v > 0 && *v <= i32::MAX as u64)
        .ok_or("Invalid MCP sampling maxTokens")?;
    let temperature = params
        .get("temperature")
        .map(|v| v.as_f64().ok_or("Invalid MCP temperature"))
        .transpose()?;
    let mut turns = Vec::new();
    if let Some(prompt) = params.get("systemPrompt") {
        turns.push(PromptTurn::new(
            PromptTurnKind::SYSTEM,
            prompt.as_str().ok_or("Invalid MCP system prompt")?,
        ));
    }
    for message in params["messages"]
        .as_array()
        .filter(|m| !m.is_empty())
        .ok_or("Missing MCP sampling messages")?
    {
        let role = match message["role"].as_str() {
            Some("user") => PromptTurnKind::USER,
            Some("assistant") => PromptTurnKind::ASSISTANT,
            _ => return Err("Unsupported MCP sampling role".into()),
        };
        let content = &message["content"];
        let blocks = content
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_else(|| std::slice::from_ref(content));
        let mut text = String::new();
        for block in blocks {
            if block["type"] != "text" {
                return Err("MCP sampling requires text".into());
            }
            text.push_str(block["text"].as_str().ok_or("Invalid MCP sampling text")?);
        }
        if text.is_empty() {
            return Err("Empty MCP sampling message".into());
        }
        turns.push(PromptTurn::new(role, text));
    }
    Ok((
        RuntimeChatCallRequest {
            snapshots: None,
            functionType: FunctionType::CHAT,
            turns,
            recordTokenUsage: true,
            enableThinking: false,
        },
        SamplingOptions {
            max_tokens,
            temperature,
        },
    ))
}

impl RuntimeToolSupport {
    /// Uses the same owner scope as the originating tool execution.
    async fn request_input(&self, server: &str, kind: &str, data: Value) -> Result<Value, String> {
        crate::services::OwnerViewHosts::ownerSystemOperation(
            &self.hostManager.ownerInteractionScope,
            "request_input",
            json!({"server":server,"kind":kind,"data":data}),
        )
        .await
        .map_err(|e| e.to_string())
    }

    /// Resolves only bound local directories, never an implicit home or filesystem root.
    fn workspace_roots(&self) -> Result<Vec<Value>, String> {
        let mut roots = Vec::new();
        if let Some(context) =
            operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext()
        {
            let vfs = self.hostManager.vfs().map_err(|e| e.to_string())?;
            for path in context
                .workspacePath
                .into_iter()
                .chain(context.workspaceFolders)
            {
                if path.is_empty() {
                    continue;
                }
                let Ok(file) = vfs.file(&path) else { continue };
                let Some(uri) = file.directoryUri() else {
                    continue;
                };
                let root = json!({"uri":uri});
                if !roots.contains(&root) {
                    roots.push(root);
                }
            }
        }
        Ok(roots)
    }
}

#[async_trait::async_trait]
impl McpInputHandler for RuntimeToolSupport {
    /// URL elicitation and sampling tools/context are deliberately not advertised.
    fn capabilities(&self) -> Value {
        json!({"elicitation":{"form":{}}, "roots":{}, "sampling":{}})
    }

    /// Requires explicit user consent for each disclosure and each model call.
    async fn respond(&self, server: &str, method: &str, params: &Value) -> Result<Value, String> {
        match method {
            "elicitation/create" => {
                if !params["message"].is_string() || params["requestedSchema"]["type"] != "object" {
                    return Err("Invalid MCP elicitation form".into());
                }
                self.request_input(
                    server,
                    "form",
                    json!({
                        "message":params["message"], "schema":params["requestedSchema"]
                    }),
                )
                .await
            }
            "roots/list" => {
                let mut roots = self.workspace_roots()?;
                if !roots.is_empty()
                    && self.request_input(server, "roots", json!(roots)).await?["action"]
                        != "accept"
                {
                    roots.clear();
                }
                Ok(json!({"roots":roots}))
            }
            "sampling/createMessage" => {
                let (request, options) = sampling_request(params)?;
                let preview = json!({"systemPrompt":params["systemPrompt"],"messages":params["messages"],
                    "maxTokens":options.max_tokens,"temperature":options.temperature});
                if self.request_input(server, "sampling", preview).await?["action"] != "accept" {
                    return Err("MCP sampling declined".into());
                }
                let invoke = self.prepareFunctionalModel(request, Some(options));
                let (mut sender, receiver) = tokio::sync::oneshot::channel();
                let scheduler = self.hostManager.hostRuntimeTaskSchedulerHost.as_ref()
                    .ok_or("MCP sampling scheduler unavailable")?;
                scheduler.scheduleHostRuntimeAsyncTask("mcp-sampling", Box::new(move || Box::pin(async move {
                    tokio::select! {
                        biased;
                        _ = sender.closed() => {},
                        result = invoke() => { let _ = sender.send(result); }
                    }
                }))).map_err(|e| e.to_string())?;
                let (model, text) = receiver.await.map_err(|e| e.to_string())??;
                if self
                    .request_input(server, "result", json!({"model":model,"text":text}))
                    .await?["action"]
                    != "accept"
                {
                    return Err("MCP sampling result withheld".into());
                }
                Ok(json!({"model":model,"role":"assistant","content":{"type":"text","text":text}}))
            }
            _ => Err("Unsupported MCP input method".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sampling uses only supplied messages and respects configured token ceilings.
    #[test]
    fn sampling_keeps_user_limits() {
        let (request, options) = sampling_request(&json!({
            "maxTokens":100, "temperature":0.25, "systemPrompt":"Brief",
            "messages":[{"role":"user","content":[{"type":"text","text":"Hello"}]}]
        }))
        .unwrap();
        assert_eq!(request.turns.len(), 2);
        assert_eq!(request.turns[1].content, "Hello");
        assert!(!request.enableThinking);
        let mut params = vec![ModelParameter::new(
            "max_tokens".into(),
            "".into(),
            "max_tokens".into(),
            json!(32),
            json!(32),
            true,
            ParameterValueType::INT,
        )];
        options.apply(&mut params);
        assert_eq!(params[0].currentValue, 32);
        assert_eq!(params[1].currentValue, 0.25);
    }

    /// Unsupported requests fail before any provider call or user interaction.
    #[test]
    fn sampling_rejects_unsupported_content() {
        for content in [json!({"type":"image","data":"abc"}), json!({"type":"text"})] {
            assert!(sampling_request(
                &json!({"maxTokens":10,"messages":[{"role":"user","content":content}]})
            )
            .is_err());
        }
    }
}
