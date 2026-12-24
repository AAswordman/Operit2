//! Adapts A2A operations to native chat commands and native cancellation.

use std::sync::Arc;

use operit_command_core::progress::CoreCommandEvent;
use operit_link::fromCoreValue;
use serde_json::{json, Value};
use tokio::sync::{mpsc, Mutex};

use super::CoreRequest;
use crate::core_proxy::CliCore;

/// Dispatches independent operations while retaining the Core on its carrier loop.
pub(super) async fn drive(core: CliCore, mut requests: mpsc::Receiver<CoreRequest>) {
    let core = Arc::new(Mutex::new(core));
    while let Some(request) = requests.recv().await {
        let core = core.clone();
        tokio::task::spawn_local(async move {
            match request {
                CoreRequest::Create { reply } => {
                    let result = async {
                        let output = core
                            .lock()
                            .await
                            .runCoreCommand(&["chat".into(), "new".into(), "--json".into()])
                            .await
                            .map_err(|error| error.to_string())?;
                        let receipt: Value = serde_json::from_str(&output.stdout)
                            .map_err(|error| error.to_string())?;
                        let id = receipt["chatId"]
                            .as_str()
                            .ok_or("Chat creation did not return a chatId")?;
                        Ok(json!(id))
                    }
                    .await;
                    let _ = reply.send(result);
                }
                CoreRequest::Send {
                    chat_id,
                    text,
                    reply,
                } => {
                    let _ = reply.send(send(&core, chat_id, text).await);
                }
                CoreRequest::Cancel { chat_id, reply } => {
                    let result = core
                        .lock()
                        .await
                        .chat_runtime_holder_main()
                        .cancelMessage(chat_id)
                        .await
                        .map(|()| Value::Null)
                        .map_err(|error| error.to_string());
                    let _ = reply.send(result);
                }
            }
        });
    }
}

/// Awaits the originating turn's authoritative receipt without locking out cancellation.
async fn send(core: &Mutex<CliCore>, chat_id: String, text: String) -> Result<Value, String> {
    let args = vec![
        "chat".into(),
        "send".into(),
        "--json".into(),
        "--chat".into(),
        chat_id,
        "--".into(),
        text,
    ];
    let mut stream = core
        .lock()
        .await
        .runCoreCommandStream(&args)
        .await
        .map_err(|error| error.to_string())?;
    while let Some(frame) = stream.recv().await {
        match fromCoreValue::<CoreCommandEvent>(frame.value).map_err(|error| error.to_string())? {
            CoreCommandEvent::Completed { output } => {
                return serde_json::from_str(&output.stdout).map_err(|error| error.to_string());
            }
            CoreCommandEvent::Failed { error } => return Err(error),
            CoreCommandEvent::Progress { .. } => {}
        }
    }
    Err("Chat command stream ended before its terminal receipt".into())
}
