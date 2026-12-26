#![allow(non_snake_case)]
//! Keeps this device's copy of the models.dev catalog fresh.
//!
//! A bundled models.dev snapshot makes capability resolution available offline immediately.
//! A complete node-local download replaces it, including across restarts. Background checks
//! refresh downloaded data older than a day; failures keep the active catalog and are logged
//! for diagnostics without interrupting model configuration.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use arc_swap::ArcSwapOption;

use operit_host_api::HostManager::{defaultHostRuntimeTaskSchedulerHost, defaultHttpHost};
use operit_host_api::HttpRequestData;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::ModelConfigData::ModelCatalogStatus;
use operit_model::ModelsDevCatalog::ModelsDevCatalog;
use operit_util::AppLogger::AppLogger;
use operit_util::RuntimeStorageLayout::RUNTIME_MODELS_DEV_CACHE_DIR_PATH;

const PROVIDER_CATALOG_URL: &str = "https://models.dev/api.json";
const LAB_CATALOG_URL: &str = "https://models.dev/models.json";
const PROVIDER_CATALOG_FILE: &str = "api.json";
const LAB_CATALOG_FILE: &str = "models.json";
/// Written last, so a catalog without it is an interrupted download.
const STAMP_FILE: &str = "downloaded.json";
/// A catalog older than this is downloaded again.
const STALE_AFTER_MS: i64 = 24 * 60 * 60 * 1000;
/// A failed download is not tried again on its own sooner than this.
const RETRY_AFTER_MS: i64 = 30 * 60 * 1000;
/// How often a running process looks at the catalog's age.
const CHECK_EVERY_MS: u64 = 60 * 60 * 1000;
const LOG_TAG: &str = "ModelCatalog";
const BUNDLED_CATALOG: &[u8] = include_bytes!("../../assets/models_dev/catalog.json.gz");

/// The catalog in use and what the last download did.
#[derive(Clone, Default)]
struct CatalogState {
    loaded: bool,
    catalog: Option<Arc<ModelsDevCatalog>>,
    updatedAt: Option<i64>,
    lastError: Option<String>,
    lastFailureAt: Option<i64>,
    /// Host bound at first use, so the device-wide cache is written through the
    /// runtime that claimed it rather than whichever host was installed last.
    storageHost: Option<Arc<dyn operit_host_api::RuntimeStorageHost>>,
}

static STATE: ArcSwapOption<CatalogState> = ArcSwapOption::const_empty();
/// Serializes downloads, so a background check and a fetch never download twice.
static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static KEEPING_FRESH: AtomicBool = AtomicBool::new(false);

/// Binds the runtime storage host that owns the device-wide catalog cache.
///
/// The first runtime to reach the cache keeps ownership; later runtimes in the same process
/// reuse the already-downloaded copy instead of overwriting another identity's files.
pub(crate) fn bindCatalogStorage(
    storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
) -> Arc<dyn operit_host_api::RuntimeStorageHost> {
    let mut owner = storageHost.clone();
    STATE.rcu(|current| {
        if let Some(bound) = current.as_ref().and_then(|state| state.storageHost.as_ref()) {
            owner = bound.clone();
            return current.clone();
        }
        owner = storageHost.clone();
        let mut state = current.as_deref().cloned().unwrap_or_default();
        state.storageHost = Some(owner.clone());
        state.loaded = false;
        Some(Arc::new(state))
    });
    owner
}

/// Returns the explicitly bound owner of the device catalog cache.
fn catalogStorage() -> Arc<dyn operit_host_api::RuntimeStorageHost> {
    STATE.load().as_ref().and_then(|state| state.storageHost.clone())
        .expect("Model catalog storage owner must be bound before disk access")
}

/// Loads the bundled snapshot and any complete device download on first use, without HTTP.
pub(crate) fn currentCatalog() -> Option<Arc<ModelsDevCatalog>> {
    if let Some(state) = STATE.load().as_ref().filter(|state| state.loaded) {
        return state.catalog.clone();
    }
    let mut catalog = None;
    let mut loadError = None;
    STATE.rcu(|current| {
        loadError = None;
        if let Some(state) = current.as_ref().filter(|state| state.loaded) {
            catalog = state.catalog.clone();
            return current.clone();
        }
        let mut state = current.as_deref().cloned().unwrap_or_default();
        if state.storageHost.is_some() { loadError = loadStoredCatalog(&mut state); }
        state.catalog.get_or_insert_with(|| Arc::new(bundledCatalog()));
        state.loaded = true;
        catalog = state.catalog.clone();
        Some(Arc::new(state))
    });
    if let Some(error) = loadError {
        AppLogger::w(LOG_TAG, &format!("stored models.dev catalog unreadable: {error}"));
    }
    catalog
}

