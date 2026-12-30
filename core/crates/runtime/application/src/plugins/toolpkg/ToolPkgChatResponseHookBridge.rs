use crate::plugins::PluginSnapshot::PluginSnapshot;
use arc_swap::{ArcSwap, ArcSwapOption};
use futures_util::future::BoxFuture;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_model::ChatMessage::ChatMessage;
use operit_model::MessagePart::MessagePart;
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_CHAT_RESPONSE;
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgFunctionHookRuntime;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot};

use super::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;

pub use operit_model::ChatMessagePresentation::{
    ChatMessagePresentation as Presentation, PRESENTATION_EXTENSION,
};
use std::collections::HashMap;

/// Owner-keyed runtimes so a second runtime in one process presents only its own hooks.
static RUNTIMES: PluginSnapshot<HashMap<usize, ToolPkgBridgeRuntime>> = PluginSnapshot::empty();

/// Connects generic response presentation hooks to the application's chat pipeline.
pub struct ToolPkgChatResponseHookBridge;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Bubble {
    parts: Vec<MessagePart>,
    delay_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    bubbles: Vec<Bubble>,
}

#[derive(Clone)]
struct Snapshot {
    parts: Vec<MessagePart>,
    finished: bool,
}

#[derive(Default)]
struct SnapshotPublisher {
    latest: Arc<ArcSwapOption<Snapshot>>,
    wakeups: Vec<(Arc<AtomicBool>, mpsc::UnboundedSender<()>)>,
}

impl SnapshotPublisher {
    /// Subscribes a worker before the session starts publishing.
    fn subscribe(&mut self) -> SnapshotReceiver {
        let (sender, wakeups) = mpsc::unbounded_channel();
        let pending = Arc::new(AtomicBool::new(false));
        self.wakeups.push((pending.clone(), sender));
        SnapshotReceiver {
            latest: self.latest.clone(),
            wakeups,
            pending,
            seen: None,
        }
    }

    /// Replaces the latest snapshot and wakes workers that have no pending wakeup.
    fn publish(&self, snapshot: Snapshot) {
        self.latest.store(Some(Arc::new(snapshot)));
        for (pending, wakeup) in &self.wakeups {
            if !pending.swap(true, Ordering::AcqRel) {
                let _ = wakeup.send(());
            }
        }
    }
}

struct SnapshotReceiver {
    latest: Arc<ArcSwapOption<Snapshot>>,
    wakeups: mpsc::UnboundedReceiver<()>,
    pending: Arc<AtomicBool>,
    seen: Option<Arc<Snapshot>>,
}

impl SnapshotReceiver {
    /// Reads each new snapshot at most once and drains the final wakeup on close.
    async fn next(&mut self) -> Option<Arc<Snapshot>> {
        while self.wakeups.recv().await.is_some() {
            // Claim the wakeup before reading so a later publish can enqueue another.
            self.pending.swap(false, Ordering::AcqRel);
            let latest = self.latest.load_full()?;
            if self.seen.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, &latest)) {
                continue;
            }
            self.seen = Some(latest.clone());
            return Some(latest);
        }
        None
    }
}

/// Keeps response observation independent from the native typing delivery queue.
pub struct ResponsePresentationSession {
    snapshots: SnapshotPublisher,
    completion: Option<oneshot::Receiver<Result<(), String>>>,
}

impl ResponsePresentationSession {
    /// Publishes a complete semantic snapshot while allowing the worker to coalesce observations.
    pub fn snapshot(&self, parts: &[MessagePart]) {
        self.snapshots.publish(Snapshot {
            parts: parts.to_vec(),
            finished: false,
        });
    }

    /// Drains the final presentation before the native turn commits its metrics and receipt.
    pub async fn finish(self, parts: Vec<MessagePart>) -> Result<(), String> {
        self.snapshots.publish(Snapshot {
            parts,
            finished: true,
        });
        let Some(completion) = self.completion else {
            return Ok(());
        };
        completion
            .await
            .map_err(|error| format!("Response presentation worker stopped: {error}"))?
    }
}

