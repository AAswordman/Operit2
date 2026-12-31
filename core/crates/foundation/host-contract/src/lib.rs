#![allow(non_snake_case)]

pub mod AtomicCounter;
pub mod FileSystemResource;
pub mod FileScan;
pub mod BundledResourceHost;
pub mod HostFileSystemRoots;
pub use FileSystemResource::{FileSource, FileTarget};
pub mod RuntimeStorageLayout;
pub mod PortableFilePath;
pub mod PluginStorage;
pub mod HttpServer;
pub mod PluginSdkIpc;
pub mod Tcp;
pub mod Ice;
pub use Ice::{IceHost, IceSession};
pub mod TerminalWorkingDirectory;
pub mod TerminalCommand;
pub mod TerminalText;
pub mod TerminalPtyOutput;
/// Awaits a PTY producer event without a timer or a blocking service worker.
pub type TerminalPtyOutputFuture<'a> = Pin<Box<dyn Future<Output = HostResult<Option<Vec<u8>>>> + 'a>>;
pub mod TerminalControl;
pub mod TerminalProfiles;
pub use TerminalProfiles::{TerminalDistribution, TerminalDistributionInstance, TerminalDistributionStorage, TerminalInstallProgress, TerminalInstallProgressCallback, TerminalProfile, TerminalProfileSettings, TerminalProfileSupport};
pub mod TimeUtils;

/// Host counters are cumulative. An absent counter is not a zero measurement.
#[derive(Default, Debug, Serialize)]
pub struct HostProcessSample {
    pub pid: Option<u32>,
    pub cpuUs: Option<u64>,
    pub rssBytes: Option<u64>,
    pub wasmBytes: Option<u64>,
    pub threads: Vec<HostThreadSample>,
}

/// One thread observed in the runtime process, with cumulative execution time.
#[derive(Debug, Serialize)]
pub struct HostThreadSample {
    pub tid: u64,
    pub name: Option<String>,
    pub state: String,
    pub cpuUs: Option<u64>,
}
pub mod JavaScriptExecutionInterrupt;
pub use JavaScriptExecutionInterrupt::{
    HostJavaScriptExecutionInterrupt, HostJavaScriptInterruptController,
    HostJavaScriptInterruptSubscription,
};
pub mod JavaScriptBootstrap;
pub mod JavaScriptCodeCache;
pub use JavaScriptBootstrap::HostJavaScriptBootstrap;
pub use JavaScriptCodeCache::HostJavaScriptCodeCache;
pub use Tcp::{TcpConnection, TcpHost, TcpListener};
pub mod SerialPort;
pub use SerialPort::{SerialPortConnection, SerialPortHost};

pub use PluginSdkIpc::{
    pluginSdkIpcError, PluginSdkIpcEndpoint, PluginSdkIpcHost, PluginSdkIpcSessionCallbacks,
    PluginSdkIpcSessionId, PLUGIN_SDK_IPC_ENDPOINT_NAME,
};

use std::any::Any;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

pub use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub type HostResult<T> = Result<T, HostError>;

pub type HostRuntimeEventSink = Arc<dyn Fn(Value) + Send + Sync + 'static>;

pub type HostRuntimeEventScheduleSink =
    Arc<dyn Fn(HostRuntimeEventScheduleFire) + Send + Sync + 'static>;

type HostLogSink = Arc<dyn Fn(&str, &str) + Send + Sync + 'static>;
static HOST_LOG_SINK: OnceLock<RwLock<Option<HostLogSink>>> = OnceLock::new();
pub type HostConsoleLogSink = Arc<dyn Fn(i32, &str, &str) + Send + Sync + 'static>;
static HOST_CONSOLE_LOG_SINK: OnceLock<RwLock<Option<HostConsoleLogSink>>> = OnceLock::new();

/// Installs the process-wide host log sink used for host error reporting.
pub fn setHostLogSink(sink: HostLogSink) {
    let holder = HOST_LOG_SINK.get_or_init(|| RwLock::new(None));
    *holder.write().expect("host log sink lock poisoned") = Some(sink);
}

/// Writes a host error message through the installed host log sink.
pub fn logHostError(tag: &str, message: &str) {
    let sink = HOST_LOG_SINK
        .get_or_init(|| RwLock::new(None))
        .read()
        .expect("host log sink lock poisoned")
        .clone()
        .expect("host log sink must be installed before host errors are logged");
    sink(tag, message);
}

/// Installs the host-owned live console sink for runtime log records.
pub fn setHostConsoleLogSink(sink: HostConsoleLogSink) {
    let holder = HOST_CONSOLE_LOG_SINK.get_or_init(|| RwLock::new(None));
    *holder.write().expect("host console log sink lock poisoned") = Some(sink);
}

/// Emits one runtime log record through the host-owned live console sink.
pub fn tryLogHostConsole(priority: i32, tag: &str, message: &str) -> bool {
    let sink = HOST_CONSOLE_LOG_SINK
        .get_or_init(|| RwLock::new(None))
        .read()
        .expect("host console log sink lock poisoned")
        .clone();
    if let Some(sink) = sink {
        sink(priority, tag, message);
        true
    } else {
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostEnvironmentDescriptor {
    pub id: String,
    pub displayName: String,
    pub platform: HostPlatform,
    pub privilege: HostPrivilege,
    pub isolation: HostIsolation,
    pub pathStyleDescriptionEn: String,
    pub pathStyleDescriptionCn: String,
    pub examplePaths: Vec<String>,
    pub usesEnvironmentParameter: bool,
    pub environmentParameterDescriptionEn: String,
    pub environmentParameterDescriptionCn: String,
    pub capabilities: Vec<String>,
    pub structuredCapabilities: Vec<HostCapability>,
    pub onboardingRequirements: Vec<HostOnboardingRequirement>,
    pub workspaceRoots: Vec<WorkspaceRootDescriptor>,
}

impl HostEnvironmentDescriptor {
    /// Builds the Android host descriptor used by mobile runtime prompts.
    pub fn android() -> Self {
        Self {
            id: "android".to_string(),
            displayName: "Android".to_string(),
            platform: HostPlatform::Android,
            privilege: HostPrivilege::Normal,
            isolation: HostIsolation::OsAppSandbox,
            pathStyleDescriptionEn: "Use Android absolute paths such as /sdcard/Download or an attached repository path.".to_string(),
            pathStyleDescriptionCn: "使用 Android 绝对路径，例如 /sdcard/Download，或使用已附加的仓库路径。".to_string(),
            examplePaths: vec![
                "/sdcard/Download".to_string(),
                "/sdcard/Documents".to_string(),
            ],
            usesEnvironmentParameter: true,
            environmentParameterDescriptionEn: "optional, execution environment. Values: \"android\" (Android file system) | \"linux\" (local terminal environment) | \"repo:<repositoryName>\" (attached local storage repository)".to_string(),
            environmentParameterDescriptionCn: "可选，执行环境。取值：\"android\"（Android 文件系统）| \"linux\"（本地终端环境）| \"repo:<仓库名>\"（附加本地储存仓库）".to_string(),
            capabilities: vec![
                "screen.capture".to_string(),
                "ocr.recognition".to_string(),
                "fs.read".to_string(),
                "fs.write".to_string(),
                "fs.search".to_string(),
                "fs.archive".to_string(),
                "os.open".to_string(),
                "os.share".to_string(),
                "audio.playback".to_string(),
                "music.playback".to_string(),
                "bluetooth.classic".to_string(),
                "bluetooth.ble".to_string(),
                "tts.synthesis".to_string(),
                "tts.playback".to_string(),
                "system.location".to_string(),
                "system.notifications.read".to_string(),
                "system.notifications.send".to_string(),
                "system.app_usage".to_string(),
                "system.app.install".to_string(),
                "system.app.uninstall".to_string(),
                "system.settings".to_string(),
                "runtime.process".to_string(),
                "runtime.storage".to_string(),
                "runtime.sqlite".to_string(),
            ],
            structuredCapabilities: hostCapabilities(&[
                "screen.capture",
                "ocr.recognition",
                "fs.read",
                "fs.write",
                "fs.search",
                "fs.archive",
                "os.open",
                "os.share",
                "audio.playback",
                "music.playback",
                "bluetooth.classic",
                "bluetooth.ble",
                "tts.synthesis",
                "tts.playback",
                "system.location",
                "system.notifications.read",
                "system.notifications.send",
                "system.app_usage",
                "system.app.install",
                "system.app.uninstall",
                "system.settings",
                "runtime.process",
                "runtime.storage",
                "runtime.sqlite",
            ]),
            onboardingRequirements: androidOnboardingRequirements(),
            workspaceRoots: Vec::new(),
        }
    }

    /// Builds the OpenHarmony host descriptor used by mobile runtime prompts.
    pub fn ohos() -> Self {
        Self {
            id: "ohos".to_string(),
            displayName: "OpenHarmony".to_string(),
            platform: HostPlatform::Ohos,
            privilege: HostPrivilege::Normal,
            isolation: HostIsolation::OsAppSandbox,
            pathStyleDescriptionEn:
                "Use absolute OpenHarmony application paths supplied by the host.".to_string(),
            pathStyleDescriptionCn: "使用鸿蒙 Host 提供的绝对应用路径。".to_string(),
            examplePaths: Vec::new(),
            usesEnvironmentParameter: false,
            environmentParameterDescriptionEn: String::new(),
            environmentParameterDescriptionCn: String::new(),
            capabilities: vec![
                "screen.capture".to_string(),
                "ocr.recognition".to_string(),
                "fs.read".to_string(),
                "fs.write".to_string(),
                "fs.search".to_string(),
                "fs.archive".to_string(),
                "http.request".to_string(),
                "web.visit".to_string(),
                "os.open".to_string(),
                "os.share".to_string(),
                "terminal.pty".to_string(),
                "audio.playback".to_string(),
                "music.playback".to_string(),
                "tts.synthesis".to_string(),
                "tts.playback".to_string(),
                "bluetooth.classic".to_string(),
                "bluetooth.ble".to_string(),
                "system.location".to_string(),
                "system.notifications.read".to_string(),
                "system.notifications.send".to_string(),
                "system.app_usage".to_string(),
                "system.app.install".to_string(),
                "system.app.uninstall".to_string(),
                "system.settings".to_string(),
                "runtime.process".to_string(),
                "runtime.storage".to_string(),
                "runtime.sqlite".to_string(),
            ],
            structuredCapabilities: hostCapabilities(&[
                "screen.capture",
                "ocr.recognition",
                "fs.read",
                "fs.write",
                "fs.search",
                "fs.archive",
                "http.request",
                "web.visit",
                "os.open",
                "os.share",
                "terminal.pty",
                "audio.playback",
                "music.playback",
                "tts.synthesis",
                "tts.playback",
                "bluetooth.classic",
                "bluetooth.ble",
                "system.location",
                "system.notifications.read",
                "system.notifications.send",
                "system.app_usage",
                "system.app.install",
                "system.app.uninstall",
                "system.settings",
                "runtime.process",
                "runtime.storage",
                "runtime.sqlite",
            ]),
            onboardingRequirements: ohosOnboardingRequirements(),
            workspaceRoots: Vec::new(),
        }
    }

    /// Builds the Windows host descriptor used by desktop runtime prompts.
    pub fn windows() -> Self {
        Self {
            id: "windows".to_string(),
            displayName: "Windows".to_string(),
            platform: HostPlatform::Windows,
            privilege: HostPrivilege::Normal,
            isolation: HostIsolation::None,
            pathStyleDescriptionEn:
                "Use absolute Windows paths such as C:/Users/Name/Documents or D:/Code/project."
                    .to_string(),
            pathStyleDescriptionCn:
                "使用 Windows 绝对路径，例如 C:/Users/Name/Documents 或 D:/Code/project。"
                    .to_string(),
            examplePaths: vec![
                "C:/Users/Name/Documents".to_string(),
                "D:/Code/project".to_string(),
            ],
            usesEnvironmentParameter: false,
            environmentParameterDescriptionEn: String::new(),
            environmentParameterDescriptionCn: String::new(),
            capabilities: vec![
                "screen.capture".to_string(),
                "ocr.recognition".to_string(),
                "fs.read".to_string(),
                "fs.write".to_string(),
                "fs.search".to_string(),
                "fs.archive".to_string(),
                "os.open".to_string(),
                "os.share".to_string(),
                "audio.playback".to_string(),
                "music.playback".to_string(),
                "bluetooth.classic".to_string(),
                "bluetooth.ble".to_string(),
                "tts.synthesis".to_string(),
                "tts.playback".to_string(),
                "system.location".to_string(),
                "system.notifications.read".to_string(),
                "system.notifications.send".to_string(),
                "system.app_usage".to_string(),
                "system.app.install".to_string(),
                "system.app.uninstall".to_string(),
                "system.settings".to_string(),
            ],
            structuredCapabilities: hostCapabilities(&[
                "screen.capture",
                "ocr.recognition",
                "fs.read",
                "fs.write",
                "fs.search",
                "fs.archive",
                "os.open",
                "os.share",
                "audio.playback",
                "music.playback",
                "bluetooth.classic",
                "bluetooth.ble",
                "tts.synthesis",
                "tts.playback",
                "system.location",
                "system.notifications.read",
                "system.notifications.send",
                "system.app_usage",
                "system.app.install",
                "system.app.uninstall",
                "system.settings",
            ]),
            onboardingRequirements: windowsOnboardingRequirements(),
            workspaceRoots: Vec::new(),
        }
    }

    /// Builds the Linux host descriptor used by desktop runtime prompts.
    pub fn linux() -> Self {
        let capabilityIds = linuxHostCapabilityIds();
        Self {
            id: "linux".to_string(),
            displayName: "Linux".to_string(),
            platform: HostPlatform::Linux,
            privilege: HostPrivilege::Normal,
            isolation: HostIsolation::None,
            pathStyleDescriptionEn:
                "Use absolute Linux paths such as /home/user/project or /tmp/work.".to_string(),
            pathStyleDescriptionCn: "使用 Linux 绝对路径，例如 /home/user/project 或 /tmp/work。"
                .to_string(),
            examplePaths: vec!["/home/user/project".to_string(), "/tmp/work".to_string()],
            usesEnvironmentParameter: false,
            environmentParameterDescriptionEn: String::new(),
            environmentParameterDescriptionCn: String::new(),
            capabilities: capabilityIdStrings(&capabilityIds),
            structuredCapabilities: hostCapabilities(&capabilityIds),
            onboardingRequirements: vec![HostOnboardingRequirement {
                id: "linux.root".to_string(),
                title: "root / service account".to_string(),
                description: "显示当前 Host 的系统账号权限；提权必须由系统或部署器完成。"
                    .to_string(),
                capabilityIds: vec!["host.privilege".to_string()],
                isRequired: true,
                status: HostRequirementStatus::Missing,
                action: HostRequirementAction::HostManaged,
            }],
            workspaceRoots: Vec::new(),
        }
    }

    /// Builds the browser host descriptor used by WebAssembly runtime prompts.
    pub fn web() -> Self {
        Self {
            id: "web".to_string(),
            displayName: "Web".to_string(),
            platform: HostPlatform::Web,
            privilege: HostPrivilege::Normal,
            isolation: HostIsolation::OsAppSandbox,
            pathStyleDescriptionEn: "Use paths exposed by the browser host bridge.".to_string(),
            pathStyleDescriptionCn: "使用浏览器 host bridge 暴露的路径。".to_string(),
            examplePaths: vec![
                "operit.db".to_string(),
                "preferences/models.json".to_string(),
                "workspace/project".to_string(),
            ],
            usesEnvironmentParameter: false,
            environmentParameterDescriptionEn: String::new(),
            environmentParameterDescriptionCn: String::new(),
            capabilities: vec![
                "screen.capture".to_string(),
                "ocr.recognition".to_string(),
                "fs.read".to_string(),
                "fs.write".to_string(),
                "fs.search".to_string(),
                "fs.archive".to_string(),
                "web.visit".to_string(),
                "runtime.process".to_string(),
                "runtime.storage".to_string(),
                "runtime.sqlite".to_string(),
                "audio.playback".to_string(),
                "music.playback".to_string(),
                "bluetooth.classic".to_string(),
                "bluetooth.ble".to_string(),
                "tts.playback".to_string(),
                "os.open".to_string(),
                "os.share".to_string(),
                "system.location".to_string(),
                "system.notifications.send".to_string(),
                "system.app_usage".to_string(),
                "system.app.install".to_string(),
                "system.app.uninstall".to_string(),
                "system.settings".to_string(),
            ],
            structuredCapabilities: hostCapabilities(&[
                "screen.capture",
                "ocr.recognition",
                "fs.read",
                "fs.write",
                "fs.search",
                "fs.archive",
                "web.visit",
                "runtime.process",
                "runtime.storage",
                "runtime.sqlite",
                "audio.playback",
                "music.playback",
                "bluetooth.classic",
                "bluetooth.ble",
                "tts.playback",
                "os.open",
                "os.share",
                "system.location",
                "system.notifications.send",
                "system.app_usage",
                "system.app.install",
                "system.app.uninstall",
                "system.settings",
            ]),
            onboardingRequirements: Vec::new(),
            workspaceRoots: Vec::new(),
        }
    }

    /// Builds the ESP32 device host descriptor used by Edge Core apps.
    pub fn esp32() -> Self {
        Self {
            id: "esp32".to_string(),
            displayName: "ESP32".to_string(),
            platform: HostPlatform::Esp32,
            privilege: HostPrivilege::Normal,
            isolation: HostIsolation::None,
            pathStyleDescriptionEn:
                "Use paths mounted by the ESP-IDF VFS, such as /data/config.json.".to_string(),
            pathStyleDescriptionCn: "使用 ESP-IDF VFS 挂载的路径，例如 /data/config.json。"
                .to_string(),
            examplePaths: vec!["/data".to_string(), "/data/config.json".to_string()],
            usesEnvironmentParameter: false,
            environmentParameterDescriptionEn: String::new(),
            environmentParameterDescriptionCn: String::new(),
            capabilities: vec!["device.gpio".to_string()],
            structuredCapabilities: hostCapabilities(&["device.gpio"]),
            onboardingRequirements: Vec::new(),
            workspaceRoots: Vec::new(),
        }
    }
}

impl Default for HostEnvironmentDescriptor {
    fn default() -> Self {
        Self::android()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostPlatform {
    Android,
    Ohos,
    Windows,
    Linux,
    Macos,
    Ios,
    Web,
    Esp32,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostPrivilege {
    Normal,
    AndroidShizuku,
    AndroidRoot,
    Administrator,
    Root,
    ServiceAccount,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostIsolation {
    None,
    OsAppSandbox,
    Container,
    VirtualMachine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityScope {
    FileSystem,
    System,
    Network,
    Runtime,
    Device,
    Media,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CapabilityOperation {
    Read,
    Write,
    Execute,
    Connect,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCapability {
    pub id: String,
    pub displayName: String,
    pub scope: CapabilityScope,
    pub operations: Vec<CapabilityOperation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostOnboardingRequirement {
    pub id: String,
    pub title: String,
    pub description: String,
    pub capabilityIds: Vec<String>,
    pub isRequired: bool,
    pub status: HostRequirementStatus,
    pub action: HostRequirementAction,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostRequirementStatus {
    Satisfied,
    Missing,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostRequirementAction {
    RuntimePermission,
    OpenSystemSettings,
    HostManaged,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceRootDescriptor {
    pub id: String,
    pub displayName: String,
    pub vfsRoot: String,
    pub physicalRoot: String,
}

fn defaultHostCapabilities() -> Vec<HostCapability> {
    vec![
        HostCapability {
            id: "fs.read".to_string(),
            displayName: "文件读取".to_string(),
            scope: CapabilityScope::FileSystem,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "fs.write".to_string(),
            displayName: "文件写入".to_string(),
            scope: CapabilityScope::FileSystem,
            operations: vec![CapabilityOperation::Write],
        },
        HostCapability {
            id: "fs.search".to_string(),
            displayName: "文件搜索".to_string(),
            scope: CapabilityScope::FileSystem,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "fs.archive".to_string(),
            displayName: "归档文件处理".to_string(),
            scope: CapabilityScope::FileSystem,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Write],
        },
        HostCapability {
            id: "http.request".to_string(),
            displayName: "HTTP 请求".to_string(),
            scope: CapabilityScope::Network,
            operations: vec![
                CapabilityOperation::Read,
                CapabilityOperation::Write,
                CapabilityOperation::Connect,
            ],
        },
        HostCapability {
            id: "web.visit".to_string(),
            displayName: "网页访问".to_string(),
            scope: CapabilityScope::Network,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Connect],
        },
        HostCapability {
            id: "os.open".to_string(),
            displayName: "打开文件".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "os.share".to_string(),
            displayName: "系统分享".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "terminal.pty".to_string(),
            displayName: "交互终端".to_string(),
            scope: CapabilityScope::Runtime,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Write],
        },
        HostCapability {
            id: "runtime.process".to_string(),
            displayName: "进程执行".to_string(),
            scope: CapabilityScope::Runtime,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "runtime.storage".to_string(),
            displayName: "运行时存储".to_string(),
            scope: CapabilityScope::Runtime,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Write],
        },
        HostCapability {
            id: "runtime.sqlite".to_string(),
            displayName: "SQLite 存储".to_string(),
            scope: CapabilityScope::Runtime,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Write],
        },
        HostCapability {
            id: "audio.playback".to_string(),
            displayName: "音频播放".to_string(),
            scope: CapabilityScope::Media,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "music.playback".to_string(),
            displayName: "音乐播放控制".to_string(),
            scope: CapabilityScope::Media,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Execute],
        },
        HostCapability {
            id: "tts.synthesis".to_string(),
            displayName: "语音合成".to_string(),
            scope: CapabilityScope::Media,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "tts.playback".to_string(),
            displayName: "语音播放".to_string(),
            scope: CapabilityScope::Media,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Execute],
        },
        HostCapability {
            id: "screen.capture".to_string(),
            displayName: "屏幕采集".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "ocr.recognition".to_string(),
            displayName: "图片文字识别".to_string(),
            scope: CapabilityScope::Media,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "system.location".to_string(),
            displayName: "定位".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "system.notifications.read".to_string(),
            displayName: "通知读取".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "system.notifications.send".to_string(),
            displayName: "发送系统通知".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "system.app_usage".to_string(),
            displayName: "应用使用统计".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Read],
        },
        HostCapability {
            id: "system.app.install".to_string(),
            displayName: "应用安装".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "system.app.uninstall".to_string(),
            displayName: "应用卸载".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Execute],
        },
        HostCapability {
            id: "system.settings".to_string(),
            displayName: "系统设置".to_string(),
            scope: CapabilityScope::System,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Write],
        },
        HostCapability {
            id: "bluetooth.classic".to_string(),
            displayName: "经典蓝牙".to_string(),
            scope: CapabilityScope::Device,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Connect],
        },
        HostCapability {
            id: "bluetooth.ble".to_string(),
            displayName: "低功耗蓝牙".to_string(),
            scope: CapabilityScope::Device,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Connect],
        },
        HostCapability {
            id: "device.gpio".to_string(),
            displayName: "GPIO 控制".to_string(),
            scope: CapabilityScope::Device,
            operations: vec![CapabilityOperation::Read, CapabilityOperation::Write],
        },
    ]
}

/// Builds the base Linux host capability id list.
#[allow(non_snake_case)]
fn linuxHostCapabilityIds() -> Vec<&'static str> {
    vec![
        "screen.capture",
        "ocr.recognition",
        "fs.read",
        "fs.write",
        "fs.search",
        "fs.archive",
        "os.open",
        "os.share",
        "audio.playback",
        "music.playback",
        "bluetooth.classic",
        "bluetooth.ble",
        "tts.synthesis",
        "tts.playback",
        "system.location",
        "system.notifications.read",
        "system.notifications.send",
        "system.app_usage",
        "system.app.install",
        "system.app.uninstall",
        "system.settings",
    ]
}