/// Returns the active catalog immediately, even while a background download is in flight.
pub(crate) fn requireCatalog() -> Result<Arc<ModelsDevCatalog>, String> {
    Ok(currentCatalog().expect("the bundled model catalog is always available"))
}

/// Decodes the validated snapshot shipped with this runtime, never persisting it as a download.
fn bundledCatalog() -> ModelsDevCatalog {
    ModelsDevCatalog::parseBundle(flate2::read::GzDecoder::new(BUNDLED_CATALOG))
        .expect("index bundled models.dev catalog")
}

/// Reports when the catalog in use was downloaded and why the last download failed.
pub(crate) fn catalogStatus() -> ModelCatalogStatus {
    currentCatalog();
    let state = STATE.load_full().expect("catalog has been loaded");
    ModelCatalogStatus {
        updatedAt: state.updatedAt,
        lastError: state.lastError.clone(),
    }
}

/// Downloads the catalog now and reports the result.
pub(crate) async fn refreshCatalog() -> ModelCatalogStatus {
    {
        let _download = DOWNLOAD.lock().await;
        downloadCatalog().await;
    }
    catalogStatus()
}

/// Downloads the catalog when the copy on this device is missing or over a day old.
pub(crate) async fn refreshCatalogIfStale() {
    if !needsDownload() {
        return;
    }
    let _download = DOWNLOAD.lock().await;
    // Another caller may have downloaded it while this one waited.
    if needsDownload() {
        downloadCatalog().await;
    }
}

/// Looks at the catalog's age now and every hour after, for as long as the process runs.
pub(crate) fn startKeepingFresh(storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>) {
    bindCatalogStorage(storageHost);
    if KEEPING_FRESH.swap(true, Ordering::SeqCst) {
        return;
    }
    scheduleCatalogRefresh();
}

/// Queues a catalog refresh without waiting on the scheduler thread.
fn scheduleCatalogRefresh() {
    let scheduled = defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask("model-catalog-refresh", Box::new(|| Box::pin(checkAndReschedule())));
    if let Err(error) = scheduled {
        AppLogger::e(
            LOG_TAG,
            &format!("model catalog check not scheduled: {error}"),
        );
    }
}

/// Downloads a stale catalog, then schedules the next look.
async fn checkAndReschedule() {
    refreshCatalogIfStale().await;
    let scheduled = defaultHostRuntimeTaskSchedulerHost().scheduleDelayedHostRuntimeTask(
        "model-catalog-refresh",
        CHECK_EVERY_MS,
        Box::new(scheduleCatalogRefresh),
    );
    if let Err(error) = scheduled {
        AppLogger::e(
            LOG_TAG,
            &format!("model catalog check not scheduled: {error}"),
        );
    }
}

/// Returns whether the catalog is missing or stale and no download failed in the last half hour.
fn needsDownload() -> bool {
    currentCatalog();
    let state = STATE.load_full().expect("catalog has been loaded");
    let now = currentTimeMillis();
    if state
        .lastFailureAt
        .is_some_and(|failedAt| now - failedAt < RETRY_AFTER_MS)
    {
        return false;
    }
    state
        .updatedAt
        .map_or(true, |updatedAt| now - updatedAt > STALE_AFTER_MS)
}

/// Downloads both catalogs, stores them and puts them in use; a failure keeps the copy in use.
async fn downloadCatalog() {
    currentCatalog();
    let downloaded = fetchCatalog().await.and_then(|(catalog, providerCatalog, labCatalog)| {
        let updatedAt = currentTimeMillis();
        storeCatalog(&providerCatalog, &labCatalog, updatedAt)?;
        Ok((catalog, updatedAt))
    });
    let downloaded = downloaded.map(|(catalog, time)| (Arc::new(catalog), time));
    let failureAt = currentTimeMillis();
    STATE.rcu(|current| {
        let mut state = current.as_deref().cloned().unwrap_or_default();
        match &downloaded {
            Ok((catalog, updatedAt)) => {
                state.catalog = Some(catalog.clone());
                state.updatedAt = Some(*updatedAt);
                state.lastError = None;
                state.lastFailureAt = None;
                state.loaded = true;
            }
            Err(error) => {
                state.lastError = Some(error.clone());
                state.lastFailureAt = Some(failureAt);
            }
        }
        Some(Arc::new(state))
    });
    match downloaded {
        Ok(_) => AppLogger::i(LOG_TAG, "models.dev catalog downloaded"),
        Err(error) => AppLogger::w(LOG_TAG, &format!("models.dev catalog download failed: {error}")),
    };
}

