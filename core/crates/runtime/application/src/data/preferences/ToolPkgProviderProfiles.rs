use std::collections::BTreeMap;
use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_model::ModelConfigData::{ApiProviderType, ProviderProfile};
use operit_store::ExtensionStore::{ExtensionRecord, ExtensionStore};
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_util::FileUtils::FileUtils;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredProfile<T> {
    installation_id: String,
    profile: T,
}

/// Profiles owned by the effective package installations at the time of opening.
pub(super) struct Profiles {
    storage: Arc<dyn RuntimeStorageHost>,
    owners: BTreeMap<String, ExtensionRecord>,
}

impl Profiles {
    pub(super) fn open(storage: Arc<dyn RuntimeStorageHost>) -> Result<Self, String> {
        let owners = ExtensionStore::new(storage.clone())
            .activeRecords("package")?
            .into_iter()
            .map(|owner| (owner.id.clone(), owner))
            .collect();
        Ok(Self { storage, owners })
    }

    pub(super) fn owner(&self, provider_type_id: &str) -> Option<&ExtensionRecord> {
        self.owners.get(package_id(provider_type_id)?)
    }

    /// Reads profiles for effective owners whose committed source is available.
    pub(super) fn read(&self) -> Result<Vec<ProviderProfile>, String> {
        let mut profiles = Vec::new();
        for owner in self.owners.values() {
            let directory = profiles_directory(owner)?;
            if !owner.sourceName.is_empty() {
                let root = ExtensionStore::root("package", &owner.scope)?;
                let source = format!("{root}/{}", owner.sourceName);
                if !self.storage.exists(&source).map_err(|error| error.to_string())? {
                    // Space may deliver the record and profile before the archive.
                    continue;
                }
            }
            if !self.storage.exists(&directory).map_err(|error| error.to_string())? {
                continue;
            }
            let prefix = format!("{directory}/");
            for entry in self.storage.list(&directory).map_err(|error| error.to_string())? {
                if entry.isDirectory || !entry.path.ends_with(".json") {
                    continue;
                }
                if !entry
                    .path
                    .strip_prefix(&prefix)
                    .is_some_and(FileUtils::isPortableFileName)
                {
                    return Err(format!(
                        "Invalid ToolPkg provider profile path: {}",
                        entry.path
                    ));
                }
                profiles.push(self.read_profile(owner, &entry.path)?);
            }
        }
        profiles.sort_by(|left, right| {
            left.id
                .cmp(&right.id)
                .then_with(|| left.providerTypeId.cmp(&right.providerTypeId))
        });
        Ok(profiles)
    }

    pub(super) fn write(&self, profile: &ProviderProfile) -> Result<(), String> {
        let (owner, path) = self.mutation_target(profile)?;
        let installation = ExtensionStore::packageProfileOwnerId(owner)?;
        let bytes = serde_json::to_vec(&StoredProfile { installation_id: installation.clone(), profile })
            .map_err(|error| error.to_string())?;
        ExtensionStore::new(self.storage.clone()).withPackageInstallation(&owner.id, |current| {
            require_same_owner(owner, current, &installation)?;
            self.validate_existing(current, &path)?;
            match current.scope.as_str() {
                "device" => self.storage.writeBytesAtomically(&path, &bytes).map_err(|error| error.to_string()),
                "space" => RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                    .writeBytes(&path, &bytes),
                _ => Err("Unknown extension scope".into()),
            }
        })
    }

    pub(super) fn delete(&self, profile: &ProviderProfile) -> Result<(), String> {
        let (owner, path) = self.mutation_target(profile)?;
        let installation = ExtensionStore::packageProfileOwnerId(owner)?;
        ExtensionStore::new(self.storage.clone()).withPackageInstallation(&owner.id, |current| {
            require_same_owner(owner, current, &installation)?;
            self.validate_existing(current, &path)?;
            match current.scope.as_str() {
                "device" => self.storage.delete(&path, false).map_err(|error| error.to_string()),
                "space" => RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                    .delete(&path),
                _ => Err("Unknown extension scope".into()),
            }
        })
    }

    fn read_profile(&self, owner: &ExtensionRecord, path: &str) -> Result<ProviderProfile, String> {
        let bytes = self.storage.readBytes(path).map_err(|error| error.to_string())?;
        let stored: StoredProfile<ProviderProfile> = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Invalid ToolPkg provider profile at {path}: {error}"))?;
        if stored.installation_id != ExtensionStore::packageProfileOwnerId(owner)?
            || path != profile_path(owner, &stored.profile)?
        {
            return Err(format!("ToolPkg provider profile identity does not match {path}"));
        }
        Ok(stored.profile)
    }

