use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};

use arc_swap::{ArcSwap, ArcSwapOption};
use operit_host_api::AtomicCounter::AtomicU64;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::RuntimeStorageHost;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use thiserror::Error;
use tokio::sync::{Mutex, MutexGuard};

use crate::PreferencesEncryption::PreferencesEncryption;
use crate::RuntimeStorageHost::{runtimeStoragePath, storageFuture, storageOperation};
use crate::SyncOperationStore::{
    NewSyncOperation, SyncOperation, SyncOperationSemantics, SyncOperationStore,
    SyncOperationStoreError,
};

#[derive(Debug, Error)]
/// Error type for preference files, preference flows, and sync application.
pub enum PreferencesDataStoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("host error: {0}")]
    Host(#[from] operit_host_api::HostError),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("encryption error: {0}")]
    Encryption(String),
    #[error("sync operation store error: {0}")]
    Sync(#[from] SyncOperationStoreError),
    #[error("invalid preferences schema version: {value}")]
    InvalidSchemaVersion { value: String },
    #[error("preferences schema version {actual} is newer than runtime version {expected}")]
    SchemaVersionTooNew { actual: u32, expected: u32 },
    #[error("missing preferences migration from version {from} to {to}")]
    MissingMigration { from: u32, to: u32 },
    #[error("{0}")]
    Message(String),
}

/// One serializer specialization for measuring bounded JSON and emitting it.
/// A constrained write reserves the measured size once, avoiding Vec growth's
/// simultaneous old/new buffers; an unexpected size change returns an error.
struct PreferencesJsonBuffer {
    bytes: Vec<u8>,
    measured: usize,
    countOnly: bool,
    bounded: bool,
    compact: bool,
    inString: bool,
    escaped: bool,
}
impl PreferencesJsonBuffer {
    fn writeBytes(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.countOnly {
            self.measured = self.measured.checked_add(bytes.len())
                .ok_or(std::io::ErrorKind::OutOfMemory)?;
        } else {
            if self.bounded && bytes.len() > self.bytes.capacity() - self.bytes.len() {
                return Err(std::io::ErrorKind::OutOfMemory.into());
            }
            self.bytes.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }
}
impl std::io::Write for PreferencesJsonBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if !self.compact { return self.writeBytes(bytes); }
        // RawValue bypasses the formatter. Filter only JSON whitespace outside
        // strings; keep one serializer type for compact and ordinary writes.
        for &byte in bytes {
            if self.inString {
                if self.escaped { self.escaped = false; }
                else if byte == b'\\' { self.escaped = true; }
                else if byte == b'"' { self.inString = false; }
            } else if byte == b'"' {
                self.inString = true;
            } else if matches!(byte, b' ' | b'\n' | b'\r' | b'\t') {
                continue;
            }
            self.writeBytes(&[byte])?;
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

const PREFERENCES_REPLICATION_KEY: &str = "__operit_preferences_replication";

pub const PREFERENCES_SCHEMA_VERSION_KEY_NAME: &str = "__operit_preferences_schema_version";

/// Result alias used by Flow-like preference APIs.
pub type FlowResult<T> = Result<T, PreferencesDataStoreError>;

/// Minimal Kotlin Flow-like contract for one-shot reads.
pub trait FlowLike<T>: Clone
where
    T: Clone,
{
    /// Reads the first emitted value.
    fn first(&self) -> FlowResult<T>;
}

/// Flow contract that also exposes the current value synchronously.
pub trait StateFlowLike<T>: FlowLike<T>
where
    T: Clone,
{
    /// Returns the currently held value.
    fn value(&self) -> T;
}

/// Mutable state flow contract for value updates and compare-and-set writes.
pub trait MutableStateFlowLike<T>: StateFlowLike<T>
where
    T: Clone + PartialEq,
{
    /// Replaces the current value.
    fn set_value(&self, value: T);

    /// Replaces the current value only when it equals `expect`.
    fn compare_and_set(&self, expect: T, update: T) -> bool;

    /// Applies an atomic transformation to the current value.
    fn update<F>(&self, update: F)
    where
        F: FnMut(&mut T);
}

/// Observed value source with Kotlin Flow-like collection semantics.
///
/// `Flow` reads the current value or subscribes through a shared observation source.
#[derive(Clone)]
pub struct Flow<T> {
    producer: Arc<dyn Fn() -> FlowResult<T> + Send + Sync>,
    observation: Option<Arc<FlowObservation>>,
}

/// Cancellation token for one flow subscription.
///
/// The token represents the collector lifetime, not the lifetime of the upstream
/// data source. `cancel` marks the collector as cancelled and runs registered
/// hooks, typically to wake a thread parked in a condition variable wait.
#[derive(Clone)]
pub struct FlowCancellation {
    inner: Arc<FlowCancellationInner>,
}

type FlowCancellationCallback = Arc<dyn Fn() + Send + Sync>;

struct FlowCancellationInner {
    nextId: AtomicUsize,
    hooks: arc_swap::ArcSwapOption<HashMap<usize, FlowCancellationCallback>>,
}

/// Guard that unregisters a flow cancellation hook when dropped.
pub struct FlowCancellationHook {
    cancellation: Weak<FlowCancellationInner>,
    id: Option<usize>,
}

#[derive(Clone)]
struct FlowObservation {
    subscribe:
        Arc<dyn Fn(Arc<dyn Fn() + Send + Sync>) -> FlowObservationSubscription + Send + Sync>,
}

trait FlowObservationGuard: Send {}

impl<T> FlowObservationGuard for T where T: Send {}

/// Guard that keeps a shared flow observation subscription active.
pub struct FlowObservationSubscription {
    _guard: Box<dyn FlowObservationGuard>,
}

/// Handle returned by a live Flow subscription.
pub struct FlowSubscription {
    cancellation: FlowCancellation,
    _observation: Option<FlowObservationSubscription>,
}

impl FlowSubscription {
    /// Cancels this Flow subscription and unregisters it from the shared source.
    pub fn cancel(self) {
        self.cancellation.cancel();
    }
}

impl Drop for FlowSubscription {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

impl FlowCancellation {
    /// Creates an uncancelled collector lifetime token.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(FlowCancellationInner {
                nextId: AtomicUsize::new(0),
                hooks: arc_swap::ArcSwapOption::from_pointee(HashMap::new()),
            }),
        }
    }

    /// Cancels this collector lifetime and invokes all active cancellation hooks.
    ///
    /// Calling this more than once has no additional effect.
    pub fn cancel(&self) {
        let callbacks = self.inner.hooks.swap(None);
        for callback in callbacks.iter().flat_map(|hooks| hooks.values()) {
            callback();
        }
    }

    #[allow(non_snake_case)]
    /// Returns whether this collector lifetime has been cancelled.
    pub fn isCancelled(&self) -> bool {
        self.inner.hooks.load().is_none()
    }

    #[allow(non_snake_case)]
    /// Registers a hook invoked when `cancel` is called.
    ///
    /// The returned guard unregisters the hook when dropped. If the token is
    /// already cancelled, the callback is invoked immediately and the guard does
    /// not register anything.
    pub fn addCancelHook(
        &self,
        callback: impl Fn() + Send + Sync + 'static,
    ) -> FlowCancellationHook {
        let callback: FlowCancellationCallback = Arc::new(callback);
        let id = self.inner.nextId.fetch_add(1, Ordering::Relaxed);
        let previous = self.inner.hooks.rcu(|current| {
            let mut hooks = current.as_deref().cloned()?;
            hooks.insert(id, callback.clone());
            Some(Arc::new(hooks))
        });
        let id = if previous.is_some() {
            Some(id)
        } else {
            callback();
            None
        };
        FlowCancellationHook {
            cancellation: Arc::downgrade(&self.inner),
            id,
        }
    }
}

impl Drop for FlowCancellationHook {
    fn drop(&mut self) {
        let Some(id) = self.id.take() else {
            return;
        };
        let Some(inner) = self.cancellation.upgrade() else {
            return;
        };
        inner.hooks.rcu(|current| {
            let mut hooks = current.as_deref().cloned()?;
            hooks.remove(&id);
            Some(Arc::new(hooks))
        });
    }
}

impl<T> Flow<T> {
    /// Creates a one-shot flow that emits the value returned by `producer`.
    pub fn new<F>(producer: F) -> Self
    where
        F: Fn() -> FlowResult<T> + Send + Sync + 'static,
    {
        Self {
            producer: Arc::new(producer),
            observation: None,
        }
    }

    /// Creates a flow backed by a shared observation source.
    #[allow(non_snake_case)]
    fn newObservedWithObservation<F>(
        producer: F,
        observation: FlowObservation,
    ) -> Self
    where
        F: Fn() -> FlowResult<T> + Send + Sync + 'static,
    {
        Self {
            producer: Arc::new(producer),
            observation: Some(Arc::new(observation)),
        }
    }

    /// Reads the current value once.
    pub fn first(&self) -> FlowResult<T> {
        (self.producer)()
    }

    #[allow(non_snake_case)]
    /// Subscribes to this flow through its shared observation source.
    ///
    /// The subscriber receives the current value first. When this flow is backed
    /// by a shared observed source, later source changes invoke `subscriber`
    /// without creating a blocking collector thread for this subscription.
    pub fn subscribeWithCancellation<F>(
        &self,
        cancellation: FlowCancellation,
        subscriber: F,
    ) -> FlowResult<FlowSubscription>
    where
        T: Send + 'static,
        F: Fn(T) + Send + Sync + 'static,
    {
        if cancellation.isCancelled() {
            return Ok(FlowSubscription {
                cancellation,
                _observation: None,
            });
        }

        subscriber(self.first()?);

        if cancellation.isCancelled() {
            return Ok(FlowSubscription {
                cancellation,
                _observation: None,
            });
        }

        let observation = self.observation.as_ref().map(|observation| {
            let producer = Arc::clone(&self.producer);
            let subscriber = Arc::new(subscriber);
            let cancellationForCallback = cancellation.clone();
            (observation.subscribe)(Arc::new(move || {
                if cancellationForCallback.isCancelled() {
                    return;
                }
                if let Ok(value) = producer() {
                    if !cancellationForCallback.isCancelled() {
                        subscriber(value);
                    }
                }
            }))
        });

        Ok(FlowSubscription {
            cancellation,
            _observation: observation,
        })
    }

    /// Reads the current value and returns it only when `predicate` matches.
    pub fn firstWhere<P>(&self, predicate: P) -> FlowResult<Option<T>>
    where
        P: Fn(&T) -> bool,
    {
        let value = self.first()?;
        if predicate(&value) {
            Ok(Some(value))
        } else {
            Ok(None)
        }
    }

    /// Maps each collected value into another value.
    pub fn map<U, F>(&self, transform: F) -> Flow<U>
    where
        T: 'static,
        U: 'static,
        F: Fn(T) -> U + Send + Sync + 'static,
    {
        let producer = Arc::clone(&self.producer);
        Flow {
            producer: Arc::new(move || producer().map(&transform)),
            observation: self.observation.clone(),
        }
    }

    #[allow(non_snake_case)]
    /// Maps each collected value with a transform that may fail.
    pub fn mapResult<U, F>(&self, transform: F) -> Flow<U>
    where
        T: 'static,
        U: 'static,
        F: Fn(T) -> FlowResult<U> + Send + Sync + 'static,
    {
        let producer = Arc::clone(&self.producer);
        Flow {
            producer: Arc::new(move || transform(producer()?)),
            observation: self.observation.clone(),
        }
    }

    /// Replaces producer errors with a handler result.
    pub fn catch<F>(&self, handler: F) -> Flow<T>
    where
        T: 'static,
        F: Fn(PreferencesDataStoreError) -> FlowResult<T> + Send + Sync + 'static,
    {
        let producer = Arc::clone(&self.producer);
        Flow {
            producer: Arc::new(move || match producer() {
                Ok(value) => Ok(value),
                Err(error) => handler(error),
            }),
            observation: self.observation.clone(),
        }
    }

    /// Converts this flow into a `StateFlow`.
    ///
    /// This mirrors Kotlin `stateIn` at the simplified runtime level: the returned
    /// state starts from `initialValue` and is immediately updated from the
    /// upstream flow. Observed flows subscribe through the shared observation
    /// source, so `stateIn` shares the same parked dispatcher used by watch
    /// subscriptions instead of creating its own blocking collector thread.
    pub fn stateIn(
        &self,
        _scope: CoroutineScope,
        _started: SharingStarted,
        initialValue: T,
    ) -> StateFlow<T>
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        let stateFlow = StateFlow::new(initialValue);
        let cancellation = FlowCancellation::new();
        // The sharing subscription belongs to the resulting state, not vice
        // versa. Its callback must not retain its owner and form a cycle.
        let target = Arc::downgrade(&stateFlow.inner);
        if let Ok(subscription) = self.subscribeWithCancellation(cancellation, move |value| {
            if let Some(inner) = target.upgrade() {
                StateFlow { inner }.set_value(value);
            }
        }) {
            stateFlow.setUpstreamSubscription(subscription);
        }
        stateFlow
    }
}

impl<T> FlowLike<T> for Flow<T>
where
    T: Clone,
{
    fn first(&self) -> FlowResult<T> {
        Flow::first(self)
    }
}

#[derive(Clone, Debug)]
/// Placeholder scope type used to mirror Kotlin `stateIn` call sites.
pub struct CoroutineScope;

#[derive(Clone, Debug)]
/// Supported sharing policy for Flow-to-StateFlow conversion.
pub enum SharingStarted {
    Lazily,
}

#[derive(Clone)]
/// Mutable observable value with Kotlin StateFlow-like semantics.
pub struct StateFlow<T> {
    inner: Arc<StateFlowInner<T>>,
}

struct StateFlowInner<T> {
    snapshot: ArcSwap<StateFlowSnapshot<T>>,
    nextSubscriberId: AtomicUsize,
    subscribers: ArcSwap<HashMap<usize, Arc<StateFlowDispatch<T>>>>,
    upstreamSubscription: ArcSwapOption<tokio::sync::Mutex<FlowSubscription>>,
    upstreamStateSubscriptions: ArcSwap<Vec<Arc<tokio::sync::Mutex<StateFlowUpstreamSubscription>>>>,
}

