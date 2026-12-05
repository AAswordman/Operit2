//! Buffered responses collected from cancellable Host response callbacks.

use crate::{HostError, HostResult, HttpRequestData, HttpResponseData, HttpResponseHead, HttpStreamHost};
use futures_channel::oneshot;
use std::sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}};

struct ResponseState {
    response: Option<HttpResponseData>,
    completion: Option<oneshot::Sender<Result<HttpResponseData, String>>>,
}

impl ResponseState {
    /// Accepts exactly one response head before any body bytes.
    fn head(&mut self, head: HttpResponseHead) {
        if self.completion.is_none() {
            return;
        }
        if self.response.is_some() {
            self.finish(Err("HTTP Host sent duplicate response headers".into()));
            return;
        }
        self.response = Some(HttpResponseData {
            finalUrl: head.finalUrl,
            statusCode: head.statusCode,
            statusMessage: head.statusMessage,
            headers: head.headers,
            body: Vec::new(),
        });
    }

    /// Appends ordered chunks directly without retaining an unconsumed event queue.
    fn bytes(&mut self, bytes: Vec<u8>) {
        if self.completion.is_none() {
            return;
        }
        match &mut self.response {
            Some(response) => response.body.extend_from_slice(&bytes),
            None => self.finish(Err(
                "HTTP Host sent body bytes before response headers".into()
            )),
        }
    }

    /// Completes a fully read response or preserves the Host's transport error.
    fn closed(&mut self, result: Result<(), String>) {
        let response = result.and_then(|()| {
            self.response
                .take()
                .ok_or_else(|| "HTTP Host closed without response headers".into())
        });
        self.finish(response);
    }

    /// Releases partial data before waking the asynchronous caller.
    fn finish(&mut self, result: Result<HttpResponseData, String>) {
        self.response = None;
        if let Some(completion) = self.completion.take() {
            let _ = completion.send(result);
        }
    }
}

struct RequestGuard<'a, H: HttpStreamHost + ?Sized> {
    host: &'a H,
    id: String,
    state: Arc<Mutex<ResponseState>>,
}

impl<H: HttpStreamHost + ?Sized> Drop for RequestGuard<'_, H> {
    /// Cancels connection and body reads on completion, error, or dropped invocation.
    fn drop(&mut self) {
        self.state
            .lock()
            .expect("HTTP response state poisoned")
            .finish(Err("HTTP request dropped".into()));
        let _ = self.host.closeHttpByteStream(&self.id);
    }
}

/// Awaits a buffered response through the Host's asynchronous stream and timeout policy.
pub(crate) async fn request(
    host: &(impl HttpStreamHost + ?Sized),
    request: HttpRequestData,
) -> HostResult<HttpResponseData> {
    static NEXT_REQUEST_ID: AtomicUsize = AtomicUsize::new(0);
    let (completion, receiver) = oneshot::channel();
    let state = Arc::new(Mutex::new(ResponseState {
        response: None,
        completion: Some(completion),
    }));
    let guard = RequestGuard {
        host,
        id: format!("buffered-http-{}", NEXT_REQUEST_ID.fetch_add(1, Ordering::Relaxed)),
        state: state.clone(),
    };
    let headState = state.clone();
    let bytesState = state.clone();
    guard
        .host
        .openHttpResponseStream(
            guard.id.clone(),
            request,
            Arc::new(move |head| {
                headState
                    .lock()
                    .expect("HTTP response state poisoned")
                    .head(head)
            }),
            Arc::new(move |bytes| {
                bytesState
                    .lock()
                    .expect("HTTP response state poisoned")
                    .bytes(bytes)
            }),
            Arc::new(move |result| {
                state
                    .lock()
                    .expect("HTTP response state poisoned")
                    .closed(result)
            }),
        )?;
    receiver
        .await
        .map_err(|_| HostError::new("HTTP Host disconnected without completion"))?
        .map_err(HostError::new)
}