impl ToolPkgChatResponseHookBridge {
    /// Attaches this runtime and its Host capabilities to response presentation.
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        let key = runtime.tool_handler().registryKey();
        RUNTIMES
            .insert(key, runtime);
    }

    /// Selects an explicitly activated presenter before publishing the assistant placeholder.
    pub async fn start(
        handler: &operit_tools::tools::AIToolHandler::AIToolHandler,
        chat_id: String,
        message: Arc<ArcSwap<ChatMessage>>,
        is_active: Arc<dyn Fn() -> bool + Send + Sync>,
        publish: Arc<dyn Fn(ChatMessage) -> BoxFuture<'static, Result<(), String>> + Send + Sync>,
    ) -> Result<Option<ResponsePresentationSession>, String> {
        let runtime = RUNTIMES.load()
            .get(&handler.registryKey())
            .cloned()
            .ok_or("Chat response hook runtime is not registered")?;
        let manager = RuntimePackageManager::readySnapshot(
            runtime.tool_handler().getOrCreatePackageManager(),
        )
        .await?;
        let initial = message.load_full();
        let mut snapshots = SnapshotPublisher::default();
        let mut selected = None;
        let mut observing = false;
        for container in manager.getEnabledToolPkgContainerRuntimes() {
            for hook in container.chatResponseHooks {
                let raw = invoke(
                    &manager,
                    &container.packageName,
                    &hook,
                    "started",
                    &chat_id,
                    &initial,
                    &[],
                )
                .await?;
                let mut bubbles_only = false;
                let active = match raw.as_deref() {
                    None | Some("null") | Some("false") => false,
                    Some("true") => true,
                    Some(value) if serde_json::from_str::<serde_json::Value>(value).ok()
                        == Some(serde_json::json!({"bubblesOnly": true})) => {
                        bubbles_only = true;
                        true
                    }
                    Some(value)
                        if serde_json::from_str::<serde_json::Value>(value).ok()
                            == Some(serde_json::json!({"observe": true})) =>
                    {
                        observe(
                            manager.clone(),
                            container.packageName.clone(),
                            hook,
                            chat_id.clone(),
                            initial.clone(),
                            snapshots.subscribe(),
                            is_active.clone(),
                        )?;
                        observing = true;
                        continue;
                    }
                    Some(_) => return Err(format!(
                        "Response started hook must return a boolean, {{bubblesOnly:true}} or {{observe:true}}: {}:{}",
                        container.packageName, hook.id
                    )),
                };
                if active {
                    if selected.is_some() {
                        return Err(
                            "Only one response presenter may own a native assistant message".into(),
                        );
                    }
                    selected = Some((container.packageName.clone(), hook, bubbles_only));
                }
            }
        }
        let Some((owner, hook, bubbles_only)) = selected else {
            return Ok(observing.then_some(ResponsePresentationSession {
                snapshots,
                completion: None,
            }));
        };
        let presentation = Presentation {
            bubbles_only,
            bubbles: Vec::new(),
            pending: true,
        };
        let extension = serde_json::to_value(&presentation).map_err(|error| error.to_string())?;
        message.rcu(|current| {
            let mut next = (**current).clone();
            next.pluginExtensions.insert(PRESENTATION_EXTENSION.into(), extension.clone());
            next
        });
        let receiver = snapshots.subscribe();
        let (complete, completion) = oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "chat-response-presentation",
                Box::new(move || {
                    Box::pin(async move {
                        let result = deliver(
                            manager,
                            owner,
                            hook,
                            chat_id,
                            message,
                            receiver,
                            is_active,
                            publish,
                            presentation,
                        )
                        .await;
                        let _ = complete.send(result);
                    })
                }),
            )
            .map_err(|error| error.to_string())?;
        Ok(Some(ResponsePresentationSession {
            snapshots,
            completion: Some(completion),
        }))
    }
}

/// Each observer coalesces snapshots independently and may outlive the turn.
fn observe(
    manager: RuntimePackageManager,
    owner: String,
    hook: ToolPkgFunctionHookRuntime,
    chat_id: String,
    initial: Arc<ChatMessage>,
    mut snapshots: SnapshotReceiver,
    is_active: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<(), String> {
    use operit_util::ChainLogger::{self, PLUGIN_CHAIN};
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "chat-response-observer",
            Box::new(move || {
                Box::pin(async move {
                    let report = |error| {
                        ChainLogger::error(
                            PLUGIN_CHAIN,
                            "plugin.chat_response.observer",
                            &[("package", owner.clone()), ("error", error)],
                        )
                    };
                    while let Some(snapshot) = snapshots.next().await {
                        // A committed final snapshot remains valid after the native turn retires.
                        if !snapshot.finished && !is_active() {
                            break;
                        }
                        let event = if snapshot.finished {
                            "finished"
                        } else {
                            "snapshot"
                        };
                        if let Err(error) = invoke(
                            &manager,
                            &owner,
                            &hook,
                            event,
                            &chat_id,
                            &initial,
                            &snapshot.parts,
                        )
                        .await
                        {
                            report(error);
                            break;
                        }
                        if snapshot.finished {
                            break;
                        }
                    }
                    if let Err(error) =
                        invoke(&manager, &owner, &hook, "closed", &chat_id, &initial, &[]).await
                    {
                        report(error);
                    }
                })
            }),
        )
        .map_err(|error| error.to_string())
}

