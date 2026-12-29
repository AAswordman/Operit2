/// Identifies the data ownership class of one registered runtime storage path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeStorageOwnership {
    Space,
    CoreNode,
    Ephemeral,
}

/// Describes how one registered runtime path definition matches concrete files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeStoragePathShape {
    Exact,
    Tree,
    RelativeFile {
        directorySegments: usize,
        fileName: &'static str,
    },
}

/// Declares one runtime storage path together with its owner and concrete shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeStoragePathDefinition {
    pub path: &'static str,
    pub ownership: RuntimeStorageOwnership,
    pub shape: RuntimeStoragePathShape,
}

impl RuntimeStoragePathDefinition {
    /// Creates one exact-file runtime path definition.
    pub const fn exact(path: &'static str, ownership: RuntimeStorageOwnership) -> Self {
        Self {
            path,
            ownership,
            shape: RuntimeStoragePathShape::Exact,
        }
    }

    /// Creates one descendant-tree runtime path definition.
    pub const fn tree(path: &'static str, ownership: RuntimeStorageOwnership) -> Self {
        Self {
            path,
            ownership,
            shape: RuntimeStoragePathShape::Tree,
        }
    }

    /// Creates one relative-file runtime path definition below dynamic directories.
    pub const fn relativeFile(
        path: &'static str,
        ownership: RuntimeStorageOwnership,
        directorySegments: usize,
        fileName: &'static str,
    ) -> Self {
        Self {
            path,
            ownership,
            shape: RuntimeStoragePathShape::RelativeFile {
                directorySegments,
                fileName,
            },
        }
    }

    /// Returns whether one concrete storage path satisfies this definition.
    pub fn matches(&self, storagePath: &str) -> bool {
        match self.shape {
            RuntimeStoragePathShape::Exact => storagePath == self.path,
            RuntimeStoragePathShape::Tree => relativeRuntimeStoragePath(storagePath, self.path)
                .is_some_and(validRelativeRuntimeStoragePath),
            RuntimeStoragePathShape::RelativeFile {
                directorySegments,
                fileName,
            } => relativeRuntimeStoragePath(storagePath, self.path).is_some_and(|relativePath| {
                let segments = relativePath.split('/').collect::<Vec<_>>();
                segments.len() == directorySegments + 1
                    && segments[..directorySegments]
                        .iter()
                        .all(|segment| validRuntimeStorageSegment(segment))
                    && segments[directorySegments] == fileName
            }),
        }
    }
}

pub const RUNTIME_ROOT_DIR_PATH: &str = "runtime";
pub const RUNTIME_ROOT_PATH_PREFIX: &str = "runtime/";
pub const WORKSPACE_DIR_PATH: &str = "workspaces";
pub const WORKSPACE_ROOT_PATH_PREFIX: &str = "workspaces/";
pub const SECURE_ROOT_DIR_PATH: &str = "secure";
pub const SECURE_ROOT_PATH_PREFIX: &str = "secure/";

/// Public VFS namespaces and the storage trees replicated between peers.
pub const VFS_WORKSPACE_ROOT: &str = "/operitapp/workspaces";
pub const VFS_OUTPUT_ROOT: &str = "/operitapp/outputs";
pub const VFS_RUNTIME_ROOT: &str = "/operitapp/data";
/// Owns persistent local project files separately from replicated workspace bodies.
pub const LOCAL_WORKSPACES: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/data/local_workspaces", RuntimeStorageOwnership::CoreNode,
);
pub const LOCAL_WORKSPACES_DIR_PATH: &str = LOCAL_WORKSPACES.path;
pub const VFS_LOCAL_WORKSPACES_ROOT: &str = "/operitapp/data/data/local_workspaces";
pub const MANAGED_FILE_ROOTS: [(&str, &str); 3] = [
    (VFS_WORKSPACE_ROOT, WORKSPACE_DIR_PATH),
    (VFS_OUTPUT_ROOT, RUNTIME_CHAT_OUTPUTS_DIR_PATH),
    ("/operitapp/data/data/chat_attachments", LEGACY_CHAT_ATTACHMENTS_DIR_PATH),
];

pub const RUNTIME_CONFIG_DIR_PATH: &str = "runtime/config";
pub const CONFIG_PREFERENCES_DIR_PATH: &str = "runtime/config/preferences";

pub const DATA_MEMORY_CHARACTERS_USER_MARKDOWN: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::relativeFile(
        "runtime/data/memory/characters",
        RuntimeStorageOwnership::Space,
        1,
        "USER.md",
    );
pub const DATA_MEMORY_CHARACTERS_DIR_PATH: &str = DATA_MEMORY_CHARACTERS_USER_MARKDOWN.path;
pub const DATA_MEMORY_SHARED_USER_MARKDOWN: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::relativeFile(
        "runtime/data/memory/shared",
        RuntimeStorageOwnership::Space,
        1,
        "USER.md",
    );
