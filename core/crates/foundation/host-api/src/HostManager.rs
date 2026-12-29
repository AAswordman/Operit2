use std::sync::{Arc, OnceLock};
use crate::ServiceDiscovery::ServiceDiscoveryHost;

use crate::{
    ArchiveStagingHost, AudioPlaybackHost, BluetoothHost, BrowserAutomationHost,
    BrowserAutomationHostFactory,
    BrowserSessionHost, ClipboardHost, ComposeDslWebViewHost, DeviceIoHost, FileSystemHost,
    HostEnvironmentDescriptor, HostJavaScriptRuntimeHost, HostRuntimeEventHost,
    HostRuntimeEventSchedulerHost, HostRuntimeTaskSchedulerHost, HostSecretStore, HttpHost,
    LocalInferenceHost, ManagedRuntimeHost, PluginSdkIpc::PluginSdkIpcHost, RobotFaceHost,
    RuntimeSqliteHost, RuntimeStorageHost, RuntimeStorageWriteHost, SystemOperationHost,
    TerminalHost, ToastHost, TtsPlaybackHost, TtsSynthesisHost, WebSocketHost, WebVisitHost,
    SerialPortHost, TcpHost,
};

static DEFAULT_HTTP_SERVER_HOST: OnceLock<Arc<dyn crate::HttpServer::HttpServerHost>> = OnceLock::new();
pub fn setDefaultHttpServerHost(host: Arc<dyn crate::HttpServer::HttpServerHost>) {
    let _ = DEFAULT_HTTP_SERVER_HOST.set(host);
}
pub fn defaultHttpServerHost() -> crate::HostResult<Arc<dyn crate::HttpServer::HttpServerHost>> {
    DEFAULT_HTTP_SERVER_HOST.get().cloned()
        .ok_or_else(|| crate::HostError::new("The active Host has not registered an HTTP server provider"))
}
static DEFAULT_TCP_HOST: OnceLock<Arc<dyn TcpHost>> = OnceLock::new();

pub fn setDefaultTcpHost(host: Arc<dyn TcpHost>) {
    let _ = DEFAULT_TCP_HOST.set(host);
}

pub fn defaultTcpHost() -> crate::HostResult<Arc<dyn TcpHost>> {
    DEFAULT_TCP_HOST.get().cloned()
        .ok_or_else(|| crate::HostError::new("The active Host has not registered a TCP provider"))
}

static DEFAULT_HTTP_HOST: OnceLock<Arc<dyn HttpHost>> = OnceLock::new();
static DEFAULT_BUNDLED_RESOURCE_HOST: OnceLock<Arc<dyn crate::BundledResourceHost::BundledResourceHost>> = OnceLock::new();

/// Registers the immutable resource provider selected by the application entry point.
pub fn setDefaultBundledResourceHost(host: Arc<dyn crate::BundledResourceHost::BundledResourceHost>) {
    let _ = DEFAULT_BUNDLED_RESOURCE_HOST.set(host);
}

/// Requires an application resource provider for assets built without embedded bytes.
pub fn defaultBundledResourceHost() -> Result<Arc<dyn crate::BundledResourceHost::BundledResourceHost>, String> {
    DEFAULT_BUNDLED_RESOURCE_HOST.get().cloned()
        .ok_or_else(|| "The application has not registered its bundled resource Host".to_string())
}
static DEFAULT_SERIAL_PORT_HOST: OnceLock<Arc<dyn SerialPortHost>> = OnceLock::new();

#[allow(non_snake_case)]
pub fn setDefaultSerialPortHost(host: Arc<dyn SerialPortHost>) {
    let _ = DEFAULT_SERIAL_PORT_HOST.set(host);
}

#[allow(non_snake_case)]
pub fn defaultSerialPortHost() -> crate::HostResult<Arc<dyn SerialPortHost>> {
    DEFAULT_SERIAL_PORT_HOST.get().cloned()
        .ok_or_else(|| crate::HostError::new("The active Host has not registered a serial port provider"))
}
static DEFAULT_WEBSOCKET_HOST: OnceLock<Arc<dyn WebSocketHost>> = OnceLock::new();
static DEFAULT_JAVASCRIPT_RUNTIME_HOST: OnceLock<Arc<dyn HostJavaScriptRuntimeHost>> =
    OnceLock::new();