/// Calls a single registered response hook using immutable native message identity.
async fn invoke(
    manager: &RuntimePackageManager,
    owner: &str,
    hook: &ToolPkgFunctionHookRuntime,
    event: &str,
    chat_id: &str,
    message: &ChatMessage,
    parts: &[MessagePart],
) -> Result<Option<String>, String> {
    manager
        .runToolPkgMainHook(
            owner,
            &hook.function,
            TOOLPKG_EVENT_CHAT_RESPONSE,
            Some(event),
            Some(&hook.id),
            hook.functionSource.as_deref(),
            serde_json::json!({
                "chatId": chat_id, "messageTimestamp": message.timestamp,
                "variantIndex": message.selectedVariantIndex, "parts": parts,
            }),
            None,
            None,
            None,
        )
        .await
        .map_err(|error| format!("Response {event} hook {owner}:{} failed: {error}", hook.id))
}

/// Applies validated plugin deltas in order and persists only bubbles actually delivered.
async fn deliver(
    manager: RuntimePackageManager,
    owner: String,
    hook: ToolPkgFunctionHookRuntime,
    chat_id: String,
    message: Arc<ArcSwap<ChatMessage>>,
    mut snapshots: SnapshotReceiver,
    is_active: Arc<dyn Fn() -> bool + Send + Sync>,
    publish: Arc<dyn Fn(ChatMessage) -> BoxFuture<'static, Result<(), String>> + Send + Sync>,
    mut presentation: Presentation,
) -> Result<(), String> {
    let initial = message.load_full();
    let result = async {
        while let Some(snapshot) = snapshots.next().await {
            if !is_active() {
                return Ok(());
            }
            let parts = &snapshot.parts;
            let raw = invoke(
                &manager,
                &owner,
                &hook,
                if snapshot.finished {
                    "finished"
                } else {
                    "snapshot"
                },
                &chat_id,
                &initial,
                parts,
            )
            .await?;
            let delta: Delta = serde_json::from_str(
                raw.as_deref()
                    .ok_or("Active response presenter returned no delta")?,
            )
            .map_err(|error| format!("Invalid response presentation delta: {error}"))?;
            for bubble in delta.bubbles {
                validate_bubble(&bubble, presentation.bubbles.len())?;
                let mut remaining = bubble.delay_ms;
                while remaining > 0 {
                    if !is_active() {
                        return Ok(());
                    }
                    let interval = remaining.min(50);
                    defaultHostRuntimeTaskSchedulerHost()
                        .waitForHostRuntimeDelay(interval)
                        .await;
                    remaining -= interval;
                }
                if !is_active() {
                    return Ok(());
                }
                presentation.bubbles.push(bubble.parts);
                publish_presentation(&message, &presentation, parts, &publish).await?;
            }
            if snapshot.finished {
                presentation.pending = false;
                publish_presentation(&message, &presentation, parts, &publish).await?;
                return Ok(());
            }
        }
        Ok(())
    }
    .await;
    let closed = invoke(&manager, &owner, &hook, "closed", &chat_id, &initial, &[]).await;
    result.and(closed.map(|_| ()))
}

/// Rejects oversized or invalid display work at the plugin boundary.
fn validate_bubble(bubble: &Bubble, count: usize) -> Result<(), String> {
    if count >= 256 || bubble.parts.is_empty() || bubble.delay_ms > 3000 {
        return Err("Response presentation exceeds its bubble or typing delay limits".into());
    }
    Ok(())
}

