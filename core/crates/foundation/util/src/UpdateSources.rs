//! Automatic source selection for authenticated GitHub release assets on every Host.
use crate::GithubReleaseUtil::{
    ensureDownloadActive, updateHttpRequest, validateDownloadedUpdatePackage,
    validateUpdatePackageSource,
};
use crate::UpdateHttp::{requestOptional, UpdateHttpEvent};
use futures_util::{stream::FuturesUnordered, StreamExt};
use operit_host_api::{
    HostManager::HostManager, HostRuntimeTaskSchedulerHost, HttpDownloadControl, HttpHost,
    HttpResponseHead,
};
use std::sync::{Arc, Mutex};

// Originally imported from Operit 1. Availability is measured per artifact.
const MIRRORS: &[&str] = &[
    "https://ghfast.top/",
    "https://ghproxy.net/",
    "https://gh-proxy.com/",
    "https://gh.h233.eu.org/",
    "https://ghproxy.1888866.xyz/",
    "https://github.boki.moe/",
    "https://gh.monlor.com/",
    "https://fastgit.cc/",
    "https://github.ednovas.xyz/",
    "https://ghfile.geekertao.top/",
    "https://gh.chjina.com/",
    "https://ghpxy.hwinzniej.top/",
    "https://cdn.crashmc.com/",
    "https://git.yylx.win/",
    "https://gitproxy.mrhjx.cn/",
    "https://ghproxy.cxkpro.top/",
    "https://gh.llkk.cc/",
    "https://gh.nxnow.top/",
    "https://gh.zwy.one/",
    "https://ghproxy.monkeyray.net/",
    "https://gh.dpik.top/",
    "https://gh.shiina-rimo.cafe/",
    "https://ghproxy.xzhouqd.com/",
    "https://git.820828.xyz/",
    "https://github.boringhex.top/",
    "https://gitproxy.127731.xyz/",
];
const SAMPLE_BYTES: usize = 512 * 1024;
const ROOTFS_SAMPLE_BYTES: usize = 64 * 1024;
const UPDATE_PROBE_TIMEOUT_MS: u64 = 10_000;
const SAMPLE_COMPLETE: &str = "UPDATE_SOURCE_SAMPLE_COMPLETE";

/// Lists explicit choices from the same catalog used by automatic selection.
pub fn downloadSources() -> Vec<String> {
    std::iter::once("direct".to_owned())
        .chain(MIRRORS.iter().map(|prefix| prefix.to_string()))
        .collect()
}

/// Rejects unknown source identifiers instead of accepting arbitrary proxy URLs.
pub fn validateSource(source: Option<&str>) -> Result<(), String> {
    match source {
        None | Some("direct") => Ok(()),
        Some(prefix) if MIRRORS.contains(&prefix) => Ok(()),
        Some(_) => Err("Unknown update download source".into()),
    }
}

/// Resolves one authenticated asset through an explicitly selected source.
pub fn selectedUrl(url: &str, name: &str, source: &str) -> Result<String, String> {
    validateUpdatePackageSource(url, name)?;
    validateSource(Some(source))?;
    Ok(if source == "direct" {
        url.into()
    } else {
        format!("{source}{url}")
    })
}

/// Derives candidates for a caller-validated public GitHub release asset URL.
fn sources(url: &str) -> Vec<String> {
    std::iter::once(url.to_string())
        .chain(MIRRORS.iter().map(|prefix| format!("{prefix}{url}")))
        .collect()
}

/// Uses the same GET for update probes and transfers; only rootfs needs byte ranges.
#[derive(Clone, Copy)]
pub(crate) enum AssetRequest {
    Full(Option<u64>),
    RootfsRange(u64),
}

impl AssetRequest {
    /// Builds the request measured by the source selector.
    pub(crate) fn get(self, url: &str) -> operit_host_api::HttpRequestData {
        let mut request = updateHttpRequest(url, "GET");
        request.connectTimeoutSeconds = 8;
        request.readTimeoutSeconds = 15;
        request
            .headers
            .push(("Accept-Encoding".into(), "identity".into()));
        if let Self::RootfsRange(_) = self {
            request
                .headers
                .push(("Range".into(), format!("bytes=0-{}", ROOTFS_SAMPLE_BYTES - 1)));
        }
        request
    }