pub const DATA_MEMORY_SHARED_DIR_PATH: &str = DATA_MEMORY_SHARED_USER_MARKDOWN.path;
pub const RUNTIME_USER_ASSETS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/data/user_assets", RuntimeStorageOwnership::Space);
pub const RUNTIME_USER_ASSETS_DIR_PATH: &str = RUNTIME_USER_ASSETS.path;
pub const RUNTIME_THEME_ASSETS_DIR_PATH: &str = "runtime/data/user_assets/theme";
pub const RUNTIME_SPACE_DIR_PATH: &str = "runtime/space";
pub const RUNTIME_SPACE_MEMBERS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/space/members", RuntimeStorageOwnership::Space);
pub const RUNTIME_SPACE_MEMBERS_DIR_PATH: &str = RUNTIME_SPACE_MEMBERS.path;
pub const RUNTIME_SPACE_TOPOLOGY: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/space/topology", RuntimeStorageOwnership::Space);
pub const RUNTIME_SPACE_TOPOLOGY_DIR_PATH: &str = RUNTIME_SPACE_TOPOLOGY.path;
pub const RUNTIME_SPACE_DEVICE_PRESENCE: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/space/device_presence",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_SPACE_DEVICE_PRESENCE_DIR_PATH: &str = RUNTIME_SPACE_DEVICE_PRESENCE.path;
pub const RUNTIME_SPACE_DEVICE_PROFILES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/space/device_profiles",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH: &str = RUNTIME_SPACE_DEVICE_PROFILES.path;
pub const RUNTIME_SHARE_IMAGE: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/temp/share_image",
    RuntimeStorageOwnership::Ephemeral,
);
pub const RUNTIME_SHARE_IMAGE_DIR_PATH: &str = RUNTIME_SHARE_IMAGE.path;
pub const RUNTIME_WORKSPACE_VIDEO: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/temp/workspace_video",
        RuntimeStorageOwnership::Ephemeral,
    );
pub const RUNTIME_WORKSPACE_VIDEO_DIR_PATH: &str = RUNTIME_WORKSPACE_VIDEO.path;
pub const RUNTIME_COMPOSE_DSL_WEBVIEW_FILES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/temp/compose_dsl_webview_files",
        RuntimeStorageOwnership::Ephemeral,
    );
pub const RUNTIME_COMPOSE_DSL_WEBVIEW_FILES_DIR_PATH: &str = RUNTIME_COMPOSE_DSL_WEBVIEW_FILES.path;
pub const RUNTIME_LINK_ACCESS_DIR_PATH: &str = "runtime/link_access";
pub const RUNTIME_LINK_ACCESS_IDENTITY: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link_access/identity.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_LINK_ACCESS_IDENTITY_PATH: &str = RUNTIME_LINK_ACCESS_IDENTITY.path;
pub const RUNTIME_LINK_ACCESS_INBOUND_SESSIONS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link_access/inbound_sessions.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH: &str =
    RUNTIME_LINK_ACCESS_INBOUND_SESSIONS.path;
pub const RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link_access/outbound_sessions.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH: &str =
    RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS.path;
pub const RUNTIME_LINK_ACCESS_PENDING_PAIRINGS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link_access/pending_pairings.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_LINK_ACCESS_PENDING_PAIRINGS_PATH: &str =
    RUNTIME_LINK_ACCESS_PENDING_PAIRINGS.path;
pub const RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link_access/pending_outbound_pairings.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS_PATH: &str =
    RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS.path;