/// Converts capability ids into owned descriptor strings.
#[allow(non_snake_case)]
fn capabilityIdStrings(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

/// Builds structured capabilities for the provided capability id order.
#[allow(non_snake_case)]
fn hostCapabilities(ids: &[&str]) -> Vec<HostCapability> {
    let capabilities = defaultHostCapabilities();
    ids.iter()
        .map(|id| {
            capabilities
                .iter()
                .find(|capability| capability.id == *id)
                .unwrap_or_else(|| panic!("host capability is not defined: {id}"))
                .clone()
        })
        .collect()
}

/// Builds Windows onboarding requirements for elevation.
fn windowsOnboardingRequirements() -> Vec<HostOnboardingRequirement> {
    vec![HostOnboardingRequirement {
        id: "windows.admin".to_string(),
        title: "管理员权限".to_string(),
        description: "授予后将关闭当前应用，并以管理员身份重新启动；取消授权会保留当前应用。"
            .to_string(),
        capabilityIds: vec!["host.privilege".to_string()],
        isRequired: true,
        status: HostRequirementStatus::Missing,
        action: HostRequirementAction::HostManaged,
    }]
}

/// Builds Android onboarding requirements for runtime permissions.
fn androidOnboardingRequirements() -> Vec<HostOnboardingRequirement> {
    vec![
        HostOnboardingRequirement {
            id: "android.fileManagement".to_string(),
            title: "文件管理".to_string(),
            description: "Host 需要文件管理授权来读取和写入用户选择的 Android 共享存储目录。"
                .to_string(),
            capabilityIds: vec![
                "fs.read".to_string(),
                "fs.write".to_string(),
                "fs.search".to_string(),
                "fs.archive".to_string(),
            ],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
        HostOnboardingRequirement {
            id: "android.notifications".to_string(),
            title: "通知".to_string(),
            description: "Host 需要通知授权来显示前台服务、任务进度和工具执行结果。".to_string(),
            capabilityIds: vec!["system.notifications.send".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::RuntimePermission,
        },
        HostOnboardingRequirement {
            id: "android.appList".to_string(),
            title: "应用列表".to_string(),
            description: "Host 需要包可见性声明来列出、启动和停止 Android 应用。".to_string(),
            capabilityIds: vec!["system.app.list".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::None,
        },
        HostOnboardingRequirement {
            id: "android.usageStats".to_string(),
            title: "应用使用统计".to_string(),
            description: "Host 需要使用情况访问权限来读取应用前台使用时长。".to_string(),
            capabilityIds: vec!["system.app_usage".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
        HostOnboardingRequirement {
            id: "android.writeSettings".to_string(),
            title: "系统设置修改".to_string(),
            description: "Host 需要修改系统设置权限来写入允许的 Android 系统设置项。".to_string(),
            capabilityIds: vec!["system.settings".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
        HostOnboardingRequirement {
            id: "android.location".to_string(),
            title: "附近设备定位".to_string(),
            description: "Host 需要系统定位授权来完成部分附近设备发现能力。".to_string(),
            capabilityIds: vec!["system.location".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::RuntimePermission,
        },
        HostOnboardingRequirement {
            id: "android.bluetooth".to_string(),
            title: "蓝牙连接".to_string(),
            description: "Host 需要蓝牙扫描与连接授权来发现和连接设备。".to_string(),
            capabilityIds: vec!["bluetooth.classic".to_string(), "bluetooth.ble".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::RuntimePermission,
        },
        HostOnboardingRequirement {
            id: "android.overlay".to_string(),
            title: "悬浮入口".to_string(),
            description: "Host 需要系统悬浮窗授权来在其他应用中显示入口。".to_string(),
            capabilityIds: vec!["android.overlay".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
        HostOnboardingRequirement {
            id: "android.batteryOptimization".to_string(),
            title: "持续任务".to_string(),
            description: "用于后台同步、协作和长任务。「已授权」表示已忽略 Android 电池优化。若后台仍被系统冻结，可打开设置，将应用电池用量设为「无限制」。".to_string(),
            capabilityIds: vec!["runtime.background".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
        HostOnboardingRequirement {
            id: "android.defaultAssistant".to_string(),
            title: "默认数字助理".to_string(),
            description: "用手机的助理手势或按键打开 Operit 当前对话。启用语音助理插件后，可直接进入全屏语音界面。".to_string(),
            capabilityIds: vec![],
            isRequired: false,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::HostManaged,
        },
        HostOnboardingRequirement {
            id: "android.accessibility".to_string(),
            title: "UI 自动化".to_string(),
            description: "可选。Android 11 及以上可使用已授权的 Shizuku 或 Root UI server，无需启用无障碍服务。使用无障碍方式时，点击授予安装配套包并在系统设置中启用。"
                .to_string(),
            capabilityIds: vec![],
            isRequired: false,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::HostManaged,
        },
        HostOnboardingRequirement {
            id: "android.shizuku".to_string(),
            title: "Shizuku".to_string(),
            description: "可选。管理内置系统服务，可通过 Root 或无线调试激活；也可选择外部 Shizuku 或 Sui。"
                .to_string(),
            capabilityIds: vec!["host.privilege".to_string()],
            isRequired: false,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
        HostOnboardingRequirement {
            id: "android.root".to_string(),
            title: "Root".to_string(),
            description: "可选。支持自定义 su 可执行文件路径，授权后 Operit 可以使用需要 Root 的 Android 系统能力。".to_string(),
            capabilityIds: vec!["host.privilege".to_string()],
            isRequired: false,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::OpenSystemSettings,
        },
    ]
}

/// Builds OpenHarmony runtime permission requirements for host onboarding.
#[allow(non_snake_case)]
fn ohosOnboardingRequirements() -> Vec<HostOnboardingRequirement> {
    vec![
        HostOnboardingRequirement {
            id: "ohos.location".to_string(),
            title: "定位授权".to_string(),
            description: "Host 需要系统定位授权来读取设备位置，并支持依赖位置权限的附近设备发现。"
                .to_string(),
            capabilityIds: vec!["system.location".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::RuntimePermission,
        },
        HostOnboardingRequirement {
            id: "ohos.bluetooth".to_string(),
            title: "蓝牙授权".to_string(),
            description: "Host 需要蓝牙使用与发现授权来扫描、连接和读写经典蓝牙或 BLE 设备。"
                .to_string(),
            capabilityIds: vec!["bluetooth.classic".to_string(), "bluetooth.ble".to_string()],
            isRequired: true,
            status: HostRequirementStatus::Missing,
            action: HostRequirementAction::RuntimePermission,
        },
    ]
}

/// Classifies failures crossing a Host capability boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostErrorKind {
    General,
    NotFound,
    Timeout,
    PermissionDenied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostError {
    pub kind: HostErrorKind,
    pub message: String,
}

impl HostError {
    /// Creates a host boundary error from a displayable message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            kind: HostErrorKind::General,
            message: message.into(),
        }
    }

    /// Creates a Host boundary timeout error.
    pub fn timeout(message: impl Into<String>) -> Self {
        Self {
            kind: HostErrorKind::Timeout,
            message: message.into(),
        }
    }
}

impl Display for HostError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for HostError {}

impl From<std::io::Error> for HostError {
    /// Preserves missing and inaccessible resources across the Host boundary.
    fn from(value: std::io::Error) -> Self {
        Self {
            kind: match value.kind() {
                std::io::ErrorKind::NotFound => HostErrorKind::NotFound,
                std::io::ErrorKind::PermissionDenied => HostErrorKind::PermissionDenied,
                _ => HostErrorKind::General,
            },
            message: value.to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub isDirectory: bool,
    pub size: i64,
    pub permissions: String,
    pub lastModified: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileExistence {
    pub exists: bool,
    pub isDirectory: bool,
    pub size: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileInfo {
    pub path: String,
    pub exists: bool,
    pub fileType: String,
    pub size: i64,
    pub permissions: String,
    pub owner: String,
    pub group: String,
    pub lastModified: String,
    pub rawStatOutput: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindFilesRequest {
    pub path: String,
    pub pattern: String,
    pub maxDepth: i32,
    pub usePathPattern: bool,
    pub caseInsensitive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrepCodeRequest {
    /// Absolute Unix milliseconds shared by directory traversal and every file read.
    pub deadlineMs: i64,
    pub path: String,
    pub pattern: String,
    pub filePattern: String,
    pub caseInsensitive: bool,
    pub contextLines: usize,
    pub maxResults: usize,
}

impl GrepCodeRequest {
    pub const TIMEOUT_MS: u64 = 30_000;
    pub const TIMEOUT_MESSAGE: &'static str = "grep_code timed out after 30 seconds. Narrow the search path or file pattern.";

    /// Stops the scan before another unit of work can start.
    pub fn checkDeadline(&self) -> HostResult<()> {
        if TimeUtils::currentTimeMillis() >= self.deadlineMs {
            return Err(HostError::timeout(Self::TIMEOUT_MESSAGE));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrepLineMatch {
    pub lineNumber: usize,
    pub lineContent: String,
    pub matchContext: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrepFileMatch {
    pub filePath: String,
    pub lineMatches: Vec<GrepLineMatch>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrepCodeResult {
    pub matches: Vec<GrepFileMatch>,
    pub totalMatches: usize,
    pub filesSearched: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebVisitRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub userAgent: String,
    pub includeImageLinks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebVisitLinkData {
    pub url: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebVisitResult {
    pub url: String,
    pub title: String,
    pub content: String,
    pub metadata: Vec<(String, String)>,
    pub links: Vec<WebVisitLinkData>,
    pub imageLinks: Vec<String>,
}

/// Completes a host operation without holding the calling executor.
pub type HostOperationFuture<'a, T> = Pin<Box<dyn Future<Output = HostResult<T>> + Send + 'a>>;

pub trait WebVisitHost: Send + Sync {
    fn visitWeb(&self, request: WebVisitRequest) -> HostOperationFuture<'_, WebVisitResult>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserAutomationRequest {
    pub requestId: String,
    pub toolName: String,
    pub parametersJson: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserAutomationResponse {
    pub output: String,
}

pub trait BrowserAutomationHost: Send + Sync {
    fn executeBrowserTool(
        &self,
        request: BrowserAutomationRequest,
    ) -> HostOperationFuture<'_, BrowserAutomationResponse>;
}

/// Constructs a browser host with the file-system capability selected by its runtime.
pub type BrowserAutomationHostFactory =
    Arc<dyn Fn(Arc<dyn FileSystemHost>) -> Arc<dyn BrowserAutomationHost> + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSessionInfo {
    pub sessionId: String,
    pub currentUrl: String,
    pub title: String,
    pub userAgent: Option<String>,
    pub active: bool,
    pub canGoBack: bool,
    pub canGoForward: bool,
    pub isLoading: bool,
    pub progress: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSessionCommand {
    pub action: String,
    pub sessionId: Option<String>,
    pub url: Option<String>,
    pub script: Option<String>,
    pub payloadJson: String,
    pub userAgent: Option<String>,
    pub headers: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSessionCommandResult {
    pub success: bool,
    pub session: Option<BrowserSessionInfo>,
    pub sessions: Vec<BrowserSessionInfo>,
    pub resultJson: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSessionSnapshot {
    pub session: BrowserSessionInfo,
    pub resultJson: String,
}

/// Browser session hosts answer from the owner application UI, so every call can
/// wait for a remote round trip; implementations must not block the caller.
#[async_trait(?Send)]
pub trait BrowserSessionHost: Send + Sync {
    /// Lists interactive browser sessions owned by the host.
    async fn listBrowserSessions(&self) -> HostResult<Vec<BrowserSessionInfo>>;

    /// Creates an interactive browser session on the host.
    async fn createBrowserSession(
        &self,
        initialUrl: &str,
        userAgent: Option<&str>,
        headers: BTreeMap<String, String>,
    ) -> HostResult<BrowserSessionInfo>;

    /// Updates host-owned browser session request metadata.
    async fn updateBrowserSession(
        &self,
        sessionId: &str,
        userAgent: Option<&str>,
        headers: BTreeMap<String, String>,
    ) -> HostResult<BrowserSessionInfo>;

    /// Submits a semantic browser command to the host session.
    async fn submitBrowserCommand(
        &self,
        command: BrowserSessionCommand,
    ) -> HostResult<BrowserSessionCommandResult>;

    /// Reads the latest host-owned browser session snapshot.
    async fn getBrowserSessionSnapshot(&self, sessionId: &str) -> HostResult<BrowserSessionSnapshot>;

    /// Closes a host-owned browser session.
    async fn closeBrowserSession(&self, sessionId: &str) -> HostResult<BrowserSessionCommandResult>;
}

/// Selects the single source used by a Compose DSL file-picker request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ComposeDslFilePickerMode {
    Document,
    Photo,
    Image,
    Video,
    Media,
    Directory,
}

/// Compose DSL options that describe one file-picker request.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComposeDslFilePickerOptions {
    pub picker: Option<ComposeDslFilePickerMode>,
    pub allowMultiple: Option<bool>,
    /// Restricts selectable documents by MIME type.
    pub mimeTypes: Option<Vec<String>>,
    /// Returns selected file contents within this positive byte limit.
    pub maxContentBytes: Option<u64>,
}

/// A fully validated file-picker request issued by a Compose DSL screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComposeDslFilePickerRequest {
    pub routeInstanceId: String,
    pub executionContextKey: String,
    pub picker: ComposeDslFilePickerMode,
    pub allowMultiple: bool,
    /// MIME filters passed unchanged to the platform selector.
    pub mimeTypes: Vec<String>,
    /// Preserves the content limit across the serialized Flutter owner request.
    pub maxContentBytes: Option<u64>,
}

impl ComposeDslFilePickerRequest {
    /// Decodes the explicit external JSON file-picker protocol.
    pub fn parse(payloadJson: &str) -> HostResult<Self> {
        let payload = serde_json::from_str(payloadJson).map_err(|error| {
            HostError::new(format!(
                "Compose DSL file picker request decode failed: {error}"
            ))
        })?;
        Self::fromValue(payload)
    }

    /// Validates a structured request from the JavaScript host bridge.
    pub fn fromValue(payload: Value) -> HostResult<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct RawRequest {
            #[serde(default)]
            routeInstanceId: String,
            executionContextKey: String,
            #[serde(default)]
            options: ComposeDslFilePickerOptions,
        }

        let raw: RawRequest = serde_json::from_value(payload).map_err(|error| {
            HostError::new(format!(
                "Compose DSL file picker request decode failed: {error}"
            ))
        })?;
        let executionContextKey = raw.executionContextKey.trim();
        if executionContextKey.is_empty() {
            return Err(HostError::new(
                "Compose DSL file picker executionContextKey is required",
            ));
        }

        let options = raw.options;
        let picker = options.picker.unwrap_or(ComposeDslFilePickerMode::Document);
        if let Some(limit) = options.maxContentBytes {
            if limit == 0 {
                return Err(HostError::new("maxContentBytes must be a positive integer"));
            }
            if picker == ComposeDslFilePickerMode::Directory {
                return Err(HostError::new(
                    "Directory selections do not have file contents",
                ));
            }
        }

        Ok(Self {
            routeInstanceId: raw.routeInstanceId.trim().to_string(),
            executionContextKey: executionContextKey.to_string(),
            allowMultiple: options.allowMultiple.unwrap_or(false),
            mimeTypes: options.mimeTypes.unwrap_or_default(),
            maxContentBytes: options.maxContentBytes,
            picker,
        })
    }
}

/// A text or binary export saved to a destination selected by the host user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComposeDslFileSaveOptions {
    pub suggestedName: String,
    /// Exactly one content representation must be present, including for empty files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contentBase64: Option<String>,
    pub mimeType: String,
    pub extensions: Vec<String>,
}

/// A file-save request scoped to the originating Compose execution context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ComposeDslFileSaveRequest {
    pub routeInstanceId: String,
    pub executionContextKey: String,
    pub options: ComposeDslFileSaveOptions,
}

impl ComposeDslFileSaveRequest {
    /// Validates the structured export without accepting a caller-supplied output path.
    pub fn fromValue(payload: Value) -> HostResult<Self> {
        let request: Self = serde_json::from_value(payload)
            .map_err(|error| HostError::new(format!("Compose DSL file save request decode failed: {error}")))?;
        if request.executionContextKey.trim().is_empty() {
            return Err(HostError::new("Compose DSL file save executionContextKey is required"));
        }
        if request.options.content.is_some() == request.options.contentBase64.is_some() {
            return Err(HostError::new("Compose DSL file save requires exactly one of content or contentBase64"));
        }
        let name = &request.options.suggestedName;
        if name.trim().is_empty() || name.chars().any(|value| matches!(value, '/' | '\\' | '\0')) {
            return Err(HostError::new("Compose DSL file save requires a file name without a path"));
        }
        if request.options.mimeType.trim().is_empty() {
            return Err(HostError::new("Compose DSL file save mimeType is required"));
        }
        if request.options.extensions.iter().any(|extension| extension.is_empty() || !extension.chars().all(|value| value.is_ascii_alphanumeric())) {
            return Err(HostError::new("Compose DSL file save extensions must be nonempty alphanumeric tokens"));
        }
        Ok(request)
    }
}

pub trait ComposeDslWebViewHost: Send + Sync {
    /// Executes one imperative WebView controller command for a Compose DSL screen.
    fn handleControllerCommand(&self, payload: Value) -> HostOperationFuture<'_, Value>;

    /// Opens one validated Compose DSL file picker through the platform owner.
    fn openFilePicker(&self, request: ComposeDslFilePickerRequest) -> HostOperationFuture<'_, Value>;

    /// Saves an export using a destination selected by the platform owner.
    fn saveFile(&self, request: ComposeDslFileSaveRequest) -> HostOperationFuture<'_, Value>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpFilePart {
    pub fieldName: String,
    pub fileName: String,
    pub contentType: String,
    pub content: Vec<u8>,
}

/// The TLS client a request asks the Host to present in place of its own: the parts of
/// a TLS ClientHello a TLS library lets its caller choose, as the client being imitated
/// sends them. A Host that cannot present profiles refuses the request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpTlsProfile {
    /// TLS cipher suites by IANA id, in the order they are offered.
    pub cipherSuites: Vec<u16>,
    /// Key exchange groups by IANA id, in the order they are offered.
    pub groups: Vec<u16>,
    /// Signature algorithms offered for the peer's certificate, in order.
    pub signatureAlgorithms: Vec<u16>,
    /// ALPN protocol ids, in order; HTTP/1.1 only (`b"http/1.1"`).
    pub alpn: Vec<Vec<u8>>,
    /// Ask for a stapled OCSP response (the `status_request` extension).
    pub ocspStapling: bool,
    /// Ask for signed certificate timestamps (the `sct` extension).
    pub signedCertificateTimestamps: bool,
    /// Send GREASE values the way BoringSSL's `SSL_CTX_set_grease_enabled` does.
    pub grease: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequestData {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub formFields: Vec<(String, String)>,
    pub fileParts: Vec<HttpFilePart>,
    pub connectTimeoutSeconds: u64,
    pub readTimeoutSeconds: u64,
    pub followRedirects: bool,
    pub ignoreSsl: bool,
    pub proxyHost: String,
    pub proxyPort: u16,
    /// The TLS client to present instead of the Host's own, for a package that declares
    /// the capability; `None` keeps the Host's own TLS stack.
    pub tlsProfile: Option<HttpTlsProfile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponseData {
    pub finalUrl: String,
    pub statusCode: i32,
    pub statusMessage: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Describes one HTTP response streamed into a destination file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpFileDownloadResult {
    pub finalUrl: String,
    pub targetPath: String,
    pub downloadedBytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpDownloadFileRequest {
    pub fileId: String,
    pub url: String,
    pub targetPath: String,
    pub headers: Vec<(String, String)>,
    pub expectedBytes: u64,
}

/// Returns the durable partial-file path reserved for one HTTP download target.
pub fn httpDownloadPartialTargetPath(targetPath: &str) -> String {
    format!("{targetPath}.operit-download.partial")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpDownloadRequest {
    pub downloadId: String,
    pub files: Vec<HttpDownloadFileRequest>,
    pub maxConcurrency: usize,
    pub connectTimeoutSeconds: u64,
    pub readTimeoutSeconds: u64,
    pub followRedirects: bool,
    pub ignoreSsl: bool,
    pub proxyHost: String,
    pub proxyPort: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HttpDownloadProgressState {
    Started,
    Downloading,
    Completed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpDownloadProgress {
    pub downloadId: String,
    pub fileId: String,
    pub state: HttpDownloadProgressState,
    pub fileDownloadedBytes: u64,
    pub fileTotalBytes: u64,
    pub downloadedBytes: u64,
    pub totalBytes: u64,
    pub completedFiles: usize,
    pub totalFiles: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpDownloadFileResult {
    pub fileId: String,
    pub finalUrl: String,
    pub targetPath: String,
    pub downloadedBytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpDownloadResult {
    pub downloadId: String,
    pub files: Vec<HttpDownloadFileResult>,
    pub downloadedBytes: u64,
}

#[derive(Clone, Default)]
pub struct HttpDownloadControl {
    cancelled: Arc<AtomicBool>,
    listeners: Arc<std::sync::Mutex<HttpDownloadCancellationListeners>>,
}

#[derive(Default)]
struct HttpDownloadCancellationListeners {
    nextId: u64,
    callbacks: BTreeMap<u64, Arc<dyn Fn() + Send + Sync>>,
}

impl std::fmt::Debug for HttpDownloadControl {
    /// Reports cancellation without exposing registered callbacks.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HttpDownloadControl")
            .field("cancelled", &self.isCancelled())
            .finish()
    }
}

/// Detaches a download cancellation listener when its operation ends.
pub struct HttpDownloadCancellationSubscription {
    control: HttpDownloadControl,
    id: u64,
}

impl Drop for HttpDownloadCancellationSubscription {
    /// Removes the callback without cancelling other users of this token.
    fn drop(&mut self) {
        self.control
            .listeners
            .lock()
            .expect("download listeners poisoned")
            .callbacks
            .remove(&self.id);
    }
}

impl HttpDownloadControl {
    /// Creates an active download control token.
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests cancellation for every file in the associated download operation.
    pub fn cancel(&self) {
        if self.cancelled.swap(true, Ordering::SeqCst) {
            return;
        }
        let callbacks = std::mem::take(
            &mut self
                .listeners
                .lock()
                .expect("download listeners poisoned")
                .callbacks,
        );
        for callback in callbacks.into_values() {
            callback();
        }
    }

    /// Subscribes atomically with cancellation, including already cancelled tokens.
    pub fn onCancel(
        &self,
        callback: Arc<dyn Fn() + Send + Sync>,
    ) -> HttpDownloadCancellationSubscription {
        let mut listeners = self.listeners.lock().expect("download listeners poisoned");
        let id = listeners.nextId;
        listeners.nextId += 1;
        if self.isCancelled() {
            drop(listeners);
            callback();
        } else {
            listeners.callbacks.insert(id, callback);
        }
        HttpDownloadCancellationSubscription {
            control: self.clone(),
            id,
        }
    }

    /// Returns whether cancellation has been requested.
    pub fn isCancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

pub type HttpDownloadProgressCallback = Arc<dyn Fn(HttpDownloadProgress) + Send + Sync + 'static>;

/// HTTP response metadata delivered before the first streamed body chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponseHead {
    pub finalUrl: String,
    pub statusCode: i32,
    pub statusMessage: String,
    pub headers: Vec<(String, String)>,
}

pub type HttpStreamResponseCallback = Arc<dyn Fn(HttpResponseHead) + Send + Sync + 'static>;

pub type HttpStreamOpenedCallback = Arc<dyn Fn() + Send + Sync + 'static>;

pub type HttpStreamChunkCallback = Arc<dyn Fn(Vec<u8>) + Send + Sync + 'static>;

pub type HttpStreamClosedCallback = Arc<dyn Fn(Result<(), String>) + Send + Sync + 'static>;

/// Describes one binary WebSocket connection opened by a host implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebSocketRequestData {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub connectTimeoutSeconds: u64,
    pub ignoreSsl: bool,
}

/// Receives the successful WebSocket opening notification.
pub type WebSocketOpenedCallback = Arc<dyn Fn() + Send + Sync + 'static>;

/// Receives one ordered binary WebSocket message.
pub type WebSocketMessageCallback = Arc<dyn Fn(Vec<u8>) + Send + Sync + 'static>;

/// Receives the terminal WebSocket result.
pub type WebSocketClosedCallback = Arc<dyn Fn(Result<(), String>) + Send + Sync + 'static>;

/// Provides host-owned binary WebSocket connections to transport carriers.
pub trait WebSocketHost: Send + Sync {
    /// Opens one binary WebSocket and forwards its lifecycle through callbacks.
    #[allow(non_snake_case)]
    fn openWebSocket(
        &self,
        streamId: String,
        request: WebSocketRequestData,
        onOpened: WebSocketOpenedCallback,
        onMessage: WebSocketMessageCallback,
        onClosed: WebSocketClosedCallback,
    ) -> HostResult<()>;

    /// Sends one binary message through an opened WebSocket.
    #[allow(non_snake_case)]
    fn sendWebSocketMessage(&self, streamId: &str, message: Vec<u8>) -> HostResult<()>;

    /// Enqueues a binary frame in order. Hosts with bounded queues await capacity.
    #[allow(non_snake_case)]
    fn sendWebSocketMessageAsync<'a>(
        &'a self, streamId: &'a str, message: Vec<u8>,
    ) -> HostOperationFuture<'a, ()> {
        Box::pin(async move { self.sendWebSocketMessage(streamId, message) })
    }

    /// Sends one UTF-8 text frame through an opened WebSocket.
    #[allow(non_snake_case)]
    fn sendWebSocketText(&self, streamId: &str, text: String) -> HostResult<()>;

    /// Closes one previously opened WebSocket.
    #[allow(non_snake_case)]
    fn closeWebSocket(&self, streamId: &str) -> HostResult<()>;
}

/// Declares how the host delivers remote images to its presentation surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpImageDelivery {
    Bytes,
    DisplayUrl,
}

mod HttpResponse;

#[async_trait]
pub trait HttpHost: HttpStreamHost + Send + Sync {
    /// Selects image delivery before any request is started.
    fn imageDelivery(&self) -> HttpImageDelivery;

    /// Collects one asynchronous response while retaining HTTP error statuses and cancellation.
    async fn executeHttpRequest(&self, request: HttpRequestData) -> HostResult<HttpResponseData> {
        HttpResponse::request(self, request).await
    }

    /// Streams one successful HTTP response to a file without a declared byte count.
    /// Implementations must not publish an incomplete response as the destination file.
    #[allow(non_snake_case)]
    fn downloadToFile(
        &self,
        _request: HttpRequestData,
        _target: &dyn FileTarget,
    ) -> HostResult<HttpFileDownloadResult> {
        Err(HostError::new(
            "HTTP download to file is not supported by this host",
        ))
    }

    /// Downloads into bound VFS targets, keeping platform locations inside the host boundary.
    fn downloadFilesTo(&self, mut request: HttpDownloadRequest, targets: &[&dyn FileTarget], control: HttpDownloadControl, onProgress: HttpDownloadProgressCallback) -> HostResult<HttpDownloadResult> {
        if request.files.len() != targets.len() {
            return Err(HostError::new("Each download requires its matching VFS target"));
        }
        let mut paths = BTreeMap::new();
        for (file, target) in request.files.iter_mut().zip(targets) {
            if file.targetPath != target.vfsPath() {
                return Err(HostError::new("Download target does not match its VFS capability"));
            }
            paths.insert(file.fileId.clone(), file.targetPath.clone());
            file.targetPath = target.nativePath()?;
        }
        let mut result = self.downloadFiles(request, control, onProgress)?;
        for file in &mut result.files {
            file.targetPath = paths.get(&file.fileId).ok_or_else(|| HostError::new("Host returned an unknown download file"))?.clone();
        }
        Ok(result)
    }
    /// Downloads files with bounded worker concurrency and progress reporting.
    fn downloadFiles(
        &self,
        request: HttpDownloadRequest,
        control: HttpDownloadControl,
        onProgress: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult>;
}

/// Opens a host-owned HTTP byte stream and forwards its lifecycle through callbacks.
pub trait HttpStreamHost: Send + Sync {
    /// Opens one HTTP response body as an ordered byte stream.
    #[allow(non_snake_case)]
    fn openHttpByteStream(
        &self,
        streamId: String,
        request: HttpRequestData,
        onOpened: HttpStreamOpenedCallback,
        onChunk: HttpStreamChunkCallback,
        onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()>;

    /// Opens an HTTP response stream, including non-success statuses. Metadata must
    /// precede ordered body chunks; close must cancel header and body reads alike.
    /// This must not buffer the response or silently fall back to a blocking request.
    #[allow(non_snake_case)]
    fn openHttpResponseStream(
        &self,
        _streamId: String,
        _request: HttpRequestData,
        _onResponse: HttpStreamResponseCallback,
        _onChunk: HttpStreamChunkCallback,
        _onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        Err(HostError::new(
            "HTTP response streaming is not supported by this host",
        ))
    }

    /// Closes one previously opened HTTP byte stream.
    #[allow(non_snake_case)]
    fn closeHttpByteStream(&self, streamId: &str) -> HostResult<()>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManagedRuntimeProgram {
    Node,
    Python,
    Uv,
    Pnpm,
    /// Selects a caller-specified executable through the host's command resolver.
    Command(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeProcessRequest {
    pub program: ManagedRuntimeProgram,
    pub executablePath: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeCommandOutput {
    pub exitCode: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

pub trait ManagedRuntimeProcess: Send {
    /// Writes one protocol line to the managed runtime process.
    fn writeLine(&self, line: &str) -> HostResult<()>;
    /// Writes multiple protocol lines to the managed runtime process in one call.
    fn writeLines(&self, lines: &[String]) -> HostResult<()>;
    /// Reads one protocol line from the managed runtime process.
    fn readStdoutLine(&self, timeoutMs: u64) -> HostResult<Option<String>>;
    /// Drains stderr text collected from the managed runtime process.
    fn drainStderr(&self) -> HostResult<String>;
    /// Returns whether the managed runtime process is still running.
    fn isRunning(&self) -> HostResult<bool>;
    /// Terminates the managed runtime process.
    fn kill(&self) -> HostResult<()>;
}

pub trait ManagedRuntimeHost: Send + Sync {
    /// Opens a VFS capability, translating its location only at the host boundary.
    fn openFilePath(&self, file: &dyn FileSource, action: RuntimePathAction) -> HostResult<()> {
        self.openPath(&file.nativePath()?, action)
    }
    /// Runs a command in a directory owned by the supplied VFS capability.
    fn runRuntimeCommandAt(&self, mut request: RuntimeProcessRequest, directory: &dyn FileSource) -> HostResult<RuntimeCommandOutput> {
        request.cwd = Some(directory.nativePath()?);
        self.runRuntimeCommand(request)
    }
    /// Starts a process in a directory owned by the supplied VFS capability.
    fn startRuntimeProcessAt(&self, mut request: RuntimeProcessRequest, directory: &dyn FileSource) -> HostResult<Box<dyn ManagedRuntimeProcess>> {
        request.cwd = Some(directory.nativePath()?);
        self.startRuntimeProcess(request)
    }
    /// Starts a process using bound directory and executable capabilities.
    fn startRuntimeProcessWithFiles(&self, mut request: RuntimeProcessRequest, directory: Option<&dyn FileSource>, executable: Option<&dyn FileSource>) -> HostResult<Box<dyn ManagedRuntimeProcess>> {
        request.cwd = directory.map(FileSource::nativePath).transpose()?;
        if let Some(executable) = executable { request.executablePath = Some(executable.nativePath()?); }
        self.startRuntimeProcess(request)
    }    /// Opens a resolved native path using an explicit desktop integration action.
    fn openPath(&self, path: &str, action: RuntimePathAction) -> HostResult<()> {
        let _ = (path, action);
        Err(HostError::new("This host does not expose external path launch actions"))
    }
    fn runtimeWorkspaceDir(&self) -> HostResult<String>;
    fn resolveRuntimeExecutable(
        &self,
        program: ManagedRuntimeProgram,
        executablePath: Option<&str>,
    ) -> HostResult<String>;
    fn startRuntimeProcess(
        &self,
        request: RuntimeProcessRequest,
    ) -> HostResult<Box<dyn ManagedRuntimeProcess>>;
    fn runRuntimeCommand(&self, request: RuntimeProcessRequest)
        -> HostResult<RuntimeCommandOutput>;
}

/// Platform-neutral intent for an external native path action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimePathAction {
    Reveal,
    Terminal,
    /// Passes arguments followed by the resolved path to the named executable.
    Application { program: String, args: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSessionInfo {
    pub sessionId: String,
    pub sessionName: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub isNewSession: bool,
}

/// File operations scoped to one selected peer directory. Only relative names cross the host boundary.
pub trait TerminalDirectory: Send + Sync {
    /// Lists live children on the owning node.
    fn list(&self, path: &str) -> HostOperationFuture<'static, Vec<FileEntry>>;
    /// Reads one file from the owning node.
    fn read(&self, path: &str) -> HostOperationFuture<'static, Vec<u8>>;
}

/// Keeps a guest mount alive until its owning session closes.
pub struct TerminalDirectoryMount {
    pub path: String,
    pub lease: Box<dyn Send + Sync>,
}

/// Opens either an interactive shell or one command process, with its directory set before execution.
#[derive(Clone)]
pub struct TerminalSessionRequest {
    /// Native permission decision, never supplied by model arguments.
    pub fullAccess: bool,
    pub sessionName: String,
    pub terminal: String,
    pub terminalType: String,
    pub workingDir: Option<String>,
    /// Host filesystem locators; resource-backed directories are resolved by the selected host.
    pub workspaceDirectories: Vec<String>,
    pub remoteDirectory: Option<Arc<dyn TerminalDirectory>>,
    /// None opens an interactive shell; Some starts a fresh command whose process exit is final.
    pub command: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalCommandOutput {
    pub command: String,
    pub output: String,
    pub exitCode: i32,
    pub sessionId: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub timedOut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HiddenTerminalCommandOutput {
    pub command: String,
    pub output: String,
    pub exitCode: i32,
    pub executorKey: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub timedOut: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalInputOutput {
    pub sessionId: String,
    pub acceptedChars: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalCloseOutput {
    pub sessionId: String,
    pub success: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalScreenOutput {
    pub sessionId: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub rows: usize,
    pub cols: usize,
    pub content: String,
    pub commandRunning: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalSessionListEntry {
    pub sessionId: String,
    pub sessionName: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub sessionKind: String,
    pub workingDir: String,
    pub commandRunning: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalTypeInfo {
    pub terminal: String,
    pub terminalType: String,
    pub available: bool,
    pub description: String,
    /// Stable localization identity, independent of the fallback description text.
    pub nameKey: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TerminalInfo {
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub types: Vec<TerminalTypeInfo>,
}

/// Receives output frames, including one final decoder-flush frame.
pub type TerminalOutputCallback = Box<dyn FnMut(&[u8], bool) -> HostResult<()> + Send>;
/// Receives the original command receipt after its host execution finishes.
pub type TerminalCompletionCallback = Box<dyn FnOnce(HostResult<TerminalCommandOutput>) + Send>;

/// Whether a host-created session belongs to one managed session name, including
/// the numbered generations used when a previous command is still running.
pub fn terminalSessionNameMatches(actual: &str, expected: &str) -> bool {
    if expected.is_empty() || expected.trim() != expected { return false; }
    if actual == expected { return true; }
    actual.strip_prefix(expected).and_then(|suffix| suffix.strip_prefix("_generation_"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// Builds the canonical key used by native terminal session registries.
#[allow(non_snake_case)]
pub fn terminalSessionKey(terminalType: &str, name: &str) -> String {
    format!("{terminalType}:{name}")
}

pub trait TerminalHost: Send + Sync {
    /// Starts a fresh PTY process without typing a script into an existing interactive shell.
    fn openTerminalSession(&self, _request: &TerminalSessionRequest) -> HostResult<TerminalSessionInfo> {
        Err(HostError::new("This terminal host does not implement process-owned sessions"))
    }
    /// Attaches a peer directory in the selected interpreter's namespace before launch.
    fn mountRemoteDirectory(&self, terminal: &str, _directory: Arc<dyn TerminalDirectory>) -> HostResult<TerminalDirectoryMount> {
        Err(HostError::new(format!("Terminal {terminal} does not support remote workspace mounts")))
    }
    /// Lists archives executable by this host; an empty catalog means installation is unsupported.
    fn terminalDistributions(&self) -> HostResult<Vec<TerminalDistribution>> {
        Ok(Vec::new())
    }
    /// Describes installed host-owned instances, independently of saved launch profiles.
    fn terminalDistributionStorage(&self) -> HostResult<Option<TerminalDistributionStorage>> {
        Ok(None)
    }
    /// Uninstalls a managed instance after the registry has checked references and live sessions.
    fn removeTerminalDistribution(&self, _instanceId: &str) -> HostResult<()> {
        Err(HostError::new("This host does not support terminal distribution removal"))
    }
    /// Resolves profile references using the owning host's native path semantics.
    fn terminalDistributionProfileIds(&self, _instanceId: &str, _profiles: &[TerminalProfile]) -> HostResult<Vec<String>> {
        Err(HostError::new("This host does not support terminal distribution references"))
    }
    /// Clears retained download bytes while excluding concurrent installers.
    fn clearTerminalDistributionCache(&self) -> HostResult<()> {
        Err(HostError::new("This host does not support terminal download cache cleanup"))
    }
    /// Opens one managed instance in the owning device's file manager.
    fn openTerminalDistributionDirectory(&self, _instanceId: &str) -> HostResult<()> {
        Err(HostError::new("This host does not expose a terminal directory file manager"))
    }
    /// Downloads and installs a new independent rootfs instance without replacing existing instances.
    fn installTerminalDistribution(
        &self, _distributionId: &str, _instanceId: &str, _name: &str,
        _control: HttpDownloadControl, _progress: TerminalInstallProgressCallback,
    ) -> HostResult<TerminalProfile> {
        Err(HostError::new("This host does not support downloadable terminal distributions"))
    }
    /// Removes a newly installed instance when registering it in durable settings fails.
    fn discardTerminalDistribution(&self, _instanceId: &str) -> HostResult<()> {
        Err(HostError::new("This host does not support terminal installation rollback"))
    }
    /// Creates a session in an exact saved profile, preserving interpreter identities in results.
    fn createOrGetProfileSession(&self, _name: &str, _profileId: &str) -> HostResult<TerminalSessionInfo> {
        Err(HostError::new("Terminal profile registry is not installed"))
    }
    /// Creates a saved profile session while preserving the caller's terminal access mode.
    fn createOrGetProfileSessionWithAccess(
        &self,
        name: &str,
        profileId: &str,
        _fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        self.createOrGetProfileSession(name, profileId)
    }

    /// Declares editable fields for each implementation without probing or starting processes.
    fn terminalProfileSupport(&self) -> HostResult<Vec<TerminalProfileSupport>> {
        Ok(self.terminalInfo()?.types.into_iter().map(|entry| TerminalProfileSupport {
            terminal: entry.terminal, terminalType: entry.terminalType, fields: Vec::new(), fieldChoices: None,
        }).collect())
    }
    /// Creates an isolated host with immutable launch options for new sessions.
    fn configuredTerminal(&self, _profile: &TerminalProfile) -> HostResult<Arc<dyn TerminalHost>> {
        Err(HostError::new("This terminal implementation does not support custom launch options"))
    }
    /// Reads profiles from the device-local terminal registry installed during app assembly.
    fn terminalProfileSettings(&self) -> HostResult<TerminalProfileSettings> {
        Err(HostError::new("Terminal profile registry is not installed"))
    }
    /// Saves a validated configuration while retaining ownership of existing sessions.
    fn saveTerminalProfileSettings(&self, _settings: TerminalProfileSettings) -> HostResult<()> {
        Err(HostError::new("Terminal profile registry is not installed"))
    }
    /// Mounts a filesystem locator into the selected terminal and returns its working directory.
    /// Resource locators stay inside the Host; shells receive only paths in their filesystem.
    fn mountWorkingDirectory(&self, _vfsPath: &str, path: &str) -> HostResult<String> {
        if FileSystemResource::FileSystemResource::parse(path)?.is_some() {
            return Err(HostError::new(
                "This terminal does not support filesystem resource mounts",
            ));
        }
        Ok(path.to_string())
    }
    /// Maps a workspace for a new process without changing other sessions' bindings.
    fn resolveWorkspaceDirectory(
        &self, terminal: &str, terminalType: &str, directory: &str, _primary: bool,
        resolveLocator: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        self.resolveWorkingDirectory(terminal, terminalType, directory, &|path| {
            self.mountWorkingDirectory(path, &resolveLocator(path)?)
        })
    }
    /// Resolves a working directory in the exact selected terminal filesystem.
    fn resolveWorkingDirectory(
        &self,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        resolveHostDirectory: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String>;
    fn terminalInfo(&self) -> HostResult<TerminalInfo>;
    fn startPtySession(
        &self,
        sessionName: &str,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        rows: u16,
        cols: u16,
    ) -> HostResult<String>;
    fn readPtySession(&self, sessionId: &str) -> HostResult<Vec<u8>>;
    /// Waits for output or EOF from the backend that owns the PTY session.
    fn nextPtySessionOutput<'a>(&'a self, sessionId: &'a str) -> TerminalPtyOutputFuture<'a>;
    fn writePtySession(&self, sessionId: &str, data: &[u8]) -> HostResult<usize>;
    fn resizePtySession(&self, sessionId: &str, rows: u16, cols: u16) -> HostResult<()>;
    fn pollPtyExitCode(&self, sessionId: &str) -> HostResult<Option<i32>>;
    /// Resolves when the owning process exits, independently of PTY output and EOF.
    fn waitPtyExitCode<'a>(&'a self, sessionId: &'a str) -> HostOperationFuture<'a, i32>;
    fn closePtySession(&self, sessionId: &str) -> HostResult<()>;
    fn listSessions(&self) -> HostResult<Vec<TerminalSessionListEntry>>;
    /// Creates or reuses a named session in the host's configured default terminal.
    fn createOrGetSession(&self, sessionName: &str) -> HostResult<TerminalSessionInfo>;
    /// Creates a session in the exact implementation, including hosts sharing one interpreter type.
    fn createOrGetTerminalSession(&self, sessionName: &str, terminal: &str, terminalType: &str) -> HostResult<TerminalSessionInfo> {
        let info = self.terminalInfo()?;
        let entry = info.types.iter().find(|entry| entry.terminalType == terminalType)
            .ok_or_else(|| HostError::new("Terminal interpreter is not registered"))?;
        if entry.terminal != terminal {
            return Err(HostError::new("Explicit terminal implementation selection is unsupported"));
        }
        self.createOrGetTypedSession(sessionName, terminalType)
    }
    /// Creates a terminal session without dropping the caller's access mode.
    fn createOrGetTerminalSessionWithAccess(
        &self,
        sessionName: &str,
        terminal: &str,
        terminalType: &str,
        _fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        self.createOrGetTerminalSession(sessionName, terminal, terminalType)
    }
    /// Creates or reuses a named session of exactly the requested interpreter type.
    fn createOrGetTypedSession(
        &self,
        sessionName: &str,
        terminalType: &str,
    ) -> HostResult<TerminalSessionInfo>;
    fn executeInSession(
        &self,
        sessionId: &str,
        command: &str,
        timeoutMs: u64,
    ) -> HostResult<TerminalCommandOutput>;
    /// Executes in the same session while forwarding raw PTY bytes before completion.
    /// Output and close events wake the command observer. A callback error interrupts
    /// the command and waits for shell readiness before releasing the session.
    /// A zero timeout disables the execution deadline; callers may stop waiting independently.
    fn executeInSessionStreaming(
        &self,
        _sessionId: &str,
        _command: &str,
        _timeoutMs: u64,
        _onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> HostResult<TerminalCommandOutput> {
        Err(HostError::new("Terminal output streaming is not supported by this host"))
    }
    /// Submits one command and returns its nonblocking observation state.
    fn beginInSessionStreaming(
        self: Arc<Self>,
        _sessionId: String,
        _command: String,
        _timeoutMs: u64,
    ) -> HostResult<Box<dyn TerminalCommand::TerminalCommandExecution>> {
        Err(HostError::new("Cooperative terminal command execution is not supported by this host"))
    }
    /// Keeps finite submission and cleanup on blocking workers and observes output cooperatively.
    fn scheduleInSessionStreaming(
        self: Arc<Self>,
        scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
        sessionId: String,
        command: String,
        timeoutMs: u64,
        onOutput: TerminalOutputCallback,
        onComplete: TerminalCompletionCallback,
    ) -> HostResult<()> where Self: 'static {
        let commandScheduler = scheduler.clone();
        scheduler.scheduleHostRuntimeCooperativeAsyncTask("terminal-command-stream", Box::new(move || Box::pin(async move {
            let result = TerminalCommand::runTerminalBlocking(commandScheduler.clone(), "terminal-command-start", move || {
                self.beginInSessionStreaming(sessionId, command, timeoutMs)
            }).await;
            let result = match result {
                Ok(execution) => TerminalCommand::observeTerminalCommand(execution, commandScheduler, onOutput).await,
                Err(error) => Err(error),
            };
            onComplete(result);
        })))
    }
    fn executeHiddenCommand(
        &self,
        command: &str,
        executorKey: &str,
        timeoutMs: u64,
    ) -> HostResult<HiddenTerminalCommandOutput>;
    /// Runs a hidden command while preserving the caller's terminal access mode.
    fn executeHiddenCommandWithAccess(
        &self,
        command: &str,
        executorKey: &str,
        timeoutMs: u64,
        _fullAccess: bool,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        self.executeHiddenCommand(command, executorKey, timeoutMs)
    }
    fn inputInSession(
        &self,
        sessionId: &str,
        input: Option<&str>,
        control: Option<&str>,
    ) -> HostResult<TerminalInputOutput>;
    fn closeSession(&self, sessionId: &str) -> HostResult<TerminalCloseOutput>;
    /// Close only an idle session belonging to the named session family. Hosts
    /// without an atomic implementation must fail closed rather than emulate it.
    fn closeSessionIfIdle(&self, _sessionId: &str, _sessionName: &str) -> HostResult<TerminalCloseOutput> {
        Err(HostError::new("Atomic idle terminal close is not supported by this host"))
    }
    fn getSessionScreen(&self, sessionId: &str) -> HostResult<TerminalScreenOutput>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeStorageEntry {
    pub path: String,
    pub isDirectory: bool,
    pub size: i64,
}

pub trait RuntimeStorageHost: Send + Sync {
    /// Persistent hosts admit the entire operation, including its post-commit continuation.
    /// In-memory hosts have no separate I/O owner and can poll it directly.
    fn submitStorageTask(&self, _name: &'static str, task: HostRuntimePooledTask) -> HostRuntimeTurnFuture {
        Box::pin(async move { task.await; Ok(()) })
    }

    /// Give other runtime work a turn between bounded storage batches.
    fn yieldStorageTurn(&self) -> HostRuntimeTurnFuture {
        let mut yielded = false;
        Box::pin(std::future::poll_fn(move |cx| {
            if yielded { return std::task::Poll::Ready(Ok(())); }
            yielded = true;
            cx.waker().wake_by_ref();
            std::task::Poll::Pending
        }))
    }

    /// Excludes Host-private storage from portable snapshots before traversal or replacement.
    /// Paths use the logical runtime namespace; exclusions include the entire addressed subtree.
    fn isSnapshotExcludedPath(&self, _path: &str) -> bool { false }

    /// Reports whether another identity relies on this runtime's registered Host keys.
    fn sharesSnapshotSecrets(&self) -> HostResult<bool> { Ok(false) }

    /// Opens a private sequential writer; commit publishes the complete file atomically.
    /// Returning None allows small legacy hosts to use their ordinary bounded write path.
    fn openWriteSession(&self, _path: &str) -> HostResult<Option<Box<dyn RuntimeStorageWriteSession>>> {
        Ok(None)
    }

    /// Opens a transaction journal in this storage namespace.
    fn openTransactionDatabase(&self, _path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        Err(HostError::new("This storage host does not provide a SQL transaction journal"))
    }

    /// Opens a separate journal connection for committed snapshot reads.
    /// Hosts with detached database images refresh the reader between snapshots.
    fn openTransactionReader(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        self.openTransactionDatabase(path)
    }

    /// Whether parsed preferences should remain cached. Constrained hosts may
    /// reload node-local durable bytes on reads and release idle store state.
    /// Concurrent handles still share a transaction; returned snapshots are immutable.
    fn retainPreferencesCache(&self) -> bool { true }
    /// Explicit terminal Space-application retention for bounded endpoint storage.
    /// Cache eviction alone never authorizes deleting durable application history.
    fn nodeLocalApplicationHistoryLimit(&self) -> Option<usize> { None }
    /// Returns the physical root used for runtime storage entries.
    fn runtimeRootDir(&self) -> Option<PathBuf>;
    /// Returns the physical root used for workspace storage entries.
    fn workspaceRootDir(&self) -> Option<PathBuf>;
    /// Resolves the identity-owned backing directory for local project files.
    fn localWorkspaceRootDir(&self) -> HostResult<PathBuf> {
        self.runtimeRootDir().map(|root| root.join("data/local_workspaces"))
            .ok_or_else(|| HostError::new("Runtime storage root is unavailable"))
    }
    /// Reads bytes from a virtual runtime storage path.
    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>>;
    /// Reads one bounded byte range without materializing the complete storage object.
    fn readBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        let _ = (path, offset, length);
        Err(HostError::new(
            "Runtime storage host does not expose bounded range reads",
        ))
    }
    /// Writes bytes to a virtual runtime storage path.
    fn writeBytes(&self, path: &str, content: &[u8]) -> HostResult<()>;
    /// Reads a file modification time as Unix microseconds without reading its contents.
    fn modifiedAt(&self, _path: &str) -> HostResult<i64> {
        Err(HostError::new("Runtime storage host does not expose file modification times"))
    }
    /// Restores the source file modification time after copying its bytes.
    fn setModifiedAt(&self, _path: &str, _modifiedAt: i64) -> HostResult<()> {
        Err(HostError::new("Runtime storage host cannot restore file modification times"))
    }
    /// Publishes a complete private catalog without exposing a partially written file.
    /// Persistent hosts must flush data before publishing; unsupported hosts fail explicitly.
    fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> HostResult<()> {
        let _ = (path, content);
        Err(HostError::new("Runtime storage host does not expose atomic catalog writes"))
    }
    /// Atomically publishes a private file without copying its contents.
    fn publishFile(&self, _source: &str, _target: &str) -> HostResult<()> {
        Err(HostError::new("Storage host cannot publish staged files"))
    }

    /// Appends bytes to a virtual runtime storage path.
    fn appendBytes(&self, path: &str, content: &[u8]) -> HostResult<()>;
    /// Persist a synchronized file and its source timestamp before acknowledging it.
    fn writeSyncedFile(&self, path: &str, content: &[u8], modified: Option<i64>) -> HostResult<()> {
        self.writeBytes(path, content)?;
        if let Some(time) = modified { self.setModifiedAt(path, time)?; }
        self.flushFile(path)
    }
    /// Makes preceding file writes durable before their recovery intent is removed.
    /// Each host must flush its backing storage without reading or rewriting the file.
    fn flushFile(&self, path: &str) -> HostResult<()>;
    /// Makes a group of files durable; hosts may coalesce shared directory flushes.
    fn flushFiles(&self, paths: &[&str]) -> HostResult<()> {
        for path in paths { self.flushFile(path)?; }
        Ok(())
    }
    /// Completes publication after commitFile; file contents have already been synchronized.
    fn flushDirectories(&self, paths: &[&str]) -> HostResult<()> {
        self.flushFiles(paths)
    }
    /// Deletes a virtual runtime storage entry.
    fn delete(&self, path: &str, recursive: bool) -> HostResult<()>;
    /// Checks whether a virtual runtime storage entry exists.
    fn exists(&self, path: &str) -> HostResult<bool>;
    /// Lists committed logical entries under a virtual runtime storage prefix.
    /// Host-owned write staging files are private and must not be exposed.
    fn list(&self, prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>>;

    /// Lists committed entries and reclaims inactive private writes older than the cutoff in microseconds.
    fn listAndPruneWrites(&self, prefix: &str, _beforeMicros: i64) -> HostResult<Vec<RuntimeStorageEntry>> {
        self.list(prefix)
    }

    /// Lists file stamps in the same units as modifiedAt, keeping errors local to each file.
    fn listForScan(&self, prefix: &str) -> HostResult<Vec<(RuntimeStorageEntry, HostResult<i64>)>> {
        Ok(self.list(prefix)?.into_iter().map(|entry| {
            let stamp = if entry.isDirectory { Ok(0) } else { self.modifiedAt(&entry.path) };
            (entry, stamp)
        }).collect())
    }
}

/// Implements the shared native storage boundary for a platform wrapper.
/// Keeping delegation here prevents platform hosts from missing new streaming APIs.
#[macro_export]
macro_rules! delegate_runtime_storage {
    ($host:ty, $field:ident) => {
        impl $crate::RuntimeStorageHost for $host {
            /// Use the queue belonging to the storage provider.
            fn submitStorageTask(&self, name: &'static str, task: $crate::HostRuntimePooledTask) -> $crate::HostRuntimeTurnFuture {
                $crate::RuntimeStorageHost::submitStorageTask(&self.$field, name, task)
            }

            /// Use the underlying Host's event loop between storage batches.
            fn yieldStorageTurn(&self) -> $crate::HostRuntimeTurnFuture {
                $crate::RuntimeStorageHost::yieldStorageTurn(&self.$field)
            }
            /// Delegates portable snapshot ownership to the underlying storage Host.
            fn isSnapshotExcludedPath(&self, path: &str) -> bool {
                $crate::RuntimeStorageHost::isSnapshotExcludedPath(&self.$field, path)
            }
            /// Keeps the underlying identity's secret ownership across storage wrappers.
            fn sharesSnapshotSecrets(&self) -> $crate::HostResult<bool> {
                $crate::RuntimeStorageHost::sharesSnapshotSecrets(&self.$field)
            }
            fn openWriteSession(&self, path: &str) -> $crate::HostResult<Option<Box<dyn $crate::RuntimeStorageWriteSession>>> {
                $crate::RuntimeStorageHost::openWriteSession(&self.$field, path)
            }
            fn openTransactionDatabase(&self, path: &str) -> $crate::HostResult<Box<dyn $crate::RuntimeSqliteConnection>> {
                $crate::RuntimeSqliteHost::openSqliteDatabase(self, path)
            }
            fn runtimeRootDir(&self) -> Option<std::path::PathBuf> {
                $crate::RuntimeStorageHost::runtimeRootDir(&self.$field)
            }
            fn workspaceRootDir(&self) -> Option<std::path::PathBuf> {
                $crate::RuntimeStorageHost::workspaceRootDir(&self.$field)
            }
            /// Delegates local project placement to the identity-owned storage Host.
            fn localWorkspaceRootDir(&self) -> $crate::HostResult<std::path::PathBuf> {
                $crate::RuntimeStorageHost::localWorkspaceRootDir(&self.$field)
            }
            fn readBytes(&self, path: &str) -> $crate::HostResult<Vec<u8>> {
                $crate::RuntimeStorageHost::readBytes(&self.$field, path)
            }
            fn readBytesRange(&self, path: &str, offset: u64, length: usize) -> $crate::HostResult<Vec<u8>> {
                $crate::RuntimeStorageHost::readBytesRange(&self.$field, path, offset, length)
            }
            fn writeBytes(&self, path: &str, content: &[u8]) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::writeBytes(&self.$field, path, content)
            }
            fn modifiedAt(&self, path: &str) -> $crate::HostResult<i64> {
                $crate::RuntimeStorageHost::modifiedAt(&self.$field, path)
            }
            fn setModifiedAt(&self, path: &str, modified: i64) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::setModifiedAt(&self.$field, path, modified)
            }
            fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::writeBytesAtomically(&self.$field, path, content)
            }
            /// Publishes a staged file through the owning host.
            fn publishFile(&self, source: &str, target: &str) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::publishFile(&self.$field, source, target)
            }
            fn appendBytes(&self, path: &str, content: &[u8]) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::appendBytes(&self.$field, path, content)
            }
            /// Forward the complete publication to the backing host.
            fn writeSyncedFile(&self, path: &str, content: &[u8], modified: Option<i64>) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::writeSyncedFile(&self.$field, path, content, modified)
            }
            fn flushFile(&self, path: &str) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::flushFile(&self.$field, path)
            }
            fn flushFiles(&self, paths: &[&str]) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::flushFiles(&self.$field, paths)
            }
            fn flushDirectories(&self, paths: &[&str]) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::flushDirectories(&self.$field, paths)
            }
            fn delete(&self, path: &str, recursive: bool) -> $crate::HostResult<()> {
                $crate::RuntimeStorageHost::delete(&self.$field, path, recursive)
            }
            fn exists(&self, path: &str) -> $crate::HostResult<bool> {
                $crate::RuntimeStorageHost::exists(&self.$field, path)
            }
            fn list(&self, prefix: &str) -> $crate::HostResult<Vec<$crate::RuntimeStorageEntry>> {
                $crate::RuntimeStorageHost::list(&self.$field, prefix)
            }
            /// Delegate cleanup to the backend that owns the staging files.
            fn listAndPruneWrites(&self, prefix: &str, beforeMicros: i64) -> $crate::HostResult<Vec<$crate::RuntimeStorageEntry>> {
                $crate::RuntimeStorageHost::listAndPruneWrites(&self.$field, prefix, beforeMicros)
            }
            /// Preserve the storage backend's single-pass metadata enumeration.
            fn listForScan(&self, prefix: &str) -> $crate::HostResult<Vec<($crate::RuntimeStorageEntry, $crate::HostResult<i64>)>> {
                $crate::RuntimeStorageHost::listForScan(&self.$field, prefix)
            }
        }
        impl $crate::RuntimeSqliteHost for $host {
            fn runtimeStorage(&self) -> Option<std::sync::Arc<dyn $crate::RuntimeStorageHost>> {
                Some(std::sync::Arc::new(self.clone()))
            }
            fn openSqliteDatabase(&self, path: &str) -> $crate::HostResult<Box<dyn $crate::RuntimeSqliteConnection>> {
                $crate::RuntimeSqliteHost::openSqliteDatabase(&self.$field, path)
            }
            /// Uses the storage backend that owns the live SQLite database.
            fn backupSqliteDatabase(&self, source: &str, destination: &str) -> $crate::HostResult<()> {
                $crate::RuntimeSqliteHost::backupSqliteDatabase(&self.$field, source, destination)
            }
        }
    };
    ($host:ty, $field:ident, writer) => {
        $crate::delegate_runtime_storage!($host, $field);
        impl $crate::RuntimeStorageWriteHost for $host {
            fn createWriteSession(&self, path: &str) -> $crate::HostResult<Box<dyn $crate::RuntimeStorageWriteSession>> {
                $crate::RuntimeStorageWriteHost::createWriteSession(&self.$field, path)
            }
        }
    };
}

/// Owns one sequential write into a runtime storage file.
pub trait RuntimeStorageWriteSession: Send {
    /// Opens the empty private file as a database. Close it before publishing the session.
    fn openStagedSqlite(&mut self) -> HostResult<Option<Box<dyn RuntimeSqliteConnection>>> {
        Ok(None)
    }

    /// Appends one bounded byte chunk to the pending storage file.
    fn writeChunk(&mut self, chunk: &[u8]) -> HostResult<()>;

    /// Publishes the fully written storage file.
    fn commit(self: Box<Self>) -> HostResult<()>;

    /// Syncs file contents before publication; the caller flushes the directory for the batch.
    /// Hosts without separate file/directory flushing may keep the fully durable commit.
    fn commitFile(self: Box<Self>) -> HostResult<()> {
        self.commit()
    }

    /// Publishes a fully written file without forcing a device flush for each entry.
    fn commitFast(self: Box<Self>) -> HostResult<()> {
        self.commit()
    }

    /// Discards the pending storage file without publishing it.
    fn discard(self: Box<Self>) -> HostResult<()>;
}

/// Creates host-owned sequential writers for runtime storage files.
pub trait RuntimeStorageWriteHost: Send + Sync {
    /// Opens a new writer for one virtual runtime storage path.
    fn createWriteSession(&self, path: &str) -> HostResult<Box<dyn RuntimeStorageWriteSession>>;
}

/// Stores one staged archive as an append-only, randomly readable byte source.
pub trait ArchiveStagingHost: Send + Sync {
    /// Creates an empty staged archive with its final byte length reserved by the owner host.
    fn createArchive(&self, archiveId: &str, expectedByteLength: u64) -> HostResult<()>;

    /// Creates a growable archive for a host-backed snapshot export.
    fn createExportArchive(&self, archiveId: &str) -> HostResult<()>;

    /// Writes a bounded export range, including ZIP header updates.
    fn writeExportArchive(&self, archiveId: &str, offset: u64, chunk: &[u8]) -> HostResult<()>;

    /// Returns a file-backed reference without reading archive bytes into application memory.
    fn archiveFileReference(&self, archiveId: &str) -> HostResult<String>;

    /// Appends one ordered byte chunk to an existing staged archive.
    fn appendArchive(&self, archiveId: &str, chunk: &[u8]) -> HostResult<()>;

    /// Finalizes a staged archive and returns its persisted byte length.
    fn sealArchive(&self, archiveId: &str) -> HostResult<u64>;

    /// Reads a bounded byte range from a finalized staged archive.
    fn readArchive(&self, archiveId: &str, offset: u64, length: usize) -> HostResult<Vec<u8>>;

    /// Removes one staged archive and all platform-owned resources for it.
    fn removeArchive(&self, archiveId: &str) -> HostResult<()>;
}

pub trait HostSecretStore: Send + Sync {
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>>;
    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()>;
    fn deleteSecret(&self, key: &str) -> HostResult<()>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum SqliteValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl SqliteValue {
    pub fn asI64(&self) -> HostResult<i64> {
        match self {
            SqliteValue::Integer(value) => Ok(*value),
            other => Err(HostError::new(format!(
                "expected sqlite integer, got {other:?}"
            ))),
        }
    }

    pub fn asF64(&self) -> HostResult<f64> {
        match self {
            SqliteValue::Real(value) => Ok(*value),
            SqliteValue::Integer(value) => Ok(*value as f64),
            other => Err(HostError::new(format!(
                "expected sqlite real, got {other:?}"
            ))),
        }
    }

    pub fn asString(&self) -> HostResult<String> {
        match self {
            SqliteValue::Text(value) => Ok(value.clone()),
            other => Err(HostError::new(format!(
                "expected sqlite text, got {other:?}"
            ))),
        }
    }

    pub fn isNull(&self) -> bool {
        matches!(self, SqliteValue::Null)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SqliteRow {
    pub columns: Vec<String>,
    pub values: Vec<SqliteValue>,
}

impl SqliteRow {
    pub fn valueAt(&self, index: usize) -> HostResult<&SqliteValue> {
        self.values
            .get(index)
            .ok_or_else(|| HostError::new(format!("sqlite column index out of bounds: {index}")))
    }

    pub fn valueNamed(&self, name: &str) -> HostResult<&SqliteValue> {
        let index = self
            .columns
            .iter()
            .position(|column| column == name)
            .ok_or_else(|| HostError::new(format!("sqlite column not found: {name}")))?;
        self.valueAt(index)
    }
}

// Portable hosts page one row; native hosts override this with a prepared cursor.
fn visit_sqlite_pages(sql:&str, params:Vec<SqliteValue>, mut query:impl FnMut(&str,Vec<SqliteValue>)->HostResult<Vec<SqliteRow>>,
    visitor:&mut dyn FnMut(SqliteRow)->HostResult<()>) -> HostResult<()> {
    for offset in 0u64.. {
        let rows=query(&format!("SELECT * FROM ({sql}) LIMIT 1 OFFSET {offset}"),params.clone())?;
        if rows.is_empty() { return Ok(()); }
        for row in rows { visitor(row)?; }
    }
    Ok(())
}

pub trait RuntimeSqliteConnection: Send {
    fn executeBatch(&mut self, sql: &str) -> HostResult<()>;
    fn execute(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<usize>;
    fn query(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<Vec<SqliteRow>>;
    fn columnSize(&mut self, _table:&str, _column:&str, _row:i64)->HostResult<usize> { Err(HostError::new("SQLite host does not support incremental column sizes")) }
    /// Reads a TEXT/BLOB column incrementally without copying the complete cell.
    fn readColumnRange(&mut self, _table:&str, _column:&str, _row:i64, _offset:usize, _length:usize) -> HostResult<Vec<u8>> {
        Err(HostError::new("SQLite host does not support incremental column reads"))
    }
    /// Visits owned rows without retaining the complete result set.
    fn visitRows(&mut self, sql: &str, params: Vec<SqliteValue>, visitor: &mut dyn FnMut(SqliteRow) -> HostResult<()>) -> HostResult<()> {
        visit_sqlite_pages(sql, params, |page, params| self.query(page, params), visitor)
    }
    fn lastInsertRowId(&self) -> HostResult<i64>;
    fn beginTransaction(&mut self) -> HostResult<Box<dyn RuntimeSqliteTransaction + '_>>;
    /// Start a read snapshot without reserving SQLite's writer slot. Dropping it rolls it back.
    fn beginReadTransaction(&mut self) -> HostResult<Box<dyn RuntimeSqliteTransaction + Send + '_>> {
        Err(HostError::new("SQLite host does not support read snapshots"))
    }
}

/// Sequential view for Hosts exposing column contents through bounded byte ranges.
struct SqliteColumnReader<'a, T: ?Sized> {
    tx: &'a mut T,
    table: &'a str,
    column: &'a str,
    row: i64,
    offset: usize,
    length: usize,
}

impl<T: RuntimeSqliteTransaction + ?Sized> std::io::Read for SqliteColumnReader<'_, T> {
    /// Request only the bytes remaining in the same transaction's cell.
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        let length = bytes.len().min(64 * 1024).min(self.length - self.offset);
        if length == 0 { return Ok(0); }
        let data = self.tx.readColumnRange(self.table, self.column, self.row, self.offset, length)
            .map_err(std::io::Error::other)?;
        if data.is_empty() || data.len() > length {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "Invalid SQLite column range"));
        }
        bytes[..data.len()].copy_from_slice(&data);
        self.offset += data.len();
        Ok(data.len())
    }
}

pub trait RuntimeSqliteTransaction {
    fn execute(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<usize>;
    fn query(&mut self, sql: &str, params: Vec<SqliteValue>) -> HostResult<Vec<SqliteRow>>;
    fn columnSize(&mut self, _table:&str, _column:&str, _row:i64)->HostResult<usize> { Err(HostError::new("SQLite host does not support incremental column sizes")) }
    /// Reads a TEXT/BLOB column incrementally without copying the complete cell.
    fn readColumnRange(&mut self, _table:&str, _column:&str, _row:i64, _offset:usize, _length:usize) -> HostResult<Vec<u8>> {
        Err(HostError::new("SQLite host does not support incremental column reads"))
    }
    /// Open a sequential read of one TEXT or BLOB cell for the lifetime of this transaction.
    fn openColumnReader<'a>(&'a mut self, table: &'a str, column: &'a str, row: i64)
        -> HostResult<Box<dyn std::io::Read + 'a>> {
        let length = self.columnSize(table, column, row)?;
        Ok(Box::new(SqliteColumnReader { tx: self, table, column, row, offset: 0, length }))
    }
    /// Visits owned rows without retaining the complete result set.
    fn visitRows(&mut self, sql: &str, params: Vec<SqliteValue>, visitor: &mut dyn FnMut(SqliteRow) -> HostResult<()>) -> HostResult<()> {
        visit_sqlite_pages(sql, params, |page, params| self.query(page, params), visitor)
    }
    fn lastInsertRowId(&self) -> HostResult<i64>;
    fn commit(self: Box<Self>) -> HostResult<()>;
    /// Aborts this transaction explicitly and reports any rollback failure.
    fn rollback(self: Box<Self>) -> HostResult<()>;
}

pub trait RuntimeSqliteHost: Send + Sync {
    /// The same storage boundary supplies disk-backed synchronization staging and blobs.
    fn runtimeStorage(&self) -> Option<Arc<dyn RuntimeStorageHost>> { None }
    fn openSqliteDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>>;
    /// Writes a consistent standalone snapshot of a live database to private storage.
    fn backupSqliteDatabase(&self, _source: &str, _destination: &str) -> HostResult<()> {
        Err(HostError::new("SQLite host does not support online backup"))
    }
}

pub trait HostRuntimeEventRegistration: Send + Sync {}

pub trait HostRuntimeEventHost: Send + Sync {
    fn startHostRuntimeEventStream(
        &self,
        sink: HostRuntimeEventSink,
    ) -> HostResult<Box<dyn HostRuntimeEventRegistration>>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostRuntimeEventScheduleKind {
    #[serde(rename = "timer")]
    Timer,
    #[serde(rename = "interval")]
    Interval,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRuntimeEventSchedule {
    pub scheduleId: String,
    pub containerPackageName: String,
    pub hookId: String,
    pub kind: HostRuntimeEventScheduleKind,
    pub delayMs: u64,
    pub intervalMs: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostRuntimeEventScheduleFire {
    pub scheduleId: String,
    pub scheduledAtMillis: u64,
    pub firedAtMillis: u64,
}

pub trait HostRuntimeEventSchedulerHost: Send + Sync {
    /// Replaces all active ToolPkg schedules and installs their firing callback.
    fn replaceHostRuntimeEventSchedules(
        &self,
        schedules: Vec<HostRuntimeEventSchedule>,
        sink: HostRuntimeEventScheduleSink,
    ) -> HostResult<()>;
}

/// Owns a one-shot runtime task that must execute outside Core's synchronous startup path.
pub type HostRuntimeTask = Box<dyn FnOnce() + Send + 'static>;

/// Creates an asynchronous task on the executor that owns its future.
///
/// The factory may cross a native thread boundary, but the returned future is
/// created by that executor and remains local to it.
pub type HostRuntimeAsyncTask =
    Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()> + 'static>> + Send + 'static>;

/// Owns a thread-independent continuation that a Host pool may move between polls.
pub type HostRuntimePooledTask = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// Represents one platform-owned asynchronous delay that may cross runtime schedulers.
pub type HostRuntimeTurnFuture = Pin<Box<dyn Future<Output = HostResult<()>> + Send + 'static>>;

/// Submits an owned JSON-compatible request. The request id refers to a Promise
/// whose JS resolve/reject functions remain on the runtime's owning executor.
pub type HostJavaScriptAsyncJsonCallback =
    Arc<dyn Fn(u64, String, Vec<Value>) -> HostResult<()> + Send + Sync + 'static>;

/// Owns an argument independently of the JavaScript heap that produced it.
#[derive(Clone, Debug, PartialEq)]
pub enum HostJavaScriptValue {
    Json(Value),
    Buffer(bytes::Bytes),
}

impl HostJavaScriptValue {
    /// Requires a structured value without converting binary ownership into a value tree.
    pub fn into_json(self) -> HostResult<Value> {
        match self {
            Self::Json(value) => Ok(value),
            Self::Buffer(_) => Err(HostError::new("This Host operation requires a structured value")),
        }
    }

    /// Borrows a structured argument without copying it.
    pub fn as_json(&self) -> Option<&Value> {
        match self { Self::Json(value) => Some(value), Self::Buffer(_) => None }
    }
}

impl From<Value> for HostJavaScriptValue {
    /// Preserves the ownership of an existing structured value.
    fn from(value: Value) -> Self { Self::Json(value) }
}

impl PartialEq<Value> for HostJavaScriptValue {
    /// Compares structured arguments without treating buffers as structured values.
    fn eq(&self, value: &Value) -> bool { self.as_json() == Some(value) }
}

/// Handles a synchronous operation with structured values or transferred binary ownership.
pub type HostJavaScriptCallback =
    Arc<dyn Fn(Vec<HostJavaScriptValue>) -> HostResult<Value> + Send + Sync + 'static>;

/// Returns one binary payload with small structured metadata, without Base64 or byte arrays in JSON.
pub type HostJavaScriptBinaryCallback = Arc<dyn Fn(Vec<Value>) -> HostResult<(Value, Vec<u8>)> + Send + Sync + 'static>;

/// Describes a realm operation that can execute untrusted code or Promise continuations.
pub enum HostJavaScriptCommand<'a> {
    Evaluate(&'a str, &'a str),
    Call(&'a str, &'a [Value]),
    Jobs,
    Settle(u64, Value, bool),
    Cancel(&'a str),
}

/// Owns one concrete JavaScript runtime created by the active platform host.
pub trait HostJavaScriptRuntime {
    /// Suspends the caller while its affine realm executes code and services host callbacks.
    fn executeHostJavaScriptCommand<'a>(&'a mut self, command: HostJavaScriptCommand<'a>)
        -> Pin<Box<dyn Future<Output = HostResult<Value>> + 'a>> {
        Box::pin(async move {
            match command {
                HostJavaScriptCommand::Evaluate(name, source) => self.evaluateHostJavaScriptVoid(name, source).map(|()| Value::Null),
                HostJavaScriptCommand::Call(name, arguments) => self.callHostJavaScriptFunction(name, arguments),
                HostJavaScriptCommand::Jobs => self.executePendingHostJavaScriptJobs().map(|()| Value::Null),
                HostJavaScriptCommand::Settle(id, value, reject) => self.settleHostJavaScriptPromise(id, value, reject).map(|()| Value::Null),
                HostJavaScriptCommand::Cancel(scope) => self.cancelHostJavaScriptPromises(scope).map(|()| Value::Null),
            }
        })
    }

    /// Installs a synchronous binary resource reader returning { metadata, bytes: Uint8Array }.
    fn registerHostJavaScriptBinaryFunction(&mut self, _name: &str, _callback: HostJavaScriptBinaryCallback) -> HostResult<()> {
        Err(HostError::new("JavaScript binary resource bindings are unavailable"))
    }

    /// Executes shared trusted bootstrap bytecode in this runtime's independent global scope.
    fn evaluateHostJavaScriptBootstrap(&mut self, source: &'static str) -> HostResult<()>;

    /// Installs a Function-constructor equivalent with fixed parameter names.
    /// Hosts may reuse compiled bytes; every invocation creates a function in this runtime only.
    fn registerHostJavaScriptFunctionConstructor(
        &mut self,
        name: &str,
        parameters: &[&str],
    ) -> HostResult<()>;

    /// Evaluates one script without reading its return value.
    fn evaluateHostJavaScriptVoid(&mut self, scriptName: &str, script: &str) -> HostResult<()>;

    /// Evaluates one script and converts its return value to a string.
    fn evaluateHostJavaScriptString(
        &mut self,
        scriptName: &str,
        script: &str,
    ) -> HostResult<String>;

    /// Executes every JavaScript job currently ready in this runtime.
    fn executePendingHostJavaScriptJobs(&mut self) -> HostResult<()>;

    /// Provides the event-driven execution scope owned by this realm.
    fn interruptController(&self) -> Arc<dyn HostJavaScriptInterruptController>;

    /// Calls a lifecycle function with structured arguments and returns its structured result.
    fn callHostJavaScriptFunction(&mut self, name: &str, arguments: &[Value]) -> HostResult<Value>;

    /// Registers a required structured asynchronous binding with an owning execution scope.
    /// Hosts convert arguments to owned JSON-compatible values without producing JSON text.
    fn registerHostJavaScriptAsyncJsonFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptAsyncJsonCallback,
    ) -> HostResult<()>;

    /// Settles a Promise on its owning executor exactly once; cancelled ids are ignored.
    /// Transfers ownership of the result so the host can reuse its allocations after
    /// fully materializing the JavaScript value without cloning the Rust tree.
    fn settleHostJavaScriptPromise(
        &mut self,
        id: u64,
        value: Value,
        reject: bool,
    ) -> HostResult<()>;

    /// Rejects the cancelled scope's pending Promises so JavaScript cleanup can run.
    fn cancelHostJavaScriptPromises(&mut self, scope: &str) -> HostResult<()>;

    /// Registers a required synchronous structured binding without JSON text transport.
    fn registerHostJavaScriptFunction(
        &mut self,
        name: &str,
        callback: HostJavaScriptCallback,
    ) -> HostResult<()>;
}

/// Identifies one host-owned JavaScript runtime state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HostJavaScriptRuntimeStateHandle {
    pub id: u64,
}

/// Resolves creation of an affine JavaScript runtime state.
pub type HostJavaScriptRuntimeStateCreationFuture =
    Pin<Box<dyn Future<Output = HostResult<HostJavaScriptRuntimeStateHandle>> + Send + 'static>>;

/// Stores one caller-defined state beside its host-owned JavaScript runtime.
pub type HostJavaScriptRuntimeState = Box<dyn Any + 'static>;

/// Creates one caller-defined JavaScript runtime state on its owning executor.
pub type HostJavaScriptRuntimeStateFactory =
    Box<dyn FnOnce() -> HostResult<HostJavaScriptRuntimeState> + Send + 'static>;

/// Returns one type-erased result that can cross the host execution boundary.
pub type HostJavaScriptRuntimeStateOutput = Box<dyn Any + Send + 'static>;

/// Executes one synchronous operation against a host-owned JavaScript runtime state.
pub type HostJavaScriptRuntimeStateTask = Box<
    dyn FnOnce(
            &mut dyn Any,
            HostJavaScriptExecutionInterrupt,
        ) -> HostResult<HostJavaScriptRuntimeStateOutput>
        + Send
        + 'static,
>;

/// Represents one asynchronous operation borrowing a host-owned JavaScript runtime state.
pub type HostJavaScriptRuntimeStateTaskFuture<'a> =
    Pin<Box<dyn Future<Output = HostResult<HostJavaScriptRuntimeStateOutput>> + 'a>>;

/// Creates one asynchronous operation against a host-owned JavaScript runtime state.
pub type HostJavaScriptRuntimeStateAsyncTask = Box<
    dyn for<'a> FnOnce(
            &'a mut dyn Any,
            HostJavaScriptExecutionInterrupt,
        ) -> HostJavaScriptRuntimeStateTaskFuture<'a>
        + Send
        + 'static,
>;

/// Resolves one asynchronous host-owned JavaScript runtime state operation.
pub type HostJavaScriptRuntimeStateOutputFuture =
    Pin<Box<dyn Future<Output = HostResult<HostJavaScriptRuntimeStateOutput>> + 'static>>;

/// Identifies affine JavaScript workloads whose synchronous dependencies require independent scheduling.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostJavaScriptRuntimeStateKind {
    /// Runs plugin functions, callbacks, and their Promise continuations.
    Execution,
    /// Lowers source without invoking plugin code or waiting for an execution state.
    Compilation,
}

/// Creates and schedules platform-owned JavaScript runtimes and their affine state.
pub trait HostJavaScriptRuntimeHost: Send + Sync {
    /// Creates one concrete JavaScript runtime on the current owning executor.
    fn createHostJavaScriptRuntime(&self) -> HostResult<Box<dyn HostJavaScriptRuntime>>;

    /// Creates one affine state on a platform-owned JavaScript executor.
    fn createHostJavaScriptRuntimeState(
        &self,
        taskName: &str,
        kind: HostJavaScriptRuntimeStateKind,
        factory: HostJavaScriptRuntimeStateFactory,
    ) -> HostJavaScriptRuntimeStateCreationFuture;

    /// Queues a synchronous operation on its affine owner and awaits its result.
    fn executeHostJavaScriptRuntimeStateTask(
        &self,
        handle: HostJavaScriptRuntimeStateHandle,
        interrupt: HostJavaScriptExecutionInterrupt,
        task: HostJavaScriptRuntimeStateTask,
    ) -> HostJavaScriptRuntimeStateOutputFuture {
        self.executeHostJavaScriptRuntimeStateAsyncTask(
            handle,
            interrupt,
            Box::new(move |state, interrupt| Box::pin(async move { task(state, interrupt) })),
        )
    }

    /// Enqueues one asynchronous continuation directly on its owner without waiting for completion.
    fn enqueueHostJavaScriptRuntimeStateTask(
        &self,
        handle: HostJavaScriptRuntimeStateHandle,
        interrupt: HostJavaScriptExecutionInterrupt,
        task: HostJavaScriptRuntimeStateAsyncTask,
    ) -> HostResult<()>;

    /// Executes one asynchronous operation against an affine JavaScript runtime state.
    fn executeHostJavaScriptRuntimeStateAsyncTask(
        &self,
        handle: HostJavaScriptRuntimeStateHandle,
        interrupt: HostJavaScriptExecutionInterrupt,
        task: HostJavaScriptRuntimeStateAsyncTask,
    ) -> HostJavaScriptRuntimeStateOutputFuture;

    /// Destroys one affine JavaScript runtime state and rejects later operations.
    fn destroyHostJavaScriptRuntimeState(
        &self,
        handle: HostJavaScriptRuntimeStateHandle,
    ) -> HostResult<()>;
}

pub trait HostRuntimeTaskSchedulerHost: Send + Sync {
    /// Identifies the process on hosts where independent processes can share runtime files.
    fn runtimeProcessId(&self) -> Option<u32> { None }

    /// Reports only confirmed absence. An inaccessible process may still own files.
    fn processHasExited(&self, _pid: u32) -> bool { false }

    /// Returns counters for this runtime process and optionally its live threads.
    fn performanceSample(&self, _threads: bool) -> HostResult<HostProcessSample> {
        Err(HostError::new("Process counters unavailable on this host"))
    }

    /// Supplies the same thread identifier as the host's thread snapshot.
    fn performanceThreadId(&self) -> Option<u64> { None }

    /// Measures short operations on the scheduler clock.
    fn performanceMicros(&self) -> HostResult<u64> {
        self.monotonicTimeMillis().map(|ms| ms * 1000)
    }

    /// Reads monotonic milliseconds from this Host's timer clock, independent of wall-clock changes.
    /// Readings must remain comparable across tasks using the same scheduler instance.
    fn monotonicTimeMillis(&self) -> HostResult<u64>;

    /// Schedules a named one-shot runtime task through the platform execution mechanism.
    ///
    /// The closure is synchronous, so hosts with dedicated blocking capacity should
    /// execute it there instead of on the coordination executor.
    #[track_caller]
    fn scheduleHostRuntimeTask(&self, taskName: &str, task: HostRuntimeTask) -> HostResult<()>;

    /// Schedules a named asynchronous runtime task through the platform executor.
    #[track_caller]
    fn scheduleHostRuntimeAsyncTask(
        &self,
        taskName: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()>;

    /// Schedules an asynchronous task that may perform blocking work.
    ///
    /// Hosts with dedicated blocking capacity must isolate these tasks from the
    /// coordination executor, so one blocked call cannot delay runtime deadlines,
    /// promise pumps, notification dispatch, or engine steps. Platforms without a
    /// separate blocking executor may reuse the asynchronous executor.
    #[track_caller]
    fn scheduleHostRuntimeBlockingAsyncTask(
        &self,
        taskName: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(taskName, task)
    }

    /// Admit a background synchronization job. Native workers reserve separate capacity
    /// so a database replay cannot occupy a foreground request worker.
    #[track_caller]
    fn scheduleSynchronizationTask(&self, taskName: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.scheduleHostRuntimeBlockingAsyncTask(taskName, task)
    }

    /// Schedules a nonblocking task on the host's reusable affine executor.
    /// Callers must not block the executor or rely on exclusive thread-local state.
    #[track_caller]
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        taskName: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()>;

    /// Admits movable work; an optional affine opener reserves both stages atomically.
    /// Native Hosts use coordination capacity without an opener, blocking capacity with one.
    #[track_caller]
    fn scheduleHostRuntimePooledTask(
        &self,
        _taskName: &str,
        _opening: Option<HostRuntimeAsyncTask>,
        _task: HostRuntimePooledTask,
    ) -> HostResult<()> {
        Err(HostError::new("Pooled runtime tasks are not supported by this host"))
    }

    /// Schedules a named runtime task after a platform-owned delay.
    #[track_caller]
    fn scheduleDelayedHostRuntimeTask(
        &self,
        taskName: &str,
        delayMs: u64,
        task: HostRuntimeTask,
    ) -> HostResult<()>;

    /// Waits for a platform-owned delay without using a shared runtime timer.
    fn waitForHostRuntimeDelay(&self, delayMs: u64) -> HostRuntimeTurnFuture;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemSettingData {
    pub namespace: String,
    pub setting: String,
    pub value: String,
}

/// Installation request progress; opening an installer does not mean installation completed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppInstallState {
    PermissionRequired,
    InstallerOpened,
    RestartRequired,
    Completed,
}

impl AppInstallState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PermissionRequired => "permission_required",
            Self::InstallerOpened => "installer_opened",
            Self::RestartRequired => "restart_required",
            Self::Completed => "completed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppOperationData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installState: Option<AppInstallState>,
    pub operationType: String,
    pub packageName: String,
    pub success: bool,
    pub details: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppListData {
    pub includesSystemApps: bool,
    pub packages: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationEntry {
    pub packageName: String,
    pub text: String,
    pub timestamp: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationData {
    pub notifications: Vec<NotificationEntry>,
    pub timestamp: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppUsageTimeEntry {
    pub packageName: String,
    pub appName: String,
    pub totalForegroundTimeMs: i64,
    pub lastTimeUsed: i64,
    pub isSystemApp: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppUsageTimeResultData {
    pub startTime: i64,
    pub endTime: i64,
    pub sinceHours: i32,
    pub requestedPackageName: Option<String>,
    pub includesSystemApps: bool,
    pub totalEntries: i32,
    pub entries: Vec<AppUsageTimeEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocationData {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy: f32,
    pub provider: String,
    pub timestamp: i64,
    pub rawData: String,
    pub address: String,
    pub city: String,
    pub province: String,
    pub country: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceInfoData {
    pub deviceId: String,
    pub model: String,
    pub manufacturer: String,
    pub androidVersion: String,
    pub sdkVersion: i32,
    pub screenResolution: String,
    pub screenDensity: f32,
    pub totalMemory: String,
    pub availableMemory: String,
    pub totalStorage: String,
    pub availableStorage: String,
    pub batteryLevel: i32,
    pub batteryCharging: bool,
    pub cpuInfo: String,
    pub networkType: String,
    pub additionalInfo: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OCRLanguage {
    Latin,
    Chinese,
    Japanese,
    Korean,
}

impl OCRLanguage {
    pub fn asHostValue(self) -> &'static str {
        match self {
            OCRLanguage::Latin => "LATIN",
            OCRLanguage::Chinese => "CHINESE",
            OCRLanguage::Japanese => "JAPANESE",
            OCRLanguage::Korean => "KOREAN",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OCRQuality {
    Low,
    High,
}

impl OCRQuality {
    pub fn asHostValue(self) -> &'static str {
        match self {
            OCRQuality::Low => "LOW",
            OCRQuality::High => "HIGH",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioPlaybackStatus {
    pub path: String,
    pub started: bool,
    pub details: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MusicPlaybackRequest {
    pub source: String,
    pub sourceType: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub loopPlayback: bool,
    pub volume: f64,
    pub startPositionMs: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MusicPlaybackStatus {
    pub state: String,
    pub source: Option<String>,
    pub sourceType: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub durationMs: Option<i64>,
    pub positionMs: i64,
    pub bufferedPositionMs: i64,
    pub volume: f64,
    pub loopPlayback: bool,
    pub message: String,
}

#[async_trait]
pub trait AudioPlaybackHost: Send + Sync {
    /// Plays a file capability and returns its portable identity to Core.
    async fn playFile(&self, file: &dyn FileSource) -> HostResult<AudioPlaybackStatus> {
        let mut status = self.playAudio(&file.nativePath()?).await?;
        status.path = file.vfsPath().into();
        Ok(status)
    }
    async fn playAudio(&self, path: &str) -> HostResult<AudioPlaybackStatus>;
    /// Plays local music using a VFS capability and keeps the public source virtual.
    async fn playMusicFile(&self, mut request: MusicPlaybackRequest, file: &dyn FileSource) -> HostResult<MusicPlaybackStatus> {
        request.source = file.nativePath()?;
        request.sourceType = "path".into();
        let mut status = self.playMusic(request).await?;
        status.source = Some(file.vfsPath().into());
        Ok(status)
    }    async fn playMusic(&self, request: MusicPlaybackRequest) -> HostResult<MusicPlaybackStatus>;
    async fn pauseMusic(&self) -> HostResult<MusicPlaybackStatus>;
    async fn resumeMusic(&self) -> HostResult<MusicPlaybackStatus>;
    async fn stopMusic(&self) -> HostResult<MusicPlaybackStatus>;
    async fn seekMusic(&self, positionMs: i64) -> HostResult<MusicPlaybackStatus>;
    async fn setMusicVolume(&self, volume: f64) -> HostResult<MusicPlaybackStatus>;
    async fn musicStatus(&self) -> HostResult<MusicPlaybackStatus>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothStateData {
    pub supported: bool,
    pub enabled: bool,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothDeviceData {
    pub name: Option<String>,
    pub address: String,
    pub r#type: String,
    pub bondState: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBondedDevicesData {
    pub devices: Vec<BluetoothDeviceData>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothScannedDeviceData {
    pub name: Option<String>,
    pub address: String,
    pub r#type: String,
    pub bondState: String,
    pub source: String,
    pub rssi: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothScanRequest {
    pub durationMs: i64,
    pub includeBle: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothScanResultData {
    pub devices: Vec<BluetoothScannedDeviceData>,
    pub durationMs: i64,
    pub includesBle: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothSessionData {
    pub sessionId: String,
    pub address: String,
    pub mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothClassicConnectRequest {
    pub address: String,
    pub uuid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothClassicListenRequest {
    pub name: String,
    pub uuid: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothClassicAcceptRequest {
    pub listenerSessionId: String,
    pub timeoutMs: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothPayload {
    pub text: Option<String>,
    pub dataBase64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothTransferData {
    pub sessionId: String,
    pub bytesWritten: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothReadRequest {
    pub sessionId: String,
    pub maxBytes: i64,
    pub timeoutMs: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothReadData {
    pub sessionId: String,
    pub bytesRead: i64,
    pub text: Option<String>,
    pub dataBase64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleConnectRequest {
    pub address: String,
    pub autoConnect: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleCharacteristicData {
    pub uuid: String,
    pub properties: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleServiceData {
    pub uuid: String,
    pub characteristics: Vec<BluetoothBleCharacteristicData>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleServicesData {
    pub sessionId: String,
    pub services: Vec<BluetoothBleServiceData>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleCharacteristicAddress {
    pub sessionId: String,
    pub serviceUuid: String,
    pub characteristicUuid: String,
    pub timeoutMs: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleWriteRequest {
    pub sessionId: String,
    pub serviceUuid: String,
    pub characteristicUuid: String,
    pub text: Option<String>,
    pub dataBase64: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleWriteAndReadRequest {
    pub sessionId: String,
    pub writeServiceUuid: String,
    pub writeCharacteristicUuid: String,
    pub readServiceUuid: String,
    pub readCharacteristicUuid: String,
    pub text: Option<String>,
    pub dataBase64: Option<String>,
    pub timeoutMs: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleSubscribeRequest {
    pub sessionId: String,
    pub serviceUuid: String,
    pub characteristicUuid: String,
    pub enable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleNotificationEntry {
    pub characteristicUuid: String,
    pub bytesRead: i64,
    pub text: Option<String>,
    pub dataBase64: Option<String>,
    pub timestamp: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothBleNotificationData {
    pub sessionId: String,
    pub notifications: Vec<BluetoothBleNotificationEntry>,
}

#[crate::async_trait]
pub trait BluetoothHost: Send + Sync {
    /// Declares inbound RFCOMM support independently of BLE operations and permissions.
    fn supportsClassicListening(&self) -> bool;
    async fn requestBluetoothPermission(&self) -> HostResult<String>;
    async fn bluetoothState(&self) -> HostResult<BluetoothStateData>;
    async fn requestEnableBluetooth(&self) -> HostResult<String>;
    async fn listBluetoothBondedDevices(&self) -> HostResult<BluetoothBondedDevicesData>;
    async fn scanBluetoothDevices(
        &self,
        request: BluetoothScanRequest,
    ) -> HostResult<BluetoothScanResultData>;
    async fn bluetoothConnect(
        &self,
        request: BluetoothClassicConnectRequest,
    ) -> HostResult<BluetoothSessionData>;
    async fn bluetoothListen(
        &self,
        request: BluetoothClassicListenRequest,
    ) -> HostResult<BluetoothSessionData>;
    async fn bluetoothAccept(
        &self,
        request: BluetoothClassicAcceptRequest,
    ) -> HostResult<BluetoothSessionData>;
    async fn bluetoothSend(
        &self,
        sessionId: &str,
        payload: BluetoothPayload,
    ) -> HostResult<BluetoothTransferData>;
    async fn bluetoothRead(&self, request: BluetoothReadRequest) -> HostResult<BluetoothReadData>;
    async fn bluetoothSendAndRead(
        &self,
        sessionId: &str,
        payload: BluetoothPayload,
        read: BluetoothReadRequest,
    ) -> HostResult<BluetoothReadData>;
    async fn bluetoothClose(&self, sessionId: &str) -> HostResult<String>;
    async fn bluetoothBleConnect(
        &self,
        request: BluetoothBleConnectRequest,
    ) -> HostResult<BluetoothSessionData>;
    async fn bluetoothBleDiscoverServices(
        &self,
        sessionId: &str,
        timeoutMs: i64,
    ) -> HostResult<BluetoothBleServicesData>;
    async fn bluetoothBleReadCharacteristic(
        &self,
        address: BluetoothBleCharacteristicAddress,
    ) -> HostResult<BluetoothReadData>;
    async fn bluetoothBleWriteCharacteristic(
        &self,
        request: BluetoothBleWriteRequest,
    ) -> HostResult<BluetoothTransferData>;
    async fn bluetoothBleWriteAndReadCharacteristic(
        &self,
        request: BluetoothBleWriteAndReadRequest,
    ) -> HostResult<BluetoothReadData>;
    async fn bluetoothBleSubscribeCharacteristic(
        &self,
        request: BluetoothBleSubscribeRequest,
    ) -> HostResult<BluetoothTransferData>;
    async fn bluetoothBleReadNotifications(
        &self,
        sessionId: &str,
        limit: i64,
    ) -> HostResult<BluetoothBleNotificationData>;
}

/// Describes one digital output write requested by an Edge Core Service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceDigitalOutputRequest {
    pub pin: u8,
    pub level: bool,
}

/// Describes the current state of one digital output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceDigitalOutputState {
    pub pin: u8,
    pub level: bool,
}

/// Provides board-level digital I/O through the host capability boundary.
pub trait DeviceIoHost: Send + Sync {
    /// Writes one digital output and returns its committed state.
    fn setDigitalOutput(
        &self,
        request: DeviceDigitalOutputRequest,
    ) -> HostResult<DeviceDigitalOutputState>;

    /// Reads the last committed state of one digital output.
    fn getDigitalOutput(&self, pin: u8) -> HostResult<DeviceDigitalOutputState>;
}

/// Describes one robot face expression update requested by an Edge Service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobotFaceExpressionRequest {
    pub expression: String,
}

/// Describes the current expression shown by a robot face display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RobotFaceState {
    pub expression: String,
}

/// Provides robot face expression rendering through the host capability boundary.
pub trait RobotFaceHost: Send + Sync {
    /// Writes one robot expression and returns the committed display state.
    fn setExpression(&self, request: RobotFaceExpressionRequest) -> HostResult<RobotFaceState>;

    /// Reads the current robot expression display state.
    fn getExpression(&self) -> HostResult<RobotFaceState>;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct TtsSynthesisRequest {
    pub text: String,
    pub voice: String,
    pub locale: String,
    pub speed: f64,
    pub pitch: f64,
    pub outputFormat: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct TtsSynthesisResponse {
    pub audioPath: String,
    pub details: String,
}

#[async_trait]
pub trait TtsSynthesisHost: Send + Sync {
    async fn synthesizeSpeech(&self, request: TtsSynthesisRequest) -> HostResult<TtsSynthesisResponse>;
    /// Returns generated audio across the host boundary without exposing a temporary native path.
    async fn synthesizeSpeechBytes(&self, _request: TtsSynthesisRequest) -> HostResult<Vec<u8>> {
        Err(HostError::new("TTS audio export is not supported by this host"))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct TtsPlaybackRequest {
    pub text: String,
    pub voice: String,
    pub locale: String,
    pub speed: f64,
    pub pitch: f64,
    pub interrupt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct TtsPlaybackStatus {
    pub path: String,
    pub active: bool,
    pub paused: bool,
    pub details: String,
}

#[crate::async_trait]
pub trait TtsPlaybackHost: Send + Sync {
    /// Plays a file capability and returns its portable identity to Core.
    async fn playFile(&self, file: &dyn FileSource) -> HostResult<TtsPlaybackStatus> {
        let mut status = self.playAudio(&file.nativePath()?).await?;
        status.path = file.vfsPath().into();
        Ok(status)
    }
    /// Returns whether this host can speak text through a platform system voice.
    fn supportsSystemSpeech(&self) -> bool;

    /// Starts playback for one generated speech audio file.
    async fn playAudio(&self, path: &str) -> HostResult<TtsPlaybackStatus>;

    /// Starts one platform-provided system speech request.
    async fn speakText(&self, request: TtsPlaybackRequest) -> HostResult<TtsPlaybackStatus>;

    /// Pauses the active speech session.
    async fn pauseSpeech(&self) -> HostResult<TtsPlaybackStatus>;

    /// Resumes the active speech session.
    async fn resumeSpeech(&self) -> HostResult<TtsPlaybackStatus>;

    /// Stops the active speech session.
    async fn stopSpeech(&self) -> HostResult<TtsPlaybackStatus>;

    /// Returns the current speech session state.
    async fn speechState(&self) -> HostResult<TtsPlaybackStatus>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalSttInferenceHostRequest {
    pub engineLibraryDirectory: String,
    pub modelDirectory: String,
    pub driverJson: String,
    pub audioPath: String,
    pub language: Option<String>,
    pub optionsJson: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalSttInferenceHostResponse {
    pub text: String,
    pub resultJson: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalTtsInferenceHostRequest {
    pub engineLibraryDirectory: String,
    pub modelDirectory: String,
    pub driverJson: String,
    pub text: String,
    pub voice: String,
    pub speed: f64,
    pub outputPath: String,
    pub optionsJson: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalTtsInferenceHostResponse {
    pub audioPath: String,
    pub outputFormat: String,
}

#[async_trait]
pub trait LocalInferenceHost: Send + Sync {
    /// Generates chat text and observes cancellation even before the first output token.
    fn generateLocalChat(
        &self,
        _engine: &str,
        _model: &dyn FileSource,
        _request: &str,
        _settings: &str,
        _onToken: Option<Box<dyn Fn(bool, &str) + Send>>,
        _cancelled: &(dyn Fn() -> bool + Sync),
    ) -> HostResult<String> {
        Err(HostError::new("Local chat inference is unavailable on this host"))
    }
    /// Releases the native model cache on its owning host.
    fn unloadLocalChat(&self) -> HostResult<()> { Err(HostError::new("Local chat inference is unavailable on this host")) }
    /// Transcribes files whose native locations remain inside the consuming host.
    async fn transcribeLocalFiles(&self, mut request: LocalSttInferenceHostRequest, model: &dyn FileSource, engine: Option<&dyn FileSource>, audio: &dyn FileSource) -> HostResult<LocalSttInferenceHostResponse> {
        request.modelDirectory = model.nativePath()?;
        if let Some(engine) = engine { request.engineLibraryDirectory = engine.nativePath()?; }
        request.audioPath = audio.nativePath()?;
        self.transcribeLocalSpeech(request).await
    }
    /// Synthesizes speech into a VFS output while retaining its public identity.
    async fn synthesizeLocalFiles(&self, mut request: LocalTtsInferenceHostRequest, model: &dyn FileSource, engine: Option<&dyn FileSource>, output: &dyn FileTarget) -> HostResult<LocalTtsInferenceHostResponse> {
        request.modelDirectory = model.nativePath()?;
        if let Some(engine) = engine { request.engineLibraryDirectory = engine.nativePath()?; }
        request.outputPath = output.nativePath()?;
        let expected = request.outputPath.clone();
        let mut result = self.synthesizeLocalSpeech(request).await?;
        if result.audioPath != expected { return Err(HostError::new("Inference host wrote outside the selected output capability")); }
        result.audioPath = output.vfsPath().into();
        Ok(result)
    }
    /// Transcribes one local audio request through a platform inference engine.
    async fn transcribeLocalSpeech(
        &self,
        request: LocalSttInferenceHostRequest,
    ) -> HostResult<LocalSttInferenceHostResponse>;

    /// Synthesizes one local speech request through a platform inference engine.
    async fn synthesizeLocalSpeech(
        &self,
        request: LocalTtsInferenceHostRequest,
    ) -> HostResult<LocalTtsInferenceHostResponse>;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Selects the application destination activated by a system notification.
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SystemNotificationActivation {
    OpenApplication,
    OpenChat { chatId: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Describes one system notification together with its activation destination.
pub struct SystemNotificationRequest {
    pub title: String,
    pub message: String,
    pub activation: SystemNotificationActivation,
}

pub trait ToastHost: Send + Sync {
    /// Presents one transient message inside the active frontend.
    fn toast(&self, message: &str) -> HostResult<()>;
}

pub trait ClipboardHost: Send + Sync {
    /// Resolves the file at the clipboard host boundary and returns the committed revision.
    fn setClipboardFile(&self, file: &dyn FileSource, cut: bool) -> HostOperationFuture<'_, i64> {
        match file.nativePath() {
            Ok(path) => self.setClipboardFilePath(path, cut),
            Err(error) => Box::pin(std::future::ready(Err(error))),
        }
    }

    /// Publishes a native file reference on hosts with a shell clipboard.
    fn setClipboardFilePath(&self, _path: String, _cut: bool) -> HostOperationFuture<'_, i64> {
        Box::pin(std::future::ready(Err(HostError::new("File clipboard is unavailable"))))
    }

    /// Replaces the system clipboard text and returns the stored text.
    fn setClipboardText(&self, text: &str) -> HostOperationFuture<'_, String>;
}

impl<F> ToastHost for F
where
    F: Fn(&str) -> HostResult<()> + Send + Sync,
{
    /// Invokes the frontend-owned toast presenter.
    fn toast(&self, message: &str) -> HostResult<()> {
        self(message)
    }
}

impl<F> ClipboardHost for F
where
    F: Fn(&str) -> HostResult<String> + Send + Sync,
{
    /// Invokes the frontend-owned clipboard writer.
    fn setClipboardText(&self, text: &str) -> HostOperationFuture<'_, String> {
        Box::pin(std::future::ready(self(text)))
    }
}

/// Owns application-independent floating surfaces requested by authenticated plugins.
#[async_trait(?Send)]
pub trait FloatingWindowHost: Send + Sync {
    /// Awaits the application owner's response without blocking its event loop.
    async fn command(&self, request: Value) -> HostResult<Value>;
}

#[async_trait(?Send)]
impl<F, Output> FloatingWindowHost for F
where
    F: Fn(Value) -> Output + Send + Sync,
    Output: Future<Output = HostResult<Value>>,
{
    /// Forwards the command to an asynchronous host adapter.
    async fn command(&self, request: Value) -> HostResult<Value> {
        self(request).await
    }
}

/// Identifies the native package that can update this running application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationUpdatePackage {
    AndroidApk,
    WindowsZip,
    WindowsMsi,
    LinuxTarGz,
    MacosPkg { buildType: String },
}

/// Keeps installation identity and architecture selection inside the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationUpdateTarget {
    pub arch: String,
    pub package: ApplicationUpdatePackage,
    pub installTiming: AppInstallTiming,
}

/// Selects one authoritative package source without probing alternate providers on failure.
pub enum ApplicationUpdateBase {
    InstalledPackage(Box<dyn FileSource>),
    RetainedPackage,
    Unavailable,
}

/// Controls when a platform installer may modify files used by the current process.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppInstallTiming {
    #[default]
    Immediate,
    AfterProcessExit,
}

impl AppInstallTiming {
    /// Rejects deferred execution on providers that require a foreground installation request.
    pub fn requireImmediate(self) -> HostResult<()> {
        match self {
            Self::Immediate => Ok(()),
            Self::AfterProcessExit => Err(HostError::new("Deferred package installation is not supported by this provider")),
        }
    }
}

pub mod UiAutomation;
pub mod UiVideoWire;

/// Lossless installer transforms implemented by the platform that owns the package format.
#[derive(Clone, Debug)]
pub enum ApplicationUpdateTransform {
    ExpandMsiCabinets { recipe: Vec<u8> },
    RestoreMsiCabinets,
    ExpandApkEntries { recipe: Vec<u8> },
    RestoreApkEntries,
}

/// Completes a notification after its platform has accepted it.
pub type SystemNotificationFuture<'a> = Pin<Box<dyn Future<Output = HostResult<()>> + Send + 'a>>;

#[crate::async_trait]
pub trait SystemOperationHost: Send + Sync {
    /// Transcodes a package into a disposable VFS target without installing or executing it.
    /// Reports completed and total work bytes synchronously; zero total means unknown work.
    /// Hosts may report completed independent compression units rather than encoder-internal progress.
    fn transformApplicationUpdate(
        &self,
        _source: &dyn FileSource,
        _target: &dyn FileTarget,
        _transform: ApplicationUpdateTransform,
        _control: &HttpDownloadControl,
        _onProgress: &(dyn Fn(u64, u64) + Send + Sync),
    ) -> HostResult<()> {
        Err(HostError::new("Installer transformation is not supported by this host"))
    }
    /// Selects the platform's package source; desktop installers use node-local retained packages.
    async fn applicationUpdateBase(&self) -> HostResult<ApplicationUpdateBase> {
        Ok(ApplicationUpdateBase::RetainedPackage)
    }
    /// Reports cache retention policy without querying an installer or its owner UI.
    fn retainsApplicationUpdatePackages(&self) -> bool {
        true
    }
    /// Reports the running application's distribution; None disables in-app updates.
    fn applicationUpdateTarget(&self) -> HostResult<Option<ApplicationUpdateTarget>> {
        Ok(None)
    }
    fn getSystemLanguageCode(&self) -> HostResult<String>;
    /// Sends a notification through the selected platform and awaits its acknowledgement.
    fn sendNotification(&self, request: SystemNotificationRequest) -> SystemNotificationFuture<'_>;
    async fn modifySystemSetting(
        &self,
        namespace: &str,
        setting: &str,
        value: &str,
    ) -> HostResult<SystemSettingData>;
    async fn getSystemSetting(&self, namespace: &str, setting: &str) -> HostResult<SystemSettingData>;
    /// Installs a file reference, resolving its native location inside the platform provider.
    async fn installApp(&self, source: &dyn FileSource, timing: AppInstallTiming) -> HostResult<AppOperationData>;
    async fn uninstallApp(&self, packageName: &str) -> HostResult<AppOperationData>;
    /// Advertise system operations independently from whole-device UI input.
    fn supports_app_management(&self) -> bool { false }
    fn screenshot_scope(&self) -> &'static str { "none" }
    async fn listInstalledApps(&self, includeSystemApps: bool) -> HostResult<AppListData>;
    async fn startApp(&self, packageName: &str) -> HostResult<AppOperationData>;
    async fn startAppWithActivity(&self, packageName: &str, activity: Option<&str>) -> HostResult<AppOperationData> {
        if activity.is_some() {
            return Err(HostError::new("Starting a specific activity is not supported by this host"));
        }
        self.startApp(packageName).await
    }
    async fn stopApp(&self, packageName: &str) -> HostResult<AppOperationData>;
    async fn getNotifications(&self, limit: i32, includeOngoing: bool) -> HostResult<NotificationData>;
    async fn getAppUsageTime(
        &self,
        packageName: &str,
        sinceHours: i32,
        limit: i32,
        includeSystemApps: bool,
    ) -> HostResult<AppUsageTimeResultData>;
    async fn getDeviceLocation(
        &self,
        timeout: i32,
        highAccuracy: bool,
        includeAddress: bool,
    ) -> HostResult<LocationData>;
    async fn getDeviceInfo(&self) -> HostResult<DeviceInfoData>;
    async fn captureScreenshot(&self) -> HostResult<String>;
    /// Publishes captured image bytes to the selected VFS destination without returning a native locator.
    async fn captureScreenshotTo(&self, _target: &dyn FileTarget) -> HostResult<()> {
        Err(HostError::new("Screenshot file export is not supported by this host"))
    }
    async fn recognizeText(
        &self,
        imagePath: &dyn FileSource,
        language: OCRLanguage,
        quality: OCRQuality,
    ) -> HostResult<String>;
}

/// Owns a sequential append handle for a file managed exclusively by its caller.
pub trait FileAppendHandle: Send {
    /// Returns the initial length plus completed appends; discard the handle after an append error.
    fn byteLength(&self) -> u64;
    /// Submits all bytes to the file system before returning, without retaining a user-space buffer.
    fn append(&mut self, content: &[u8]) -> HostResult<()>;
}

#[async_trait]
pub trait FileSystemHost: Send + Sync {
    fn envLabel(&self) -> &str;
    fn environmentDescriptor(&self) -> HostEnvironmentDescriptor;
    fn validatePath(&self, path: &str, paramName: &str) -> HostResult<()>;
    fn listFiles(&self, path: &str) -> HostResult<Vec<FileEntry>>;
    fn readFile(&self, path: &str) -> HostResult<String>;
    fn readFileWithLimit(&self, path: &str, maxBytes: usize) -> HostResult<String>;
    fn readFileBytes(&self, path: &str) -> HostResult<Vec<u8>>;
    /// Reads one bounded byte range without materializing the complete file.
    /// Streaming hosts must override this; unsupported hosts fail explicitly.
    fn readFileBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        let _ = (path, offset, length);
        Err(HostError::new(
            "File system host does not expose bounded range reads",
        ))
    }
    fn writeFile(&self, path: &str, content: &str, append: bool) -> HostResult<()>;
    fn writeFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()>;
    /// Opens an existing file for repeated appends, creating it when absent.
    /// Callers must drop the handle before truncating, moving or deleting the file.
    fn openAppendFile(&self, _path: &str) -> HostResult<Box<dyn FileAppendHandle>> {
        Err(HostError::new("File system host does not expose append handles"))
    }
    /// Appends bytes to a binary file, creating it when missing.
    /// Streaming hosts must override this; unsupported hosts fail explicitly.
    fn appendFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        let _ = (path, content);
        Err(HostError::new(
            "File system host does not expose binary appends",
        ))
    }
    fn deleteFile(&self, path: &str, recursive: bool) -> HostResult<()>;
    fn fileExists(&self, path: &str) -> HostResult<FileExistence>;
    fn moveFile(&self, source: &str, destination: &str) -> HostResult<()>;
    fn copyFile(&self, source: &str, destination: &str, recursive: bool) -> HostResult<()>;
    fn makeDirectory(&self, path: &str, createParents: bool) -> HostResult<()>;
    fn findFiles(&self, request: FindFilesRequest) -> HostResult<Vec<String>>;
    fn fileInfo(&self, path: &str) -> HostResult<FileInfo>;
    fn grepCode(&self, request: GrepCodeRequest) -> HostResult<GrepCodeResult>;
    fn zipFiles(&self, source: &str, destination: &str) -> HostResult<()>;
    fn unzipFiles(&self, source: &str, destination: &str) -> HostResult<()>;
    async fn openFile(&self, path: &str) -> HostResult<()>;
    async fn shareFile(&self, path: &str, title: &str) -> HostResult<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Download listeners detach on scope exit and notify once, including late subscriptions.
    #[test]
    fn download_cancellation_listener_lifecycle() {
        let control = HttpDownloadControl::new();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = calls.clone();
        let removed = control.onCancel(Arc::new(move || {
            count.fetch_add(100, Ordering::SeqCst);
        }));
        drop(removed);
        let count = calls.clone();
        let _active = control.onCancel(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        control.cancel();
        control.cancel();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let count = calls.clone();
        let _late = control.onCancel(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        }));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn installation_state_is_optional_for_legacy_results() {
        let legacy=serde_json::json!({"operationType":"install","packageName":"example","success":true,"details":"requested"});
        let data: AppOperationData = serde_json::from_value(legacy).unwrap();
        assert_eq!(data.installState, None);
        for state in [
            AppInstallState::PermissionRequired,
            AppInstallState::InstallerOpened,
            AppInstallState::RestartRequired,
            AppInstallState::Completed,
        ] {
            assert_eq!(serde_json::to_value(&state).unwrap(), state.as_str());
        }
    }

    /// Builds a sorted id set from borrowed string ids.
    fn idSet(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// Returns a sorted id set for descriptor capability ids.
    fn descriptorCapabilitySet(descriptor: &HostEnvironmentDescriptor) -> BTreeSet<String> {
        descriptor.capabilities.iter().cloned().collect()
    }

    /// Returns a sorted id set for descriptor structured capability ids.
    fn structuredCapabilitySet(descriptor: &HostEnvironmentDescriptor) -> BTreeSet<String> {
        descriptor
            .structuredCapabilities
            .iter()
            .map(|capability| capability.id.clone())
            .collect()
    }

    /// Verifies that OpenHarmony advertises the implemented non-terminal host capabilities.
    #[test]
    fn ohosDescriptorExposesImplementedHostCapabilities() {
        let descriptor = HostEnvironmentDescriptor::ohos();
        let actual = descriptorCapabilitySet(&descriptor);
        let expected = idSet(&[
            "fs.read",
            "fs.write",
            "fs.search",
            "fs.archive",
            "http.request",
            "web.visit",
            "os.open",
            "os.share",
            "terminal.pty",
            "audio.playback",
            "music.playback",
            "tts.synthesis",
            "tts.playback",
            "bluetooth.classic",
            "bluetooth.ble",
            "system.location",
            "system.notifications.read",
            "system.app_usage",
            "system.app.install",
            "system.app.uninstall",
            "system.settings",
            "runtime.process",
            "runtime.storage",
            "runtime.sqlite",
        ]);
        let missing: Vec<_> = expected.difference(&actual).cloned().collect();

        assert!(
            missing.is_empty(),
            "OpenHarmony host descriptor is missing capabilities: {missing:?}"
        );
    }

    /// Verifies that raw and structured OpenHarmony capabilities stay in sync.
    #[test]
    fn ohosStructuredCapabilitiesMatchDescriptorCapabilities() {
        let descriptor = HostEnvironmentDescriptor::ohos();
        let raw = descriptorCapabilitySet(&descriptor);
        let structured = structuredCapabilitySet(&descriptor);

        assert_eq!(raw, structured);
    }

    /// Verifies that Android assistant, privilege and accessibility choices remain optional.
    #[test]
    fn androidPrivilegeOnboardingRequirementsAreOptional() {
        let descriptor = HostEnvironmentDescriptor::android();
        for id in [
            "android.defaultAssistant",
            "android.shizuku",
            "android.root",
            "android.accessibility",
        ] {
            let requirement = descriptor
                .onboardingRequirements
                .iter()
                .find(|requirement| requirement.id == id)
                .unwrap_or_else(|| panic!("Android onboarding requirement is missing: {id}"));

            assert!(
                !requirement.isRequired,
                "Android onboarding requirement must be optional: {id}"
            );
        }
    }

    /// Verifies that OpenHarmony advertises its packaged offline OCR implementation.
    #[test]
    fn ohosDescriptorIncludesOfflineOcr() {
        let descriptor = HostEnvironmentDescriptor::ohos();
        assert!(descriptorCapabilitySet(&descriptor).contains("ocr.recognition"));
    }

    /// Verifies that OpenHarmony onboarding exposes required runtime permissions.
    #[test]
    fn ohosOnboardingRequirementsExposeRuntimePermissions() {
        let descriptor = HostEnvironmentDescriptor::ohos();
        let actual: BTreeSet<_> = descriptor
            .onboardingRequirements
            .iter()
            .map(|requirement| requirement.id.clone())
            .collect();
        let expected = idSet(&["ohos.location", "ohos.bluetooth"]);
        let missing: Vec<_> = expected.difference(&actual).cloned().collect();

        assert!(
            missing.is_empty(),
            "OpenHarmony onboarding requirements are missing ids: {missing:?}"
        );
    }

    /// Verifies the actual SDK payload survives validation and owner serialization.
    #[test]
    fn composeDslFilePickerMatchesSharedProtocol() {
        let cases: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/compose_file_picker.json"
        ))
        .expect("file-picker contract must be valid JSON");
        for case in cases["valid"].as_array().expect("valid cases") {
            let request = ComposeDslFilePickerRequest::fromValue(case["request"].clone())
                .expect("shared SDK file-picker request must be accepted");
            let owner = serde_json::to_value(&request).expect("owner request must serialize");
            assert_eq!(owner, case["ownerRequest"], "{}", case["name"]);
            let decoded: ComposeDslFilePickerRequest = serde_json::from_value(owner)
                .expect("serialized owner request must retain all fields");
            assert_eq!(decoded, request);
        }
        for case in cases["invalid"].as_array().expect("invalid cases") {
            assert!(
                ComposeDslFilePickerRequest::fromValue(case["request"].clone()).is_err(),
                "{}",
                case["name"]
            );
        }
    }

    /// Covers the strict Rust boundary used by AIToolHandler before Flutter sees any export.
    #[test]
    fn composeDslFileSavePreservesTextAndBinaryOwnerPayloads() {
        for content in [
            serde_json::json!({"content": "混音🌍\n"}),
            serde_json::json!({"content": ""}),
            serde_json::json!({"contentBase64": "UklGRgD/gA0K"}),
            serde_json::json!({"contentBase64": ""}),
        ] {
            let mut options = serde_json::json!({
                "suggestedName": "mix.wav", "mimeType": "audio/wav", "extensions": ["wav"]
            });
            options.as_object_mut().unwrap().extend(content.as_object().unwrap().clone());
            let payload = serde_json::json!({
                "routeInstanceId": "music-studio", "executionContextKey": "music-owner", "options": options
            });
            let request = ComposeDslFileSaveRequest::fromValue(payload.clone()).expect("valid export must reach owner");
            assert_eq!(serde_json::to_value(request).unwrap(), payload, "owner transport must preserve exact content representation");
        }
    }

    #[test]
    fn composeDslFileSaveRejectsInvalidRepresentationsAndPaths() {
        let base = serde_json::json!({
            "routeInstanceId": "music-studio", "executionContextKey": "music-owner",
            "options": {"suggestedName": "mix.wav", "mimeType": "audio/wav", "extensions": ["wav"]}
        });
        for content in [
            serde_json::json!({}),
            serde_json::json!({"content": "", "contentBase64": ""}),
            serde_json::json!({"content": 42}),
            serde_json::json!({"contentBase64": 42}),
            serde_json::json!({"contentBase64": null}),
            serde_json::json!({"content": "", "outputPath": "/unselected/mix.wav"}),
        ] {
            let mut payload = base.clone();
            payload["options"].as_object_mut().unwrap().extend(content.as_object().unwrap().clone());
            assert!(ComposeDslFileSaveRequest::fromValue(payload).is_err());
        }
        for (key, value) in [
            ("suggestedName", serde_json::json!("../mix.wav")),
            ("suggestedName", serde_json::json!("")),
            ("mimeType", serde_json::json!("")),
            ("extensions", serde_json::json!(["../wav"])),
        ] {
            let mut payload = base.clone();
            payload["options"]["contentBase64"] = serde_json::json!("");
            payload["options"][key] = value;
            assert!(ComposeDslFileSaveRequest::fromValue(payload).is_err());
        }
    }

    /// Verifies that omitted options produce the documented document selection request.
    #[test]
    fn composeDslFilePickerDefaultsToDocumentSelection() {
        let request = ComposeDslFilePickerRequest::parse(
            r#"{"executionContextKey":"compose-route","options":{}}"#,
        )
        .expect("default Compose DSL file-picker request must parse");

        assert_eq!(request.picker, ComposeDslFilePickerMode::Document);
        assert!(!request.allowMultiple);
    }

    /// Verifies that MIME filters reach the cross-platform owner without alteration.
    #[test]
    fn composeDslFilePickerPreservesMimeTypes() {
        let request = ComposeDslFilePickerRequest::parse(
            r#"{"executionContextKey":"compose-route","options":{"mimeTypes":["image/png"]}}"#,
        )
        .expect("MIME filters must parse");

        assert_eq!(request.mimeTypes, vec!["image/png"]);
    }

    /// Verifies that v1 image and directory modes retain their explicit selection source.
    #[test]
    fn composeDslFilePickerAcceptsImageAndDirectory() {
        for (token, expected) in [
            ("image", ComposeDslFilePickerMode::Image),
            ("directory", ComposeDslFilePickerMode::Directory),
        ] {
            let payload = format!(
                r#"{{"executionContextKey":"compose-route","options":{{"picker":"{token}"}}}}"#
            );
            let request = ComposeDslFilePickerRequest::parse(&payload).expect("mode must parse");
            assert_eq!(request.picker, expected);
        }
    }

    /// Verifies that visual-media requests retain their multi-selection flag.
    #[test]
    fn composeDslFilePickerAllowsMultipleVisualMedia() {
        let request = ComposeDslFilePickerRequest::parse(
            r#"{"executionContextKey":"compose-route","options":{"picker":"media","allowMultiple":true}}"#,
        )
        .expect("visual-media multi-selection must parse");

        assert_eq!(request.picker, ComposeDslFilePickerMode::Media);
        assert!(request.allowMultiple);
    }
}

pub mod ServiceDiscovery;
