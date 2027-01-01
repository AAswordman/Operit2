/// Imports Operit1's parsed domain records directly into the same Host database used by the character plugin.
#[allow(non_snake_case)]
impl Operit1SnapshotImportManager {
    /// Reuses existing snapshot readers and the single migration writer without reviving Core domain managers.
    async fn importCharactersAndMemory(
        &self,
        parsed: &ParsedOperit1Snapshot,
        plan: &SnapshotFileImportPlan,
        room: &mut StagedRoom<'_>,
        importChats: bool,
        issues: &mut Vec<String>,
    ) -> Result<(i32, i32), String> {
        use crate::data::backup::CharacterPluginLegacyData::SharedMemoryStore;
        use crate::data::backup::CharacterPluginMigration::{
            CharacterMigrationData, ownerMetadata,
        };
        let writer =
            CharacterPluginWriter::open(self.sqliteHost.clone(), self.storageHost.clone()).await?;
        let source = format!(
            "operit1:{}:{}",
            parsed.archive.manifest.packageName, parsed.archive.manifest.createdAt
        );
        let mut theme_preferences = operit_store::PreferencesDataStore::emptyPreferences();
        let source_user_preferences = parsed
            .archive
            .datastorePreferences
            .get(ENTRY_USER_PREFERENCES)
            .ok_or("Operit1 user preferences are missing for character themes")?;
        for (key, value) in source_user_preferences {
            let (key, value) = value.toTargetPreferenceEntry(key, plan)?;
            theme_preferences.set(
                &operit_store::PreferencesDataStore::stringPreferencesKey(&key),
                value,
            );
        }
        let mut theme_targets = Vec::new();
        for (entry, list, collection) in [
            (ENTRY_CHARACTER_CARDS, "character_card_list", "cards"),
            (ENTRY_CHARACTER_GROUPS, "character_group_list", "groups"),
        ] {
            if let Some(preferences) = parsed.archive.datastorePreferences.get(entry) {
                for id in optionalPreferenceStringSet(preferences, list)? {
                    theme_targets.push((collection.to_string(), id));
                }
            }
        }
        if writer.get("imports", &source).await?.is_some() {
            writer.migrateThemes(&source, &theme_preferences, &theme_targets).await?;
            return Ok((0, 0));
        }
        let api_preferences = parsed
            .archive
            .datastorePreferences
            .get("payload/files/datastore/api_settings.preferences_pb");
        let user_description_enabled = match api_preferences {
            Some(preferences) => {
                !optionalPreferenceBool(preferences, "disable_user_preference_description")?
                    .unwrap_or(false)
            }
            None => true,
        };
        let auto_update_enabled = match api_preferences {
            Some(preferences) => {
                optionalPreferenceBool(preferences, "enable_memory_auto_update")?.unwrap_or(true)
            }
            None => true,
        };
        validateOperit1MemorySpaces(parsed)?;
        let mut data = CharacterMigrationData {
            memory_preferences: Some(serde_json::json!({
                "userDescriptionEnabled": user_description_enabled,
                "autoUpdateEnabled": auto_update_enabled,
            })),
            cards: buildOperit2CharacterCards(parsed, plan)?,
            groups: buildOperit2CharacterGroups(parsed)?,
            tags: buildOperit2PromptTags(parsed)?,
            active: Some(buildOperit1ActivePrompt(parsed)?),
            ..CharacterMigrationData::default()
        };
        for card in &mut data.cards {
            if let Some(path) = &card.avatarUri {
                if path.starts_with("runtime/") || path.starts_with("workspaces/") {
                    card.avatarUri = Some(
                        crate::data::backup::CharacterPluginMigration::publicResourcePath(path)?,
                    );
                }
            }
        }
        let profiles = buildOperit1MemorySpaces(parsed)?;
        let bindings = collectOperit1CharacterMemoryProfileBindings(parsed)?;
        let now = parsed.archive.manifest.createdAt;
        let producerNodeId = operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(
            self.storageHost.clone(),
        )
        .identity()?
        .nodeId;
        let mut memory_count = 0;
        let mut link_count = 0;
        let mut checkedDocuments = HashSet::new();
        let mut candidates = Operit1Candidates::new();
        for profile in profiles.values() {
            let id = operit1SharedMemoryStoreId(&profile.id);
            let owner = format!("shared:{id}");
            data.stores.push(SharedMemoryStore {
                id,
                name: profile.name.clone(),
                createdAt: now,
                updatedAt: now,
            });
            let (settings, search) = readOperit1MemorySettings(parsed, profile)?;
            data.owners.push(ownerMetadata(&owner, settings, search));
            data.documents.insert(owner.clone(), readOperit1UserMarkdown(parsed, profile)?);
            let entry = operit1ObjectBoxEntryForProfile(&profile.id);
            if let Some(metadata) = parsed.archive.entries.get(&entry) {
                let target =
                    operit_util::RuntimeStorageLayout::OPERIT1_SNAPSHOT_OBJECTBOX_IMPORT_PATH;
                writeArchiveEntryToStorage(self.storageWriteHost.as_ref(), parsed, &entry, target)?;
                let result = buildOperit1PluginMemoryRecords(
                    self.storageHost.as_ref(),
                    target,
                    metadata.uncompressedSize,
                    &owner,
                    plan,
                    &mut candidates,
                    &producerNodeId,
                );
                self.storageHost
                    .delete(target, false)
                    .map_err(|error| error.to_string())?;
                let (mut records, memories, links) = result.map_err(|error| format!("{entry}: {error}"))?;
                for (collection, _, envelope) in &mut records {
                    if collection != "memories" {
                        continue;
                    }
                    if let Some(path) = envelope["record"]["documentPath"].as_str() {
                        if path.starts_with("runtime/") || path.starts_with("workspaces/") {
                            if checkedDocuments.insert(path.to_owned()) {
                                self.storageHost.readBytesRange(path, 0, 1)
                                    .map_err(|error| error.to_string())?;
                            }
                            envelope["record"]["documentPath"] = serde_json::json!(crate::data::backup::CharacterPluginMigration::publicResourcePath(path)?);
                        }
                    }
                }
                data.records.extend(records);
                memory_count += memories;
                link_count += links;
            }
        }
        if !candidates.is_empty() && parsed.archive.hasEntry(ENTRY_DATABASE) {
            match room.get() {
                Ok(db) => {
                    if importChats {
                        self.prepareChatImport(candidates.keys(), &mut db.chatTargets).await?;
                    }
                    db.resolveMemoryCandidates(candidates, importChats, &mut data.records, issues)?;
                }
                Err(error) => issues.push(format!("characters/chat_references: {error}")),
            }
        }
        for card in &data.cards {
            let owner = format!("character:{}", card.id);
            let profile = bindings
                .get(&card.id)
                .ok_or_else(|| format!("Operit1 character has no profile binding: {}", card.id))?;
            let profile_metadata = profiles
                .get(profile)
                .ok_or("Operit1 character profile is missing")?;
            let (settings, search) = readOperit1MemorySettings(parsed, profile_metadata)?;
            data.owners.push(ownerMetadata(&owner, settings, search));
            data.documents.insert(owner, readOperit1UserMarkdown(parsed, profile_metadata)?);
        }
        writer.import(&source, data).await?;
        writer.migrateThemes(&source, &theme_preferences, &theme_targets).await?;
        Ok((memory_count, link_count))
    }
}

