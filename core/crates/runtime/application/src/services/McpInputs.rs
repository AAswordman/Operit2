//! Owner-approved inputs for MCP calls. No chat history or other server context is shared.
use super::*;
use operit_model::ModelConfigData::{ApiProviderType, ResolvedModelConfig};
use operit_model::ModelParameter::{ModelParameter, ParameterValueType};
use operit_providers::chat::llmprovider::AIService::{
    is_output_limit, output_limit_parameter, request_protocol,
};
use serde_json::{json, Value};

pub(super) struct SamplingOptions {
    server: String,
    max_tokens: u64,
    temperature: Option<f64>,
}

impl SamplingOptions {
    /// Replaces all aliases with one limit no higher than the user's or the server's.
    fn apply(
        &self,
        protocol: &ApiProviderType,
        parameters: &mut Vec<ModelParameter<Value>>,
    ) -> Result<u64, String> {
        // The Codex endpoint strips all output limits before sending the request.
        if *protocol == ApiProviderType::OPENAI_CODEX {
            return Err("MCP sampling requires a model that supports maxTokens".into());
        }
        let mut limit = self.max_tokens;
        for parameter in parameters
            .iter()
            .filter(|p| p.isEnabled && is_output_limit(&p.apiName))
        {
            let configured = parameter
                .currentValue
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or("Invalid configured output token limit")?;
            limit = limit.min(configured);
        }
        parameters.retain(|p| !is_output_limit(&p.apiName));
        parameters.push(output_limit_parameter(protocol, limit));
        if let Some(value) = self.temperature {
            parameters.retain(|p| p.apiName != "temperature");
            parameters.push(ModelParameter::new(
                "temperature".into(),
                "Temperature".into(),
                "temperature".into(),
                json!(value),
                json!(value),
                true,
                ParameterValueType::FLOAT,
            ));
        }
        Ok(limit)
    }

    /// Requests consent for the exact model, prompt and output budget about to be sent.
    pub(super) async fn approve(
        &self,
        scope: &str,
        config: &ResolvedModelConfig,
        parameters: &mut Vec<ModelParameter<Value>>,
        turns: &[PromptTurn],
    ) -> Result<(), String> {
        let limit = self.apply(&request_protocol(config)?, parameters)?;
        let messages: Vec<_> = turns
            .iter()
            .map(|turn| json!({"role": turn.role(), "content": turn.content}))
            .collect();
        let preview = json!({
            "provider": config.providerName, "model": config.modelId,
            "messages": messages, "maxTokens": limit, "temperature": self.temperature,
        });
        if request_input(scope, &self.server, "sampling", preview).await?["action"] != "accept" {
            return Err("MCP sampling declined".into());
        }
        Ok(())
    }
}

/// Validates the basic sampling capability before asking for consent.
fn sampling_request(
    server: &str,
    params: &Value,
) -> Result<(RuntimeChatCallRequest, SamplingOptions), String> {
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
            server: server.to_owned(),
            max_tokens,
            temperature,
        },
    ))
}

/// Asks the owner of this tool invocation for a single decision.
async fn request_input(
    scope: &str,
    server: &str,
    kind: &str,
    data: Value,
) -> Result<Value, String> {
    crate::services::OwnerViewHosts::ownerSystemOperation(
        scope,
        "request_input",
        json!({"server": server, "kind": kind, "data": data}),
    )
    .await
    .map_err(|error| error.to_string())
}

impl RuntimeToolSupport {
    /// Runs sampling on the provider executor until completion or caller cancellation.
    async fn sample(&self, server: &str, params: &Value) -> Result<Value, String> {
        let (request, options) = sampling_request(server, params)?;
        let invoke = self.prepareFunctionalModel(request, Some(options));
        let (mut sender, receiver) = tokio::sync::oneshot::channel();
        let scheduler = self
            .hostManager
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or("MCP sampling scheduler unavailable")?;
        scheduler
            .scheduleHostRuntimeAsyncTask(
                "mcp-sampling",
                Box::new(move || {
                    Box::pin(async move {
                        tokio::select! {
                            biased;
                            _ = sender.closed() => {},
                            result = invoke() => { let _ = sender.send(result); }
                        }
                    })
                }),
            )
            .map_err(|error| error.to_string())?;
        let (model, text) = receiver.await.map_err(|error| error.to_string())??;
        let scope = &self.hostManager.ownerInteractionScope;
        let result = json!({"model": model, "text": text});
        if request_input(scope, server, "result", result).await?["action"] != "accept" {
            return Err("MCP sampling result withheld".into());
        }
        Ok(json!({"model": model, "role": "assistant", "content": {"type": "text", "text": text}}))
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
        let scope = &self.hostManager.ownerInteractionScope;
        match method {
            "elicitation/create" => {
                if !params["message"].is_string() || params["requestedSchema"]["type"] != "object" {
                    return Err("Invalid MCP elicitation form".into());
                }
                request_input(
                    scope,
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
                    && request_input(scope, server, "roots", json!(roots)).await?["action"]
                        != "accept"
                {
                    roots.clear();
                }
                Ok(json!({"roots":roots}))
            }
            "sampling/createMessage" => self.sample(server, params).await,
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
        let (request, options) = sampling_request(
            "fixture",
            &json!({
                "maxTokens":100, "temperature":0.25, "systemPrompt":"Brief",
                "messages":[{"role":"user","content":[{"type":"text","text":"Hello"}]}]
            }),
        )
        .unwrap();
        assert_eq!(request.turns.len(), 2);
        assert_eq!(request.turns[1].content, "Hello");
        assert!(!request.enableThinking);
        let mut params = vec![
            output_limit_parameter(&ApiProviderType::OPENAI, 250),
            output_limit_parameter(&ApiProviderType::OPENAI_RESPONSES, 32),
        ];
        let mut disabled = output_limit_parameter(&ApiProviderType::GOOGLE, 8);
        disabled.isEnabled = false;
        params.push(disabled);
        assert_eq!(
            options
                .apply(&ApiProviderType::OPENAI, &mut params)
                .unwrap(),
            32
        );
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].apiName, "max_completion_tokens");
        assert_eq!(params[0].currentValue, 32);
        assert_eq!(params[1].currentValue, 0.25);
        params.clear();
        assert_eq!(
            options
                .apply(&ApiProviderType::OPENAI_RESPONSES, &mut params)
                .unwrap(),
            100
        );
        assert_eq!(params[0].apiName, "max_output_tokens");
        assert!(options
            .apply(&ApiProviderType::OPENAI_CODEX, &mut params)
            .is_err());
    }

    /// Unsupported requests fail before any provider call or user interaction.
    #[test]
    fn sampling_rejects_unsupported_content() {
        for content in [json!({"type":"image","data":"abc"}), json!({"type":"text"})] {
            assert!(sampling_request(
                "fixture",
                &json!({"maxTokens":10,"messages":[{"role":"user","content":content}]})
            )
            .is_err());
        }
    }
}