    /// Rejects partial responses and incorrect sizes before accepting any body bytes.
    pub(crate) fn length(self, head: &HttpResponseHead) -> Result<u64, String> {
        let header = |name: &str| {
            head.headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.trim())
        };
        if header("content-type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"))
        {
            return Err("Download source returned HTML".into());
        }
        let length = header("content-length")
            .ok_or("Update response has no Content-Length")?
            .parse::<u64>()
            .map_err(|error| error.to_string())?;
        match self {
            Self::Full(expected) => {
                if head.statusCode != 200 || header("content-range").is_some() {
                    return Err("Expected a full HTTP 200 update response".into());
                }
                if length == 0 || expected.is_some_and(|size| size != length) {
                    return Err(format!("Unexpected update Content-Length: {length}"));
                }
            }
            Self::RootfsRange(total) => {
                let range = format!("bytes 0-{}/{total}", ROOTFS_SAMPLE_BYTES - 1);
                if head.statusCode != 206
                    || length != ROOTFS_SAMPLE_BYTES as u64
                    || header("content-range") != Some(range.as_str())
                {
                    return Err(
                        "Download source does not serve the expected archive byte range".into(),
                    );
                }
            }
        }
        Ok(length)
    }
}

/// Rejects JSON error objects while allowing manifests larger than the sample.
fn validateSample(prefix: &[u8], name: &str) -> Result<(), String> {
    if !name.ends_with(".update.json") {
        return validateDownloadedUpdatePackage(prefix, name);
    }
    match serde_json::from_slice::<crate::IncrementalUpdate::UpdateManifest>(prefix) {
        Ok(_) => Ok(()),
        Err(error) if prefix.len() == SAMPLE_BYTES && error.is_eof() => Ok(()),
        Err(_) => Err("Download source returned invalid update metadata".into()),
    }
}

/// Measures useful bytes including connection time with a bounded sample.
async fn probe(
    url: &str,
    http: Arc<dyn HttpHost>,
    clock: &dyn HostRuntimeTaskSchedulerHost,
    control: HttpDownloadControl,
    asset: AssetRequest,
    validate: impl Fn(&[u8]) -> Result<(), String> + Send + 'static,
) -> Result<Option<u64>, String> {
    let started = clock.monotonicTimeMillis().map_err(|e| e.to_string())?;
    let sample = Arc::new(Mutex::new((Vec::new(), SAMPLE_BYTES)));
    let sink = sample.clone();
    let mut request = asset.get(url);
    if let AssetRequest::Full(_) = asset {
        request.readTimeoutSeconds = UPDATE_PROBE_TIMEOUT_MS / 1000;
    }
    let result = requestOptional(http, request, control, move |event| {
        let mut sample = sink.lock().map_err(|e| e.to_string())?;
        let (prefix, target) = &mut *sample;
        match event {
            UpdateHttpEvent::Head(head) => {
                *target = asset.length(&head)?.min(SAMPLE_BYTES as u64) as usize;
            }
            UpdateHttpEvent::Bytes(bytes) => {
                prefix.extend_from_slice(&bytes[..bytes.len().min(*target - prefix.len())]);
                if prefix.len() == *target {
                    return Err(SAMPLE_COMPLETE.into());
                }
            }
        }
        Ok(())
    })
    .await;
    match result {
        Ok(false) => return Ok(None),
        Err(error) if error != SAMPLE_COMPLETE => return Err(error),
        _ => {}
    }
    let sample = sample.lock().map_err(|e| e.to_string())?;
    let (prefix, target) = &*sample;
    if prefix.len() != *target {
        return Err(format!(
            "Incomplete download source sample: expected {} bytes, received {}",
            target,
            prefix.len()
        ));
    }
    validate(prefix)?;
    let elapsed = clock
        .monotonicTimeMillis()
        .map_err(|e| e.to_string())?
        .saturating_sub(started)
        .max(1);
    Ok(Some((prefix.len() as u64).saturating_mul(1000) / elapsed))
}

