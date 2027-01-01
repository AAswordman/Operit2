//! Versions preference creation, ownership transfer and retirement through DataStore migrations.
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

use crate::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeStateStore, Preferences, PreferencesDataStore,
    PreferencesDataStoreError, PreferencesSyncedEntry,
};
use crate::SyncOperationStore::SyncOperation;

const ROUTE_FILE: &str = "route_file:";
const ROUTES_PATH: &str = "runtime/sync/preference_routes.preferences.json";

const RETIRED_FILE: &str = "retired_file:";
const RETIRED_DIRECTORY: &str = "retired_directory:";

type LayoutStep = dyn Fn(u32, &mut PreferenceLayoutMigration<'_>) -> Result<(), PreferencesDataStoreError>
    + Send + Sync;

/// Commits a node's layout version and retirement declarations after its business migrations succeed.
pub struct PreferenceLayout {
    storage: Arc<dyn RuntimeStorageHost>,
    state: CoreNodeStateStore,
    schema: Option<(u32, Box<LayoutStep>)>,
}

/// Records the ordered storage operations for one layout migration step.
pub struct PreferenceLayoutMigration<'a> {
    pub storage: Arc<dyn RuntimeStorageHost>,
    steps: &'a mut Vec<LayoutOperation>,
}

type LayoutFuture = Pin<Box<dyn Future<Output = Result<(), PreferencesDataStoreError>> + Send>>;

enum LayoutOperation {
    Move { source: String, destination: PreferencesDataStore },
    Create(PreferencesDataStore),
    Run(LayoutFuture),
    Retire(String),
}

impl LayoutOperation {
    /// Executes one queued action, staging layout metadata when required.
    async fn execute(self, storage: &Arc<dyn RuntimeStorageHost>, state: &mut Preferences) -> Result<(), PreferencesDataStoreError> {
        match self {
            Self::Move { source, destination } => {
                if storage.exists(&source)? {
                    let original = PreferencesDataStore::newWithStorage(storage.clone(), source.as_str());
                    Box::pin(crate::Transaction::preference::move_to(&original, &destination)).await?;
                }
                state.set(&stringPreferencesKey(&format!("{ROUTE_FILE}{source}")), destination.path().to_string_lossy().into_owned());
            }
            Self::Create(store) => { Box::pin(store.data()).await?; }
            Self::Run(action) => action.await?,
            Self::Retire(key) => state.set(&stringPreferencesKey(&key), true),
        }
        Ok(())
    }
}

impl PreferenceLayout {
    /// Opens node-local layout progress independently of synchronized business preferences.
    pub fn new(storage: Arc<dyn RuntimeStorageHost>, path: &str) -> Self {
        Self {
            state: CoreNodeStateStore::newWithStorage(storage.clone(), path),
            storage,
            schema: None,
        }
    }

