//! Invocation-scoped multi-round-trip requests for MCP tools.
use super::*;

const MAX_ROUNDS: usize = 8;
const MAX_INPUTS: usize = 32;

/// Supplies only the input capabilities available to the authenticated caller.
#[async_trait::async_trait]
pub trait McpInputHandler: Send + Sync {
    /// Identifies the supported client methods for this call.
    fn capabilities(&self) -> Value;

    /// Resolves a single requested input without exposing the opaque continuation state.
    async fn respond(&self, server: &str, method: &str, params: &Value) -> Result<Value, String>;
}

/// Checks the entire round before any prompt or billable model call starts.
fn input_method<'a>(request: &'a Value, capabilities: &Value) -> Result<&'a str, String> {
    let method = request["method"].as_str().ok_or("Missing MCP input method")?;
    let supported = match method {
        "roots/list" => capabilities["roots"].is_object(),
        "sampling/createMessage" => capabilities["sampling"].is_object(),
        "elicitation/create" => {
            let mode = &request["params"]["mode"];
            (mode.is_null() || mode == "form") && capabilities["elicitation"]["form"].is_object()
        }
        _ => false,
    };
    if !supported {
        return Err(format!("Unadvertised MCP input method: {method}"));
    }
    Ok(method)
}

/// Resolves one batch under the original tool deadline.
async fn answer_inputs(
    server: &str,
    inputs: &serde_json::Map<String, Value>,
    handler: &dyn McpInputHandler,
    capabilities: &Value,
    deadline: &StartupDeadline,
) -> Result<Value, String> {
    let mut requests = Vec::with_capacity(inputs.len());
    for (id, request) in inputs {
        let method = input_method(request, capabilities)?;
        requests.push((id, method, &request["params"]));
    }
    let mut responses = serde_json::Map::new();
    for (id, method, params) in requests {
        let timeout = deadline.scheduler.waitForHostRuntimeDelay(deadline.remainingMs()?);
        let value = tokio::select! {
            reply = handler.respond(server, method, params) => reply?,
            elapsed = timeout => {
                elapsed.map_err(|error| error.to_string())?;
                return Err("MCP input timed out".into());
            }
        };
        responses.insert(id.clone(), value);
    }
    Ok(Value::Object(responses))
}

/// Runs one logical call under one deadline, with no retry on transport or tool errors.
pub(super) async fn call(
    active: &mut ActiveService,
    server: &str,
    name: &str,
    arguments: Value,
    timeout_ms: u64,
    handler: Option<&dyn McpInputHandler>,
) -> Result<Value, String> {
    let capabilities = handler.map_or_else(|| json!({}), |handler| handler.capabilities());
    let budget = if active.stateless && handler.is_some() {
        REQUEST_TIMEOUT_MS
    } else {
        timeout_ms
    };
    let deadline = StartupDeadline::new(active.scheduler.clone(), budget)?;
    let original = json!({"name":name,"arguments":arguments});
    let mut params = original.clone();
    let mut remaining_inputs = MAX_INPUTS;
    for round in 0..=MAX_ROUNDS {
        let mut reply = exchange(
            active,
            "tools/call",
            params,
            deadline.remainingMs()?,
            &capabilities,
        )
        .await?;
        let result = reply
            .get_mut("result")
            .ok_or("MCP tools/call response has no result")?;
        if result["isError"] == true {
            return Err(result.to_string());
        }
        if !active.stateless || result["resultType"] == "complete" {
            return Ok(result.take());
        }
        if result["resultType"] != "input_required" {
            return Err("Invalid MCP tools/call resultType".into());
        }
        if round == MAX_ROUNDS {
            return Err("MCP input round limit exceeded".into());
        }
        params = original.clone();
        if let Some(state) = result.get("requestState") {
            if !state.is_string() {
                return Err("MCP requestState must be a string".into());
            }
            params["requestState"] = state.clone();
        }
        if let Some(inputs) = result.get("inputRequests") {
            let inputs = inputs
                .as_object()
                .ok_or("MCP inputRequests must be an object")?;
            if inputs.is_empty() || inputs.len() > remaining_inputs {
                return Err("Invalid MCP input request count".into());
            }
            remaining_inputs -= inputs.len();
            let handler = handler.ok_or("MCP input_required without an interactive client")?;
            params["inputResponses"] =
                answer_inputs(server, inputs, handler, &capabilities, &deadline).await?;
        } else if result.get("requestState").is_none() {
            return Err("MCP input_required has neither inputRequests nor requestState".into());
        }
    }
    unreachable!()
}
