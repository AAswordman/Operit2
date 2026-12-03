//! Keeps native connection admission independent of the gateway's management executor.

use crate::host::daemon::ControlListener;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_host_native_common::{DaemonHost::ControlStream, NativeHostRuntimeTaskSchedulerHost};
use std::io;
use tokio::sync::{mpsc, oneshot};

/// Bounds accepted carriers while the gateway's management LocalSet is occupied.
pub(crate) struct IncomingConnections {
    incoming: mpsc::Receiver<io::Result<ControlStream>>,
    _cancel: oneshot::Sender<()>,
}

impl IncomingConnections {
    /// Admits carriers on the shared Host executor without moving any Core state.
    pub(crate) fn new(mut listener: ControlListener) -> Result<Self, String> {
        let (sender, incoming) = mpsc::channel(64);
        let (cancel, mut cancelled) = oneshot::channel();
        NativeHostRuntimeTaskSchedulerHost::new()
            .scheduleHostRuntimePooledTask(
                "gateway-accept",
                None,
                Box::pin(async move {
                    loop {
                        let result = tokio::select! {
                            biased;
                            _ = &mut cancelled => return,
                            result = listener.accept() => result,
                        };
                        let failed = result.is_err();
                        tokio::select! {
                            biased;
                            _ = &mut cancelled => return,
                            sent = sender.send(result) => if sent.is_err() { return; },
                        }
                        if failed {
                            return;
                        }
                    }
                }),
            )
            .map_err(|error| error.to_string())?;
        Ok(Self {
            incoming,
            _cancel: cancel,
        })
    }

    /// Hands each accepted carrier or terminal listener error to its Core owner.
    pub(crate) async fn accept(&mut self) -> io::Result<ControlStream> {
        self.incoming.recv().await.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Gateway connection acceptor stopped",
            )
        })?
    }
}
