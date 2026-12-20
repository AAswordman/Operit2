#[derive(Clone, Debug)]
struct SnapshotFileImportPlan {
    externalWorkspaceNames: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Operit1SnapshotFileImportResult {
    importedFiles: i32,
    importedExternalFiles: i32,
    importedWorkspaces: i32,
    importedWorkspaceFiles: i32,
}

#[derive(Clone, Debug)]
/// Describes one archive entry and its final runtime storage destination.
struct SnapshotFileCopyItem {
    sourceEntry: String,
    targetPath: String,
}

#[derive(Clone, Debug)]
/// Collects every resource file that must be copied from one Operit1 snapshot.
struct SnapshotFileCopyPlan {
    items: Vec<SnapshotFileCopyItem>,
    importedFiles: i32,
    importedExternalFiles: i32,
    importedWorkspaceFiles: i32,
}

impl SnapshotFileImportPlan {
    /// Creates a file import plan using stable virtual file-system destinations.
    fn new() -> Self {
        Self { externalWorkspaceNames: BTreeMap::new() }
    }

    /// Reserves distinct folder names before importing any section, including chat-only imports.
    fn forSnapshot(parsed: &ParsedOperit1Snapshot) -> Self {
        let mut plan = Self::new();
        let ids = |prefix: &str| parsed.archive.entries.keys().filter_map(|entry| {
            let path = entry.strip_prefix(prefix)?.strip_prefix(OPERIT1_WORKSPACE_PREFIX)?;
            let (id, _) = path.split_once('/')?;
            Some(id.to_string())
        }).collect::<BTreeSet<_>>();
        let internal = ids(ENTRY_FILES_PREFIX);
        let external = ids(ENTRY_EXTERNAL_FILES_PREFIX);
        let mut reserved: BTreeSet<_> = internal.union(&external).cloned().collect();
        for id in internal.intersection(&external) {
            let mut name = format!("{id}-external");
            let mut suffix = 2;
            while !reserved.insert(name.clone()) {
                name = format!("{id}-external-{suffix}");
                suffix += 1;
            }
            plan.externalWorkspaceNames.insert(id.clone(), name);
        }
        plan
    }

    /// Resolves the same validated workspace-relative path for file writes and VFS references.
    fn workspaceDestination(&self, prefix: &str, workspace: &str) -> Result<String, String> {
        let (id, rest) = splitWorkspaceRelativePath(workspace)?;
        let folder = match (prefix, self.externalWorkspaceNames.get(id)) {
            (ENTRY_EXTERNAL_FILES_PREFIX, Some(name)) => name.as_str(),
            _ => id,
        };
        Ok(if rest.is_empty() { folder.to_string() } else { format!("{folder}/{rest}") })
    }

    #[allow(non_snake_case)]
    fn rewritePreferenceValue(&self, key: &str, value: &str) -> Result<String, String> {
        if isOperit1WorkspaceStatePreferenceKey(key) {
            self.rewriteWorkspaceStatePreferenceValue(key, value)
        } else if isOperit1PathPreferenceKey(key) {
            self.rewritePath(value)
        } else {
            Ok(value.to_string())
        }
    }

    #[allow(non_snake_case)]
    fn rewritePreferenceKey(&self, key: &str) -> Result<String, String> {
        if let Some((prefix, workspace)) = splitOperit1WorkspaceStatePreferenceKey(key) {
            let targetWorkspace = self.rewriteWorkspacePath(workspace)?;
            return Ok(format!("{prefix}{targetWorkspace}"));
        }
        Ok(key.to_string())
    }

    #[allow(non_snake_case)]
    fn rewriteWorkspaceStatePreferenceValue(
        &self,
        key: &str,
        value: &str,
    ) -> Result<String, String> {
        if splitOperit1WorkspaceStatePreferenceKey(key)
            .map(|(prefix, _)| prefix)
            .map(isOperit1WorkspaceStateScalarPreferencePrefix)
            == Some(true)
        {
            return Ok(value.to_string());
        }
        let mut json: Value = serde_json::from_str(value)
            .map_err(|error| format!("Operit1 工作区状态不是合法 JSON：{error}"))?;
        let Some(items) = json.as_array_mut() else {
            return Err("Operit1 工作区状态不是数组".to_string());
        };
        for item in items {
            let Some(path) = item
                .as_object_mut()
                .and_then(|object| object.get_mut("path"))
                .and_then(|value| value.as_str())
                .map(str::to_string)
            else {
                continue;
            };
            let rewritten = self.rewriteWorkspacePath(&path)?;
            if let Some(object) = item.as_object_mut() {
                object.insert("path".to_string(), Value::String(rewritten));
            }
        }
        serde_json::to_string(&json).map_err(|error| error.to_string())
    }

    /// Maps stored references using the same workspace subtree as archive extraction.
    fn rewritePath(&self, value: &str) -> Result<String, String> {
        self.rewriteFileReference(value, false)
    }

