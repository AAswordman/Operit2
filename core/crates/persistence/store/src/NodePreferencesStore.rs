//! Node-owned state and secret records; replication stays in PreferencesDataStore.
use super::*;
use crate::RuntimeStorageHost::storageOperation;

#[derive(Clone)]
/// Stores persistent state that belongs only to one CoreNode.
pub struct CoreNodeStateStore {
    pub(super) inner: PreferencesDataStore,
}

// Both local state and credentials use the same cache/publication contract.
// These entry points keep preference replication out of endpoint-only binaries.
macro_rules! node_local_preferences_api {
    () => {
        /// Reads node-local state and persists any required schema migration.
        pub async fn data(&self) -> Result<Preferences, PreferencesDataStoreError> {
            self.inner.dataWithScope::<true>().await
        }

        /// Reads node-local state with an in-memory schema projection and no disk writes.
        pub fn committedData(&self) -> Result<Preferences, PreferencesDataStoreError> {
            self.inner.committedData()
        }

        /// Reports the schema version of the read-only node snapshot.
        pub fn schemaVersion(&self) -> Result<u32, PreferencesDataStoreError> {
            PreferencesDataStore::readSchemaVersion(&self.committedData()?)
        }

        /// Applies and persists one node-local edit.
        pub async fn edit<F: FnOnce(&mut Preferences)>(&self, transform: F) -> Result<(), PreferencesDataStoreError> {
            self.try_edit_result(|preferences| { transform(preferences); Ok(()) }).await
        }

        /// Applies an edit and returns the callback's result after persistence.
        pub async fn edit_result<F: FnOnce(&mut Preferences) -> T, T>(&self, transform: F) -> Result<T, PreferencesDataStoreError> {
            self.try_edit_result(|preferences| Ok(transform(preferences))).await
        }

        /// Persists an edit only when the callback succeeds.
        pub async fn try_edit_result<F, T, E>(&self, transform: F) -> Result<T, E>
        where F: FnOnce(&mut Preferences) -> Result<T, E>, E: From<PreferencesDataStoreError> {
            self.inner.try_edit_result_internal::<true, _, _, _>(transform, false).await
        }

        /// Applies and persists an explicit node-local migration.
        pub async fn migrate<F, T, E>(&self, transform: F) -> Result<T, E>
        where F: FnOnce(&mut Preferences) -> Result<T, E>, E: From<PreferencesDataStoreError> {
            self.try_edit_result(transform).await
        }

        /// Replaces the node-local snapshot atomically.
        pub async fn replace(&self, preferences: Preferences) -> Result<(), PreferencesDataStoreError> {
            self.inner.replaceWithScope::<true>(preferences).await
        }

        /// Replaces the node-local snapshot through the same atomic publication as ordinary edits.
        pub async fn replaceRecoverably(&self, preferences: Preferences) -> Result<(), PreferencesDataStoreError> {
            self.replace(preferences).await
        }
    };
}

impl CoreNodeStateStore {
    node_local_preferences_api!();

    /// Returns the process-local publication revision shared by all handles to this record.
    pub(crate) fn revision(&self) -> u64 {
        self.inner.changeSignal.version.load(Ordering::Acquire)
    }

    /// Reads node-local records directly on constrained hosts. Validate the
    /// schema first; older snapshots are projected in memory.
    pub fn typedEntries<T: serde::de::DeserializeOwned>(&self) -> Result<Vec<(String, T)>, PreferencesDataStoreError> {
        self.typedEntriesMatching(None)
    }

    /// Decode only the requested node-local record; unrelated payloads are
    /// skipped without constructing JSON trees or typed records.
    pub fn typedEntry<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>, PreferencesDataStoreError> {
        self.typedEntriesMatching(Some(key)).map(|mut entries| entries.pop().map(|(_, record)| record))
    }