pub const RUNTIME_LINK_ACCESS_HOST_CONFIG: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link_access/host_config.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_LINK_ACCESS_HOST_CONFIG_PATH: &str = RUNTIME_LINK_ACCESS_HOST_CONFIG.path;
/// Node-local Space protocol receipts and projections; they are never business replicas.
pub const RUNTIME_SPACE_CONTROL_PROJECTION: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_policy.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_CONTROL_PROJECTION_PATH: &str = RUNTIME_SPACE_CONTROL_PROJECTION.path;
pub const RUNTIME_SPACE_MERGE_INBOUND: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_merge_inbound.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_MERGE_INBOUND_PATH: &str = RUNTIME_SPACE_MERGE_INBOUND.path;
pub const RUNTIME_SPACE_MERGE_OUTBOUND: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_merge_outbound.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_MERGE_OUTBOUND_PATH: &str = RUNTIME_SPACE_MERGE_OUTBOUND.path;
pub const RUNTIME_SPACE_MERGE_REVIEW_INBOX: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_merge_review_inbox.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_MERGE_REVIEW_INBOX_PATH: &str = RUNTIME_SPACE_MERGE_REVIEW_INBOX.path;
pub const RUNTIME_SPACE_MERGE_REVIEW_RESULTS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_merge_review_results.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_MERGE_REVIEW_RESULTS_PATH: &str = RUNTIME_SPACE_MERGE_REVIEW_RESULTS.path;
pub const RUNTIME_SPACE_LEGACY_JOIN_INBOUND: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_join_inbound.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_LEGACY_JOIN_INBOUND_PATH: &str = RUNTIME_SPACE_LEGACY_JOIN_INBOUND.path;
pub const RUNTIME_SPACE_LEGACY_JOIN_OUTBOUND: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_join_outbound.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_LEGACY_JOIN_OUTBOUND_PATH: &str = RUNTIME_SPACE_LEGACY_JOIN_OUTBOUND.path;
pub const RUNTIME_SPACE_LEGACY_JOIN_REVIEW_INBOX: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_join_review_inbox.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_LEGACY_JOIN_REVIEW_INBOX_PATH: &str = RUNTIME_SPACE_LEGACY_JOIN_REVIEW_INBOX.path;
pub const RUNTIME_SPACE_LEGACY_JOIN_REVIEW_RESULTS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_join_review_results.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_LEGACY_JOIN_REVIEW_RESULTS_PATH: &str = RUNTIME_SPACE_LEGACY_JOIN_REVIEW_RESULTS.path;
pub const RUNTIME_SPACE_DEPARTURES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_departures.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_DEPARTURES_PATH: &str = RUNTIME_SPACE_DEPARTURES.path;
pub const RUNTIME_SPACE_REMOVAL_EFFECTS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_removal_effects.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_REMOVAL_EFFECTS_PATH: &str = RUNTIME_SPACE_REMOVAL_EFFECTS.path;
pub const RUNTIME_SPACE_RECONCILE_CAPS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/link_access/space_reconcile_caps.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_RECONCILE_CAPS_PATH: &str = RUNTIME_SPACE_RECONCILE_CAPS.path;
pub const RUNTIME_SPACE_DOCTOR_COUNTERS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact("runtime/diagnostics/space_doctor_counters.preferences.json", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SPACE_DOCTOR_COUNTERS_PATH: &str = RUNTIME_SPACE_DOCTOR_COUNTERS.path;

/// Approval receipts retired by an explicit local Space exit, including legacy schemas.
pub const RUNTIME_SPACE_APPROVAL_STATE_PATHS: &[&str] = &[
    RUNTIME_SPACE_LEGACY_JOIN_INBOUND_PATH,
    RUNTIME_SPACE_LEGACY_JOIN_OUTBOUND_PATH,
    RUNTIME_SPACE_LEGACY_JOIN_REVIEW_INBOX_PATH,
    RUNTIME_SPACE_LEGACY_JOIN_REVIEW_RESULTS_PATH,
    RUNTIME_SPACE_MERGE_INBOUND_PATH,
    RUNTIME_SPACE_MERGE_OUTBOUND_PATH,
    RUNTIME_SPACE_MERGE_REVIEW_INBOX_PATH,
    RUNTIME_SPACE_MERGE_REVIEW_RESULTS_PATH,
];

pub const RUNTIME_LINK_DIR_PATH: &str = "runtime/link";
pub const CLIENT_RUNTIME_BOOTSTRAP: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/link/local_runtime_storage.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const CLIENT_RUNTIME_BOOTSTRAP_PATH: &str = CLIENT_RUNTIME_BOOTSTRAP.path;
/// Owns interface zoom for this CoreNode, never replicated to the device Space.
pub const RUNTIME_APPLICATION_ZOOM: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/client/application_zoom.local",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_APPLICATION_ZOOM_PATH: &str = RUNTIME_APPLICATION_ZOOM.path;
/// Connection checks describe this node's network and provider access.
pub const RUNTIME_MODEL_CONNECTION_TESTS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/diagnostics/model_connection_tests.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const RUNTIME_MODEL_CONNECTION_TESTS_PATH: &str = RUNTIME_MODEL_CONNECTION_TESTS.path;
/// Keeps the last opt-in profiler heartbeat private to this Core node.
pub const RUNTIME_PROFILER_HEARTBEAT: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::exact(
    "runtime/diagnostics/profiler_heartbeat.json",
    RuntimeStorageOwnership::CoreNode,
);
pub const RUNTIME_CLIENT_LOG: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::exact(
    "runtime/logs/client.log",
    RuntimeStorageOwnership::CoreNode,
);
pub const RUNTIME_CLIENT_LOG_PATH: &str = RUNTIME_CLIENT_LOG.path;
/// Keeps Moss task files, execution traces and the local growth Git repository on this node.
pub const RUNTIME_MOSS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/moss", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_MOSS_DIR_PATH: &str = RUNTIME_MOSS.path;
pub const MOSS_MEMORY_PREFERENCES_PATH: &str = "runtime/config/preferences/moss_memory.preferences.json";
pub const MOSS_TASKS_PREFERENCES_PATH: &str = "runtime/config/preferences/moss_tasks.preferences.json";
pub const RUNTIME_SHARE_IMAGE_EXPORTS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/exports/share_image",
        RuntimeStorageOwnership::Ephemeral,
    );
pub const RUNTIME_SHARE_IMAGE_EXPORTS_DIR_PATH: &str = RUNTIME_SHARE_IMAGE_EXPORTS.path;

/// Owns persistent shared plugin data independently of extension installation scope.
pub const PLUGIN_DATA_SPACE: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/plugin_data/space", RuntimeStorageOwnership::Space,
);
pub const PLUGIN_DATA_SPACE_DIR_PATH: &str = PLUGIN_DATA_SPACE.path;
/// Owns persistent device-local plugin data independently of extension installation scope.
pub const PLUGIN_DATA_DEVICE: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/plugin_data/device", RuntimeStorageOwnership::CoreNode,
);
pub const PLUGIN_DATA_DEVICE_DIR_PATH: &str = PLUGIN_DATA_DEVICE.path;