type StateProjectionKey = (&'static str, std::any::TypeId);
type StateProjectionValue = Arc<dyn std::any::Any + Send + Sync>;
type StateProjector<T> = Arc<dyn Fn(&T) -> StateProjectionValue + Send + Sync>;

struct StateFlowSnapshot<T> {
    value: Arc<T>,
    version: u64,
    projections: HashMap<StateProjectionKey, (StateProjectionValue, StateProjector<T>)>,
}

struct StateFlowDispatch<T> {
    pending: AtomicBool,
    subscriber: tokio::sync::Mutex<StateFlowSubscriber<T>>,
}

struct StateFlowSubscriber<T> {
    callback: Box<dyn FnMut(Arc<T>) + Send>,
    lastVersion: Option<u64>,
}

impl<T: Clone + PartialEq + Sync> StateFlowDispatch<T> {
    /// Delivers pending state revisions serially without waiting for an active callback.
    fn notify(&self, flow: &StateFlow<T>) {
        self.pending.store(true, Ordering::SeqCst);
        loop {
            let Ok(mut subscriber) = self.subscriber.try_lock() else {
                return;
            };
            while self.pending.swap(false, Ordering::SeqCst) {
                let snapshot = flow.inner.snapshot.load();
                if subscriber.lastVersion.is_none_or(|previous| previous < snapshot.version) {
                    subscriber.lastVersion = Some(snapshot.version);
                    let value = Arc::clone(&snapshot.value);
                    drop(snapshot);
                    (subscriber.callback)(value);
                }
            }
            drop(subscriber);
            // A notifier can publish while the last owner is releasing its callback.
            if !self.pending.load(Ordering::SeqCst) {
                return;
            }
        }
    }
}

struct StateFlowUpstreamSubscription {
    cancel: Option<Box<dyn FnOnce() + Send>>,
}

impl StateFlowUpstreamSubscription {
    /// Retains an upstream subscription until its derived state is dropped.
    fn new(cancel: impl FnOnce() + Send + 'static) -> Self {
        Self { cancel: Some(Box::new(cancel)) }
    }
}

impl Drop for StateFlowUpstreamSubscription {
    /// Detaches the upstream subscription.
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
    }
}

impl<T> StateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    /// Creates a state flow with an initial value.
    pub fn new(initialValue: T) -> Self {
        Self {
            inner: Arc::new(StateFlowInner {
                snapshot: ArcSwap::from_pointee(StateFlowSnapshot {
                    value: Arc::new(initialValue),
                    version: 0,
                    projections: HashMap::new(),
                }),
                nextSubscriberId: AtomicUsize::new(0),
                subscribers: ArcSwap::from_pointee(HashMap::new()),
                upstreamSubscription: ArcSwapOption::const_empty(),
                upstreamStateSubscriptions: ArcSwap::from_pointee(Vec::new()),
            }),
        }
    }

    /// Replaces the collector whose lifetime is bound to this derived flow.
    #[allow(non_snake_case)]
    fn setUpstreamSubscription(&self, subscription: FlowSubscription) {
        self.inner.upstreamSubscription.store(Some(Arc::new(tokio::sync::Mutex::new(subscription))));
    }

    /// Give external sources a non-owning target and detach them with the last reader.
    pub(crate) fn weakTarget(&self) -> impl Fn() -> Option<Self> + Send + Sync + 'static
    where T: Send + 'static {
        let target = Arc::downgrade(&self.inner);
        move || target.upgrade().map(|inner| Self { inner })
    }

    /// Tie an external observation to this flow rather than to its source's lifetime.
    pub(crate) fn onDetach(&self, cancel: impl FnOnce() + Send + 'static) {
        self.addUpstreamStateSubscription(StateFlowUpstreamSubscription::new(cancel));
    }

    /// Retains an upstream observation until the derived flow is dropped.
    #[allow(non_snake_case)]
    fn addUpstreamStateSubscription(&self, subscription: StateFlowUpstreamSubscription) {
        let subscription = Arc::new(tokio::sync::Mutex::new(subscription));
        self.inner.upstreamStateSubscriptions.rcu(|current| {
            let mut subscriptions = (**current).clone();
            subscriptions.push(subscription.clone());
            subscriptions
        });
    }

    /// Binds an upstream collector's cancellation to this derived state's owner.
    #[allow(non_snake_case)]
    pub fn upstreamCollector(
        &self,
        cancellation: FlowCancellation,
    ) -> impl Fn(T) -> bool + Send + Sync + 'static
    where
        T: Send + 'static,
    {
        self.setUpstreamSubscription(FlowSubscription {
            cancellation,
            _observation: None,
        });
        let target = Arc::downgrade(&self.inner);
        move |value| {
            let Some(inner) = target.upgrade() else {
                return false;
            };
            StateFlow { inner }.set_value(value);
            true
        }
    }

    /// Retains an event source until the last owner of this derived flow is released.
    #[allow(non_snake_case)]
    pub fn withObservationGuard<G: Send + 'static>(self, guard: G) -> Self {
        self.addUpstreamStateSubscription(StateFlowUpstreamSubscription::new(move || drop(guard)));
        self
    }

    /// Reuses a named projection of the current revision.
    /// A projection key and result type must identify one context-free transformation.
    #[allow(non_snake_case)]
    pub fn cachedProjection<R: Clone + Send + Sync + 'static>(
        &self, key: &'static str, project: impl Fn(&T) -> R + Send + Sync + 'static,
    ) -> R {
        let key = (key, std::any::TypeId::of::<R>());
        let project: StateProjector<T> = Arc::new(move |value| Arc::new(project(value)));
        loop {
            let current = self.inner.snapshot.load_full();
            if let Some((value, _)) = current.projections.get(&key) {
                return value.downcast_ref::<R>().expect("projection result type must match its key").clone();
            }
            let value = project(&current.value);
            let mut projections = current.projections.clone();
            projections.insert(key, (value.clone(), project.clone()));
            let next = Arc::new(StateFlowSnapshot {
                value: current.value.clone(),
                version: current.version,
                projections,
            });
            let previous = self.inner.snapshot.compare_and_swap(&current, next);
            if Arc::ptr_eq(&previous, &current) {
                return value.downcast_ref::<R>().expect("projection result type must match its key").clone();
            }
        }
    }

    /// Returns the current state value.
    pub fn value(&self) -> T {
        self.inner.snapshot.load().value.as_ref().clone()
    }

    /// Shares the current immutable value for readers that need only a few fields.
    pub fn sharedValue(&self) -> Arc<T> {
        self.inner.snapshot.load().value.clone()
    }

    /// Reads a state value and publication revision from the same immutable snapshot.
    #[allow(non_snake_case)]
    pub fn versionedValue(&self) -> (T, u64) {
        let snapshot = self.inner.snapshot.load();
        (snapshot.value.as_ref().clone(), snapshot.version)
    }

    /// Reads the current state value.
    pub fn first(&self) -> FlowResult<T> {
        Ok(self.value())
    }

    /// Reads the current value when it satisfies `predicate`.
    pub fn firstWhere<P>(&self, predicate: P) -> FlowResult<Option<T>>
    where
        P: Fn(&T) -> bool,
    {
        let value = self.value();
        Ok(predicate(&value).then_some(value))
    }

    /// Updates the current value and notifies collectors when it changed.
    pub fn set_value(&self, value: T) {
        let value = Arc::new(value);
        self.updateSnapshot(|current| (current != value.as_ref()).then(|| value.clone()));
    }

    /// Updates the current value only when the current value equals `expect`.
    pub fn compare_and_set(&self, expect: T, update: T) -> bool {
        let update = Arc::new(update);
        self.updateSnapshot(|current| (current == &expect).then(|| update.clone()))
    }

    /// Atomically applies a retryable snapshot transformation and then observes the publication.
    fn updateSnapshot(&self, update: impl Fn(&T) -> Option<Arc<T>>) -> bool {
        loop {
            let current = self.inner.snapshot.load_full();
            let Some(value) = update(&current.value) else {
                return false;
            };
            let projections = current.projections.iter()
                .map(|(key, (_, project))| (*key, (project(&value), project.clone())))
                .collect();
            let next = Arc::new(StateFlowSnapshot {
                value,
                version: current.version + 1,
                projections,
            });
            let previous = self.inner.snapshot.compare_and_swap(&current, next);
            if Arc::ptr_eq(&previous, &current) {
                let subscribers = self.inner.subscribers.load_full();
                for subscriber in subscribers.values() {
                    subscriber.notify(self);
                }
                return true;
            }
        }
    }

    /// Subscribes to value changes and immediately emits the current value.
    pub fn subscribe<F>(&self, mut subscriber: F) -> usize
    where
        F: FnMut(T) + Send + 'static,
    {
        self.subscribeShared(None, move |value| subscriber(value.as_ref().clone()))
    }

    /// Register a shared-value observer and reconcile publications during initialization.
    fn subscribeShared<F>(&self, lastVersion: Option<u64>, subscriber: F) -> usize
    where
        F: FnMut(Arc<T>) + Send + 'static,
    {
        let dispatch = Arc::new(StateFlowDispatch {
            pending: AtomicBool::new(false),
            subscriber: tokio::sync::Mutex::new(StateFlowSubscriber {
                callback: Box::new(subscriber),
                lastVersion,
            }),
        });
        if lastVersion.is_none() {
            dispatch.notify(self);
        }
        let id = self.inner.nextSubscriberId.fetch_add(1, Ordering::Relaxed);
        self.inner.subscribers.rcu(|current| {
            let mut subscribers = (**current).clone();
            subscribers.insert(id, dispatch.clone());
            subscribers
        });
        // Reconcile a publication made during the initial callback.
        dispatch.notify(self);
        id
    }

    /// Removes a previously registered state-flow subscriber.
    pub fn unsubscribe(&self, subscriptionId: usize) {
        self.inner.subscribers.rcu(|current| {
            let mut subscribers = (**current).clone();
            subscribers.remove(&subscriptionId);
            subscribers
        });
    }

    /// Derives a new state flow by transforming each source value.
    pub fn map<U, F>(&self, transform: F) -> StateFlow<U>
    where
        T: Send + 'static,
        U: Clone + PartialEq + Send + Sync + 'static,
        F: Fn(T) -> U + Send + Sync + 'static,
    {
        self.mapRef(move |value| transform(value.clone()))
    }

    /// Projects each distinct value without copying the entire source value.
    pub fn mapRef<U, F>(&self, transform: F) -> StateFlow<U>
    where
        T: Send + 'static,
        U: Clone + PartialEq + Send + Sync + 'static,
        F: Fn(&T) -> U + Send + Sync + 'static,
    {
        let snapshot = self.inner.snapshot.load();
        let version = snapshot.version;
        let mut latest = Arc::clone(&snapshot.value);
        drop(snapshot);
        let stateFlow = StateFlow::new(transform(latest.as_ref()));
        let target = stateFlow.weakTarget();
        let subscriptionId = self.subscribeShared(Some(version), move |value| {
            if let Some(target) = target() {
                // Release the previous allocation even when an equal value was republished.
                let changed = latest != value;
                latest = value;
                if changed {
                    target.set_value(transform(latest.as_ref()));
                }
            }
        });
        let source = self.clone();
        stateFlow.addUpstreamStateSubscription(StateFlowUpstreamSubscription::new(move || {
            source.unsubscribe(subscriptionId);
        }));
        stateFlow
    }
}

/// Records a combined input when its source publishes a different value.
fn subscribeCombinedSource<S, T>(
    combined: &StateFlow<T>,
    source: &StateFlow<S>,
    field: impl Fn(&mut T) -> &mut S + Send + 'static,
) where
    S: Clone + PartialEq + Send + Sync + 'static,
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let target = Arc::downgrade(&combined.inner);
    let subscriptionId = source.subscribeShared(None, move |value| {
        let value = value.as_ref();
        if let Some(inner) = target.upgrade() {
            StateFlow { inner }.updateSnapshot(|current| {
                let mut next = current.clone();
                let entry = field(&mut next);
                if entry == value {
                    return None;
                }
                *entry = value.clone();
                Some(Arc::new(next))
            });
        }
    });
    let source = source.clone();
    combined.addUpstreamStateSubscription(StateFlowUpstreamSubscription::new(move || {
        source.unsubscribe(subscriptionId);
    }));
}

/// Combines two state flows into one derived state flow.
pub fn combine2<A, B, R, F>(
    source1: &StateFlow<A>,
    source2: &StateFlow<B>,
    transform: F,
) -> StateFlow<R>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    B: Clone + PartialEq + Send + Sync + 'static,
    R: Clone + PartialEq + Send + Sync + 'static,
    F: Fn(A, B) -> R + Send + Sync + 'static,
{
    let combined = StateFlow::new((source1.value(), source2.value()));
    let state = combined.map(move |(a, b)| transform(a, b));
    subscribeCombinedSource(&combined, source1, |state| &mut state.0);
    subscribeCombinedSource(&combined, source2, |state| &mut state.1);
    state
}

/// Combines three state flows into one derived state flow.
pub fn combine3<A, B, C, R, F>(
    source1: &StateFlow<A>,
    source2: &StateFlow<B>,
    source3: &StateFlow<C>,
    transform: F,
) -> StateFlow<R>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    B: Clone + PartialEq + Send + Sync + 'static,
    C: Clone + PartialEq + Send + Sync + 'static,
    R: Clone + PartialEq + Send + Sync + 'static,
    F: Fn(A, B, C) -> R + Send + Sync + 'static,
{
    let combined = StateFlow::new((source1.value(), source2.value(), source3.value()));
    let state = combined.map(move |(a, b, c)| transform(a, b, c));
    subscribeCombinedSource(&combined, source1, |state| &mut state.0);
    subscribeCombinedSource(&combined, source2, |state| &mut state.1);
    subscribeCombinedSource(&combined, source3, |state| &mut state.2);
    state
}

/// Combines four state flows into one derived state flow.
pub fn combine4<A, B, C, D, R, F>(
    source1: &StateFlow<A>,
    source2: &StateFlow<B>,
    source3: &StateFlow<C>,
    source4: &StateFlow<D>,
    transform: F,
) -> StateFlow<R>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    B: Clone + PartialEq + Send + Sync + 'static,
    C: Clone + PartialEq + Send + Sync + 'static,
    D: Clone + PartialEq + Send + Sync + 'static,
    R: Clone + PartialEq + Send + Sync + 'static,
    F: Fn(A, B, C, D) -> R + Send + Sync + 'static,
{
    let combined = StateFlow::new((source1.value(), source2.value(), source3.value(), source4.value()));
    let state = combined.map(move |(a, b, c, d)| transform(a, b, c, d));
    subscribeCombinedSource(&combined, source1, |state| &mut state.0);
    subscribeCombinedSource(&combined, source2, |state| &mut state.1);
    subscribeCombinedSource(&combined, source3, |state| &mut state.2);
    subscribeCombinedSource(&combined, source4, |state| &mut state.3);
    state
}

