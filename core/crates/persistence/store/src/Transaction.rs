//! Storage-independent transaction algebra. SQL stores originals; views retain their identity/order.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[cfg(feature = "full")]
use crate::SqliteStore::SqliteRowGet;
pub use crate::SyncOperationStore::SyncOperationOrder as Revision;

pub type Result<T> = std::result::Result<T, String>;

#[path = "transaction/Compaction.rs"]
pub mod compaction;

#[path = "transaction/Checkpoint.rs"]
mod checkpoint;

/// Author sequence remains causal even when its wall clock moves backwards.
pub fn newer(left: &Revision, right: &Revision) -> bool {
    if left.originDeviceId == right.originDeviceId {
        left.sequence > right.sequence
    } else {
        left > right
    }
}

pub fn verify_original<T: PartialEq>(id: &str, existing: &T, incoming: &T) -> Result<()> {
    if existing != incoming {
        return Err(format!("Conflicting immutable transaction {id}"));
    }
    Ok(())
}

/// A blob reference preserves the fingerprint of the complete canonical original.
pub(crate) fn operation_digest(operation:&crate::SyncOperationStore::SyncOperation)->Result<String> {
    if let Some(reference)=crate::SyncBlobIo::transaction_reference(operation)? {
        return Ok(reference.contentHash);
    }
    serialized_digest(&canonical_view(operation)).map(|(hash, _)| hash)
}

/// One-shot probe: does this build's `serde_json::Map` preserve insertion order?
/// Builds that unify `serde_json/preserve_order` serialize parsed payloads in wire
/// order; default builds normalize to alphabetical order. Fingerprints and stored
/// bytes must not depend on that build detail, so payloads are canonicalized to
/// alphabetical key order before hashing whenever the probe detects an
/// order-preserving build. Ordered-map builds take a zero-cost borrowed path.
pub(crate) fn payloadKeyOrderIsCanonical() -> bool {
    use std::sync::OnceLock;
    static PROBE: OnceLock<bool> = OnceLock::new();
    *PROBE.get_or_init(|| {
        let mut map = serde_json::Map::new();
        map.insert("b".to_owned(), serde_json::Value::Null);
        map.insert("a".to_owned(), serde_json::Value::Null);
        let mut keys = map.keys();
        keys.next().is_some_and(|first| first != "b")
    })
}

/// Rebuilds object entries in alphabetical key order, recursing through arrays and
/// nested objects. Arrays keep their element order: only object membership is
/// order-free, and that is the part serialization dialects disagree on.
pub(crate) fn canonicalize_payload(value: &mut serde_json::Value) {
    if payloadKeyOrderIsCanonical() { return; }
    match value {
        serde_json::Value::Object(map) => {
            for child in map.values_mut() { canonicalize_payload(child); }
            let mut entries: Vec<(String, serde_json::Value)> = std::mem::take(map).into_iter().collect();
            entries.sort_by(|left, right| left.0.cmp(&right.0));
            for (key, item) in entries { map.insert(key, item); }
        }
        serde_json::Value::Array(items) => {
            for item in items { canonicalize_payload(item); }
        }
        _ => {}
    }
}

/// Borrowing view of an operation whose payload is in canonical (alphabetical) key
/// order. Ordered-map builds borrow; order-preserving builds clone and sort.
pub(crate) fn canonical_view(operation:&crate::SyncOperationStore::SyncOperation)->std::borrow::Cow<'_, crate::SyncOperationStore::SyncOperation> {
    if payloadKeyOrderIsCanonical() {
        std::borrow::Cow::Borrowed(operation)
    } else {
        let mut owned = operation.clone();
        canonicalize_payload(&mut owned.payload);
        std::borrow::Cow::Owned(owned)
    }
}

/// True when the payload is a plain value whose serialization bytes are comparable
/// across deliveries. Blob envelopes are fingerprinted by content hash and encrypted
/// payloads are opaque, so neither participates in serialization-dialect tolerance.
pub(crate) fn hasPlainComparablePayload(operation:&crate::SyncOperationStore::SyncOperation)->bool {
    if !crate::SyncBlobIo::transaction_reference(operation).map_or(false, |reference| reference.is_none()) { return false; }
    !crate::SyncOperationStore::storedEncryptedSyncPayload(&operation.payload)
}