    fn mutation_target(
        &self,
        profile: &ProviderProfile,
    ) -> Result<(&ExtensionRecord, String), String> {
        let owner = self.owner(&profile.providerTypeId).ok_or_else(|| {
            format!(
                "No installed owner for ToolPkg provider type {}",
                profile.providerTypeId
            )
        })?;
        Ok((owner, profile_path(owner, profile)?))
    }

    fn validate_existing(&self, owner: &ExtensionRecord, path: &str) -> Result<(), String> {
        if self.storage.exists(path).map_err(|error| error.to_string())? {
            self.read_profile(owner, path)?;
        }
        Ok(())
    }
}

fn require_same_owner(owner: &ExtensionRecord, current: &ExtensionRecord, installation: &str) -> Result<(), String> {
    if current.scope != owner.scope || ExtensionStore::packageProfileOwnerId(current)? != installation {
        return Err(format!("ToolPkg provider owner changed for {}", owner.id));
    }
    Ok(())
}

/// Parses a canonical namespace without changing the spelling of the package identity.
pub(super) fn package_id(provider_type_id: &str) -> Option<&str> {
    let (package, provider) = provider_type_id.strip_prefix("toolpkg:")?.split_once(':')?;
    (valid_id(package) && valid_id(provider) && !provider.contains(':')).then_some(package)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.trim() == id && !id.chars().any(char::is_control)
}

fn profiles_directory(owner: &ExtensionRecord) -> Result<String, String> {
    let root = ExtensionStore::providerProfilesRoot(&owner.id, &owner.scope)?;
    let installation = ExtensionStore::packageProfileOwnerId(owner)?;
    let path = format!("{root}/{installation}");
    if !FileUtils::isPortableFilePath(&path) {
        return Err(format!("Invalid ToolPkg provider profile directory: {path}"));
    }
    Ok(path)
}

