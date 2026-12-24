use operit_host_api::{
    HostResult, HttpDownloadControl, HttpDownloadProgressCallback, HttpDownloadRequest,
    HttpDownloadResult, HttpHost, HttpRequestData, HttpStreamChunkCallback,
    HttpStreamClosedCallback, HttpStreamHost, HttpStreamOpenedCallback, HttpStreamResponseCallback,
    WebSocketClosedCallback, WebSocketHost, WebSocketMessageCallback, WebSocketOpenedCallback,
    WebSocketRequestData,
};
use operit_host_native_common::NativeHttpHost;

#[derive(Clone, Debug, Default)]
pub struct OhosHttpHost {
    inner: NativeHttpHost,
}

impl HttpStreamHost for OhosHttpHost {
    /// Streams response headers and body through the shared native network host.
    #[allow(non_snake_case)]
    fn openHttpResponseStream(
        &self,
        streamId: String,
        request: HttpRequestData,
        onResponse: HttpStreamResponseCallback,
        onChunk: HttpStreamChunkCallback,
        onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        self.inner
            .openHttpResponseStream(streamId, request, onResponse, onChunk, onClosed)
    }

    /// Opens one OpenHarmony HTTP byte stream through the shared native Host implementation.
    #[allow(non_snake_case)]
    fn openHttpByteStream(
        &self,
        streamId: String,
        request: HttpRequestData,
        onOpened: HttpStreamOpenedCallback,
        onChunk: HttpStreamChunkCallback,
        onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        self.inner
            .openHttpByteStream(streamId, request, onOpened, onChunk, onClosed)
    }

    /// Closes one OpenHarmony HTTP byte stream.
    #[allow(non_snake_case)]
    fn closeHttpByteStream(&self, streamId: &str) -> HostResult<()> {
        self.inner.closeHttpByteStream(streamId)
    }
}

impl OhosHttpHost {
    /// Creates the OpenHarmony HTTP host.
    pub fn new() -> Self {
        Self {
            inner: NativeHttpHost::new(),
        }
    }
}

impl HttpHost for OhosHttpHost {
    /// Declares the image delivery supported by this HTTP host.
    fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery {
        self.inner.imageDelivery()
    }

    /// Streams one HTTP response directly into the destination file.
    #[allow(non_snake_case)]
    fn downloadToFile(
        &self,
        request: HttpRequestData,
        target: &dyn operit_host_api::FileTarget,
    ) -> HostResult<operit_host_api::HttpFileDownloadResult> {
        self.inner.downloadToFile(request, target)
    }

    /// Downloads files through the native bounded worker pool.
    fn downloadFiles(
        &self,
        request: HttpDownloadRequest,
        control: HttpDownloadControl,
        onProgress: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        self.inner.downloadFiles(request, control, onProgress)
    }
}

impl WebSocketHost for OhosHttpHost {
    /// Opens one OpenHarmony WebSocket through the shared native Host implementation.
    #[allow(non_snake_case)]
    fn openWebSocket(
        &self,
        streamId: String,
        request: WebSocketRequestData,
        onOpened: WebSocketOpenedCallback,
        onMessage: WebSocketMessageCallback,
        onClosed: WebSocketClosedCallback,
    ) -> HostResult<()> {
        self.inner
            .openWebSocket(streamId, request, onOpened, onMessage, onClosed)
    }

    /// Sends one binary message through an OpenHarmony WebSocket.
    #[allow(non_snake_case)]
    fn sendWebSocketMessage(&self, streamId: &str, message: Vec<u8>) -> HostResult<()> {
        self.inner.sendWebSocketMessage(streamId, message)
    }

    /// Propagates native queue backpressure to the peer writer.
    #[allow(non_snake_case)]
    fn sendWebSocketMessageAsync<'a>(
        &'a self, streamId: &'a str, message: Vec<u8>,
    ) -> operit_host_api::HostOperationFuture<'a, ()> {
        self.inner.sendWebSocketMessageAsync(streamId, message)
    }

    /// Sends one UTF-8 text frame through the shared OpenHarmony networking Host.
    #[allow(non_snake_case)]
    fn sendWebSocketText(&self, streamId: &str, text: String) -> HostResult<()> {
        self.inner.sendWebSocketText(streamId, text)
    }

    /// Closes one OpenHarmony WebSocket.
    #[allow(non_snake_case)]
    fn closeWebSocket(&self, streamId: &str) -> HostResult<()> {
        self.inner.closeWebSocket(streamId)
    }
}
