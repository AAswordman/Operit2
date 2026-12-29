//! One local peer, the native HTTP transport and a disposable extension store.
//! No saved connection, credentials, or third-party service is used.
use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::{get, post}};
use operit_host_api::HostManager::HostManager;
use operit_host_native_common::{NativeHostRuntimeTaskSchedulerHost, NativeHttpHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_tools::ConversationMarkupManager::{ConversationMarkupManager, ToolResult};
use operit_tools::ToolExecutionManager::ToolExecutionBatch;
use operit_tools::tools::ToolResultDataClasses::stringResultData;
use operit_tools::tools::a2a::{
    A2ARepository::{A2AConfig, A2ARepository},
    moss::{self, Reply, Request, State, Task},
};
use serde_json::{Value, json};

async fn dispatch(repo: &A2ARepository, cfg: &A2AConfig, request: Request<'_>) -> Task {
    let (call, pending) = moss::prepare("fixture", cfg, request).unwrap();
    let (_, operation) = call.tool.name.split_once(':').unwrap();
    let args = Value::Object(call.tool.parameters.iter()
        .map(|p| (p.name.clone(), json!(p.value))).collect());
    let approved = moss::version("fixture", cfg).unwrap();
    let response = moss::scoped("fixture", &approved, operation,
        repo.invoke("fixture", operation, args)).await.unwrap();
    let result = ToolResult {
        toolName: call.tool.name, success: true,
        result: stringResultData(response.to_string()), error: None,
    };
    let part = ConversationMarkupManager::toolResultPart(call.callId, &result, &result, None);
    let batch = ToolExecutionBatch {
        results: vec![result], parts: vec![part], routeChangeIntent: None,
    };
    match pending.confirm(Some(&batch)).unwrap() {
        Reply::Task { task, .. } => task,
        _ => panic!("expected a task receipt"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn moss_a2a_loopback_keeps_one_task_through_input_query_and_cancel() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let card = json!({
        "name":"Local fixture", "version":"1",
        "supportedInterfaces":[{"url":format!("{origin}/rpc"), "protocolBinding":"JSONRPC",
            "protocolVersion":"1.0", "tenant":"local"}]
    });
    let log = Arc::new(Mutex::new(Vec::new()));
    let received = log.clone();
    let routes = Router::new()
        .route("/.well-known/agent-card.json", get(move || async move { Json(card) }))
        .route("/rpc", post(move |Json(request): Json<Value>| async move {
            let mut events = received.lock().unwrap();
            let state = match events.len() {
                0 => "TASK_STATE_INPUT_REQUIRED",
                1 | 2 => "TASK_STATE_WORKING",
                _ => "TASK_STATE_CANCELED",
            };
            let task = json!({"id":"task-A","contextId":"ctx-A","status":{"state":state}});
            let result = if request["method"] == "SendMessage" { json!({"task":task}) } else { task };
            let id = request["id"].clone();
            events.push(request);
            Json(json!({"jsonrpc":"2.0","id":id,"result":result}))
        }));
    let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
    let root = std::env::temp_dir().join(format!("operit-a2a-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&root).unwrap();
    let repo = A2ARepository::new(HostManager {
        runtimeStorageHost: Some(Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces")))),
        httpHost: Some(Arc::new(NativeHttpHost::new())),
        hostRuntimeTaskSchedulerHost: Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new())),
        ..HostManager::default()
    }).unwrap();
    let cfg = repo.discover(A2AConfig { url: origin, ..Default::default() }).await.unwrap();
    repo.save("fixture", cfg.clone()).unwrap();
    let question = dispatch(&repo, &cfg, Request::SendMessage("Venue?")).await;
    assert_eq!(question.state, State::InputRequired);
    let working = dispatch(&repo, &cfg, Request::FollowUp(&question, "Hall A")).await;
    assert_eq!(working.state, State::Working);
    let observed = dispatch(&repo, &cfg, Request::GetTask(&working)).await;
    let cancelled = dispatch(&repo, &cfg, Request::CancelTask(&observed)).await;
    assert_eq!(cancelled.state, State::Canceled);
    assert!(moss::prepare("fixture", &cfg, Request::CancelTask(&cancelled)).is_err());
    assert!(moss::scoped("fixture", "stale", "send_message",
        repo.invoke("fixture", "send_message", json!({"message":"not approved"}))).await.is_err());
    server.abort();
    drop(repo);
    std::fs::remove_dir_all(root).unwrap();
    let requests = log.lock().unwrap();
    assert_eq!(requests.iter().map(|r| r["method"].as_str().unwrap()).collect::<Vec<_>>(),
        ["SendMessage", "SendMessage", "GetTask", "CancelTask"]);
    assert!(requests.iter().all(|r| r["params"]["tenant"] == "local"));
    let answer = &requests[1]["params"]["message"];
    assert_eq!(answer["taskId"], "task-A");
    assert_eq!(answer["contextId"], "ctx-A");
    assert_eq!(answer["parts"][0]["text"], "Hall A");
    assert!(requests[2..].iter().all(|r| r["params"]["id"] == "task-A"));
}
