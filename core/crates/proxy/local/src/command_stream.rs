use super::*;
use operit_command_core::progress::{
    command_progress_channel, run_core_command_with_progress, CoreCommandEvent,
};

impl LocalCoreProxy {
    /// Starts one command on the Host scheduler and returns its bounded observation stream immediately.
    pub(crate) fn openCoreCommandStream(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let mut args = operit_rslink_runtime::object_args(request.args.clone())?;
        let args: Vec<String> = operit_rslink_runtime::decode_core_arg(&mut args, "args")?;
        let application = self.application.clone();
        let (sender, stream) = CoreEventStream::boundedChannel(1);
        operit_host_api::HostRuntimeTaskSchedulerHost::scheduleHostRuntimeAsyncTask(
            operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost().as_ref(),
            "core-proxy-command-stream",
            Box::new(move || {
                Box::pin(async move {
                    let mut application = operit_host_api::tracked_lock!("application", application).sharedCoreCommandRuntime();
                    let (progress, receiver) = command_progress_channel();
                    forward_command_stream(
                        request,
                        sender,
                        receiver,
                        run_core_command_with_progress(&mut application, &args, progress),
                    )
                    .await;
                })
            }),
        )
        .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        Ok(stream)
    }
}

/// Keeps execution alive after observation closes and drains the latest state before the terminal frame.
async fn forward_command_stream(
    request: CoreWatchRequest,
    sender: tokio::sync::mpsc::Sender<CoreEvent>,
    mut progress: tokio::sync::watch::Receiver<
        Option<operit_command_core::progress::CoreCommandProgress>,
    >,
    command: impl std::future::Future<Output = Result<operit_command_core::CoreCommandOutput, String>>,
) {
    tokio::pin!(command);
    let mut observing = true;
    let mut progress_open = true;
    let mut pending = false;
    let mut delivered = None;
    let result = loop {
        tokio::select! {
            biased;
            result = &mut command => break result,
            _ = sender.closed(), if observing => { observing = false; }
            permit = sender.reserve(), if observing && pending => {
                match permit {
                    Ok(permit) => {
                        let latest = progress.borrow_and_update().clone();
                        if let Some(progress) = latest.as_ref() {
                            permit.send(command_event(&request, CoreCommandEvent::Progress { progress: progress.clone() }));
                        }
                        delivered = latest;
                        pending = false;
                    }
                    Err(_) => observing = false,
                }
            }
            changed = progress.changed(), if observing && progress_open && !pending => {
                match changed {
                    Ok(()) => pending = true,
                    Err(_) => progress_open = false,
                }
            }
        }
    };
    if !observing {
        return;
    }
    let latest = progress.borrow_and_update().clone();
    if latest != delivered {
        if let Some(progress) = latest {
            if sender
                .send(command_event(
                    &request,
                    CoreCommandEvent::Progress { progress },
                ))
                .await
                .is_err()
            {
                return;
            }
        }
    }
    let event = match result {
        Ok(output) => CoreCommandEvent::Completed { output },
        Err(error) => CoreCommandEvent::Failed { error },
    };
    let _ = sender.send(command_event(&request, event)).await;
}

