#![allow(non_snake_case)]

use std::env;
use std::path::PathBuf;
use std::sync::Arc;

use operit_host_api::{
    BrowserAutomationHost, BrowserAutomationRequest, BrowserAutomationResponse, HostError,
    HostResult, WebVisitHost, WebVisitRequest, WebVisitResult,
};

use crate::chromium_browser::{visit_with_chromium, BrowserActivity, ChromiumBrowserAutomationHost};

pub struct LinuxWebVisitHost;

impl LinuxWebVisitHost {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LinuxWebVisitHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WebVisitHost for LinuxWebVisitHost {
    fn visitWeb(&self, request: WebVisitRequest) -> operit_host_api::HostOperationFuture<'_, WebVisitResult> {
        Box::pin(operit_host_native_common::runNativeBlockingOperation("web-visit", move || {
            visit_with_chromium(
                request,
                browser_candidates(),
                &["--disable-dev-shm-usage"],
            )
        }))
    }
}

pub struct LinuxBrowserAutomationHost(ChromiumBrowserAutomationHost);

impl LinuxBrowserAutomationHost {
    pub fn new() -> Self {
        let args = browser_arguments(
            env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()),
            env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty()),
        );
        Self(ChromiumBrowserAutomationHost::new(browser_candidates(), args))
    }

    pub fn for_runtime(root: &std::path::Path) -> Self {
        let profile = match env::var_os("OPERIT_BROWSER_PROFILE") {
            Some(value) => PathBuf::from(value),
            None => root.join("moss").join("browser-profile"),
        };
        Self(Self::new().0.with_persistent_profile(profile))
    }

    pub fn activity(&self) -> BrowserActivity {
        self.0.activity()
    }
}

fn browser_arguments(x11: bool, wayland: bool) -> Vec<String> {
    let mut args = vec!["--disable-dev-shm-usage".into(), "--disable-background-mode".into()];
    if x11 && !wayland {
        args.push("--ozone-platform=x11".into());
        args.push("--start-maximized".into());
    } else if !x11 && !wayland {
        args.push("--headless".into());
    }
    args
}

#[cfg(test)]
#[test]
fn virtual_desktop_launch_preserves_the_x11_renderer_and_sandbox() {
    let args = browser_arguments(true, false);
    assert!(args.iter().any(|arg| arg == "--ozone-platform=x11"));
    assert!(args.iter().all(|arg| !matches!(arg.as_str(), "--disable-gpu" | "--no-sandbox" | "--headless")));
    assert!(browser_arguments(false, false).iter().any(|arg| arg == "--headless"));
    assert!(browser_arguments(true, true).iter().all(|arg| !arg.starts_with("--ozone-platform")));
}

impl Default for LinuxBrowserAutomationHost {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserAutomationHost for LinuxBrowserAutomationHost {
    fn begin_extension_pairing(&self) -> HostResult<String> {
        self.0.begin_extension_pairing()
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
            return vec![path];
        }
    }
    candidates.extend(
        [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
        ]
        .into_iter()
        .map(str::to_string),
    );
    candidates
}