static DEFAULT_RUNTIME_TASK_SCHEDULER_HOST: OnceLock<Arc<dyn HostRuntimeTaskSchedulerHost>> =
    OnceLock::new();

static DEFAULT_SERVICE_DISCOVERY_HOST: OnceLock<Arc<dyn ServiceDiscoveryHost>> = OnceLock::new();

/// Registers the service discovery provider installed by the active host.
pub fn setDefaultServiceDiscoveryHost(host: Arc<dyn ServiceDiscoveryHost>) {
    let _ = DEFAULT_SERVICE_DISCOVERY_HOST.set(host);
}

/// Returns the service discovery capability or an explicit unsupported-capability error.
pub fn defaultServiceDiscoveryHost() -> crate::HostResult<Arc<dyn ServiceDiscoveryHost>> {
    DEFAULT_SERVICE_DISCOVERY_HOST.get().cloned()
        .ok_or_else(|| crate::HostError::new("The active Host has not registered service discovery"))
}

/// Command callback used by hosts that expose core operations as argv-style calls.
pub type CoreCommandExecutor = Arc<
    dyn Fn(
            Vec<String>,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'static>,
        > + Send
        + Sync,
>;

/// Registers the HTTP host shared by services that are not passed an explicit context.
#[allow(non_snake_case)]
pub fn setDefaultHttpHost(host: Arc<dyn HttpHost>) {
    let _ = DEFAULT_HTTP_HOST.set(host);
}

/// Returns the globally registered HTTP host for runtime network services.
#[allow(non_snake_case)]
pub fn defaultHttpHost() -> Arc<dyn HttpHost> {
    DEFAULT_HTTP_HOST
        .get()
        .expect("HTTP host must be configured before using HTTP-backed runtime services")
        .clone()
}

/// Registers the WebSocket host shared by Link transport carriers.
#[allow(non_snake_case)]
pub fn setDefaultWebSocketHost(host: Arc<dyn WebSocketHost>) {
    let _ = DEFAULT_WEBSOCKET_HOST.set(host);
}

/// Returns the globally registered WebSocket host for Link transport carriers.
#[allow(non_snake_case)]
pub fn defaultWebSocketHost() -> Arc<dyn WebSocketHost> {
    DEFAULT_WEBSOCKET_HOST
        .get()
        .expect("WebSocket host must be configured before using WebSocket-backed Link carriers")
        .clone()
}

/// Registers the JavaScript runtime host shared by execution engines.
#[allow(non_snake_case)]
pub fn setDefaultHostJavaScriptRuntimeHost(host: Arc<dyn HostJavaScriptRuntimeHost>) {
    let _ = DEFAULT_JAVASCRIPT_RUNTIME_HOST.set(host);
}

/// Returns the JavaScript runtime host configured by runtime initialization.
#[allow(non_snake_case)]
pub fn defaultHostJavaScriptRuntimeHost() -> Arc<dyn HostJavaScriptRuntimeHost> {
    DEFAULT_JAVASCRIPT_RUNTIME_HOST
        .get()
        .expect("JavaScript runtime host must be configured before creating execution engines")
        .clone()
}

/// Registers the task scheduler shared by runtime services that do not own a HostManager.
#[allow(non_snake_case)]
pub fn setDefaultHostRuntimeTaskSchedulerHost(host: Arc<dyn HostRuntimeTaskSchedulerHost>) {
    let _ = DEFAULT_RUNTIME_TASK_SCHEDULER_HOST.set(host);
}

/// Returns the task scheduler configured by runtime initialization.
#[allow(non_snake_case)]
pub fn defaultHostRuntimeTaskSchedulerHost() -> Arc<dyn HostRuntimeTaskSchedulerHost> {
    DEFAULT_RUNTIME_TASK_SCHEDULER_HOST
        .get()
        .expect("runtime task scheduler host must be configured before scheduling runtime work")
        .clone()
}

/// Bundles host-provided capabilities that the runtime can call through stable traits.
#[derive(Clone, Default)]
pub struct HostManager {
    pub uiAutomationHost: Option<Arc<dyn crate::UiAutomation::UiAutomationHost>>,
    pub serviceDiscoveryHost: Option<Arc<dyn ServiceDiscoveryHost>>,
    pub httpServerHost: Option<Arc<dyn crate::HttpServer::HttpServerHost>>,
    pub tcpHost: Option<Arc<dyn TcpHost>>,
    pub iceHost: Option<Arc<dyn crate::IceHost>>,
    pub serialPortHost: Option<Arc<dyn SerialPortHost>>,
    pub fileSystemHost: Option<Arc<dyn FileSystemHost>>,
    pub webVisitHost: Option<Arc<dyn WebVisitHost>>,
    pub browserAutomationHost: Option<Arc<dyn BrowserAutomationHost>>,
    /// Managed desktop Chromium stays available when the UI installs a workspace browser.
    pub managedBrowserHost: Option<Arc<dyn BrowserAutomationHost>>,
    pub browserSessionHost: Option<Arc<dyn BrowserSessionHost>>,
    pub floatingWindowHost: Option<Arc<dyn crate::FloatingWindowHost>>,
    pub composeDslWebViewHost: Option<Arc<dyn ComposeDslWebViewHost>>,
    pub httpHost: Option<Arc<dyn HttpHost>>,
    pub webSocketHost: Option<Arc<dyn WebSocketHost>>,
    pub systemOperationHost: Option<Arc<dyn SystemOperationHost>>,
    pub toastHost: Option<Arc<dyn ToastHost>>,
    pub clipboardHost: Option<Arc<dyn ClipboardHost>>,
    pub audioPlaybackHost: Option<Arc<dyn AudioPlaybackHost>>,
    pub bluetoothHost: Option<Arc<dyn BluetoothHost>>,
    pub deviceIoHost: Option<Arc<dyn DeviceIoHost>>,
    pub robotFaceHost: Option<Arc<dyn RobotFaceHost>>,
    pub ttsSynthesisHost: Option<Arc<dyn TtsSynthesisHost>>,
    pub ttsPlaybackHost: Option<Arc<dyn TtsPlaybackHost>>,
    pub localInferenceHost: Option<Arc<dyn LocalInferenceHost>>,
    pub managedRuntimeHost: Option<Arc<dyn ManagedRuntimeHost>>,
    pub terminalHost: Option<Arc<dyn TerminalHost>>,
    pub runtimeStorageHost: Option<Arc<dyn RuntimeStorageHost>>,
    pub runtimeStorageWriteHost: Option<Arc<dyn RuntimeStorageWriteHost>>,
    pub archiveStagingHost: Option<Arc<dyn ArchiveStagingHost>>,
    pub runtimeSqliteHost: Option<Arc<dyn RuntimeSqliteHost>>,
    pub hostSecretStore: Option<Arc<dyn HostSecretStore>>,
    pub hostRuntimeEventHost: Option<Arc<dyn HostRuntimeEventHost>>,
    pub hostRuntimeEventSchedulerHost: Option<Arc<dyn HostRuntimeEventSchedulerHost>>,
    pub hostRuntimeTaskSchedulerHost: Option<Arc<dyn HostRuntimeTaskSchedulerHost>>,
    pub hostJavaScriptRuntimeHost: Option<Arc<dyn HostJavaScriptRuntimeHost>>,
    pub pluginSdkIpcHost: Option<Arc<dyn PluginSdkIpcHost>>,
    pub hostEnvironment: HostEnvironmentDescriptor,
    /// Names the owner interaction namespace; embedded frontends use the process namespace.
    pub ownerInteractionScope: String,
    pub coreCommandExecutor: Option<CoreCommandExecutor>,
}

impl HostManager {
    /// Installs the platform-owned accessibility and input provider.
    pub fn withUiAutomationHost(mut self, host: Arc<dyn crate::UiAutomation::UiAutomationHost>) -> Self {
        self.uiAutomationHost = Some(host);
        self
    }
    /// Returns this runtime's VFS without exposing path resolution to its consumers.
    pub fn vfs(&self) -> Result<operit_vfs::VisualFileSystem::VisualFileSystem, String> {
        let storage = self.runtimeStorageHost.clone().ok_or("RuntimeStorageHost is required for VFS")?;
        let backend = self.fileSystemHost.clone().ok_or("FileSystemHost is required for VFS")?;
        operit_vfs::VisualFileSystem::VisualFileSystem::fromStorage(backend, storage)
    }

    /// Installs the host-owned service discovery capability.
    pub fn withServiceDiscoveryHost(mut self, host: Arc<dyn ServiceDiscoveryHost>) -> Self {
        self.serviceDiscoveryHost = Some(host);
        self
    }

    /// Creates a context with no host integrations and the default Android descriptor.
    pub fn new() -> Self {
        Self {
            uiAutomationHost: None,
            fileSystemHost: None,
            webVisitHost: None,
            browserAutomationHost: None,
            managedBrowserHost: None,
            browserSessionHost: None,
            floatingWindowHost: None,
            composeDslWebViewHost: None,
            httpHost: None,
            webSocketHost: None,
            httpServerHost: None,
            tcpHost: None,
            iceHost: None,
            serialPortHost: None,
            serviceDiscoveryHost: None,
            systemOperationHost: None,
            toastHost: None,
            clipboardHost: None,
            audioPlaybackHost: None,
            bluetoothHost: None,
            deviceIoHost: None,
            robotFaceHost: None,
            ttsSynthesisHost: None,
            ttsPlaybackHost: None,
            localInferenceHost: None,
            managedRuntimeHost: None,
            terminalHost: None,
            runtimeStorageHost: None,
            runtimeStorageWriteHost: None,
            archiveStagingHost: None,
            runtimeSqliteHost: None,
            hostSecretStore: None,
            hostRuntimeEventHost: None,
            hostRuntimeEventSchedulerHost: None,
            hostRuntimeTaskSchedulerHost: None,
            hostJavaScriptRuntimeHost: None,
            pluginSdkIpcHost: None,
            hostEnvironment: HostEnvironmentDescriptor::android(),
            ownerInteractionScope: String::new(),
            coreCommandExecutor: None,
        }
    }

    /// Creates a context backed by a file-system host and its environment descriptor.
    #[allow(non_snake_case)]
    pub fn withFileSystemHost(host: Arc<dyn FileSystemHost>) -> Self {
        let hostEnvironment = host.environmentDescriptor();
        Self {
            uiAutomationHost: None,
            fileSystemHost: Some(host),
            webVisitHost: None,
            browserAutomationHost: None,
            managedBrowserHost: None,
            browserSessionHost: None,
            floatingWindowHost: None,
            composeDslWebViewHost: None,
            httpHost: None,
            webSocketHost: None,
            httpServerHost: None,
            tcpHost: None,
            iceHost: None,
            serialPortHost: None,
            serviceDiscoveryHost: None,
            systemOperationHost: None,
            toastHost: None,
            clipboardHost: None,
            audioPlaybackHost: None,
            bluetoothHost: None,
            deviceIoHost: None,
            robotFaceHost: None,
            ttsSynthesisHost: None,
            ttsPlaybackHost: None,
            localInferenceHost: None,
            managedRuntimeHost: None,
            terminalHost: None,
            runtimeStorageHost: None,
            runtimeStorageWriteHost: None,
            archiveStagingHost: None,
            runtimeSqliteHost: None,
            hostSecretStore: None,
            hostRuntimeEventHost: None,
            hostRuntimeEventSchedulerHost: None,
            hostRuntimeTaskSchedulerHost: None,
            hostJavaScriptRuntimeHost: None,
            pluginSdkIpcHost: None,
            hostEnvironment,
            ownerInteractionScope: String::new(),
            coreCommandExecutor: None,
        }
    }

    /// Creates a context with file-system and web-visit hosts.
    #[allow(non_snake_case)]
    pub fn withFileSystemAndWebVisitHosts(
        fileSystemHost: Arc<dyn FileSystemHost>,
        webVisitHost: Arc<dyn WebVisitHost>,
    ) -> Self {
        let hostEnvironment = fileSystemHost.environmentDescriptor();
        Self {
            uiAutomationHost: None,
            fileSystemHost: Some(fileSystemHost),
            webVisitHost: Some(webVisitHost),
            browserAutomationHost: None,
            managedBrowserHost: None,
            browserSessionHost: None,
            floatingWindowHost: None,
            composeDslWebViewHost: None,
            httpHost: None,
            webSocketHost: None,
            httpServerHost: None,
            tcpHost: None,
            iceHost: None,
            serialPortHost: None,
            serviceDiscoveryHost: None,
            systemOperationHost: None,
            toastHost: None,
            clipboardHost: None,
            audioPlaybackHost: None,
            bluetoothHost: None,
            deviceIoHost: None,
            robotFaceHost: None,
            ttsSynthesisHost: None,
            ttsPlaybackHost: None,
            localInferenceHost: None,
            managedRuntimeHost: None,
            terminalHost: None,
            runtimeStorageHost: None,
            runtimeStorageWriteHost: None,
            archiveStagingHost: None,
            runtimeSqliteHost: None,
            hostSecretStore: None,
            hostRuntimeEventHost: None,
            hostRuntimeEventSchedulerHost: None,
            hostRuntimeTaskSchedulerHost: None,
            hostJavaScriptRuntimeHost: None,
            pluginSdkIpcHost: None,
            hostEnvironment,
            ownerInteractionScope: String::new(),
            coreCommandExecutor: None,
        }
    }

    /// Creates a context with file, web, and system-operation hosts.
    #[allow(non_snake_case)]
    pub fn withFileSystemWebVisitAndSystemOperationHosts(
        fileSystemHost: Arc<dyn FileSystemHost>,
        webVisitHost: Arc<dyn WebVisitHost>,
        systemOperationHost: Arc<dyn SystemOperationHost>,
    ) -> Self {
        let hostEnvironment = fileSystemHost.environmentDescriptor();
        Self {
            uiAutomationHost: None,
            fileSystemHost: Some(fileSystemHost),
            webVisitHost: Some(webVisitHost),
            browserAutomationHost: None,
            managedBrowserHost: None,
            browserSessionHost: None,
            floatingWindowHost: None,
            composeDslWebViewHost: None,
            httpHost: None,
            webSocketHost: None,
            httpServerHost: None,
            tcpHost: None,
            iceHost: None,
            serialPortHost: None,
            serviceDiscoveryHost: None,
            systemOperationHost: Some(systemOperationHost),
            toastHost: None,
            clipboardHost: None,
            audioPlaybackHost: None,
            bluetoothHost: None,
            deviceIoHost: None,
            robotFaceHost: None,
            ttsSynthesisHost: None,
            ttsPlaybackHost: None,
            localInferenceHost: None,
            managedRuntimeHost: None,
            terminalHost: None,
            runtimeStorageHost: None,
            runtimeStorageWriteHost: None,
            archiveStagingHost: None,
            runtimeSqliteHost: None,
            hostSecretStore: None,
            hostRuntimeEventHost: None,
            hostRuntimeEventSchedulerHost: None,
            hostRuntimeTaskSchedulerHost: None,
            hostJavaScriptRuntimeHost: None,
            pluginSdkIpcHost: None,
            hostEnvironment,
            ownerInteractionScope: String::new(),
            coreCommandExecutor: None,
        }
    }

    /// Installs HTTP independently of the full desktop runtime.
    #[allow(non_snake_case)]
    pub fn withHttpHost(mut self, host: Arc<dyn HttpHost>) -> Self {
        self.httpHost = Some(host);
        self
    }

    /// Creates the standard full runtime context used by managed desktop and mobile hosts.
    #[allow(non_snake_case)]
    pub fn withFileSystemWebVisitSystemOperationAndManagedRuntimeHosts(
        fileSystemHost: Arc<dyn FileSystemHost>,
        webVisitHost: Arc<dyn WebVisitHost>,
        httpHost: Arc<dyn HttpHost>,
        systemOperationHost: Arc<dyn SystemOperationHost>,
        managedRuntimeHost: Arc<dyn ManagedRuntimeHost>,
        runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
        runtimeSqliteHost: Arc<dyn RuntimeSqliteHost>,
    ) -> Self {
        let hostEnvironment = fileSystemHost.environmentDescriptor();
        Self {
            uiAutomationHost: None,
            fileSystemHost: Some(fileSystemHost),
            webVisitHost: Some(webVisitHost),
            browserAutomationHost: None,
            managedBrowserHost: None,
            browserSessionHost: None,
            floatingWindowHost: None,
            composeDslWebViewHost: None,
            httpHost: Some(httpHost),
            webSocketHost: None,
            httpServerHost: None,
            tcpHost: None,
            iceHost: None,
            serialPortHost: None,
            serviceDiscoveryHost: None,
            systemOperationHost: Some(systemOperationHost),
            toastHost: None,
            clipboardHost: None,
            audioPlaybackHost: None,
            bluetoothHost: None,
            deviceIoHost: None,
            robotFaceHost: None,
            ttsSynthesisHost: None,
            ttsPlaybackHost: None,
            localInferenceHost: None,
            managedRuntimeHost: Some(managedRuntimeHost),
            terminalHost: None,
            runtimeStorageHost: Some(runtimeStorageHost),
            runtimeStorageWriteHost: None,
            archiveStagingHost: None,
            runtimeSqliteHost: Some(runtimeSqliteHost),
            hostSecretStore: None,
            hostRuntimeEventHost: None,
            hostRuntimeEventSchedulerHost: None,
            hostRuntimeTaskSchedulerHost: None,
            hostJavaScriptRuntimeHost: None,
            pluginSdkIpcHost: None,
            hostEnvironment,
            ownerInteractionScope: String::new(),
            coreCommandExecutor: None,
        }
    }

    /// Adds a command executor for host-dispatched core commands.
    #[allow(non_snake_case)]
    pub fn withCoreCommandExecutor(mut self, executor: CoreCommandExecutor) -> Self {
        self.coreCommandExecutor = Some(executor);
        self
    }

    /// Adds frontend-owned transient toast presentation.
    #[allow(non_snake_case)]
    pub fn withToastHost(mut self, toastHost: Arc<dyn ToastHost>) -> Self {
        self.toastHost = Some(toastHost);
        self
    }

    /// Adds frontend-owned system clipboard writing.
    #[allow(non_snake_case)]
    pub fn withClipboardHost(mut self, clipboardHost: Arc<dyn ClipboardHost>) -> Self {
        self.clipboardHost = Some(clipboardHost);
        self
    }

    /// Replaces the host environment descriptor used by runtime capability queries.
    #[allow(non_snake_case)]
    pub fn withHostEnvironment(mut self, hostEnvironment: HostEnvironmentDescriptor) -> Self {
        self.hostEnvironment = hostEnvironment;
        self
    }

    /// Installs the platform ICE and reliable data-channel provider.
    pub fn withIceHost(mut self, host: Arc<dyn crate::IceHost>) -> Self {
        self.iceHost = Some(host);
        self
    }

    /// Adds a host-owned WebSocket implementation for Link transport carriers.
    #[allow(non_snake_case)]
    pub fn withWebSocketHost(mut self, webSocketHost: Arc<dyn WebSocketHost>) -> Self {
        self.webSocketHost = Some(webSocketHost);
        self
    }

    pub fn withHttpServerHost(mut self, host: Arc<dyn crate::HttpServer::HttpServerHost>) -> Self {
        self.httpServerHost = Some(host);
        self
    }
    pub fn withTcpHost(mut self, host: Arc<dyn TcpHost>) -> Self {
        self.tcpHost = Some(host);
        self
    }

    /// Installs the platform serial device/accessory provider.
    pub fn withSerialPortHost(mut self, host: Arc<dyn SerialPortHost>) -> Self {
        self.serialPortHost = Some(host);
        self
    }

    /// Installs the host-owned virtual runtime storage used by node-local state.
    #[allow(non_snake_case)]
    pub fn withRuntimeStorageHost(mut self, host: Arc<dyn RuntimeStorageHost>) -> Self {
        self.runtimeStorageHost = Some(host);
        self
    }

    /// Adds host-owned secret storage for runtime encryption keys.
    #[allow(non_snake_case)]
    pub fn withHostSecretStore(mut self, hostSecretStore: Arc<dyn HostSecretStore>) -> Self {
        self.hostSecretStore = Some(hostSecretStore);
        self
    }

    /// Adds platform-owned staged archive storage for streamed transfers.
    #[allow(non_snake_case)]
    pub fn withArchiveStagingHost(
        mut self,
        archiveStagingHost: Arc<dyn ArchiveStagingHost>,
    ) -> Self {
        self.archiveStagingHost = Some(archiveStagingHost);
        self
    }

    /// Adds platform-owned sequential writers for large runtime storage files.
    #[allow(non_snake_case)]
    pub fn withRuntimeStorageWriteHost(
        mut self,
        runtimeStorageWriteHost: Arc<dyn RuntimeStorageWriteHost>,
    ) -> Self {
        self.runtimeStorageWriteHost = Some(runtimeStorageWriteHost);
        self
    }

    /// Adds a terminal host for shell command execution.
    #[allow(non_snake_case)]
    pub fn withTerminalHost(mut self, terminalHost: Arc<dyn TerminalHost>) -> Self {
        self.terminalHost = Some(terminalHost);
        self
    }

    /// Adds an audio playback host for generated or captured media output.
    #[allow(non_snake_case)]
    pub fn withAudioPlaybackHost(mut self, audioPlaybackHost: Arc<dyn AudioPlaybackHost>) -> Self {
        self.audioPlaybackHost = Some(audioPlaybackHost);
        self
    }

    /// Adds a Bluetooth host for nearby-device operations.
    #[allow(non_snake_case)]
    pub fn withBluetoothHost(mut self, bluetoothHost: Arc<dyn BluetoothHost>) -> Self {
        self.bluetoothHost = Some(bluetoothHost);
        self
    }

    /// Adds a board-level digital I/O host for Edge device apps.
    #[allow(non_snake_case)]
    pub fn withDeviceIoHost(mut self, deviceIoHost: Arc<dyn DeviceIoHost>) -> Self {
        self.deviceIoHost = Some(deviceIoHost);
        self
    }

    /// Adds a board-owned robot face host for expression rendering.
    #[allow(non_snake_case)]
    pub fn withRobotFaceHost(mut self, robotFaceHost: Arc<dyn RobotFaceHost>) -> Self {
        self.robotFaceHost = Some(robotFaceHost);
        self
    }

    /// Adds a host-backed text-to-speech synthesis service.
    #[allow(non_snake_case)]
    pub fn withTtsSynthesisHost(mut self, ttsSynthesisHost: Arc<dyn TtsSynthesisHost>) -> Self {
        self.ttsSynthesisHost = Some(ttsSynthesisHost);
        self
    }

    /// Adds a host-backed text-to-speech playback service.
    #[allow(non_snake_case)]
    pub fn withTtsPlaybackHost(mut self, ttsPlaybackHost: Arc<dyn TtsPlaybackHost>) -> Self {
        self.ttsPlaybackHost = Some(ttsPlaybackHost);
        self
    }

    /// Adds a platform host for local model inference.
    #[allow(non_snake_case)]
    pub fn withLocalInferenceHost(
        mut self,
        localInferenceHost: Arc<dyn LocalInferenceHost>,
    ) -> Self {
        self.localInferenceHost = Some(localInferenceHost);
        self
    }

    /// Installs the desktop automation service independently of the UI owner.
    #[allow(non_snake_case)]
    pub fn withManagedBrowserHost(mut self, host: Arc<dyn BrowserAutomationHost>) -> Self {
        self.managedBrowserHost = Some(host.clone());
        self.withBrowserAutomationHost(host)
    }

    /// Adds a browser automation host for web interaction tools.
    #[allow(non_snake_case)]
    pub fn withBrowserAutomationHost(
        mut self,
        browserAutomationHost: Arc<dyn BrowserAutomationHost>,
    ) -> Self {
        self.browserAutomationHost = Some(browserAutomationHost);
        self
    }

    /// Constructs a browser automation host with this runtime's file-system capability.
    #[allow(non_snake_case)]
    pub fn withBrowserAutomationHostFactory(self, factory: BrowserAutomationHostFactory) -> Self {
        let fileSystemHost = self
            .fileSystemHost
            .clone()
            .expect("FileSystemHost must be configured before constructing a browser host");
        self.withBrowserAutomationHost(factory(fileSystemHost))
    }

    /// Adds a browser session host for interactive browser sessions.
    #[allow(non_snake_case)]
    pub fn withBrowserSessionHost(
        mut self,
        browserSessionHost: Arc<dyn BrowserSessionHost>,
    ) -> Self {
        self.browserSessionHost = Some(browserSessionHost);
        self
    }

    /// Adds a Compose DSL WebView host for rendering tool-provided UI modules.
    #[allow(non_snake_case)]
    pub fn withComposeDslWebViewHost(
        mut self,
        composeDslWebViewHost: Arc<dyn ComposeDslWebViewHost>,
    ) -> Self {
        self.composeDslWebViewHost = Some(composeDslWebViewHost);
        self
    }

    /// Adds a host runtime-event bridge for inbound external events.
    #[allow(non_snake_case)]
    pub fn withHostRuntimeEventHost(
        mut self,
        hostRuntimeEventHost: Arc<dyn HostRuntimeEventHost>,
    ) -> Self {
        self.hostRuntimeEventHost = Some(hostRuntimeEventHost);
        self
    }

    /// Adds a host-owned timer and interval scheduler for ToolPkg events.
    #[allow(non_snake_case)]
    pub fn withHostRuntimeEventSchedulerHost(
        mut self,
        hostRuntimeEventSchedulerHost: Arc<dyn HostRuntimeEventSchedulerHost>,
    ) -> Self {
        self.hostRuntimeEventSchedulerHost = Some(hostRuntimeEventSchedulerHost);
        self
    }

    /// Adds a host-owned scheduler for one-shot runtime tasks.
    #[allow(non_snake_case)]
    pub fn withHostRuntimeTaskSchedulerHost(
        mut self,
        hostRuntimeTaskSchedulerHost: Arc<dyn HostRuntimeTaskSchedulerHost>,
    ) -> Self {
        self.hostRuntimeTaskSchedulerHost = Some(hostRuntimeTaskSchedulerHost);
        self
    }

    /// Adds a host-owned JavaScript runtime and affine state executor.
    #[allow(non_snake_case)]
    pub fn withHostJavaScriptRuntimeHost(
        mut self,
        hostJavaScriptRuntimeHost: Arc<dyn HostJavaScriptRuntimeHost>,
    ) -> Self {
        self.hostJavaScriptRuntimeHost = Some(hostJavaScriptRuntimeHost);
        self
    }

    /// Adds the Plugin SDK IPC carrier used to admit third-party clients into Operit.
    #[allow(non_snake_case)]
    pub fn withPluginSdkIpcHost(mut self, pluginSdkIpcHost: Arc<dyn PluginSdkIpcHost>) -> Self {
        self.pluginSdkIpcHost = Some(pluginSdkIpcHost);
        self
    }
}

impl HostManager {
    /// Registers the owner responsible for creating and controlling floating surfaces.
    pub fn withFloatingWindowHost(mut self, host: Arc<dyn crate::FloatingWindowHost>) -> Self {
        self.floatingWindowHost = Some(host);
        self
    }
}