/// Combines five state flows into one derived state flow.
pub fn combine5<A, B, C, D, E, R, F>(
    source1: &StateFlow<A>,
    source2: &StateFlow<B>,
    source3: &StateFlow<C>,
    source4: &StateFlow<D>,
    source5: &StateFlow<E>,
    transform: F,
) -> StateFlow<R>
where
    A: Clone + PartialEq + Send + Sync + 'static,
    B: Clone + PartialEq + Send + Sync + 'static,
    C: Clone + PartialEq + Send + Sync + 'static,
    D: Clone + PartialEq + Send + Sync + 'static,
    E: Clone + PartialEq + Send + Sync + 'static,
    R: Clone + PartialEq + Send + Sync + 'static,
    F: Fn(A, B, C, D, E) -> R + Send + Sync + 'static,
{
    let combined = StateFlow::new((source1.value(), source2.value(), source3.value(), source4.value(), source5.value()));
    let state = combined.map(move |(a, b, c, d, e)| transform(a, b, c, d, e));
    subscribeCombinedSource(&combined, source1, |state| &mut state.0);
    subscribeCombinedSource(&combined, source2, |state| &mut state.1);
    subscribeCombinedSource(&combined, source3, |state| &mut state.2);
    subscribeCombinedSource(&combined, source4, |state| &mut state.3);
    subscribeCombinedSource(&combined, source5, |state| &mut state.4);
    state
}

impl<T> FlowLike<T> for StateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    fn first(&self) -> FlowResult<T> {
        StateFlow::first(self)
    }
}

impl<T> StateFlowLike<T> for StateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    fn value(&self) -> T {
        StateFlow::value(self)
    }
}

#[derive(Clone)]
/// Mutable wrapper around `StateFlow` used by preferences and runtime state.
pub struct MutableStateFlow<T> {
    state: StateFlow<T>,
}

impl<T> MutableStateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    /// Creates a mutable state flow with an initial value.
    pub fn new(initialValue: T) -> Self {
        Self {
            state: StateFlow::new(initialValue),
        }
    }

    #[allow(non_snake_case)]
    /// Returns the read-oriented state-flow view.
    pub fn asStateFlow(&self) -> StateFlow<T> {
        self.state.clone()
    }

    /// Returns the current value.
    pub fn value(&self) -> T {
        self.state.value()
    }

    /// Reads the current value.
    pub fn first(&self) -> FlowResult<T> {
        Ok(self.value())
    }

    /// Updates the current value and notifies subscribers when it changed.
    pub fn set_value(&self, value: T) {
        self.state.set_value(value);
    }

    /// Subscribes to value changes and immediately emits the current value.
    pub fn subscribe<F>(&self, subscriber: F) -> usize
    where
        F: FnMut(T) + Send + 'static,
    {
        self.state.subscribe(subscriber)
    }

    /// Removes a previously registered subscriber.
    pub fn unsubscribe(&self, subscriptionId: usize) {
        self.state.unsubscribe(subscriptionId);
    }

    /// Updates the current value only when the current value equals `expect`.
    pub fn compare_and_set(&self, expect: T, update: T) -> bool {
        self.state.compare_and_set(expect, update)
    }

    /// Applies an atomic transformation to the current value.
    pub fn update<F>(&self, update: F)
    where
        F: FnMut(&mut T),
    {
        let mut update = update;
        loop {
            let current = self.value();
            let mut next = current.clone();
            update(&mut next);
            if current == next {
                return;
            }
            if self.compare_and_set(current, next) {
                return;
            }
        }
    }
}

impl<T> FlowLike<T> for MutableStateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    fn first(&self) -> FlowResult<T> {
        MutableStateFlow::first(self)
    }
}

impl<T> StateFlowLike<T> for MutableStateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    fn value(&self) -> T {
        MutableStateFlow::value(self)
    }
}

impl<T> MutableStateFlowLike<T> for MutableStateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    fn set_value(&self, value: T) {
        MutableStateFlow::set_value(self, value);
    }

    fn compare_and_set(&self, expect: T, update: T) -> bool {
        MutableStateFlow::compare_and_set(self, expect, update)
    }

    fn update<F>(&self, update: F)
    where
        F: FnMut(&mut T),
    {
        MutableStateFlow::update(self, update);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
/// Strongly typed key for entries in a `Preferences` value.
pub struct PreferencesKey {
    pub name: String,
}

#[allow(non_snake_case)]
/// Creates a string preferences key.
pub fn stringPreferencesKey(name: &str) -> PreferencesKey {
    PreferencesKey {
        name: name.to_string(),
    }
}

#[derive(Clone, Debug, Default)]
/// In-memory representation of a preferences file.
pub struct Preferences {
    pub(crate) values: Arc<HashMap<String, Value>>,
    pub(crate) pendingMutations: BTreeMap<String, PreferencesTransactionMutation>,
    pub(crate) commit: Option<Arc<crate::Transaction::kernel::FileCommit>>,
    pub(crate) legacy: Option<Value>,
    // Replay metadata only; business values have one owner in `values`.
    pub(crate) view: Option<crate::Transaction::Data>,
}

impl PartialEq for Preferences {
    /// Compares persisted values independently of transient edit intentions.
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
    }
}

impl Eq for Preferences {}

impl Preferences {
    pub(crate) fn setReplayContext(&mut self, source: &crate::Transaction::Data) {
        let mut context = crate::Transaction::Data::empty(source.owner.clone());
        context.revision = source.revision.clone();
        context.deleted = source.deleted.clone();
        context.aliases = source.aliases.clone();
        context.versions = source.versions.clone();
        context.additions = source.additions.clone();
        self.view = Some(context);
    }

    /// Identifies the exact immutable snapshot, including intervening writes that restore old values.
    pub(crate) fn sharesSnapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.values, &other.values)
    }

    /// Reads a preference value by key.
    pub fn get(&self, key: &PreferencesKey) -> Option<&Value> {
        self.values.get(&key.name)
    }

    /// Decodes one optional entry using its declared JSON type and rejects mismatches.
    pub fn getTyped<T: serde::de::DeserializeOwned>(
        &self,
        key: &PreferencesKey,
    ) -> Result<Option<T>, PreferencesDataStoreError> {
        self.get(key)
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(Into::into)
    }

    /// Copy retained entries only: a replaced/deleted value never enters the
    /// new snapshot. Other readers keep their immutable snapshot for rollback.
    fn writableValuesExcluding(&mut self, key: &str) -> &mut HashMap<String, Value> {
        if Arc::strong_count(&self.values) > 1 {
            self.values = Arc::new(self.values.iter()
                .filter(|(name, _)| name.as_str() != key)
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect());
        }
        // A weak mutation witness must not force a deep clone. make_mut moves
        // the unique map and disconnects weak observers without cloning values.
        Arc::make_mut(&mut self.values)
    }

    /// Updates a preference value and clones the shared map only when needed.
    pub fn set(&mut self, key: &PreferencesKey, value: impl Into<Value>) {
        let value = value.into();
        if self.values.get(&key.name) == Some(&value) {
            return;
        }
        self.pendingMutations.insert(
            key.name.clone(),
            PreferencesTransactionMutation {
                key: key.name.clone(),
                operation: "set".into(),
                // The final value already belongs to this snapshot. Resolve it
                // when exporting the mutation instead of keeping a second tree.
                value: Value::Null,
            },
        );
        self.writableValuesExcluding(&key.name).insert(key.name.clone(), value);
    }

    /// Removes a preference value and clones the shared map only when needed.
    pub fn remove(&mut self, key: &PreferencesKey) {
        if !self.values.contains_key(&key.name) {
            return;
        }
        self.pendingMutations.insert(
            key.name.clone(),
            PreferencesTransactionMutation {
                key: key.name.clone(),
                operation: "delete".into(),
                value: Value::Null,
            },
        );
        self.writableValuesExcluding(&key.name).remove(&key.name);
    }

    /// Adds one integer delta and records the operation rather than an absolute replacement.
    pub fn incrementInteger(
        &mut self,
        key: &PreferencesKey,
        delta: i64,
    ) -> Result<(), PreferencesDataStoreError> {
        let current = match self.get(key) {
            None => 0,
            Some(value) => value.as_i64().ok_or_else(|| {
                PreferencesDataStoreError::Message(
                    "Integer increment requires an integer entry".into(),
                )
            })?,
        };
        let value = current.checked_add(delta).ok_or_else(|| {
            PreferencesDataStoreError::Message("Preference integer overflow".into())
        })?;
        let mutation = match self.pendingMutations.get(&key.name) {
            None => PreferencesTransactionMutation {
                key: key.name.clone(),
                operation: "increment".into(),
                value: delta.into(),
            },
            Some(mutation) if mutation.operation == "increment" => {
                let previous = mutation.value.as_i64().ok_or_else(|| {
                    PreferencesDataStoreError::Message("Invalid pending increment".into())
                })?;
                let combined = previous.checked_add(delta).ok_or_else(|| {
                    PreferencesDataStoreError::Message("Preference integer delta overflow".into())
                })?;
                PreferencesTransactionMutation {
                    key: key.name.clone(),
                    operation: "increment".into(),
                    value: combined.into(),
                }
            }
            Some(_) => PreferencesTransactionMutation {
                key: key.name.clone(),
                operation: "set".into(),
                value: value.into(),
            },
        };
        Arc::make_mut(&mut self.values).insert(key.name.clone(), value.into());
        self.pendingMutations.insert(key.name.clone(), mutation);
        Ok(())
    }

    /// Assigns one object field without replacing concurrent edits to other fields.
    pub fn setObjectField(
        &mut self,
        key: &PreferencesKey,
        field: &str,
        value: Value,
    ) -> Result<(), PreferencesDataStoreError> {
        let mut object = match self.get(key) {
            None => serde_json::Map::new(),
            Some(value) => value.as_object().cloned().ok_or_else(|| {
                PreferencesDataStoreError::Message(
                    "Object field update requires an object entry".into(),
                )
            })?,
        };
        if object.get(field) == Some(&value) {
            return Ok(());
        }
        object.insert(field.to_owned(), value.clone());
        let pending = self.pendingMutations.get(&key.name);
        let mutation = match pending {
            _ if pending.is_none()
                || pending.is_some_and(|mutation| mutation.operation == "patch_object") =>
            {
                let mut patch = match pending {
                    None => PreferencesObjectPatch {
                        set: BTreeMap::new(),
                        delete: Vec::new(),
                    },
                    Some(mutation) => {
                        serde_json::from_value::<PreferencesObjectPatch>(mutation.value.clone())?
                    }
                };
                patch.delete.retain(|key| key != field);
                patch.set.insert(field.to_owned(), value);
                PreferencesTransactionMutation {
                    key: key.name.clone(),
                    operation: "patch_object".into(),
                    value: serde_json::to_value(patch)?,
                }
            }
            _ => PreferencesTransactionMutation {
                key: key.name.clone(),
                operation: "set".into(),
                value: Value::Object(object.clone()),
            },
        };
        Arc::make_mut(&mut self.values).insert(key.name.clone(), Value::Object(object));
        self.pendingMutations.insert(key.name.clone(), mutation);
        Ok(())
    }

    /// Checks whether a preference key exists.
    pub fn contains(&self, key: &PreferencesKey) -> bool {
        self.values.contains_key(&key.name)
    }

    /// Borrows entries without copying every serialized record for read-only scans.
    pub fn iterEntries(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.values.iter().map(|(key, value)| (key.as_str(), value))
    }

    /// Returns all preference entries as owned key-value pairs.
    pub fn entries(&self) -> Vec<(String, Value)> {
        self.values
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }
}

impl Serialize for Preferences {
    /// Serializes preferences as a flat map of native JSON values.
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.values.as_ref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Preferences {
    /// Deserializes a flat JSON value map without guessing string contents.
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let mut values = HashMap::<String, Value>::deserialize(deserializer)?;
        let legacy = values.remove(PREFERENCES_REPLICATION_KEY);
        let commit = values.remove("__operit_transaction_commit").map(serde_json::from_value::<crate::Transaction::kernel::FileCommit>)
            .transpose().map_err(serde::de::Error::custom)?.map(Arc::new);
        Ok(Self {
            values: Arc::new(values),
            pendingMutations: BTreeMap::new(),
            commit,
            legacy,
            view: None,
        })
    }
}

#[allow(non_snake_case)]
/// Creates an empty preferences value.
pub fn emptyPreferences() -> Preferences {
    Preferences::default()
}