/// Encodes one command event with an explicit Link terminal boundary.
fn command_event(request: &CoreWatchRequest, event: CoreCommandEvent) -> CoreEvent {
    let kind = match &event {
        CoreCommandEvent::Progress { .. } => CoreEventKind::Changed,
        CoreCommandEvent::Completed { .. } | CoreCommandEvent::Failed { .. } => {
            CoreEventKind::Completed
        }
    };
    CoreEvent {
        requestId: Some(request.requestId.clone()),
        target: request.target.clone(),
        propertyName: request.propertyName.clone(),
        kind,
        value: operit_link::toCoreValue(event)
            .expect("Command events contain only serializable data"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_command_core::progress::CoreCommandProgress;

    /// Builds an invocation without requiring application startup or a provider connection.
    fn request() -> CoreWatchRequest {
        CoreWatchRequest::new(
            "command-test",
            "core/application",
            "runCoreCommandStream",
            CoreValue::emptyMap(),
        )
    }

    /// Delivers live progress before completion and drains the final replacement before the receipt.
    #[tokio::test]
    async fn progress_precedes_terminal_and_keeps_final_snapshot() {
        let (sender, mut stream) = CoreEventStream::boundedChannel(1);
        let (progress, receiver) = command_progress_channel();
        let (continue_tx, continue_rx) = tokio::sync::oneshot::channel();
        let command = async move {
            progress.publish(CoreCommandProgress::ChatSubmitting {
                chatId: "chat".into(),
            });
            continue_rx.await.unwrap();
            progress.publish(CoreCommandProgress::ChatSnapshot {
                chatId: "chat".into(),
                messageTimestamp: 10,
                parts: vec![operit_model::MessagePart::MessagePart::markdown(
                    "part".into(),
                    0,
                    "final".into(),
                )],
            });
            Ok(operit_command_core::CoreCommandOutput::new())
        };
        let consume = async move {
            let first: CoreEvent = stream.recv().await.unwrap();
            assert_eq!(first.kind, CoreEventKind::Changed);
            assert!(matches!(
                operit_link::fromCoreValue::<CoreCommandEvent>(first.value).unwrap(),
                CoreCommandEvent::Progress {
                    progress: CoreCommandProgress::ChatSubmitting { .. }
                }
            ));
            continue_tx.send(()).unwrap();
            let last = stream.recv().await.unwrap();
            assert!(matches!(
                operit_link::fromCoreValue::<CoreCommandEvent>(last.value).unwrap(),
                CoreCommandEvent::Progress {
                    progress: CoreCommandProgress::ChatSnapshot { .. }
                }
            ));
            let terminal: CoreEvent = stream.recv().await.unwrap();
            assert_eq!(terminal.kind, CoreEventKind::Completed);
            assert!(matches!(
                operit_link::fromCoreValue::<CoreCommandEvent>(terminal.value).unwrap(),
                CoreCommandEvent::Completed { .. }
            ));
            assert!(stream.recv().await.is_none());
        };
        tokio::join!(
            forward_command_stream(request(), sender, receiver, command),
            consume
        );
    }

    /// A stalled or disconnected observer cannot stop an already accepted command.
    #[tokio::test]
    async fn full_channel_and_disconnect_do_not_block_execution() {
        let (sender, stream) = CoreEventStream::boundedChannel(1);
        sender
            .try_send(command_event(
                &request(),
                CoreCommandEvent::Progress {
                    progress: CoreCommandProgress::ChatSubmitting {
                        chatId: "queued".into(),
                    },
                },
            ))
            .unwrap();
        let (progress, receiver) = command_progress_channel();
        let (finished_tx, finished_rx) = tokio::sync::oneshot::channel();
        let command = async move {
            progress.publish(CoreCommandProgress::ChatSubmitting {
                chatId: "running".into(),
            });
            tokio::task::yield_now().await;
            finished_tx.send(()).unwrap();
            Ok(operit_command_core::CoreCommandOutput::new())
        };
        let stalled_consumer = async move {
            finished_rx.await.unwrap();
            drop(stream);
        };
        tokio::join!(
            forward_command_stream(request(), sender, receiver, command),
            stalled_consumer
        );
    }

    /// A command error remains a terminal failure rather than an empty successful receipt.
    #[tokio::test]
    async fn command_failure_is_explicit() {
        let (sender, mut stream) = CoreEventStream::boundedChannel(1);
        let (_progress, receiver) = command_progress_channel();
        let consume = async move {
            let terminal: CoreEvent = stream.recv().await.unwrap();
            assert_eq!(terminal.kind, CoreEventKind::Completed);
            assert_eq!(
                operit_link::fromCoreValue::<CoreCommandEvent>(terminal.value).unwrap(),
                CoreCommandEvent::Failed {
                    error: "provider failed".into()
                }
            );
        };
        tokio::join!(
            forward_command_stream(request(), sender, receiver, async {
                Err("provider failed".into())
            }),
            consume
        );
    }

    /// Closing the progress producer cannot erase a later terminal command result.
    #[tokio::test]
    async fn progress_channel_closure_does_not_close_completion() {
        let (sender, mut stream) = CoreEventStream::boundedChannel(1);
        let (progress, receiver) = command_progress_channel();
        drop(progress);
        let command = async {
            tokio::task::yield_now().await;
            Ok(operit_command_core::CoreCommandOutput::new())
        };
        let consume = async {
            let event: CoreEvent = stream.recv().await.unwrap();
            assert!(matches!(
                operit_link::fromCoreValue::<CoreCommandEvent>(event.value).unwrap(),
                CoreCommandEvent::Completed { .. }
            ));
        };
        tokio::join!(
            forward_command_stream(request(), sender, receiver, command),
            consume
        );
    }
}