impl Operit1Room {
    /// Resolves all owners for one chat at a time and releases its sender and revision metadata.
    fn resolveMemoryCandidates(
        &mut self,
        candidates: Operit1Candidates,
        importChats: bool,
        records: &mut Vec<(String, String, Value)>,
        issues: &mut Vec<String>,
    ) -> Result<(), String> {
        use super::CharacterPluginMigration::{CandidateSourceState, migrateCandidateTrigger, ownerRecord};
        let mut dropped = 0;
        for (chat, pending) in candidates {
            let revisions = match self.memoryRevisions(&chat, importChats) {
                Ok(revisions) => revisions,
                Err(error) => {
                    issues.push(format!("characters/chat_references/{chat}: {error}"));
                    continue;
                }
            };
            for (owner, mut candidate) in pending {
                if importChats { candidate["chatId"] = Value::String(self.chatTargets[&chat].clone()); }
                match migrateCandidateTrigger(&mut candidate, &revisions)? {
                    CandidateSourceState::Migrated => records.push(ownerRecord("candidates", &owner, candidate)?),
                    CandidateSourceState::Unresolvable => dropped += 1,
                }
            }
        }
        if dropped > 0 {
            AppLogger::w("Operit1SnapshotImport", &format!("Dropped {dropped} stale memory candidates"));
        }
        Ok(())
    }
}