#[allow(non_snake_case)]
/// Creates a mutable state flow.
pub fn mutableStateFlow<T>(initialValue: T) -> MutableStateFlow<T>
where
    T: Clone + PartialEq + Sync,
{
    MutableStateFlow::new(initialValue)
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
/// Carries independent object-field assignments and explicit deletions.
struct PreferencesObjectPatch {
    set: BTreeMap<String, Value>,
    delete: Vec<String>,
}

#[derive(Clone)]
/// File-backed preferences store with Flow-like observation and optional encryption.
pub struct PreferencesDataStore {
    pub(crate) path: PathBuf,
    pub(crate) storagePath: String,
    pub(crate) storageHost: Arc<dyn RuntimeStorageHost>,
    pub(crate) encryption: Option<Arc<ArcSwapOption<PreferencesEncryption>>>,
    pub(crate) syncOperationStore: Option<SyncOperationStore>,
    pub(crate) syncDescriptor: Option<PreferencesSyncDescriptor>,
    changeSignal: Arc<PreferencesDataStoreChangeSignal>,
    sharedState: Arc<PreferencesDataStoreSharedState>,
    pub(crate) schema: Option<PreferencesSchema>,
}

pub(crate) fn preferenceOwner(path: &str, format: u32) -> crate::Transaction::Owner {
    crate::Transaction::Owner { backend: crate::Transaction::Backend::DataStore, path: path.into(), format, layout: 1 }
}

#[derive(Clone)]
pub(crate) struct PreferencesSchema {
    pub(crate) currentVersion: u32,
    pub(crate) migrate: Arc<crate::Transaction::migration::Definition>,
}

#[path = "NodePreferencesStore.rs"]
mod node_preferences;
pub use node_preferences::{CoreNodeStateStore, CoreNodeSecretStore};

#[derive(Clone, Debug)]
/// Sync metadata describing how a preferences file participates in runtime sync.
pub struct PreferencesSyncDescriptor {
    pub domain: String,
    pub entityType: String,
    pub storagePath: String,
}

impl PreferencesSyncDescriptor {
    /// Creates an explicit preferences sync descriptor.
    pub fn new(
        domain: impl Into<String>,
        entityType: impl Into<String>,
        storagePath: impl Into<String>,
    ) -> Self {
        Self {
            domain: domain.into(),
            entityType: entityType.into(),
            storagePath: storagePath.into(),
        }
    }

    #[allow(non_snake_case)]
    /// Builds the standard sync descriptor for a host-relative storage path.
    pub fn forStoragePath(storagePath: &str) -> Self {
        let path = Path::new(storagePath);
        let fileName = path
            .file_name()
            .expect("preferences storage path must include a file name")
            .to_string_lossy()
            .to_string();
        let entityType = fileName
            .trim_end_matches(".preferences.json")
            .trim_end_matches(".json")
            .to_string();
        Self::new("preferences", entityType, storagePath.to_string())
    }
}

/// Returns the explicit historical payload version for operations written before native JSON.
fn legacyPreferencePayloadVersion() -> u32 {
    1
}

#[derive(Clone, Debug, Deserialize, Serialize)]
/// Carries one independently mergeable preference entry mutation.
pub(crate) struct PreferencesSyncEntryPayload {
    pub(crate) storagePath: String,
    key: String,
    value: Value,
    encrypted: bool,
    #[serde(default = "legacyPreferencePayloadVersion")]
    formatVersion: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schemaVersion: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    migrationSnapshot: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    importCoverage: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    jsonPath: Vec<PreferencesSyncJsonPathSegment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jsonMutation: Option<PreferencesSyncJsonMutation>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
/// Carries one complete entry mutation inside an atomic preference transaction.
pub(crate) struct PreferencesTransactionMutation {
    key: String,
    operation: String,
    value: Value,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
/// Carries all related entry changes committed by one local preference edit.
pub(crate) struct PreferencesSyncTransactionPayload {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    contractVersion: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    logicalTime: Option<i64>,
    pub(crate) storagePath: String,
    encrypted: bool,
    formatVersion: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schemaVersion: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    migrationSnapshot: bool,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    importCoverage: BTreeSet<String>,
    entries: Vec<PreferencesTransactionMutation>,
}

#[derive(Clone, Debug, PartialEq)]
/// Stores one validated incoming preferences mutation ready for batched application.
pub struct PreferencesSyncedEntry {
    pub(crate) storagePath: String,
    encrypted: bool,
    schemaVersion: Option<u32>,
    mutation: PreferencesSyncedMutation,
    id: String,
    revision: crate::Transaction::Revision,
}

#[derive(Clone, Debug, PartialEq)]
enum PreferencesSyncedMutation {
    ReplaceRecords { prefix: String, records: BTreeMap<String,Value> },
    Transaction(Vec<PreferencesSyncedMutation>),
    AliasEntry {
        key: String,
        target: String,
    },
    SetEntry {
        key: String,
        value: Value,
    },
    DeleteEntry {
        key: String,
    },
    IncrementEntry {
        key: String,
        delta: i64,
    },
    PatchObject {
        key: String,
        patch: PreferencesObjectPatch,
    },
    SetJson {
        key: String,
        path: Vec<PreferencesSyncJsonPathSegment>,
        value: Value,
    },
    DeleteJson {
        key: String,
        path: Vec<PreferencesSyncJsonPathSegment>,
    },
}

impl PreferencesSyncedMutation {
    /// Enumerates root entities without interpreting encoded string contents.
    fn keys(&self) -> Vec<&str> {
        match self {
            Self::Transaction(mutations) => mutations.iter().flat_map(Self::keys).collect(),
            Self::AliasEntry { key, target } => vec![key.as_str(), target.as_str()],
            Self::ReplaceRecords {prefix,..} => vec![prefix.as_str()],
            Self::SetEntry { key, .. }
            | Self::DeleteEntry { key }
            | Self::IncrementEntry { key, .. }
            | Self::PatchObject { key, .. }
            | Self::SetJson { key, .. }
            | Self::DeleteJson { key, .. } => vec![key.as_str()],
        }
    }
}

impl PreferencesSyncedEntry {
    /// Validates and decodes one generic synchronization operation as a preferences mutation.
    #[allow(non_snake_case)]
    pub fn fromOperation(operation: &SyncOperation) -> Result<Self, PreferencesDataStoreError> {
        if operation.domain != "preferences" {
            return Err(PreferencesDataStoreError::Message(format!(
                "sync operation does not belong to preferences: {}",
                operation.domain
            )));
        }
        if let Some(version) = operation.payload.get("contractVersion") {
            if version.as_u64() != Some(1)
                || operation
                    .payload
                    .get("logicalTime")
                    .and_then(Value::as_i64)
                    .is_none_or(|time| time < 1)
            {
                return Err(PreferencesDataStoreError::Message(
                    "Invalid preference contract version or logical time".into(),
                ));
            }
        }
        if operation.payload.get("key").and_then(Value::as_str) == Some(PREFERENCES_REPLICATION_KEY)
        {
            return Err(PreferencesDataStoreError::Message(
                "Replication metadata cannot be synchronized as business data".into(),
            ));
        }
        if operation.operation == "transaction" {
            if operation.semantics != SyncOperationSemantics::Transaction {
                return Err(PreferencesDataStoreError::Message(
                    "Preference transactions require transaction semantics".into(),
                ));
            }
            let payload: PreferencesSyncTransactionPayload =
                serde_json::from_value(operation.payload.clone())?;
            validatePluginPreferenceSyncPath(&payload.storagePath)?;
            if payload.formatVersion != 2 || payload.entries.len() < 2 {
                return Err(PreferencesDataStoreError::Message(
                    "Invalid preference transaction version or entry count".into(),
                ));
            }
            let mut mutations = Vec::new();
            let mut keys = BTreeSet::new();
            for entry in payload.entries {
                if entry.operation == "alias"
                    || matches!(
                        entry.key.as_str(),
                        PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY
                    )
                    || !keys.insert(entry.key.clone())
                {
                    return Err(PreferencesDataStoreError::Message(
                        "Preference transactions must have unique business keys".into(),
                    ));
                }
                let entryPayload = PreferencesSyncEntryPayload {
                    storagePath: payload.storagePath.clone(),
                    key: entry.key,
                    value: entry.value,
                    encrypted: payload.encrypted,
                    formatVersion: 2,
                    schemaVersion: payload.schemaVersion,
                    migrationSnapshot: payload.migrationSnapshot,
                    importCoverage: payload.importCoverage.clone(),
                    jsonPath: Vec::new(),
                    jsonMutation: None,
                };
                mutations.push(decodePreferencesSyncedMutation(
                    &entry.operation,
                    &entryPayload,
                )?);
            }
            let expected = serde_json::to_string(&(payload.storagePath.as_str(), keys))?;
            if operation.entityId != expected {
                return Err(PreferencesDataStoreError::Message(
                    "Preference transaction identity does not match its entries".into(),
                ));
            }
            return Ok(Self {
                id: operation.opId.clone(),
                revision: crate::Transaction::Revision::fromOperation(operation),
                storagePath: payload.storagePath,
                encrypted: payload.encrypted,
                schemaVersion: payload.schemaVersion,
                mutation: PreferencesSyncedMutation::Transaction(mutations),
            });
        }
        let payload: PreferencesSyncEntryPayload =
            serde_json::from_value(operation.payload.clone())?;
        validatePluginPreferenceSyncPath(&payload.storagePath)?;
        match payload.formatVersion {
            1 => {}
            2 => {
                if matches!(
                    payload.key.as_str(),
                    PREFERENCES_SCHEMA_VERSION_KEY_NAME | PREFERENCES_REPLICATION_KEY
                ) {
                    return Err(PreferencesDataStoreError::Message(
                        "Schema metadata cannot be synchronized as a business entry".into(),
                    ));
                }
                if !payload.jsonPath.is_empty() || payload.jsonMutation.is_some() {
                    return Err(PreferencesDataStoreError::Message(
                        "Native JSON preferences must synchronize complete entries".into(),
                    ));
                }
            }
            version => {
                return Err(PreferencesDataStoreError::Message(format!(
                    "Unsupported preference payload version: {version}"
                )))
            }
        }
        let expectedEntityId =
            preferenceMutationEntityId(&payload.storagePath, &payload.key, &payload.jsonPath)?;
        if operation.entityId != expectedEntityId {
            return Err(PreferencesDataStoreError::Message(
                "preference sync entity id does not match its payload".to_string(),
            ));
        }
        if matches!(
            operation.operation.as_str(),
            "increment" | "patch_object" | "alias"
        ) && operation.semantics != SyncOperationSemantics::Transaction
        {
            return Err(PreferencesDataStoreError::Message(
                "Preference deltas and aliases require transaction semantics".into(),
            ));
        }
        let mutation =
            if payload.formatVersion == 1 && payload.key == PREFERENCES_SCHEMA_VERSION_KEY_NAME {
                PreferencesSyncedMutation::Transaction(Vec::new())
            } else {
                decodePreferencesSyncedMutation(&operation.operation, &payload)?
            };
        Ok(Self {
                id: operation.opId.clone(),
                revision: crate::Transaction::Revision::fromOperation(operation),
            storagePath: payload.storagePath,
            encrypted: payload.encrypted,
            schemaVersion: payload.schemaVersion,
            mutation,
        })
    }

    /// Recover routing from a known entry identity without modifying the immutable payload.
    pub fn operationPath(operation: &SyncOperation) -> Result<String, PreferencesDataStoreError> {
        if operation.domain != "preferences" {
            return Err(PreferencesDataStoreError::Message("Not a preference operation".into()));
        }
        let path = operation.payload["storagePath"].as_str().filter(|path| !path.is_empty()).map(str::to_owned).or_else(|| {
            let (path, key) = serde_json::from_str::<(String, String)>(&operation.entityId).ok()?;
            (operation.payload["key"].as_str() == Some(key.as_str())).then_some(path)
        }).or_else(|| {
            // Blob transport replaces large initialization payloads with a reference
            // that carries no path; the dataset identity is the operation's entity id.
            (operation.entityType == "initialization" && operation.operation == "initialize")
                .then_some(operation.entityId.clone())
        }).ok_or_else(|| PreferencesDataStoreError::Message("Preference dataset path is missing".into()))?;
        validatePluginPreferenceSyncPath(&path)?;
        Ok(path)
    }

    pub(crate) fn routeTo(&mut self, path: &str) { self.storagePath = path.into(); }

    /// Exposes an immutable identity decision to the schema-validated catalog materializer.
    pub(crate) fn identityAlias(&self) -> Option<(&str, &str)> {
        match &self.mutation {
            PreferencesSyncedMutation::AliasEntry { key, target } => Some((key, target)),
            _ => None,
        }
    }

    /// Returns the explicit preference schema carried by this operation.
    pub(crate) fn schemaVersion(&self) -> Option<u32> {
        self.schemaVersion
    }

    /// Rejects a different preference representation before any values or receipts are committed.
    pub(crate) fn requireSchemaVersion(&self, local: u32) -> Result<(), PreferencesDataStoreError> {
        let remote = self.schemaVersion();
        if let Some(actual) = remote.filter(|version| *version > local) {
            return Err(PreferencesDataStoreError::SchemaVersionTooNew { actual, expected: local });
        }
        Ok(())
    }

    /// Returns the root entity keys affected by one validated operation.
    pub(crate) fn keys(&self) -> Vec<&str> {
        self.mutation.keys()
    }

    /// Rewrites complete root entries through a validated caller-owned identity mapping.
    pub(crate) fn rewriteRootEntries<F>(
        &mut self,
        mut rewrite: F,
    ) -> Result<(), PreferencesDataStoreError>
    where
        F: FnMut(&mut String, Option<&mut Value>) -> Result<(), PreferencesDataStoreError>,
    {
        /// Visits atomic root mutations without inspecting business fields.
        fn visit<F>(
            mutation: &mut PreferencesSyncedMutation,
            rewrite: &mut F,
        ) -> Result<(), PreferencesDataStoreError>
        where
            F: FnMut(&mut String, Option<&mut Value>) -> Result<(), PreferencesDataStoreError>,
        {
            match mutation {
                PreferencesSyncedMutation::Transaction(entries) => {
                    for entry in entries {
                        visit(entry, rewrite)?;
                    }
                    Ok(())
                }
                PreferencesSyncedMutation::ReplaceRecords {prefix,records} => {
                    let mut rewritten = BTreeMap::new();
                    for (id,mut value) in std::mem::take(records) {
                        let mut key = format!("{prefix}{id}");
                        rewrite(&mut key,Some(&mut value))?;
                        let id = key.strip_prefix(prefix.as_str()).filter(|id|!id.is_empty())
                            .ok_or_else(||PreferencesDataStoreError::Message("Alias moved a record outside its namespace".into()))?;
                        rewritten.insert(id.to_owned(),value);
                    }
                    *records = rewritten;
                    Ok(())
                }
                PreferencesSyncedMutation::SetEntry { key, value } => rewrite(key, Some(value)),
                PreferencesSyncedMutation::DeleteEntry { key } => rewrite(key, None),
                _ => Ok(()),
            }
        }
        visit(&mut self.mutation, &mut rewrite)
    }

    /// Returns the virtual storage path owning this preferences mutation.
    #[allow(non_snake_case)]
    pub fn storagePath(&self) -> &str {
        &self.storagePath
    }

    /// Reports the validated storage encryption policy to the shared materializer.
    pub(crate) fn encrypted(&self) -> bool {
        self.encrypted
    }

    pub(crate) fn transaction(&self) -> Result<crate::Transaction::Transaction, PreferencesDataStoreError> {
        use crate::Transaction::{Edit, Target, Transaction};
        fn convert(mutation: &PreferencesSyncedMutation, edits: &mut Vec<Edit>) -> Result<(), PreferencesDataStoreError> {
            match mutation {
                PreferencesSyncedMutation::Transaction(mutations) => for mutation in mutations { convert(mutation, edits)?; },
                PreferencesSyncedMutation::ReplaceRecords {prefix,records} => edits.push(Edit::ReplaceRecords {prefix:prefix.clone(),records:records.clone()}),
                PreferencesSyncedMutation::AliasEntry { .. } => return Err(PreferencesDataStoreError::Message("Identity aliases require a declared catalog materializer".into())),
                PreferencesSyncedMutation::SetEntry { key, value } => edits.push(Edit::Set { key: key.clone(), path: vec![], value: value.clone() }),
                PreferencesSyncedMutation::DeleteEntry { key } => edits.push(Edit::Delete { key: key.clone(), path: vec![] }),
                PreferencesSyncedMutation::IncrementEntry { key, delta } => edits.push(Edit::Increment { key: key.clone(), path: vec![], delta: *delta }),
                PreferencesSyncedMutation::PatchObject { key, patch } => edits.push(Edit::Patch { key: key.clone(), set: patch.set.clone(), delete: patch.delete.iter().cloned().collect() }),
                PreferencesSyncedMutation::SetJson { key, path, value } => edits.push(Edit::Set { key: key.clone(), path: path.clone(), value: value.clone() }),
                PreferencesSyncedMutation::DeleteJson { key, path } => edits.push(Edit::Delete { key: key.clone(), path: path.clone() }),
            }
            Ok(())
        }
        let mut edits = Vec::new();
        convert(&self.mutation, &mut edits)?;
        Ok(Transaction { id: self.id.clone(), revision: self.revision.clone(), target: Target::Data(preferenceOwner(&self.storagePath, self.schemaVersion.unwrap_or(0))), edits })
    }
}

type PreferencesSyncJsonPathSegment = crate::Transaction::Path;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
enum PreferencesSyncJsonMutation { Set(Value), Delete }

type PreferencesChangeCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct PreferencesDataStoreChangeSignal {
    version: AtomicU64,
    nextId: AtomicUsize,
    subscribers: arc_swap::ArcSwap<HashMap<usize, PreferencesChangeCallback>>,
}

struct PreferencesDataStoreFlowSubscription {
    signal: Weak<PreferencesDataStoreChangeSignal>,
    id: usize,
}

/// Retain the registered owner as long as an in-flight write holds its file reservation.
pub(crate) struct FileOwner {
    _snapshot: Option<tokio::sync::OwnedRwLockReadGuard<()>>,
    _guard: tokio::sync::OwnedMutexGuard<()>,
    _state: Arc<PreferencesDataStoreSharedState>,
    notices: crate::SyncOperationStore::CommitNotices,
}

tokio::task_local! {
    static FILE_OWNER: Arc<FileOwner>;
}

/// Keep the current file reservation until its last submitted mutation has stopped.
pub(crate) fn currentFileOwner() -> Option<Arc<FileOwner>> {
    FILE_OWNER.try_with(Arc::clone).ok()
}

/// An interrupted publication may leave the on-disk intent ahead of the cached snapshot.
struct FileTransaction {
    invalidate: bool,
    _guard: Arc<FileOwner>,
}

impl Drop for FileTransaction {
    /// Invalidate before the next file owner can acquire the guard.
    fn drop(&mut self) {
        if self.invalidate { self._guard._state.preferences.store(None); }
    }
}

impl FileTransaction {
    /// Invalidates an interrupted transaction before relinquishing its file owner.
    async fn run<T>(mut self, work: impl std::future::Future<Output = T>) -> T {
        self.invalidate = true;
        let output = self._guard.notices.scope(FILE_OWNER.scope(self._guard.clone(), work)).await;
        self.invalidate = false;
        output
    }
}

#[derive(Default)]
struct PreferencesDataStoreSharedState {
    synchronized: bool,
    // One owner serializes migration, edits and the durable file-to-journal handoff.
    transaction: Arc<Mutex<()>>,
    preferences: ArcSwapOption<Preferences>,
}

#[derive(Clone)]
struct PreferencesDataStoreRegistryKey {
    pub(crate) storageHost: Arc<dyn RuntimeStorageHost>,
    pub(crate) storagePath: String,
}

impl PartialEq for PreferencesDataStoreRegistryKey {
    /// Compares registry keys by storage-host identity and virtual storage path.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storageHost, &other.storageHost) && self.storagePath == other.storagePath
    }
}

impl Eq for PreferencesDataStoreRegistryKey {}

impl Hash for PreferencesDataStoreRegistryKey {
    /// Hashes registry keys by storage-host identity and virtual storage path.
    fn hash<H: Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.storageHost) as *const () as usize).hash(state);
        self.storagePath.hash(state);
    }
}

