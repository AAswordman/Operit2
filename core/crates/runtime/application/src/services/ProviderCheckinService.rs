#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use arc_swap::ArcSwapOption;

use serde_json::Value;

use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_model::ModelConfigData::ApiProviderType;
use operit_model::ProviderQuota::{
    ProviderCheckinOutcome, ProviderCheckinRecord, ProviderCheckinState,
};
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_AI_PROVIDER_CHECKIN;

use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use crate::data::preferences::ProviderQuotaPreferences::ProviderQuotaPreferences;
use crate::services::ProviderQuotaService::ProviderQuotaService;
use crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthService;

/// The first automatic look after start; a machine just woken needs its network back.
const FIRST_LOOK_MILLIS: u64 = 2 * 60_000;
/// How often due providers are looked at.
const EVERY_MILLIS: u64 = 30 * 60_000;
/// How long an unanswered or inactive check-in waits before it is asked again the same day.
const RETRY_MILLIS: i64 = 30 * 60_000;
/// Gives up asking the same day after this many unanswered tries.
const MAX_TRIES: u32 = 8;
const MAX_MESSAGE_CHARS: usize = 300;
const OUTCOMES: [&str; 7] = [
    "claimed",
    "done",
    "ineligible",
    "inactive",
    "captcha",
    "failed",
    "own_app",
];

/// Presses plugin providers' vendor daily check-ins (签到), by hand or once a vendor day.
pub struct ProviderCheckinService {
    context: operit_host_api::HostManager::HostManager,
    state: std::sync::Arc<CheckinRuntimeState>,
}

#[derive(Default)]
struct CheckinRuntimeState {
    loopRunning: AtomicBool,
    runInFlight: AtomicBool,
}

/// Shares automatic-loop ownership only among facades of the same runtime storage.
fn runtimeState(
    context: &operit_host_api::HostManager::HostManager,
) -> std::sync::Arc<CheckinRuntimeState> {
    static STATES: ArcSwapOption<BTreeMap<usize, Arc<CheckinRuntimeState>>> =
        ArcSwapOption::const_empty();
    let storage = context
        .runtimeStorageHost
        .as_ref()
        .expect("Check-in requires runtime storage");
    let key = std::sync::Arc::as_ptr(storage) as *const () as usize;
    if let Some(state) = STATES.load().as_ref().and_then(|states| states.get(&key)) {
        return state.clone();
    }
    let candidate = Arc::new(CheckinRuntimeState::default());
    let mut result = candidate.clone();
    STATES.rcu(|current| {
        if let Some(state) = current.as_ref().and_then(|states| states.get(&key)) {
            result = state.clone();
            return current.clone();
        }
        let mut states = current.as_deref().cloned().unwrap_or_default();
        states.insert(key, candidate.clone());
        result = candidate.clone();
        Some(Arc::new(states))
    });
    result
}

impl ProviderCheckinService {
    /// Returns the runtime-managed singleton.
    pub fn getInstance(context: &operit_host_api::HostManager::HostManager) -> Self {
        Self {
            context: context.clone(),
            state: runtimeState(context),
        }
    }

    /// Lists the check-in state of every ToolPkg provider profile.
    pub async fn listStates(&self) -> Result<Vec<ProviderCheckinState>, String> {
        let hostManager = self.context.clone();
        Self::listStatesWith(&hostManager).await
    }

    /// Lists check-in states bound to one application runtime's storage.
    async fn listStatesWith(
        hostManager: &operit_host_api::HostManager::HostManager,
    ) -> Result<Vec<ProviderCheckinState>, String> {
        Self::listStatesForStorage(Self::preferencesStorage(hostManager)).await
    }

