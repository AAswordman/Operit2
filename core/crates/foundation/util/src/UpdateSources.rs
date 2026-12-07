//! Automatic source selection for authenticated GitHub release assets on every Host.
use crate::GithubReleaseUtil::{
    ensureDownloadActive, updateHttpRequest, validateDownloadedUpdatePackage,
    validateUpdatePackageSource,
};
use crate::UpdateHttp::{requestOptional, UpdateHttpEvent};
use futures_util::{stream::FuturesUnordered, StreamExt};
use operit_host_api::{
    HostManager::HostManager, HostRuntimeTaskSchedulerHost, HttpDownloadControl, HttpHost,
};
use std::sync::{Arc, Mutex};

// Shared with Operit 1's GithubReleaseUtil.kt. Availability is measured per artifact.
const MIRRORS: &[&str] = &[
    "https://ghfast.top/",
    "https://ghproxy.com/",
    "https://ghproxy.net/",
    "https://mirror.ghproxy.com/",
    "https://gh-proxy.com/",
    "https://hub.gitmirror.com/",
    "https://github.moeyy.xyz/",
    "https://github.abskoop.workers.dev/",
    "https://gh.h233.eu.org/",
    "https://ghproxy.1888866.xyz/",
    "https://ghproxy.cfd/",
    "https://github.boki.moe/",
    "https://gh-proxy.net/",
    "https://gh.jasonzeng.dev/",
    "https://gh.monlor.com/",
    "https://fastgit.cc/",
    "https://github.tbedu.top/",
    "https://firewall.lxstd.org/",
    "https://github.ednovas.xyz/",
    "https://ghfile.geekertao.top/",
    "https://gh.chjina.com/",
    "https://ghpxy.hwinzniej.top/",
    "https://cdn.crashmc.com/",
    "https://git.yylx.win/",
    "https://gitproxy.mrhjx.cn/",
    "https://ghproxy.cxkpro.top/",
    "https://gh.xxooo.cf/",
    "https://github.limoruirui.com/",
    "https://gh.llkk.cc/",
    "https://down.npee.cn/?",
    "https://gh.nxnow.top/",
    "https://gh.zwy.one/",
    "https://ghproxy.monkeyray.net/",
    "https://gh.xx9527.cn/",
];
const SAMPLE_BYTES: usize = 64 * 1024;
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
    Ok(if source == "direct" { url.into() } else { format!("{source}{url}") })
}

/// Derives candidates for a caller-validated public GitHub release asset URL.
fn sources(url: &str) -> Vec<String> {
    std::iter::once(url.to_string())
        .chain(MIRRORS.iter().map(|prefix| format!("{prefix}{url}")))
        .collect()
}

/// Checks sample bytes so HTML gateways never win a speed test.
fn validateSample(prefix: &[u8], name: &str) -> Result<(), String> {
    if name.ends_with(".update.json") {
        if prefix
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            == Some(b'{')
        {
            return Ok(());
        }
        return Err("Download source returned invalid update metadata".into());
    }
    validateDownloadedUpdatePackage(prefix, name)
}

/// Measures useful bytes including connection time with a bounded sample.
async fn probe(
    url: &str,
    http: Arc<dyn HttpHost>,
    clock: &dyn HostRuntimeTaskSchedulerHost,
    control: HttpDownloadControl,
    expectedRangeTotal: Option<u64>,
    validate: impl Fn(&[u8]) -> Result<(), String> + Send + 'static,
) -> Result<Option<u64>, String> {
    let started = clock.monotonicTimeMillis().map_err(|e| e.to_string())?;
    let sample = Arc::new(Mutex::new((Vec::with_capacity(8), 0usize, SAMPLE_BYTES)));
    let sink = sample.clone();
    let mut request = updateHttpRequest(url, "GET");
    request.connectTimeoutSeconds = 8;
    request.headers.extend([
        ("Range".into(), format!("bytes=0-{}", SAMPLE_BYTES - 1)),
        ("Accept-Encoding".into(), "identity".into()),
    ]);
    let result = requestOptional(http, request, control, move |event| {
        match event {
            UpdateHttpEvent::Head(head) => {
                if let Some(total) = expectedRangeTotal {
                    let range = format!("bytes 0-{}/{total}", SAMPLE_BYTES - 1);
                    if head.statusCode != 206
                        || !head.headers.iter().any(|(key, value)| {
                            key.eq_ignore_ascii_case("content-range") && value == &range
                        })
                    {
                        return Err(
                            "Download source does not serve the expected archive byte range".into(),
                        );
                    }
                }
                if !matches!(head.statusCode, 200 | 206) {
                    return Err(format!(
                        "Unexpected download source status {}",
                        head.statusCode
                    ));
                }
                if head.headers.iter().any(|(key, value)| {
                    key.eq_ignore_ascii_case("content-type")
                        && value
                            .split(';')
                            .next()
                            .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("text/html"))
                }) {
                    return Err("Download source returned HTML".into());
                }
                let length = head
                    .headers
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
                    .ok_or("Download source has no Content-Length")?
                    .1
                    .parse::<u64>()
                    .map_err(|error| error.to_string())?;
                if length == 0 {
                    return Err("Download source Content-Length must be positive".into());
                }
                sink.lock().map_err(|e| e.to_string())?.2 =
                    length.min(SAMPLE_BYTES as u64) as usize;
            }
            UpdateHttpEvent::Bytes(bytes) => {
                let mut sample = sink.lock().map_err(|e| e.to_string())?;
                let length = bytes.len().min(8 - sample.0.len());
                sample.0.extend_from_slice(&bytes[..length]);
                sample.1 = sample.1.saturating_add(bytes.len()).min(sample.2);
                if sample.1 == sample.2 {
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
    if sample.1 != sample.2 {
        return Err(format!(
            "Incomplete download source sample: expected {} bytes, received {}",
            sample.2, sample.1
        ));
    }
    validate(&sample.0)?;
    let elapsed = clock
        .monotonicTimeMillis()
        .map_err(|e| e.to_string())?
        .saturating_sub(started)
        .max(1);
    Ok(Some((sample.1 as u64).saturating_mul(1000) / elapsed))
}

/// Ranks reachable sources once; failed probes and later failed downloads are never retried in the attempt.
pub(crate) async fn ranked(
    url: &str,
    name: &str,
    context: &HostManager,
    control: HttpDownloadControl,
    optional: bool,
) -> Result<Vec<String>, String> {
    validateUpdatePackageSource(url, name)?;
    let name = name.to_owned();
    rankSources(
        url,
        context,
        control,
        optional,
        None,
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
    if expectedBytes < SAMPLE_BYTES as u64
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
        Some(expectedBytes),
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
    expectedRangeTotal: Option<u64>,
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
            let result = probe(&source, http, clock, control, expectedRangeTotal, validate).await;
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
