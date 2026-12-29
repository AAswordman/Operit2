//! Each worker publishes display fields under its own keys. Replicas never
//! participate in claiming, approving or executing a task.
use super::*;
use operit_host_api::{HostError, HostErrorKind, HostManager::HostManager, RuntimeStorageLayout::MOSS_TASKS_PREFERENCES_PATH};
use operit_store::PreferencesDataStore::{
    PreferencesDataStore, PreferencesDataStoreError, stringPreferencesKey,
};
use operit_tools::runtime_support::ToolRuntimeSupport;
use std::collections::BTreeMap;

const NOTIFICATION_RECEIPTS: &str = "runtime/moss/task-notifications.json";
const RETRY_INTERVAL_MS: i64 = 120_000;

/// Successful receipts retain their existing string representation. Failures
/// persist only a classification and deadline, never task text or host stderr.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum NotificationReceipt {
    Delivered(String),
    Failed { token: String, failure: NotificationFailure },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum NotificationFailure {
    NotFound,
    PermissionDenied,
    Timeout { #[serde(rename = "retryAt")] retry_at: i64 },
    General { #[serde(rename = "retryAt")] retry_at: i64 },
}

impl NotificationReceipt {
    fn outcome(token: &str, result: Result<(), HostError>, now: i64) -> Self {
        let Err(error) = result else { return Self::Delivered(token.into()); };
        let retry_at = now.saturating_add(RETRY_INTERVAL_MS);
        let failure = match error.kind {
            HostErrorKind::NotFound => NotificationFailure::NotFound,
            HostErrorKind::PermissionDenied => NotificationFailure::PermissionDenied,
            HostErrorKind::Timeout => NotificationFailure::Timeout { retry_at },
            HostErrorKind::General => NotificationFailure::General { retry_at },
        };
        Self::Failed { token: token.into(), failure }
    }

    fn due(&self, current: &str, now: i64) -> bool {
        match self {
            Self::Delivered(token) => token != current,
            Self::Failed { token, .. } if token != current => true,
            Self::Failed { failure, .. } => match failure {
                NotificationFailure::NotFound | NotificationFailure::PermissionDenied => false,
                NotificationFailure::Timeout { retry_at } | NotificationFailure::General { retry_at } => now >= *retry_at,
            },
        }
    }
}

type Receipts = BTreeMap<String, NotificationReceipt>;

/// One observer owns these receipts. Retain an unwritten result in that
/// observer until its atomic write succeeds, including across storage errors.
fn flush_receipts(storage: &dyn RuntimeStorageHost, receipts: &mut Receipts, unwritten: &mut Receipts) -> Result<(), String> {
    if unwritten.is_empty() { return Ok(()); }
    receipts.extend(unwritten.clone());
    let bytes = serde_json::to_vec(receipts).map_err(|e| e.to_string())?;
    storage.writeBytesAtomically(NOTIFICATION_RECEIPTS, &bytes).map_err(|e| e.to_string())?;
    unwritten.clear();
    Ok(())
}

pub(crate) fn store(storage: Arc<dyn RuntimeStorageHost>) -> PreferencesDataStore {
    PreferencesDataStore::newWithStorage(storage, MOSS_TASKS_PREFERENCES_PATH)
        .withSchema(1, |from, _| match from {
            0 => Ok(()),
            _ => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        })
}

pub(super) fn public_view(task: &Schedule, worker: &str) -> Value {
    let mut view = task.view(None, currentTimeMillis());
    let fields = view.as_object_mut().expect("schedule views are objects");
    fields.retain(|key, _| matches!(key.as_str(),
        "id" | "title" | "background" | "enabled" | "nextRunAt" | "dueAt" | "status"
        | "completedSteps" | "revision" | "updatedAt" | "stage" | "result" | "milestones"
        | "summary" | "requestId" | "nodeId" | "wakeAt" | "group" | "steps" | "plan" | "browser"
        | "attempt" | "failure" | "artifacts" | "priority" | "hasFullAnswer" | "externalAgent" | "terminalNode"));
    view["worker"] = json!(worker);
    view["snapshot"] = json!(true);
    view
}

pub(crate) fn capabilities(host: &HostManager) -> Value {
    json!({
        "browser": host.managedBrowserHost.is_some(),
        "terminal": host.terminalHost.is_some(),
        "files": host.fileSystemHost.is_some(),
        "ui": host.uiAutomationHost.is_some(),
    })
}

// Internal coordination flags belong to the task directory, not to the
// host-capability receipt verified by the device settings panel.
pub(crate) fn directory_features(host: &HostManager) -> Value {
    let mut result = capabilities(host);
    result["inspectSteps"] = Value::Bool(true);
    // No executable list, launch options, paths or user profile names in Space.
    if let Some(terminal) = &host.terminalHost {
        if let Ok(settings) = terminal.terminalProfileSettings() {
            result["terminalRevision"] = json!(settings.revision);
        }
    }
    result
}

pub(crate) fn catalog(storage: Arc<dyn RuntimeStorageHost>) -> Result<Value, String> {
    let data = store(storage).data().map_err(|e| e.to_string())?;
    let mut devices = json!({});
    for (name, value) in data.iterEntries() {
        if let Some(node) = name.strip_prefix("capabilities/") {
            devices[node] = value.clone();
        }
    }
    Ok(devices)
}

fn publish(storage: Arc<dyn RuntimeStorageHost>, worker: &str, host: &HostManager, tasks: &[Schedule]) -> Result<(), String> {
    let prefix = format!("worker/{worker}/");
    let mut views: BTreeMap<_, _> = tasks.iter()
        .map(|task| (format!("{prefix}{}", task.spec.id), public_view(task, worker)))
        .collect();
    views.insert(format!("capabilities/{worker}"), directory_features(host));
    let preferences = store(storage);
    let prior = preferences.data().map_err(|e| e.to_string())?;
    let mut stale = Vec::new();
    for (name, value) in prior.iterEntries() {
        if name.starts_with(&prefix) && !value.is_null() && !views.contains_key(name) {
            stale.push(stringPreferencesKey(name));
        }
    }
    let changed = views.into_iter()
        .map(|(name, view)| (stringPreferencesKey(&name), view))
        .filter(|(key, view)| prior.get(key) != Some(view))
        .collect::<Vec<_>>();
    if changed.is_empty() && stale.is_empty() { return Ok(()); }
    preferences.edit(|data| {
        for key in stale { data.remove(&key); }
        for (key, view) in changed { data.set(&key, view); }
    }).map_err(|e| e.to_string())
}

pub(crate) fn snapshot(storage: Arc<dyn RuntimeStorageHost>) -> Result<Value, String> {
    let data = store(storage).data().map_err(|e| e.to_string())?;
    Ok(views(data))
}

pub(crate) fn task_flow(storage: Arc<dyn RuntimeStorageHost>) -> operit_store::PreferencesDataStore::StateFlow<Value> {
    use operit_store::PreferencesDataStore::{CoroutineScope, SharingStarted};
    store(storage).dataFlow().map(views)
        .stateIn(CoroutineScope, SharingStarted::Lazily, Value::Array(Vec::new()))
}

fn views(data: operit_store::PreferencesDataStore::Preferences) -> Value {
    let mut views: Vec<Value> = data.iterEntries()
        .filter(|(name, item)| {
            let (Some(worker), Some(id)) = (item["worker"].as_str(), item["id"].as_str()) else { return false; };
            *name == format!("worker/{worker}/{id}") && item["snapshot"] == true
        })
        .map(|(_, item)| item.clone()).collect();
    views.sort_by_key(|item| item["updatedAt"].as_i64());
    Value::Array(views)
}

/// Limit the chat overlay to a public, active tab. Avoid building a full
/// task overview or contacting the other devices on every UI refresh.
pub(crate) fn active_browser(storage: Arc<dyn RuntimeStorageHost>) -> Result<Value, String> {
    let data = store(storage).data().map_err(|e| e.to_string())?;
    let latest = data.iterEntries()
        .filter(|(name, task)| {
            let (Some(worker), Some(id)) = (task["worker"].as_str(), task["id"].as_str()) else { return false; };
            *name == format!("worker/{worker}/{id}") && task["snapshot"] == true
                && matches!(task["status"].as_str(), Some("running" | "waiting_login" | "waiting_user"))
                && task["browser"].is_object()
        })
        .max_by_key(|(_, task)| task["updatedAt"].as_i64());
    Ok(match latest {
        Some((_, task)) => json!({"browser":task["browser"],"title":task["title"]}),
        None => Value::Null,
    })
}

fn notification(status: &str) -> Option<&'static str> {
    match status {
        "waiting_approval" => Some("有一项操作待你审批"),
        "waiting_user" => Some("需要你补充信息"),
        "waiting_login" => Some("请在浏览器中完成登录"),
        "waiting_device" => Some("正在等待设备上线"),
        "waiting_event" => Some("正在等待后续事件"),
        "interrupted" => Some("任务中断，请核实进度"),
        "completed" => Some("后台任务已完成"),
        "failed" => Some("任务未完成，可查看已保存的进度"),
        _ => None,
    }
}

async fn notify(host: &HostManager, storage: Arc<dyn RuntimeStorageHost>, unwritten: &mut Receipts) -> Result<(), String> {
    let mut receipts: Receipts = if storage.exists(NOTIFICATION_RECEIPTS).map_err(|e| e.to_string())? {
        let bytes = storage.readBytes(NOTIFICATION_RECEIPTS).map_err(|e| e.to_string())?;
        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?
    } else { BTreeMap::new() };
    flush_receipts(storage.as_ref(), &mut receipts, unwritten)?;
    let views = snapshot(storage.clone())?;
    for task in views.as_array().unwrap() {
        let Some(status) = task["status"].as_str() else { continue };
        if !task["group"].is_null() && status == "completed" { continue; }
        let Some(text) = notification(status) else { continue };
        let (Some(worker), Some(id), Some(revision), Some(title), Some(at)) = (
            task["worker"].as_str(), task["id"].as_str(), task["revision"].as_str(),
            task["title"].as_str(), task["updatedAt"].as_i64(),
        ) else { continue };
        let key = format!("{worker}/{id}");
        let token = task["requestId"].as_str().unwrap_or(revision);
        let now = currentTimeMillis();
        if receipts.get(&key).is_some_and(|prior| !prior.due(token, now)) { continue; }
        if now.saturating_sub(at) > 86_400_000 && matches!(status, "completed" | "failed") {
            continue;
        }
        // Keep notifications free of questions, approval payloads and tool output.
        let result = super::super::PreparedChatDeliveryService::send(
            host, MOSS_CHAT_ID, "MOSS", &format!("{title} · {text}"),
        ).await;
        if let Err(error) = &result {
            operit_util::AppLogger::AppLogger::w("MossTaskNotification", &format!("kind={:?} {error}", error.kind));
        }
        unwritten.insert(key, NotificationReceipt::outcome(token, result, currentTimeMillis()));
        // Do not begin another side effect before recording this response.
        flush_receipts(storage.as_ref(), &mut receipts, unwritten)?;
    }
    Ok(())
}

pub(crate) async fn observe_tasks(
    workers: &Workers,
    host: &HostManager,
    support: &dyn ToolRuntimeSupport,
    unwritten: &mut Receipts,
) -> Result<(), String> {
    let storage = host.runtimeStorageHost.clone().ok_or("Moss task storage is unavailable.")?;
    let worker = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
    // A newly paired device can advertise Host support before Moss is first opened.
    if CoreNodeBindingStore::new(storage.clone())?.bindingOptional(MOSS_CHAT_ID)?.is_none() {
        let preferences = store(storage);
        let key = stringPreferencesKey(&format!("capabilities/{worker}"));
        let features = directory_features(host);
        if preferences.data().map_err(|err| err.to_string())?.get(&key) != Some(&features) {
            preferences.edit(|data| { data.set(&key, features); }).map_err(|err| err.to_string())?;
        }
        return Ok(());
    }
    if let Err(error) = workers.wake(storage.as_ref(), support) {
        operit_util::AppLogger::AppLogger::w("MossDeviceWait", &error);
    }
    let tasks = load(storage.as_ref())?;
    publish(storage.clone(), &worker, host, &tasks)?;
    notify(host, storage, unwritten).await
}

#[cfg(test)]
mod notification_tests {
    use super::*;

    #[test]
    fn device_settings_and_coordinator_features_have_distinct_schemas() {
        let host = HostManager::default();
        let mut catalog = directory_features(&host);
        assert_eq!(catalog.as_object_mut().unwrap().remove("inspectSteps"), Some(json!(true)));
        assert_eq!(catalog, capabilities(&host));
        assert_eq!(catalog.as_object().unwrap().len(), 4);
    }

    #[tokio::test]
    async fn unavailable_host_and_permission_denials_survive_restart_without_claiming_delivery() {
        let host = HostManager::default();
        let unavailable = crate::services::PreparedChatDeliveryService::send(
            &host, MOSS_CHAT_ID, "MOSS", "private notification",
        ).await.unwrap_err();
        assert_eq!(unavailable.kind, HostErrorKind::NotFound);
        let denied = HostError { kind: HostErrorKind::PermissionDenied, message: "private notification".into() };
        let mut receipts: Receipts = serde_json::from_str(r#"{"desktop/old":"sent"}"#).unwrap();
        let mut unwritten = BTreeMap::from([
            ("linux/task".to_owned(), NotificationReceipt::outcome("event", Err(unavailable), 1)),
            ("phone/task".to_owned(), NotificationReceipt::outcome("event", Err(denied), 1)),
        ]);
        let root = std::env::temp_dir().join(format!("moss-notices-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let open = || operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces"));
        // A storage failure must retry the receipt write before any new send.
        std::fs::create_dir(root.join("runtime")).unwrap();
        std::fs::write(root.join("runtime/moss"), b"blocked").unwrap();
        assert!(flush_receipts(&open(), &mut receipts, &mut unwritten).is_err());
        assert_eq!(unwritten.len(), 2);
        std::fs::remove_file(root.join("runtime/moss")).unwrap();
        flush_receipts(&open(), &mut receipts, &mut unwritten).unwrap();
        assert!(unwritten.is_empty());
        let bytes = open().readBytes(NOTIFICATION_RECEIPTS).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("private notification"));
        let loaded: Receipts = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(receipts, loaded);
        assert!(matches!(&loaded["desktop/old"], NotificationReceipt::Delivered(token) if token == "sent"));
        assert!(!loaded["desktop/old"].due("sent", i64::MAX));
        for key in ["linux/task", "phone/task"] {
            assert!(matches!(&loaded[key], NotificationReceipt::Failed { .. }));
            assert!(!loaded[key].due("event", i64::MAX));
            assert!(loaded[key].due("next-event", 2));
        }
    }

    #[test]
    fn transient_failure_has_a_durable_deadline_and_success_stops_retries() {
        for error in [HostError::timeout("host timeout"), HostError::new("service busy")] {
            let receipt = NotificationReceipt::outcome("event", Err(error), 500);
            let bytes = serde_json::to_vec(&receipt).unwrap();
            let loaded: NotificationReceipt = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(loaded, receipt);
            assert!(!loaded.due("event", 500 + RETRY_INTERVAL_MS - 1));
            assert!(loaded.due("event", 500 + RETRY_INTERVAL_MS));
            assert!(loaded.due("new-event", 501));
            let delivered = NotificationReceipt::outcome("event", Ok(()), 500 + RETRY_INTERVAL_MS);
            assert!(!delivered.due("event", i64::MAX));
        }
    }
}