    /// Reads only the provider catalog and check-in records owned by this storage.
    pub(crate) async fn listStatesForStorage(
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Result<Vec<ProviderCheckinState>, String> {
        let profiles: Vec<_> = ModelConfigManager::withStorage(storage.clone())
            .getProviderProfiles().await
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|profile| {
                profile.providerType == ApiProviderType::OTHER
                    && ApiProviderType::isToolPkgProviderTypeId(&profile.providerTypeId)
            })
            .collect();
        let prefs = ProviderQuotaPreferences::withStorage(storage.clone());
        let autos: std::collections::BTreeMap<String, bool> =
            prefs.listCheckinAuto().await?.into_iter().collect();
        let records: std::collections::BTreeMap<String, ProviderCheckinRecord> = prefs
            .listCheckinRecords().await?
            .into_iter()
            .map(|record| (record.providerId.clone(), record))
            .collect();
        let auth = ToolPkgProviderAuthService::sharedFor(&storage).ok();
        let mut states = Vec::with_capacity(profiles.len());
        for profile in profiles {
            let supportsCheckin = match &auth {
                Some(auth) => auth.activeRegistration(&profile.id).await
                    .is_ok_and(|registration| registration.definition.checkinHandler.is_some()),
                None => false,
            };
            states.push(ProviderCheckinState {
                supportsCheckin,
                autoEnabled: autos.get(&profile.id).copied().unwrap_or(false),
                last: records.get(&profile.id).cloned(),
                providerId: profile.id,
            });
        }
        Ok(states)
    }

    /// Saves whether Core presses this provider's check-in once a vendor day by itself.
    pub async fn setAutoCheckin(
        &self,
        providerId: String,
        enabled: bool,
    ) -> Result<ProviderCheckinState, String> {
        let state = self
            .listStates().await?
            .into_iter()
            .find(|state| state.providerId == providerId)
            .ok_or_else(|| format!("Provider profile is not a ToolPkg provider: {providerId}"))?;
        if enabled && !state.supportsCheckin {
            return Err("This plugin does not provide a check-in".to_string());
        }
        let prefs = ProviderQuotaPreferences::withStorage(Self::preferencesStorage(&self.context));
        if enabled {
            prefs.saveCheckinAuto(&providerId, true).await?;
        } else {
            prefs.deleteCheckinAuto(&providerId).await?;
        }
        let mut states = self.listStates().await?;
        states
            .into_iter()
            .find(|state| state.providerId == providerId)
            .ok_or_else(|| format!("Provider profile is not a ToolPkg provider: {providerId}"))
    }

