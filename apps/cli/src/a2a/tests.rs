use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::http::{HeaderValue, StatusCode};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot, Mutex};

use super::{server, CoreRequest, Options};

/// Sends an authenticated JSON-RPC request through the actual HTTP router.
async fn rpc(client: &reqwest::Client, origin: &str, method: &str, params: Value) -> Value {
    let response = client
        .post(format!("{origin}a2a"))
        .bearer_auth("test-token")
        .header("Content-Type", "application/json")
        .body(json!({"jsonrpc":"2.0","id":"request-1","method":method,"params":params}).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let response: Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
    assert_eq!(response["id"], "request-1");
    response
}

/// Builds the minimal interoperable A2A 0.3 user message.
fn message(text: &str) -> Value {
    json!({"message":{"kind":"message","role":"user","messageId":"input-1","parts":[{"kind":"text","text":text}]}})
}

/// Exercises discovery, authentication, native dispatch, task polling and cancellation over HTTP.
#[tokio::test]
async fn http_task_lifecycle_and_protocol_errors() {
    tokio::time::timeout(Duration::from_secs(15), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}/", listener.local_addr().unwrap());
        let (sender, mut requests) = mpsc::channel(16);
        let app = server::router(sender, HeaderValue::from_static("Bearer test-token"), &origin);
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        let (started, ready) = oneshot::channel();
        let backend = tokio::spawn(async move {
            let mut count = 0;
            let mut pending = HashMap::new();
            let mut started = Some(started);
            while let Some(request) = requests.recv().await {
                match request {
                    CoreRequest::Create { reply } => {
                        count += 1;
                        let _ = reply.send(Ok(json!(format!("private-chat-{count}"))));
                    }
                    CoreRequest::Send { chat_id, text, reply } => {
                        recorded.lock().await.push((chat_id.clone(), text.clone()));
                        match text.as_str() {
                            "wait" => {
                                pending.insert(chat_id, reply);
                                let _ = started.take().unwrap().send(());
                            }
                            "blocked" => { let _ = reply.send(Ok(json!({"outcome":{"type":"blocked"}}))); }
                            "error" => { let _ = reply.send(Err("model unavailable".into())); }
                            _ => { let _ = reply.send(Ok(json!({"outcome":{"type":"committed","status":"completed"},"aiResponse":"hello"}))); }
                        }
                    }
                    CoreRequest::Cancel { chat_id, reply } => {
                        pending.remove(&chat_id).unwrap().send(Ok(json!({"outcome":{"type":"committed","status":"cancelled"},"aiResponse":"partial"}))).unwrap();
                        let _ = reply.send(Ok(Value::Null));
                    }
                }
            }
        });
        let client = reqwest::Client::new();
        let card: Value = serde_json::from_str(&client.get(format!("{origin}.well-known/agent-card.json"))
            .send().await.unwrap().text().await.unwrap()).unwrap();
        assert_eq!(card["protocolVersion"], "0.3.0");
        assert_eq!(card["url"], format!("{origin}a2a"));
        assert_eq!(card["capabilities"]["streaming"], false);
        assert_eq!(card["securitySchemes"]["bearer"]["scheme"], "bearer");
        for authorization in [None, Some("Bearer wrong-token")] {
            let mut request = client.post(format!("{origin}a2a"));
            if let Some(value) = authorization { request = request.header("Authorization", value); }
            assert_eq!(request.body("{}").send().await.unwrap().status(), StatusCode::UNAUTHORIZED);
        }
        let response = rpc(&client, &origin, "message/send", message("--chat")).await;
        let task = &response["result"];
        assert_eq!(task["kind"], "task");
        assert_eq!(task["status"]["state"], "completed");
        assert_eq!(task["artifacts"][0]["parts"][0]["text"], "hello");
        assert_eq!(task["history"].as_array().unwrap().len(), 2);
        let context = task["contextId"].clone();
        assert_ne!(context, "private-chat-1");
        let fetched = rpc(&client, &origin, "tasks/get", json!({"id":task["id"],"historyLength":1})).await;
        assert_eq!(fetched["result"]["history"].as_array().unwrap().len(), 1);
        assert_eq!(fetched["result"]["history"][0]["role"], "agent");
        assert_eq!(rpc(&client, &origin, "tasks/cancel", json!({"id":task["id"]})).await["error"]["code"], -32002);
        let mut follow_up = message("follow up");
        follow_up["message"]["contextId"] = context.clone();
        assert_eq!(rpc(&client, &origin, "message/send", follow_up).await["result"]["status"]["state"], "completed");
        assert_eq!(seen.lock().await.as_slice(), &[("private-chat-1".to_string(), "--chat".to_string()), ("private-chat-1".to_string(), "follow up".to_string())]);
        let mut wait = message("wait");
        wait["message"]["contextId"] = context.clone();
        wait["configuration"] = json!({"blocking":false,"historyLength":0});
        let waiting = rpc(&client, &origin, "message/send", wait).await;
        ready.await.unwrap();
        assert_eq!(waiting["result"]["status"]["state"], "working");
        assert_eq!(waiting["result"]["history"], json!([]));
        let mut busy = message("must not execute");
        busy["message"]["contextId"] = context.clone();
        assert_eq!(rpc(&client, &origin, "message/send", busy).await["error"]["code"], -32004);
        let canceled = rpc(&client, &origin, "tasks/cancel", json!({"id":waiting["result"]["id"]})).await;
        assert_eq!(canceled["result"]["status"]["state"], "canceled");
        assert_eq!(canceled["result"]["artifacts"][0]["parts"][0]["text"], "partial");
        let mut restart = message("must not restart");
        restart["message"]["taskId"] = waiting["result"]["id"].clone();
        assert_eq!(rpc(&client, &origin, "message/send", restart).await["error"]["code"], -32602);
        for (text, state) in [("blocked", "rejected"), ("error", "failed")] {
            assert_eq!(rpc(&client, &origin, "message/send", message(text)).await["result"]["status"]["state"], state);
        }
        let before = seen.lock().await.len();
        let mut unknown = message("must not execute");
        unknown["message"]["contextId"] = json!("private-chat-1");
        assert_eq!(rpc(&client, &origin, "message/send", unknown).await["error"]["code"], -32602);
        let mut file = message("file");
        file["message"]["parts"] = json!([{"kind":"file","file":{"uri":"file:///secret"}}]);
        assert_eq!(rpc(&client, &origin, "message/send", file).await["error"]["code"], -32005);
        let mut output = message("unsupported output");
        output["configuration"] = json!({"acceptedOutputModes":["image/png"]});
        assert_eq!(rpc(&client, &origin, "message/send", output).await["error"]["code"], -32005);
        assert_eq!(seen.lock().await.len(), before);
        assert_eq!(rpc(&client, &origin, "tasks/get", json!({"id":"missing"})).await["error"]["code"], -32001);
        assert_eq!(rpc(&client, &origin, "message/stream", message("stream")).await["error"]["code"], -32004);
        assert_eq!(rpc(&client, &origin, "unknown", json!({})).await["error"]["code"], -32601);
        for (body, code) in [("{", -32700), (r#"{"jsonrpc":"2.0","method":"message/send"}"#, -32600)] {
            let response = client.post(format!("{origin}a2a")).bearer_auth("test-token").body(body).send().await.unwrap();
            let response: Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
            assert_eq!(response["id"], Value::Null);
            assert_eq!(response["error"]["code"], code);
        }
        backend.abort();
        server.abort();
    }).await.expect("A2A HTTP lifecycle test timed out");
}

/// Requires a reachable advertised origin for wildcard listeners.
#[test]
fn listener_options_require_an_explicit_public_origin() {
    let args = |values: &[&str]| {
        values
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
    };
    assert!(Options::parse(&args(&["serve"]))
        .unwrap()
        .bind
        .ip()
        .is_loopback());
    assert!(Options::parse(&args(&["serve", "--bind", "0.0.0.0:42288"])).is_err());
    let options = Options::parse(&args(&[
        "serve",
        "--bind",
        "0.0.0.0:42288",
        "--public-url",
        "https://agent.example",
    ]))
    .unwrap();
    assert_eq!(
        options.public_url.unwrap().as_str(),
        "https://agent.example/"
    );
    assert!(Options::parse(&args(&[
        "serve",
        "--public-url",
        "https://user:password@agent.example/"
    ]))
    .is_err());
}
