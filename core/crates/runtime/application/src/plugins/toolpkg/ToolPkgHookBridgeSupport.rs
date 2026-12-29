use arc_swap::ArcSwapOption;
use std::sync::Arc;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use operit_host_api::HostManager::HostManager;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_tools::tools::AIToolHandler::AIToolHandler;

/// The reserved conversation owns input, history, presentation and learning.
/// A workspace hook cannot opt itself into these private payloads. Tool
/// visibility, execution policy, approvals and model adapters are independent.
pub(super) fn accepts_chat_payload(chat_id: Option<&str>) -> bool {
    chat_id != Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID)
}

#[cfg(test)]
#[test]
fn moss_never_dispatches_its_transcript_to_workspace_hooks() {
    use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
    assert!(!accepts_chat_payload(Some(MOSS_CHAT_ID)));
    assert!(accepts_chat_payload(Some("ordinary")));
    assert!(accepts_chat_payload(Some("moss-main-branch")));
    assert!(accepts_chat_payload(None));
}

/// Identifies the failed chat hook across the string-only provider and command boundaries.
pub(crate) fn chat_hook_failure(
    manager: &RuntimePackageManager, package: &str, hook: &str, stage: &str, cause: String,
) -> String {
    let failure = serde_json::json!({
        "package": package, "hook": hook, "stage": stage, "cause": cause,
        "names": manager.getToolPkgContainerRuntime(package).map(|plugin| plugin.displayName.values),
    });
    format!("TOOLPKG_HOOK_FAILED: {failure}")
}

/// Holds the ToolPkg execution dependencies owned by one runtime instance.
#[derive(Clone)]
pub struct ToolPkgBridgeRuntime {
    tool_handler: AIToolHandler,
    host_manager: HostManager,
}

impl ToolPkgBridgeRuntime {
    /// Creates bridge runtime state for one application runtime.
    pub fn new(tool_handler: AIToolHandler, host_manager: HostManager) -> Self {
        Self {
            tool_handler,
            host_manager,
        }
    }

    /// Returns a snapshot of this runtime's package manager.
    pub fn package_manager(&self) -> RuntimePackageManager {
        self.tool_handler
            .getOrCreatePackageManager()
            .load_full()
            .as_ref()
            .clone()
    }

    /// Returns this runtime's tool handler.
    pub fn tool_handler(&self) -> AIToolHandler {
        self.tool_handler.clone()
    }

    /// Returns the host capabilities attached to this ToolPkg runtime.
    pub fn host_manager(&self) -> HostManager {
        self.host_manager.clone()
    }
}

/// Starts a single asynchronous consumer and accepts submissions during startup.
pub(super) struct NotificationQueue<T> {
    sender: ArcSwapOption<UnboundedSender<T>>,
    start_error: ArcSwapOption<String>,
}

impl<T> NotificationQueue<T> {
    /// Creates an empty queue with no scheduled consumer.
    pub(super) const fn new() -> Self {
        Self {
            sender: ArcSwapOption::const_empty(),
            start_error: ArcSwapOption::const_empty(),
        }
    }

    /// Enqueues one item and lets the first submitter schedule the consumer.
    pub(super) fn send(
        &self,
        item: T,
        start: impl FnOnce(UnboundedReceiver<T>) -> Result<(), String>,
    ) -> Result<(), String> {
        let sender = match self.sender.load_full() {
            Some(sender) => sender,
            None => {
                let (sender, receiver) = mpsc::unbounded_channel();
                let sender = Arc::new(sender);
                let previous = self.sender.compare_and_swap(&None::<Arc<UnboundedSender<T>>>, Some(sender.clone()));
                if let Some(previous) = &*previous {
                    previous.clone()
                } else {
                    if let Err(error) = start(receiver) {
                        self.start_error.store(Some(Arc::new(error.clone())));
                        return Err(error);
                    }
                    sender
                }
            }
        };
        sender.send(item).map_err(|error| {
            self.start_error.load_full().map_or_else(|| error.to_string(), |error| (*error).clone())
        })
    }
}

/// Enqueues notifications in order on one Host-owned asynchronous consumer.
pub fn scheduleToolPkgNotification(
    task_name: &'static str,
    task: impl FnOnce() -> operit_plugin_sdk::javascript::JsExecutionFuture<()> + Send + 'static,
) {
    type Notification =
        Box<dyn FnOnce() -> operit_plugin_sdk::javascript::JsExecutionFuture<()> + Send>;
    static QUEUE: NotificationQueue<Notification> = NotificationQueue::new();
    let result = QUEUE.send(Box::new(task), |mut receiver| {
        operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "operit-toolpkg-notifications",
                Box::new(move || {
                    Box::pin(async move {
                        while let Some(notification) = receiver.recv().await {
                            notification().await;
                        }
                    })
                }),
            )
            .map_err(|error| error.to_string())
    });
    if let Err(error) = result {
        operit_util::AppLogger::AppLogger::e(
            "ToolPkgHookBridge",
            &format!("enqueue {task_name} failed: {error}"),
        );
    }
}
