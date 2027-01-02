//! Runtime-local detection results. Keys never retain the original message or its placeholders.
use crate::runtime_support::ProviderPrivacyDetector;
use futures_util::future::try_join_all;
use operit_host_api::LocalPrivacyDetection;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::Weak;
use std::sync::{Arc, LazyLock};
use tokio::sync::{Mutex, Semaphore};

// Anchored values complement the neural spans. Never cut an overlapping detection short.
static FIELDS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        ("EMAIL", r"(?i)([a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,})"),
        ("PHONE", r"((?:\+?86[ -]?)?1[3-9][0-9][ -]?[0-9]{4}[ -]?[0-9]{4})"),
        ("ID", r"([1-9][0-9]{5}(?:19|20)[0-9]{9}[0-9Xx])"),
        ("ID", r"(?i)(?:身份证号?|证件号码?|护照号|保单号|订单号|学号|工号|运单号|车架号|就诊卡号|病历号|社保卡号|passport number|employee[_ ]id)[是为：:= \t]*([a-z0-9][a-z0-9_-]{4,29})"),
        ("ACCOUNT", r"(?:银行卡号?|银行账号|收款账户|信用卡|水电户号|缴费户号)[是为：:= \t]*([0-9](?:[ -]?[0-9]){8,22})"),
        ("SECRET", r#"(?i)(?:api[_-]?key|password|passwd|access[_-]?token|secret|token|密码|口令|验证码|取件码|提取码)["']?[ \t]*(?:[:：=]|是|为)[ \t]*["']?([^\s"',;，。；}\]]+)"#),
        ("SECRET", r"(?i)\bBearer[ \t]+([a-z0-9._~+/=-]+)"),
        ("SECRET", r#"(?i)(?:setItem|putString|setHeader)\s*\(\s*["'][\w.-]*(?:token|password|api[_-]?key|secret)["']\s*,\s*["']([^"'\r\n]+)["']"#),
    ].into_iter().map(|(label, pattern)| (label, Regex::new(pattern).expect("valid privacy pattern"))).collect()
});

type Key = [u8; 32];
type Span = (usize, usize, String);
type Detection = Arc<LocalPrivacyDetection>;

/// Shares the pinned detector's results across token estimates and outgoing requests.
#[derive(Default)]
pub struct PrivacyCache {
    entries: Mutex<Entries>,
}

// Reserve half of the 16 native blocking workers for other host tasks, across all runtimes.
const MAX_WORKERS: usize = 8;
static WORKERS: Semaphore = Semaphore::const_new(MAX_WORKERS);

#[derive(Default)]
struct Entries {
    by_key: HashMap<Key, Detection>,
    requests: HashMap<Key, Weak<Mutex<()>>>,
    order: VecDeque<Key>,
    span_count: usize,
}

impl Entries {
    /// Bounds both negative results and memory occupied by unusually dense messages.
    fn insert(&mut self, key: Key, detection: Detection) {
        let spans = &detection.spans;
        const MAX_SPANS: usize = 65_536;
        if spans.len() > MAX_SPANS || self.by_key.contains_key(&key) {
            return;
        }
        while self.order.len() >= 32_768 || self.span_count + spans.len() > MAX_SPANS {
            let oldest = self.order.pop_front().unwrap();
            self.span_count -= self.by_key.remove(&oldest).unwrap().spans.len();
        }
        self.span_count += spans.len();
        self.order.push_back(key);
        self.by_key.insert(key, detection);
    }
}