/// Owns portable extension installations and configurations shared with the device space.
pub const EXTENSIONS_SPACE: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/extensions/space", RuntimeStorageOwnership::Space);
/// Owns device-local extension installations, settings and runtime state.
pub const EXTENSIONS_DEVICE: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/extensions/device",
    RuntimeStorageOwnership::CoreNode,
);
pub const EXTENSIONS_SKILLS: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/extensions/device/skills",
    RuntimeStorageOwnership::CoreNode,
);
pub const EXTENSIONS_SKILLS_DIR_PATH: &str = EXTENSIONS_SKILLS.path;
pub const EXTENSIONS_PACKAGES: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/extensions/device/packages",
    RuntimeStorageOwnership::CoreNode,
);
pub const EXTENSIONS_PACKAGES_DIR_PATH: &str = EXTENSIONS_PACKAGES.path;
pub const EXTENSIONS_PLUGIN_CONFIGS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/extensions/device/plugins/configs",
        RuntimeStorageOwnership::CoreNode,
    );
pub const EXTENSIONS_PLUGIN_CONFIGS_DIR_PATH: &str = EXTENSIONS_PLUGIN_CONFIGS.path;
/// Owns persistent files written through legacy shared-storage paths.
pub const EXTENSIONS_PLUGIN_DATA: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/extensions/device/plugins/data",
    RuntimeStorageOwnership::CoreNode,
);
pub const EXTENSIONS_PLUGIN_DATA_DIR_PATH: &str = EXTENSIONS_PLUGIN_DATA.path;
pub const EXTENSIONS_MCP_DIR_PATH: &str = "runtime/extensions/device/mcp";

pub const RUNTIME_CLEAN_ON_EXIT: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/temp/clean_on_exit",
    RuntimeStorageOwnership::Ephemeral,
);
pub const RUNTIME_CLEAN_ON_EXIT_DIR_PATH: &str = RUNTIME_CLEAN_ON_EXIT.path;
/// The cache budget belongs to the local device and stays outside the evictable tree.
pub const FILE_CACHE_LIMIT: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::exact(
    "runtime/config/file_cache_limit_mib.local", RuntimeStorageOwnership::CoreNode,
);
/// Owns verified self-update packages locally until the native installer consumes them.
pub const RUNTIME_APPLICATION_UPDATES: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/temp/application_updates",
    RuntimeStorageOwnership::Ephemeral,
);
pub const RUNTIME_APPLICATION_UPDATES_DIR_PATH: &str = RUNTIME_APPLICATION_UPDATES.path;
/// Retains package bases on this node without including installers in Space sync.
pub const RUNTIME_APPLICATION_UPDATE_BASES: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/application_update_bases",
    RuntimeStorageOwnership::CoreNode,
);
pub const RUNTIME_APPLICATION_UPDATE_BASES_DIR_PATH: &str = RUNTIME_APPLICATION_UPDATE_BASES.path;
/// Remembers target-specific incremental failures locally across application restarts.
pub const RUNTIME_APPLICATION_UPDATE_STATE: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/application_update_state",
    RuntimeStorageOwnership::CoreNode,
);
pub const RUNTIME_APPLICATION_UPDATE_STATE_DIR_PATH: &str = RUNTIME_APPLICATION_UPDATE_STATE.path;
/// Persistent shared output directories and their saved conversation bindings.
pub const RUNTIME_CHAT_OUTPUTS_DIR_PATH: &str = "runtime/data/chat_outputs";
pub const RUNTIME_CHAT_OUTPUT_BINDINGS_DIR_PATH: &str = "runtime/data/chat_output_bindings";
pub const DEFAULT_AUTO_SYNC_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub const DEFAULT_AUTO_SYNC_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
/// First downloads strictly below 5 MB start without confirmation (decimal MB).
pub const CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES: u64 = 5 * 1000 * 1000;
/// Historical attachment files remain readable and synchronized; new imports use the current file directory.
pub const LEGACY_CHAT_ATTACHMENTS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/data/chat_attachments", RuntimeStorageOwnership::Space);

pub const RUNTIME_ATTACHMENT_SOURCES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/data/attachment_sources", RuntimeStorageOwnership::CoreNode);
pub const LEGACY_CHAT_ATTACHMENTS_DIR_PATH: &str = LEGACY_CHAT_ATTACHMENTS.path;
pub const RUNTIME_SYNC: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/sync", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_SYNC_DIR_PATH: &str = RUNTIME_SYNC.path;
/// Node-local sync journal identity; portable snapshots must never carry it to another device.
pub const RUNTIME_SYNC_LOCAL_DEVICE_ID_PATH: &str = "runtime/sync/local_device_id";
pub const RUNTIME_SYNC_PREFERENCE_LAYOUT_PATH: &str = "runtime/sync/preference_layout.preferences.json";
pub const RUNTIME_SYNC_PREFERENCES_PAYLOADS_DIR_PATH: &str = "runtime/sync/preferences_payloads";
pub const RUNTIME_MODEL_CONNECTION_TEST_CACHE_DIR_PATH: &str =
    "runtime/cache/model_connection_test";
pub const RUNTIME_MODELS_DEV_CACHE_DIR_PATH: &str = "runtime/cache/models_dev";
pub const RUNTIME_MARKET_CACHE: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree("runtime/cache/market", RuntimeStorageOwnership::CoreNode);
pub const RUNTIME_LOCAL_MODELS_DIR_PATH: &str = "runtime/models/local";
pub const RUNTIME_LOCAL_ENGINES_DIR_PATH: &str = "runtime/models/local/engines";
pub const RUNTIME_LOCAL_MODEL_MANIFESTS_DIR_PATH: &str = "runtime/models/local/manifests";
pub const RUNTIME_LOCAL_MODEL_REGISTRY_PATH: &str =
    "runtime/config/preferences/local_model_registry.preferences.json";