    /// Declares the ordered steps that must succeed before layout progress is committed.
    pub fn withSchema<F>(mut self, version: u32, migrate: F) -> Self
    where
        F: Fn(u32, &mut PreferenceLayoutMigration<'_>) -> Result<(), PreferencesDataStoreError>
            + Send
            + Sync
            + 'static,
    {
        self.schema = Some((version, Box::new(migrate)));
        self
    }

    /// Serializes layout migrations and publishes progress only after all steps succeed.
    async fn migrate(&self) -> Result<Preferences, PreferencesDataStoreError> {
        let Some((expected, migrate)) = &self.schema else { return self.state.data().await; };
        let (state, changed) = self.state.withTransaction(async {
            let mut state = self.state.committedData()?;
            let actual = PreferencesDataStore::readSchemaVersion(&state)?;
            if actual > *expected {
                return Err(PreferencesDataStoreError::SchemaVersionTooNew { actual, expected: *expected });
            }
            if actual == *expected { return Ok((state, false)); }
            for version in actual..*expected {
                let mut steps = Vec::new();
                let planned = migrate(version, &mut PreferenceLayoutMigration {
                    storage: self.storage.clone(),
                    steps: &mut steps,
                });
                // A callback error follows operations it already requested. Execute those in
                // order so recovery sees the same durable work and the first migration error.
                for step in steps {
                    step.execute(&self.storage, &mut state).await?;
                }
                planned?;
            }
            state.set(&PreferencesDataStore::schemaVersionKey(), *expected);
            self.state.writeStoredPreferencesUnlocked(&state).await?;
            self.state.publishCommitted(&state);
            Ok((state, true))
        }).await?;
        if changed { self.state.notifyChanged(); }
        Ok(state)
    }

    /// Completes all required layout steps before preference preparation or synchronization.
    pub async fn prepare(&self) -> Result<(), String> {
        let state = self.migrate().await.map_err(|error| error.to_string())?;
        let routes = CoreNodeStateStore::newWithStorage(self.storage.clone(), ROUTES_PATH);
        routes.edit(|current| {
            for (key, value) in state.iterEntries().filter(|(key, _)| [ROUTE_FILE, RETIRED_FILE, RETIRED_DIRECTORY].iter().any(|prefix| key.starts_with(prefix))) {
                current.set(&stringPreferencesKey(key), value.clone());
            }
        }).await.map_err(|error| error.to_string())
    }

    /// Layout preparation preserves immutable originals. Missing owners remain pending.
    pub async fn prepareOperations(
        &self,
        _history: &mut Vec<SyncOperation>,
        operations: &mut Vec<SyncOperation>,
    ) -> Result<usize, String> {
        self.prepare().await?;
        for operation in operations {
            if PreferencesSyncedEntry::operationPath(operation)
                .is_ok_and(|path| std::path::Path::new(&path) == self.state.path()) {
                return Err("Preference layout state is node-local and cannot be synchronized".into());
            }
        }
        Ok(0)
    }
}

impl PreferenceLayoutMigration<'_> {
    /// Queues async storage work before later layout operations and the version commit.
    pub fn run(&mut self, action: LayoutFuture) {
        self.steps.push(LayoutOperation::Run(action));
    }
    /// Schedules the complete move and routing rule for late original transactions.
    pub fn moveFile(&mut self, from: &str, to: &PreferencesDataStore) -> Result<(), PreferencesDataStoreError> {
        if from != to.path().to_string_lossy() {
            self.steps.push(LayoutOperation::Move { source: from.to_owned(), destination: to.clone() });
        }
        Ok(())
    }

    /// Schedules creation or upgrade using the destination owner's existing schema.
    pub fn create(&mut self, store: &PreferencesDataStore) -> Result<(), PreferencesDataStoreError> {
        self.steps.push(LayoutOperation::Create(store.clone()));
        Ok(())
    }

    /// Ends a source file's synchronization authority after its destination has been committed.
    pub fn retireFile(&mut self, path: &str) {
        self.steps.push(LayoutOperation::Retire(format!("{RETIRED_FILE}{path}")));
    }

    /// Ends a retired namespace's authority, including paths unknown to the local installation.
    pub fn retireDirectory(&mut self, directory: &str) {
        self.steps.push(LayoutOperation::Retire(format!("{RETIRED_DIRECTORY}{}/", directory.trim_end_matches('/'))));
    }
}

/// Resolves layout ownership for both stored snapshots and immutable transaction views.
pub fn routes(storage: Arc<dyn RuntimeStorageHost>) -> Result<BTreeMap<String, String>, String> {
    let values = CoreNodeStateStore::newWithStorage(storage, ROUTES_PATH).committedData().map_err(|error| error.to_string())?;
    let routes = values.iterEntries().filter_map(|(key, value)| {
        Some((key.strip_prefix(ROUTE_FILE)?.to_owned(), value.as_str()?.to_owned()))
    }).collect::<BTreeMap<_, _>>();
    let mut resolved = BTreeMap::new();
    for source in routes.keys() {
        resolved.insert(source.clone(), crate::Transaction::Migrations::resolve_path(&routes, source)?);
    }
    Ok(resolved)
}

/// Retirement is an explicit layout decision; unknown paths have no such disposition.
pub fn retirements(storage: Arc<dyn RuntimeStorageHost>) -> Result<BTreeSet<String>, String> {
    let values = CoreNodeStateStore::newWithStorage(storage, ROUTES_PATH).committedData().map_err(|e| e.to_string())?;
    Ok(values.iterEntries().filter_map(|(key, value)| {
        if value != &serde_json::Value::Bool(true) { return None; }
        key.strip_prefix(RETIRED_FILE).or_else(|| key.strip_prefix(RETIRED_DIRECTORY)).map(str::to_owned)
    }).collect())
}
