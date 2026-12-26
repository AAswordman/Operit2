use arc_swap::ArcSwapOption;
use std::collections::HashMap;
use std::sync::Arc;

/// Publishes immutable plugin state without blocking readers or writers.
pub struct PluginSnapshot<T>(ArcSwapOption<T>);

impl<T> PluginSnapshot<T> {
    /// Creates a snapshot whose initial value is the type's default.
    pub const fn empty() -> Self {
        Self(ArcSwapOption::const_empty())
    }

    /// Creates a snapshot with the supplied initial value.
    pub fn new(value: T) -> Self {
        Self(ArcSwapOption::from_pointee(value))
    }

    /// Publishes a complete replacement.
    pub fn replace(&self, value: T) {
        self.0.store(Some(Arc::new(value)));
    }
}

impl<T: Default> Default for PluginSnapshot<T> {
    /// Creates an initially default snapshot.
    fn default() -> Self {
        Self::empty()
    }
}

impl<T: Default> PluginSnapshot<T> {
    /// Reads a stable snapshot of the current value.
    pub fn load(&self) -> Arc<T> {
        self.0.load_full().unwrap_or_default()
    }
}

impl<T: Clone + Default> PluginSnapshot<T> {
    /// Commits a read-modify-write and returns the result from the committed attempt.
    /// The edit may run more than once and must only change its candidate snapshot.
    pub fn update<R>(&self, mut edit: impl FnMut(&mut T) -> R) -> R {
        let mut result = None;
        self.0.rcu(|current| {
            let mut next = current.as_deref().cloned().unwrap_or_default();
            result = Some(edit(&mut next));
            Some(Arc::new(next))
        });
        result.expect("snapshot update always evaluates its edit")
    }
}

impl<K: Clone + Eq + std::hash::Hash, V: Clone> PluginSnapshot<HashMap<K, V>> {
    /// Publishes a value under its runtime key.
    pub fn insert(&self, key: K, value: V) {
        self.update(|entries| { entries.insert(key.clone(), value.clone()); });
    }

    /// Returns the existing entry or publishes a candidate constructed without side effects.
    pub fn get_or_insert_with(&self, key: K, create: impl FnOnce() -> V) -> V {
        if let Some(value) = self.0.load().as_ref().and_then(|entries| entries.get(&key)) {
            return value.clone();
        }
        let candidate = create();
        self.update(|entries| entries.entry(key.clone()).or_insert_with(|| candidate.clone()).clone())
    }
}