    /// Checks encoded schema metadata without decoding unrelated application records.
    fn encodedNodeSchemaIsCurrent(&self, bytes: &[u8]) -> Result<bool, PreferencesDataStoreError> {
        #[derive(Deserialize)]
        struct Header {
            #[serde(default, rename = "__operit_preferences_schema_version", deserialize_with = "nodeSchemaVersionPresent")]
            version: Option<Value>,
        }
        let header: Header = serde_json::from_slice(bytes)?;
        self.nodeSchemaIsCurrent(header.version)
    }

    /// Validates the stored schema metadata against this handle.
    fn nodeSchemaIsCurrent(&self, version: Option<Value>) -> Result<bool, PreferencesDataStoreError> {
        let mut probe = emptyPreferences();
        if let Some(version) = version {
            probe.set(&PreferencesDataStore::schemaVersionKey(), version);
        }
        self.inner.schemaIsCurrent(&probe)
    }

    /// Reads selected records without initializing an absent node-local collection.
    fn typedEntriesMatching<T: serde::de::DeserializeOwned>(&self, only: Option<&str>) -> Result<Vec<(String, T)>, PreferencesDataStoreError> {
        let retain = self.inner.storageHost.retainPreferencesCache();
        if !retain {
            let Some(bytes) = self.inner.readStoredSnapshot()? else { return Ok(Vec::new()); };
            if !bytes.iter().all(u8::is_ascii_whitespace) {
                if self.encodedNodeSchemaIsCurrent(&bytes)? {
                    return deserializeTypedNodeEntries(&bytes, only).map_err(Into::into);
                }
            }
        } else if !self.inner.storageHost.exists(&self.inner.storagePath)? {
            return Ok(Vec::new());
        }
        self.committedData()?.iterEntries()
            .filter(|(key, _)| *key != PREFERENCES_SCHEMA_VERSION_KEY_NAME && only.is_none_or(|selected| *key == selected))
            .map(|(key, value)| T::deserialize(value).map(|value| (key.to_owned(), value)).map_err(Into::into))
            .collect()
    }

    /// Inspect a consistent encoded snapshot without copying its payloads.
    /// Borrowed values remain tied to these immutable bytes during the callback.
    pub fn withEncodedEntries<R>(
        &self, read: impl FnOnce(BTreeMap<String, &serde_json::value::RawValue>) -> R,
    ) -> Result<R, PreferencesDataStoreError> {
        let bytes = self.encodedNodeEntriesBytes()?;
        Ok(read(decodeNodeEntries(&bytes)?))
    }

    /// Releases schema and decoder frames before invoking an arbitrary reader.
    #[inline(never)]
    fn encodedNodeEntriesBytes(&self) -> Result<Vec<u8>, PreferencesDataStoreError> {
        let current = if !self.inner.storageHost.retainPreferencesCache() {
            if let Some(bytes) = self.inner.readStoredSnapshot()? {
                if bytes.iter().all(u8::is_ascii_whitespace) { None } else {
                    self.encodedNodeSchemaIsCurrent(&bytes)?.then_some(bytes)
                }
            } else { None }
        } else { None };
        let bytes = match current {
            Some(bytes) => bytes,
            None => {
                let preferences = self.committedData()?;
                serde_json::to_vec(&preferences.iterEntries().collect::<BTreeMap<_, _>>())?
            }
        };
        Ok(bytes)
    }

    /// Visits one committed file generation on the storage Host, with bounded range reads
    /// for current node-local records. Callbacks must not reacquire this file's owner.
    pub async fn visitEncodedEntries<T: Send + 'static, R: Send + 'static>(
        &self,
        mut state: T,
        mut visit: impl FnMut(&mut T, &str, &serde_json::value::RawValue) -> Result<(), String> + Send + 'static,
        finish: impl FnOnce(T) -> Result<R, String> + Send + 'static,
    ) -> Result<R, PreferencesDataStoreError> {
        let store = self.clone();
        let owner = self.inner.sharedState.transaction.clone().lock_owned().await;
        storageOperation(self.inner.storageHost.as_ref(), "preferences.node.visit", move || {
            let mut visit = |key: &str, value: &serde_json::value::RawValue| visit(&mut state, key, value);
            let retain = store.inner.storageHost.retainPreferencesCache();
            if !retain && store.visitCurrentEncodedFile(&mut visit)? {
                drop(owner);
            } else {
                let (preferences, migrated) = store.readNodeVisitSnapshot(retain)?;
                drop(owner);
                if migrated { store.inner.notifyChanged(); }
                for (key, value) in preferences.iterEntries().collect::<BTreeMap<_, _>>() {
                    if !matches!(key, PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY) {
                        let raw = serde_json::value::to_raw_value(value)?;
                        visit(key, &raw).map_err(PreferencesDataStoreError::Message)?;
                    }
                }
            }
            finish(state).map_err(PreferencesDataStoreError::Message)
        }).await?
    }