impl Drop for PreferencesDataStoreFlowSubscription {
    fn drop(&mut self) {
        let Some(signal) = self.signal.upgrade() else {
            return;
        };
        signal.subscribers.rcu(|current| {
            let mut subscribers = (**current).clone();
            subscribers.remove(&self.id);
            subscribers
        });
    }
}

impl PreferencesDataStore {

    /// Creates a preferences store over the explicitly supplied runtime storage
    /// host at one physical runtime path.
    pub fn newWithStoragePath(
        storageHost: Arc<dyn RuntimeStorageHost>,
        path: PathBuf,
    ) -> Self {
        let storagePath = runtimeStoragePath(&path);
        Self::newSpaceWithResolvedPath(storageHost, path, storagePath, false)
    }


    #[allow(non_snake_case)]
    /// Creates a Space preferences store backed by an explicit storage host and path.
    pub fn newWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        storagePath: impl Into<String>,
    ) -> Self {
        let storagePath = storagePath.into();
        let path = PathBuf::from(&storagePath);
        Self::newSpaceWithResolvedPath(storageHost, path, storagePath, false)
    }

    #[allow(non_snake_case)]
    /// Creates an encrypted Space preferences store backed by an explicit storage host and path.
    pub fn newEncryptedWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        storagePath: impl Into<String>,
    ) -> Self {
        let storagePath = storagePath.into();
        let path = PathBuf::from(&storagePath);
        Self::newSpaceWithResolvedPath(storageHost, path, storagePath, true)
    }

    /// Builds one synchronized preferences store after resolving its virtual storage path.
    #[allow(non_snake_case)]
    fn newSpaceWithResolvedPath(
        storageHost: Arc<dyn RuntimeStorageHost>,
        path: PathBuf,
        storagePath: String,
        encrypted: bool,
    ) -> Self {
        let log = SyncOperationStore::new(storageHost.clone(), RUNTIME_SYNC_DIR_PATH);
        let mut store = Self::newResolved(storageHost, path, storagePath, true);
        store.encryption = encrypted.then(|| log.sharedState.preferenceEncryption.clone());
        store.syncDescriptor = Some(PreferencesSyncDescriptor::forStoragePath(&store.storagePath));
        store.syncOperationStore = Some(log);
        store
    }

    /// Builds one node-local store from an explicit virtual storage path.
    #[allow(non_snake_case)]
    fn newNodeLocalWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        storagePath: impl Into<String>,
        encrypted: bool,
    ) -> Self {
        let storagePath = storagePath.into();
        let path = PathBuf::from(&storagePath);
        let mut store = Self::newResolved(storageHost, path, storagePath, false);
        store.encryption = encrypted.then(|| Arc::new(ArcSwapOption::const_empty()));
        store
    }

    /// Resolve the file owner and its shared cache for this storage host.
    fn newResolved(storageHost: Arc<dyn RuntimeStorageHost>, path: PathBuf, storagePath: String, synchronized: bool) -> Self {
        Self {
            changeSignal: preferencesDataStoreChangeSignal(&storageHost, &storagePath),
            sharedState: preferencesDataStoreSharedState(&storageHost, &storagePath, synchronized),
            path, storagePath, storageHost,
            encryption: None, syncOperationStore: None, syncDescriptor: None, schema: None,
        }
    }

    #[allow(non_snake_case)]
    /// Attaches a current schema version and a dispatcher for each one-step migration.
    pub fn withSchema<F>(mut self, currentVersion: u32, migrate: F) -> Self
    where
        F: Fn(u32, &mut Preferences) -> Result<(), PreferencesDataStoreError>
            + Send
            + Sync
            + 'static,
    {
        self.schema = Some(PreferencesSchema {
            currentVersion,
            migrate: Arc::new(crate::Transaction::migration::Definition::from_preferences(migrate)),
        });
        self
    }

    /// Uses the transaction module's one migration interface for state and immutable operation views.
    pub fn withMigration<F>(mut self, currentVersion: u32, migrate: F) -> Self
    where F: Fn(u32, &mut crate::Transaction::migration::Context) -> Result<(), PreferencesDataStoreError> + Send + Sync + 'static {
        self.schema = Some(PreferencesSchema { currentVersion,
            migrate: Arc::new(crate::Transaction::migration::Definition::new(migrate)) });
        self
    }

    /// Returns the logical path associated with this preferences store.
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[allow(non_snake_case)]
    /// Returns the schema version after applying this store's declared migrations.
    pub async fn schemaVersion(&self) -> Result<u32, PreferencesDataStoreError> {
        Self::readSchemaVersion(&self.data().await?)
    }

    /// Resolves the owner's replay version without publishing a migrated or absent snapshot.
    pub(crate) async fn syncSchemaVersion(&self) -> Result<u32, PreferencesDataStoreError> {
        let preferences = match self.loadedPreferences() {
            Some(current) => current,
            None => self.readSnapshot().await?,
        };
        let storedVersion = Self::readSchemaVersion(&preferences)?;
        let Some(schema) = &self.schema else {
            return Ok(storedVersion);
        };
        if storedVersion > schema.currentVersion {
            return Err(PreferencesDataStoreError::SchemaVersionTooNew {
                actual: storedVersion,
                expected: schema.currentVersion,
            });
        }
        Ok(schema.currentVersion)
    }

    /// Caches business values and unfinished commit intent; replay metadata belongs to the journal.
    pub(crate) fn publishCommitted(&self, preferences: &Preferences) {
        self.sharedState.preferences.store(Some(Arc::new(Preferences {
            values: preferences.values.clone(),
            commit: preferences.commit.clone(),
            legacy: preferences.legacy.clone(),
            ..emptyPreferences()
        })));
    }

    /// Reads the persisted snapshot, completing any required schema migration on disk.
    pub async fn data(&self) -> Result<Preferences, PreferencesDataStoreError> {
        self.dataWithScope::<false>().await
    }

    /// Reads the atomically persisted file snapshot with any schema migration applied in memory.
    /// This can read an existing decryption key. Recovery and durable migration belong to `data`.
    pub fn committedData(&self) -> Result<Preferences, PreferencesDataStoreError> {
        let mut preferences = match self.retainedSnapshot() {
            Some(preferences) => preferences,
            None => self.readFromStorage()?,
        };
        if self.migratePreferencesToCurrentSchema(&mut preferences)? {
            preferences.pendingMutations.clear();
        }
        Ok(preferences)
    }

    /// Inspects a committed snapshot while holding the same transaction lock as writers.
    /// The callback must not acquire another transaction for this storage host and path.
    pub async fn inspectCommitted<T>(
        &self,
        inspect: impl AsyncFnOnce(&Preferences) -> Result<T, PreferencesDataStoreError>,
    ) -> Result<T, PreferencesDataStoreError> {
        let _transaction = self.lockSnapshot().await;
        let mut preferences = match self.retainedSnapshot() {
            Some(preferences) => preferences,
            None => self.readSnapshot().await?,
        };
        if self.migratePreferencesToCurrentSchema(&mut preferences)? {
            preferences.pendingMutations.clear();
        }
        inspect(&preferences).await
    }

    // Node-local owners have no preference journal. Specialize at the owner
    // boundary so constrained builds can discard unreachable replication.
    async fn dataWithScope<const NODE_LOCAL: bool>(&self) -> Result<Preferences, PreferencesDataStoreError> {
        if let Some(preferences) = self.retainedSnapshot() {
            if preferences.commit.is_none() && self.schemaIsCurrent(&preferences)? {
                return Ok(preferences);
            }
        }
        let store = self.clone();
        self.runTransaction("preferences.data", async move {
            let mut preferences = match store.loadedPreferences() {
                Some(preferences) => preferences,
                None => store.readSnapshot().await?,
            };
            let migrated = store.migrateSchemaUnlocked::<NODE_LOCAL>(&mut preferences).await?;
            preferences.pendingMutations.clear();
            preferences.view = None;
            if store.syncDescriptor.is_some() || store.storageHost.retainPreferencesCache() {
                store.publishCommitted(&preferences);
            }
            store.releaseNodeLocalCacheUnlocked();
            if migrated { store.queueChanged(); }
            Ok(preferences)
        }).await
    }

    /// Reads the cached snapshot for owners that retain decoded values between operations.
    fn retainedSnapshot(&self) -> Option<Preferences> {
        if self.syncDescriptor.is_some() || self.storageHost.retainPreferencesCache() {
            return self.loadedPreferences();
        }
        None
    }

    /// Called under the transaction lock, after reading or an unchanged edit.
    /// Immutable snapshots held by callers remain valid independently.
    fn releaseNodeLocalCacheUnlocked(&self) {
        if self.syncDescriptor.is_none() && !self.storageHost.retainPreferencesCache() {
            self.sharedState.preferences.store(None);
        }
    }

    /// Serializes a read-only inspection without changing the published cache.
    pub(crate) async fn lockSnapshot(&self) -> MutexGuard<'_, ()> {
        self.sharedState.transaction.lock().await
    }

    /// A returned error may follow a durable file intent. Only interrupted work loses its cache.
    pub(crate) async fn withTransaction<T>(&self, work: impl std::future::Future<Output = T>) -> T {
        self.beginTransaction().await.run(work).await
    }

    /// Reserves the next file turn before handing owned work to the Host.
    async fn beginTransaction(&self) -> FileTransaction {
        FileTransaction {
            _guard: Arc::new(FileOwner {
                _snapshot: match &self.syncOperationStore {
                    Some(log) => Some(log.sharedState.preferenceCommits.clone().read_owned().await),
                    None => None,
                },
                _guard: self.sharedState.transaction.clone().lock_owned().await,
                _state: self.sharedState.clone(),
                notices: crate::SyncOperationStore::CommitNotices::new(),
            }),
            invalidate: false,
        }
    }

    /// Runs an owned transaction and its commit notices on the Host.
    pub(crate) async fn runTransaction<T: Send + 'static>(
        &self,
        name: &'static str,
        work: impl std::future::Future<Output = Result<T, PreferencesDataStoreError>> + Send + 'static,
    ) -> Result<T, PreferencesDataStoreError> {
        let transaction = self.beginTransaction().await;
        storageFuture(self.storageHost.as_ref(), name, transaction.run(work)).await?
    }

    /// Finishes an owned write phase while retaining the borrowing edit's file owner.
    async fn finishOwned<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, PreferencesDataStoreError>> + Send + 'static,
    ) -> Result<T, PreferencesDataStoreError> {
        let owner = FILE_OWNER.with(Arc::clone);
        storageFuture(self.storageHost.as_ref(), "preferences.finish", async move {
            FILE_OWNER.scope(owner, work).await
        }).await?
    }

    /// Returns the current cached snapshot when this store has already loaded it.
    pub(crate) fn loadedPreferences(&self) -> Option<Preferences> {
        self.sharedState.preferences.load().as_deref().cloned()
    }

    /// Loads the storage snapshot while the caller owns the shared transaction lock.
    pub(crate) async fn loadUnlocked(&self) -> Result<(), PreferencesDataStoreError> {
        if self.sharedState.preferences.load().is_some() {
            return Ok(());
        }
        let preferences = self.readSnapshot().await?;
        self.sharedState.preferences.store(Some(Arc::new(preferences)));
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Returns whether the loaded snapshot already matches the schema declared by this store.
    pub(crate) fn schemaIsCurrent(
        &self,
        preferences: &Preferences,
    ) -> Result<bool, PreferencesDataStoreError> {
        let Some(schema) = &self.schema else {
            return Ok(true);
        };
        let version = Self::readSchemaVersion(preferences)?;
        if version > schema.currentVersion {
            return Err(PreferencesDataStoreError::SchemaVersionTooNew {
                actual: version,
                expected: schema.currentVersion,
            });
        }
        Ok(version == schema.currentVersion)
    }

    #[allow(non_snake_case)]
    /// Recovers and migrates a private snapshot while the caller owns the file transaction.
    async fn migrateSchemaUnlocked<const NODE_LOCAL: bool>(
        &self,
        preferences: &mut Preferences,
    ) -> Result<bool, PreferencesDataStoreError> {
        if !NODE_LOCAL && self.syncDescriptor.is_some() {
            Box::pin(crate::Transaction::preference::recover(self, preferences)).await?;
        }
        if !self.migratePreferencesToCurrentSchema(preferences)? {
            return Ok(false);
        }
        self.writeStoredPreferencesUnlocked(preferences).await?;
        Ok(true)
    }

    #[allow(non_snake_case)]
    /// Applies every required one-step migration to an in-memory preferences snapshot.
    pub(crate) fn migratePreferencesToCurrentSchema(
        &self,
        preferences: &mut Preferences,
    ) -> Result<bool, PreferencesDataStoreError> {
        let Some(schema) = &self.schema else {
            return Ok(false);
        };
        let mut version = Self::readSchemaVersion(preferences)?;
        if version > schema.currentVersion {
            return Err(PreferencesDataStoreError::SchemaVersionTooNew {
                actual: version,
                expected: schema.currentVersion,
            });
        }
        if version == schema.currentVersion {
            return Ok(false);
        }
        while version < schema.currentVersion {
            schema.migrate.state(version, preferences)?;
            version += 1;
        }
        preferences.set(&Self::schemaVersionKey(), schema.currentVersion);
        Ok(true)
    }

    #[allow(non_snake_case)]
    /// Reads the schema version stored in a preferences snapshot, treating legacy files as version zero.
    pub(crate) fn readSchemaVersion(preferences: &Preferences) -> Result<u32, PreferencesDataStoreError> {
        let Some(value) = preferences.get(&Self::schemaVersionKey()) else {
            return Ok(0);
        };
        let decoded = match value {
            Value::String(version) => version.parse::<u32>().ok(),
            Value::Number(version) => version
                .as_u64()
                .and_then(|version| u32::try_from(version).ok()),
            _ => None,
        };
        decoded.ok_or_else(|| PreferencesDataStoreError::InvalidSchemaVersion {
            value: value.to_string(),
        })
    }

    #[allow(non_snake_case)]
    /// Returns the reserved key used to persist a preferences schema version.
    pub(crate) fn schemaVersionKey() -> PreferencesKey {
        stringPreferencesKey(PREFERENCES_SCHEMA_VERSION_KEY_NAME)
    }

    /// Reads by the on-disk format, independently of the next-write policy.
    /// Reading never rewrites a file or creates a replacement decryption key.
    fn decodeStoredContent<'a>(
        &self,
        stored: &'a [u8],
    ) -> Result<std::borrow::Cow<'a, [u8]>, PreferencesDataStoreError> {
        if stored.iter().all(u8::is_ascii_whitespace) {
            return Ok(std::borrow::Cow::Borrowed(stored));
        }
        if storedPreferencesAreEncrypted(stored)? {
            let encryption = PreferencesEncryption::load_existing()?;
            return Ok(std::borrow::Cow::Owned(encryption.decrypt(&self.storagePath, stored)?));
        }
        Ok(std::borrow::Cow::Borrowed(stored))
    }

    /// Resolves encryption only for an explicitly encrypted write.
    async fn encryptionForWrite(&self) -> Result<Option<PreferencesEncryption>, PreferencesDataStoreError> {
        let Some(slot) = &self.encryption else { return Ok(None); };
        if let Some(encryption) = slot.load().as_deref() {
            return Ok(Some(encryption.clone()));
        }
        let encryption = Arc::new(PreferencesEncryption::load_or_create(self.storageHost.as_ref()).await?);
        let previous = slot.compare_and_swap(&None::<Arc<PreferencesEncryption>>, Some(encryption.clone()));
        let selected = match previous.as_deref() {
            Some(existing) => existing,
            None => encryption.as_ref(),
        };
        Ok(Some(selected.clone()))
    }

    /// Allows a no-op edit to finish a pending format conversion on its next write.
    async fn storedFormatMatchesWritePolicy(&self) -> Result<bool, PreferencesDataStoreError> {
        let store = self.clone();
        storageOperation(self.storageHost.as_ref(), "preferences.inspectFormat", move || {
            store.inspectStoredFormat()
        }).await?
    }

    /// Inspects the persisted envelope on the storage Host.
    fn inspectStoredFormat(&self) -> Result<bool, PreferencesDataStoreError> {
        if !self.storageHost.exists(&self.storagePath)? { return Ok(true); }
        let stored = self.storageHost.readBytes(&self.storagePath)?;
        if stored.iter().all(u8::is_ascii_whitespace) { return Ok(self.encryption.is_none()); }
        let encrypted = storedPreferencesAreEncrypted(&stored)?;
        Ok(encrypted == self.encryption.is_some())
    }

    /// Reads one atomic file snapshot, including absence after a concurrent deletion.
    fn readStoredSnapshot(&self) -> Result<Option<Vec<u8>>, PreferencesDataStoreError> {
        if !self.storageHost.exists(&self.storagePath)? {
            return Ok(None);
        }
        match self.storageHost.readBytes(&self.storagePath) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(_) if !self.storageHost.exists(&self.storagePath)? => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// Decode the exact durable version on the storage Host, publishing only in the caller.
    pub(crate) async fn readSnapshot(&self) -> Result<Preferences, PreferencesDataStoreError> {
        let store = self.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "preferences.read", move || {
            store.readFromStorage()
        }).await?
    }

    /// Keep the file owner through the atomic replace, including a cancelled caller's last write.
    pub(crate) async fn publishBytes(&self, bytes: Vec<u8>) -> Result<(), PreferencesDataStoreError> {
        let lease = FILE_OWNER.with(Arc::clone);
        let path = self.storagePath.clone();
        let host = self.storageHost.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "preferences.write", move || {
            let _lease = lease;
            host.writeBytesAtomically(&path, &bytes)
        }).await??;
        Ok(())
    }

    /// Loads a durable preferences snapshot without migrating it.
    pub(crate) fn readFromStorage(&self) -> Result<Preferences, PreferencesDataStoreError> {
        let Some(stored) = self.readStoredSnapshot()? else { return Ok(emptyPreferences()); };
        let bytes = self.decodeStoredContent(&stored)?;
        if bytes.iter().all(u8::is_ascii_whitespace) { return Ok(emptyPreferences()); }
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Reads and decrypts stored text without initializing a key.
    pub(crate) fn readPlaintextFile(&self) -> Result<String, PreferencesDataStoreError> {
        let stored = self.storageHost.readBytes(&self.storagePath)?;
        let bytes = self.decodeStoredContent(&stored)?.into_owned();
        String::from_utf8(bytes).map_err(|e| PreferencesDataStoreError::Message(e.to_string()))
    }

    /// Writes text atomically using this owner's encryption policy.
    pub(crate) async fn writePlaintextFile(&self, content: &str) -> Result<(), PreferencesDataStoreError> {
        let encryption = self.encryptionForWrite().await?;
        let path = self.storagePath.clone();
        let content = content.to_owned();
        let bytes = storageOperation(self.storageHost.as_ref(), "preferences.encodeText", move || {
            match encryption {
                Some(encryption) => encryption.encrypt(&path, content.as_bytes()),
                None => Ok(content.into_bytes()),
            }
        }).await??;
        self.publishBytes(bytes).await
    }

    /// Returns an observed flow of preference snapshots.
    pub fn dataFlow(&self) -> Flow<Preferences> {
        let store = self.clone();
        Flow::newObservedWithObservation(
            move || store.committedData(),
            preferencesDataStoreFlowObservation(Arc::clone(&self.changeSignal)),
        )
    }

    /// Edits preferences in memory and persists the updated snapshot.
    pub async fn edit<F>(&self, transform: F) -> Result<(), PreferencesDataStoreError>
    where
        F: FnOnce(&mut Preferences),
    {
        self.try_edit_result(|preferences| {
            transform(preferences);
            Ok(())
        }).await
    }

    /// Edits preferences and returns a value produced by the edit closure.
    pub async fn edit_result<F, T>(&self, transform: F) -> Result<T, PreferencesDataStoreError>
    where
        F: FnOnce(&mut Preferences) -> T,
    {
        self.try_edit_result(|preferences| Ok(transform(preferences))).await
    }

    /// Edits preferences with a caller-defined error type.
    pub async fn try_edit_result<F, T, E>(&self, transform: F) -> Result<T, E>
    where
        F: FnOnce(&mut Preferences) -> Result<T, E>,
        E: From<PreferencesDataStoreError>,
    {
        self.try_edit_result_internal::<false, _, _, _>(transform, true).await
    }

    /// Applies a local migration or repair without emitting synchronization operations.
    pub async fn migrate<F, T, E>(&self, transform: F) -> Result<T, E>
    where
        F: FnOnce(&mut Preferences) -> Result<T, E>,
        E: From<PreferencesDataStoreError>,
    {
        self.try_edit_result_internal::<false, _, _, _>(transform, false).await
    }

    /// Applies one preference mutation with explicit synchronization behavior.
    pub(crate) async fn try_edit_result_internal<const NODE_LOCAL: bool, F, T, E>(
        &self,
        transform: F,
        recordSyncOperations: bool,
    ) -> Result<T, E>
    where
        F: FnOnce(&mut Preferences) -> Result<T, E>,
        E: From<PreferencesDataStoreError>,
    {
        crate::SyncOperationStore::CommitNotices::new().scope(async {
            let (result, _) = self.withTransaction(
                self.editWithNotice::<NODE_LOCAL, _, _, _>(transform, recordSyncOperations, true),
            ).await?;
            Ok(result)
        }).await
    }

    /// Runs the callback once while the caller owns the current file version.
    async fn editOwned<const NODE_LOCAL: bool, F, T, E>(&self,
        transform: F, recordSyncOperations: bool) -> Result<(T, bool), E>
    where
        F: FnOnce(&mut Preferences) -> Result<T, E>,
        E: From<PreferencesDataStoreError>,
    {
        self.editWithNotice::<NODE_LOCAL, _, _, _>(transform, recordSyncOperations, false).await
    }

    /// Keeps the borrowing callback local and transfers the prepared edit to the Host.
    async fn editWithNotice<const NODE_LOCAL: bool, F, T, E>(
        &self, transform: F, recordSyncOperations: bool, notify: bool,
    ) -> Result<(T, bool), E>
    where
        F: FnOnce(&mut Preferences) -> Result<T, E>,
        E: From<PreferencesDataStoreError>,
    {
        self.loadUnlocked().await.map_err(E::from)?;
        if self.syncDescriptor.is_none() && !self.storageHost.retainPreferencesCache() {
            // The durable snapshot supplies rollback. Move the parsed state out
            // before editing so a new record does not copy every retained tree.
            let mut preferences = Arc::unwrap_or_clone(
                self.sharedState.preferences.swap(None).expect("loaded preference snapshot"),
            );
            preferences.pendingMutations.clear();
            let before = Arc::downgrade(&preferences.values);
            let migrated = self.migratePreferencesToCurrentSchema(&mut preferences).map_err(E::from)?;
            let result = transform(&mut preferences)?;
            let unchanged = before.upgrade().is_some_and(|old| Arc::ptr_eq(&old, &preferences.values));
            if !migrated && unchanged { return Ok((result, false)); }
            let store = self.clone();
            self.finishOwned(async move {
                store.writeStoredPreferencesUnlocked(&preferences).await?;
                if notify { store.queueChanged(); }
                Ok(())
            }).await.map_err(E::from)?;
            return Ok((result, true));
        }
        let mut currentPreferences = self
            .loadedPreferences()
            .expect("PreferencesDataStore must be loaded before editing");
        if !NODE_LOCAL && self.syncDescriptor.is_some() {
            let store = self.clone();
            currentPreferences = self.finishOwned(async move {
                Box::pin(crate::Transaction::preference::recover(&store, &mut currentPreferences)).await?;
                Ok(currentPreferences)
            }).await.map_err(E::from)?;
        }
        // Stage schema changes with the edit. A failed first write must not
        // leave a schema-only file where readers expect a complete record.
        let migrated = self.migratePreferencesToCurrentSchema(&mut currentPreferences).map_err(E::from)?;
        let mut preferences = currentPreferences.clone();
        preferences.pendingMutations.clear();
        let result = transform(&mut preferences)?;
        if !migrated && (Arc::ptr_eq(&preferences.values, &currentPreferences.values)
            || preferences == currentPreferences) && self.storedFormatMatchesWritePolicy().await.map_err(E::from)? {
            self.releaseNodeLocalCacheUnlocked();
            return Ok((result, false));
        }
        let store = self.clone();
        self.finishOwned(async move {
            if !NODE_LOCAL && recordSyncOperations {
                store.persistEditUnlocked(currentPreferences, &mut preferences).await?;
            } else {
                store.writeStoredPreferencesUnlocked(&preferences).await?;
            }
            store.publishCommitted(&preferences);
            store.releaseNodeLocalCacheUnlocked();
            if notify { store.queueChanged(); }
            Ok(())
        }).await.map_err(E::from)?;
        Ok((result, true))
    }

    /// Replaces the full preferences snapshot and notifies observers.
    pub async fn replace(&self, preferences: Preferences) -> Result<(), PreferencesDataStoreError> {
        self.replaceWithScope::<false>(preferences).await
    }

    /// Replaces a snapshot using the transaction policy for its owner.
    pub(crate) async fn replaceWithScope<const NODE_LOCAL: bool>(&self, mut preferences: Preferences) -> Result<(), PreferencesDataStoreError> {
        let store = self.clone();
        self.runTransaction("preferences.replace", async move {
            if store.syncDescriptor.is_none() && store.encryption.is_none() && !store.storageHost.retainPreferencesCache() {
                store.releaseNodeLocalCacheUnlocked();
                let bytes = if store.storageHost.exists(&store.storagePath)? {
                    store.storageHost.readBytes(&store.storagePath)?
                } else { Vec::new() };
                let plaintext = store.decodeStoredContent(&bytes)?;
                let entries: BTreeMap<String, &serde_json::value::RawValue> = if plaintext.iter().all(u8::is_ascii_whitespace) {
                    BTreeMap::new()
                } else { serde_json::from_slice(&plaintext)? };
                let mut probe = emptyPreferences();
                if let Some(version) = entries.get(PREFERENCES_SCHEMA_VERSION_KEY_NAME) {
                    probe.set(&Self::schemaVersionKey(), serde_json::from_str::<Value>(version.get())?);
                }
                if store.schemaIsCurrent(&probe)? {
                    if let Some(schema) = &store.schema {
                        preferences.set(&Self::schemaVersionKey(), schema.currentVersion);
                    }

                    drop(entries);
                    drop(plaintext);
                    let content = store.encodePlaintextPreferences(&preferences)?;
                    if content == bytes { return Ok(()); }
                    drop(bytes);
                    store.publishBytes(content).await?;
                    store.queueChanged();
                    return Ok(());
                }
            }
            store.loadUnlocked().await?;
            let mut currentPreferences = store
                .loadedPreferences()
                .expect("PreferencesDataStore must be loaded before replacement");
            if !NODE_LOCAL && store.syncDescriptor.is_some() {
                Box::pin(crate::Transaction::preference::recover(&store, &mut currentPreferences)).await?;
            }
            let migrated = store.migratePreferencesToCurrentSchema(&mut currentPreferences)?;
            if let Some(schema) = &store.schema {
                preferences.set(&Self::schemaVersionKey(), schema.currentVersion);
            }
            if !migrated && currentPreferences == preferences && store.storedFormatMatchesWritePolicy().await? {
                store.releaseNodeLocalCacheUnlocked();
                return Ok(());
            }
            store.persistEditWithScope::<NODE_LOCAL>(currentPreferences, &mut preferences).await?;
            store.publishCommitted(&preferences);
            store.releaseNodeLocalCacheUnlocked();
            store.queueChanged();
            Ok(())
        }).await
    }

    /// Replaces a complete record through the same atomic state-and-outbox commit as ordinary edits.
    #[allow(non_snake_case)]
    pub async fn replaceRecoverably(
        &self,
        preferences: Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        self.replace(preferences).await
    }

    /// Writes one preferences snapshot while the caller owns the shared transaction lock.
    pub(crate) async fn writeStoredPreferencesUnlocked(
        &self,
        preferences: &Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        let content = self.encodeStoredPreferences(preferences).await?;
        self.publishBytes(content).await?;
        Ok(())
    }

    /// Encodes a private intent using this owner's encryption policy before publishing it.
    pub(crate) async fn encodeStoredPreferences(&self, preferences: &Preferences) -> Result<Vec<u8>, PreferencesDataStoreError> {
        let store = self.clone();
        let snapshot = Preferences {
            values: preferences.values.clone(),
            commit: preferences.commit.clone(),
            ..emptyPreferences()
        };
        let content = crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "preferences.encode", move || {
            store.encodePlaintextPreferences(&snapshot)
        }).await??;
        let Some(encryption) = self.encryptionForWrite().await? else { return Ok(content); };
        let path = self.storagePath.clone();
        crate::RuntimeStorageHost::storageOperation(self.storageHost.as_ref(), "preferences.encrypt", move || {
            encryption.encrypt(&path, &content)
        }).await?
    }

    /// Serializes the snapshot without initializing encryption or publishing to storage.
    fn encodePlaintextPreferences(&self, preferences: &Preferences) -> Result<Vec<u8>, PreferencesDataStoreError> {
        if preferences.values.contains_key(PREFERENCES_REPLICATION_KEY) {
            return Err(PreferencesDataStoreError::Message(
                "Replication metadata is reserved for the dataset commit protocol".into(),
            ));
        }
        // Borrow the intent as well as business values; its originals may contain
        // large JSON trees and must not be materialized again just for encoding.
        #[derive(Serialize)]
        #[serde(untagged)]
        enum Entry<'a> { Value(&'a Value), Commit(&'a crate::Transaction::kernel::FileCommit) }
        let mut values = preferences.iterEntries().map(|(key, value)| (key, Entry::Value(value)))
            .collect::<BTreeMap<_, _>>();
        if let Some(commit) = preferences.commit.as_deref() {
            values.insert("__operit_transaction_commit", Entry::Commit(commit));
        }

        let bounded = self.syncDescriptor.is_none() && !self.storageHost.retainPreferencesCache();
        let mut content = PreferencesJsonBuffer { bytes: Vec::new(), measured: 0, countOnly: bounded, bounded, compact: false, inString: false, escaped: false };
        // PrettyFormatter with an empty indent still emits newlines and spaces.
        // Node-local constrained storage needs compact JSON; retained Core and
        // replicated datasets keep their existing human-readable encoding.
        let encode = |output: &mut PreferencesJsonBuffer| {
            if bounded { values.serialize(&mut serde_json::Serializer::new(output)) }
            else { values.serialize(&mut serde_json::Serializer::pretty(output)) }
        };
        if bounded {
            encode(&mut content)?;
            content.bytes.try_reserve_exact(content.measured)
                .map_err(|_| std::io::Error::from(std::io::ErrorKind::OutOfMemory))?;
            content.countOnly = false;
        }
        encode(&mut content)?;
        Ok(content.bytes)
    }

    /// Node-local edits on constrained Hosts may discard the old parsed cache
    /// while the transaction lock protects publication. Durable rollback bytes
    /// remain authoritative; after failure all handles reload them on demand.
    async fn persistEditUnlocked(
        &self,
        previous: Preferences,
        preferences: &mut Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        self.persistEditWithScope::<false>(previous, preferences).await
    }

    /// Persists an edit using the transaction policy for its owner.
    async fn persistEditWithScope<const NODE_LOCAL: bool>(
        &self, previous: Preferences, preferences: &mut Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        if self.syncDescriptor.is_none() && !self.storageHost.retainPreferencesCache() {
            preferences.commit = previous.commit.clone();
            self.sharedState.preferences.store(None);
            drop(previous);
            self.writeStoredPreferencesUnlocked(preferences).await
        } else if NODE_LOCAL {
            self.writeStoredPreferencesUnlocked(preferences).await
        } else {
            self.persistUnlocked(&previous, preferences).await
        }
    }

    /// Persists imported initial values and the new business edit at one publication point.
    async fn persistUnlocked(&self, previous: &Preferences, preferences: &mut Preferences) -> Result<(), PreferencesDataStoreError> {
        if self.syncDescriptor.is_some() {
            Box::pin(crate::Transaction::preference::commit_local(self, previous, preferences)).await
        } else {
            self.writeStoredPreferencesUnlocked(preferences).await
        }
    }

    /// Queues delivery after the file owner releases its guard.
    pub(crate) fn queueChanged(&self) {
        let store = self.clone();
        crate::SyncOperationStore::afterCommit(move || store.notifyChanged());
    }

    /// Notifies preference and sync observers of a committed change.
    #[allow(non_snake_case)]
    pub(crate) fn notifyChanged(&self) {
        self.changeSignal.version.fetch_add(1, Ordering::AcqRel);
        notifyPreferencesDataStoreSubscribers(&self.changeSignal);
        // Wake host SDK observers after publishing the new cache, including native edits and replay.
        crate::SyncOperationStore::publishSyncMutation();
    }
}