pub const RUNTIME_TOOLPKG_CACHE_DIR_PATH: &str = "runtime/cache/toolpkg";
pub const RUNTIME_TTS_AUDIO_DIR_PATH: &str = "runtime/cache/tts_audio";
pub const RUNTIME_TOOLPKG_RESOURCE_EXPORTS_DIR_PATH: &str =
    "runtime/cache/toolpkg_resource_exports";
pub const RUNTIME_TOOLPKG_RESOURCE_EXPORTS_INTERNAL_DIR_PATH: &str =
    "runtime/cache/toolpkg_resource_exports/internal";
pub const RUNTIME_IMPORTED_OPERIT1_FILES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/imported/operit1/files",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_IMPORTED_OPERIT1_FILES_DIR_PATH: &str = RUNTIME_IMPORTED_OPERIT1_FILES.path;
pub const RUNTIME_IMPORTED_OPERIT1_EXTERNAL_FILES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/imported/operit1/external_files",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_IMPORTED_OPERIT1_EXTERNAL_FILES_DIR_PATH: &str =
    RUNTIME_IMPORTED_OPERIT1_EXTERNAL_FILES.path;
pub const RUNTIME_WEBSESSION_USERSCRIPTS_STATE: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/websession/userscripts/userscripts.json",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_WEBSESSION_USERSCRIPTS_STATE_PATH: &str =
    RUNTIME_WEBSESSION_USERSCRIPTS_STATE.path;
pub const RUNTIME_WEBSESSION_BROWSER_BOOKMARKS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/websession/browser/bookmarks.json",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH: &str =
    RUNTIME_WEBSESSION_BROWSER_BOOKMARKS.path;
pub const RUNTIME_WEBSESSION_BROWSER_HISTORY: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/websession/browser/history.json",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH: &str = RUNTIME_WEBSESSION_BROWSER_HISTORY.path;
pub const RUNTIME_WEBSESSION_BROWSER_DOWNLOADS: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/websession/browser/downloads.json",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_WEBSESSION_BROWSER_DOWNLOADS_PATH: &str =
    RUNTIME_WEBSESSION_BROWSER_DOWNLOADS.path;
pub const RUNTIME_WEBSESSION_BROWSER_DOWNLOAD_FILES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::tree(
        "runtime/websession/browser/download_files",
        RuntimeStorageOwnership::Space,
    );
pub const RUNTIME_WEBSESSION_BROWSER_DOWNLOAD_FILES_DIR_PATH: &str =
    RUNTIME_WEBSESSION_BROWSER_DOWNLOAD_FILES.path;

pub const EXPORTS_DIR_PATH: &str = "runtime/exports";
pub const OPERIT_LOG_PATH: &str = "runtime/logs/operit.log";
pub const TOOLPKG_LOG_PATH: &str = "runtime/logs/toolpkg.log";

pub const USER_PREFERENCES_PATH: &str =
    "runtime/config/preferences/user_preferences.preferences.json";
/// Owns application language on this device independently of Space preferences.
pub const APP_LANGUAGE_PREFERENCES: RuntimeStoragePathDefinition =
    RuntimeStoragePathDefinition::exact(
        "runtime/config/preferences/app_language.preferences.json",
        RuntimeStorageOwnership::CoreNode,
    );
pub const APP_LANGUAGE_PREFERENCES_PATH: &str = APP_LANGUAGE_PREFERENCES.path;
pub const ONBOARDING_PREFERENCES_PATH: &str =
    "runtime/config/preferences/onboarding_preferences";
pub const REMOTE_ANNOUNCEMENT_PREFERENCES_PATH: &str =
    "runtime/config/preferences/remote_announcement_preferences";
pub const CHAT_REPLIES_PREFERENCES_PATH: &str =
    "runtime/config/preferences/chat_replies.preferences.json";
pub const SIDEBAR_DOCK_PREFERENCES_PATH: &str =
    "runtime/config/preferences/sidebar_dock.preferences.json";
pub const PROVIDER_QUOTA_PREFERENCES_PATH: &str =
    "runtime/config/preferences/provider_quota.preferences.json";
pub const API_PREFERENCES_PATH: &str = "runtime/config/preferences/api_settings.json";
/// Identifies the retired node-global environment file used only by the one-time package import.
pub const LEGACY_ENV_PREFERENCES_PATH: &str =
    "runtime/config/preferences/env_preferences.preferences.json";
pub const GITHUB_AUTH_PREFERENCES_PATH: &str =
    "runtime/config/preferences/github_auth_preferences.json";
pub const CODEX_AUTH_PREFERENCES_PATH: &str =
    "runtime/config/preferences/codex_auth_preferences.json";
pub const CHARACTER_CARDS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/character_cards.preferences.json";
pub const CHARACTER_GROUPS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/character_groups.preferences.json";
pub const WORKSPACES_PREFERENCES_PATH: &str =
    "runtime/config/preferences/workspaces.preferences.json";
