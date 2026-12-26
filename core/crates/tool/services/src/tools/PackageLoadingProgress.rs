use std::sync::Arc;

use arc_swap::ArcSwapOption;

use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_store::PreferencesDataStore::{mutableStateFlow, MutableStateFlow, StateFlow};
use operit_util::AppLogger::AppLogger;
use serde::{Deserialize, Serialize};

pub const PLUGIN_LOAD_STATUS_WAITING: &str = "waiting";
pub const PLUGIN_LOAD_STATUS_LOADING: &str = "loading";
pub const PLUGIN_LOAD_STATUS_SUCCESS: &str = "success";
pub const PLUGIN_LOAD_STATUS_FAILED: &str = "failed";

pub const PLUGIN_LOAD_KIND_PACKAGE: &str = "package";
pub const PLUGIN_LOAD_KIND_PLUGIN: &str = "plugin";
pub const PLUGIN_LOAD_KIND_MCP: &str = "mcp";

#[derive(Clone, PartialEq)]
struct PluginLoadingSessionState {
    generation: u64,
    active: bool,
}

#[derive(Clone, PartialEq)]
struct LoadingOverlay {
    session: PluginLoadingSessionState,
    progress: PluginLoadingProgress,
}

static LOADING_OVERLAY: ArcSwapOption<MutableStateFlow<LoadingOverlay>> = ArcSwapOption::const_empty();

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[allow(non_snake_case)]
/// One package or plugin row in the startup loading overlay.
pub struct PluginLoadingItem {
    pub id: String,
    pub displayName: String,
    pub kind: String,
    pub status: String,
    pub message: String,
    pub logText: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[allow(non_snake_case)]
/// Published runtime package and plugin loading overlay state.
pub struct PluginLoadingProgress {
    pub visible: bool,
    pub forceExpanded: bool,
    pub progress: f32,
    pub phase: String,
    pub currentTask: String,
    pub pluginsStarted: i32,
    pub pluginsTotal: i32,
    pub plugins: Vec<PluginLoadingItem>,
}

impl PluginLoadingProgress {
    /// Returns the idle overlay state used when no load session is running.
    fn idle() -> Self {
        Self {
            visible: false,
            forceExpanded: false,
            progress: 0.0,
            phase: "idle".to_string(),
            currentTask: String::new(),
            pluginsStarted: 0,
            pluginsTotal: 0,
            plugins: Vec::new(),
        }
    }
}

/// Returns the shared flow that publishes each session and its progress together.
fn loadingOverlay() -> Arc<MutableStateFlow<LoadingOverlay>> {
    if let Some(flow) = LOADING_OVERLAY.load_full() { return flow; }
    let flow = Arc::new(mutableStateFlow(LoadingOverlay {
        session: PluginLoadingSessionState { generation: 0, active: false },
        progress: PluginLoadingProgress::idle(),
    }));
    LOADING_OVERLAY.rcu(|current| current.clone().or_else(|| Some(flow.clone())))
        .unwrap_or(flow)
}

/// Returns the next unique generation for a plugin loading session.
fn nextPluginLoadingGeneration(current: u64) -> u64 {
    current
        .checked_add(1)
        .expect("plugin loading session generation exhausted")
}

/// Returns whether a delayed task still owns a completed loading session.
fn canHideCompletedPluginLoadingSession(
    session: &PluginLoadingSessionState,
    progress: &PluginLoadingProgress,
    generation: u64,
) -> bool {
    !session.active
        && session.generation == generation
        && progress.visible
        && (progress.phase == "complete_success" || progress.phase == "complete_with_failures")
}

/// Applies a progress mutation and derives its summary from the same snapshot.
fn updatePluginLoadingProgress<F>(mut update: F)
where
    F: FnMut(&mut PluginLoadingProgress),
{
    loadingOverlay().update(|overlay| {
        update(&mut overlay.progress);
        refreshDerivedCounts(&mut overlay.progress);
    });
}

/// Derives counters and the current task from the rows in one progress update.
fn refreshDerivedCounts(progress: &mut PluginLoadingProgress) {
    progress.pluginsTotal = progress.plugins.len() as i32;
    progress.pluginsStarted = progress
        .plugins
        .iter()
        .filter(|item| item.status == PLUGIN_LOAD_STATUS_SUCCESS)
        .count() as i32;
    let finished = progress
        .plugins
        .iter()
        .filter(|item| {
            item.status == PLUGIN_LOAD_STATUS_SUCCESS || item.status == PLUGIN_LOAD_STATUS_FAILED
        })
        .count();
    progress.progress = if progress.plugins.is_empty() {
        0.0
    } else {
        finished as f32 / progress.plugins.len() as f32
    };
    progress.currentTask = progress
        .plugins
        .iter()
        .find(|item| item.status == PLUGIN_LOAD_STATUS_LOADING)
        .map(|item| item.displayName.clone())
        .unwrap_or_default();
}

/// Observes runtime package and plugin loading overlay state.
pub fn observePluginLoadingProgress() -> StateFlow<PluginLoadingProgress> {
    loadingOverlay().asStateFlow().map(|overlay| overlay.progress)
}

/// Returns whether a package/plugin load session is currently running.
pub fn pluginLoadingSessionActive() -> bool {
    loadingOverlay().value().session.active
}

/// Starts a visible loading session and returns its generation token.
pub fn showPluginLoading() -> u64 {
    let mut generation = 0;
    loadingOverlay().update(|overlay| {
        generation = nextPluginLoadingGeneration(overlay.session.generation);
        overlay.session = PluginLoadingSessionState { generation, active: true };
        overlay.progress = PluginLoadingProgress {
            visible: true,
            phase: "loading".into(),
            ..PluginLoadingProgress::idle()
        };
    });
    AppLogger::trace("PluginLoading", &format!("event=session_start generation={generation}"));
    generation
}

/// Hides the overlay without stopping the in-flight load session.
pub fn skipPluginLoading() {
    updatePluginLoadingProgress(|current| {
        current.visible = false;
        current.forceExpanded = false;
    });
}

/// Creates one waiting overlay row for a package or plugin.
pub fn pluginLoadingItem(id: String, displayName: String, kind: String) -> PluginLoadingItem {
    PluginLoadingItem {
        id,
        displayName,
        kind,
        status: PLUGIN_LOAD_STATUS_WAITING.to_string(),
        message: String::new(),
        logText: String::new(),
    }
}

/// Ensures one overlay row exists so later status updates can find it.
pub fn ensurePluginLoadingItem(id: &str, displayName: &str, kind: &str) {
    updatePluginLoadingProgress(|current| {
        if current.plugins.iter().any(|item| item.id == id) {
            return;
        }
        current.plugins.push(pluginLoadingItem(
            id.to_string(),
            displayName.to_string(),
            kind.to_string(),
        ));
        current.phase = "loading".to_string();
    });
}

/// Corrects the category of an overlay row after its source has been identified.
pub fn setPluginLoadingItemKind(id: &str, kind: &str) {
    updatePluginLoadingProgress(|current| {
        if let Some(item) = current.plugins.iter_mut().find(|item| item.id == id) {
            item.kind = kind.to_string();
        }
    });
}

/// Marks one overlay row as currently loading.
pub fn markPluginLoadingItemLoading(id: &str, displayName: Option<&str>) {
    updatePluginLoadingProgress(|current| {
        if let Some(item) = current.plugins.iter_mut().find(|item| item.id == id) {
            item.status = PLUGIN_LOAD_STATUS_LOADING.to_string();
            if let Some(displayName) = displayName {
                item.displayName = displayName.to_string();
            }
            item.message = String::new();
        }
        current.phase = "loading".to_string();
    });
}

/// Marks one overlay row as loaded.
pub fn markPluginLoadingItemSuccess(id: &str, displayName: Option<&str>) {
    updatePluginLoadingProgress(|current| {
        if let Some(item) = current.plugins.iter_mut().find(|item| item.id == id) {
            item.status = PLUGIN_LOAD_STATUS_SUCCESS.to_string();
            if let Some(displayName) = displayName {
                item.displayName = displayName.to_string();
            }
            item.message = "success".to_string();
        }
    });
}

/// Marks one overlay row as failed and keeps the overlay expanded.
pub fn markPluginLoadingItemFailed(id: &str, message: &str, logText: &str) {
    updatePluginLoadingProgress(|current| {
        if let Some(item) = current.plugins.iter_mut().find(|item| item.id == id) {
            item.status = PLUGIN_LOAD_STATUS_FAILED.to_string();
            item.message = message.to_string();
            if !logText.is_empty() {
                item.logText = logText.to_string();
            }
        }
        current.forceExpanded = true;
        current.phase = "complete_with_failures".to_string();
    });
}

/// Appends one log line to an overlay row and uses it as the brief status.
pub fn appendPluginLoadingItemLog(id: &str, message: &str) {
    if message.trim().is_empty() {
        return;
    }
    updatePluginLoadingProgress(|current| {
        if let Some(item) = current.plugins.iter_mut().find(|item| item.id == id) {
            if item.logText.is_empty() {
                item.logText = message.to_string();
            } else {
                item.logText.push('\n');
                item.logText.push_str(message);
            }
            item.message = message
                .lines()
                .next()
                .unwrap_or(message)
                .chars()
                .take(160)
                .collect();
        }
    });
}

/// Finishes the matching load session and schedules its overlay hide.
pub fn completePluginLoadingSession(generation: u64) {
    let mut completed = None;
    let mut shouldHide = false;
    loadingOverlay().update(|overlay| {
        completed = None;
        shouldHide = false;
        if !overlay.session.active || overlay.session.generation != generation { return; }
        overlay.session.active = false;
        let progress = &mut overlay.progress;
        completed = Some(progress.clone());
        if !progress.visible { return; }
        progress.forceExpanded = false;
        if progress.plugins.is_empty() {
            progress.visible = false;
            return;
        }
        let hasFailures = progress.plugins.iter().any(|item| item.status == PLUGIN_LOAD_STATUS_FAILED);
        progress.phase = if hasFailures { "complete_with_failures" } else { "complete_success" }.into();
        refreshDerivedCounts(progress);
        shouldHide = true;
    });
    let Some(current) = completed else { return; };
    AppLogger::trace("PluginLoading", &format!(
        "event=session_complete generation={generation} visible={} started={} total={} failures={}",
        current.visible, current.pluginsStarted, current.pluginsTotal,
        current.plugins.iter().filter(|item| item.status == PLUGIN_LOAD_STATUS_FAILED).count(),
    ));
    if shouldHide {
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleDelayedHostRuntimeTask(
                "plugin-loading-overlay-hide",
                120,
                Box::new(move || hidePluginLoadingIfSessionComplete(generation)),
            )
            .expect("plugin loading overlay hide task must be scheduled");
    }
}

/// Hides a completed session only while its generation still owns the overlay.
fn hidePluginLoadingIfSessionComplete(generation: u64) {
    let mut hidden = false;
    loadingOverlay().update(|overlay| {
        hidden = canHideCompletedPluginLoadingSession(&overlay.session, &overlay.progress, generation);
        if hidden {
            overlay.progress.visible = false;
            overlay.progress.forceExpanded = false;
            refreshDerivedCounts(&mut overlay.progress);
        }
    });
    if hidden {
        AppLogger::trace("PluginLoading", &format!("event=overlay_hidden generation={generation}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a progress snapshot for delayed-hide ownership assertions.
    fn progressSnapshot(phase: &str) -> PluginLoadingProgress {
        PluginLoadingProgress {
            visible: true,
            forceExpanded: false,
            progress: 1.0,
            phase: phase.to_string(),
            currentTask: String::new(),
            pluginsStarted: 1,
            pluginsTotal: 1,
            plugins: Vec::new(),
        }
    }

    /// Verifies that a newer active session blocks an older hide task.
    #[test]
    fn delayedHideRejectsNewActiveSession() {
        let session = PluginLoadingSessionState {
            generation: 2,
            active: true,
        };
        let progress = progressSnapshot("complete_success");
        assert!(!canHideCompletedPluginLoadingSession(
            &session, &progress, 1
        ));
    }

    /// Verifies that a completed generation can hide its own overlay.
    #[test]
    fn delayedHideAcceptsCompletedGeneration() {
        let session = PluginLoadingSessionState {
            generation: 2,
            active: false,
        };
        let progress = progressSnapshot("complete_with_failures");
        assert!(canHideCompletedPluginLoadingSession(&session, &progress, 2));
    }
}