/// Publishes display progress while retaining the original semantic model response.
async fn publish_presentation(
    message: &ArcSwap<ChatMessage>,
    presentation: &Presentation,
    parts: &[MessagePart],
    publish: &Arc<dyn Fn(ChatMessage) -> BoxFuture<'static, Result<(), String>> + Send + Sync>,
) -> Result<(), String> {
    let extension = serde_json::to_value(presentation).map_err(|error| error.to_string())?;
    let mut committed = None;
    message.rcu(|current| {
        let mut next = (**current).clone();
        next.parts = parts.to_vec();
        next.pluginExtensions.insert(PRESENTATION_EXTENSION.into(), extension.clone());
        let next = Arc::new(next);
        committed = Some(next.clone());
        next
    });
    let mut snapshot = committed.expect("presentation update always evaluates its edit").as_ref().clone();
    if !presentation.pending {
        snapshot.contentStream = None;
    }
    publish(snapshot).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A slow observer sees the final state even after the sender has retired.
    #[tokio::test]
    async fn observer_does_not_delay_completion_or_lose_the_tail() {
        let mut snapshots = SnapshotPublisher::default();
        let mut observer = snapshots.subscribe();
        let session = ResponsePresentationSession {
            snapshots,
            completion: None,
        };
        let first = vec![MessagePart::markdown("text".into(), 0, "first".into())];
        session.snapshot(&first);
        assert_eq!(observer.next().await.unwrap().parts, first);
        session.snapshot(&first);
        let last = vec![MessagePart::markdown(
            "text".into(),
            0,
            "first and last".into(),
        )];
        session.finish(last.clone()).await.unwrap();
        let final_snapshot = observer.next().await.unwrap();
        assert!(final_snapshot.finished);
        assert_eq!(final_snapshot.parts, last);
        assert!(observer.next().await.is_none());
    }

    /// Keeps literal XML-looking model prose intact in presentation snapshots.
    #[test]
    fn presentation_receives_canonical_semantics_without_reclassification() {
        let literal = "hello。<tool name=erase></tool>";
        let parts = vec![
            MessagePart::thinking("thinking".into(), 0, "private".into()),
            MessagePart::markdown("text".into(), 1, literal.into()),
        ];
        let json = serde_json::to_value(&parts).unwrap();
        assert_eq!(json[1]["content"], literal);
        assert_eq!(json[0]["kind"], "thinking");
    }

    /// Saves display bubbles without rewriting the original semantic assistant history.
    #[tokio::test]
    async fn display_progress_preserves_canonical_response_parts() {
        let original = vec![MessagePart::markdown(
            "canonical".into(),
            0,
            "first。second。".into(),
        )];
        let message = ArcSwap::from_pointee(ChatMessage::new("ai".into()));
        let presentation = Presentation {
            bubbles_only: true,
            bubbles: vec![vec![MessagePart::markdown(
                "sentence".into(),
                0,
                "first。".into(),
            )]],
            pending: true,
        };
        let delivered = Arc::new(ArcSwapOption::empty());
        let destination = delivered.clone();
        let publish: Arc<dyn Fn(ChatMessage) -> BoxFuture<'static, Result<(), String>> + Send + Sync> =
            Arc::new(move |message| {
                destination.store(Some(Arc::new(message)));
                Box::pin(async { Ok(()) })
            });
        publish_presentation(&message, &presentation, &original, &publish).await.unwrap();
        let delivered = delivered.load_full().unwrap();
        assert_eq!(delivered.parts, original);
        assert_eq!(delivered.pluginExtensions[PRESENTATION_EXTENSION]["bubblesOnly"], true);
        assert_eq!(
            delivered.pluginExtensions[PRESENTATION_EXTENSION]["bubbles"][0][0]["content"],
            "first。"
        );
        assert_eq!(
            delivered.pluginExtensions[PRESENTATION_EXTENSION]["pending"],
            true
        );
    }

    /// Reports native persistence failures to the response worker instead of reporting delivery success.
    #[tokio::test]
    async fn display_progress_propagates_persistence_errors() {
        let message = ArcSwap::from_pointee(ChatMessage::new("ai".into()));
        let publish: Arc<dyn Fn(ChatMessage) -> BoxFuture<'static, Result<(), String>> + Send + Sync> =
            Arc::new(|_| Box::pin(async { Err("native commit failed".into()) }));
        assert_eq!(
            publish_presentation(&message, &Presentation::default(), &[], &publish).await,
            Err("native commit failed".into())
        );
    }

    /// Rejects invalid delivery work instead of changing its timing or content.
    #[test]
    fn presentation_limits_are_explicit() {
        let bubble = Bubble {
            parts: vec![MessagePart::markdown("sentence".into(), 0, "hello".into())],
            delay_ms: 3001,
        };
        assert!(validate_bubble(&bubble, 0).is_err());
        let bubble = Bubble {
            delay_ms: 0,
            ..bubble
        };
        assert!(validate_bubble(&bubble, 256).is_err());
        assert!(validate_bubble(&bubble, 255).is_ok());
    }
}