/// Runtime-backed rootfs storage used by OpenHarmony; Android and iOS own separate private roots.
/// Retains node ownership for existing runtime-backed installations on all native hosts.
pub const TERMINAL_ROOTFS: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/terminal/rootfs",
    RuntimeStorageOwnership::CoreNode,
);
pub const TERMINAL_ROOTFS_DIR_PATH: &str = TERMINAL_ROOTFS.path;
/// Owns terminal launch profiles and device-specific executable/rootfs paths on this Core node.
pub const TERMINAL_PROFILES: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::exact(
    "runtime/config/preferences/terminal_profiles.json",
    RuntimeStorageOwnership::CoreNode,
);
pub const TERMINAL_PROFILES_PATH: &str = TERMINAL_PROFILES.path;
pub const PROMPT_TAGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/prompt_tags.preferences.json";
pub const SHARED_MEMORY_STORES_PREFERENCES_PATH: &str =
    "runtime/config/preferences/shared_memory_stores.preferences.json";
pub const TTS_CONFIGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/tts_configs.preferences.json";
pub const STT_CONFIGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/stt_configs.preferences.json";
pub const TOOL_PERMISSIONS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/tool_permissions.preferences.json";
pub const SKILL_VISIBILITY_PREFERENCES_PATH: &str =
    "runtime/config/preferences/skill_visibility.preferences.json";
pub const MODEL_CONFIGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/model_configs.preferences.json";
pub const FUNCTIONAL_CONFIGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/functional_configs.preferences.json";
pub const PACKAGE_MANAGER_PREFERENCES_PATH: &str =
    "runtime/config/preferences/package_manager.preferences.json";
pub const TOOLPKG_INSTALLATION_PREFERENCES_PATH: &str =
    "runtime/config/preferences/toolpkg_installation.preferences.json";
pub const DISPLAY_PREFERENCES_PATH: &str =
    "runtime/config/preferences/display_preferences.preferences.json";
pub const UI_PREFERENCES_PATH: &str = "runtime/config/preferences/ui_preferences.preferences.json";
pub const WAIFU_SETTINGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/waifu_settings.preferences.json";
pub const WAKE_WORD_PREFERENCES_PATH: &str =
    "runtime/config/preferences/wake_word_preferences.preferences.json";
pub const CUSTOM_EMOJI_SETTINGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/custom_emoji_settings.preferences.json";
pub const ANDROID_PERMISSION_PREFERENCES_PATH: &str =
    "runtime/config/preferences/android_permission_preferences.preferences.json";
pub const DATABASE_BACKUP_SETTINGS_PREFERENCES_PATH: &str =
    "runtime/config/preferences/database_backup_settings.preferences.json";
pub const PERSONA_CARD_CHAT_HISTORY_PREFERENCES_PATH: &str =
    "runtime/config/preferences/persona_card_chat_history.preferences.json";
pub const RUNTIME_STATE_DIR_PATH: &str = "runtime/state";
pub const CURRENT_CHAT_ID_PREFERENCES_PATH: &str = "runtime/state/current_chat_id.preferences.json";
pub const RUNTIME_DATABASE_DIR_PATH: &str = "runtime/data/database";
pub const SQLITE_DATABASE_PATH: &str = "runtime/data/database/operit2.sqlite";

/// Internal storage trees that general file tools must never mutate.
pub const FILE_TOOL_PROTECTED_DIR_PATHS: &[&str] = &[
    RUNTIME_CONFIG_DIR_PATH,
    RUNTIME_SYNC_DIR_PATH,
    RUNTIME_SPACE_DIR_PATH,
    RUNTIME_LINK_ACCESS_DIR_PATH,
    RUNTIME_LINK_DIR_PATH,
    RUNTIME_STATE_DIR_PATH,
    RUNTIME_DATABASE_DIR_PATH,
];
pub const MCP_CONFIG_PATH: &str = "runtime/extensions/device/mcp/mcp_config.json";
pub const MCP_SERVER_STATUS_PATH: &str = "runtime/extensions/device/mcp/server_status.json";
/// Active import databases must never be evicted by the file cache.
pub const OPERIT1_STAGING: RuntimeStoragePathDefinition = RuntimeStoragePathDefinition::tree(
    "runtime/temp/operit1_import", RuntimeStorageOwnership::Ephemeral,
);
pub const OPERIT1_SNAPSHOT_SQLITE_INSPECTION_PATH: &str =
    "runtime/temp/operit1_import/operit1_snapshot_import.sqlite";
pub const OPERIT1_SNAPSHOT_SQLITE_INSPECTION_WAL_PATH: &str =
    "runtime/temp/operit1_import/operit1_snapshot_import.sqlite-wal";
pub const OPERIT1_SNAPSHOT_SQLITE_INSPECTION_SHM_PATH: &str =
    "runtime/temp/operit1_import/operit1_snapshot_import.sqlite-shm";
pub const OPERIT1_SNAPSHOT_OBJECTBOX_IMPORT_PATH: &str =
    "runtime/temp/operit1_import/operit1_snapshot_objectbox.mdb";