    /// Public Downloads are outside both application trees exported by Operit1.
    fn rewriteFileReference(&self, value: &str, workspaceOnly: bool) -> Result<String, String> {
        let normalized = value.trim().replace('\\', "/");
        let path = normalized.strip_prefix("file://").unwrap_or(&normalized);
        let workspaceRoot = OPERIT1_WORKSPACE_PREFIX.trim_end_matches('/');
        for (prefixes, prefix, root) in [
            (&OPERIT1_INTERNAL_FILES_PREFIXES, ENTRY_FILES_PREFIX, RUNTIME_IMPORTED_OPERIT1_FILES_DIR_PATH),
            (&OPERIT1_EXTERNAL_FILES_PREFIXES, ENTRY_EXTERNAL_FILES_PREFIX, RUNTIME_IMPORTED_OPERIT1_EXTERNAL_FILES_DIR_PATH),
        ] {
            if let Some(relative) = prefixes.iter().find_map(|prefix| path.strip_prefix(prefix)) {
                validateRelativePath(relative)?;
                if relative == workspaceRoot {
                    return Ok(VFS_WORKSPACE_ROOT.to_string());
                }
                if let Some(workspace) = relative.strip_prefix(OPERIT1_WORKSPACE_PREFIX) {
                    let destination = self.workspaceDestination(prefix, workspace)?;
                    return Ok(joinVirtualPath(VFS_WORKSPACE_ROOT, &destination));
                }
                if workspaceOnly { return Err(format!("Operit1 工作区路径不是 workspace 子目录：{relative}")); }
                return Ok(joinVirtualPath(root, relative));
            }
        }
        if let Some(relative) = OPERIT1_DOWNLOAD_PREFIXES.iter().find_map(|prefix| path.strip_prefix(prefix)) {
            validateRelativePath(relative)?;
            if relative == workspaceRoot || relative.starts_with(OPERIT1_WORKSPACE_PREFIX) {
                return Ok(format!("/virtual/android/sdcard/Download/Operit/{relative}"));
            }
            if workspaceOnly { return Err(format!("Operit1 工作区路径不是 workspace 子目录：{relative}")); }
            return Ok(joinVirtualPath(RUNTIME_IMPORTED_OPERIT1_EXTERNAL_FILES_DIR_PATH, relative));
        }
        Ok(value.to_string())
    }

    /// Retires source-app document grants whose bytes and permissions are not part of a raw snapshot.
    fn rewriteMemoryAttachmentPath(&self, value: Option<&str>) -> Result<Option<String>, String> {
        let Some(path) = value else {
            return Ok(None);
        };
        if path.starts_with("content://") {
            return Ok(None);
        }
        self.rewritePath(path).map(Some)
    }