    /// Validates the complete range stream before emitting callbacks for its current schema.
    fn visitCurrentEncodedFile(
        &self, mut visit: impl FnMut(&str, &serde_json::value::RawValue) -> Result<(), String>,
    ) -> Result<bool, PreferencesDataStoreError> {
        let host = self.inner.storageHost.as_ref();
        let path = &self.inner.storagePath;
        if !host.exists(path)? { return Ok(false); }
        #[derive(Deserialize)]
        struct Header {
            #[serde(default, rename = "__operit_preferences_schema_version", deserialize_with = "nodeSchemaVersionPresent")]
            version: Option<Value>,
            #[serde(default, rename = "__operit_preferences_replication", deserialize_with = "nodeEntryFieldPresent")]
            replication: bool,
        }
        let header = (|| -> Result<Header, serde_json::Error> {
            let mut decoder = serde_json::Deserializer::from_reader(NodePreferenceReader::new(host, path));
            let header = Header::deserialize(&mut decoder)?;
            decoder.end()?;
            Ok(header)
        })();
        let header = match header {
            Ok(header) => header,
            Err(error) if error.is_eof() => return Ok(false), // Empty legacy files use the snapshot path.
            Err(error) => return Err(error.into()),
        };
        if !self.nodeSchemaIsCurrent(header.version)? || header.replication { return Ok(false); }
        let mut decoder = serde_json::Deserializer::from_reader(NodePreferenceReader::new(host, path));
        serde::de::Deserializer::deserialize_map(&mut decoder, EncodedNodeEntryVisitor(&mut visit))?;
        decoder.end()?;
        Ok(true)
    }

    /// Reads or migrates a plain node-local snapshot under the Host visit's file owner.
    fn readNodeVisitSnapshot(&self, retain: bool) -> Result<(Preferences, bool), PreferencesDataStoreError> {
        let mut preferences = match self.inner.retainedSnapshot() {
            Some(preferences) => preferences,
            None => self.inner.readFromStorage()?,
        };
        let migrated = self.inner.migratePreferencesToCurrentSchema(&mut preferences)?;
        if migrated {
            let bytes = self.inner.encodePlaintextPreferences(&preferences)?;
            self.inner.storageHost.writeBytesAtomically(&self.inner.storagePath, &bytes)?;
        }
        preferences.pendingMutations.clear();
        preferences.view = None;
        if retain { self.inner.publishCommitted(&preferences); }
        self.inner.releaseNodeLocalCacheUnlocked();
        Ok((preferences, migrated))
    }

    /// Replace one record without expanding unrelated JSON on constrained hosts.
    /// The shared transaction and atomic host publication remain the commit boundary.
    pub async fn setTypedEntry<T: Serialize>(&self, key: &str, value: &T) -> Result<(), PreferencesDataStoreError> {
        self.editTypedEntry(key, Some(value), false).await
    }