/// Lists every runtime file path whose data ownership is explicitly declared.
pub const RUNTIME_STORAGE_PATH_DEFINITIONS: &[RuntimeStoragePathDefinition] = &[
    RuntimeStoragePathDefinition::tree(WORKSPACE_DIR_PATH, RuntimeStorageOwnership::Space),
    DATA_MEMORY_CHARACTERS_USER_MARKDOWN,
    DATA_MEMORY_SHARED_USER_MARKDOWN,
    RUNTIME_USER_ASSETS,
    RUNTIME_SPACE_MEMBERS,
    RUNTIME_SPACE_TOPOLOGY,
    RUNTIME_SPACE_DEVICE_PROFILES,
    RUNTIME_SHARE_IMAGE,
    RUNTIME_WORKSPACE_VIDEO,
    RUNTIME_COMPOSE_DSL_WEBVIEW_FILES,
    RUNTIME_LINK_ACCESS_IDENTITY,
    RUNTIME_LINK_ACCESS_INBOUND_SESSIONS,
    RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS,
    RUNTIME_LINK_ACCESS_PENDING_PAIRINGS,
    RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS,
    RUNTIME_LINK_ACCESS_HOST_CONFIG,
    RUNTIME_SPACE_CONTROL_PROJECTION,
    RUNTIME_SPACE_MERGE_INBOUND,
    RUNTIME_SPACE_MERGE_OUTBOUND,
    RUNTIME_SPACE_MERGE_REVIEW_INBOX,
    RUNTIME_SPACE_MERGE_REVIEW_RESULTS,
    RUNTIME_SPACE_LEGACY_JOIN_INBOUND,
    RUNTIME_SPACE_LEGACY_JOIN_OUTBOUND,
    RUNTIME_SPACE_LEGACY_JOIN_REVIEW_INBOX,
    RUNTIME_SPACE_LEGACY_JOIN_REVIEW_RESULTS,
    RUNTIME_SPACE_DEPARTURES,
    RUNTIME_SPACE_REMOVAL_EFFECTS,
    RUNTIME_SPACE_RECONCILE_CAPS,
    RUNTIME_SPACE_DOCTOR_COUNTERS,
    TERMINAL_PROFILES,
    TERMINAL_ROOTFS,
    LOCAL_WORKSPACES,
    // Preserve ownership of files created by the earlier local-workspace layout.
    RuntimeStoragePathDefinition::tree("runtime/local_workspaces", RuntimeStorageOwnership::CoreNode),
    RuntimeStoragePathDefinition::exact(CURRENT_CHAT_ID_PREFERENCES_PATH, RuntimeStorageOwnership::CoreNode),
    CLIENT_RUNTIME_BOOTSTRAP,
    RUNTIME_APPLICATION_ZOOM,
    APP_LANGUAGE_PREFERENCES,
    RUNTIME_MODEL_CONNECTION_TESTS,
    RUNTIME_MARKET_CACHE,
    // Model weights, native runtimes and installation inventories belong to this node.
    RuntimeStoragePathDefinition::tree(RUNTIME_LOCAL_MODELS_DIR_PATH, RuntimeStorageOwnership::CoreNode),
    RuntimeStoragePathDefinition::exact(RUNTIME_LOCAL_MODEL_REGISTRY_PATH, RuntimeStorageOwnership::CoreNode),
    RUNTIME_CLIENT_LOG,
    RUNTIME_MOSS,
    RUNTIME_PROFILER_HEARTBEAT,
    RUNTIME_SHARE_IMAGE_EXPORTS,
    // Retain ownership for queued operations and legacy data during the non-destructive upgrade.
    RuntimeStoragePathDefinition::tree("runtime/extensions/skills", RuntimeStorageOwnership::Space),
    RuntimeStoragePathDefinition::tree("runtime/extensions/packages", RuntimeStorageOwnership::Space),
    RuntimeStoragePathDefinition::tree("runtime/extensions/plugins/configs", RuntimeStorageOwnership::Space),
    RuntimeStoragePathDefinition::tree("runtime/extensions/plugins/data", RuntimeStorageOwnership::Space),
    EXTENSIONS_SPACE,
    EXTENSIONS_DEVICE,
    PLUGIN_DATA_SPACE,
    PLUGIN_DATA_DEVICE,
    EXTENSIONS_SKILLS,
    EXTENSIONS_PACKAGES,
    EXTENSIONS_PLUGIN_CONFIGS,
    EXTENSIONS_PLUGIN_DATA,
    RUNTIME_CLEAN_ON_EXIT,
    OPERIT1_STAGING,
    FILE_CACHE_LIMIT,
    RUNTIME_APPLICATION_UPDATES,
    RUNTIME_APPLICATION_UPDATE_BASES,
    RUNTIME_APPLICATION_UPDATE_STATE,
    LEGACY_CHAT_ATTACHMENTS,
    RUNTIME_ATTACHMENT_SOURCES,
    RuntimeStoragePathDefinition::tree(RUNTIME_CHAT_OUTPUTS_DIR_PATH, RuntimeStorageOwnership::Space),
    RuntimeStoragePathDefinition::tree(RUNTIME_CHAT_OUTPUT_BINDINGS_DIR_PATH, RuntimeStorageOwnership::Space),
    RUNTIME_SYNC,
    RUNTIME_IMPORTED_OPERIT1_FILES,
    RUNTIME_IMPORTED_OPERIT1_EXTERNAL_FILES,
    RUNTIME_WEBSESSION_USERSCRIPTS_STATE,
    RUNTIME_WEBSESSION_BROWSER_BOOKMARKS,
    RUNTIME_WEBSESSION_BROWSER_HISTORY,
    RUNTIME_WEBSESSION_BROWSER_DOWNLOADS,
    RUNTIME_WEBSESSION_BROWSER_DOWNLOAD_FILES,
];

