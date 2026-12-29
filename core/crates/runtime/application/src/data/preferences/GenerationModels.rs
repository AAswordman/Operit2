//! Provider-backed inventory. Store only model identifiers and their output kinds.
use super::*;
use serde_json::{json, Value};

fn inventory_key(provider: &str) -> operit_store::PreferencesDataStore::PreferencesKey {
    stringPreferencesKey(&format!("generation_inventory_{provider}"))
}

fn binding_key(kind: MediaKind) -> operit_store::PreferencesDataStore::PreferencesKey {
    stringPreferencesKey(match kind {
        MediaKind::Image => "generation_image",
        MediaKind::Video => "generation_video",
    })
}

pub(super) fn dedicated(id: &str, inventory: &[MediaModel]) -> bool {
    MediaGeneration::media_family(id, &Value::Null).is_some()
        || inventory
            .iter()
            .any(|model| model.id.eq_ignore_ascii_case(id))
}

fn inventory(
    prefs: &Preferences,
    provider: &ProviderProfile,
) -> Result<Vec<MediaModel>, ModelConfigError> {
    let mut models = prefs
        .getTyped::<Vec<MediaModel>>(&inventory_key(&provider.id))?
        .unwrap_or_default();
    if MediaGeneration::native_minimax(provider) {
        models.extend(MediaGeneration::minimax_models());
    }
    // Profiles created before media discovery may already contain output-only models.
    models.extend(provider.models.iter().filter_map(|m| {
        let kind = MediaGeneration::media_family(&m.id, &Value::Null)?;
        Some(MediaModel {
            id: m.id.clone(),
            kind,
        })
    }));
    let mut seen = HashSet::new();
    models.retain(|m| !m.id.is_empty() && seen.insert(m.id.to_ascii_lowercase()));
    Ok(models)
}

impl ModelConfigManager {
    pub(super) fn cacheGenerationModels(
        &self,
        provider: &ProviderProfile,
        models: Vec<MediaModel>,
    ) -> Result<(), ModelConfigError> {
        let key = inventory_key(&provider.id);
        self.modelConfigDataStore.try_edit_result(|prefs| {
            let current = self.readProviderFromPreferences(prefs, &provider.id)?;
            if current.endpoint != provider.endpoint
                || current.providerTypeId != provider.providerTypeId
            {
                return Err(ModelConfigError::ModelListFetch(
                    "Provider changed. Refresh the model list.".into(),
                ));
            }
            if models.is_empty() {
                prefs.remove(&key);
            } else {
                prefs.set(&key, serde_json::to_value(&models)?);
            }
            Ok(())
        })
    }

    pub(super) fn clearGenerationModels(prefs: &mut Preferences, provider: &str) {
        prefs.remove(&inventory_key(provider));
        for kind in [MediaKind::Image, MediaKind::Video] {
            let key = binding_key(kind);
            if prefs.get(&key).is_some_and(|v| v["providerId"] == provider) {
                prefs.remove(&key);
            }
        }
    }

    pub(super) fn generationInventory(
        &self,
        provider: &ProviderProfile,
    ) -> Result<Vec<MediaModel>, ModelConfigError> {
        inventory(&self.modelConfigDataStore.data()?, provider)
    }

    pub(super) fn filterGenerationModels(
        prefs: &Preferences,
        provider: &mut ProviderProfile,
    ) -> Result<(), ModelConfigError> {
        if provider.providerType == ApiProviderType::LOCAL_MODEL {
            return Ok(());
        }
        let media: HashSet<_> = inventory(prefs, provider)?
            .into_iter()
            .map(|model| model.id.to_ascii_lowercase())
            .collect();
        provider
            .models
            .retain(|model| !media.contains(&model.id.to_ascii_lowercase()));
        Ok(())
    }

    pub(super) fn validateChatModel(
        &self,
        provider: &ProviderProfile,
        id: &str,
    ) -> Result<(), ModelConfigError> {
        if dedicated(id, &self.generationInventory(provider)?) {
            return Err(ModelConfigError::ModelListFetch(
                "Choose this model in Image or Video generation.".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn generationChoices(&self) -> Result<Value, ModelConfigError> {
        let prefs = self.modelConfigDataStore.data()?;
        let mut providers = Vec::new();
        for id in Self::readProviderList(&prefs)? {
            let provider = self.readProviderFromPreferences(&prefs, &id)?;
            if !MediaGeneration::supported(&provider) {
                continue;
            }
            providers.push(json!({
                "id":id, "name":provider.name, "models":inventory(&prefs, &provider)?,
            }));
        }
        Ok(json!({"providers":providers,
            "image":prefs.get(&binding_key(MediaKind::Image)),
            "video":prefs.get(&binding_key(MediaKind::Video))}))
    }

    pub(crate) fn selectGeneration(
        &self,
        kind: &str,
        provider: &str,
        model: &str,
    ) -> Result<(), ModelConfigError> {
        let kind: MediaKind = serde_json::from_value(json!(kind))?;
        self.modelConfigDataStore.try_edit_result(|prefs| {
            let key = binding_key(kind);
            if provider.is_empty() && model.is_empty() {
                prefs.remove(&key);
                return Ok(());
            }
            let profile = self.readProviderFromPreferences(prefs, provider)?;
            if !MediaGeneration::supported(&profile)
                || !inventory(prefs, &profile)?
                    .iter()
                    .any(|m| m.kind == kind && m.id == model)
            {
                return Err(ModelConfigError::ModelNotFound(model.into()));
            }
            prefs.set(&key, json!({"providerId":provider,"modelId":model}));
            Ok(())
        })
    }

    pub(crate) fn generationTarget(
        &self,
        kind: MediaKind,
    ) -> Result<Option<(ProviderProfile, MediaModel)>, ModelConfigError> {
        self.generation_binding(&self.modelConfigDataStore.data()?, kind)
    }

    pub(crate) fn reserve_generation(
        &self,
        kind: MediaKind,
    ) -> Result<(ProviderProfile, MediaModel, String), ModelConfigError> {
        self.modelConfigDataStore.try_edit_result(|prefs| {
            let (provider, model) = self.generation_binding(prefs, kind)?.ok_or_else(|| {
                ModelConfigError::ModelNotFound(
                    "Select a generation model in Settings → Models & AI".into(),
                )
            })?;
            let key = self.reserveProfileKey(prefs, provider.clone())?;
            Ok((provider, model, key))
        })
    }

    fn generation_binding(
        &self,
        prefs: &Preferences,
        kind: MediaKind,
    ) -> Result<Option<(ProviderProfile, MediaModel)>, ModelConfigError> {
        let Some(binding) = prefs.get(&binding_key(kind)) else {
            return Ok(None);
        };
        let id = binding["providerId"]
            .as_str()
            .ok_or_else(|| ModelConfigError::InvalidProviderType("generation".into()))?;
        if prefs.get(&self.providerKey(id)).is_none() {
            return Ok(None);
        }
        let provider = self.readProviderFromPreferences(prefs, id)?;
        if !MediaGeneration::supported(&provider) {
            return Ok(None);
        }
        Ok(inventory(prefs, &provider)?
            .into_iter()
            .find(|m| m.kind == kind && binding["modelId"].as_str() == Some(m.id.as_str()))
            .map(|model| (provider, model)))
    }
}