    /// Presses one provider's check-in now and keeps what came of it.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn checkinProvider(
        &self,
        providerId: String,
        targetNodeId: Option<String>
    ) -> impl std::future::Future<Output = Result<ProviderCheckinState, String>> + 'static {
        let service = Self::getInstance(&self.context);
        async move {
            let _ = targetNodeId;
            let state = service
                .listStates().await?
                .into_iter()
                .find(|state| state.providerId == providerId)
                .ok_or_else(|| {
                    format!("Provider profile is not a ToolPkg provider: {providerId}")
                })?;
            if !state.supportsCheckin {
                return Err("This plugin does not provide a check-in".to_string());
            }
            let hostManager = service.context.clone();
            let record = service
                .press(&hostManager, &providerId, state.last.as_ref())
                .await?;
            let hostManager = service.context.clone();
            service
                .refreshAllowance(&hostManager, &providerId, &record)
                .await;
            let mut states = service.listStates().await?;
            states
                .into_iter()
                .find(|state| state.providerId == providerId)
                .ok_or_else(|| format!("Provider profile is not a ToolPkg provider: {providerId}"))
        }
    }

    /// Presses every provider whose day is not settled yet and returns their states.
    /// Presses every provider whose day is not settled yet and returns their states.
    pub async fn checkinAll(&self) -> Result<Vec<ProviderCheckinState>, String> {
        let hostManager = self.context.clone();
        self.checkinAllWith(&hostManager).await
    }

    /// Presses every provider whose day is not settled yet, bound to one
    /// application runtime's storage.
    async fn checkinAllWith(
        &self,
        hostManager: &operit_host_api::HostManager::HostManager,
    ) -> Result<Vec<ProviderCheckinState>, String> {
        let states = Self::listStatesWith(hostManager).await?;
        let due: Vec<ProviderCheckinState> = states
            .into_iter()
            .filter(|state| state.supportsCheckin)
            .collect();
        let mut pressed = Vec::new();
        for state in due {
            let now = operit_host_api::TimeUtils::currentTimeMillis();
            if !isDue(now, state.last.as_ref()) {
                pressed.push(state);
                continue;
            }
            let record = self
                .press(hostManager, &state.providerId, state.last.as_ref())
                .await?;
            self.refreshAllowance(hostManager, &state.providerId, &record)
                .await;
            let mut states = self.listStates().await?;
            pressed.extend(
                states
                    .drain(..)
                    .find(|item| item.providerId == state.providerId),
            );
        }
        Ok(pressed)
    }

    /// Presses every switched-on provider whose day is not settled; one run at a time.
    /// Presses every switched-on provider whose day is not settled; one run at a time.
    pub async fn runDueCheckins(&self) {
        let hostManager = self.context.clone();
        self.runDueCheckinsWith(&hostManager).await;
    }

    /// Presses every switched-on provider against one application runtime.
    async fn runDueCheckinsWith(&self, hostManager: &operit_host_api::HostManager::HostManager) {
        if self.state.runInFlight.swap(true, Ordering::SeqCst) {
            return;
        }
        let states = match Self::listStatesWith(hostManager).await {
            Ok(states) => states,
            Err(_) => {
                self.state.runInFlight.store(false, Ordering::SeqCst);
                return;
            }
        };
        for state in states
            .into_iter()
            .filter(|state| state.supportsCheckin && state.autoEnabled)
        {
            let now = operit_host_api::TimeUtils::currentTimeMillis();
            if !isDue(now, state.last.as_ref()) {
                continue;
            }
            let record = match self.press(hostManager, &state.providerId, state.last.as_ref()).await {
                Ok(record) => record,
                Err(error) => {
                    operit_host_api::logHostError("ProviderCheckinService", &error);
                    continue;
                }
            };
            self.refreshAllowance(hostManager, &state.providerId, &record)
                .await;
        }
        self.state.runInFlight.store(false, Ordering::SeqCst);
    }

    /// Starts the once-a-day automatic loop; it is a no-op when already running.
    pub fn startAutoLoop(
        &self,
        hostManager: &operit_host_api::HostManager::HostManager,
    ) -> Result<(), String> {
        if self.state.loopRunning.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let scheduler = hostManager
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or("Check-in requires runtime scheduler")?;
        let loopState = self.state.clone();
        let loopScheduler = scheduler.clone();
        let loopHostManager = hostManager.clone();
        scheduler
            .scheduleHostRuntimeAsyncTask(
                "operit-provider-checkin-loop",
                Box::new(move || {
                    let scheduler = loopScheduler.clone();
                    Box::pin(async move {
                        if scheduler
                            .waitForHostRuntimeDelay(FIRST_LOOK_MILLIS)
                            .await
                            .is_err()
                        {
                            loopState.loopRunning.store(false, Ordering::SeqCst);
                            return;
                        }
                        loop {
                            ProviderCheckinService::getInstance(&loopHostManager)
                                .runDueCheckinsWith(&loopHostManager)
                                .await;
                            if scheduler
                                .waitForHostRuntimeDelay(EVERY_MILLIS)
                                .await
                                .is_err()
                            {
                                loopState.loopRunning.store(false, Ordering::SeqCst);
                                return;
                            }
                        }
                    })
                        as std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>
                }),
            )
            .map_err(|error| {
                self.state.loopRunning.store(false, Ordering::SeqCst);
                error.to_string()
            })
    }

    /// Invokes a check-in hook with this runtime's authorization and preferences.
    async fn press(
        &self,
        hostManager: &operit_host_api::HostManager::HostManager,
        providerId: &str,
        previous: Option<&ProviderCheckinRecord>,
    ) -> Result<ProviderCheckinRecord, String> {
        let now = operit_host_api::TimeUtils::currentTimeMillis();
        let tries = previous
            .filter(|record| record.day == beijing_day(now))
            .map_or(0, |record| record.tries);
        let mut record = ProviderCheckinRecord {
            providerId: providerId.to_string(),
            day: beijing_day(now),
            atMs: now,
            outcome: ProviderCheckinOutcome::FAILED,
            credit: None,
            streak: None,
            message: None,
            untilMs: None,
            tries: tries + 1,
        };
        let answered =
            match ToolPkgProviderAuthService::sharedFor(&Self::preferencesStorage(hostManager)) {
                Err(error) => Err(error),
                Ok(auth) => match auth
                    .activeRegistration(providerId).await
                    .and_then(|registration| {
                        registration
                            .definition
                            .checkinHandler
                            .clone()
                            .map(|handler| (registration, handler))
                            .ok_or_else(|| "This plugin does not provide a check-in".to_string())
                    }) {
                    Err(error) => Err(error),
                    Ok((_, handler)) => {
                        let payload = match auth.binding_base_payload(providerId).await {
                            Ok(payload) => payload,
                            Err(error) => return Self::failed(hostManager, record, error).await,
                        };
                        auth.invokeProviderHook(
                            providerId,
                            &handler,
                            TOOLPKG_EVENT_AI_PROVIDER_CHECKIN,
                            payload,
                        )
                        .await
                        .and_then(|value| parseCheckinAnswer(&value))
                    }
                },
            };
        match answered {
            Ok(answer) => {
                record.outcome = answer.outcome;
                record.credit = answer.credit;
                record.streak = answer.streak;
                record.message = answer.message;
                record.untilMs = answer.untilMs;
            }
            Err(error) => return Self::failed(hostManager, record, error).await,
        }
        Self::quotaPreferences(hostManager).saveCheckinRecord(&record).await?;
        Ok(record)
    }

    /// Persists a failed attempt in the requesting runtime.
    async fn failed(
        hostManager: &operit_host_api::HostManager::HostManager,
        mut record: ProviderCheckinRecord,
        error: String,
    ) -> Result<ProviderCheckinRecord, String> {
        record.outcome = ProviderCheckinOutcome::FAILED;
        record.message = Some(error.chars().take(MAX_MESSAGE_CHARS).collect());
        Self::quotaPreferences(hostManager).saveCheckinRecord(&record).await?;
        Ok(record)
    }

    /// Re-reads the allowance after a check-in that may have changed it.
    async fn refreshAllowance(
        &self,
        hostManager: &operit_host_api::HostManager::HostManager,
        providerId: &str,
        record: &ProviderCheckinRecord,
    ) {
        if matches!(
            record.outcome,
            ProviderCheckinOutcome::CLAIMED | ProviderCheckinOutcome::DONE
        ) {
            let _ = ProviderQuotaService::getInstance(hostManager)
                .probeLocalProviderQuota(providerId.to_string())
                .await;
        }
    }

    /// Opens check-in preferences bound to one application runtime's storage.
    fn quotaPreferences(
        hostManager: &operit_host_api::HostManager::HostManager,
    ) -> ProviderQuotaPreferences {
        ProviderQuotaPreferences::withStorage(Self::preferencesStorage(hostManager))
    }

    /// Resolves the runtime storage host behind one application runtime.
    fn preferencesStorage(
        hostManager: &operit_host_api::HostManager::HostManager,
    ) -> std::sync::Arc<dyn operit_host_api::RuntimeStorageHost> {
        hostManager
            .runtimeStorageHost
            .clone()
            .expect("Check-in requires its explicit runtime storage host")
    }
}