impl PrivacyCache {
    /// Coalesces overlapping calls and sends only unique misses to the host worker.
    pub(super) async fn resolve(
        &self,
        fields: &[&mut String],
        revision: &str,
        detect: ProviderPrivacyDetector,
    ) -> Result<Vec<Detection>, String> {
        let prefix = Sha256::new().chain_update(Sha256::digest(revision.as_bytes()));
        let keys: Vec<Key> = fields
            .iter()
            .map(|text| {
                prefix
                    .clone()
                    .chain_update(text.as_bytes())
                    .finalize()
                    .into()
            })
            .collect();
        // Only identical concurrent requests wait for one another. The map never guards inference.
        let fingerprint: Key = Sha256::digest(keys.as_flattened()).into();
        let gate = {
            let mut cache = self.entries.lock().await;
            cache.requests.retain(|_, gate| gate.strong_count() > 0);
            let slot = cache.requests.entry(fingerprint).or_default();
            let gate = slot.upgrade().unwrap_or_default();
            *slot = Arc::downgrade(&gate);
            gate
        };
        let _request = gate.lock().await;
        let mut resolved = HashMap::with_capacity(keys.len());
        let mut missing = Vec::new();
        {
            let cache = self.entries.lock().await;
            for (index, &key) in keys.iter().enumerate() {
                resolved.entry(key).or_insert_with(|| {
                    let hit = cache.by_key.get(&key).cloned();
                    if hit.is_none() {
                        missing.push(index);
                    }
                    hit
                });
            }
        }
        if !missing.is_empty() {
            let classify = |batch: &[usize]| {
                let texts: Vec<_> = batch.iter().map(|&i| fields[i].to_string()).collect();
                let run = &detect;
                async move {
                    let permit = WORKERS.acquire().await.expect("privacy pool remains open");
                    let expected = texts.len();
                    let results = run(texts, permit).await?;
                    if results.len() != expected {
                        return Err("Incomplete local privacy results".to_string());
                    }
                    Ok(results)
                }
            };
            // Yield between small batches without splitting a field or changing its context.
            let mut batches = Vec::new();
            let (mut start, mut bytes) = (0, 0);
            for (pos, &i) in missing.iter().enumerate() {
                let size = fields[i].len();
                if pos > start && (pos - start == 16 || bytes + size > 8192) {
                    batches.push(&missing[start..pos]);
                    start = pos;
                    bytes = 0;
                }
                bytes += size;
            }
            batches.push(&missing[start..]);
            // Initialize the immutable plan once before dispatching parallel work.
            let mut output = classify(batches[0]).await?;
            for group in batches[1..].chunks(MAX_WORKERS) {
                let jobs = group.iter().copied().map(classify);
                output.extend(try_join_all(jobs).await?.into_iter().flatten());
            }
            for (&i, mut detection) in missing.iter().zip(output) {
                detection.spans = merge(fields[i], detection.spans)?;
                resolved.insert(keys[i], Some(Arc::new(detection)));
            }
            let mut cache = self.entries.lock().await;
            for i in missing {
                cache.insert(keys[i], resolved[&keys[i]].as_ref().unwrap().clone());
            }
        }
        Ok(keys
            .iter()
            .map(|key| resolved[key].as_ref().unwrap().clone())
            .collect())
    }
}

/// Validates every UTF-8 range before publishing the union of neural and structured matches.
fn merge(text: &str, mut spans: Vec<Span>) -> Result<Vec<Span>, String> {
    if spans
        .iter()
        .any(|(start, end, _)| start >= end || text.get(*start..*end).is_none())
    {
        return Err("Invalid local privacy range".into());
    }
    for (label, pattern) in FIELDS.iter() {
        for hit in pattern.captures_iter(text) {
            let value = hit.get(1).expect("value capture");
            spans.push((value.start(), value.end(), label.to_string()));
        }
    }
    spans.sort_unstable_by_key(|span| (span.0, span.1));
    let mut merged: Vec<Span> = Vec::new();
    for (start, end, label) in spans {
        if let Some(last) = merged.last_mut().filter(|last| start < last.1) {
            last.1 = last.1.max(end);
            if label == "SECRET" {
                last.2 = label;
            }
        } else {
            merged.push((start, end, label));
        }
    }
    Ok(merged)
}
