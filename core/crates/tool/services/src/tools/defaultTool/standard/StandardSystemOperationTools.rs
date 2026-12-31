use super::StandardUiTools::{host_failure, ui_failure};
use operit_plugin_sdk::js_sdk::ui::UICapabilities;
use std::sync::Arc;

use operit_host_api::{
    AppListData as HostAppListData, AppOperationData as HostAppOperationData,
    AppUsageTimeResultData as HostAppUsageTimeResultData, DeviceInfoData as HostDeviceInfoData,
    ClipboardHost, FileTarget, LocationData as HostLocationData, NotificationData as HostNotificationData,
    SystemNotificationActivation, SystemNotificationRequest, SystemOperationHost,
    SystemSettingData as HostSystemSettingData, ToastHost,
};

use operit_tools::tools::ToolResultDataClasses::{
    stringResultData, AppListData, AppOperationData, AppUsageTimeEntry, AppUsageTimeResultData,
    DeviceInfoResultData, JsonResultData, LocationData, Notification, NotificationData, SystemSettingData,
    ToolResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_vfs::VfsPath;
use operit_tools::files::FileToolRouting::{FileToolRouting, PreparedFileToolCall};
use operit_tools::ToolExecutionManager::{
    AITool, AsyncToolExecutor, ToolAccessSpec, ToolBoundary, ToolEffect,
    ToolInvocationContext, ToolInvocationFuture, ToolValidationResult,
};

#[derive(Clone)]
/// Defines built-in host system-operation tools.
pub struct StandardSystemOperationTools {
    pub systemOperationHost: Option<Arc<dyn SystemOperationHost>>,
    pub toastHost: Option<Arc<dyn ToastHost>>,
    pub clipboardHost: Option<Arc<dyn ClipboardHost>>,
    pub uiAutomationHost: Option<Arc<dyn operit_host_api::UiAutomation::UiAutomationHost>>,
    vfs: VisualFileSystem,
    fileRouting: FileToolRouting,
}

#[derive(Clone, Copy)]
/// Operations supported by the standard system-operation tool executor.
pub enum SystemOperationToolOperation {
    Toast,
    SetClipboardText,
    SendNotification,
    ModifySystemSetting,
    GetSystemSetting,
    UninstallApp,
    ListInstalledApps,
    StartApp,
    StopApp,
    GetNotifications,
    GetAppUsageTime,
    GetDeviceLocation,
    GetDeviceInfo,
    UiCapabilities,
    CaptureScreenshot,
}

#[derive(Clone)]
/// Dispatches system-operation tool calls through the host bridge.
pub struct SystemOperationToolExecutor {
    pub tools: StandardSystemOperationTools,
    pub operation: SystemOperationToolOperation,
}

/// Executes package installation with the common asynchronous file routing contract.
pub struct InstallAppToolExecutor {
    pub tools: StandardSystemOperationTools,
}

impl StandardSystemOperationTools {
    /// Binds system operations to their host capabilities and shared VFS routing.
    pub(crate) fn new(
        systemOperationHost: Option<Arc<dyn SystemOperationHost>>,
        toastHost: Option<Arc<dyn ToastHost>>,
        clipboardHost: Option<Arc<dyn ClipboardHost>>,
        uiAutomationHost: Option<Arc<dyn operit_host_api::UiAutomation::UiAutomationHost>>,
        vfs: VisualFileSystem,
        fileRouting: FileToolRouting,
    ) -> Self {
        Self {
            systemOperationHost,
            toastHost,
            clipboardHost,
            uiAutomationHost,
            vfs,
            fileRouting,
        }
    }

    #[allow(non_snake_case)]
    /// Shows a host toast message.
    pub fn toast(&self, tool: &AITool) -> ToolResult {
        let message = parameterValue(tool, "message");
        if message.is_empty() {
            return toolError(tool, "Must provide message parameter".to_string());
        }
        match self.toastHost().and_then(|host| host.toast(&message)) {
            Ok(()) => toolSuccess(tool, "OK".to_string()),
            Err(error) => toolError(tool, format!("Toast failed: {}", error.message)),
        }
    }

    #[allow(non_snake_case)]
    /// Writes text to the system clipboard.
    pub async fn setClipboardText(&self, tool: &AITool) -> ToolResult {
        let text = parameterValue(tool, "text");
        if text.is_empty() {
            return toolError(tool, "Must provide text parameter".to_string());
        }
        let result = match self.clipboardHost() {
            Ok(host) => host.setClipboardText(&text).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(stored) => toolSuccess(tool, stored),
            Err(error) => toolError(tool, format!("Clipboard write failed: {}", error.message)),
        }
    }

    #[allow(non_snake_case)]
    /// Sends a host notification.
    pub async fn sendNotification(&self, tool: &AITool) -> ToolResult {
        let title = optionalParameterValue(tool, "title")
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "Notification".to_string());
        let message = parameterValue(tool, "message");
        if message.is_empty() {
            return toolError(tool, "Must provide message parameter".to_string());
        }
        let result = match self.host() {
            Ok(host) => host.sendNotification(SystemNotificationRequest {
                title,
                message,
                activation: SystemNotificationActivation::OpenApplication,
            }).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(()) => toolSuccess(tool, "OK".to_string()),
            Err(error) => toolError(
                tool,
                format!("Failed to send notification: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Modifies a host system setting.
    pub async fn modifySystemSetting(&self, tool: &AITool) -> ToolResult {
        let setting = parameterValue(tool, "setting");
        let value = parameterValue(tool, "value");
        let namespace =
            optionalParameterValue(tool, "namespace").unwrap_or_else(|| "system".to_string());
        if setting.is_empty() || value.is_empty() {
            return toolError(
                tool,
                "Must provide setting and value parameters".to_string(),
            );
        }
        if !isValidNamespace(&namespace) {
            return toolError(
                tool,
                "Namespace must be one of: system, secure, global".to_string(),
            );
        }
        match async { self.host()?.modifySystemSetting(&namespace, &setting, &value).await }.await
        {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::SystemSettingData(systemSettingData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error modifying system settings: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Reads a host system setting.
    pub async fn getSystemSetting(&self, tool: &AITool) -> ToolResult {
        let setting = parameterValue(tool, "setting");
        let namespace =
            optionalParameterValue(tool, "namespace").unwrap_or_else(|| "system".to_string());
        if setting.is_empty() {
            return toolError(tool, "Must provide setting parameter".to_string());
        }
        if !isValidNamespace(&namespace) {
            return toolError(
                tool,
                "Namespace must be one of: system, secure, global".to_string(),
            );
        }
        match async { self.host()?.getSystemSetting(&namespace, &setting).await }.await
        {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::SystemSettingData(systemSettingData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error getting system settings: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Resolves a package's file directory and device before invoking the selected host.
    pub async fn installApp(&self, tool: &AITool) -> ToolResult {
        let packagePath = parameterValue(tool, "path");
        if packagePath.is_empty() {
            return toolError(tool, "Must provide installer file path".to_string());
        }
        let tool = &match self.fileRouting.prepare(tool, &["path"]) {
            Ok(PreparedFileToolCall::Local(call)) => call,
            Ok(PreparedFileToolCall::Remote {
                call, nodeId, typedPath, nodePrefix,
            }) => {
                return self.fileRouting
                    .dispatchRemote(call, nodeId, &typedPath, &nodePrefix)
                    .await;
            }
            Err(error) => return toolError(tool, error),
        };
        let result = async {
            let source = self.vfs.file(&parameterValue(tool, "path"))?;
            self.host().map_err(|error| error.message)?
                .installApp(&source, operit_host_api::AppInstallTiming::Immediate).await
                .map_err(|error| error.message)
        }.await;
        match result {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::AppOperationData(appOperationData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error requesting app installation: {}", error),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Requests host uninstallation of an application package.
    pub async fn uninstallApp(&self, tool: &AITool) -> ToolResult {
        let packageName = parameterValue(tool, "package_name");
        if packageName.is_empty() {
            return toolError(tool, "Must provide package_name parameter".to_string());
        }
        if parseBoolean(optionalParameterValue(tool, "keep_data").as_deref()) {
            return toolError(tool, "This host contract cannot guarantee keep_data. Use the platform/vendor uninstaller's data retention option.".to_string());
        }
        match async { self.host()?.uninstallApp(&packageName).await }.await {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::AppOperationData(appOperationData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error requesting app uninstallation: {}", error.message),
            ),
        }
    }

    async fn ui_capabilities(&self, tool: &AITool) -> ToolResult {
        if !tool.parameters.is_empty() { return ui_failure(&tool.name, "ui_capabilities accepts no arguments".into()); }
        let host = self.uiAutomationHost.as_deref();
        let system = self.systemOperationHost.as_deref();
        let apps = system.is_some_and(|h| h.supports_app_management());
        let keys = match host {
            Some(h) => h.surface_capabilities().await.map(|c| c.system_keys).unwrap_or_default(),
            None => Vec::new(),
        };
        let capabilities = UICapabilities {
            windows: host.is_some(),
            input: host.is_some(),
            window_targeting: host.is_some_and(|h| h.supports_window_targeting()),
            list_apps: apps,
            launch_app: apps,
            supported_keys: keys,
            screenshot: if host.is_some() { "display" } else { system.map_or("none", |h| h.screenshot_scope()) }.into(),
        };
        toolSuccessData(tool, ToolResultData::JsonResultData(JsonResultData {
            value: serde_json::json!(capabilities),
        }))
    }

    #[allow(non_snake_case)]
    /// Lists applications installed on the host.
    pub async fn listInstalledApps(&self, tool: &AITool) -> ToolResult {
        if self.systemOperationHost.as_ref().is_none_or(|host| !host.supports_app_management()) {
            return ui_failure(&tool.name, "UI_UNSUPPORTED: Application discovery unavailable".into());
        }
        let includeSystemApps =
            parseBoolean(optionalParameterValue(tool, "include_system_apps").as_deref());
        match async { self.host()?.listInstalledApps(includeSystemApps).await }.await
        {
            Ok(data) => toolSuccessData(tool, ToolResultData::AppListData(appListData(data))),
            Err(error) => ui_failure(&tool.name, host_failure(&tool.name, error)),
        }
    }

    #[allow(non_snake_case)]
    /// Starts an installed application through the host.
    pub async fn startApp(&self, tool: &AITool) -> ToolResult {
        let packageName = parameterValue(tool, "package_name");
        if packageName.is_empty() {
            return toolError(tool, "Must provide package_name parameter".to_string());
        }
        if self.systemOperationHost.as_ref().is_none_or(|host| !host.supports_app_management()) {
            return ui_failure(&tool.name, "UI_UNSUPPORTED: Application launch unavailable".into());
        }
        let activity = optionalParameterValue(tool, "activity");
        match async {
            self.host()?.startAppWithActivity(
                &packageName,
                activity.as_deref().filter(|value| !value.is_empty()),
            ).await
        }.await {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::AppOperationData(appOperationData(data)),
            ),
            Err(error) => ui_failure(&tool.name, host_failure(&tool.name, error)),
        }
    }

    #[allow(non_snake_case)]
    /// Stops a running application through the host.
    pub async fn stopApp(&self, tool: &AITool) -> ToolResult {
        let packageName = parameterValue(tool, "package_name");
        if packageName.is_empty() {
            return toolError(tool, "Must provide package_name parameter".to_string());
        }
        match async { self.host()?.stopApp(&packageName).await }.await {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::AppOperationData(appOperationData(data)),
            ),
            Err(error) => toolError(tool, format!("Error stopping app: {}", error.message)),
        }
    }

    #[allow(non_snake_case)]
    /// Reads notifications visible to the host bridge.
    pub async fn getNotifications(&self, tool: &AITool) -> ToolResult {
        let limit = optionalParameterValue(tool, "limit")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(10);
        let includeOngoing =
            parseBoolean(optionalParameterValue(tool, "include_ongoing").as_deref());
        match async { self.host()?.getNotifications(limit, includeOngoing).await }.await
        {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::NotificationData(notificationData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error getting notifications: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Reads app usage time from the host.
    pub async fn getAppUsageTime(&self, tool: &AITool) -> ToolResult {
        let packageName = parameterValue(tool, "package_name");
        let sinceHours = optionalParameterValue(tool, "since_hours")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(24);
        let limit = optionalParameterValue(tool, "limit")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(20);
        let includeSystemApps =
            parseBoolean(optionalParameterValue(tool, "include_system_apps").as_deref());
        if sinceHours <= 0 {
            return toolError(tool, "since_hours must be greater than 0".to_string());
        }
        if limit <= 0 {
            return toolError(tool, "limit must be greater than 0".to_string());
        }
        match async { self.host()?.getAppUsageTime(&packageName, sinceHours, limit, includeSystemApps).await }.await {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::AppUsageTimeResultData(appUsageTimeResultData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error getting app usage time: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Reads current device location from the host.
    pub async fn getDeviceLocation(&self, tool: &AITool) -> ToolResult {
        let timeout = optionalParameterValue(tool, "timeout")
            .and_then(|value| value.parse::<i32>().ok())
            .unwrap_or(10);
        let highAccuracy = parseBoolean(optionalParameterValue(tool, "high_accuracy").as_deref());
        let includeAddress = optionalParameterValue(tool, "include_address")
            .map(|value| parseBoolean(Some(&value)))
            .unwrap_or(true);
        match async { self.host()?.getDeviceLocation(timeout, highAccuracy, includeAddress).await }.await
        {
            Ok(data) => toolSuccessData(tool, ToolResultData::LocationData(locationData(data))),
            Err(error) => toolError(
                tool,
                format!("Error getting location information: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Reads host device information.
    pub async fn getDeviceInfo(&self, tool: &AITool) -> ToolResult {
        match async { self.host()?.getDeviceInfo().await }.await {
            Ok(data) => toolSuccessData(
                tool,
                ToolResultData::DeviceInfoResultData(deviceInfoData(data)),
            ),
            Err(error) => toolError(
                tool,
                format!("Error retrieving device info: {}", error.message),
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Captures a screenshot through the host bridge.
    pub async fn captureScreenshot(&self, tool: &AITool) -> ToolResult {
        let window = optionalParameterValue(tool, "window_id");
        if tool.parameters.len() > 1 || window.as_deref() == Some("") || tool.parameters.iter().any(|p| p.name != "window_id") {
            return ui_failure(&tool.name, "Expected only an optional nonempty window_id".into());
        }
        if self.uiAutomationHost.is_none() && (window.is_some() || self.systemOperationHost.as_ref().is_none_or(|h| h.screenshot_scope() == "none")) {
            return ui_failure(&tool.name, "UI_UNSUPPORTED: Screenshot target unavailable on this host".into());
        }
        let capture: operit_host_api::HostResult<String> = async {
            let parent = "/operitapp/data/temp/clean_on_exit/screenshots";
            self.vfs.makeDirectory(parent, true).map_err(operit_host_api::HostError::new)?;
            let path = format!("{parent}/{}.png", uuid::Uuid::new_v4());
            let target = self.vfs.file(&path).map_err(operit_host_api::HostError::new)?;
            match self.uiAutomationHost.as_deref() {
                Some(host) => target.writeBytes(&host.capture_screenshot_on(window.as_deref()).await?)?,
                None => self.host()?.captureScreenshotTo(&target).await?,
            }
            Ok(path)
        }.await;
        match capture {
            Ok(path) => toolSuccess(tool, path),
            Err(error) => ui_failure(&tool.name, host_failure(&tool.name, error)),
        }
    }

    fn host(&self) -> Result<&dyn SystemOperationHost, operit_host_api::HostError> {
        self.systemOperationHost.as_deref().ok_or_else(|| {
            operit_host_api::HostError::new(
                "SystemOperationHost is not registered for this runtime.",
            )
        })
    }

    /// Returns the frontend toast host registered for this runtime.
    fn toastHost(&self) -> Result<&dyn ToastHost, operit_host_api::HostError> {
        self.toastHost.as_deref().ok_or_else(|| {
            operit_host_api::HostError::new("ToastHost is not registered for this runtime.")
        })
    }

    /// Returns the clipboard host registered for this runtime.
    fn clipboardHost(&self) -> Result<&dyn ClipboardHost, operit_host_api::HostError> {
        self.clipboardHost.as_deref().ok_or_else(|| {
            operit_host_api::HostError::new("ClipboardHost is not registered for this runtime.")
        })
    }
}

impl AsyncToolExecutor for InstallAppToolExecutor {
    /// Requires an installer path before scheduling or dispatching installation.
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        let valid = !parameterValue(tool, "path").trim().is_empty();
        ToolValidationResult {
            valid,
            errorMessage: if valid {
                String::new()
            } else {
                "path is required.".into()
            },
        }
    }

    /// Retains host-installation approval independently of the package's file location.
    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: ToolEffect::WRITE,
            boundary: ToolBoundary::None,
        })
    }

    /// Preserves the caller's directory while native package APIs use Host blocking capacity.
    fn invokeAndStreamAsync<'a>(
        &'a self,
        tool: &'a AITool,
        context: &'a ToolInvocationContext,
    ) -> ToolInvocationFuture<'a> {
        let tools = self.tools.clone();
        let request = tool.clone();
        let context = context.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let scheduled = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeBlockingAsyncTask(
                "install-app-tool-invocation",
                Box::new(move || {
                    Box::pin(async move {
                        let result = context.scope(tools.installApp(&request)).await;
                        let _ = sender.send(vec![result]);
                    })
                }),
            );
        Box::pin(async move {
            match scheduled {
                Err(error) => vec![toolError(
                    tool,
                    format!("Install tool scheduling failed: {error}"),
                )],
                Ok(()) => match receiver.await {
                    Ok(results) => results,
                    Err(error) => vec![toolError(
                        tool,
                        format!("Install tool execution ended: {error}"),
                    )],
                },
            }
        })
    }
}

impl AsyncToolExecutor for SystemOperationToolExecutor {
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        validateSystemOperationTool(self.operation, tool)
    }

    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        let effect = match self.operation {
            SystemOperationToolOperation::GetSystemSetting
            | SystemOperationToolOperation::ListInstalledApps
            | SystemOperationToolOperation::GetNotifications
            | SystemOperationToolOperation::GetAppUsageTime
            | SystemOperationToolOperation::GetDeviceLocation
            | SystemOperationToolOperation::UiCapabilities
            | SystemOperationToolOperation::GetDeviceInfo => ToolEffect::READ,
            SystemOperationToolOperation::Toast
            | SystemOperationToolOperation::SetClipboardText
            | SystemOperationToolOperation::SendNotification
            | SystemOperationToolOperation::ModifySystemSetting
            | SystemOperationToolOperation::UninstallApp
            | SystemOperationToolOperation::StartApp
            | SystemOperationToolOperation::StopApp
            | SystemOperationToolOperation::CaptureScreenshot => ToolEffect::WRITE,
        };
        Ok(ToolAccessSpec {
            effect,
            boundary: ToolBoundary::None,
        })
    }

    /// Executes an independent request through the owning resource services.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, _: &'a ToolInvocationContext) -> ToolInvocationFuture<'a> {
        Box::pin(async move {
            let result = match self.operation {
                SystemOperationToolOperation::Toast => self.tools.toast(tool),
                SystemOperationToolOperation::SetClipboardText => self.tools.setClipboardText(tool).await,
                SystemOperationToolOperation::SendNotification => self.tools.sendNotification(tool).await,
                SystemOperationToolOperation::ModifySystemSetting => {
                    self.tools.modifySystemSetting(tool).await
                }
                SystemOperationToolOperation::GetSystemSetting => self.tools.getSystemSetting(tool).await,
                SystemOperationToolOperation::UninstallApp => self.tools.uninstallApp(tool).await,
                SystemOperationToolOperation::ListInstalledApps => self.tools.listInstalledApps(tool).await,
                SystemOperationToolOperation::StartApp => self.tools.startApp(tool).await,
                SystemOperationToolOperation::StopApp => self.tools.stopApp(tool).await,
                SystemOperationToolOperation::GetNotifications => self.tools.getNotifications(tool).await,
                SystemOperationToolOperation::GetAppUsageTime => self.tools.getAppUsageTime(tool).await,
                SystemOperationToolOperation::GetDeviceLocation => self.tools.getDeviceLocation(tool).await,
                SystemOperationToolOperation::GetDeviceInfo => self.tools.getDeviceInfo(tool).await,
                SystemOperationToolOperation::UiCapabilities => self.tools.ui_capabilities(tool).await,
                SystemOperationToolOperation::CaptureScreenshot => self.tools.captureScreenshot(tool).await,
            };
            vec![result]
        })
    }
}

#[allow(non_snake_case)]
fn validateSystemOperationTool(
    operation: SystemOperationToolOperation,
    tool: &AITool,
) -> ToolValidationResult {
    let invalid = |message: &str| ToolValidationResult {
        valid: false,
        errorMessage: message.to_string(),
    };
    match operation {
        SystemOperationToolOperation::Toast => {
            if parameterValue(tool, "message").is_empty() {
                return invalid("message is required.");
            }
        }
        SystemOperationToolOperation::SetClipboardText => {
            if parameterValue(tool, "text").is_empty() {
                return invalid("text is required.");
            }
        }
        SystemOperationToolOperation::SendNotification => {
            if parameterValue(tool, "message").is_empty() {
                return invalid("message is required.");
            }
        }
        SystemOperationToolOperation::ModifySystemSetting => {
            if parameterValue(tool, "setting").is_empty()
                || parameterValue(tool, "value").is_empty()
            {
                return invalid("setting and value are required.");
            }
        }
        SystemOperationToolOperation::GetSystemSetting => {
            if parameterValue(tool, "setting").is_empty() {
                return invalid("setting is required.");
            }
        }
        SystemOperationToolOperation::UninstallApp
        | SystemOperationToolOperation::StopApp => {
            if parameterValue(tool, "package_name").is_empty() {
                return invalid("package_name is required.");
            }
        }
        SystemOperationToolOperation::GetAppUsageTime => {
            if optionalParameterValue(tool, "since_hours")
                .as_deref()
                .is_some_and(|value| value.parse::<i32>().is_err())
            {
                return invalid("since_hours must be an integer.");
            }
            if optionalParameterValue(tool, "limit")
                .as_deref()
                .is_some_and(|value| value.parse::<i32>().is_err())
            {
                return invalid("limit must be an integer.");
            }
        }
        SystemOperationToolOperation::GetNotifications => {
            if optionalParameterValue(tool, "limit")
                .as_deref()
                .is_some_and(|value| value.parse::<i32>().is_err())
            {
                return invalid("limit must be an integer.");
            }
        }
        SystemOperationToolOperation::GetDeviceLocation => {
            if optionalParameterValue(tool, "timeout")
                .as_deref()
                .is_some_and(|value| value.parse::<i32>().is_err())
            {
                return invalid("timeout must be an integer.");
            }
        }
        SystemOperationToolOperation::ListInstalledApps
        | SystemOperationToolOperation::GetDeviceInfo
        | SystemOperationToolOperation::UiCapabilities
        | SystemOperationToolOperation::StartApp
        | SystemOperationToolOperation::CaptureScreenshot => {}
    }
    ToolValidationResult {
        valid: true,
        errorMessage: String::new(),
    }
}

fn parameterValue(tool: &AITool, name: &str) -> String {
    optionalParameterValue(tool, name).unwrap_or_default()
}

fn optionalParameterValue(tool: &AITool, name: &str) -> Option<String> {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.trim().to_string())
}

#[allow(non_snake_case)]
fn isValidNamespace(namespace: &str) -> bool {
    matches!(namespace, "system" | "secure" | "global")
}

#[allow(non_snake_case)]
fn parseBoolean(raw: Option<&str>) -> bool {
    matches!(
        raw.map(|value| value.trim().to_lowercase()),
        Some(value) if value == "true" || value == "1" || value == "yes" || value == "y" || value == "on"
    )
}

#[allow(non_snake_case)]
fn toolSuccess(tool: &AITool, result: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: stringResultData(result),
        error: None,
    }
}

#[allow(non_snake_case)]
fn toolSuccessData(tool: &AITool, data: ToolResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: data,
        error: None,
    }
}

#[allow(non_snake_case)]
fn toolError(tool: &AITool, error: String) -> ToolResult {
    if matches!(tool.name.as_str(), "capture_screenshot" | "start_app" | "list_installed_apps") {
        return super::StandardUiTools::ui_failure(&tool.name, error);
    }
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: stringResultData(""),
        error: Some(error),
    }
}

#[allow(non_snake_case)]
fn systemSettingData(data: HostSystemSettingData) -> SystemSettingData {
    SystemSettingData {
        namespace: data.namespace,
        setting: data.setting,
        value: data.value,
    }
}

#[allow(non_snake_case)]
fn appOperationData(data: HostAppOperationData) -> AppOperationData {
    AppOperationData {
        installState: data.installState.map(|state| state.as_str().to_string()),
        operationType: data.operationType,
        packageName: data.packageName,
        success: data.success,
        details: data.details,
    }
}

#[allow(non_snake_case)]
fn appListData(data: HostAppListData) -> AppListData {
    AppListData {
        includesSystemApps: data.includesSystemApps,
        packages: data.packages,
    }
}

#[allow(non_snake_case)]
fn notificationData(data: HostNotificationData) -> NotificationData {
    NotificationData {
        notifications: data
            .notifications
            .into_iter()
            .map(|notification| Notification {
                packageName: notification.packageName,
                text: notification.text,
                timestamp: notification.timestamp,
            })
            .collect(),
        timestamp: data.timestamp,
    }
}

#[allow(non_snake_case)]
fn appUsageTimeResultData(data: HostAppUsageTimeResultData) -> AppUsageTimeResultData {
    AppUsageTimeResultData {
        startTime: data.startTime,
        endTime: data.endTime,
        sinceHours: data.sinceHours,
        requestedPackageName: data.requestedPackageName,
        includesSystemApps: data.includesSystemApps,
        totalEntries: data.totalEntries,
        entries: data
            .entries
            .into_iter()
            .map(|entry| AppUsageTimeEntry {
                packageName: entry.packageName,
                appName: entry.appName,
                totalForegroundTimeMs: entry.totalForegroundTimeMs,
                lastTimeUsed: entry.lastTimeUsed,
                isSystemApp: entry.isSystemApp,
            })
            .collect(),
    }
}

#[allow(non_snake_case)]
fn locationData(data: HostLocationData) -> LocationData {
    LocationData {
        latitude: data.latitude,
        longitude: data.longitude,
        accuracy: data.accuracy,
        provider: data.provider,
        timestamp: data.timestamp,
        rawData: data.rawData,
        address: data.address,
        city: data.city,
        province: data.province,
        country: data.country,
    }
}

#[allow(non_snake_case)]
fn deviceInfoData(data: HostDeviceInfoData) -> DeviceInfoResultData {
    DeviceInfoResultData {
        deviceId: data.deviceId,
        model: data.model,
        manufacturer: data.manufacturer,
        androidVersion: data.androidVersion,
        sdkVersion: data.sdkVersion,
        screenResolution: data.screenResolution,
        screenDensity: data.screenDensity,
        totalMemory: data.totalMemory,
        availableMemory: data.availableMemory,
        totalStorage: data.totalStorage,
        availableStorage: data.availableStorage,
        batteryLevel: data.batteryLevel,
        batteryCharging: data.batteryCharging,
        cpuInfo: data.cpuInfo,
        networkType: data.networkType,
        additionalInfo: data.additionalInfo,
    }
}

#[allow(non_snake_case)]
fn systemSettingDataToString(data: &SystemSettingData) -> String {
    format!(
        "Current value of {}.{}: {}",
        data.namespace, data.setting, data.value
    )
}

#[allow(non_snake_case)]
fn appOperationDataToString(data: &AppOperationData) -> String {
    match data.operationType.as_str() {
        "install" => format!(
            "App installation request: {} {}",
            data.packageName, data.details
        ),
        "uninstall" => format!(
            "Successfully uninstalled app: {} {}",
            data.packageName, data.details
        ),
        "start" => format!(
            "Successfully started app: {} {}",
            data.packageName, data.details
        ),
        "stop" => format!(
            "Successfully stopped app: {} {}",
            data.packageName, data.details
        ),
        _ => data.details.clone(),
    }
}

#[allow(non_snake_case)]
fn appListDataToString(data: &AppListData) -> String {
    let appType = if data.includesSystemApps {
        "All Apps"
    } else {
        "Third-Party Apps"
    };
    format!("Installed {appType} List:\n{}", data.packages.join("\n"))
}

#[allow(non_snake_case)]
fn notificationDataToString(data: &NotificationData) -> String {
    let mut text = format!(
        "Device Notifications ({} total):\n",
        data.notifications.len()
    );
    for (index, notification) in data.notifications.iter().enumerate() {
        text.push_str(&format!(
            "{}. Package: {}\n",
            index + 1,
            notification.packageName
        ));
        text.push_str(&format!("   Content: {}\n\n", notification.text));
    }
    if data.notifications.is_empty() {
        text.push_str("No notifications\n");
    }
    text
}

#[allow(non_snake_case)]
fn appUsageTimeResultDataToString(data: &AppUsageTimeResultData) -> String {
    let mut header = format!("App usage time (last {}h)", data.sinceHours);
    if let Some(packageName) = data
        .requestedPackageName
        .as_ref()
        .filter(|value| !value.is_empty())
    {
        header.push_str(&format!(" for {packageName}"));
    }
    if data.entries.is_empty() {
        return format!("{header}\nNo app usage found in the selected time window.");
    }
    let lines = data
        .entries
        .iter()
        .map(|entry| {
            format!(
                "- {} ({}): {}",
                entry.appName,
                entry.packageName,
                formatDuration(entry.totalForegroundTimeMs)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{header}\n{lines}")
}

#[allow(non_snake_case)]
fn formatDuration(durationMs: i64) -> String {
    if durationMs <= 0 {
        return "0s".to_string();
    }
    let totalSeconds = durationMs / 1000;
    let hours = totalSeconds / 3600;
    let minutes = (totalSeconds % 3600) / 60;
    let seconds = totalSeconds % 60;
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if minutes > 0 {
        parts.push(format!("{minutes}m"));
    }
    if seconds > 0 || parts.is_empty() {
        parts.push(format!("{seconds}s"));
    }
    parts.join(" ")
}

#[allow(non_snake_case)]
fn locationDataToString(data: &LocationData) -> String {
    let mut text = String::new();
    text.push_str("Device Location Information:\n");
    text.push_str(&format!("Longitude: {}\n", data.longitude));
    text.push_str(&format!("Latitude: {}\n", data.latitude));
    text.push_str(&format!("Accuracy: {} meters\n", data.accuracy));
    text.push_str(&format!("Provider: {}\n", data.provider));
    text.push_str(&format!("Timestamp: {}\n", data.timestamp));
    if !data.address.is_empty() {
        text.push_str(&format!("Address: {}\n", data.address));
    }
    if !data.city.is_empty() {
        text.push_str(&format!("City: {}\n", data.city));
    }
    if !data.province.is_empty() {
        text.push_str(&format!("Province/State: {}\n", data.province));
    }
    if !data.country.is_empty() {
        text.push_str(&format!("Country: {}\n", data.country));
    }
    text
}

#[allow(non_snake_case)]
fn deviceInfoDataToString(data: &DeviceInfoResultData) -> String {
    let mut text = String::new();
    text.push_str("Device Information:\n");
    text.push_str(&format!("Device ID: {}\n", data.deviceId));
    text.push_str(&format!("Model: {}\n", data.model));
    text.push_str(&format!("Manufacturer: {}\n", data.manufacturer));
    text.push_str(&format!("Android Version: {}\n", data.androidVersion));
    text.push_str(&format!("SDK Version: {}\n", data.sdkVersion));
    text.push_str(&format!("Screen Resolution: {}\n", data.screenResolution));
    text.push_str(&format!("Screen Density: {}\n", data.screenDensity));
    text.push_str(&format!("Total Memory: {}\n", data.totalMemory));
    text.push_str(&format!("Available Memory: {}\n", data.availableMemory));
    text.push_str(&format!("Total Storage: {}\n", data.totalStorage));
    text.push_str(&format!("Available Storage: {}\n", data.availableStorage));
    if (0..=100).contains(&data.batteryLevel) {
        text.push_str(&format!("Battery Level: {}%\n", data.batteryLevel));
        text.push_str(&format!("Battery Charging: {}\n", data.batteryCharging));
    } else {
        text.push_str("Battery: unavailable\n");
    }
    text.push_str(&format!("CPU Info: {}\n", data.cpuInfo));
    text.push_str(&format!("Network Type: {}\n", data.networkType));
    if !data.additionalInfo.is_empty() {
        text.push_str("Additional Info:\n");
        for (key, value) in &data.additionalInfo {
            text.push_str(&format!("- {}: {}\n", key, value));
        }
    }
    text
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "StandardSystemOperationToolsTests.rs"]
mod tests;