/// Identifies the envelope without allocating an entire parsed plaintext dataset.
fn storedPreferencesAreEncrypted(content: &[u8]) -> Result<bool, PreferencesDataStoreError> {
    #[derive(Deserialize)]
    struct Format {
        #[serde(default)]
        format: Value,
    }
    let marker: Format = serde_json::from_slice(content)?;
    Ok(marker.format.as_str() == Some("operit.preferences.encrypted"))
}

/// Decodes one validated wire payload into its exact in-memory mutation.
#[allow(non_snake_case)]
fn decodePreferencesSyncedMutation(
    operation: &str,
    payload: &PreferencesSyncEntryPayload,
) -> Result<PreferencesSyncedMutation, PreferencesDataStoreError> {
    if !payload.jsonPath.is_empty() {
        if !payload.value.is_null() {
            return Err(PreferencesDataStoreError::Message(
                "structured preference operation must not include an entry value".to_string(),
            ));
        }
        let jsonMutation = payload.jsonMutation.clone().ok_or_else(|| {
            PreferencesDataStoreError::Message(
                "structured preference operation is missing its JSON mutation".to_string(),
            )
        })?;
        return match (operation, jsonMutation) {
            ("set", PreferencesSyncJsonMutation::Set(value)) => {
                Ok(PreferencesSyncedMutation::SetJson {
                    key: payload.key.clone(),
                    path: payload.jsonPath.clone(),
                    value,
                })
            }
            ("delete", PreferencesSyncJsonMutation::Delete) => {
                Ok(PreferencesSyncedMutation::DeleteJson {
                    key: payload.key.clone(),
                    path: payload.jsonPath.clone(),
                })
            }
            (operation, mutation) => Err(PreferencesDataStoreError::Message(format!(
                "preference sync operation does not match its structured mutation: {operation}/{mutation:?}"
            ))),
        };
    }
    if payload.jsonMutation.is_some() {
        return Err(PreferencesDataStoreError::Message(
            "preference entry operation must not include a structured JSON mutation".to_string(),
        ));
    }
    match operation {
        "alias" if payload.formatVersion == 2 => {
            let target = payload
                .value
                .as_str()
                .filter(|target| !target.is_empty() && *target != payload.key)
                .ok_or_else(|| {
                    PreferencesDataStoreError::Message("Invalid preference identity alias".into())
                })?;
            Ok(PreferencesSyncedMutation::AliasEntry {
                key: payload.key.clone(),
                target: target.into(),
            })
        }
        "increment" if payload.formatVersion == 2 => {
            let delta = payload.value.as_i64().ok_or_else(|| {
                PreferencesDataStoreError::Message("Invalid integer increment".into())
            })?;
            Ok(PreferencesSyncedMutation::IncrementEntry {
                key: payload.key.clone(),
                delta,
            })
        }
        "patch_object" if payload.formatVersion == 2 => {
            let patch: PreferencesObjectPatch = serde_json::from_value(payload.value.clone())?;
            let mut keys = BTreeSet::new();
            if patch
                .delete
                .iter()
                .any(|key| patch.set.contains_key(key) || !keys.insert(key))
            {
                return Err(PreferencesDataStoreError::Message(
                    "Conflicting object patch fields".into(),
                ));
            }
            Ok(PreferencesSyncedMutation::PatchObject {
                key: payload.key.clone(),
                patch,
            })
        }
        "set" => Ok(PreferencesSyncedMutation::SetEntry {
            key: payload.key.clone(),
            value: payload.value.clone(),
        }),
        "delete" => {
            if !payload.value.is_null() {
                return Err(PreferencesDataStoreError::Message(
                    "preference delete operation must not include a value".to_string(),
                ));
            }
            Ok(PreferencesSyncedMutation::DeleteEntry {
                key: payload.key.clone(),
            })
        }
        other => Err(PreferencesDataStoreError::Message(format!(
            "unsupported preference sync operation: {other}"
        ))),
    }
}