/// Ranks reachable sources once; failed probes and later failed downloads are never retried in the attempt.
pub(crate) async fn ranked(
    url: &str,
    name: &str,
    context: &HostManager,
    control: HttpDownloadControl,
    optional: bool,
    expectedSize: Option<u64>,
) -> Result<Vec<String>, String> {
    validateUpdatePackageSource(url, name)?;
    let name = name.to_owned();
    rankSources(
        url,
        context,
        control,
        optional,
        AssetRequest::Full(expectedSize),
        UPDATE_PROBE_TIMEOUT_MS,
        move |prefix| validateSample(prefix, &name),
    )
    .await
}

/// Selects the fastest range-capable source for a host-pinned Termux XZ release asset.
pub async fn fastestTermuxRootfsSource(
    url: &str,
    expectedBytes: u64,
    context: &HostManager,
    control: HttpDownloadControl,
) -> Result<String, String> {
    let path = url
        .strip_prefix("https://github.com/termux/proot-distro/releases/download/")
        .ok_or("Rootfs URL must reference a Termux GitHub release asset")?;
    if expectedBytes < ROOTFS_SAMPLE_BYTES as u64
        || !path.ends_with(".tar.xz")
        || path.contains(['?', '#'])
    {
        return Err("Invalid Termux rootfs release asset".into());
    }
    rankSources(
        url,
        context,
        control,
        false,
        AssetRequest::RootfsRange(expectedBytes),
        15_000,
        |prefix| {
            if prefix.starts_with(b"\xfd7zXZ\0") {
                Ok(())
            } else {
                Err("Download source did not return an XZ archive".into())
            }
        },
    )
    .await?
    .into_iter()
    .next()
    .ok_or_else(|| "No reachable rootfs download source".into())
}

/// Ranks concurrent probes that complete before the shared deadline.
async fn rankSources(
    url: &str,
    context: &HostManager,
    control: HttpDownloadControl,
    optional: bool,
    asset: AssetRequest,
    timeoutMs: u64,
    validate: impl Fn(&[u8]) -> Result<(), String> + Clone + Send + 'static,
) -> Result<Vec<String>, String> {
    ensureDownloadActive(&control)?;
    let http = context
        .httpHost
        .as_ref()
        .ok_or("HttpHost is required for updates")?;
    let clock = context
        .hostRuntimeTaskSchedulerHost
        .as_deref()
        .ok_or("Host clock is required for updates")?;
    let mut deadline = clock.waitForHostRuntimeDelay(timeoutMs);
    let mut probes = FuturesUnordered::new();
    for source in sources(url) {
        let (http, control, validate) = (http.clone(), control.clone(), validate.clone());
        probes.push(async move {
            let result = probe(&source, http, clock, control, asset, validate).await;
            (source, result)
        });
    }
    let mut available = Vec::new();
    let mut absent = false;
    let mut originalError = "Download source timed out".to_owned();
    while let Some((source, result)) = tokio::select! {
        biased;
        elapsed = &mut deadline => {
            elapsed.map_err(|e| e.to_string())?;
            None
        }
        next = probes.next() => next,
    } {
        ensureDownloadActive(&control)?;
        match result {
            Ok(Some(speed)) => available.push((source, speed)),
            Ok(None) if source == url => {
                absent = true;
                originalError = "HTTP 404/410: update asset is unavailable".into();
            }
            Err(error) => {
                crate::AppLogger::AppLogger::w(
                    "ApplicationUpdate",
                    &format!("Download source probe failed: {source}: {error}"),
                );
                if source == url {
                    originalError = error;
                }
            }
            _ => {}
        }
    }
    ensureDownloadActive(&control)?;
    if available.is_empty() && !(optional && absent) {
        return Err(format!("{originalError}; no reachable download source"));
    }
    available.sort_by_key(|(_, speed)| std::cmp::Reverse(*speed));
    Ok(available.into_iter().map(|(source, _)| source).collect())
}