    /// Atomically merge immutable records while retaining unrelated payloads as raw JSON.
    /// Every existing value and duplicate in the batch must agree before publication.
    pub async fn mergeImmutableEntries<T: Serialize + serde::de::DeserializeOwned + PartialEq>(
        &self, incoming: &[(&str, &T)],
    ) -> Result<(), PreferencesDataStoreError> {
        let conflict = || PreferencesDataStoreError::Message("Conflicting immutable entry".into());
        for (key, _) in incoming {
            if matches!(*key, PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY) {
                return Err(PreferencesDataStoreError::Message("Reserved immutable entry key".into()));
            }
        }
        crate::SyncOperationStore::CommitNotices::new().scope(async {
            let notifyAfterTransaction = self.inner.withTransaction(async {
                if !self.inner.storageHost.retainPreferencesCache() {
                    self.inner.releaseNodeLocalCacheUnlocked();
                    let bytes = self.readEncodedEntriesForEdit().await?;
                    let entries: BTreeMap<String, &serde_json::value::RawValue> = if bytes.iter().all(u8::is_ascii_whitespace) {
                        BTreeMap::new()
                    } else { serde_json::from_slice(&bytes)? };
                    let version = entries.get(PREFERENCES_SCHEMA_VERSION_KEY_NAME)
                        .map(|version| serde_json::from_str(version.get())).transpose()?;
                    if self.nodeSchemaIsCurrent(version)? && !entries.contains_key(PREFERENCES_REPLICATION_KEY) {
                        let mut added = BTreeMap::new();
                        for &(key, value) in incoming {
                            if let Some(old) = entries.get(key) {
                                let old: T = serde_json::from_str(old.get())?;
                                if &old != value { return Err(conflict()); }
                            } else if let Some(old) = added.insert(key, value) {
                                if old != value { return Err(conflict()); }
                            }
                        }
                        if added.is_empty() { return Ok(false); }
                        let merged = NodeEntryBatch { entries: &entries, added: &added };
                        let mut content = PreferencesJsonBuffer { bytes: Vec::new(), measured: 0, countOnly: true, bounded: true, compact: false, inString: false, escaped: false };
                        let encode = |output: &mut PreferencesJsonBuffer| merged.serialize(&mut serde_json::Serializer::with_formatter(
                            output, serde_json::ser::CompactFormatter));
                        encode(&mut content)?;
                        content.bytes.try_reserve_exact(content.measured)
                            .map_err(|_| std::io::Error::from(std::io::ErrorKind::OutOfMemory))?;
                        content.countOnly = false;
                        encode(&mut content)?;
                        drop(added);
                        drop(entries);
                        drop(bytes);
                        self.publishNodeEntries(content.bytes).await?;
                        return Ok(false); // The Host queued the commit notice.
                    }
                }
                let (_, changed) = self.inner.editOwned::<true, _, _, PreferencesDataStoreError>(|preferences| {
                    for &(key, value) in incoming {
                        let key = stringPreferencesKey(key);
                        if let Some(old) = preferences.get(&key) {
                            if T::deserialize(old)? != *value { return Err(conflict()); }
                        } else { preferences.set(&key, serde_json::to_value(value)?); }
                    }
                    Ok(())
                }, false).await?;
                Ok::<_, PreferencesDataStoreError>(changed)
            }).await?;
            if notifyAfterTransaction { self.inner.notifyChanged(); }
            Ok(())
        }).await
    }

    /// Remove one record through the same transaction without decoding its neighbours.
    pub async fn removeEntry(&self, key: &str) -> Result<(), PreferencesDataStoreError> {
        self.editTypedEntry::<Value>(key, None, false).await
    }

    /// Compact legacy whitespace in mutable application records in the same
    /// atomic replacement. Opt-in only: immutable/raw-addressed entries retain
    /// their original bytes through setTypedEntry and mergeImmutableEntries.
    pub async fn setTypedEntryCompactingJson<T: Serialize>(&self, key: &str, value: &T) -> Result<(), PreferencesDataStoreError> {
        self.editTypedEntry(key, Some(value), true).await
    }