/// Whether a provider is asked now: a new vendor day, past a plugin's `until`, or an
/// unanswered try that has waited the retry span.
pub(crate) fn isDue(nowMs: i64, record: Option<&ProviderCheckinRecord>) -> bool {
    let today = beijing_day(nowMs);
    let Some(record) = record else { return true };
    if record.untilMs.is_some_and(|until| nowMs >= until) {
        return true;
    }
    if record.day != today {
        return true;
    }
    match record.outcome {
        ProviderCheckinOutcome::CLAIMED
        | ProviderCheckinOutcome::DONE
        | ProviderCheckinOutcome::INELIGIBLE
        | ProviderCheckinOutcome::CAPTCHA
        | ProviderCheckinOutcome::OWN_APP => false,
        ProviderCheckinOutcome::FAILED | ProviderCheckinOutcome::INACTIVE => {
            record.tries < MAX_TRIES && nowMs.saturating_sub(record.atMs) >= RETRY_MILLIS
        }
    }
}

/// The vendor day a check-in counts in: Beijing (UTC+8), "YYYY-MM-DD".
pub fn beijing_day(nowMs: i64) -> String {
    let days = (nowMs + 8 * 60 * 60 * 1000).div_euclid(86_400_000);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

struct CheckinAnswer {
    outcome: ProviderCheckinOutcome,
    credit: Option<f64>,
    streak: Option<i64>,
    message: Option<String>,
    untilMs: Option<i64>,
}

fn parseCheckinAnswer(value: &Value) -> Result<CheckinAnswer, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "ToolPkg provider check-in returned an invalid object".to_string())?;
    let outcome = match object.get("outcome").and_then(Value::as_str) {
        Some("claimed") => ProviderCheckinOutcome::CLAIMED,
        Some("done") => ProviderCheckinOutcome::DONE,
        Some("ineligible") => ProviderCheckinOutcome::INELIGIBLE,
        Some("inactive") => ProviderCheckinOutcome::INACTIVE,
        Some("captcha") => ProviderCheckinOutcome::CAPTCHA,
        Some("failed") => ProviderCheckinOutcome::FAILED,
        Some("own_app") => ProviderCheckinOutcome::OWN_APP,
        Some(other) => {
            return Err(format!(
                "the plugin answered {other:?} for the check-in outcome"
            ))
        }
        None => return Err("ToolPkg provider check-in outcome is missing".to_string()),
    };
    Ok(CheckinAnswer {
        outcome,
        credit: optionalNumber(object, "credit")?,
        streak: optionalNumber(object, "streak")?.map(|value| value as i64),
        message: object
            .get("message")
            .and_then(Value::as_str)
            .map(|message| message.trim())
            .filter(|message| !message.is_empty())
            .map(|message| message.chars().take(MAX_MESSAGE_CHARS).collect()),
        untilMs: optionalNumber(object, "until")?
            .filter(|value| *value >= 0.0 && *value <= i64::MAX as f64)
            .map(|value| value as i64),
    })
}