    /// Keeps workspace preference keys and open documents aligned with chat bindings.
    fn rewriteWorkspacePath(&self, workspace: &str) -> Result<String, String> {
        let path = workspace.trim();
        let path = path.strip_prefix("file://").unwrap_or(path);
        if path.starts_with('/') || path.starts_with('\\') {
            return self.rewriteFileReference(&operit_vfs::VfsPath::normalizeVfsPath(path)?, true);
        }
        Ok(workspace.to_string())
    }
}

#[allow(non_snake_case)]
fn isOperit1PathPreferenceKey(key: &str) -> bool {
    matches!(
        key,
        "background_image_uri"
            | "bubble_user_image_uri"
            | "bubble_ai_image_uri"
            | "custom_user_avatar_uri"
            | "custom_ai_avatar_uri"
            | "global_user_avatar_uri"
            | "custom_font_path"
            | "bubble_user_custom_font_path"
            | "bubble_ai_custom_font_path"
    ) || key.ends_with("_background_image_uri")
        || key.ends_with("_bubble_user_image_uri")
        || key.ends_with("_bubble_ai_image_uri")
        || key.ends_with("_custom_user_avatar_uri")
        || key.ends_with("_custom_ai_avatar_uri")
        || key.ends_with("_global_user_avatar_uri")
        || key.ends_with("_custom_font_path")
        || key.ends_with("_bubble_user_custom_font_path")
        || key.ends_with("_bubble_ai_custom_font_path")
}

#[allow(non_snake_case)]
fn isOperit1WorkspaceStatePreferenceKey(key: &str) -> bool {
    splitOperit1WorkspaceStatePreferenceKey(key).is_some()
}

#[allow(non_snake_case)]
fn splitOperit1WorkspaceStatePreferenceKey(key: &str) -> Option<(&'static str, &str)> {
    for prefix in [
        "open_files_",
        "unsaved_files_",
        "export_version_code_",
        "export_version_name_",
    ] {
        if let Some(workspace) = key.strip_prefix(prefix) {
            return Some((prefix, workspace));
        }
    }
    None
}

#[allow(non_snake_case)]
fn isOperit1WorkspaceStateScalarPreferencePrefix(prefix: &str) -> bool {
    matches!(prefix, "export_version_code_" | "export_version_name_")
}

#[allow(non_snake_case)]
fn isDataStoreEntry(entry: &str) -> bool {
    entry.starts_with(ENTRY_DATASTORE_PREFIX) && entry.ends_with(".preferences_pb")
}

/// Identifies exact legacy domain keys and declared DataStore namespaces that are read but never adopted.
#[allow(non_snake_case)]
fn isOperit1UnadoptedPreferenceKey(key: &str) -> bool {
    matches!(
        key,
        "active_prompt_type"
            | "active_prompt_id"
            | "active_character_card_id"
            | "active_character_group_id"
            | "active_memory_space_id"
            | "memory_space_list"
            | "enable_memory_auto_update"
            | "memory_settings"
            | "shared_memory_store_list"
            // Thinking is set per model now; the global switch and quality level have no target.
            | "enable_thinking_mode"
            | "thinking_quality_level"
    ) || ["character_card_", "character_group_", "prompt_tag_", "memory_space_", "shared_memory_store_"]
        .iter()
        .any(|prefix| key.starts_with(prefix))
}

/// Matches the GitHub profile serialized by Operit1's Kotlin preferences.
#[derive(Deserialize)]
struct Operit1GitHubUser {
    id: i64,
    login: String,
    name: Option<String>,
    email: Option<String>,
    #[serde(rename = "avatar_url")]
    avatarUrl: String,
    bio: Option<String>,
    #[serde(rename = "public_repos")]
    publicRepos: Option<i32>,
    followers: Option<i32>,
    following: Option<i32>,
}

/// Converts the legacy numeric GitHub ID before the target preference schema is applied.
fn migrateOperit1GitHubUserInfo(
    preferences: &mut operit_store::PreferencesDataStore::Preferences,
) -> Result<(), String> {
    use crate::data::preferences::GitHubAuthPreferences::GitHubUser;

    let key = stringPreferencesKey("user_info");
    let Some(encoded) = preferences
        .getTyped::<String>(&key)
        .map_err(|error| format!("Operit1 GitHub user_info 读取失败：{error}"))?
    else {
        return Ok(());
    };
    let source: Operit1GitHubUser = serde_json::from_str(&encoded)
        .map_err(|error| format!("Operit1 GitHub user_info 格式不正确：{error}"))?;
    let target = GitHubUser {
        id: source.id.to_string(),
        login: source.login,
        name: source.name,
        email: source.email,
        avatarUrl: source.avatarUrl,
        bio: source.bio,
        publicRepos: source.publicRepos,
        followers: source.followers,
        following: source.following,
    };
    let encoded = serde_json::to_string(&target)
        .map_err(|error| format!("Operit1 GitHub user_info 转换失败：{error}"))?;
    preferences.set(&key, encoded);
    Ok(())
}

/// Projects only adopted preferences through the real key and resource-path rewriter without modifying the legacy source map.
#[allow(non_snake_case)]
fn adoptedOperit1PreferenceEntries(
    preferences: &HashMap<String, Operit1PreferenceValue>,
    fileImportPlan: &SnapshotFileImportPlan,
) -> Result<Vec<(String, String)>, String> {
    preferences.iter()
        .filter(|(key, _)| !isOperit1UnadoptedPreferenceKey(key))
        .map(|(key, value)| value.toTargetPreferenceEntry(key, fileImportPlan))
        .collect()
}

/// Maps only adopted general preferences; dedicated legacy domain payloads remain in the parsed source archive.
#[allow(non_snake_case)]
fn datastorePreferenceMappings(paths: &RuntimeStorePaths) -> BTreeMap<String, PathBuf> {
    let mut mappings = BTreeMap::new();
    mappings.insert(
        "payload/files/datastore/tool_permissions.preferences_pb".to_string(),
        paths.tool_permissions_preferences_path(),
    );
    mappings.insert(
        "payload/files/datastore/user_preferences.preferences_pb".to_string(),
        paths.runtime_storage_path(USER_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/api_settings.preferences_pb".to_string(),
        paths.runtime_storage_path(API_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/display_preferences.preferences_pb".to_string(),
        paths.runtime_storage_path(DISPLAY_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/ui_preferences.preferences_pb".to_string(),
        paths.runtime_storage_path(UI_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/waifu_settings.preferences_pb".to_string(),
        paths.runtime_storage_path(WAIFU_SETTINGS_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/wake_word_preferences.preferences_pb".to_string(),
        paths.runtime_storage_path(WAKE_WORD_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/custom_emoji_settings.preferences_pb".to_string(),
        paths.runtime_storage_path(CUSTOM_EMOJI_SETTINGS_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/android_permission_preferences.preferences_pb".to_string(),
        paths.runtime_storage_path(ANDROID_PERMISSION_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/database_backup_settings.preferences_pb".to_string(),
        paths.runtime_storage_path(DATABASE_BACKUP_SETTINGS_PREFERENCES_PATH),
    );
    mappings.insert(
        "payload/files/datastore/github_auth_preferences.preferences_pb".to_string(),
        paths.runtime_storage_path(GITHUB_AUTH_PREFERENCES_PATH),
    );
    mappings
}