    /// Writes one typed replacement through the node-local transaction.
    async fn editTypedEntry<T: Serialize>(&self, key: &str, value: Option<&T>, compactEntries: bool) -> Result<(), PreferencesDataStoreError> {
        crate::SyncOperationStore::CommitNotices::new().scope(async {
            let notifyAfterTransaction = self.inner.withTransaction(async {
                if !self.inner.storageHost.retainPreferencesCache()
                    && !matches!(key, PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY) {
                    self.inner.releaseNodeLocalCacheUnlocked();
                    let bytes = self.readEncodedEntriesForEdit().await?;
                    let entries: BTreeMap<String, &serde_json::value::RawValue> = if bytes.iter().all(u8::is_ascii_whitespace) {
                        BTreeMap::new()
                    } else { serde_json::from_slice(&bytes)? };
                    let version = entries.get(PREFERENCES_SCHEMA_VERSION_KEY_NAME)
                        .map(|version| serde_json::from_str(version.get())).transpose()?;
                    if self.nodeSchemaIsCurrent(version)? && !entries.contains_key(PREFERENCES_REPLICATION_KEY) {
                        let replacement = NodeEntryReplacement { entries: &entries, key, value };
                        let mut content = PreferencesJsonBuffer { bytes: Vec::new(), measured: 0, countOnly: true, bounded: true, compact: false, inString: false, escaped: false };
                        content.compact = compactEntries;
                        let encode = |output: &mut PreferencesJsonBuffer| {
                            replacement.serialize(&mut serde_json::Serializer::with_formatter(output, serde_json::ser::CompactFormatter))
                        };
                        encode(&mut content)?;
                        content.bytes.try_reserve_exact(content.measured)
                            .map_err(|_| std::io::Error::from(std::io::ErrorKind::OutOfMemory))?;
                        content.countOnly = false;
                        encode(&mut content)?;
                        if content.bytes == bytes { return Ok(false); }
                        drop(entries);
                        drop(bytes);
                        self.publishNodeEntries(content.bytes).await?;
                        return Ok(false); // The Host queued the commit notice.
                    }
                }
                let encoded = value.map(serde_json::to_value).transpose()?;
                let (_, changed) = self.inner.editOwned::<true, _, _, PreferencesDataStoreError>(|preferences| {
                    let key = stringPreferencesKey(key);
                    match encoded {
                        Some(value) => preferences.set(&key, value),
                        None => { preferences.remove(&key); }
                    }
                    Ok(())
                }, false).await?;
                Ok::<_, PreferencesDataStoreError>(changed)
            }).await?;
            if notifyAfterTransaction { self.inner.notifyChanged(); }
            Ok(())
        }).await
    }

    /// Reads the raw file on the Host while retaining the current file owner.
    async fn readEncodedEntriesForEdit(&self) -> Result<Vec<u8>, PreferencesDataStoreError> {
        let lease = FILE_OWNER.with(Arc::clone);
        let host = self.inner.storageHost.clone();
        let path = self.inner.storagePath.clone();
        let bytes = storageOperation(self.inner.storageHost.as_ref(), "preferences.node.read", move || {
            let _lease = lease;
            if host.exists(&path)? { host.readBytes(&path) } else { Ok(Vec::new()) }
        }).await??;
        Ok(bytes)
    }

    /// Publishes encoded entries and queues the notice within the same admitted Host operation.
    async fn publishNodeEntries(&self, bytes: Vec<u8>) -> Result<(), PreferencesDataStoreError> {
        let lease = FILE_OWNER.with(Arc::clone);
        let store = self.inner.clone();
        storageOperation(self.inner.storageHost.as_ref(), "preferences.node.write", move || {
            let _lease = lease;
            store.storageHost.writeBytesAtomically(&store.storagePath, &bytes)?;
            store.notifyChanged();
            Ok::<_, PreferencesDataStoreError>(())
        }).await?
    }

    /// Deletes a node-local record and its shared preferences snapshot together.
    pub async fn delete(&self) -> Result<(), PreferencesDataStoreError> {
        crate::SyncOperationStore::CommitNotices::new().scope(self.inner.withTransaction(async {
            let lease = FILE_OWNER.with(Arc::clone);
            let store = self.inner.clone();
            storageOperation(self.inner.storageHost.as_ref(), "preferences.node.delete", move || {
                let _lease = lease;
                if store.storageHost.exists(&store.storagePath)? {
                    store.storageHost.delete(&store.storagePath, false)?;
                }
                store.publishCommitted(&emptyPreferences());
                store.notifyChanged();
                Ok::<_, PreferencesDataStoreError>(())
            }).await?
        })).await
    }