/// Resolves the declared owner of one concrete runtime storage path.
#[allow(non_snake_case)]
pub fn runtimeStorageOwnership(storagePath: &str) -> Result<RuntimeStorageOwnership, String> {
    let mut matchedOwnership = None;
    for definition in RUNTIME_STORAGE_PATH_DEFINITIONS {
        if !definition.matches(storagePath) {
            continue;
        }
        match matchedOwnership {
            None => matchedOwnership = Some(definition.ownership),
            Some(ownership) if ownership == definition.ownership => {}
            Some(ownership) => {
                return Err(format!(
                    "runtime storage path has conflicting ownership declarations: {storagePath} ({ownership:?}, {:?})",
                    definition.ownership
                ));
            }
        }
    }
    matchedOwnership.ok_or_else(|| {
        format!("runtime storage path has no declared data ownership: {storagePath}")
    })
}

/// Extracts one concrete descendant path below an exact registered root.
#[allow(non_snake_case)]
fn relativeRuntimeStoragePath<'a>(storagePath: &'a str, root: &str) -> Option<&'a str> {
    storagePath.strip_prefix(root)?.strip_prefix('/')
}

/// Validates every segment of one registered relative runtime path.
#[allow(non_snake_case)]
fn validRelativeRuntimeStoragePath(relativePath: &str) -> bool {
    !relativePath.is_empty() && relativePath.split('/').all(validRuntimeStorageSegment)
}

/// Validates one runtime path segment without interpreting its business meaning.
#[allow(non_snake_case)]
fn validRuntimeStorageSegment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.chars().any(|character| character == '\\')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies exact, tree, and relative-file definitions resolve from path metadata.
    #[test]
    fn local_model_weights_and_install_inventory_are_node_owned() {
        for path in [
            "runtime/models/local/chat/llama_cpp/qwen/model.gguf",
            "runtime/models/local/chat/mnn/qwen/llm.mnn.weight",
            "runtime/models/local/engines/mnn/3.6.1/engine.json",
            "runtime/models/local/manifests/qwen.json",
            "runtime/models/local/download/weights.part",
            RUNTIME_LOCAL_MODEL_REGISTRY_PATH,
        ] {
            assert_eq!(runtimeStorageOwnership(path).unwrap(), RuntimeStorageOwnership::CoreNode, "{path}");
        }
    }

    #[test]
    fn resolves_registered_runtime_storage_ownership() {
        assert_eq!(
            runtimeStorageOwnership("runtime/cache/market/updated-v1-2.json").unwrap(),
            RuntimeStorageOwnership::CoreNode
        );
        assert_eq!(
            runtimeStorageOwnership(APP_LANGUAGE_PREFERENCES_PATH).unwrap(),
            RuntimeStorageOwnership::CoreNode
        );
        assert_eq!(
            runtimeStorageOwnership(RUNTIME_MODEL_CONNECTION_TESTS_PATH).unwrap(),
            RuntimeStorageOwnership::CoreNode
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/data/chat_attachments/chat-a/attachment-a/report.pdf").unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/temp/clean_on_exit/attachment.part").unwrap(),
            RuntimeStorageOwnership::Ephemeral
        );
        assert_eq!(
            runtimeStorageOwnership(RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH).unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/data/memory/characters/alice/USER.md").unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/data/user_assets/theme/custom/background.png")
                .unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/extensions/skills/example/SKILL.md").unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/extensions/packages/example.js").unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/extensions/plugins/configs/example/env.json").unwrap(),
            RuntimeStorageOwnership::Space
        );
        assert_eq!(
            runtimeStorageOwnership("runtime/temp/share_image/preview.png").unwrap(),
            RuntimeStorageOwnership::Ephemeral
        );
        assert_eq!(
            runtimeStorageOwnership(RUNTIME_CLIENT_LOG_PATH).unwrap(),
            RuntimeStorageOwnership::CoreNode
        );
    }

    #[test]
    fn application_zoom_is_node_local_not_space_data() {
        assert_eq!(
            runtimeStorageOwnership(RUNTIME_APPLICATION_ZOOM_PATH).unwrap(),
            RuntimeStorageOwnership::CoreNode
        );
        assert!(runtimeStorageOwnership(
            "runtime/client/application_zoom.local/other"
        ).is_err());
    }

    #[test]
    fn extension_scopes_keep_device_data_local_and_space_data_shared() {
        for relative in ["packages/demo.js", "skills/demo/SKILL.md", "records/skill-demo.json", "settings/skill-demo.preferences.json", "plugins/configs/demo/env.json"] {
            assert_eq!(runtimeStorageOwnership(&format!("runtime/extensions/device/{relative}")).unwrap(), RuntimeStorageOwnership::CoreNode);
            assert_eq!(runtimeStorageOwnership(&format!("runtime/extensions/space/{relative}")).unwrap(), RuntimeStorageOwnership::Space);
        }
    }

    /// Verifies undeclared and structurally invalid paths are rejected.
    #[test]
    fn rejects_unregistered_runtime_storage_paths() {
        assert!(runtimeStorageOwnership("runtime/data/memory/characters/alice/notes.md").is_err());
        assert!(runtimeStorageOwnership("runtime/data/memory/characters/a/b/USER.md").is_err());
        assert!(runtimeStorageOwnership("runtime/extensions/skills/../secret.txt").is_err());
        assert!(runtimeStorageOwnership("runtime/unclassified/data.bin").is_err());
    }
}