/// Immutable identity union followed by business ordering, preserving each author's sequence.
pub fn ordered<T: PartialEq>(
    items: impl IntoIterator<Item = T>,
    id: impl Fn(&T) -> &str,
    revision: impl Fn(&T) -> Revision,
) -> Result<Vec<T>> {
    let mut unique = BTreeMap::<String, T>::new();
    for item in items {
        let key = id(&item).to_owned();
        if let Some(previous) = unique.get(&key) {
            verify_original(&key, previous, &item)?;
        } else {
            unique.insert(key, item);
        }
    }
    let mut origins = BTreeMap::<String, BTreeMap<i64, (Revision, T)>>::new();
    for item in unique.into_values() {
        let order = revision(&item);
        if origins
            .entry(order.originDeviceId.clone())
            .or_default()
            .insert(order.sequence, (order, item))
            .is_some()
        {
            return Err("Conflicting transactions at the same origin sequence".into());
        }
    }
    let mut output = Vec::new();
    while let Some(origin) = origins
        .iter()
        .min_by_key(|(_, queue)| &queue.first_key_value().expect("nonempty queue").1 .0)
        .map(|(origin, _)| origin.clone())
    {
        let queue = origins.get_mut(&origin).expect("selected origin");
        output.push(queue.pop_first().expect("nonempty queue").1 .1);
        if queue.is_empty() {
            origins.remove(&origin);
        }
    }
    Ok(output)
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Backend {
    DataStore,
    Sql,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Owner {
    pub backend: Backend,
    pub path: String,
    pub format: u32,
    pub layout: u32,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Target {
    Data(Owner),
    Transaction(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Path {
    Field(String),
    Item(String),
    Records,
}
impl From<&str> for Path {
    fn from(field: &str) -> Self {
        Self::Field(field.into())
    }
}
impl From<String> for Path {
    fn from(field: String) -> Self {
        Self::Field(field)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    Set {
        key: String,
        path: Vec<Path>,
        value: Value,
    },
    Delete {
        key: String,
        path: Vec<Path>,
    },
    Increment {
        key: String,
        path: Vec<Path>,
        delta: i64,
    },
    Patch {
        key: String,
        set: BTreeMap<String, Value>,
        delete: BTreeSet<String>,
    },
    /// Atomic replacement of a record namespace, including absent identities.
    ReplaceRecords {
        prefix: String,
        records: BTreeMap<String, Value>,
    },
}

impl Edit {
    pub(crate) fn key(&self) -> &str {
        match self {
            Self::Set { key, .. }
            | Self::Delete { key, .. }
            | Self::Increment { key, .. }
            | Self::Patch { key, .. } => key,
            Self::ReplaceRecords { prefix, .. } => prefix,
        }
    }
    fn apply(&self, values: &mut BTreeMap<String, Value>) -> Result<()> {
        if let Self::ReplaceRecords { prefix, records } = self {
            values.retain(|key, _| !key.starts_with(prefix));
            values.extend(
                records
                    .iter()
                    .map(|(id, value)| (format!("{prefix}{id}"), value.clone())),
            );
            return Ok(());
        }
        if let Self::Patch { key, set, delete } = self {
            let mut value = values
                .get(key)
                .cloned()
                .unwrap_or_else(|| serde_json::json!({}));
            let object = value
                .as_object_mut()
                .ok_or("Object patch requires an object entry")?;
            for field in delete {
                object.remove(field);
            }
            object.extend(set.clone());
            values.insert(key.clone(), value);
            return Ok(());
        }
        let path = match self {
            Self::Set { path, .. } | Self::Delete { path, .. } | Self::Increment { path, .. } => {
                path
            }
            _ => unreachable!(),
        };
        if path.contains(&Path::Records) {
            return Err("Namespace scope is not a value path".into());
        }
        let key = self.key();
        if path.is_empty() {
            match self {
                Self::Delete { .. } => {
                    values.remove(key);
                }
                _ => {
                    values.insert(key.into(), self.next(values.get(key))?);
                }
            }
        } else {
            if !values.contains_key(key) {
                if matches!(self, Self::Delete { .. }) {
                    return Ok(());
                }
                values.insert(key.into(), container(&path[0])?);
            }
            apply_nested(values.get_mut(key).expect("edit root"), path, self)?;
        }
        Ok(())
    }
    fn next(&self, previous: Option<&Value>) -> Result<Value> {
        match self {
            Self::Set { value, .. } => Ok(value.clone()),
            Self::Increment { delta, .. } => increment(previous.unwrap_or(&Value::from(0)), *delta),
            _ => Err("Assignment expected".into()),
        }
    }
}

fn increment(value: &Value, delta: i64) -> Result<Value> {
    value
        .as_i64()
        .and_then(|value| value.checked_add(delta))
        .map(Value::from)
        .ok_or_else(|| "Integer edit requires an integer without overflow".into())
}

fn container(segment: &Path) -> Result<Value> {
    match segment {
        Path::Field(_) => Ok(serde_json::json!({})),
        Path::Item(_) => Ok(serde_json::json!([])),
        Path::Records => Err("Namespace scope is not a value path".into()),
    }
}

fn apply_nested(value: &mut Value, path: &[Path], edit: &Edit) -> Result<()> {
    let (segment, rest) = path.split_first().ok_or("Empty edit path")?;
    let compatible = match (&*value, segment) {
        (Value::Object(_), Path::Field(_)) | (Value::Array(_), Path::Item(_)) => true,
        (Value::Array(_), Path::Field(index)) => index.parse::<usize>().is_ok(),
        _ => false,
    };
    if !compatible {
        if matches!(edit, Edit::Delete { .. }) {
            return Ok(());
        }
        *value = container(segment)?;
    }
    match (value, segment) {
        (Value::Object(object), Path::Field(field)) => {
            if !rest.is_empty() {
                if !object.contains_key(field) {
                    if matches!(edit, Edit::Delete { .. }) {
                        return Ok(());
                    }
                    object.insert(field.clone(), container(&rest[0])?);
                }
                return apply_nested(object.get_mut(field).expect("edit field"), rest, edit);
            }
            match edit {
                Edit::Delete { .. } => {
                    object.remove(field);
                }
                _ => {
                    object.insert(field.clone(), edit.next(object.get(field))?);
                }
            }
        }
        (Value::Array(array), segment) => {
            let mut index = match segment {
                Path::Field(index) => Some(
                    index
                        .parse::<usize>()
                        .map_err(|_| "Array edit requires an index")?,
                ),
                Path::Item(id) => array
                    .iter()
                    .position(|item| item.get("id").and_then(Value::as_str) == Some(id)),
                Path::Records => return Err("Namespace scope is not a value path".into()),
            };
            if !rest.is_empty() {
                if index.is_none() {
                    if matches!(edit, Edit::Delete { .. }) {
                        return Ok(());
                    }
                    let Path::Item(id) = segment else {
                        return Err("Missing edit item".into());
                    };
                    let mut item = container(&rest[0])?;
                    item.as_object_mut()
                        .ok_or("Identity item requires an object")?
                        .insert("id".into(), id.clone().into());
                    index = Some(array.len());
                    array.push(item);
                }
                return apply_nested(
                    index
                        .and_then(|index| array.get_mut(index))
                        .ok_or("Missing edit item")?,
                    rest,
                    edit,
                );
            }
            match (index, edit) {
                (Some(index), _) if index >= array.len() => {
                    return Err("Array edit index is out of range".into())
                }
                (Some(index), Edit::Delete { .. }) => {
                    array.remove(index);
                }
                (Some(index), _) => array[index] = edit.next(array.get(index))?,
                (None, Edit::Delete { .. }) => {}
                (None, _) => array.push(edit.next(None)?),
            }
        }
        _ => return Err("Edit path requires an object or array".into()),
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: String,
    pub revision: Revision,
    pub target: Target,
    pub edits: Vec<Edit>,
}

impl Transaction {
    /// A transaction is always SQL data even when its edits target a DataStore.
    pub fn backend(&self) -> Backend {
        Backend::Sql
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Addition {
    pub revision: Revision,
    pub delta: i64,
}

#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(not(feature="full"), derive(Serialize, PartialEq))]
pub struct Data {
    pub owner: Owner,
    pub values: BTreeMap<String, Value>,
    #[cfg(feature="full")]
    #[serde(skip)]
    pub sql: Option<std::sync::Arc<sql_snapshot::SqlSnapshot>>,
    pub revision: Option<Revision>,
    /// Identifies an explicit restore that supersedes every earlier synchronization lineage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restoration: Option<Revision>,
    pub deleted: BTreeSet<String>,
    pub aliases: BTreeMap<String, String>,
    #[serde(default)]
    pub versions: BTreeMap<String, Revision>,
    #[serde(default)]
    pub additions: BTreeMap<String, Vec<Addition>>,
}

#[cfg(feature="full")]
impl Serialize for Data {
    fn serialize<S:serde::Serializer>(&self, serializer:S) -> std::result::Result<S::Ok,S::Error> {
        sql_snapshot::DataWire { data:self, canonical:false }.serialize(serializer)
    }
}
#[cfg(feature="full")]
impl PartialEq for Data {
    fn eq(&self, other:&Self) -> bool {
        self.owner == other.owner && self.revision == other.revision && self.restoration == other.restoration && self.deleted == other.deleted
            && self.aliases == other.aliases && self.versions == other.versions && self.additions == other.additions
            && if self.sql.is_none() && other.sql.is_none() { self.values == other.values } else {
                matches!((self.values_digest(),other.values_digest()),(Ok(a),Ok(b)) if a==b)
            }
    }
}
impl Data {
    /// Hashes business values and counts their canonical bytes in the same pass.
    pub fn values_summary(&self) -> Result<(String, u64)> {
        #[cfg(feature="full")]
        if let Some(sql)=&self.sql { return serialized_digest(&sql.values()); }
        serialized_digest(&self.values)
    }

    /// Reads the business digest independently of replay metadata.
    pub fn values_digest(&self) -> Result<String> {
        self.values_summary().map(|(digest, _)| digest)
    }

    pub fn empty(owner: Owner) -> Self {
        Self {
            owner,
            values: BTreeMap::new(),
            #[cfg(feature="full")]
            sql: None,
            revision: None,
            restoration: None,
            deleted: BTreeSet::new(),
            aliases: BTreeMap::new(),
            versions: BTreeMap::new(),
            additions: BTreeMap::new(),
        }
    }

    pub(crate) fn relocate(&mut self, path: &str) -> Result<()> {
        let old = format!("{}\u{001f}", self.owner.path);
        let mut aliases = BTreeMap::new();
        for (key, value) in &self.aliases {
            let key = key
                .strip_prefix(&old)
                .map(|id| format!("{path}\u{001f}{id}"))
                .unwrap_or_else(|| key.clone());
            if aliases
                .insert(key, value.clone())
                .is_some_and(|previous| previous != *value)
            {
                return Err("Conflicting relocated identity aliases".into());
            }
        }
        self.aliases = aliases;
        self.owner.path = path.into();
        Ok(())
    }

    /// Publish a transaction only after all edits succeed.
    pub fn apply(&mut self, transaction: &Transaction) -> Result<()> {
        self.apply_batch(std::slice::from_ref(transaction))
    }

    /// Retains the caller's state if any edit in the batch fails.
    pub fn apply_batch(&mut self, transactions: &[Transaction]) -> Result<()> {
        if transactions.is_empty() { return Ok(()); }
        *self = self.clone().into_applied_batch(transactions)?;
        Ok(())
    }

    /// Consumes a private replay view; failure drops it before any state is published.
    pub(crate) fn into_applied_batch(mut self, transactions: &[Transaction]) -> Result<Self> {
        if transactions.is_empty() { return Ok(self); }
        // Validate encoded scopes once; individual edits only decode their key or namespace.
        let mut canonical_scopes = true;
        for encoded in self.versions.keys().chain(self.additions.keys()) {
            let scope = serde_json::from_str::<(String, Vec<Path>)>(encoded).map_err(|e|e.to_string())?;
            canonical_scopes &= serde_json::to_string(&scope).map_err(|e|e.to_string())? == *encoded;
        }
        for transaction in transactions { self.apply_in_place(transaction, canonical_scopes)?; }
        Ok(self)
    }

    /// Publish the entire transaction only after all edits succeed.
    fn apply_in_place(&mut self, transaction: &Transaction, canonical_scopes: bool) -> Result<()> {
        if transaction.target != Target::Data(self.owner.clone()) {
            return Err("Transaction owner/version is not ready".into());
        }
        for edit in &transaction.edits {
            if let Edit::Patch { key, set, delete } = edit {
                for (field, value) in set {
                    self.apply_edit(
                        &Edit::Set {
                            key: key.clone(),
                            path: vec![Path::Field(field.clone())],
                            value: value.clone(),
                        },
                        &transaction.revision,
                        canonical_scopes,
                    )?;
                }
                for field in delete {
                    self.apply_edit(
                        &Edit::Delete {
                            key: key.clone(),
                            path: vec![Path::Field(field.clone())],
                        },
                        &transaction.revision,
                        canonical_scopes,
                    )?;
                }
            } else {
                self.apply_edit(edit, &transaction.revision, canonical_scopes)?;
            }
        }
        if self
            .revision
            .as_ref()
            .is_none_or(|previous| newer(&transaction.revision, previous))
        {
            self.revision = Some(transaction.revision.clone());
        }
        Ok(())
    }
    fn apply_edit(&mut self, edit: &Edit, revision: &Revision, canonical_scopes: bool) -> Result<()> {
        if let Edit::ReplaceRecords { prefix, records } = edit {
            if prefix.is_empty() {
                return Err("Empty record namespace".into());
            }
            let namespace =
                serde_json::to_string(&(prefix, vec![Path::Records])).map_err(|e| e.to_string())?;
            if self
                .versions
                .get(&namespace)
                .is_some_and(|previous| newer(previous, revision))
            {
                return Ok(());
            }
            let keys = self
                .values
                .keys()
                .filter(|key| key.starts_with(prefix))
                .cloned()
                .chain(records.keys().map(|id| format!("{prefix}{id}")))
                .collect::<BTreeSet<_>>();
            for key in keys {
                let effect = match records.get(&key[prefix.len()..]) {
                    Some(value) => Edit::Set {
                        key,
                        path: vec![],
                        value: value.clone(),
                    },
                    None => Edit::Delete { key, path: vec![] },
                };
                self.apply_edit(&effect, revision, canonical_scopes)?;
            }
            self.versions.retain(|encoded, previous| {
                let (key, path): (String, Vec<Path>) =
                    serde_json::from_str(encoded).expect("validated scope");
                !(key.starts_with(prefix) && path != [Path::Records]) || newer(previous, revision)
            });
            self.deleted.retain(|key| {
                !key.starts_with(prefix)
                    || self.versions.contains_key(
                        &serde_json::to_string(&(key, Vec::<Path>::new())).expect("scope"),
                    )
            });
            self.versions.insert(namespace, revision.clone());
            return Ok(());
        }
        let path = match edit {
            Edit::Set { path, .. } | Edit::Delete { path, .. } | Edit::Increment { path, .. } => {
                path
            }
            _ => unreachable!(),
        };
        let scope = (edit.key().to_owned(), path.clone());
        let key_prefix = format!("[{},", serde_json::to_string(&scope.0).map_err(|e|e.to_string())?);
        let mut descendants = Vec::new();
        for (encoded, previous) in &self.versions {
            // Ordinary scopes for other keys cannot affect this edit. Record namespaces can.
            if canonical_scopes && !encoded.starts_with(&key_prefix) && !encoded.ends_with(",[{\"kind\":\"records\"}]]") { continue; }
            let (key, ancestor): (String, Vec<Path>) =
                serde_json::from_str(encoded).map_err(|e| e.to_string())?;
            if ancestor == [Path::Records] && scope.0.starts_with(&key) {
                if newer(previous, revision) {
                    return Ok(());
                }
                continue;
            }
            if key != scope.0 {
                continue;
            }
            if path.starts_with(&ancestor) && newer(previous, revision) {
                return Ok(());
            }
            if ancestor.starts_with(path) && newer(previous, revision) {
                descendants.push((
                    ancestor.clone(),
                    nested_value(self.values.get(&key), &ancestor).cloned(),
                ));
            }
        }
        // An older parent assignment can preserve newer descendants. Rebuild
        // ancestors first, retaining only explicitly surviving descendant values.
        descendants.sort_by_key(|(path, _)| path.len());
        edit.apply(&mut self.values)?;
        if let Edit::Increment { delta, .. } = edit {
            let additions = self
                .additions
                .entry(serde_json::to_string(&scope).map_err(|e| e.to_string())?)
                .or_default();
            additions.push(Addition {
                revision: revision.clone(),
                delta: *delta,
            });
            additions.sort_by(|left, right| left.revision.cmp(&right.revision));
        } else {
            // A checkpoint contains totals and the still-relevant additive effects.
            // Retain only effects after this assignment and reapply them to its new value.
            for (encoded, additions) in &mut self.additions {
                if canonical_scopes && !encoded.starts_with(&key_prefix) { continue; }
                let (key, nested): (String, Vec<Path>) =
                    serde_json::from_str(encoded).map_err(|e| e.to_string())?;
                if key != scope.0 || !nested.starts_with(path) {
                    continue;
                }
                additions.retain(|addition| newer(&addition.revision, revision));
                if descendants
                    .iter()
                    .any(|(ancestor, _)| nested.starts_with(ancestor))
                {
                    continue;
                }
                for addition in additions {
                    Edit::Increment {
                        key: key.clone(),
                        path: nested.clone(),
                        delta: addition.delta,
                    }
                    .apply(&mut self.values)?;
                }
            }
            self.additions.retain(|_, additions| !additions.is_empty());
            for (nested, value) in &descendants {
                let restore = match value {
                    Some(value) => Edit::Set {
                        key: scope.0.clone(),
                        path: nested.clone(),
                        value: value.clone(),
                    },
                    None => Edit::Delete {
                        key: scope.0.clone(),
                        path: nested.clone(),
                    },
                };
                restore.apply(&mut self.values)?;
            }
            self.versions.retain(|encoded, previous| {
                if canonical_scopes && !encoded.starts_with(&key_prefix) { return true; }
                let (key, nested): (String, Vec<Path>) =
                    serde_json::from_str(encoded).expect("validated scope");
                key != scope.0 || !nested.starts_with(path) || newer(previous, revision)
            });
            self.versions.insert(
                serde_json::to_string(&scope).map_err(|e| e.to_string())?,
                revision.clone(),
            );
        }
        if self.values.contains_key(edit.key()) {
            self.deleted.remove(edit.key());
        } else if path.is_empty() {
            self.deleted.insert(edit.key().into());
        }
        Ok(())
    }
}

fn nested_value<'a>(mut value: Option<&'a Value>, path: &[Path]) -> Option<&'a Value> {
    for segment in path {
        value = match (value?, segment) {
            (Value::Object(object), Path::Field(key)) => object.get(key),
            (Value::Array(items), Path::Field(index)) => index
                .parse::<usize>()
                .ok()
                .and_then(|index| items.get(index)),
            (Value::Array(items), Path::Item(id)) => items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(id)),
            _ => None,
        };
    }
    value
}

/// Declarative conveniences operate on the complete migration context.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Rule {
    RenameKey {
        from: String,
        to: String,
    },
    RenameField {
        key: String,
        from: String,
        to: String,
    },
    /// Each declared object field becomes one independent key.
    SplitObject {
        key: String,
        fields: BTreeMap<String, String>,
    },
    DropKey {
        key: String,
    },
    SplitRecords {
        key: String,
        prefix: String,
        identity: String,
    },
}

pub(crate) fn rename_field(value: &mut Value, from: &str, to: &str) -> Result<()> {
    let object = value
        .as_object_mut()
        .ok_or("Field migration requires an object")?;
    if object.contains_key(from) && object.contains_key(to) {
        return Err("Field destination exists".into());
    }
    if let Some(value) = object.remove(from) {
        object.insert(to.into(), value);
    }
    Ok(())
}

fn record_values(value: &Value, identity: &str) -> Result<BTreeMap<String, Value>> {
    let mut records = BTreeMap::new();
    for value in value.as_array().ok_or("Record split requires an array")? {
        let id = value
            .get(identity)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or("Record identity is missing")?;
        if records.insert(id.to_owned(), value.clone()).is_some() {
            return Err("Duplicate record identity".into());
        }
    }
    Ok(records)
}

impl Rule {
    fn data(&self, data: &mut Data) -> Result<()> {
        match self {
            Self::RenameKey { from, to } => {
                if data.values.contains_key(from) && data.values.contains_key(to) {
                    return Err("Key destination exists".into());
                }
                if let Some(value) = data.values.remove(from) {
                    data.values.insert(to.clone(), value);
                }
                if data.deleted.remove(from) {
                    data.deleted.insert(to.clone());
                }
            }
            Self::RenameField { key, from, to } => {
                if let Some(value) = data.values.get_mut(key) {
                    rename_field(value, from, to)?;
                }
            }
            Self::DropKey { key } => {
                data.values.remove(key);
                data.deleted.remove(key);
            }
            Self::SplitRecords {
                key,
                prefix,
                identity,
            } => {
                if prefix.is_empty() || key.starts_with(prefix) {
                    return Err("Invalid split namespace".into());
                }
                if let Some(value) = data.values.remove(key) {
                    for (id, value) in record_values(&value, identity)? {
                        if data.values.insert(format!("{prefix}{id}"), value).is_some() {
                            return Err("Record split destination exists".into());
                        }
                    }
                }
                data.deleted.remove(key);
            }
            Self::SplitObject { key, fields } => {
                self.validate_split(key, fields)?;
                let active = data.values.contains_key(key)
                    || data.deleted.contains(key)
                    || data.versions.keys().any(|encoded| {
                        serde_json::from_str::<(String, Vec<Path>)>(encoded)
                            .is_ok_and(|(root, _)| &root == key)
                    });
                if !active {
                    return Ok(());
                }
                let value = data.values.remove(key);
                if let Some(value) = &value {
                    if !value.is_object() {
                        return Err("Split migration requires an object".into());
                    }
                }
                let deleted = data.deleted.remove(key);
                for (field, destination) in fields {
                    if data.values.contains_key(destination) {
                        return Err("Split destination exists".into());
                    }
                    if let Some(value) = value.as_ref().and_then(|v| v.get(field)) {
                        data.values.insert(destination.clone(), value.clone());
                    } else if value.is_some() || deleted {
                        data.deleted.insert(destination.clone());
                    }
                }
            }
        }
        data.versions = self.scopes(&data.versions, |a, b| {
            if newer(b, a) {
                b.clone()
            } else {
                a.clone()
            }
        })?;
        data.additions =
            self.scopes(&data.additions, |a, b| a.iter().chain(b).cloned().collect())?;
        if let Self::SplitRecords { prefix, .. } = self {
            for encoded in data.versions.keys() {
                let (key, path): (String, Vec<Path>) =
                    serde_json::from_str(encoded).map_err(|e| e.to_string())?;
                if key.starts_with(prefix) && path.is_empty() && !data.values.contains_key(&key) {
                    data.deleted.insert(key);
                }
            }
        }
        // A field deletion is a root deletion after an object split.
        if let Self::SplitObject { fields, .. } = self {
            for destination in fields.values() {
                if !data.values.contains_key(destination)
                    && data.versions.contains_key(
                        &serde_json::to_string(&(destination, Vec::<Path>::new()))
                            .map_err(|e| e.to_string())?,
                    )
                {
                    data.deleted.insert(destination.clone());
                }
            }
        }
        Ok(())
    }

    fn validate_split(&self, key: &str, fields: &BTreeMap<String, String>) -> Result<()> {
        if fields.is_empty()
            || fields.values().any(|to| to == key)
            || fields.values().collect::<BTreeSet<_>>().len() != fields.len()
        {
            return Err("Split destinations must be distinct and differ from the source".into());
        }
        Ok(())
    }

    fn scope(&self, key: String, mut path: Vec<Path>) -> Result<Vec<(String, Vec<Path>)>> {
        match self {
            Self::RenameKey { from, to } if &key == from => return Ok(vec![(to.clone(), path)]),
            Self::RenameField {
                key: root,
                from,
                to,
            } if &key == root && path.first() == Some(&Path::Field(from.clone())) => {
                path[0] = Path::Field(to.clone())
            }
            Self::DropKey { key: root } if &key == root => return Ok(vec![]),
            Self::SplitRecords {
                key: root, prefix, ..
            } if &key == root => {
                if path.is_empty() {
                    return Ok(vec![(prefix.clone(), vec![Path::Records])]);
                }
                let Path::Item(id) = path.remove(0) else {
                    return Err("Record split requires an identity scope".into());
                };
                return Ok(vec![(format!("{prefix}{id}"), path)]);
            }
            Self::SplitObject { key: root, fields } if &key == root => {
                self.validate_split(root, fields)?;
                if path.is_empty() {
                    return Ok(fields.values().map(|key| (key.clone(), vec![])).collect());
                }
                let Path::Field(field) = path.remove(0) else {
                    return Err("Split source scope requires a field".into());
                };
                return Ok(fields
                    .get(&field)
                    .map(|key| vec![(key.clone(), path)])
                    .unwrap_or_default());
            }
            _ => {}
        }
        Ok(vec![(key, path)])
    }

    fn scopes<T: Clone>(
        &self,
        scopes: &BTreeMap<String, T>,
        combine: impl Fn(&T, &T) -> T,
    ) -> Result<BTreeMap<String, T>> {
        let mut result = BTreeMap::new();
        for (encoded, value) in scopes {
            let (key, path): (String, Vec<Path>) =
                serde_json::from_str(encoded).map_err(|e| e.to_string())?;
            for scope in self.scope(key, path)? {
                let encoded = serde_json::to_string(&scope).map_err(|e| e.to_string())?;
                let value = result
                    .get(&encoded)
                    .map(|old| combine(old, value))
                    .unwrap_or_else(|| value.clone());
                result.insert(encoded, value);
            }
        }
        Ok(result)
    }

    fn transaction(&self, transaction: &mut Transaction) -> Result<()> {
        let mut result = Vec::new();
        for source in &transaction.edits {
            let mut source = source.clone();
            // A patch is the same sequence of field effects as Data::apply.
            if let Edit::Patch { key, set, delete } = &source {
                let edits = set
                    .iter()
                    .map(|(field, value)| Edit::Set {
                        key: key.clone(),
                        path: vec![field.clone().into()],
                        value: value.clone(),
                    })
                    .chain(delete.iter().map(|field| Edit::Delete {
                        key: key.clone(),
                        path: vec![field.clone().into()],
                    }))
                    .collect();
                let mut expanded = Transaction {
                    edits,
                    ..transaction.clone()
                };
                self.transaction(&mut expanded)?;
                result.extend(expanded.edits);
                continue;
            }
            if let Self::RenameField { key, from, to } = self {
                if let Edit::Set {
                    key: root,
                    path,
                    value,
                } = &mut source
                {
                    if root == key && path.is_empty() {
                        rename_field(value, from, to)?;
                    }
                }
            }
            if let Edit::ReplaceRecords { .. } = &source {
                result.push(source);
                continue;
            }
            let (path, value) = match &source {
                Edit::Set { path, value, .. } => (path, Some(value)),
                Edit::Delete { path, .. } | Edit::Increment { path, .. } => (path, None),
                _ => unreachable!(),
            };
            if let Self::SplitRecords {
                key,
                prefix,
                identity,
            } = self
            {
                if source.key() == key && path.is_empty() {
                    let records = match &source {
                        Edit::Set { value, .. } => record_values(value, identity)?,
                        Edit::Delete { .. } => BTreeMap::new(),
                        _ => {
                            return Err(
                                "Record split requires an array assignment or deletion".into()
                            )
                        }
                    };
                    result.push(Edit::ReplaceRecords {
                        prefix: prefix.clone(),
                        records,
                    });
                    continue;
                }
            }
            if let Self::SplitObject { key, fields } = self {
                if source.key() == key && path.is_empty() {
                    self.validate_split(key, fields)?;
                    if value.is_some_and(|v| !v.is_object())
                        || matches!(source, Edit::Increment { .. })
                    {
                        return Err("Split root requires an object assignment or deletion".into());
                    }
                    for (field, destination) in fields {
                        result.push(match value.and_then(|v| v.get(field)) {
                            Some(value) => Edit::Set {
                                key: destination.clone(),
                                path: vec![],
                                value: value.clone(),
                            },
                            None => Edit::Delete {
                                key: destination.clone(),
                                path: vec![],
                            },
                        });
                    }
                    continue;
                }
            }
            for (key, path) in self.scope(source.key().into(), path.clone())? {
                result.push(match &source {
                    Edit::Set { value, .. } => Edit::Set {
                        key,
                        path,
                        value: value.clone(),
                    },
                    Edit::Delete { .. } => Edit::Delete { key, path },
                    Edit::Increment { delta, .. } => Edit::Increment {
                        key,
                        path,
                        delta: *delta,
                    },
                    _ => unreachable!(),
                });
            }
        }
        transaction.edits = result;
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct Migrations {
    pub owners: BTreeMap<String, Owner>,
    pub layouts: BTreeMap<String, String>,
    pub formats: BTreeMap<(String, u32), Vec<Rule>>,
}

impl Migrations {
    pub fn resolve_path(routes: &BTreeMap<String, String>, path: &str) -> Result<String> {
        let mut target = path;
        let mut visited = BTreeSet::new();
        while let Some(next) = routes.get(target) {
            if !visited.insert(target) {
                return Err("Layout migration cycle".into());
            }
            target = next;
        }
        Ok(target.to_owned())
    }

    pub fn migrate_data(&self, data: &mut Data) -> Result<()> {
        let (owner, steps) = self.steps(&data.owner)?;
        let mut staged = data.clone();
        for rule in steps {
            rule.data(&mut staged)?;
        }
        staged.relocate(&owner.path)?;
        staged.owner = owner;
        *data = staged;
        Ok(())
    }
    pub fn migrate_transaction(&self, transaction: &mut Transaction) -> Result<()> {
        let Target::Data(owner) = &transaction.target else {
            return Ok(());
        };
        let (owner, steps) = self.steps(owner)?;
        let mut staged = transaction.clone();
        for rule in steps {
            rule.transaction(&mut staged)?;
        }
        staged.target = Target::Data(owner);
        *transaction = staged;
        Ok(())
    }
    fn steps(&self, source: &Owner) -> Result<(Owner, Vec<&Rule>)> {
        let path = Self::resolve_path(&self.layouts, &source.path)?;
        let current = self
            .owners
            .get(&path)
            .ok_or_else(|| format!("Pending layout owner: {path}"))?;
        if source.format > current.format || source.layout > current.layout {
            return Err("Pending future layout/format".into());
        }
        let mut steps = Vec::new();
        for version in source.format..current.format {
            steps.extend(
                self.formats
                    .get(&(path.clone(), version))
                    .ok_or("Missing format migration")?,
            );
        }
        Ok((current.clone(), steps))
    }
}

/// Immutable originals, deduplicated before deriving any higher-order view.
#[derive(Clone, Debug, Default)]
pub struct History(BTreeMap<String, Transaction>);

impl History {
    pub fn insert(&mut self, transaction: Transaction) -> Result<()> {
        if transaction.id.is_empty() {
            return Err("Empty transaction identity".into());
        }
        if let Some(previous) = self.0.get(&transaction.id) {
            verify_original(&transaction.id, previous, &transaction)?;
        } else {
            self.0.insert(transaction.id.clone(), transaction);
        }
        Ok(())
    }

    pub fn originals(&self) -> impl Iterator<Item = &Transaction> {
        self.0.values()
    }

    fn effective(&self, id: &str, visiting: &mut BTreeSet<String>) -> Result<Transaction> {
        if !visiting.insert(id.into()) {
            return Err("Higher-order transaction dependency cycle".into());
        }
        let original = self.0.get(id).ok_or("Pending transaction target")?;
        let mut effective = original.clone();
        let mut changes = self
            .0
            .values()
            .filter(|tx| tx.target == Target::Transaction(id.into()))
            .map(|tx| self.effective(&tx.id, visiting))
            .collect::<Result<Vec<_>>>()?;
        let changes = ordered(changes, |tx| &tx.id, |tx| tx.revision.clone())?;
        let mut view = BTreeMap::from([(
            "edits".into(),
            serde_json::to_value(&effective.edits).map_err(|e| e.to_string())?,
        )]);
        for transaction in changes {
            let mut staged = view.clone();
            for edit in &transaction.edits {
                if edit.key() != "edits" {
                    return Err("Transaction metadata is immutable".into());
                }
                edit.apply(&mut staged)?;
            }
            let edits = serde_json::from_value(
                staged
                    .get("edits")
                    .cloned()
                    .ok_or("Transaction edits are missing")?,
            )
            .map_err(|e| format!("Invalid effective transaction: {e}"))?;
            effective.edits = edits;
            view = staged;
        }
        visiting.remove(id);
        Ok(effective)
    }

    fn root(&self, id: &str) -> Result<String> {
        let mut id = id;
        let mut visited = BTreeSet::new();
        loop {
            if !visited.insert(id) {
                return Err("Higher-order transaction dependency cycle".into());
            }
            match &self.0.get(id).ok_or("Pending transaction target")?.target {
                Target::Data(_) => return Ok(id.into()),
                Target::Transaction(target) => id = target,
            }
        }
    }

    pub fn materialize(&self, baseline: &Data, migrations: &Migrations) -> Result<Replay> {
        let mut data = baseline.clone();
        migrations.migrate_data(&mut data)?;
        let mut transactions = Vec::new();
        let mut pending = BTreeMap::new();
        for original in self.0.values() {
            match &original.target {
                Target::Transaction(target) => {
                    let _ = target;
                    if let Err(error) = self.root(&original.id) {
                        pending.insert(original.id.clone(), error);
                    }
                    continue;
                }
                Target::Data(_) => {}
            }
            let result = self
                .effective(&original.id, &mut BTreeSet::new())
                .and_then(|mut tx| {
                    migrations.migrate_transaction(&mut tx)?;
                    Ok(tx)
                });
            match result {
                Ok(tx) if tx.target == Target::Data(data.owner.clone()) => transactions.push(tx),
                Ok(_) => {} // Another dataset is independent.
                Err(error) => {
                    pending.insert(original.id.clone(), error);
                }
            }
        }
        let transactions = ordered(transactions, |tx| &tx.id, |tx| tx.revision.clone())?;
        let mut applied = BTreeSet::new();
        for transaction in transactions {
            match data.apply(&transaction) {
                Ok(()) => {
                    for original in self.0.values() {
                        if self.root(&original.id).as_ref() == Ok(&transaction.id) {
                            applied.insert(original.id.clone());
                        }
                    }
                }
                Err(error) => {
                    pending.insert(transaction.id, error);
                }
            }
        }
        Ok(Replay {
            data,
            applied,
            pending,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Replay {
    pub data: Data,
    pub applied: BTreeSet<String>,
    pub pending: BTreeMap<String, String>,
}

/// Hashes the existing JSON representation without allocating another complete document.
pub fn digest<T: Serialize>(value: &T) -> Result<String> {
    serialized_digest(value).map(|(hash, _)| hash)
}

pub(crate) fn serialized_digest<T: Serialize>(value: &T) -> Result<(String, u64)> {
    struct HashWriter { hash: Sha256, bytes: u64 }
    impl std::io::Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.hash.update(bytes);
            self.bytes = self.bytes.checked_add(bytes.len() as u64)
                .ok_or_else(|| std::io::Error::other("Serialized transaction is too large"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut writer = HashWriter { hash: Sha256::new(), bytes: 0 };
    // JSON emits many tiny writes. Buffer them without changing the canonical bytes.
    {
        let mut buffered = std::io::BufWriter::with_capacity(8192, &mut writer);
        serde_json::to_writer(&mut buffered, value).map_err(|e| e.to_string())?;
        std::io::Write::flush(&mut buffered).map_err(|e| e.to_string())?;
    }
    Ok((format!("{:x}", writer.hash.finalize()), writer.bytes))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub node: String,
    pub data: Data,
    pub covered: BTreeSet<String>,
    pub generation: u64,
    /// Opaque evidence of corrupt local state participates in CAS, never in source authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<String>,
}

impl Snapshot {
    pub fn token(&self) -> Result<String> {
        digest(self)
    }
    /// Compare the materialized file values/tables, independently of replay bookkeeping.
    pub fn content_digest(&self) -> Result<String> {
        self.data.values_digest()
    }
    /// Counts synchronized business bytes without including history or snapshot metadata.
    pub fn content_summary(&self) -> Result<(String, u64)> {
        self.data.values_summary()
    }
    /// Owners may project local SQL bookkeeping out of comparisons while retaining the full CAS/export snapshot.
    pub fn projected_content_summary(&self, project: impl Fn(&str, &Value) -> Result<Option<Value>>) -> Result<(String, u64)> {
        use std::borrow::Cow;
        let values = self.data.values.iter().map(|(name, value)| {
            if self.data.owner.backend == Backend::Sql && value["columns"].as_array().is_none_or(Vec::is_empty) {
                return Err(format!("Missing synchronized SQL table: {name}"));
            }
            let content = match project(name, value)? {
                Some(projected) => Cow::Owned(projected),
                None => Cow::Borrowed(value),
            };
            Ok((name, content))
        }).collect::<Result<BTreeMap<_, _>>>()?;
        serialized_digest(&values)
    }

    /// Installs authoritative data without allocating a business revision.
    pub fn replace(&mut self, expected: &str, source: &Self) -> Result<bool> {
        if source.damage.is_some() { return Err("A damaged snapshot cannot be authoritative".into()); }
        if self.token()? != expected {
            return Ok(false);
        }
        if self.data.owner != source.data.owner {
            return Err("Snapshot owners or migrations differ".into());
        }
        let generation = self
            .generation
            .checked_add(1)
            .ok_or("Snapshot generation overflow")?;
        self.data = source.data.clone();
        self.damage = source.damage.clone();
        self.covered.extend(source.covered.iter().cloned());
        self.generation = generation;
        Ok(true)
    }

    /// Exact coverage prevents old received logs from undoing a durable correction.
    pub fn replay(&self, history: &History, migrations: &Migrations) -> Result<Replay> {
        let mut uncovered = History::default();
        for tx in history
            .originals()
            .filter(|tx| !self.covered.contains(&tx.id))
        {
            uncovered.insert(tx.clone())?;
        }
        uncovered.materialize(&self.data, migrations)
    }
}

/// The bounded wire view; complete contents travel through the existing blob transport.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub owner: Owner,
    pub node: String,
    pub revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restoration: Option<Revision>,
    pub token: String,
    pub digest: String,
    /// Canonical synchronized content bytes, excluding local bookkeeping and journal history.
    pub contentBytes: u64,
    #[serde(default)]
    pub damaged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Equal,
    Local,
    Remote,
}

/// Gives explicit restore baselines priority, then compares ordinary synchronized contents.
pub fn compare_manifests(local: &Manifest, remote: &Manifest) -> Result<Source> {
    if local.owner != remote.owner {
        return Err("Snapshots are not at the same format/layout".into());
    }
    match (local.damaged, remote.damaged) {
        (true, false) => return Ok(Source::Remote),
        (false, true) => return Ok(Source::Local),
        (true, true) => return Err(format!("Neither peer has a complete synchronized file: {}", local.owner.path)),
        _ => {},
    }
    if local.restoration != remote.restoration {
        return Ok(if local.restoration > remote.restoration { Source::Local } else { Source::Remote });
    }
    if local.digest == remote.digest {
        return Ok(Source::Equal);
    }
    Ok(
        if (local.contentBytes, &local.revision, &local.node) >= (remote.contentBytes, &remote.revision, &remote.node) {
            Source::Local
        } else {
            Source::Remote
        },
    )
}

impl Snapshot {
    /// Captures the business digest and byte count together with the complete CAS token.
    pub fn manifest(&self) -> Result<Manifest> {
        self.manifest_with_content(self.content_summary()?)
    }

    /// Uses the owner's digest and byte count while retaining the complete snapshot token.
    pub fn manifest_with_content(&self, (digest, contentBytes): (String, u64)) -> Result<Manifest> {
        Ok(Manifest {
            owner: self.data.owner.clone(),
            node: self.node.clone(),
            revision: self.data.revision.clone(),
            restoration: self.data.restoration.clone(),
            token: self.token()?,
            digest,
            contentBytes,
            damaged: self.damage.is_some(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Correction {
    pub source: Snapshot,
    pub local_token: String,
    pub remote_token: String,
}

pub fn compare(local: &Snapshot, remote: &Snapshot) -> Result<Option<Correction>> {
    let source = match compare_manifests(&local.manifest()?, &remote.manifest()?)? {
        Source::Equal => return Ok(None),
        Source::Local => local,
        Source::Remote => remote,
    };
    let mut source = source.clone();
    source
        .covered
        .extend(local.covered.iter().chain(&remote.covered).cloned());
    Ok(Some(Correction {
        source,
        local_token: local.token()?,
        remote_token: remote.token()?,
    }))
}

#[path = "transaction/Journal.rs"]
mod journal;
#[cfg(feature = "full")]
#[path = "transaction/FileIndex.rs"]
mod file_index;
#[cfg(feature = "full")]
pub(crate) use file_index::FileSource;
pub(crate) use journal::{text, Journal, LegacyReceiveState};
#[path = "transaction/Kernel.rs"]
pub mod kernel;
#[path = "transaction/Migration.rs"]
pub mod migration;
#[path = "transaction/PreferenceOwner.rs"]
pub mod preference;

#[cfg(feature="full")]
#[path="transaction/SqlSnapshot.rs"]
pub mod sql_snapshot;

#[cfg(feature = "full")]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Cell {
    Null,
    Integer(i64),
    Real(u64),
    Text(String),
    Blob(Vec<u8>),
}
#[cfg(feature = "full")]
impl From<crate::SqliteStore::SqliteValue> for Cell {
    fn from(value: crate::SqliteStore::SqliteValue) -> Self {
        use crate::SqliteStore::SqliteValue as V;
        match value {
            V::Null => Self::Null,
            V::Integer(v) => Self::Integer(v),
            V::Real(v) => Self::Real(v.to_bits()),
            V::Text(v) => Self::Text(v),
            V::Blob(v) => Self::Blob(v),
        }
    }
}
#[cfg(feature = "full")]
impl From<Cell> for crate::SqliteStore::SqliteValue {
    fn from(value: Cell) -> Self {
        match value {
            Cell::Null => Self::Null,
            Cell::Integer(v) => Self::Integer(v),
            Cell::Real(v) => Self::Real(f64::from_bits(v)),
            Cell::Text(v) => Self::Text(v),
            Cell::Blob(v) => Self::Blob(v),
        }
    }
}
#[cfg(feature = "full")]
#[derive(Serialize, Deserialize)]
pub(crate) struct Table {
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Vec<Cell>>,
}

/// Projects explicitly declared local columns out of SQL content comparisons.
/// Sorting after projection prevents local row IDs from leaking back through row order.
///
/// A table whose rows only mean something together — an alias graph — uses
/// [`project_sql_alias_closure`] instead: dropping a local column from each row independently is not
/// enough to make equivalent graphs compare equal.
#[cfg(feature = "full")]
pub fn project_sql_table(value: &Value, local_columns: &[&str]) -> Result<Value> {
    let mut table: Table = serde_json::from_value(value.clone()).map_err(|error| error.to_string())?;
    if table.rows.iter().any(|row| row.len() != table.columns.len()) {
        return Err("SQL content projection has an invalid row width".into());
    }
    let retained = table.columns.iter().enumerate().filter_map(|(i,name)|
        (!local_columns.contains(&name.as_str())).then_some(i)).collect::<BTreeSet<_>>();
    table.columns = table.columns.into_iter().enumerate().filter_map(|(i,value)| retained.contains(&i).then_some(value)).collect();
    for row in &mut table.rows {
        *row = std::mem::take(row).into_iter().enumerate().filter_map(|(i,value)| retained.contains(&i).then_some(value)).collect();
    }
    table.rows.sort_by_cached_key(|row| serde_json::to_string(row).expect("SQL cells serialize"));
    table.rows.dedup();
    serde_json::to_value(table).map_err(|error| error.to_string())
}

/// Compares alias graphs by their final identities within each collection and namespace.
/// Equivalent chains and flattened edges compare equally; self receipts carry no equivalence.
/// Cycles and conflicting targets retain their original edges as evidence for correction.
/// Preference sources use `<namespace>\u{1f}<identity>` with bare targets in that namespace.
#[cfg(feature = "full")]
pub fn project_sql_alias_closure(value: &Value, local_columns: &[&str], source: &str, target: &str) -> Result<Value> {
    let mut table: Table = serde_json::from_value(value.clone()).map_err(|error| error.to_string())?;
    if table.rows.iter().any(|row| row.len() != table.columns.len()) {
        return Err("SQL content projection has an invalid row width".into());
    }
    let locate = |column: &str| table.columns.iter().position(|name| name == column).ok_or("Missing identity column");
    let (from, to) = (locate(source)?, locate(target)?);
    let text = |row: &[Cell], index: usize| match row.get(index) { Some(Cell::Text(value)) => Some(value.clone()), _ => None };
    let split = |key: &str| match key.rsplit_once('\u{1f}') {
        Some((namespace, identity)) => (namespace.to_owned(), identity.to_owned()),
        None => (String::new(), key.to_owned()),
    };
    let retained = table.columns.iter().enumerate().filter_map(|(index, name)|
        (!local_columns.contains(&name.as_str())).then_some(index)).collect::<BTreeSet<_>>();
    // The remaining columns plus the namespace name one equivalence space: a name means different
    // things in different collections and in different preference files, so chains never cross them.
    let scope = retained.iter().copied().filter(|index| *index != from && *index != to).collect::<Vec<_>>();
    let claimOf = |row: &[Cell]| -> Option<(Vec<String>, String, String)> {
        let (namespace, key) = split(&text(row, from)?);
        let mut space = scope.iter().map(|index| text(row, *index)).collect::<Option<Vec<String>>>()?;
        space.push(namespace);
        Some((space, key, split(&text(row, to)?).1))
    };
    let mut claims = BTreeMap::<(Vec<String>, String), BTreeSet<String>>::new();
    for row in &table.rows {
        let Some((scope, key, value)) = claimOf(row) else { continue };
        if key != value { claims.entry((scope, key)).or_default().insert(value); }
    }
    table.rows.retain(|row| claimOf(row).is_none_or(|(_, key, value)| key != value));
    for row in &mut table.rows {
        if let Some((scope, mut current, _)) = claimOf(row) {
            let mut seen = BTreeSet::new();
            while seen.insert(current.clone()) {
                match claims.get(&(scope.clone(), current.clone())) {
                    None => { row[to] = Cell::Text(current); break; }
                    Some(targets) if targets.len() == 1 => current = targets.first().expect("one target").clone(),
                    Some(_) => break,
                }
            }
        }
        *row = retained.iter().map(|index| row[*index].clone()).collect();
    }
    table.columns = retained.into_iter().map(|index| table.columns[index].clone()).collect();
    table.rows.sort_by_cached_key(|row| serde_json::to_string(row).expect("SQL cells serialize"));
    table.rows.dedup();
    serde_json::to_value(table).map_err(|error| error.to_string())
}

/// Logical SQL snapshots include only the owner's explicit synchronized tables, never physical pages.
#[cfg(feature = "full")]
pub struct SqlDataset<'a> {
    pub store: &'a crate::SqliteStore::SqliteStore,
    pub owner: Owner,
    pub node: String,
    /// Parent tables precede child tables. Repair deletes in reverse order and inserts in this order.
    pub tables: &'a [&'a str],
    /// Returns immutable operation identity, business time, origin, sequence in that order.
    pub revisions: &'a str,
    pub cleanup: &'a str,
    /// Restores an owner-validated declaration inside the same transaction as its rows.
    pub restore_schema: Option<fn(&mut crate::SqliteStore::SqliteTransaction<'_>, &Value) -> std::result::Result<(Vec<String>, bool), crate::SqliteStore::SqliteStoreError>>,
}

#[cfg(feature = "full")]
pub(crate) fn sql_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

#[cfg(feature = "full")]
impl SqlDataset<'_> {
    fn prepare(&self) -> Result<()> {
        compaction::prepare(self.store).map_err(|e|e.to_string())?;
        if self.store.queryOne("SELECT 1 FROM sqlite_master WHERE name='_operit_transaction_checkpoint'",vec![]).map_err(|e|e.to_string())?.is_none() { return Ok(()); }
        // Read-only import of the previous checkpoint carrier; new writes use initialization transactions.
        self.store.transaction(|tx| {
            if tx.queryOne("SELECT 1 FROM sqlite_master WHERE name='_operit_transaction_checkpoint'",vec![])?.is_some() {
                if let Some(row)=tx.queryOne("SELECT rowid FROM _operit_transaction_checkpoint WHERE id=1",vec![])? {
                    sql_snapshot::migrate_checkpoint(self.store,tx,row.get(0)?,self.domain())?;
                }
                tx.execute("DROP TABLE _operit_transaction_checkpoint",vec![])?;
            }
            Ok(())
        }).map_err(|e|e.to_string())
    }

    fn domain(&self) -> &str {
        if self.owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH { "chat" } else { "plugin_storage" }
    }

    pub fn initialization(&self) -> Result<Option<crate::SyncOperationStore::SyncOperation>> {
        self.prepare()?;
        self.store.transaction(compaction::initialization).map_err(|e|e.to_string())
    }

    /// Reads committed identities without loading initialization payloads or business tables.
    pub fn coverage(&self) -> Result<BTreeSet<String>> {
        self.prepare()?;
        let mut covered = BTreeSet::new();
        self.store.visitRows(&format!("WITH revisions(id,time,origin,sequence) AS ({})
            SELECT id FROM revisions UNION SELECT id FROM _operit_initialization_coverage
            UNION SELECT operation_id FROM _operit_transaction_initialization", self.revisions),vec![], &mut |row| {
                covered.insert(row.valueAt(0)?.asString()?); Ok(())
            }).map_err(|e|e.to_string())?;
        Ok(covered)
    }

    fn snapshot_in(
        &self,
        tx: &mut crate::SqliteStore::SqliteTransaction<'_>,
    ) -> std::result::Result<Snapshot, crate::SqliteStore::SqliteStoreError> {
        let mut data = Data::empty(self.owner.clone());
        let mut covered = BTreeSet::new();
        let mut damage = None;
        if let Some(row)=tx.queryOne("SELECT i.operation_id,m.data,i.original FROM _operit_initialization_metadata m LEFT JOIN _operit_transaction_initialization i ON m.id=i.id WHERE m.id=1",vec![])? {
            let metadata:Value=serde_json::from_str(&row.get::<_,String>(1)?).map_err(sql_error)?;
            let owner:Owner=serde_json::from_value(metadata["owner"].clone()).map_err(sql_error)?;
            let original:Option<String>=row.get(2)?;
            let pending = metadata["pendingRestoration"] == Value::Bool(true);
            let fingerprint = match &original {
                Some(original) => serde_json::from_str::<crate::SyncOperationStore::SyncOperation>(original).map_err(|e|e.to_string()).and_then(|op|digest(&op)),
                None => Err("Missing initialization original".into()),
            };
            if owner!=self.owner || (!pending && fingerprint.as_ref().ok().map(String::as_str)!=metadata["originalFingerprint"].as_str()) {
                damage=Some(digest(&metadata).map_err(sql_error)?);
            } else {
                data.revision=serde_json::from_value(metadata["revision"].clone()).map_err(sql_error)?;
                data.restoration=serde_json::from_value(metadata["restoration"].clone()).map_err(sql_error)?;
            }
            tx.visitRows("SELECT id FROM _operit_initialization_coverage",vec![], &mut |row| {
                covered.insert(row.valueAt(0)?.asString()?); Ok(())
            })?;
            if let Some(id) = row.get::<_,Option<String>>(0)? { covered.insert(id); }
        }
        data.sql=Some(sql_snapshot::SqlSnapshot::capture(self.store.storage.clone().ok_or_else(||sql_error("SQL host requires disk-backed synchronization staging"))?,tx,self.tables)?);
        let restorationSuffix = data.restoration.as_ref().map(|baseline| format!(":restore:{}:{}", baseline.createdAt, baseline.originDeviceId));
        tx.visitRows(self.revisions, vec![], &mut |row| {
            let id = row.get::<_, String>(0).map_err(|e|operit_host_api::HostError::new(e.to_string()))?;
            let revision = Revision { createdAt: row.get(1).map_err(|e|operit_host_api::HostError::new(e.to_string()))?, originDeviceId: row.get(2).map_err(|e|operit_host_api::HostError::new(e.to_string()))?, sequence: row.get(3).map_err(|e|operit_host_api::HostError::new(e.to_string()))? };
            // Sealed history supplies receipts; only uncovered edits advance the restored data.
            if !covered.contains(&id) && !revision.originDeviceId.starts_with("~init:")
                && restorationSuffix.as_ref().is_none_or(|suffix| revision.originDeviceId.ends_with(suffix)) {
                data.revision = data.revision.take().max(Some(revision));
            }
            covered.insert(id);
            Ok(())
        })?;
        Ok(Snapshot {
            damage,
            node: self.node.clone(),
            data,
            covered,
            generation: 0,
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        self.prepare()?;
        self.store
            .transaction(|tx| self.snapshot_in(tx))
            .map_err(|e| e.to_string())
    }

    /// Establishes restore authority using metadata only; synchronization exports its contents later.
    pub fn rebase(&self, mut restoration: Revision, resetTables: &[&str],
        retire: impl FnOnce(&mut crate::SqliteStore::SqliteTransaction<'_>) -> std::result::Result<(),crate::SqliteStore::SqliteStoreError>) -> Result<()> {
        self.prepare()?;
        self.store.transaction(|tx| {
            if let Some(row) = tx.queryOne("SELECT data FROM _operit_initialization_metadata WHERE id=1", vec![])? {
                let metadata:Value = serde_json::from_str(&row.get::<_,String>(0)?).map_err(sql_error)?;
                let previous:Option<Revision> = serde_json::from_value(metadata["restoration"].clone()).map_err(sql_error)?;
                if let Some(previous) = previous {
                    restoration.createdAt = restoration.createdAt.max(previous.createdAt.saturating_add(1));
                }
            }
            for table in resetTables {
                tx.execute(&format!("DELETE FROM {}", sql_identifier(table)), vec![])?;
            }
            let origin = format!("~restore:{}:{}", restoration.createdAt, restoration.originDeviceId);
            let id = format!("{origin}:1");
            compaction::seal_identity(tx.raw(), &id, &origin, 1, restoration.createdAt, "")?;
            tx.execute("INSERT OR IGNORE INTO _operit_initialization_coverage SELECT opId FROM sync_sql_operations", vec![])?;
            tx.execute("INSERT OR IGNORE INTO _operit_initialization_coverage SELECT operation_id FROM _operit_transaction_initialization", vec![])?;
            tx.execute("INSERT OR IGNORE INTO _operit_initialization_coverage VALUES(?1)", vec![crate::SqliteStore::SqliteValue::Text(id)])?;
            tx.execute("DELETE FROM _operit_transaction_initialization", vec![])?;
            let metadata = serde_json::to_string(&serde_json::json!({"owner":self.owner,"revision":restoration,"restoration":restoration,"pendingRestoration":true})).map_err(sql_error)?;
            tx.execute("INSERT INTO _operit_initialization_metadata VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET data=excluded.data", vec![crate::SqliteStore::SqliteValue::Text(metadata)])?;
            retire(tx)
        }).map_err(|e| e.to_string())
    }

    /// Materializes a pending restore initializer only when synchronization requests an export.
    pub fn publishRestoration(&self) -> Result<()> {
        self.prepare()?;
        self.store.transaction(|tx| {
            let Some(row) = tx.queryOne("SELECT data FROM _operit_initialization_metadata WHERE id=1", vec![])? else { return Ok(()); };
            let metadata:Value = serde_json::from_str(&row.get::<_,String>(0)?).map_err(sql_error)?;
            if metadata["pendingRestoration"] != Value::Bool(true) { return Ok(()); }
            let snapshot = self.snapshot_in(tx)?;
            let operation = compaction::Initialization::from_snapshot(&snapshot).operation(self.domain(), false).map_err(sql_error)?;
            compaction::save_initialization(tx, &operation, &snapshot.covered, &snapshot.data)
        }).map_err(|e| e.to_string())
    }

    pub fn repair(&self, expected: &str, source: &Snapshot) -> Result<bool> {
        self.repair_with(expected,source,None,|_,_|Ok(()))
    }

    pub fn repair_with(&self, expected: &str, source: &Snapshot, definition: Option<Value>,
        retire: impl FnOnce(&mut crate::SqliteStore::SqliteTransaction<'_>, &Snapshot) -> std::result::Result<(),crate::SqliteStore::SqliteStoreError>) -> Result<bool> {
        self.commit_snapshot(expected, std::borrow::Cow::Borrowed(source), definition, None, retire)
    }

    /// Install the immutable initialization, then replay only locally retained, uncovered originals.
    pub fn receive_initialization(&self, operation: &crate::SyncOperationStore::SyncOperation,
        replay: impl FnOnce(&mut crate::SqliteStore::SqliteTransaction<'_>, &Snapshot) -> std::result::Result<(),crate::SqliteStore::SqliteStoreError>) -> Result<bool> {
        if self.coverage()?.contains(&operation.opId) { return Ok(false); }
        let initialization=if crate::RuntimeFileSyncStore::RuntimeFileSyncStore::requiredBlob(operation)?.is_some() {
            crate::RuntimeFileSyncStore::RuntimeFileSyncStore::new(self.store.storage.clone().ok_or("SQL host cannot stage initialization blobs")?,"runtime/sync").readSqlInitialization(operation)?
        } else { compaction::Initialization::decode(operation)?.ok_or("Missing initialization")? };
        self.receive_validated_initialization(operation,initialization,replay)
    }

    /// Selects and installs a decoded initializer against one transaction-local state.
    pub(crate) fn receive_validated_initialization(&self,operation:&crate::SyncOperationStore::SyncOperation,initialization:compaction::Initialization,
        replay:impl FnOnce(&mut crate::SqliteStore::SqliteTransaction<'_>,&Snapshot)->std::result::Result<(),crate::SqliteStore::SqliteStoreError>)->Result<bool> {
        if initialization.data.owner != self.owner || operation.domain != self.domain() { return Err("Initialization owner differs".into()); }
        if self.coverage()?.contains(&operation.opId) { return Ok(false); }
        let source = Snapshot { damage: None, node: self.node.clone(), generation: 0,
            data: initialization.data, covered: initialization.covered };
        self.commit_snapshot("", std::borrow::Cow::Owned(source), initialization.definition, Some(operation), replay)
    }

    /// Keeps initializer selection and replay atomic while corrections retain their exported CAS boundary.
    fn commit_snapshot(&self, expected: &str, mut source: std::borrow::Cow<'_ ,Snapshot>, definition: Option<Value>,
        original: Option<&crate::SyncOperationStore::SyncOperation>,
        retire: impl FnOnce(&mut crate::SqliteStore::SqliteTransaction<'_>, &Snapshot) -> std::result::Result<(),crate::SqliteStore::SqliteStoreError>) -> Result<bool> {
        self.prepare()?;
        if source.data.sql.is_none() {
            let source=source.to_mut();
            source.data.sql=Some(sql_snapshot::SqlSnapshot::from_values(self.store.storage.clone().ok_or("SQL host requires disk-backed synchronization staging")?,&source.data.values)?);
            source.data.values.clear();
        }
        let mut changed = false;
        let repaired = self.store.transaction(|tx| {
            let current = self.snapshot_in(tx)?;
            if let Some(operation) = original {
                // The initializer is immutable, but local edits continue during download and decoding.
                // Select it under the same lock used to install it and replay uncovered local originals.
                if current.covered.contains(&operation.opId)
                    || source.data.restoration < current.data.restoration { return Ok(false); }
                if let Some(previous) = if current.damage.is_none() { compaction::initialization(tx)? } else { None } {
                    if source.data.restoration == current.data.restoration
                        && !source.covered.contains(&previous.opId)
                        && (current.data.revision.as_ref(), &previous.opId) >= (source.data.revision.as_ref(), &operation.opId) {
                        return Ok(false);
                    }
                }
            } else if expected.is_empty() {
                // Provisioning requires an empty database with no initialization or history.
                let initialized = tx.queryOne("SELECT 1 FROM _operit_transaction_initialization WHERE id=1", vec![])?.is_some();
                let occupied = current.data.sql.as_ref().ok_or_else(||sql_error("Missing SQL snapshot staging"))?.has_rows().map_err(sql_error)?;
                if initialized || !current.covered.is_empty() || occupied { return Ok(false); }
            } else if current.token().map_err(sql_error)? != expected { return Ok(false); }
            if source.damage.is_some() { return Err(sql_error("A damaged snapshot cannot be authoritative")); }
            if current.data.owner != source.data.owner { return Err(sql_error("Snapshot owners or migrations differ")); }
            changed = current.data != source.data;
            let source=source.to_mut();
            source.generation = current.generation.checked_add(1).ok_or_else(||sql_error("Snapshot generation overflow"))?;
            source.node = current.node;
            if original.is_none() { source.covered.extend(current.covered); }
            drop(current.data);
            let (names, schema_changed) = match (self.restore_schema, definition.as_ref()) {
                (Some(restore), Some(definition)) => restore(tx, definition)?,
                (Some(_), None) => return Err(sql_error("Missing SQL snapshot definition")),
                (None, _) => (self.tables.iter().map(|name| name.to_string()).collect(), false),
            };
            changed |= schema_changed;
            if changed {
                source.data.sql.as_ref().ok_or_else(||sql_error("Missing SQL snapshot staging"))?.install(tx,&names)?;
                if !self.cleanup.is_empty() { tx.execute(self.cleanup, vec![])?; }
            }
            // Correction seals exchanged history; received initializers retain exact original coverage.
            if let Some(operation) = original {
                compaction::save_initialization(tx, operation, &source.covered,&source.data)?;
            } else {
                let mut initialization = compaction::Initialization::from_snapshot(&*source);
                initialization.definition = definition;
                compaction::save_initialization(tx, &initialization.operation(self.domain(),false).map_err(sql_error)?, &source.covered,&source.data)?;
            }
            retire(tx, source)?;
            Ok(true)
        }).map_err(|e| e.to_string())?;
        if repaired && changed {
            self.store.notifyInvalidated().map_err(|e| e.to_string())?;
        }
        Ok(repaired)
    }
}

#[cfg(feature = "full")]
fn sql_error(error: impl std::fmt::Display) -> crate::SqliteStore::SqliteStoreError {
    crate::SqliteStore::SqliteStoreError::Message(error.to_string())
}

/// Exact initialization coverage seals historical redelivery without reviving its payload.
#[cfg(feature = "full")]
pub fn covered_by_initialization(
    tx: &mut crate::SqliteStore::SqliteTransaction<'_>,
    operation: &crate::SyncOperationStore::SyncOperation,
) -> std::result::Result<bool, crate::SqliteStore::SqliteStoreError> {
    if tx.queryOne("SELECT 1 FROM sqlite_master WHERE type='table' AND name='_operit_initialization_coverage'", vec![])?.is_none() { return Ok(false); }
    Ok(tx.queryOne("SELECT 1 FROM _operit_initialization_coverage WHERE id=?1",vec![crate::SqliteStore::SqliteValue::Text(operation.opId.clone())])?.is_some())
}

/// The common f representation: complete data and SQL transaction effects obey the same rules.
pub trait Form {
    fn migrate(&mut self, migrations: &Migrations) -> Result<()>;
    fn apply_rule(&mut self, rule: &Rule) -> Result<()>;
}
impl Form for Data {
    fn migrate(&mut self, migrations: &Migrations) -> Result<()> {
        migrations.migrate_data(self)
    }
    fn apply_rule(&mut self, rule: &Rule) -> Result<()> {
        rule.data(self)
    }
}
impl Form for Transaction {
    fn migrate(&mut self, migrations: &Migrations) -> Result<()> {
        migrations.migrate_transaction(self)
    }
    fn apply_rule(&mut self, rule: &Rule) -> Result<()> {
        rule.transaction(self)
    }
}
impl Migrations {
    pub fn migrate(&self, form: &mut (impl Form + Clone)) -> Result<()> {
        let mut staged = form.clone();
        staged.migrate(self)?;
        *form = staged;
        Ok(())
    }
}
impl Rule {
    pub fn apply(&self, form: &mut (impl Form + Clone)) -> Result<()> {
        let mut staged = form.clone();
        staged.apply_rule(self)?;
        *form = staged;
        Ok(())
    }
}

#[cfg(test)]
mod canonical_payload_tests {
    use super::*;

    fn sorted_expectation(value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(map) => {
                let mut entries: Vec<(String, serde_json::Value)> =
                    map.iter().map(|(key, item)| (key.clone(), sorted_expectation(item))).collect();
                entries.sort_by(|left, right| left.0.cmp(&right.0));
                let mut out = serde_json::Map::new();
                for (key, item) in entries { out.insert(key, item); }
                serde_json::Value::Object(out)
            }
            serde_json::Value::Array(items) => serde_json::Value::Array(items.iter().map(sorted_expectation).collect()),
            other => other.clone(),
        }
    }

    fn plain_operation(payload: serde_json::Value) -> crate::SyncOperationStore::SyncOperation {
        crate::SyncOperationStore::SyncOperation {
            opId: "peer:1".into(), originDeviceId: "peer".into(), sequence: 1,
            domain: "network_control".into(), entityType: "command".into(), entityId: "control-example".into(),
            operation: "apply".into(), semantics: crate::SyncOperationStore::SyncOperationSemantics::Transaction,
            payload, createdAt: 1, schemaVersion: 1,
        }
    }

    /// Canonical form equals the independently sorted rebuild of the same payload.
    /// On order-preserving builds this exercises the clone-and-sort path; on
    /// ordered-map builds the parse is already sorted and canonicalization must be a
    /// no-op that still matches the expectation.
    #[test]
    fn canonical_payload_alphabetizes_object_keys() {
        let wire = r#"{"zeta":1,"nested":{"b":2,"a":{"deep":true,"alpha":0}},"alpha":[3,{"k2":1,"k1":2}]}"#;
        let parsed: serde_json::Value = serde_json::from_str(wire).unwrap();
        let mut payload = parsed.clone();
        canonicalize_payload(&mut payload);
        assert_eq!(payload, sorted_expectation(&parsed));
        let mut again = payload.clone();
        canonicalize_payload(&mut again);
        assert_eq!(payload, again, "canonicalization must be idempotent");
    }

    /// Equal payloads serialized in different key orders (the 2026-12-09 fleet
    /// incident) must produce one fingerprint regardless of build dialect.
    #[test]
    fn operation_digest_is_identical_across_key_orders() {
        let wire_a = r#"{"command":{"admit_space":{"sourceSpaceId":"space-old","identities":{"device-a":"user"}}},"commandId":"control-review-example","issuerNodeId":"peer","spaceId":"space-example"}"#;
        let wire_b = r#"{"commandId":"control-review-example","issuerNodeId":"peer","spaceId":"space-example","command":{"admit_space":{"identities":{"device-a":"user"},"sourceSpaceId":"space-old"}}}"#;
        let digest_a = operation_digest(&plain_operation(serde_json::from_str(wire_a).unwrap())).unwrap();
        let digest_b = operation_digest(&plain_operation(serde_json::from_str(wire_b).unwrap())).unwrap();
        assert_eq!(digest_a, digest_b);
    }

    /// Blob-transported operations keep their content-hash fingerprint contract.
    #[test]
    fn blob_envelopes_still_fingerprint_by_content_hash() {
        let content_hash = "ab".repeat(32);
        let envelope = plain_operation(serde_json::json!({
            "transactionBlob": {"contentHash": content_hash, "size": 42}
        }));
        assert_eq!(operation_digest(&envelope).unwrap(), content_hash);
    }

    /// Prints the canonicalization overhead on a representative payload. Run
    /// explicitly: cargo test -p operit-store --lib canonicalization_cost -- --ignored --nocapture
    #[test]
    #[ignore = "benchmark: run with --ignored --nocapture"]
    fn canonicalization_cost() {
        let wire = r#"{"commandId":"control-review-example","issuerNodeId":"peer","spaceId":"space-example",
            "command":{"admit_space":{"sourceSpaceId":"space-old","identities":{"device-a":"user","device-b":"admin","device-c":"user","device-d":"user","device-e":"admin"}},
            "notes":{"zeta":1,"nested":{"beta":2,"alpha":{"deep":true,"gamma":3}}},"items":[4,3,2,1,{"k2":1,"k1":2,"k0":3}]}}"#;
        let operation = plain_operation(serde_json::from_str(wire).unwrap());
        let rounds = 5000u32;
        let healthy_start = std::time::Instant::now();
        for _ in 0..rounds { let _ = serialized_digest(&operation); }
        let healthy = healthy_start.elapsed().as_secs_f64() / f64::from(rounds) * 1e6;
        let flipped_start = std::time::Instant::now();
        for _ in 0..rounds {
            let mut canonical_view_copy = operation.clone();
            canonicalize_payload(&mut canonical_view_copy.payload);
            let _ = serialized_digest(&canonical_view_copy);
        }
        let flipped = flipped_start.elapsed().as_secs_f64() / f64::from(rounds) * 1e6;
        println!("FINGERPRINT_BENCH build_is_canonical={} digest_us_per_op={healthy:.2} canonicalized_digest_us_per_op={flipped:.2} payload_bytes={}",
            payloadKeyOrderIsCanonical(), serde_json::to_vec(&operation.payload).map(|bytes| bytes.len()).unwrap_or(0));
    }
}
