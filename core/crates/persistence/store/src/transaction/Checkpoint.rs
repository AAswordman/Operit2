//! Join complete checkpoints through the same scope application used by ordinary transactions.
use super::*;

impl Data {
    /// Combines relocated checkpoints without allocating business identities or trusting file time.
    pub fn merge<'a, F>(
        &'a mut self,
        other: &'a Self,
        yield_turn: impl Fn() -> F + Send + 'a,
    ) -> impl std::future::Future<Output = Result<()>> + Send + 'a
    where
        F: std::future::Future<Output = Result<()>> + Send + 'static,
    {
        async move {
            const BATCH: usize = 512;
            if self.owner != other.owner {
                return Err("Checkpoint owners or migrations differ".into());
            }
            let mut merged = Data::empty(self.owner.clone());
            let mut effects = BTreeMap::<Revision, Vec<Edit>>::new();
            let mut contributions = BTreeMap::<&str, BTreeMap<&Revision, Vec<i64>>>::new();
            for source in [self as &Data, other] {
                let mut base = source.values.clone();
                // The snapshot total already includes these increments. Recover the
                // assignment payload before replaying each retained contribution once.
                for (i, (encoded, additions)) in source.additions.iter().enumerate() {
                    if i > 0 && i % BATCH == 0 {
                        yield_turn().await?;
                    }
                    let (key, path): (String, Vec<Path>) =
                        serde_json::from_str(encoded).map_err(|e| e.to_string())?;
                    if !additions.is_empty() {
                        let total = nested_value(base.get(&key), &path).and_then(Value::as_i64);
                        let mut previous = total.ok_or("Invalid checkpoint increment")?;
                        for (i, addition) in additions.iter().rev().enumerate() {
                            if i > 0 && i % BATCH == 0 {
                                yield_turn().await?;
                            }
                            previous = previous
                                .checked_sub(addition.delta)
                                .ok_or("Invalid checkpoint increment")?;
                        }
                        Edit::Set {
                            key,
                            path,
                            value: previous.into(),
                        }
                        .apply(&mut base)?;
                    }
                    let mut by_revision = BTreeMap::<&Revision, Vec<i64>>::new();
                    for (i, addition) in additions.iter().enumerate() {
                        if i > 0 && i % BATCH == 0 {
                            yield_turn().await?;
                        }
                        by_revision
                            .entry(&addition.revision)
                            .or_default()
                            .push(addition.delta);
                    }
                    let shared = contributions.entry(encoded).or_default();
                    for (i, (revision, deltas)) in by_revision.into_iter().enumerate() {
                        if i > 0 && i % BATCH == 0 {
                            yield_turn().await?;
                        }
                        if shared
                            .get(revision)
                            .is_some_and(|previous| previous != &deltas)
                        {
                            return Err("Conflicting checkpoint increment identity".into());
                        }
                        shared.insert(revision, deltas);
                    }
                }
                let mut roots = BTreeSet::new();
                let mut namespaces = Vec::new();
                for (i, (encoded, revision)) in source.versions.iter().enumerate() {
                    if i > 0 && i % BATCH == 0 {
                        yield_turn().await?;
                    }
                    let (key, path): (String, Vec<Path>) =
                        serde_json::from_str(encoded).map_err(|e| e.to_string())?;
                    if path.is_empty() {
                        roots.insert(key.clone());
                    }
                    let edit = if path == [Path::Records] {
                        namespaces.push(key.clone());
                        Edit::ReplaceRecords {
                            prefix: key.clone(),
                            records: base
                                .iter()
                                .filter_map(|(root, value)| {
                                    root.strip_prefix(&key).map(|id| (id.into(), value.clone()))
                                })
                                .collect(),
                        }
                    } else {
                        match nested_value(base.get(&key), &path) {
                            Some(value) => Edit::Set {
                                key,
                                path,
                                value: value.clone(),
                            },
                            None => Edit::Delete { key, path },
                        }
                    };
                    effects.entry(revision.clone()).or_default().push(edit);
                }
                for (i, (key, value)) in base.iter().enumerate() {
                    if i > 0 && i % BATCH == 0 {
                        yield_turn().await?;
                    }
                    let versioned = roots.contains(key)
                        || namespaces.iter().any(|prefix| key.starts_with(prefix));
                    if !versioned
                        && merged
                            .values
                            .insert(key.clone(), value.clone())
                            .is_some_and(|previous| previous != *value)
                    {
                        return Err("Conflicting unversioned checkpoint values".into());
                    }
                }
                for (i, (alias, canonical)) in source.aliases.iter().enumerate() {
                    if i > 0 && i % BATCH == 0 {
                        yield_turn().await?;
                    }
                    if merged
                        .aliases
                        .insert(alias.clone(), canonical.clone())
                        .is_some_and(|previous| previous != *canonical)
                    {
                        return Err("Conflicting checkpoint identity aliases".into());
                    }
                }
            }
            // Assignments at an ancestor precede its child scopes. Identical shared
            // effects are idempotent; shared additive effects are explicitly deduplicated.
            for (i, edits) in effects.values_mut().enumerate() {
                if i > 0 && i % BATCH == 0 {
                    yield_turn().await?;
                }
                edits.sort_by_cached_key(|edit| {
                    let depth = match edit {
                        Edit::ReplaceRecords { .. } => 0,
                        Edit::Set { path, .. } | Edit::Delete { path, .. } => path.len() + 1,
                        _ => unreachable!(),
                    };
                    (
                        depth,
                        serde_json::to_string(edit).expect("serializable checkpoint effect"),
                    )
                });
            }
            for (i, (encoded, revisions)) in contributions.into_iter().enumerate() {
                if i > 0 && i % BATCH == 0 {
                    yield_turn().await?;
                }
                let (key, path): (String, Vec<Path>) =
                    serde_json::from_str(encoded).map_err(|e| e.to_string())?;
                for (i, (revision, deltas)) in revisions.into_iter().enumerate() {
                    if i > 0 && i % BATCH == 0 {
                        yield_turn().await?;
                    }
                    effects
                        .entry(revision.clone())
                        .or_default()
                        .extend(deltas.into_iter().map(|delta| Edit::Increment {
                            key: key.clone(),
                            path: path.clone(),
                            delta,
                        }));
                }
            }
            // Each revision already has exactly one effect list. Feed the same author queues
            // as ordinary delivery without sorting or cloning another complete history.
            let mut origins = OriginQueues::new();
            for (i, (revision, edits)) in effects.into_iter().enumerate() {
                if i > 0 && i % BATCH == 0 {
                    yield_turn().await?;
                }
                enqueue(
                    &mut origins,
                    revision.clone(),
                    Transaction {
                        id: format!("{}:{}", revision.originDeviceId, revision.sequence),
                        revision,
                        target: Target::Data(merged.owner.clone()),
                        edits,
                    },
                )?;
            }
            // The private view starts with no versioned scopes. Keep its scope indexes
            // across turns and publish only after every transaction has succeeded.
            let mut namespaces = BTreeMap::new();
            let mut unchecked = BTreeSet::new();
            for (i, transaction) in by_revision(origins).enumerate() {
                if i > 0 && i % BATCH == 0 {
                    yield_turn().await?;
                }
                merged.apply_in_place(&transaction, true, &mut namespaces, &mut unchecked)?;
            }
            for revision in self.revision.iter().chain(&other.revision) {
                if merged
                    .revision
                    .as_ref()
                    .is_none_or(|previous| newer(revision, previous))
                {
                    merged.revision = Some(revision.clone());
                }
            }
            *self = merged;
            Ok(())
        }
    }
}