fn profile_path(owner: &ExtensionRecord, profile: &ProviderProfile) -> Result<String, String> {
    if profile.providerType != ApiProviderType::OTHER
        || package_id(&profile.providerTypeId) != Some(owner.id.as_str())
    {
        return Err(format!(
            "ToolPkg provider type does not match package owner {}",
            owner.id
        ));
    }
    if !valid_id(&profile.id) {
        return Err("Invalid ToolPkg provider profile id".into());
    }
    Ok(format!(
        "{}/{:x}.json",
        profiles_directory(owner)?,
        Sha256::digest(profile.id.as_bytes())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_store::ExtensionStore::recordPath;
    use operit_store::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN;
    use operit_store::SyncOperationStore::{SyncClock, SyncOperationStore};
    use serde_json::json;
    use std::path::PathBuf;

    const PACKAGE: &str = "Acme.Cloud";
    const PROVIDER_TYPE: &str = "toolpkg:Acme.Cloud:chat";
    const ARCHIVE: &str = "Acme.Cloud.toolpkg";
    const DEVICE_INSTALLATION: &str = "11111111111111111111111111111111";
    const SPACE_INSTALLATION: &str = "22222222222222222222222222222222";
    const NEW_INSTALLATION: &str = "33333333333333333333333333333333";

    struct Fixture {
        root: PathBuf,
        host: Arc<NativeRuntimeStorageHost>,
    }

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "operit-toolpkg-profiles-{}",
                uuid::Uuid::new_v4()
            ));
            let host = Arc::new(NativeRuntimeStorageHost::new(
                root.join("runtime"),
                root.join("workspaces"),
            ));
            Self { root, host }
        }

        fn install_package(&self) -> ExtensionStore {
            let store = ExtensionStore::new(self.host.clone());
            let root = ExtensionStore::root("package", "device").unwrap();
            self.host
                .writeBytes(&format!("{root}/{ARCHIVE}"), b"archive")
                .unwrap();
            store
                .registerDevice(
                    "package",
                    PACKAGE,
                    ARCHIVE,
                    json!({
                        "builtin": false, "members": [PACKAGE], "enabledNames": [], "disabledNames": [],
                        "subpackageStates": {}, "order": 0, "installationId": DEVICE_INSTALLATION,
                    }),
                )
                .unwrap();
            store
        }

        fn profiles(&self) -> Profiles {
            Profiles::open(self.host.clone()).unwrap()
        }

        fn assert_space_operation(&self, since: &SyncClock, path: &str, operation: &str) {
            let journal = SyncOperationStore::new(self.host.clone(), RUNTIME_SYNC_DIR_PATH);
            let operations = journal
                .operationsSince(since, &[RUNTIME_FILE_SYNC_DOMAIN.into()], 32)
                .unwrap();
            assert!(operations
                .iter()
                .any(|entry| entry.entityId == path && entry.operation == operation));
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn profile(id: &str) -> ProviderProfile {
        let mut profile = ProviderProfile::new(
            id.into(),
            "Cloud".into(),
            ApiProviderType::OTHER,
            "https://example.test".into(),
        );
        profile.providerTypeId = PROVIDER_TYPE.into();
        profile.authMethodId = Some("api_key".into());
        profile
    }

    #[test]
    fn device_profiles_use_hashed_paths_and_plain_storage() {
        let fixture = Fixture::new();
        fixture.install_package();
        let profiles = fixture.profiles();
        let owner = profiles.owner(PROVIDER_TYPE).unwrap();
        assert_eq!(owner.id, PACKAGE);
        assert!(profiles.read().unwrap().is_empty());

        let profile = profile("../../profile:main");
        profiles.write(&profile).unwrap();
        let path = profile_path(owner, &profile).unwrap();
        assert!(fixture.host.exists(&path).unwrap());
        assert_eq!(fixture.profiles().read().unwrap(), vec![profile.clone()]);

        profiles.delete(&profile).unwrap();
        assert!(!fixture.host.exists(&path).unwrap());
        assert!(profiles.read().unwrap().is_empty());
        assert!(!fixture.host.exists(RUNTIME_SYNC_DIR_PATH).unwrap());
    }

    #[test]
    fn scope_move_preserves_profiles_and_space_mutations_sync() {
        let fixture = Fixture::new();
        let store = fixture.install_package();
        let device = fixture.profiles();
        let mut profile = profile("primary");
        device.write(&profile).unwrap();
        let device_path = profile_path(device.owner(PROVIDER_TYPE).unwrap(), &profile).unwrap();

        store.moveScope("package", PACKAGE, "space").unwrap();
        let space = fixture.profiles();
        let owner = space.owner(PROVIDER_TYPE).unwrap();
        assert_eq!(owner.scope, "space");
        let space_path = profile_path(owner, &profile).unwrap();
        assert!(!fixture.host.exists(&device_path).unwrap());
        assert_eq!(space.read().unwrap(), vec![profile.clone()]);
        fixture.assert_space_operation(&SyncClock::empty(), &space_path, "upsert");
        assert!(device.write(&profile).is_err());
        assert!(device.delete(&profile).is_err());
        assert!(!fixture.host.exists(&device_path).unwrap());

        let journal = SyncOperationStore::new(fixture.host.clone(), RUNTIME_SYNC_DIR_PATH);
        let before_edit = journal.localClock().unwrap();
        profile.name = "Edited".into();
        space.write(&profile).unwrap();
        fixture.assert_space_operation(&before_edit, &space_path, "upsert");
        assert_eq!(space.read().unwrap(), vec![profile.clone()]);

        let before_unshare = journal.localClock().unwrap();
        store.moveScope("package", PACKAGE, "device").unwrap();
        fixture.assert_space_operation(&before_unshare, &space_path, "delete");
        assert!(!fixture.host.exists(&space_path).unwrap());
        assert!(fixture.host.exists(&device_path).unwrap());
        assert_eq!(fixture.profiles().read().unwrap(), vec![profile.clone()]);
        assert!(space.write(&profile).is_err());

        store.moveScope("package", PACKAGE, "space").unwrap();
        let space = fixture.profiles();
        let before_delete = journal.localClock().unwrap();
        space.delete(&profile).unwrap();
        fixture.assert_space_operation(&before_delete, &space_path, "delete");
        assert!(space.read().unwrap().is_empty());

        space.write(&profile).unwrap();
        let before_uninstall = journal.localClock().unwrap();
        store.delete("package", PACKAGE).unwrap();
        fixture.assert_space_operation(&before_uninstall, &space_path, "delete");
        assert!(!fixture.host.exists(&space_path).unwrap());
        assert!(fixture.profiles().read().unwrap().is_empty());
        assert!(space.write(&profile).is_err());
        assert!(space.delete(&profile).is_err());
    }

    #[test]
    fn only_effective_installation_profiles_are_visible() {
        let fixture = Fixture::new();
        fixture.install_package();
        let device = fixture.profiles();
        let profile = profile("primary");
        device.write(&profile).unwrap();
        let device_owner = device.owner(PROVIDER_TYPE).unwrap();
        let device_path = profile_path(device_owner, &profile).unwrap();

        // Commit a Space duplicate as a sync peer could, preserving the shadowed device files.
        let mut space_owner = device_owner.clone();
        space_owner.scope = "space".into();
        space_owner.settings["installationId"] = json!(SPACE_INSTALLATION);
        space_owner.settings["profileOwnerId"] = json!(SPACE_INSTALLATION);
        fixture
            .host
            .writeBytes(
                &recordPath("package", PACKAGE, "space").unwrap(),
                &serde_json::to_vec(&space_owner).unwrap(),
            )
            .unwrap();
        let space = fixture.profiles();
        assert_eq!(space.owner(PROVIDER_TYPE), Some(&space_owner));
        assert!(space.read().unwrap().is_empty());
        assert!(device.write(&profile).is_err());
        assert!(device.delete(&profile).is_err());
        assert!(fixture.host.exists(&device_path).unwrap());

        space.write(&profile).unwrap();
        let space_path = profile_path(&space_owner, &profile).unwrap();
        assert!(fixture.host.exists(&space_path).unwrap());
        assert!(fixture.profiles().read().unwrap().is_empty());

        let root = ExtensionStore::root("package", "space").unwrap();
        fixture
            .host
            .writeBytes(&format!("{root}/{ARCHIVE}"), b"archive")
            .unwrap();
        assert_eq!(fixture.profiles().read().unwrap(), vec![profile.clone()]);

        space_owner.settings["profileOwnerId"] = json!(NEW_INSTALLATION);
        fixture.host.writeBytes(
            &recordPath("package", PACKAGE, "space").unwrap(),
            &serde_json::to_vec(&space_owner).unwrap(),
        ).unwrap();
        assert!(fixture.profiles().read().unwrap().is_empty());
        assert!(space.write(&profile).is_err());
        assert!(space.delete(&profile).is_err());
        assert!(fixture.host.exists(&space_path).unwrap());
    }

    #[test]
    fn malformed_and_mismatched_profile_identities_are_rejected() {
        let fixture = Fixture::new();
        fixture.install_package();
        let profiles = fixture.profiles();
        let profile = profile("primary");
        let owner = profiles.owner(PROVIDER_TYPE).unwrap();
        let path = profile_path(owner, &profile).unwrap();
        assert_eq!(package_id(PROVIDER_TYPE), Some(PACKAGE));

        for malformed in [
            "toolpkg:Acme.Cloud",
            "toolpkg::chat",
            "toolpkg:Acme.Cloud:",
            "toolpkg:Acme.Cloud:chat:extra",
            "toolpkg: Acme.Cloud:chat",
            "toolpkg:Acme.Cloud:chat ",
        ] {
            assert_eq!(package_id(malformed), None);
        }
        assert!(profiles.owner("toolpkg:acme.cloud:chat").is_none());
        let mut wrong_type = profile.clone();
        wrong_type.providerType = ApiProviderType::OPENAI;
        assert!(profiles.write(&wrong_type).is_err());
        let mut wrong_owner = profile.clone();
        wrong_owner.providerTypeId = "toolpkg:Different.Cloud:chat".into();
        assert!(profiles.write(&wrong_owner).is_err());
        let mut wrong_name = profile.clone();
        wrong_name.id = "different".into();

        let installation = ExtensionStore::packageProfileOwnerId(owner).unwrap();
        for (saved, installation) in [
            (&wrong_name, installation.as_str()),
            (&wrong_owner, installation.as_str()),
            (&wrong_type, installation.as_str()),
            (&profile, SPACE_INSTALLATION),
        ] {
            let bytes = serde_json::to_vec(&StoredProfile {
                installation_id: installation.into(),
                profile: saved,
            })
            .unwrap();
            fixture.host.writeBytes(&path, &bytes).unwrap();
            assert!(profiles.read().is_err());
            assert!(profiles.write(&profile).is_err());
            assert!(profiles.delete(&profile).is_err());
            assert_eq!(fixture.host.readBytes(&path).unwrap(), bytes);
        }
    }
}