    /// Declares a one-time schema migration for node-local state.
    #[allow(non_snake_case)]
    pub fn withSchema<F>(mut self, currentVersion: u32, migrate: F) -> Self
    where F: Fn(u32, &mut Preferences) -> Result<(), PreferencesDataStoreError> + Send + Sync + 'static {
        self.inner.schema = Some(PreferencesSchema { currentVersion,
            migrate: Arc::new(crate::Transaction::migration::Definition::from_node_preferences(migrate)) });
        self
    }

    /// Opens node-local state through an explicit runtime storage host.
    #[allow(non_snake_case)]
    pub fn newWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        storagePath: impl Into<String>,
    ) -> Self {
        Self {
            inner: PreferencesDataStore::newNodeLocalWithStorage(storageHost, storagePath, false),
        }
    }
}

/// Decodes the outer map and removes reserved keys before invoking a reader.
#[inline(never)]
fn decodeNodeEntries(bytes: &[u8]) -> Result<BTreeMap<String, &serde_json::value::RawValue>, serde_json::Error> {
    let mut entries: BTreeMap<String, &serde_json::value::RawValue> = serde_json::from_slice(bytes)?;
    entries.remove(PREFERENCES_SCHEMA_VERSION_KEY_NAME);
    entries.remove(PREFERENCES_REPLICATION_KEY);
    Ok(entries)
}

/// Distinguishes an absent schema version from an explicit invalid JSON null.
fn nodeSchemaVersionPresent<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(decoder).map(Some)
}

/// Reports whether replication metadata was present in the encoded snapshot.
fn nodeEntryFieldPresent<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(decoder)?;
    Ok(true)
}

/// Keep decompression bounded to the Host's range window and a 512-byte
/// buffer; a page export never needs the complete expanded policy allocation.
struct NodePreferenceReader<'a> {
    storage: &'a dyn RuntimeStorageHost,
    pub(crate) path: &'a str,
    buffer: Vec<u8>,
    next: usize,
    offset: u64,
}
impl<'a> NodePreferenceReader<'a> {
    fn new(storage: &'a dyn RuntimeStorageHost, path: &'a str) -> Self {
        Self { storage, path, buffer: Vec::new(), next: 0, offset: 0 }
    }
}
impl std::io::Read for NodePreferenceReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() { return Ok(0); }
        if self.next == self.buffer.len() {
            self.buffer = Vec::new(); // Release the old block before Host decompression.
            self.buffer = self.storage.readBytesRange(self.path, self.offset, 512)
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            self.offset += self.buffer.len() as u64;
            self.next = 0;
        }
        let count = output.len().min(self.buffer.len() - self.next);
        output[..count].copy_from_slice(&self.buffer[self.next..self.next + count]);
        self.next += count;
        Ok(count)
    }
}
struct EncodedNodeEntryVisitor<'a, F>(&'a mut F);
impl<'de, F: FnMut(&str, &serde_json::value::RawValue) -> Result<(), String>> serde::de::Visitor<'de> for EncodedNodeEntryVisitor<'_, F> {
    type Value = ();
    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result { formatter.write_str("node-local entry map") }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<String>()? {
            let value: Box<serde_json::value::RawValue> = map.next_value()?;
            if !matches!(key.as_str(), PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY) {
                (self.0)(&key, &value).map_err(serde::de::Error::custom)?;
            }
        }
        Ok(())
    }
}