/// Decodes the same group, card and implicit default selection as Kotlin's ActivePromptManager.
fn buildOperit1ActivePrompt(parsed: &ParsedOperit1Snapshot) -> Result<Value, String> {
    for (entry, key, kind) in [
        (ENTRY_CHARACTER_GROUPS, "active_character_group_id", "CharacterGroup"),
        (ENTRY_CHARACTER_CARDS, "active_character_card_id", "CharacterCard"),
    ] {
        let id = parsed.archive.datastorePreferences.get(entry)
            .map(|preferences| optionalPreferenceString(preferences, key))
            .transpose()?
            .flatten();
        if let Some(id) = id.filter(|id| !id.trim().is_empty()) {
            return Ok(serde_json::json!({(kind): {"id": id}}));
        }
    }
    Ok(serde_json::json!({"CharacterCard": {"id": OPERIT1_SOURCE_DEFAULT_CHARACTER_CARD_ID}}))
}

/// Reads the role catalog once, independently of the number of imported batches.
async fn operit1RoleCatalog(writer: &CharacterPluginWriter, collection: &str) -> Result<Vec<Value>, String> {
    Ok(writer.list(collection).await?.into_iter().map(|entry| entry["value"].clone()).collect())
}

/// Stages only the bindings in the next batch, leaving other chats untouched on interruption.
async fn resolveOperit1ArchiveBindings(
    chats: &mut [OperitArchivedChat],
    writer: &CharacterPluginWriter,
    cards: &[Value],
    groups: &[Value],
) -> Result<BTreeSet<String>, String> {
    use super::CharacterPluginMigration::{LEGACY_BINDING_NAMESPACE, PLUGIN_ID, resolveBinding};
    let mut drafts = Vec::new();
    for chat in chats {
        let old = chat.pluginExtensions.remove(LEGACY_BINDING_NAMESPACE)
            .ok_or("Operit1 archive is missing its staged character binding")?;
        let Some(binding) = resolveBinding(cards, groups, &old)? else { continue };
        let reference = serde_json::json!({"recordId":chat.id,"schemaVersion":1});
        if chat.pluginExtensions.insert(PLUGIN_ID.into(), reference).is_some() {
            return Err("Operit1 archive already has a character namespace".into());
        }
        drafts.push((chat.id.clone(), binding));
    }
    writer.stageChatDrafts(drafts).await
}

/// Resolve only the current message and its variants using the catalog loaded before the write.
fn adoptOperit1Authors(message: &mut OperitArchivedMessage, cards: &[Value]) -> Result<(), String> {
    if message.baseMessage.sender != "ai" {
        return Ok(());
    }
    adoptOperit1MessageIdentity(
        &mut message.baseMessage.pluginExtensions,
        &message.baseMessage.roleName,
        cards,
    )?;
    for variant in &mut message.variants {
        adoptOperit1MessageIdentity(
            &mut variant.pluginExtensions,
            &variant.roleName,
            cards,
        )?;
    }
    Ok(())
}

/// Captures the uniquely named Operit1 author directly in each imported message revision.
fn adoptOperit1MessageIdentity(
    extensions: &mut BTreeMap<String, serde_json::Value>,
    roleName: &str,
    cards: &[serde_json::Value],
) -> Result<(), String> {
    if roleName.trim().is_empty() {
        return Ok(());
    }
    let mut matching = cards.iter().filter(|card| card["name"] == roleName);
    let Some(card) = matching.next() else {
        return Ok(());
    };
    if matching.next().is_some() {
        return Ok(());
    }
    let id = card["id"]
        .as_str()
        .ok_or("Invalid imported character identity")?;
    extensions.insert(
        crate::data::backup::CharacterPluginMigration::PLUGIN_ID.into(),
        serde_json::json!({"participantId":id}),
    );
    extensions.insert(
        "host.chat.identity".into(),
        serde_json::json!({"title":roleName,"avatarUri":card["avatarUri"]}),
    );
    Ok(())
}

/// Reads Android's declared SharedPreferences XML values and overlays only persisted fields on initial schema settings.
fn readOperit1MemorySettings(
    parsed: &ParsedOperit1Snapshot,
    profile: &Operit1MemorySpace,
) -> Result<
    (
        crate::data::backup::CharacterPluginLegacyData::MemorySettings,
        crate::data::backup::CharacterPluginLegacyData::MemorySearchConfig,
    ),
    String,