/// Enforces plugin data ownership without changing the separate native preference namespace contract.
fn validatePluginPreferenceSyncPath(path: &str) -> Result<(), PreferencesDataStoreError> {
    use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership};
    if path.starts_with("runtime/plugin_data/") {
        let canonical = operit_util::PluginStoragePaths::resolveStoragePath(path)
            .map_err(PreferencesDataStoreError::Message)?;
        if canonical != path || !path.ends_with(".preferences.json") {
            return Err(PreferencesDataStoreError::Message("Invalid synchronized plugin preference path".into()));
        }
        match runtimeStorageOwnership(path).map_err(PreferencesDataStoreError::Message)? {
            RuntimeStorageOwnership::Space => {},
            RuntimeStorageOwnership::CoreNode | RuntimeStorageOwnership::Ephemeral => return Err(PreferencesDataStoreError::Message("Synchronized preferences require Space-owned storage".into())),
        }
    }
    Ok(())
}

/// Encodes a preference entry identity without delimiter or path parsing.
#[allow(non_snake_case)]
fn preferenceEntryEntityId(
    storagePath: &str,
    key: &str,
) -> Result<String, PreferencesDataStoreError> {
    serde_json::to_string(&(storagePath, key)).map_err(PreferencesDataStoreError::from)
}

/// Encodes either one complete preference entry or one structured JSON location.
#[allow(non_snake_case)]
fn preferenceMutationEntityId(
    storagePath: &str,
    key: &str,
    jsonPath: &[PreferencesSyncJsonPathSegment],
) -> Result<String, PreferencesDataStoreError> {
    if jsonPath.is_empty() {
        return preferenceEntryEntityId(storagePath, key);
    }
    serde_json::to_string(&(storagePath, key, jsonPath)).map_err(PreferencesDataStoreError::from)
}

