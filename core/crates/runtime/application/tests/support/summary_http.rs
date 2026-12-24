use operit_host_api::*;
use std::sync::Mutex;

type PendingSummary = (HttpStreamChunkCallback, HttpStreamClosedCallback, Vec<u8>);

/// Holds one actual provider response until the test changes the source conversation.
#[derive(Default)]
pub(crate) struct SummaryHttpHost(pub Mutex<Option<PendingSummary>>, pub tokio::sync::Notify, pub std::sync::atomic::AtomicBool);

impl HttpStreamHost for SummaryHttpHost {
    /// Requires the provider's metadata-aware HTTP boundary.
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("summary must use response metadata")
    }

    /// Opens the response but withholds the generated summary until explicitly released.
    fn openHttpResponseStream(
        &self,
        _: String,
        request: HttpRequestData,
        head: HttpStreamResponseCallback,
        chunk: HttpStreamChunkCallback,
        closed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        assert_eq!(request.url, "https://summary.invalid/v1/chat/completions");
        let limit = self.2.swap(false, std::sync::atomic::Ordering::SeqCst);
        head(HttpResponseHead {
            finalUrl: request.url,
            statusCode: if limit { 400 } else { 200 },
            statusMessage: if limit { "Bad Request" } else { "OK" }.into(),
            headers: vec![("Content-Type".into(), if limit { "application/json" } else { "text/event-stream" }.into())],
        });
        assert!(self.0.lock().unwrap().replace((chunk, closed, request.body)).is_none());
        self.1.notify_one();
        Ok(())
    }

    /// Accepts the provider's normal stream cleanup.
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for SummaryHttpHost {
    /// Keeps image transport within the host contract.
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    /// Forbids unintended catalog downloads or buffered model requests.
    async fn executeHttpRequest(&self, _: HttpRequestData) -> HostResult<HttpResponseData> {
        panic!("summary fixture must not make buffered HTTP requests")
    }
    /// Forbids unrelated downloads.
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        panic!("summary fixture must not download files")
    }
}