fn optionalNumber(
    object: &serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<f64>, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(Some)
            .ok_or_else(|| format!("ToolPkg provider check-in field {name} is invalid")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 20_000_000_000_000;

    #[test]
    fn beijingDayTurnsAtMidnightUtc8() {
        assert_eq!(beijing_day(0), "1970-01-01");
        assert_eq!(beijing_day(86_400_000 - 1), "1970-01-02");
        assert_eq!(beijing_day(DAY), "2603-10-11");
    }

    #[test]
    fn settledDaysAreLeftAloneAndUnansweredOnesRetryLater() {
        let settled = ProviderCheckinRecord {
            providerId: "p".into(),
            day: beijing_day(DAY),
            atMs: DAY,
            outcome: ProviderCheckinOutcome::CLAIMED,
            credit: Some(10.0),
            streak: Some(3),
            message: None,
            untilMs: None,
            tries: 1,
        };
        assert!(!isDue(DAY + 1, Some(&settled)));
        assert!(isDue(DAY + 86_400_000, Some(&settled)));
        let failed = ProviderCheckinRecord {
            outcome: ProviderCheckinOutcome::FAILED,
            ..settled.clone()
        };
        assert!(!isDue(DAY + 1, Some(&failed)));
        assert!(isDue(DAY + RETRY_MILLIS, Some(&failed)));
        let held = ProviderCheckinRecord {
            untilMs: Some(DAY + 60_000),
            ..settled.clone()
        };
        assert!(!isDue(DAY + 1, Some(&held)));
        assert!(isDue(DAY + 60_000, Some(&held)));
        let exhausted = ProviderCheckinRecord {
            tries: MAX_TRIES,
            ..failed.clone()
        };
        assert!(!isDue(DAY + RETRY_MILLIS, Some(&exhausted)));
    }

    #[test]
    fn checkinAnswersAreReadStrictly() {
        let claimed = parseCheckinAnswer(
            &serde_json::json!({"outcome": "claimed", "credit": 10, "streak": 3.0}),
        )
        .expect("answer");
        assert_eq!(claimed.outcome, ProviderCheckinOutcome::CLAIMED);
        assert_eq!(claimed.streak, Some(3));
        assert_eq!(
            parseCheckin_answer_outcome(
                &serde_json::json!({"outcome": "own_app", "message": " use the app "})
            ),
            Some(ProviderCheckinOutcome::OWN_APP)
        );
        assert!(parseCheckinAnswer(&serde_json::json!({"outcome": "yes"})).is_err());
        assert!(parseCheckinAnswer(&serde_json::json!({})).is_err());
    }

    fn parseCheckin_answer_outcome(value: &Value) -> Option<ProviderCheckinOutcome> {
        parseCheckinAnswer(value).ok().map(|answer| answer.outcome)
    }
}
