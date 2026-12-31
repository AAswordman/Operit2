use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_scheduler::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_tools::tools::skill::SkillManager::SkillManager;

#[path = "support/summary_http.rs"]
mod summary_http;

/// Keeps the registered skill usable while reporting a conflicting directory separately.
#[tokio::test]
async fn conflicting_skill_does_not_block_tool_sources() {
    let root = std::env::temp_dir().join(format!("operit-tool-sources-{}", uuid::Uuid::new_v4()));
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let mut host = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
        .withRuntimeStorageHost(storage.clone())
        .withHttpHost(Arc::new(summary_http::SummaryHttpHost::default()))
        .withHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()))
        .withHostJavaScriptRuntimeHost(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    host.runtimeSqliteHost = Some(storage.clone());
    let app = OperitApplication::newWithContext(host).await;
    RuntimePackageManager::reloadRegistry(app.toolHandler.getOrCreatePackageManager())
        .await
        .unwrap();
    let vfs = Arc::new(app.hostManager.vfs().unwrap());
    let manager = SkillManager::fromDefaultPaths(vfs.clone(), storage);
    let skills = manager.getSkillsDirectoryPath();
    for directory in ["deep-research", "vendor-copy"] {
        vfs.makeDirectory(&format!("{skills}/{directory}"), true)
            .unwrap();
        vfs.writeFile(
            &format!("{skills}/{directory}/SKILL.md"),
            &format!("---\nname: deep-research\ndescription: {directory}\n---\n"),
            false,
        )
        .unwrap();
        if directory == "deep-research" {
            assert!(manager.getAvailableSkills().await.contains_key(directory));
        }
    }

    let catalog = app
        .toolHandler
        .runtimeSupport()
        .readToolSourceCatalog()
        .await
        .unwrap();
    assert!(!catalog.builtinTools.is_empty());
    let matches: Vec<_> = catalog
        .skills
        .iter()
        .filter(|skill| skill.name == "deep-research")
        .map(|skill| skill.description.as_str())
        .collect();
    assert_eq!(matches, ["deep-research"]);
    let extensions = app.getExtensionCatalogSnapshot().await.unwrap();
    assert!(extensions.diagnostics.iter().any(|issue| {
        issue.source_path == "vendor-copy"
            && issue.code == "skill_load_failed"
            && issue.message == "Skill content does not match its registered location"
    }));
    let _ = std::fs::remove_dir_all(root);
}