> {
    use crate::data::backup::CharacterPluginLegacyData::MemorySettings;
    use crate::data::backup::CharacterPluginLegacyData::{MemoryScoreMode, MemorySearchConfig};
    let mut settings =
        serde_json::to_value(MemorySettings::default()).map_err(|error| error.to_string())?;
    settings["profileAutoUpdateEnabled"] = serde_json::json!(profile.profileAutoUpdateEnabled);
    settings["profileAutoUpdateLocked"] = serde_json::json!(profile.profileAutoUpdateLocked);
    let mut search =
        serde_json::to_value(MemorySearchConfig::default()).map_err(|error| error.to_string())?;
    for (name, cloud) in [
        ("memory_search_settings", false),
        ("cloud_embedding_settings", true),
    ] {
        let entry = format!("payload/shared_prefs/{name}_{}.xml", profile.id);
        let Some(metadata) = parsed.archive.entries.get(&entry) else {
            continue;
        };
        if metadata.uncompressedSize > 1024 * 1024 {
            return Err("Operit1 memory settings XML exceeds its size limit".to_string());
        }
        let mut bytes = Vec::new();
        parsed.copyEntryTo(&entry, &mut bytes)?;
        let text = std::str::from_utf8(&bytes).map_err(|error| format!("{entry}: {error}"))?;
        let document = roxmltree::Document::parse(text).map_err(|error| error.to_string())?;
        if document.root_element().tag_name().name() != "map" {
            return Err("Invalid Operit1 SharedPreferences root".to_string());
        }
        let mut keys = std::collections::BTreeSet::new();
        for node in document
            .root_element()
            .children()
            .filter(|node| node.is_element())
        {
            let key = node
                .attribute("name")
                .ok_or("Operit1 preference name is missing")?;
            if !keys.insert(key) {
                return Err("Duplicate Operit1 memory setting".to_string());
            }
            let value = match node.tag_name().name() {
                "string" => serde_json::json!(
                    node.children()
                        .filter(|child| child.is_text())
                        .map(|child| child.text().expect("text node"))
                        .collect::<String>()
                ),
                "boolean" => serde_json::json!(
                    node.attribute("value")
                        .ok_or("Missing boolean setting")?
                        .parse::<bool>()
                        .map_err(|error| error.to_string())?
                ),
                "int" | "long" => serde_json::json!(
                    node.attribute("value")
                        .ok_or("Missing integer setting")?
                        .parse::<i64>()
                        .map_err(|error| error.to_string())?
                ),
                "float" => serde_json::json!(
                    node.attribute("value")
                        .ok_or("Missing float setting")?
                        .parse::<f32>()
                        .map_err(|error| error.to_string())?
                ),
                _ => return Err("Unsupported Operit1 memory setting value".to_string()),
            };
            if cloud {
                let field = match key {
                    "enabled" => "cloudEmbeddingEnabled",
                    "endpoint" => "cloudEmbeddingEndpoint",
                    "api_key" => "cloudEmbeddingApiKey",
                    "model" => "cloudEmbeddingModel",
                    _ => return Err(format!("Unknown Operit1 cloud setting: {key}")),
                };
                settings[field] = value;
            } else {
                match key {
                    "score_mode" => {
                        let mode = match value.as_i64() {
                            Some(0) => MemoryScoreMode::BALANCED,
                            Some(1) => MemoryScoreMode::KEYWORD_FIRST,
                            Some(2) => MemoryScoreMode::SEMANTIC_FIRST,
                            _ => return Err("Invalid Operit1 score mode".to_string()),
                        };
                        search["scoreMode"] =
                            serde_json::to_value(mode).map_err(|error| error.to_string())?;
                    }
                    "keyword_weight" => search["keywordWeight"] = value,
                    "tag_weight" => search["tagWeight"] = value,
                    "vector_weight" => search["vectorWeight"] = value,
                    "edge_weight" => search["edgeWeight"] = value,
                    "auto_save_interval_minutes" => settings["autoSaveIntervalMinutes"] = value,
                    "next_auto_save_run_at_ms" => settings["nextAutoSaveRunAtMs"] = value,
                    "memory_extraction_custom_rules" => {
                        settings["memoryExtractionCustomRules"] = value
                    }
                    _ => return Err(format!("Unknown Operit1 memory search setting: {key}")),
                }
            }
        }
    }
    Ok((
        serde_json::from_value(settings).map_err(|error| error.to_string())?,
        serde_json::from_value(search).map_err(|error| error.to_string())?,
    ))
}