#[allow(non_snake_case)]
/// Builds the process-local registry key for one storage host and preference path.
fn preferencesDataStoreRegistryKey(
    storageHost: &Arc<dyn RuntimeStorageHost>,
    storagePath: &str,
) -> PreferencesDataStoreRegistryKey {
    PreferencesDataStoreRegistryKey {
        storageHost: Arc::clone(storageHost),
        storagePath: storagePath.to_string(),
    }
}

#[derive(Clone)]
enum PreferencesCacheEntry {
    Retained(Arc<PreferencesDataStoreSharedState>),
    Live(Weak<PreferencesDataStoreSharedState>),
}
impl PreferencesCacheEntry {
    fn upgrade(&self) -> Option<Arc<PreferencesDataStoreSharedState>> {
        match self {
            Self::Retained(state) => Some(state.clone()),
            Self::Live(state) => state.upgrade(),
        }
    }
    fn isLive(&self) -> bool {
        match self {
            Self::Retained(_) => true,
            Self::Live(state) => state.strong_count() > 0,
        }
    }
}

static SHARED_STATES: ArcSwapOption<HashMap<PreferencesDataStoreRegistryKey, PreferencesCacheEntry>> = ArcSwapOption::const_empty();

/// Drop synchronized snapshots under the destination's exclusive installation lock.
pub(crate) fn invalidateRestoredPreferences(host: &Arc<dyn RuntimeStorageHost>) {
    let states = SHARED_STATES.load();
    let Some(states) = states.as_deref() else { return; };
    for (key, entry) in states {
        if !Arc::ptr_eq(host, &key.storageHost) { continue; }
        if let Some(state) = entry.upgrade().filter(|state| state.synchronized) { state.preferences.store(None); }
    }
}

#[allow(non_snake_case)]
/// Returns the preference cache shared by stores using the same storage host and path.
fn preferencesDataStoreSharedState(
    storageHost: &Arc<dyn RuntimeStorageHost>, storagePath: &str, synchronized: bool,
) -> Arc<PreferencesDataStoreSharedState> {
    let key = preferencesDataStoreRegistryKey(storageHost, storagePath);
    let entryFor = |current: &HashMap<_, PreferencesCacheEntry>| {
        current.get(&key).and_then(PreferencesCacheEntry::upgrade)
    };
    if let Some(existing) = SHARED_STATES.load().as_deref().and_then(entryFor) {
        return existing;
    }
    let state = Arc::new(PreferencesDataStoreSharedState { synchronized, ..Default::default() });
    let entry = if storageHost.retainPreferencesCache() {
        PreferencesCacheEntry::Retained(state.clone())
    } else {
        PreferencesCacheEntry::Live(Arc::downgrade(&state))
    };
    let mut selected = state.clone();
    SHARED_STATES.rcu(|current| {
        if let Some(existing) = current.as_deref().and_then(entryFor) {
            selected = existing;
            return current.clone();
        }
        let mut states = current.as_deref().cloned().unwrap_or_default();
        states.retain(|_, entry| entry.isLive());
        states.insert(key.clone(), entry.clone());
        selected = state.clone();
        Some(Arc::new(states))
    });
    selected
}

#[allow(non_snake_case)]
/// Returns the change signal shared by stores using the same storage host and path.
fn preferencesDataStoreChangeSignal(
    storageHost: &Arc<dyn RuntimeStorageHost>,
    storagePath: &str,
) -> Arc<PreferencesDataStoreChangeSignal> {
    static CHANGE_SIGNALS: ArcSwapOption<HashMap<PreferencesDataStoreRegistryKey, Weak<PreferencesDataStoreChangeSignal>>> =
        ArcSwapOption::const_empty();
    let key = preferencesDataStoreRegistryKey(storageHost, storagePath);
    let signalFor = |current: &HashMap<_, Weak<PreferencesDataStoreChangeSignal>>| {
        current.get(&key).and_then(Weak::upgrade)
    };
    if let Some(signal) = CHANGE_SIGNALS.load().as_deref().and_then(signalFor) {
        return signal;
    }
    let signal = Arc::new(PreferencesDataStoreChangeSignal::default());
    let mut selected = signal.clone();
    CHANGE_SIGNALS.rcu(|current| {
        if let Some(existing) = current.as_deref().and_then(signalFor) {
            selected = existing;
            return current.clone();
        }
        let mut signals = current.as_deref().cloned().unwrap_or_default();
        signals.retain(|_, signal| signal.strong_count() > 0);
        signals.insert(key.clone(), Arc::downgrade(&signal));
        selected = signal.clone();
        Some(Arc::new(signals))
    });
    selected
}

#[allow(non_snake_case)]
fn preferencesDataStoreFlowObservation(
    signal: Arc<PreferencesDataStoreChangeSignal>,
) -> FlowObservation {
    FlowObservation {
        subscribe: Arc::new(move |callback| {
            let id = signal.nextId.fetch_add(1, Ordering::Relaxed);
            signal.subscribers.rcu(|current| {
                let mut subscribers = (**current).clone();
                subscribers.insert(id, callback.clone());
                subscribers
            });
            FlowObservationSubscription {
                _guard: Box::new(PreferencesDataStoreFlowSubscription {
                    signal: Arc::downgrade(&signal),
                    id,
                }),
            }
        }),
    }
}

#[allow(non_snake_case)]
/// Schedules every active preference observer after a successful persistence change.
#[allow(non_snake_case)]
fn notifyPreferencesDataStoreSubscribers(signal: &PreferencesDataStoreChangeSignal) {
    let callbacks = signal.subscribers.load_full();
    if callbacks.is_empty() {
        return;
    }
    crate::SyncOperationStore::afterCommit(move || {
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeTask(
                "operit-preferences-observers",
                Box::new(move || {
                    for callback in callbacks.values() {
                        callback();
                    }
                }),
            )
            .expect("preferences observer task must be scheduled");
    });
}

/// Installs the synchronous observation host used by repository preference tests.
#[cfg(test)]
pub(crate) fn installPreferenceObserverTestHost() {
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        PreferencesDataStoreTests::ImmediatePreferenceObserverScheduler,
    ));
}

#[cfg(test)]
#[path = "tests/PreferencesDataStoreTests.rs"]
mod PreferencesDataStoreTests;

#[path = "transaction/PreferenceCodec.rs"]
mod preference_codec;
pub(crate) use preference_codec::local_mutation;

impl PreferencesDataStore {
    /// Prepares this preference owner for synchronization.
    pub async fn prepareSync(&self) -> Result<(), PreferencesDataStoreError> { Box::pin(crate::Transaction::preference::prepare(self)).await }
    /// Reports whether this preference owner has completed sync preparation.
    pub async fn isSyncPrepared(&self) -> Result<bool, PreferencesDataStoreError> { crate::Transaction::preference::is_prepared(self).await }
    /// Reads the snapshot and durable replay coverage for this owner.
    pub async fn syncSnapshot(&self) -> Result<crate::Transaction::Snapshot, PreferencesDataStoreError> { Box::pin(crate::Transaction::preference::snapshot(self)).await }
    /// Repairs this owner from a matching synchronization snapshot.
    pub async fn repairSyncedSnapshot(&self, expected: &str, source: &crate::Transaction::Snapshot) -> Result<bool, PreferencesDataStoreError> { Box::pin(crate::Transaction::preference::repair(self, expected, source)).await }
}

impl Preferences {
    pub(crate) fn mergeAliases(&self) -> &BTreeMap<String, String> {
        static EMPTY: BTreeMap<String, String> = BTreeMap::new();
        self.view.as_ref().map(|view| &view.aliases).unwrap_or(&EMPTY)
    }
    pub(crate) fn setMergeAliases(&mut self, aliases: BTreeMap<String, String>) {
        self.view.as_mut().expect("owner materialization view").aliases = aliases;
    }
}

impl PreferencesSyncedEntry {
    pub(crate) fn fromTransaction(transaction: crate::Transaction::Transaction, encrypted: bool) -> Result<Self, PreferencesDataStoreError> {
        use crate::Transaction::{Edit, Target};
        let Target::Data(owner) = transaction.target else { return Err(PreferencesDataStoreError::Message("Expected a data transaction".into())); };
        let mut mutations = Vec::new();
        for edit in transaction.edits {
            mutations.push(match edit {
                Edit::Set { key, path, value } if path.is_empty() => PreferencesSyncedMutation::SetEntry { key, value },
                Edit::Set { key, path, value } => PreferencesSyncedMutation::SetJson { key, path, value },
                Edit::Delete { key, path } if path.is_empty() => PreferencesSyncedMutation::DeleteEntry { key },
                Edit::Delete { key, path } => PreferencesSyncedMutation::DeleteJson { key, path },
                Edit::Increment { key, path, delta } if path.is_empty() => PreferencesSyncedMutation::IncrementEntry { key, delta },
                Edit::Increment { .. } => return Err(PreferencesDataStoreError::Message("Nested preference increment requires an explicit migration codec".into())),
                Edit::ReplaceRecords {prefix,records} => PreferencesSyncedMutation::ReplaceRecords {prefix,records},
                Edit::Patch { key, set, delete } => PreferencesSyncedMutation::PatchObject { key, patch: PreferencesObjectPatch { set, delete: delete.into_iter().collect() } },
            });
        }
        Ok(Self { storagePath: owner.path, encrypted, schemaVersion: Some(owner.format), mutation: PreferencesSyncedMutation::Transaction(mutations), id: transaction.id, revision: transaction.revision })
    }

    /// Replays validated entries against an owner materialization snapshot.
    pub(crate) async fn replay(entries: &[Self], preferences: &mut Preferences, compact: bool,
        store: &PreferencesDataStore, replaced: Option<&mut BTreeSet<String>>) -> Result<BTreeSet<String>, PreferencesDataStoreError> {
        let transactions = entries.iter().map(Self::transaction).collect::<Result<Vec<_>, _>>()?;
        // Declarations carry an immutable, append-only contract even when their effective value was normalized.
        let retired = if compact {
            crate::Transaction::compaction::superseded(transactions.iter().filter(|transaction|
                !transaction.id.starts_with("~import:") && transaction.edits.iter().all(|edit|
                    !crate::PluginPreferenceSchema::reserved(edit.key()) && edit.key() != crate::PreferenceMerge::PLUGIN_MERGE_DECLARATION_KEY)))
                .map_err(PreferencesDataStoreError::Message)?
        } else { BTreeSet::new() };
        let mut data = preferences.view.take().ok_or_else(|| PreferencesDataStoreError::Message("Owner replay context is missing".into()))?;
        data.values = preferences.iterEntries()
            .filter(|(key, _)| *key != "__operit_preferences_schema_version")
            .map(|(key, value)| (key.to_owned(), value.clone())).collect();
        if let Some(scopes) = replaced {
            *scopes = crate::Transaction::preference::load_assigned(store, &mut data, &transactions).await?;
        }
        // Coverage permits payload reclamation only after the complete history
        // has been validated. Do not hide an invalid increment/path merely
        // because a later assignment would overwrite its final value.
        let mut data = data.into_applied_batch(&transactions).map_err(PreferencesDataStoreError::Message)?;
        preferences.values = Arc::new(std::mem::take(&mut data.values).into_iter().collect());
        preferences.set(&PreferencesDataStore::schemaVersionKey(), data.owner.format);
        preferences.view = Some(data);
        Ok(retired)
    }
}

impl PreferencesDataStore {
    /// Publishes unfinished commits and legacy baselines without loading committed replay history.
    pub(crate) async fn publishOutbox(&self, journal: &SyncOperationStore) -> Result<(), PreferencesDataStoreError> {
        let store = self.clone();
        let journal = journal.clone();
        self.runTransaction("preferences.outbox", async move {
            store.loadUnlocked().await?;
            let mut values = store.loadedPreferences().expect("loaded file");
            let path = store.storagePath.clone();
            if values.commit.is_some() || journal.readJournalTask(move |journal| journal.has_legacy_preference_owner(&path)).await? {
                Box::pin(crate::Transaction::preference::recover(&store, &mut values)).await?;
            }
            Ok(())
        }).await
    }
    /// Converts incoming entries to the local schema for replay.
    pub(crate) async fn migrateSyncedEntries(&self, version: u32, baseline: &Preferences, entries: &mut Vec<PreferencesSyncedEntry>) -> Result<(), PreferencesDataStoreError> {
        crate::Transaction::preference::migrate_entries(self,version,baseline,entries).await
    }
}

#[cfg(test)]
mod projection_tests {
    use super::StateFlow;
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    /// Releasing a flow's final owner also releases its event subscription exactly once.
    #[test]
    fn observation_guard_follows_last_flow_owner() {
        struct Guard(Arc<AtomicUsize>);
        impl Drop for Guard {
            /// Records cancellation without accessing the disposed flow.
            fn drop(&mut self) { self.0.fetch_add(1, Ordering::SeqCst); }
        }
        let cancelled = Arc::new(AtomicUsize::new(0));
        let flow = StateFlow::new(0).withObservationGuard(Guard(cancelled.clone()));
        let other = flow.clone();
        drop(flow);
        assert_eq!(cancelled.load(Ordering::SeqCst), 0);
        drop(other);
        assert_eq!(cancelled.load(Ordering::SeqCst), 1);
    }

    /// A cached projection belongs to one state owner and is invalidated by both writer APIs.
    #[test]
    fn projections_follow_the_state_owner_and_revision() {
        let first = StateFlow::new(vec![1; 10_000]);
        let second = StateFlow::new(vec![2; 10_000]);
        let builds = Arc::new(AtomicUsize::new(0));
        let read = |state: &StateFlow<Vec<i32>>| {
            let builds = builds.clone();
            state.cachedProjection("test.snapshot", move |value| {
                builds.fetch_add(1, Ordering::SeqCst);
                Arc::new(value.clone())
            })
        };
        let initial = read(&first);
        assert!(Arc::ptr_eq(&initial, &read(&first)));
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        assert_eq!(read(&second)[0], 2);
        first.set_value(vec![3; 10_000]);
        assert_eq!(builds.load(Ordering::SeqCst), 3);
        assert_eq!(read(&first)[0], 3);
        assert_eq!(initial[0], 1);
        assert!(first.compare_and_set(vec![3; 10_000], vec![4; 10_000]));
        assert_eq!(read(&first)[0], 4);
        assert_eq!(builds.load(Ordering::SeqCst), 4);
    }
}