/// Borrow old JSON payloads and serialize only the replaced typed value.
struct NodeEntryReplacement<'a, T> {
    entries: &'a BTreeMap<String, &'a serde_json::value::RawValue>,
    key: &'a str,
    value: Option<&'a T>,
}
impl<T: Serialize> Serialize for NodeEntryReplacement<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let count = self.entries.len() - usize::from(self.entries.contains_key(self.key)) + usize::from(self.value.is_some());
        let mut map = serializer.serialize_map(Some(count))?;
        let mut inserted = false;
        for (key, value) in self.entries {
            if !inserted && key.as_str() >= self.key {
                if let Some(value) = self.value { map.serialize_entry(self.key, value)?; }
                inserted = true;
            }
            if key != self.key { map.serialize_entry(key, value)?; }
        }
        if !inserted { if let Some(value) = self.value { map.serialize_entry(self.key, value)?; } }
        map.end()
    }
}

/// Merge two sorted maps without cloning any unchanged business value.
struct NodeEntryBatch<'a, T> {
    entries: &'a BTreeMap<String, &'a serde_json::value::RawValue>,
    added: &'a BTreeMap<&'a str, &'a T>,
}
impl<T: Serialize> Serialize for NodeEntryBatch<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.entries.len() + self.added.len()))?;
        let mut added = self.added.iter().peekable();
        for (key, value) in self.entries {
            while added.peek().is_some_and(|(next, _)| **next < key.as_str()) {
                let (key, value) = added.next().unwrap();
                map.serialize_entry(key, value)?;
            }
            map.serialize_entry(key, value)?;
        }
        for (key, value) in added { map.serialize_entry(key, value)?; }
        map.end()
    }
}

/// Stream typed records without constructing an intermediate JSON Value tree.
fn deserializeTypedNodeEntries<T: serde::de::DeserializeOwned>(bytes: &[u8], only: Option<&str>) -> Result<Vec<(String, T)>, serde_json::Error> {
    struct Entries<'a, T>(Option<&'a str>, std::marker::PhantomData<T>);
    impl<'de, T: serde::de::DeserializeOwned> serde::de::Visitor<'de> for Entries<'_, T> {
        type Value = Vec<(String, T)>;
        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a node-local preferences map")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut entries = Vec::new();
            while let Some(key) = map.next_key::<String>()? {
                if matches!(key.as_str(), PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY)
                    || self.0.is_some_and(|selected| key != selected) {
                    map.next_value::<serde::de::IgnoredAny>()?;
                } else {
                    entries.push((key, map.next_value::<T>()?));
                }
            }
            Ok(entries)
        }
    }
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    let entries = serde::de::Deserializer::deserialize_map(&mut deserializer, Entries(only, std::marker::PhantomData))?;
    deserializer.end()?;
    Ok(entries)
}

impl std::ops::Deref for CoreNodeStateStore {
    type Target = PreferencesDataStore;

    /// Exposes the shared preferences API without exposing replication controls.
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

#[derive(Clone)]
/// Stores node-local credentials and secrets, accepting legacy encrypted files.
pub struct CoreNodeSecretStore {
    pub(super) inner: PreferencesDataStore,
}

impl CoreNodeSecretStore {
    node_local_preferences_api!();

    /// Declares the owning secret module's versioned migration.
    pub fn withSchema<F>(mut self, currentVersion: u32, migrate: F) -> Self
    where
        F: Fn(u32, &mut Preferences) -> Result<(), PreferencesDataStoreError>
            + Send
            + Sync
            + 'static,
    {
        self.inner.schema = Some(PreferencesSchema { currentVersion,
            migrate: Arc::new(crate::Transaction::migration::Definition::from_node_preferences(migrate)) });
        self
    }

    /// Opens plaintext node-local secrets through an explicit runtime storage host.
    #[allow(non_snake_case)]
    pub fn newWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        storagePath: impl Into<String>,
    ) -> Self {
        Self {
            inner: PreferencesDataStore::newNodeLocalWithStorage(storageHost, storagePath, false),
        }
    }
}

impl std::ops::Deref for CoreNodeSecretStore {
    type Target = PreferencesDataStore;

    /// Exposes the shared preferences API without exposing replication controls.
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}
