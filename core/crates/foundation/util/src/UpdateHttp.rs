//! Async update requests over the Host's ordered HTTP callbacks.
use crate::OrderedCallbacks::OrderedCallbacks;
use crossbeam_utils::atomic::AtomicCell;
use operit_host_api::{HttpDownloadControl, HttpHost, HttpRequestData, HttpResponseHead};
use std::ops::ControlFlow;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::oneshot;

static NEXT_REQUEST: AtomicUsize = AtomicUsize::new(0);

pub(crate) enum UpdateHttpEvent {
    Head(HttpResponseHead),
    Bytes(Vec<u8>),
}

enum Callback {
    Event(UpdateHttpEvent),
    Close(Result<(), String>),
    Abort,
}

struct RequestGuard {
    host: Arc<dyn HttpHost>,
    id: String,
    abort: Box<dyn Fn() + Send + Sync>,
}

impl Drop for RequestGuard {
    /// Cancels header and body reads when the future completes or is dropped.
    fn drop(&mut self) {
        (self.abort)();
        let _ = self.host.closeHttpByteStream(&self.id);
    }
}

/// Awaits a required response, consuming each callback in publication order.
#[cfg(test)]
pub(crate) async fn request(
    host: Arc<dyn HttpHost>,
    request: HttpRequestData,
    control: HttpDownloadControl,
    mut consume: impl FnMut(UpdateHttpEvent) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    requestResource(host, request, control, false, (), move |_, event| {
        consume(event).map(ControlFlow::Continue)
    })
    .await
    .map(|_| ())
}

/// Streams a response into owned state and returns that state on successful completion.
/// Only an optional request treats HTTP 404 and 410 as an absent resource.
pub(crate) async fn requestResource<S: Send + 'static>(
    host: Arc<dyn HttpHost>,
    request: HttpRequestData,
    control: HttpDownloadControl,
    optional: bool,
    state: S,
    consume: impl FnMut(&mut S, UpdateHttpEvent) -> Result<ControlFlow<()>, String> + Send + 'static,
) -> Result<(bool, S), String> {
    if control.isCancelled() {
        return Err("UPDATE_CANCELLED".into());
    }
    let (sender, mut receiver) = oneshot::channel();
    let mut active = Some((state, sender, consume));
    let mut receivedHead = false;
    let callbacks = Arc::new(OrderedCallbacks::new(move |callback| {
        let Some((state, _, consume)) = active.as_mut() else {
            return;
        };
        let result = match callback {
            Callback::Event(UpdateHttpEvent::Head(head))
                if !receivedHead && optional && matches!(head.statusCode, 404 | 410) =>
            {
                Ok(false)
            }
            Callback::Event(UpdateHttpEvent::Head(_)) if receivedHead => {
                Err("HTTP Host sent duplicate headers".into())
            }
            Callback::Event(UpdateHttpEvent::Head(head))
                if !(200..300).contains(&head.statusCode) =>
            {
                Err(format!("HTTP {}: {}", head.statusCode, head.statusMessage))
            }
            Callback::Event(UpdateHttpEvent::Bytes(_)) if !receivedHead => {
                Err("HTTP Host sent bytes before headers".into())
            }
            Callback::Event(event) => {
                receivedHead = true;
                match consume(state, event) {
                    Ok(ControlFlow::Continue(())) => return,
                    Ok(ControlFlow::Break(())) => Ok(true),
                    Err(error) => Err(error),
                }
            }
            Callback::Close(result) => result.and_then(|()| {
                if receivedHead {
                    Ok(true)
                } else {
                    Err("HTTP Host closed without headers".into())
                }
            }),
            Callback::Abort => Err("Update request dropped".into()),
        };
        if let Some((state, sender, consume)) = active.take() {
            drop(consume);
            let completion = match result {
                Ok(present) => Ok((present, state)),
                Err(error) => {
                    drop(state);
                    Err(error)
                }
            };
            let _ = sender.send(completion);
        }
    }));
    let abort = Arc::downgrade(&callbacks);
    let guard = RequestGuard {
        host,
        id: format!(
            "update-http-{}",
            NEXT_REQUEST.fetch_add(1, Ordering::Relaxed)
        ),
        abort: Box::new(move || {
            if let Some(callbacks) = abort.upgrade() {
                callbacks.submit(Callback::Abort);
            }
        }),
    };
    let head = callbacks.clone();
    let bytes = callbacks.clone();
    guard
        .host
        .openHttpResponseStream(
            guard.id.clone(),
            request,
            Arc::new(move |value| head.submit(Callback::Event(UpdateHttpEvent::Head(value)))),
            Arc::new(move |value| bytes.submit(Callback::Event(UpdateHttpEvent::Bytes(value)))),
            Arc::new(move |result| callbacks.submit(Callback::Close(result))),
        )
        .map_err(|error| error.to_string())?;

    let (cancelSender, cancelled) = oneshot::channel();
    const { assert!(AtomicCell::<Option<Box<oneshot::Sender<()>>>>::is_lock_free()) };
    let cancelSender = AtomicCell::new(Some(Box::new(cancelSender)));
    let _subscription = control.onCancel(Arc::new(move || {
        if let Some(sender) = cancelSender.take() {
            let _ = sender.send(());
        }
    }));
    tokio::select! {
        biased;
        _ = cancelled => {
            (guard.abort)();
            let _ = receiver.await;
            Err("UPDATE_CANCELLED".into())
        },
        result = &mut receiver => result.map_err(|_| "HTTP Host disconnected without completion".to_string())?,
    }
}

#[cfg(test)]
#[path = "UpdateHttpTests.rs"]
pub(crate) mod tests;
