use crate::sqliteParams;
use crate::CoreNodeIdentityStore::CoreNodeIdentityStore;
use std::collections::BTreeMap;
use std::sync::Arc;
use operit_host_api::{RuntimeStorageHost, RuntimeSqliteHost};
use crate::SqliteStore::{SqliteRow, SqliteRowGet, SqliteStoreError, SqliteTransaction};
use crate::SyncOperationStore::{
    NewSyncOperation, SyncOperation, SyncOperationSemantics, SyncOperationStore,
};
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::AppDatabase::AppDatabase;
use operit_model::FunctionType::FunctionType;
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_model::ProviderQuota::{UsageRequestStatus, UsageResetScope};

pub const USAGE_SYNC_DOMAIN: &str = "usage";
pub const USAGE_SYNC_ENTITY_TYPE: &str = "request_record";
pub const USAGE_RESET_ENTITY_TYPE: &str = "reset_watermark";

/// Selects the accounting row decoder and its corresponding upsert.
#[derive(Clone, Copy)]
pub enum TokenImportTable {
    Usage,
    Pricing,
}

const UPSERT_TOKEN_USAGE: &str = r#"
INSERT INTO token_usage_records (
    importKey, occurredAtMs, configId, provider, model, requestCount,
    uncachedInputTokens, cachedInputTokens, cacheWriteTokens,
    totalInputTokens, outputTokens
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
ON CONFLICT(importKey) DO UPDATE SET
    occurredAtMs = excluded.occurredAtMs,
    configId = excluded.configId,
    provider = excluded.provider,
    model = excluded.model,
    requestCount = excluded.requestCount,
    uncachedInputTokens = excluded.uncachedInputTokens,
    cachedInputTokens = excluded.cachedInputTokens,
    cacheWriteTokens = excluded.cacheWriteTokens,
    totalInputTokens = excluded.totalInputTokens,
    outputTokens = excluded.outputTokens
"#;

const UPSERT_TOKEN_PRICING: &str = r#"
INSERT INTO token_stats_models (
    configId, provider, model, billingMode, currency,
    inputPricePerMillion, cachedInputPricePerMillion,
    cacheWritePricePerMillion, outputPricePerMillion, pricePerRequest
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
ON CONFLICT(configId, provider, model) DO UPDATE SET
    billingMode = excluded.billingMode,
    currency = excluded.currency,
    inputPricePerMillion = excluded.inputPricePerMillion,
    cachedInputPricePerMillion = excluded.cachedInputPricePerMillion,
    cacheWritePricePerMillion = excluded.cacheWritePricePerMillion,
    outputPricePerMillion = excluded.outputPricePerMillion,
    pricePerRequest = excluded.pricePerRequest
"#;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_camel_case_types)]
pub enum UsageRequestSource {
    CHAT_RESPONSE,
    TOOL_RESULT_RESPONSE,
    SUMMARY_GENERATION,
    TITLE_GENERATION,
    MEMORY_ANALYSIS,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct UsageRequestRecord {
    #[serde(default)]
    pub reportedUsage: Option<ProviderUsageSnapshot>,
    pub id: String,
    pub createdAtMs: i64,
    pub providerModel: String,
    pub provider: String,
    pub modelName: String,
    pub functionType: FunctionType,
    pub source: UsageRequestSource,
    pub chatId: Option<String>,
    pub inputTokens: i64,
    pub outputTokens: i64,
    pub cachedInputTokens: i64,
    #[serde(default)]
    pub cacheWriteTokens: i64,
    #[serde(default)]
    pub reasoningTokens: i64,
    #[serde(default)]
    pub waitDurationMs: i64,
    #[serde(default)]
    pub outputDurationMs: i64,
    #[serde(default)]
    pub totalDurationMs: i64,
    #[serde(default)]
    pub status: UsageRequestStatus,
    #[serde(default)]
    pub originNodeId: String,
    #[serde(default)]
    pub providerId: String,
    #[serde(default)]
    pub keyId: String,
    #[serde(default)]
    pub keyFingerprint: String,
    #[serde(default)]
    pub estimatedCost: f64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub stream: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct UsageRequestCapture {
    #[serde(default)]
    pub reportedUsage: Option<ProviderUsageSnapshot>,
    pub providerModel: String,
    pub functionType: FunctionType,
    pub source: UsageRequestSource,
    #[serde(default)]
    pub chatId: Option<String>,
    #[serde(default)]
    pub inputTokens: i64,
    #[serde(default)]
    pub outputTokens: i64,
    #[serde(default)]
    pub cachedInputTokens: i64,
    #[serde(default)]
    pub cacheWriteTokens: i64,
    #[serde(default)]
    pub reasoningTokens: i64,
    #[serde(default)]
    pub waitDurationMs: i64,
    #[serde(default)]
    pub outputDurationMs: i64,
    #[serde(default)]
    pub totalDurationMs: i64,
    #[serde(default)]
    pub status: UsageRequestStatus,
    #[serde(default)]
    pub originNodeId: String,
    #[serde(default)]
    pub providerId: String,
    #[serde(default)]
    pub keyId: String,
    #[serde(default)]
    pub keyFingerprint: String,
    #[serde(default)]
    pub estimatedCost: f64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub stream: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
/// Stores one completed token-usage ledger entry using the OP1 accounting schema.
pub struct TokenUsageRecord {
    pub id: i64,
    pub importKey: Option<String>,
    pub occurredAtMs: Option<i64>,
    pub configId: String,
    pub provider: String,
    pub model: String,
    pub requestCount: i64,
    pub uncachedInputTokens: Option<i64>,
    pub cachedInputTokens: Option<i64>,
    pub cacheWriteTokens: Option<i64>,
    pub totalInputTokens: Option<i64>,
    pub outputTokens: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
/// Stores one configurable provider/model pricing identity from the OP1 schema.
pub struct TokenStatsModel {
    pub configId: String,
    pub provider: String,
    pub model: String,
    pub billingMode: Option<String>,
    pub currency: Option<String>,
    pub inputPricePerMillion: Option<f64>,
    pub cachedInputPricePerMillion: Option<f64>,
    pub cacheWritePricePerMillion: Option<f64>,
    pub outputPricePerMillion: Option<f64>,
    pub pricePerRequest: Option<f64>,
}

/// Compact inputs for calendar totals and model pricing in the viewer's time zone.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct UsageCalendarBucket {
    pub createdAtMs: i64,
    pub originNodeId: String,
    pub provider: String,
    pub modelName: String,
    pub currency: String,
    pub estimatedCost: f64,
    pub requestCount: i64,
    pub inputTokens: i64,
    pub outputTokens: i64,
    pub cachedInputTokens: i64,
    pub cacheWriteTokens: i64,
}

/// Additive counters for a pricing class within a model and time bucket.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct UsageReportBucket {
    pub createdAtMs: i64,
    pub provider: String,
    pub modelName: String,
    pub originNodeId: String,
    pub functionType: FunctionType,
    pub source: UsageRequestSource,
    pub currency: String,
    pub estimatedCost: f64,
    pub requestCount: i64,
    pub completedCount: i64,
    pub inputTokens: i64,
    pub outputTokens: i64,
    pub cachedInputTokens: i64,
    pub cacheWriteTokens: i64,
    pub billedWrites: i64,
    pub reasoningTokens: i64,
    pub visibleOutput: i64,
    pub speedSamples: i64,
    pub speedOutput: i64,
    pub speedDurationMs: i64,
}

/// Distinct counts and exact latency medians cannot be summed across buckets.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct UsageReport {
    pub buckets: Vec<UsageReportBucket>,
    pub uniqueChats: i64,
    pub activeSlots: Vec<i64>,
    pub medians: BTreeMap<String, i64>,
}

/// Selects the middle samples in linear time, rounding half milliseconds up.
fn usage_median(samples: &mut [i64]) -> i64 {
    let len = samples.len();
    let (left, middle, _) = samples.select_nth_unstable(len / 2);
    if len % 2 == 1 { return *middle; }
    let lower = *left.iter().max().expect("even nonempty sample");
    *middle - (*middle - lower) / 2
}

const REPORT_SCOPE: &str = "createdAtMs BETWEEN ?1 AND ?2 AND
    (?3 IS NULL OR originNodeId = ?3 OR (?4 AND originNodeId = ''))";

pub struct UsageStatisticsStore {
    storage: Arc<dyn RuntimeStorageHost>,
    sqlite: Arc<dyn RuntimeSqliteHost>,
}

impl UsageStatisticsStore {
    /// Binds accounting to the storage and database owned by one runtime.
    pub fn new(storage: Arc<dyn RuntimeStorageHost>, sqlite: Arc<dyn RuntimeSqliteHost>) -> Self {
        Self { storage, sqlite }
    }

    /// Opens only this runtime's accounting database.
    async fn database(&self) -> Result<Arc<AppDatabase>, String> {
        AppDatabase::getDatabaseWithStorage(self.sqlite.clone(), crate::RuntimeStorePaths::RuntimeStorePaths::default()).await.map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Reads all recorded provider model requests ordered by creation time.
    pub async fn getAllRequestRecords(&self) -> Result<Vec<UsageRequestRecord>, String> {
        self.getRequestRecordsInRange(i64::MIN, i64::MAX).await
    }

    /// Counts the ledger without decoding request payloads.
    #[allow(non_snake_case)]
    pub async fn getRequestRecordCount(&self) -> Result<i64, String> {
        let rows = self.database().await?.store()
            .queryRows("SELECT COUNT(*) AS total FROM usage_request_records", sqliteParams![])
            .await.map_err(|error| error.to_string())?;
        rows[0].get("total").map_err(|error| error.to_string())
    }

    /// Quarter-hour buckets preserve local midnight across modern UTC offsets.
    /// Clamp cache counters per request before summing, keeping partial rate coverage distinct.
    #[allow(non_snake_case)]
    pub async fn getUsageCalendarBuckets(&self) -> Result<Vec<UsageCalendarBucket>, String> {
        let rows = self.database().await?.store().queryRows(r#"
            WITH requests AS (
                SELECT createdAtMs, originNodeId, provider, modelName, currency, estimatedCost,
                    inputTokens, outputTokens, MIN(inputTokens, MAX(0, cachedInputTokens)) AS hits,
                    CASE WHEN TRIM(currency) = '' AND json_extract(reportedUsage, '$.cacheWriteSeparateBilling')
                         THEN MIN(MAX(0, inputTokens - MAX(0, cachedInputTokens)), MAX(0, cacheWriteTokens))
                         ELSE 0 END AS writes
                FROM usage_request_records
            )
            SELECT MIN(createdAtMs) AS firstMs, originNodeId, provider, modelName, currency,
                SUM(MAX(0.0, estimatedCost)) AS cost, COUNT(*) AS requests,
                SUM(inputTokens) AS inputs, SUM(outputTokens) AS outputs,
                SUM(hits) AS cached, SUM(writes) AS written
            FROM requests
            GROUP BY createdAtMs / 900000, originNodeId, provider, modelName, currency,
                inputTokens > hits + writes, hits > 0, outputTokens > 0
        "#, sqliteParams![]).await.map_err(|error| error.to_string())?;
        rows.into_iter().map(|row| -> Result<_, SqliteStoreError> {
            Ok(UsageCalendarBucket {
                createdAtMs: row.get("firstMs")?, originNodeId: row.get("originNodeId")?,
                provider: row.get("provider")?, modelName: row.get("modelName")?,
                currency: row.get("currency")?, estimatedCost: row.get("cost")?,
                requestCount: row.get("requests")?, inputTokens: row.get("inputs")?,
                outputTokens: row.get("outputs")?, cachedInputTokens: row.get("cached")?,
                cacheWriteTokens: row.get("written")?,
            })
        }).collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())
    }

    /// A zero interval requests overview dimensions. Plots group only by time, model and pricing.
    #[allow(non_snake_case)]
    pub async fn getUsageReport(&self, startMs: i64, endMs: i64, nodeId: Option<String>,
        includeLocal: bool, bucketMs: i64, hiddenModels: Vec<String>) -> Result<UsageReport, String> {
        let db = self.database().await?;
        let scope = sqliteParams![startMs, endMs, nodeId, includeLocal];
        let overview = bucketMs == 0;
        let (uniqueChats, activeSlots) = if overview {
            let sql = format!("SELECT COUNT(DISTINCT NULLIF(TRIM(chatId), '')) AS chats,
                json_group_array(DISTINCT createdAtMs / 900000) AS slots
                FROM usage_request_records WHERE {REPORT_SCOPE}");
            let rows = db.store().queryRows(&sql, scope.clone()).await.map_err(|e| e.to_string())?;
            let slots: String = rows[0].get("slots").map_err(|e| e.to_string())?;
            (rows[0].get("chats").map_err(|e| e.to_string())?,
             serde_json::from_str(&slots).map_err(|e| e.to_string())?)
        } else { (0, Vec::new()) };
        let dimensions = if overview { "originNodeId, functionType, source" } else { "createdAtMs / ?5" };
        let sql = format!(r#"
            WITH scoped AS (
                SELECT createdAtMs, provider, modelName, originNodeId, functionType, source,
                    currency, estimatedCost, status, inputTokens, outputTokens, reasoningTokens,
                    cacheWriteTokens, outputDurationMs, waitDurationMs,
                    MIN(inputTokens, MAX(0, cachedInputTokens)) AS hits,
                    CASE WHEN cacheWriteTokens > 0 AND json_extract(reportedUsage, '$.cacheWriteSeparateBilling')
                        THEN MIN(MAX(0, inputTokens - MAX(0, cachedInputTokens)), cacheWriteTokens)
                        ELSE 0 END AS writes,
                    stream AND outputDurationMs >= 100 AND outputTokens > 0 AS eligible
                FROM usage_request_records WHERE {REPORT_SCOPE}
            )
            SELECT MIN(createdAtMs) AS firstMs, provider, modelName, originNodeId, functionType, source,
                currency, SUM(estimatedCost) AS cost, COUNT(*) AS requests, SUM(status = 'COMPLETED') AS completed,
                SUM(inputTokens) AS inputs, SUM(outputTokens) AS outputs, SUM(hits) AS cached,
                SUM(cacheWriteTokens) AS written, SUM(writes) AS billed, SUM(reasoningTokens) AS reasoning,
                SUM(MAX(0, outputTokens - reasoningTokens)) AS visible, SUM(eligible) AS samples,
                SUM(eligible * outputTokens) AS speedOutput, SUM(eligible * outputDurationMs) AS duration,
                json_group_array(waitDurationMs) FILTER (WHERE waitDurationMs > 0) AS waits
            FROM scoped GROUP BY {dimensions}, provider, modelName, currency,
                inputTokens > hits + writes, hits > 0, outputTokens > 0, inputTokens > hits
        "#);
        let mut params = scope;
        if !overview { params.extend(sqliteParams![bucketMs]); }
        let rows = db.store().queryRows(&sql, params).await.map_err(|e| e.to_string())?;
        let mut waits = BTreeMap::<String, Vec<i64>>::new();
        let buckets = rows.into_iter().map(|row| -> Result<_, SqliteStoreError> {
            let provider: String = row.get("provider")?;
            let model: String = row.get("modelName")?;
            let node: String = row.get("originNodeId")?;
            let function: String = row.get("functionType")?;
            let source: String = row.get("source")?;
            let key = format!("{}:{provider}{model}", provider.encode_utf16().count());
            if !hiddenModels.contains(&key) {
                let json: String = row.get("waits")?;
                let values: Vec<i64> = serde_json::from_str(&json).map_err(|e| SqliteStoreError::Message(e.to_string()))?;
                if !values.is_empty() {
                    waits.entry("total".into()).or_default().extend_from_slice(&values);
                    if overview {
                        for k in [format!("model:{provider}:{model}"), format!("device:{node}"),
                                  format!("function:{function}"), format!("source:{source}")] {
                            waits.entry(k).or_default().extend_from_slice(&values);
                        }
                    }
                }
            }
            Ok(UsageReportBucket {
                createdAtMs: row.get("firstMs")?, provider, modelName: model, originNodeId: node,
                functionType: parseFunctionType(&function)?, source: parseUsageRequestSource(&source)?,
                currency: row.get("currency")?, estimatedCost: row.get("cost")?,
                requestCount: row.get("requests")?, completedCount: row.get("completed")?,
                inputTokens: row.get("inputs")?, outputTokens: row.get("outputs")?, cachedInputTokens: row.get("cached")?,
                cacheWriteTokens: row.get("written")?, billedWrites: row.get("billed")?,
                reasoningTokens: row.get("reasoning")?, visibleOutput: row.get("visible")?,
                speedSamples: row.get("samples")?, speedOutput: row.get("speedOutput")?, speedDurationMs: row.get("duration")?,
            })
        }).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        let medians = waits.into_iter().map(|(k, mut v)| (k, usage_median(&mut v))).collect();
        Ok(UsageReport { buckets, uniqueChats, activeSlots, medians })
    }

    /// Limits log rows before decoding telemetry. Export explicitly requests every matching row.
    #[allow(non_snake_case)]
    pub async fn getUsageDetails(&self, startMs: i64, endMs: i64, nodeId: Option<String>,
        includeLocal: bool, filter: String) -> Result<Vec<UsageRequestRecord>, String> {
        let clause = match filter.as_str() {
            "recent" => "ORDER BY createdAtMs DESC LIMIT 60",
            "issues" => "AND status != 'COMPLETED' ORDER BY createdAtMs DESC LIMIT 60",
            "reasoning" => "AND reasoningTokens > 0 ORDER BY createdAtMs DESC LIMIT 60",
            "peakTokens" => "ORDER BY inputTokens + outputTokens DESC LIMIT 60",
            "export" => "ORDER BY createdAtMs ASC, id ASC",
            _ => return Err("Unknown usage detail filter".into()),
        };
        let sql = format!("SELECT * FROM usage_request_records WHERE {REPORT_SCOPE} {clause}");
        self.database().await?.store().queryRows(&sql, sqliteParams![startMs, endMs, nodeId, includeLocal])
            .await.map_err(|e| e.to_string())?.into_iter()
            .map(|row| mapUsageRequestRecord(&row).map_err(|e| e.to_string())).collect()
    }

    /// Reads the inclusive report window using the creation time index.
    #[allow(non_snake_case)]
    pub async fn getRequestRecordsInRange(&self, startMs: i64, endMs: i64) -> Result<Vec<UsageRequestRecord>, String> {
        let database = self.database().await?;
        database
            .store()
            .queryRows(
                r#"
                SELECT id, createdAtMs, providerModel, provider, modelName,
                    functionType, source, chatId, inputTokens, outputTokens,
                    cachedInputTokens, cacheWriteTokens, reasoningTokens,
                    waitDurationMs, outputDurationMs, totalDurationMs, status,
                    originNodeId, providerId, keyId, keyFingerprint,
                    estimatedCost, currency, stream, reportedUsage
                FROM usage_request_records
                WHERE createdAtMs BETWEEN ?1 AND ?2
                ORDER BY createdAtMs ASC, id ASC
                "#,
                sqliteParams![startMs, endMs],
            ).await
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|row| mapUsageRequestRecord(&row).map_err(|error| error.to_string()))
            .collect()
    }

    #[allow(non_snake_case)]
    /// Reads one chat's recorded requests using exact chat identity and chronological order.
    pub async fn getRequestRecordsByChat(&self, chatId: &str) -> Result<Vec<UsageRequestRecord>, String> {
        let database = self.database().await?;
        database
            .store()
            .queryRows(
                r#"
                SELECT id, createdAtMs, providerModel, provider, modelName,
                    functionType, source, chatId, inputTokens, outputTokens,
                    cachedInputTokens, cacheWriteTokens, reasoningTokens,
                    waitDurationMs, outputDurationMs, totalDurationMs, status,
                    originNodeId, providerId, keyId, keyFingerprint,
                    estimatedCost, currency, stream, reportedUsage
                FROM usage_request_records
                WHERE chatId = ?1
                ORDER BY createdAtMs ASC, id ASC
                "#,
                sqliteParams![chatId],
            ).await
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|row| mapUsageRequestRecord(&row).map_err(|error| error.to_string()))
            .collect()
    }

    #[allow(non_snake_case)]
    /// Clears usage statistics either only for this device's local ledger or across the Space.
    pub async fn clearUsageStatistics(&self, scope: UsageResetScope) -> Result<(), String> {
        let database = self.database().await?;
        match scope {
            UsageResetScope::LOCAL_ONLY => {
                let localNodeId = CoreNodeIdentityStore::new(self.storage.clone()).identity()?.nodeId;
                database
                    .store()
                    .transaction(|transaction| {
                        transaction.execute(
                            "DELETE FROM usage_request_records WHERE originNodeId = '' OR originNodeId = ?1",
                            sqliteParams![localNodeId],
                        )?;
                        transaction.execute("DELETE FROM token_usage_records", sqliteParams![])?;
                        Ok(())
                    }).await
                    .map_err(|error| error.to_string())?;
            }
            UsageResetScope::ALL_DEVICES_IN_SPACE => {
                let beforeMs = currentTimeMillis();
                applyUsageReset(&database, beforeMs).await?;
                publishUsageResetOperation(self.storage.clone(), &database, beforeMs).await?;
            }
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Reads every OP1-compatible token ledger entry in chronological order.
    pub async fn getAllTokenUsageRecords(&self) -> Result<Vec<TokenUsageRecord>, String> {
        let database = self.database().await?;
        database
            .store()
            .queryRows(
                r#"
                SELECT id, importKey, occurredAtMs, configId, provider, model,
                    requestCount, uncachedInputTokens, cachedInputTokens,
                    cacheWriteTokens, totalInputTokens, outputTokens
                FROM token_usage_records
                ORDER BY occurredAtMs IS NULL ASC, occurredAtMs ASC, id ASC
                "#,
                sqliteParams![],
            ).await
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|row| mapTokenUsageRecord(&row).map_err(|error| error.to_string()))
            .collect()
    }

    #[allow(non_snake_case)]
    /// Reads every configured provider/model pricing identity.
    pub async fn getAllTokenStatsModels(&self) -> Result<Vec<TokenStatsModel>, String> {
        let database = self.database().await?;
        database
            .store()
            .queryRows(
                r#"
                SELECT configId, provider, model, billingMode, currency,
                    inputPricePerMillion, cachedInputPricePerMillion,
                    cacheWritePricePerMillion, outputPricePerMillion, pricePerRequest
                FROM token_stats_models
                ORDER BY provider ASC, model ASC, configId ASC
                "#,
                sqliteParams![],
            ).await
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|row| mapTokenStatsModel(&row).map_err(|error| error.to_string()))
            .collect()
    }

    /// Writes one bounded source page without reading generated row IDs back from SQLite.
    pub async fn importTokenPage(
        &self,
        table: TokenImportTable,
        rows: &[SqliteRow],
        first: usize,
        issues: &mut Vec<String>,
    ) -> Result<i32, String> {
        let (sql, section) = match table {
            TokenImportTable::Usage => (UPSERT_TOKEN_USAGE, "usage"),
            TokenImportTable::Pricing => (UPSERT_TOKEN_PRICING, "pricing"),
        };
        self.database().await?.store().transaction(|tx| {
            let mut written = 0;
            for (offset, row) in rows.iter().enumerate() {
                let params = match table {
                    TokenImportTable::Usage => mapTokenUsageRecord(row).map(|usage| usage.params()),
                    TokenImportTable::Pricing => mapTokenStatsModel(row).map(|model| model.params()),
                };
                let params = match params {
                    Ok(params) => params,
                    Err(error) => {
                        issues.push(format!("statistics/{section}/{}: {error}", first + offset));
                        continue;
                    }
                };
                // SQLite can end the transaction on a write failure. Never issue another statement.
                tx.execute(sql, params)?;
                written += 1;
            }
            Ok(written)
        }).await.map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Inserts one OP1-compatible token ledger entry and returns its stored row.
    pub async fn recordTokenUsage(
        &self,
        importKey: Option<String>,
        occurredAtMs: Option<i64>,
        configId: String,
        provider: String,
        model: String,
        requestCount: i64,
        uncachedInputTokens: Option<i64>,
        cachedInputTokens: Option<i64>,
        cacheWriteTokens: Option<i64>,
        totalInputTokens: Option<i64>,
        outputTokens: Option<i64>,
    ) -> Result<TokenUsageRecord, String> {
        let database = self.database().await?;
        let id = database.store().transaction(|tx| {
            tx.execute(
                UPSERT_TOKEN_USAGE,
                sqliteParams![
                    importKey,
                    occurredAtMs,
                    configId,
                    provider,
                    model,
                    requestCount,
                    uncachedInputTokens,
                    cachedInputTokens,
                    cacheWriteTokens,
                    totalInputTokens,
                    outputTokens,
                ],
            )?;
            match importKey.as_ref() {
                Some(importKey) => tx.queryOne(
                    "SELECT id FROM token_usage_records WHERE importKey = ?1",
                    sqliteParams![importKey],
                )?
                    .ok_or_else(|| SqliteStoreError::Message("token usage upsert did not return its row".into()))?
                    .get::<usize, i64>(0),
                None => tx.lastInsertRowId(),
            }
        }).await.map_err(|error| error.to_string())?;
        Ok(TokenUsageRecord {
            id,
            importKey,
            occurredAtMs,
            configId,
            provider,
            model,
            requestCount,
            uncachedInputTokens,
            cachedInputTokens,
            cacheWriteTokens,
            totalInputTokens,
            outputTokens,
        })
    }

    #[allow(non_snake_case)]
    /// Upserts one provider/model pricing identity.
    pub async fn upsertTokenStatsModel(&self, model: TokenStatsModel) -> Result<(), String> {
        let database = self.database().await?;
        database
            .store()
            .execute(
                UPSERT_TOKEN_PRICING,
                model.params(),
            ).await
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Records token usage for one provider model request attributed to its provider configuration.
    pub async fn recordProviderModelRequest(
        &self,
        providerId: String,
        providerModel: String,
        functionType: FunctionType,
        source: UsageRequestSource,
        chatId: Option<String>,
        inputTokens: i64,
        outputTokens: i64,
        cachedInputTokens: i64,
    ) -> Result<UsageRequestRecord, String> {
        self.recordProviderModelRequestDetailed(UsageRequestCapture {
            reportedUsage: Some(ProviderUsageSnapshot {
                totalInputTokens: Some(inputTokens.max(0)),
                uncachedInputTokens: Some(inputTokens.saturating_sub(cachedInputTokens).max(0)),
                cachedInputTokens: Some(cachedInputTokens.max(0)),
                outputTokens: Some(outputTokens.max(0)),
                reasoningIncludedInOutput: true,
                ..Default::default()
            }),
            providerModel,
            functionType,
            source,
            chatId,
            inputTokens,
            outputTokens,
            cachedInputTokens,
            cacheWriteTokens: 0,
            reasoningTokens: 0,
            waitDurationMs: 0,
            outputDurationMs: 0,
            totalDurationMs: 0,
            status: UsageRequestStatus::COMPLETED,
            originNodeId: String::new(),
            providerId,
            keyId: String::new(),
            keyFingerprint: String::new(),
            estimatedCost: 0.0,
            currency: String::new(),
            stream: false,
        }).await
    }

    #[allow(non_snake_case)]
    /// Persists one complete usage telemetry record locally and publishes it for Space sync.
    pub async fn recordProviderModelRequestDetailed(
        &self,
        capture: UsageRequestCapture,
    ) -> Result<UsageRequestRecord, String> {
        let (provider, modelName) = splitProviderModel(&capture.providerModel)?;
        let originNodeId = if capture.originNodeId.trim().is_empty() {
            CoreNodeIdentityStore::new(self.storage.clone()).identity()?.nodeId
        } else {
            capture.originNodeId.trim().to_string()
        };
        let usage = capture.reportedUsage.as_ref();
        let inputTokens = usage.and_then(|usage| usage.totalInputTokens).unwrap_or(0);
        let cachedInputTokens = usage.and_then(|usage| usage.cachedInputTokens).unwrap_or(0);
        let outputTokens = usage.and_then(ProviderUsageSnapshot::billed_output_tokens).unwrap_or(0);
        let cacheWriteTokens = usage.and_then(|usage| usage.cacheWriteTokens).unwrap_or(0);
        let reasoningTokens = usage.and_then(|usage| usage.reasoningTokens).unwrap_or(0);
        let record = UsageRequestRecord {
            reportedUsage: capture.reportedUsage,
            id: Uuid::new_v4().to_string(),
            createdAtMs: currentTimeMillis(),
            providerModel: capture.providerModel,
            provider,
            modelName,
            functionType: capture.functionType,
            source: capture.source,
            chatId: capture.chatId,
            inputTokens,
            outputTokens,
            cachedInputTokens,
            cacheWriteTokens,
            reasoningTokens,
            waitDurationMs: capture.waitDurationMs.max(0),
            outputDurationMs: capture.outputDurationMs.max(0),
            totalDurationMs: capture.totalDurationMs.max(0),
            status: capture.status,
            originNodeId,
            providerId: capture.providerId,
            keyId: capture.keyId,
            keyFingerprint: capture.keyFingerprint,
            estimatedCost: if capture.estimatedCost.is_finite() {
                capture.estimatedCost.max(0.0)
            } else {
                0.0
            },
            currency: capture.currency,
            stream: capture.stream,
        };
        let database = self.database().await?;
        insertOrReplaceRequestRecord(&database, &record, true).await?;
        publishUsageUpsertOperation(self.storage.clone(), &database, &record).await?;
        Ok(record)
    }
}

/// Writes telemetry and its optional local ledger row under the same reset boundary.
#[allow(non_snake_case)]
async fn insertOrReplaceRequestRecord(
    database: &AppDatabase,
    record: &UsageRequestRecord,
    includeLedger: bool,
) -> Result<(), String> {
    database.store().transaction(|tx| {
        let watermark = usageWatermark(tx)?;
        writeRequestRecord(tx, record, includeLedger, watermark)
    }).await.map_err(|error| error.to_string())
}

/// Read the reset boundary in the same transaction as the records it governs.
fn usageWatermark(tx: &mut SqliteTransaction<'_>) -> Result<Option<i64>, SqliteStoreError> {
    tx.queryOne("SELECT beforeMs FROM usage_reset_watermark WHERE id = 1", vec![])?
        .map(|row| row.get("beforeMs")).transpose()
}

/// Only a local request creates a token ledger entry, even when a whole peer page is imported.
fn writeRequestRecord(transaction: &mut SqliteTransaction<'_>, record: &UsageRequestRecord,
    includeLedger: bool, watermark: Option<i64>) -> Result<(), SqliteStoreError> {
    if watermark.is_some_and(|before| record.createdAtMs <= before) { return Ok(()); }
    transaction.execute(
        r#"
        INSERT OR REPLACE INTO usage_request_records (
            id, createdAtMs, providerModel, provider, modelName,
            functionType, source, chatId, inputTokens, outputTokens,
            cachedInputTokens, cacheWriteTokens, reasoningTokens,
            waitDurationMs, outputDurationMs, totalDurationMs, status,
            originNodeId, providerId, keyId, keyFingerprint,
            estimatedCost, currency, stream, reportedUsage
        )
        VALUES (
            ?1, ?2, ?3, ?4, ?5,
            ?6, ?7, ?8, ?9, ?10,
            ?11, ?12, ?13,
            ?14, ?15, ?16, ?17,
            ?18, ?19, ?20, ?21,
            ?22, ?23, ?24, ?25
        )
        "#,
        sqliteParams![
            record.id.clone(),
            record.createdAtMs,
            record.providerModel.clone(),
            record.provider.clone(),
            record.modelName.clone(),
            functionTypeName(&record.functionType),
            usageRequestSourceName(&record.source),
            record.chatId.clone(),
            record.inputTokens,
            record.outputTokens,
            record.cachedInputTokens,
            record.cacheWriteTokens,
            record.reasoningTokens,
            record.waitDurationMs,
            record.outputDurationMs,
            record.totalDurationMs,
            usageRequestStatusName(&record.status),
            record.originNodeId.clone(),
            record.providerId.clone(),
            record.keyId.clone(),
            record.keyFingerprint.clone(),
            record.estimatedCost,
            record.currency.clone(),
            if record.stream { 1i64 } else { 0i64 },
            record.reportedUsage.as_ref().map(serde_json::to_string).transpose()
                .map_err(|error| SqliteStoreError::Message(error.to_string()))?,
        ],
    )?;
    if let Some(usage) = record.reportedUsage.as_ref().filter(|usage| includeLedger && usage.has_known_fields()) {
        transaction.execute(
            "INSERT INTO token_usage_records (occurredAtMs, configId, provider, model, requestCount, uncachedInputTokens, cachedInputTokens, cacheWriteTokens, totalInputTokens, outputTokens) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7, ?8, ?9)",
            sqliteParams![record.createdAtMs, record.providerId.clone(), record.provider.clone(), record.modelName.clone(),
                usage.uncachedInputTokens, usage.cachedInputTokens,
                usage.billed_cache_write_tokens(), usage.totalInputTokens, usage.billed_output_tokens()],
        )?;
    }
    Ok(())
}

#[allow(non_snake_case)]
fn usageSyncContext(storage: Arc<dyn RuntimeStorageHost>) -> Result<(SyncOperationStore, String), String> {
    let nodeId = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
    Ok((SyncOperationStore::new(storage, RUNTIME_SYNC_DIR_PATH), nodeId))
}

#[allow(non_snake_case)]
async fn publishUsageUpsertOperation(
    storage: Arc<dyn RuntimeStorageHost>,
    database: &AppDatabase,
    record: &UsageRequestRecord,
) -> Result<(), String> {
    let (syncStore, nodeId) = usageSyncContext(storage)?;
    let payload = serde_json::to_value(record).map_err(|error| error.to_string())?;
    syncStore
        .appendLocalOperation(
            &nodeId,
            NewSyncOperation {
                domain: USAGE_SYNC_DOMAIN.to_string(),
                entityType: USAGE_SYNC_ENTITY_TYPE.to_string(),
                entityId: record.id.clone(),
                operation: "upsert".to_string(),
                semantics: SyncOperationSemantics::EntityState,
                payload,
            },
        ).await
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[allow(non_snake_case)]
async fn publishUsageResetOperation(storage: Arc<dyn RuntimeStorageHost>, database: &AppDatabase, beforeMs: i64) -> Result<(), String> {
    let (syncStore, nodeId) = usageSyncContext(storage)?;
    syncStore
        .appendLocalOperation(
            &nodeId,
            NewSyncOperation {
                domain: USAGE_SYNC_DOMAIN.to_string(),
                entityType: USAGE_RESET_ENTITY_TYPE.to_string(),
                entityId: format!("reset-{beforeMs}-{}", Uuid::new_v4()),
                operation: "delete_before".to_string(),
                semantics: SyncOperationSemantics::EntityState,
                payload: serde_json::json!({ "beforeMs": beforeMs }),
            },
        ).await
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Advances the deletion boundary and removes its covered rows in one transaction.
async fn applyUsageReset(database: &AppDatabase, beforeMs: i64) -> Result<(), String> {
    database.store().transaction(|transaction| {
        transaction.execute("INSERT INTO usage_reset_watermark (id, beforeMs) VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET beforeMs = MAX(beforeMs, excluded.beforeMs)", sqliteParams![beforeMs])?;
        transaction.execute("DELETE FROM usage_request_records WHERE createdAtMs <= (SELECT beforeMs FROM usage_reset_watermark WHERE id = 1)", sqliteParams![])?;
        transaction.execute("DELETE FROM token_usage_records WHERE occurredAtMs <= (SELECT beforeMs FROM usage_reset_watermark WHERE id = 1)", sqliteParams![])?;
        Ok(())
    }).await.map_err(|error| error.to_string())
}

/// Request rows have independent version keys but share one database and reset watermark.
pub fn isUsageRequest(op: &SyncOperation) -> bool {
    op.domain == USAGE_SYNC_DOMAIN && op.entityType == USAGE_SYNC_ENTITY_TYPE
}

/// Apply a page of requests in one transaction. Malformed records block only their own entity.
/// A failed database commit leaves the entire batch unacknowledged for idempotent replay.
pub async fn applySyncedUsageRequests(database: &AppDatabase, journal: &SyncOperationStore,
    requests: Vec<SyncOperation>) -> Result<BTreeMap<String, Result<(), String>>, String> {
    if !requests.iter().all(isUsageRequest) { return Err("Expected usage request records".into()); }
    let requests = crate::SyncOperationStore::orderForDelivery(requests)?;
    let decisions = journal.shouldApplyOperations(&requests).await.map_err(|e| e.to_string())?;
    let mut results = BTreeMap::new();
    let mut committed = Vec::new();
    database.store().transaction(|tx| {
        // Keep the request indexes resident while applying the page after schema changes.
        tx.execute("PRAGMA main.cache_size=-32768", vec![])?;
        let watermark = usageWatermark(tx)?;
        for (op, apply) in requests.into_iter().zip(decisions) {
            let outcome = results.entry(op.entityId.clone()).or_insert(Ok(()));
            if !apply || outcome.is_err() { continue; }
            match op.operation.as_str() {
                "upsert" => match UsageRequestRecord::deserialize(&op.payload) {
                    Ok(record) if record.id == op.entityId => writeRequestRecord(tx, &record, false, watermark)?,
                    Ok(_) => { *outcome = Err("Usage request identity differs".into()); continue; }
                    Err(error) => { *outcome = Err(error.to_string()); continue; }
                },
                "delete" => { tx.execute("DELETE FROM usage_request_records WHERE id = ?1", sqliteParams![op.entityId.clone()])?; }
                name => { *outcome = Err(format!("unsupported usage request operation: {name}")); continue; }
            }
            committed.push(op);
        }
        Ok(())
    }).await.map_err(|e| e.to_string())?;
    journal.recordAppliedOperations(&committed).await.map_err(|e| e.to_string())?;
    Ok(results)
}

/// Apply a synchronized reset separately from the independent request records.
pub async fn applySyncedUsageReset(database: &AppDatabase, operation: &SyncOperation) -> Result<(), String> {
    if operation.domain != USAGE_SYNC_DOMAIN { return Err("Expected usage reset".into()); }
    match (operation.entityType.as_str(), operation.operation.as_str()) {
        (USAGE_RESET_ENTITY_TYPE, "delete_before") => {
            let beforeMs = operation
                .payload
                .get("beforeMs")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| "usage reset_watermark missing beforeMs".to_string())?;
            applyUsageReset(database, beforeMs).await
        }
        (entityType, opName) => Err(format!(
            "unsupported usage sync operation: {entityType}/{opName}"
        )),
    }
}


#[allow(non_snake_case)]
/// Maps one database row into a usage request record.
fn mapUsageRequestRecord(row: &SqliteRow) -> Result<UsageRequestRecord, SqliteStoreError> {
    let functionTypeName: String = row.get("functionType")?;
    let sourceName: String = row.get("source")?;
    let statusName: String = row.get("status")?;
    let streamInt: i64 = row.get("stream")?;
    Ok(UsageRequestRecord {
        reportedUsage: row.get::<_, Option<String>>("reportedUsage")?
            .map(|json| serde_json::from_str(&json)).transpose()
            .map_err(|error| SqliteStoreError::Message(error.to_string()))?,
        id: row.get("id")?,
        createdAtMs: row.get("createdAtMs")?,
        providerModel: row.get("providerModel")?,
        provider: row.get("provider")?,
        modelName: row.get("modelName")?,
        functionType: parseFunctionType(&functionTypeName)?,
        source: parseUsageRequestSource(&sourceName)?,
        chatId: row.get("chatId")?,
        inputTokens: row.get("inputTokens")?,
        outputTokens: row.get("outputTokens")?,
        cachedInputTokens: row.get("cachedInputTokens")?,
        cacheWriteTokens: row.get("cacheWriteTokens")?,
        reasoningTokens: row.get("reasoningTokens")?,
        waitDurationMs: row.get("waitDurationMs")?,
        outputDurationMs: row.get("outputDurationMs")?,
        totalDurationMs: row.get("totalDurationMs")?,
        status: parseUsageRequestStatus(&statusName)?,
        originNodeId: row.get("originNodeId")?,
        providerId: row.get("providerId")?,
        keyId: row.get("keyId")?,
        keyFingerprint: row.get("keyFingerprint")?,
        estimatedCost: row.get("estimatedCost")?,
        currency: row.get("currency")?,
        stream: streamInt != 0,
    })
}

#[allow(non_snake_case)]
fn usageRequestStatusName(status: &UsageRequestStatus) -> &'static str {
    match status {
        UsageRequestStatus::COMPLETED => "COMPLETED",
        UsageRequestStatus::CANCELLED => "CANCELLED",
        UsageRequestStatus::FAILED => "FAILED",
    }
}

#[allow(non_snake_case)]
fn parseUsageRequestStatus(value: &str) -> Result<UsageRequestStatus, SqliteStoreError> {
    match value {
        "COMPLETED" => Ok(UsageRequestStatus::COMPLETED),
        "CANCELLED" => Ok(UsageRequestStatus::CANCELLED),
        "FAILED" => Ok(UsageRequestStatus::FAILED),
        _ => Err(SqliteStoreError::Message(format!(
            "unknown usage request status: {value}"
        ))),
    }
}

impl TokenUsageRecord {
    /// Binds the portable accounting columns without copying a source database ID.
    fn params(&self) -> Vec<crate::SqliteStore::SqliteValue> {
        sqliteParams![
            self.importKey,
            self.occurredAtMs,
            self.configId,
            self.provider,
            self.model,
            self.requestCount,
            self.uncachedInputTokens,
            self.cachedInputTokens,
            self.cacheWriteTokens,
            self.totalInputTokens,
            self.outputTokens,
        ]
    }
}

impl TokenStatsModel {
    /// Binds the portable accounting columns without copying a source database ID.
    fn params(&self) -> Vec<crate::SqliteStore::SqliteValue> {
        sqliteParams![
            self.configId,
            self.provider,
            self.model,
            self.billingMode,
            self.currency,
            self.inputPricePerMillion,
            self.cachedInputPricePerMillion,
            self.cacheWritePricePerMillion,
            self.outputPricePerMillion,
            self.pricePerRequest,
        ]
    }
}

#[allow(non_snake_case)]
/// Maps one token ledger row while preserving nullable usage values.
fn mapTokenUsageRecord(row: &SqliteRow) -> Result<TokenUsageRecord, SqliteStoreError> {
    Ok(TokenUsageRecord {
        id: row.get("id")?,
        importKey: row.get("importKey")?,
        occurredAtMs: row.get("occurredAtMs")?,
        configId: row.get("configId")?,
        provider: row.get("provider")?,
        model: row.get("model")?,
        requestCount: row.get("requestCount")?,
        uncachedInputTokens: row.get("uncachedInputTokens")?,
        cachedInputTokens: row.get("cachedInputTokens")?,
        cacheWriteTokens: row.get("cacheWriteTokens")?,
        totalInputTokens: row.get("totalInputTokens")?,
        outputTokens: row.get("outputTokens")?,
    })
}

#[allow(non_snake_case)]
/// Maps one token pricing row into its serializable model.
fn mapTokenStatsModel(row: &SqliteRow) -> Result<TokenStatsModel, SqliteStoreError> {
    Ok(TokenStatsModel {
        configId: row.get("configId")?,
        provider: row.get("provider")?,
        model: row.get("model")?,
        billingMode: row.get("billingMode")?,
        currency: row.get("currency")?,
        inputPricePerMillion: row.get("inputPricePerMillion")?,
        cachedInputPricePerMillion: row.get("cachedInputPricePerMillion")?,
        cacheWritePricePerMillion: row.get("cacheWritePricePerMillion")?,
        outputPricePerMillion: row.get("outputPricePerMillion")?,
        pricePerRequest: row.get("pricePerRequest")?,
    })
}

#[allow(non_snake_case)]
/// Splits a provider-model identifier into its provider and model components.
fn splitProviderModel(providerModel: &str) -> Result<(String, String), String> {
    let trimmed = providerModel.trim();
    let colonIndex = trimmed
        .find(':')
        .ok_or_else(|| format!("providerModel must contain ':': {providerModel}"))?;
    let provider = trimmed[..colonIndex].trim().to_string();
    let modelName = trimmed[colonIndex + 1..].trim().to_string();
    if provider.is_empty() || modelName.is_empty() {
        return Err(format!(
            "providerModel must contain non-empty provider and model: {providerModel}"
        ));
    }
    Ok((provider, modelName))
}

#[allow(non_snake_case)]
/// Serializes a functional model role for usage storage.
fn functionTypeName(functionType: &FunctionType) -> &'static str {
    match functionType {
        FunctionType::CHAT => "CHAT",
        FunctionType::SUMMARY => "SUMMARY",
        FunctionType::TITLE_GENERATION => "TITLE_GENERATION",
        FunctionType::MEMORY => "MEMORY",
        FunctionType::UI_CONTROLLER => "UI_CONTROLLER",
        FunctionType::TRANSLATION => "TRANSLATION",
        FunctionType::GREP => "GREP",
        FunctionType::ROLE_RESPONSE_PLANNER => "ROLE_RESPONSE_PLANNER",
        FunctionType::IMAGE_RECOGNITION => "IMAGE_RECOGNITION",
        FunctionType::AUDIO_RECOGNITION => "AUDIO_RECOGNITION",
        FunctionType::VIDEO_RECOGNITION => "VIDEO_RECOGNITION",
        FunctionType::TOOL_REVIEW => "TOOL_REVIEW",
    }
}

#[allow(non_snake_case)]
/// Parses a functional model role stored with usage statistics.
fn parseFunctionType(value: &str) -> Result<FunctionType, SqliteStoreError> {
    match value {
        "CHAT" => Ok(FunctionType::CHAT),
        "SUMMARY" => Ok(FunctionType::SUMMARY),
        "TITLE_GENERATION" => Ok(FunctionType::TITLE_GENERATION),
        "MEMORY" => Ok(FunctionType::MEMORY),
        "UI_CONTROLLER" => Ok(FunctionType::UI_CONTROLLER),
        "TRANSLATION" => Ok(FunctionType::TRANSLATION),
        "GREP" => Ok(FunctionType::GREP),
        "ROLE_RESPONSE_PLANNER" => Ok(FunctionType::ROLE_RESPONSE_PLANNER),
        "IMAGE_RECOGNITION" => Ok(FunctionType::IMAGE_RECOGNITION),
        "AUDIO_RECOGNITION" => Ok(FunctionType::AUDIO_RECOGNITION),
        "VIDEO_RECOGNITION" => Ok(FunctionType::VIDEO_RECOGNITION),
        "TOOL_REVIEW" => Ok(FunctionType::TOOL_REVIEW),
        _ => Err(SqliteStoreError::Message(format!(
            "unknown usage request functionType: {value}"
        ))),
    }
}

#[allow(non_snake_case)]
/// Serializes a usage request source for storage.
fn usageRequestSourceName(source: &UsageRequestSource) -> &'static str {
    match source {
        UsageRequestSource::CHAT_RESPONSE => "CHAT_RESPONSE",
        UsageRequestSource::TOOL_RESULT_RESPONSE => "TOOL_RESULT_RESPONSE",
        UsageRequestSource::SUMMARY_GENERATION => "SUMMARY_GENERATION",
        UsageRequestSource::TITLE_GENERATION => "TITLE_GENERATION",
        UsageRequestSource::MEMORY_ANALYSIS => "MEMORY_ANALYSIS",
    }
}

#[allow(non_snake_case)]
/// Parses a stored usage request source.
fn parseUsageRequestSource(value: &str) -> Result<UsageRequestSource, SqliteStoreError> {
    match value {
        "CHAT_RESPONSE" => Ok(UsageRequestSource::CHAT_RESPONSE),
        "TOOL_RESULT_RESPONSE" => Ok(UsageRequestSource::TOOL_RESULT_RESPONSE),
        "SUMMARY_GENERATION" => Ok(UsageRequestSource::SUMMARY_GENERATION),
        "TITLE_GENERATION" => Ok(UsageRequestSource::TITLE_GENERATION),
        "MEMORY_ANALYSIS" => Ok(UsageRequestSource::MEMORY_ANALYSIS),
        _ => Err(SqliteStoreError::Message(format!(
            "unknown usage request source: {value}"
        ))),
    }
}

#[allow(non_snake_case)]
/// Reads the current host-provided time in milliseconds.
fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};

    /// Never converts live estimates into ledger entries and preserves missing server fields as NULL.
    #[tokio::test]
    async fn measured_ledger_keeps_unknown_fields_and_ignores_estimated_counters() {
        let _guard = DATABASE_MUTEX.lock().await;
        let (_paths, _db, _sync) = openTestStore("usage-reported-only").await;
        let store = UsageStatisticsStore::new(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), crate::RuntimeStorageHost::defaultRuntimeSqliteHost());
        let mut capture: UsageRequestCapture = serde_json::from_value(serde_json::json!({
            "providerModel": "OPENAI:test", "functionType": "CHAT", "source": "CHAT_RESPONSE",
            "inputTokens": 10000, "cachedInputTokens": 9999, "outputTokens": 500,
        })).unwrap();
        let unknown = store.recordProviderModelRequestDetailed(capture.clone()).await.unwrap();
        assert!(unknown.reportedUsage.is_none());
        assert_eq!(unknown.inputTokens, 0);
        assert!(store.getAllTokenUsageRecords().await.unwrap().is_empty());
        capture.reportedUsage = Some(ProviderUsageSnapshot {
            totalInputTokens: Some(100), outputTokens: Some(0),
            attemptCount: Some(3), unreportedAttemptCount: Some(2),
            reasoningIncludedInOutput: true, ..Default::default()
        });
        let reported = store.recordProviderModelRequestDetailed(capture).await.unwrap();
        assert_eq!(reported.inputTokens, 100);
        assert_eq!(reported.outputTokens, 0);
        let records = store.getAllTokenUsageRecords().await.unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].totalInputTokens, Some(100));
        assert_eq!(records[0].outputTokens, Some(0));
        assert_eq!(records[0].cachedInputTokens, None);
        assert_eq!(records[0].uncachedInputTokens, None);
        let restored = store.getAllRequestRecords().await.unwrap().into_iter()
            .find(|record| record.id == reported.id).unwrap();
        assert_eq!(restored.reportedUsage, reported.reportedUsage);
    }

    /// Verifies exact chat isolation, stable ordering, nullable scope, and request detail preservation.
    #[tokio::test]
    async fn request_records_by_chat_exclude_other_chats_and_unscoped_requests() {
        let _guard = DATABASE_MUTEX.lock().await;
        let (_paths, db, _sync) = openTestStore("usage-by-chat").await;
        let store = UsageStatisticsStore::new(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), crate::RuntimeStorageHost::defaultRuntimeSqliteHost());
        let base: UsageRequestRecord = serde_json::from_value(serde_json::json!({
            "id": "later", "createdAtMs": 20,
            "providerModel": "OPENAI:test", "provider": "OPENAI", "modelName": "test",
            "functionType": "CHAT", "source": "TOOL_RESULT_RESPONSE", "chatId": "chat-1",
            "inputTokens": 100, "outputTokens": 20, "cachedInputTokens": 40,
            "cacheWriteTokens": 7, "status": "CANCELLED",
        }))
        .unwrap();
        for (id, timestamp, chat_id) in [
            ("later", 20, Some("chat-1")),
            ("earlier-b", 10, Some("chat-1")),
            ("earlier-a", 10, Some("chat-1")),
            ("other-chat", 5, Some("chat-10")),
            ("unscoped", 1, None),
            ("quoted", 1, Some("chat' OR 1=1 --")),
        ] {
            let record = UsageRequestRecord {
                reportedUsage: None,
                id: id.into(),
                createdAtMs: timestamp,
                chatId: chat_id.map(str::to_string),
                ..base.clone()
            };
            // Synced telemetry is queried even when it has no corresponding local token ledger row.
            insertOrReplaceRequestRecord(&db, &record, false).await.unwrap();
        }
        let summary = store.getUsageReport(5, 20, None, false, 0, vec![]).await.unwrap();
        assert_eq!(summary.uniqueChats, 2);
        assert_eq!(summary.buckets.len(), 1);
        assert_eq!(summary.buckets[0].requestCount, 4);
        let plot = store.getUsageReport(5, 20, None, false, 10, vec![]).await.unwrap();
        assert_eq!(plot.buckets.len(), 3);
        assert_eq!(plot.buckets.iter().map(|b| b.inputTokens).sum::<i64>(), 400);
        let details = store.getUsageDetails(5, 20, None, false, "issues".into()).await.unwrap();
        assert_eq!(details.len(), 4);
        assert_eq!(details[0].createdAtMs, 20);
        let window = store.getRequestRecordsInRange(5, 10).await.unwrap();
        assert_eq!(window.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["other-chat", "earlier-a", "earlier-b"]);
        assert_eq!(store.getRequestRecordCount().await.unwrap(), 6);
        let calendar = store.getUsageCalendarBuckets().await.unwrap();
        assert_eq!(calendar.len(), 1);
        assert_eq!((calendar[0].requestCount, calendar[0].inputTokens), (6, 600));
        let records = store.getRequestRecordsByChat("chat-1").await.unwrap();
        assert_eq!(
            records.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            vec!["earlier-a", "earlier-b", "later"]
        );
        assert_eq!(records[2], base);
        assert_eq!(store.getRequestRecordsByChat("chat-10").await.unwrap().len(), 1);
        assert_eq!(
            store.getRequestRecordsByChat("chat' OR 1=1 --").await.unwrap()[0].id,
            "quoted"
        );
        assert!(store.getRequestRecordsByChat("missing").await.unwrap().is_empty());
        assert!(store.getRequestRecordsByChat("").await.unwrap().is_empty());
        assert_eq!(store.getAllRequestRecords().await.unwrap().len(), 6);
        assert!(store.getAllTokenUsageRecords().await.unwrap().is_empty());
        AppDatabase::closeDatabase();
    }

    /// Keeps requests for the same model joinable to each provider configuration's pricing.
    #[tokio::test]
    async fn live_token_ledger_joins_pricing_by_provider_configuration() {
        let _guard = DATABASE_MUTEX.lock().await;
        let (_paths, db, _sync) = openTestStore("usage-ledger-config-id").await;
        let store = UsageStatisticsStore::new(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), crate::RuntimeStorageHost::defaultRuntimeSqliteHost());
        for (provider_id, price) in [("config-a", 1.5), ("config-b'quoted", 3.0)] {
            store
                .upsertTokenStatsModel(TokenStatsModel {
                    configId: provider_id.to_string(),
                    provider: "OPENAI".to_string(),
                    model: "shared-model".to_string(),
                    billingMode: Some("TOKEN".to_string()),
                    currency: Some("USD".to_string()),
                    inputPricePerMillion: Some(price),
                    cachedInputPricePerMillion: None,
                    cacheWritePricePerMillion: None,
                    outputPricePerMillion: None,
                    pricePerRequest: None,
                })
                .await
                .unwrap();
            let record = store
                .recordProviderModelRequest(
                    provider_id.to_string(),
                    "OPENAI:shared-model".to_string(),
                    FunctionType::CHAT,
                    UsageRequestSource::CHAT_RESPONSE,
                    None,
                    120,
                    30,
                    40,
                )
                .await
                .unwrap();
            assert_eq!(record.providerId, provider_id);
        }
        let ledger = store.getAllTokenUsageRecords().await.unwrap();
        assert_eq!(ledger.len(), 2);
        for row in &ledger {
            assert_eq!(row.requestCount, 1);
            assert_eq!(row.uncachedInputTokens, Some(80));
            assert_eq!(row.cachedInputTokens, Some(40));
            assert_eq!(row.totalInputTokens, Some(120));
            assert_eq!(row.outputTokens, Some(30));
        }
        let joined = db
            .store()
            .queryRows(
                r#"
                SELECT usage.configId, pricing.inputPricePerMillion
                FROM token_usage_records AS usage
                JOIN token_stats_models AS pricing
                  ON usage.configId = pricing.configId
                 AND usage.provider = pricing.provider
                 AND usage.model = pricing.model
                ORDER BY usage.configId
                "#,
                sqliteParams![],
            )
            .await
            .unwrap();
        assert_eq!(joined.len(), 2);
        assert_eq!(joined[0].get::<_, String>("configId").unwrap(), "config-a");
        assert_eq!(joined[0].get::<_, f64>("inputPricePerMillion").unwrap(), 1.5);
        assert_eq!(joined[1].get::<_, String>("configId").unwrap(), "config-b'quoted");
        assert_eq!(joined[1].get::<_, f64>("inputPricePerMillion").unwrap(), 3.0);
        AppDatabase::closeDatabase();
    }

    /// Preserves detailed accounting and configuration identity across the local reset boundary.
    #[tokio::test]
    async fn detailed_usage_record_roundtrips_and_sync_watermark_clears() {
        let _guard = DATABASE_MUTEX.lock().await;
        let (_paths, db, _sync) = openTestStore("usage-store").await;
        let store = UsageStatisticsStore::new(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), crate::RuntimeStorageHost::defaultRuntimeSqliteHost());
        let recorded = store
            .recordProviderModelRequestDetailed(UsageRequestCapture {
                reportedUsage: Some(ProviderUsageSnapshot {
                    totalInputTokens: Some(1200), uncachedInputTokens: Some(360),
                    cachedInputTokens: Some(800), cacheWriteTokens: Some(40),
                    outputTokens: Some(320), reasoningTokens: Some(210),
                    reasoningIncludedInOutput: true, cacheWriteSeparateBilling: true,
                    ..Default::default()
                }),
                providerModel: "DEEPSEEK:deepseek-reasoner".to_string(),
                functionType: FunctionType::CHAT,
                source: UsageRequestSource::CHAT_RESPONSE,
                chatId: Some("chat-1".to_string()),
                inputTokens: 1200,
                outputTokens: 320,
                cachedInputTokens: 800,
                cacheWriteTokens: 40,
                reasoningTokens: 210,
                waitDurationMs: 450,
                outputDurationMs: 2000,
                totalDurationMs: 2450,
                status: UsageRequestStatus::COMPLETED,
                originNodeId: "node-alpha".to_string(),
                providerId: "prov-ds".to_string(),
                keyId: "key-1".to_string(),
                keyFingerprint: "sk-d...1234".to_string(),
                estimatedCost: 0.0024,
                currency: "USD".to_string(),
                stream: true,
            })
            .await
            .unwrap();
        let all = store.getAllRequestRecords().await.unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].reasoningTokens, 210);
        assert_eq!(all[0].outputDurationMs, 2000);
        assert_eq!(all[0].originNodeId, "node-alpha");
        assert!(all[0].stream);
        let ledger = store.getAllTokenUsageRecords().await.unwrap();
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger[0].configId, "prov-ds");
        assert_eq!(ledger[0].provider, "DEEPSEEK");
        assert_eq!(ledger[0].model, "deepseek-reasoner");
        assert_eq!(ledger[0].cacheWriteTokens, Some(40));

        // A peer missing this original must receive it through normal Space export.
        let (journal, _) = usageSyncContext(crate::RuntimeStorageHost::defaultRuntimeStorageHost()).unwrap();
        let domains = crate::sync::SPACE_SYNC_DOMAINS.iter().copied().map(str::to_owned).collect::<Vec<_>>();
        let page = journal.planOperationsSinceWithInventory(
            &crate::SyncOperationStore::SyncReceipt::default(), &domains, 100, None,
        ).await.unwrap();
        let mut found_upsert = false;
        for op in page {
            if let Some(op) = (op.read)(std::slice::from_ref(&op.id)).await.unwrap() {
                if op.domain == USAGE_SYNC_DOMAIN && op.entityId == recorded.id && op.operation == "upsert" {
                    found_upsert = true;
                    break;
                }
            }
        }
        assert!(found_upsert);

        let peerRecord = UsageRequestRecord {
            reportedUsage: None,
            id: "peer-record-1".to_string(),
            createdAtMs: recorded.createdAtMs + 10,
            originNodeId: "node-beta".to_string(),
            ..recorded.clone()
        };
        let db = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), crate::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap();
        let upsert = SyncOperation {
            opId: "node-beta:1".to_string(),
            originDeviceId: "node-beta".to_string(),
            sequence: 1,
            createdAt: peerRecord.createdAtMs,
            domain: USAGE_SYNC_DOMAIN.to_string(),
            entityType: USAGE_SYNC_ENTITY_TYPE.to_string(),
            entityId: peerRecord.id.clone(),
            operation: "upsert".to_string(),
            semantics: SyncOperationSemantics::EntityState,
            payload: serde_json::to_value(&peerRecord).unwrap(),
            schemaVersion: 1,
        };
        let mut broken = upsert.clone();
        broken.opId = "node-beta:2".into();
        broken.sequence = 2;
        broken.entityId = "bad-record".into();
        broken.payload = serde_json::Value::Null;
        let results = applySyncedUsageRequests(&db, &journal, vec![broken.clone(), upsert.clone()]).await.unwrap();
        assert!(results[&peerRecord.id].is_ok() && results[&broken.entityId].is_err());
        assert_eq!(journal.shouldApplyOperations(&[upsert.clone(), broken]).await.unwrap(), [false, true]);
        assert_eq!(store.getAllRequestRecords().await.unwrap().len(), 2);
        assert_eq!(store.getAllTokenUsageRecords().await.unwrap(), ledger);

        applySyncedUsageReset(&db, &SyncOperation {
            opId: "op-reset".to_string(),
            originDeviceId: "node-beta".to_string(),
            sequence: 2,
            createdAt: peerRecord.createdAtMs + 1,
            domain: USAGE_SYNC_DOMAIN.to_string(),
            entityType: USAGE_RESET_ENTITY_TYPE.to_string(),
            entityId: "reset-1".to_string(),
            operation: "delete_before".to_string(),
            semantics: SyncOperationSemantics::EntityState,
            payload: serde_json::json!({ "beforeMs": peerRecord.createdAtMs }),
            schemaVersion: 1,
        })
        .await
        .unwrap();
        assert!(store.getAllRequestRecords().await.unwrap().is_empty());

        // Replays of old records and older resets must not restore deleted telemetry.
        insertOrReplaceRequestRecord(&db, &peerRecord, false).await.unwrap();
        insertOrReplaceRequestRecord(&db, &recorded, true).await.unwrap();
        applyUsageReset(&db, recorded.createdAtMs - 1).await.unwrap();
        assert!(store.getAllRequestRecords().await.unwrap().is_empty());
        assert!(store.getAllTokenUsageRecords().await.unwrap().is_empty());
        let newer = UsageRequestRecord {
            reportedUsage: recorded.reportedUsage.clone(),
            id: "after-reset".into(), createdAtMs: peerRecord.createdAtMs + 1,
            ..peerRecord.clone()
        };
        insertOrReplaceRequestRecord(&db, &newer, true).await.unwrap();
        assert_eq!(store.getAllRequestRecords().await.unwrap(), vec![newer]);
        assert_eq!(store.getAllTokenUsageRecords().await.unwrap().len(), 1);
        AppDatabase::closeDatabase();
        let reopened = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), crate::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap();
        insertOrReplaceRequestRecord(&reopened, &recorded, true).await.unwrap();
        assert_eq!(store.getAllRequestRecords().await.unwrap().len(), 1);
        assert_eq!(store.getAllTokenUsageRecords().await.unwrap().len(), 1);

        let receipt = journal.receipt().await.unwrap();
        store.clearUsageStatistics(UsageResetScope::ALL_DEVICES_IN_SPACE).await.unwrap();
        let delta = journal.operationsSince(&receipt, &domains, 100).await.unwrap();
        assert!(delta.iter().any(|op| op.domain == USAGE_SYNC_DOMAIN && op.operation == "delete_before"));
        assert!(!delta.iter().any(|op| op.entityId == recorded.id));
        AppDatabase::closeDatabase();
    }
}
