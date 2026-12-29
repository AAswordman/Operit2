#![allow(non_snake_case)]

use std::env;
use std::sync::Arc;

use operit_host_api::{
    BrowserAutomationHost, BrowserAutomationRequest, BrowserAutomationResponse, HostError,
    HostResult, WebVisitHost, WebVisitRequest, WebVisitResult,
};

use crate::chromium_browser::{visit_with_chromium, ChromiumBrowserAutomationHost};

pub struct WindowsWebVisitHost;

impl WindowsWebVisitHost {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsWebVisitHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WebVisitHost for WindowsWebVisitHost {
    fn visitWeb(&self, request: WebVisitRequest) -> operit_host_api::HostOperationFuture<'_, WebVisitResult> {
        Box::pin(operit_host_native_common::runNativeBlockingOperation("web-visit", move || {
            visit_with_chromium(request, browser_candidates(), &[])
        }))
    }
}

pub struct WindowsBrowserAutomationHost(ChromiumBrowserAutomationHost);

impl WindowsBrowserAutomationHost {
    pub fn new() -> Self {
        Self(ChromiumBrowserAutomationHost::new(
            browser_candidates(),
            vec!["--disable-gpu".to_string()],
        ).with_background_moss_tabs().with_automatic_extension_tabs())
    }
}

impl Default for WindowsBrowserAutomationHost {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserAutomationHost for WindowsBrowserAutomationHost {
    fn begin_extension_pairing(&self) -> HostResult<String> {
        self.0.begin_extension_pairing()
    }

    fn begin_automatic_extension_pairing(&self) -> HostResult<String> {
        self.0.begin_automatic_extension_pairing()
    }

    fn executeBrowserTool(
        &self,
        request: BrowserAutomationRequest,
    ) -> operit_host_api::HostOperationFuture<'_, BrowserAutomationResponse> {
        self.0.executeBrowserTool(request)
    }
}

fn browser_candidates() -> Vec<String> {
    let mut candidates = Vec::new();
    if let Ok(path) = env::var("OPERIT_BROWSER_PATH") {
        if !path.trim().is_empty() {
            candidates.push(path);
        }
    }
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        candidates.push(std::path::PathBuf::from(local).join("Google/Chrome/Application/chrome.exe")
            .to_string_lossy().into_owned());
    }
    candidates.extend(
        [
            "chrome.exe",
            "C:/Program Files/Google/Chrome/Application/chrome.exe",
            "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
            "chromium.exe",
            "msedge.exe",
            "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
            "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
        ]
        .into_iter()
        .map(str::to_string),
    );
    candidates
}
