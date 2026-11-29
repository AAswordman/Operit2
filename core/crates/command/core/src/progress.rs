use crate::CoreCommandOutput;
use operit_model::MessagePart::MessagePart;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

/// Carries authoritative command progress independently of the final stdout document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreCommandProgress {
    ChatSubmitting {
        chatId: String,
    },
    ChatSnapshot {
        chatId: String,
        messageTimestamp: i64,
        parts: Vec<MessagePart>,
    },
    ObservationFailed {
        message: String,
    },
}

/// Frames latest-state progress and exactly one terminal command result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreCommandEvent {
    Progress { progress: CoreCommandProgress },
    Completed { output: CoreCommandOutput },
    Failed { error: String },
}

/// Publishes bounded latest-state observations without blocking the running command.
#[derive(Clone, Debug)]
pub struct CoreCommandProgressSender(watch::Sender<Option<CoreCommandProgress>>);

impl CoreCommandProgressSender {
    /// Replaces pending progress; a slow observer never queues every model token.
    pub fn publish(&self, progress: CoreCommandProgress) {
        if self.0.is_closed() {
            return;
        }
        self.0.send_if_modified(|pending| {
            if matches!(pending, Some(CoreCommandProgress::ObservationFailed { .. })) {
                return false;
            }
            if pending.as_ref() == Some(&progress) {
                return false;
            }
            *pending = Some(progress);
            true
        });
    }

    /// Reports whether the invocation still has an observer.
    pub fn is_closed(&self) -> bool {
        self.0.is_closed()
    }
}

/// Creates a single latest-state mailbox, with completion delivered on a separate path.
pub fn command_progress_channel() -> (
    CoreCommandProgressSender,
    watch::Receiver<Option<CoreCommandProgress>>,
) {
    let (sender, receiver) = watch::channel(None);
    (CoreCommandProgressSender(sender), receiver)
}

tokio::task_local! {
    static COMMAND_PROGRESS: CoreCommandProgressSender;
}

/// Captures only this invocation's observer for producers that outlive command polling.
pub(crate) fn current_command_progress() -> Option<CoreCommandProgressSender> {
    COMMAND_PROGRESS.try_with(Clone::clone).ok()
}

/// Runs a command under its own progress scope, including nested asynchronous dispatch.
pub async fn run_core_command_with_progress(
    application: &mut operit_runtime::core::application::OperitApplication::OperitApplication,
    args: &[String],
    progress: CoreCommandProgressSender,
) -> Result<CoreCommandOutput, String> {
    COMMAND_PROGRESS
        .scope(progress, crate::run_core_command(application, args))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Coalesces rapid model updates and preserves an explicit observation failure.
    #[test]
    fn slow_observers_retain_one_latest_state_and_sticky_failure() {
        let (sender, mut receiver) = command_progress_channel();
        for index in 0..1000 {
            sender.publish(CoreCommandProgress::ChatSubmitting {
                chatId: index.to_string(),
            });
        }
        assert_eq!(
            *receiver.borrow_and_update(),
            Some(CoreCommandProgress::ChatSubmitting {
                chatId: "999".into()
            })
        );
        assert!(!receiver.has_changed().unwrap());
        sender.publish(CoreCommandProgress::ObservationFailed {
            message: "overflow".into(),
        });
        sender.publish(CoreCommandProgress::ChatSubmitting {
            chatId: "later".into(),
        });
        assert_eq!(
            *receiver.borrow(),
            Some(CoreCommandProgress::ObservationFailed {
                message: "overflow".into()
            })
        );
        drop(receiver);
        assert!(sender.is_closed());
    }

    /// Concurrent invocations cannot attach progress to another command's observer.
    #[tokio::test]
    async fn progress_scope_is_invocation_local() {
        assert!(current_command_progress().is_none());
        let (first, first_rx) = command_progress_channel();
        let (second, second_rx) = command_progress_channel();
        let publish = |id: &'static str| async move {
            tokio::task::yield_now().await;
            current_command_progress()
                .unwrap()
                .publish(CoreCommandProgress::ChatSubmitting { chatId: id.into() });
        };
        tokio::join!(
            COMMAND_PROGRESS.scope(first, publish("one")),
            COMMAND_PROGRESS.scope(second, publish("two"))
        );
        assert_eq!(
            *first_rx.borrow(),
            Some(CoreCommandProgress::ChatSubmitting {
                chatId: "one".into()
            })
        );
        assert_eq!(
            *second_rx.borrow(),
            Some(CoreCommandProgress::ChatSubmitting {
                chatId: "two".into()
            })
        );
        assert!(current_command_progress().is_none());
    }
}