/// Downloads and indexes both catalogs, returning the index and the bytes to store.
async fn fetchCatalog() -> Result<(ModelsDevCatalog, Vec<u8>, Vec<u8>), String> {
    let providerCatalog = download(PROVIDER_CATALOG_URL).await?;
    let labCatalog = download(LAB_CATALOG_URL).await?;
    let catalog = ModelsDevCatalog::parse(&providerCatalog, &labCatalog)?;
    Ok((catalog, providerCatalog, labCatalog))
}

/// Loads one catalog file through the runtime HTTP host.
async fn download(url: &str) -> Result<Vec<u8>, String> {
    let response = defaultHttpHost()
        .executeHttpRequest(HttpRequestData {
            tlsProfile: None,
            url: url.to_string(),
            method: "GET".to_string(),
            headers: vec![("User-Agent".to_string(), "Operit".to_string())],
            body: Vec::new(),
            formFields: Vec::new(),
            fileParts: Vec::new(),
            connectTimeoutSeconds: 15,
            readTimeoutSeconds: 60,
            followRedirects: true,
            ignoreSsl: false,
            proxyHost: String::new(),
            proxyPort: 0,
        }).await
        .map_err(|error| format!("{url}: {error}"))?;
    if !(200..300).contains(&response.statusCode) {
        return Err(format!("{url}: HTTP {}", response.statusCode));
    }
    Ok(response.body)
}

/// Stores both catalogs and then the stamp that dates them.
fn storeCatalog(providerCatalog: &[u8], labCatalog: &[u8], updatedAt: i64) -> Result<(), String> {
    let storage = catalogStorage();
    let stampPath = cachePath(STAMP_FILE);
    if storage.exists(&stampPath).map_err(|error| error.message)? {
        storage
            .delete(&stampPath, false)
            .map_err(|error| error.message)?;
    }
    storage
        .writeBytes(&cachePath(PROVIDER_CATALOG_FILE), providerCatalog)
        .map_err(|error| error.message)?;
    storage
        .writeBytes(&cachePath(LAB_CATALOG_FILE), labCatalog)
        .map_err(|error| error.message)?;
    let stamp = serde_json::to_vec(&serde_json::json!({ "updatedAt": updatedAt }))
        .map_err(|error| error.to_string())?;
    storage
        .writeBytes(&stampPath, &stamp)
        .map_err(|error| error.message)
}

/// Replaces the bundled snapshot only with a complete, valid device download.
fn loadStoredCatalog(state: &mut CatalogState) -> Option<String> {
    let storage = state
        .storageHost
        .clone()
        .expect("Model catalog storage owner must be bound before disk access");
    let stampPath = cachePath(STAMP_FILE);
    let stored = storage
        .exists(&stampPath)
        .map_err(|error| error.message)
        .and_then(|exists| {
            if !exists {
                return Ok(None);
            }
            let stamp: serde_json::Value = serde_json::from_slice(
                &storage
                    .readBytes(&stampPath)
                    .map_err(|error| error.message)?,
            )
            .map_err(|error| format!("{STAMP_FILE}: {error}"))?;
            let updatedAt = stamp
                .get("updatedAt")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| format!("{STAMP_FILE} has no download time"))?;
            let providerCatalog = storage
                .readBytes(&cachePath(PROVIDER_CATALOG_FILE))
                .map_err(|error| error.message)?;
            let labCatalog = storage
                .readBytes(&cachePath(LAB_CATALOG_FILE))
                .map_err(|error| error.message)?;
            let catalog = ModelsDevCatalog::parse(&providerCatalog, &labCatalog)?;
            Ok(Some((catalog, updatedAt)))
        });
    match stored {
        Ok(Some((catalog, updatedAt))) => {
            state.catalog = Some(Arc::new(catalog));
            state.updatedAt = Some(updatedAt);
            None
        }
        Ok(None) => None,
        Err(error) => {
            state.lastError = Some(error.clone());
            Some(error)
        }
    }
}

/// Addresses a catalog file within node-local runtime storage.
fn cachePath(fileName: &str) -> String {
    format!("{RUNTIME_MODELS_DEV_CACHE_DIR_PATH}/{fileName}")
}
