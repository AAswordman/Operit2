use std::sync::Mutex;
use super::*;
use crate::UpdateHttp::tests::Callbacks;

enum Reply {
    Bytes(Vec<u8>),
    Interrupted,
}

/// Explicit transport selection bypasses probes and never contacts another source on failure.
#[tokio::test]
async fn manual_source_is_exclusive_even_when_another_source_is_faster() {
    for (selected, interrupted) in [("direct", false), ("https://ghfast.top/", false), ("https://ghfast.top/", true)] {
        let fixture = Fixture::new();
        let original = packageUrl();
        let mirror = format!("https://ghfast.top/{original}");
        let host = Arc::new(SourcesHost {
            sources: BTreeMap::from([
                (original.clone(), source(1, Reply::Bytes(MSI.to_vec()))),
                (mirror.clone(), source(100, if interrupted { Reply::Interrupted } else { Reply::Bytes(MSI.to_vec()) })),
            ]),
            ..Default::default()
        });
        let context = fixture.context.clone().withHttpHost(host.clone())
            .withHostRuntimeTaskSchedulerHost(host.clock.clone());
        let output = format!("{RUNTIME_APPLICATION_UPDATES_DIR_PATH}/manual-test/{NAME}");
        let hash = format!("{:x}", Sha256::digest(MSI));
        let result = downloadUpdatePackageFromSource(
            &original, &output, NAME, &context, HttpDownloadControl::new(), Some(&hash), Some(MSI.len() as u64),
            Some(selected), |_| {},
        ).await;
        assert_eq!(result.is_err(), interrupted);
        assert_eq!(*host.downloads.lock().unwrap(), [if selected == "direct" { original } else { mirror }]);
        assert_eq!(host.opened.load(Ordering::SeqCst), 1);
        assert_eq!(fixture.storage.pending.load(Ordering::SeqCst), 0);
    }
}

/// Only catalog identifiers can form browser or in-app package URLs.
#[test]
fn manual_sources_reject_unknown_proxies_and_non_release_assets() {
    let url = packageUrl();
    assert!(crate::UpdateSources::selectedUrl(&url, NAME, "https://unknown.example/").is_err());
    assert!(crate::UpdateSources::selectedUrl("https://example.com/package.msi", NAME, "direct").is_err());
    assert_eq!(crate::UpdateSources::selectedUrl(&url, NAME, "direct").unwrap(), url);
}

struct Source {
    sample: Option<Vec<u8>>,
    delay: usize,
    reply: Reply,
}

#[derive(Default)]
struct SourcesHost {
    sources: BTreeMap<String, Source>,
    clock: Arc<Clock>,
    downloads: Mutex<Vec<String>>,
    pending: Mutex<BTreeMap<String, Callbacks>>,
    opened: AtomicUsize,
    closed: AtomicUsize,
}

impl HttpStreamHost for SourcesHost {
    /// Rejects transports without response metadata.
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("response metadata required")
    }

    /// Separates speed samples from actual downloads and can leave probes pending for cancellation tests.
    fn openHttpResponseStream(
        &self,
        id: String,
        request: HttpRequestData,
        onHead: HttpStreamResponseCallback,
        onBytes: HttpStreamChunkCallback,
        onClosed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        assert!(!request.headers.iter().any(|(name, _)| name == "Range"));
        let probing = request.readTimeoutSeconds == 10;
        if !probing {
            self.downloads.lock().unwrap().push(request.url.clone());
        }
        let source = self
            .sources
            .get(&request.url)
            .ok_or_else(|| HostError::new("unreachable fixture source"))?;
        if probing {
            assert!(request
                .headers
                .iter()
                .any(|(name, value)| name == "Accept-Encoding" && value == "identity"));
            let Some(sample) = &source.sample else {
                self.pending.lock().unwrap().insert(
                    id,
                    Callbacks {
                        head: onHead,
                        bytes: onBytes,
                        closed: onClosed,
                    },
                );
                return Ok(());
            };
            self.clock.0.fetch_add(source.delay, Ordering::SeqCst);
            onHead(head(sample.len()));
            onBytes(sample.clone());
            onClosed(Ok(()));
        } else {
            match &source.reply {
                Reply::Bytes(body) => {
                    onHead(head(body.len()));
                    onBytes(body.clone());
                    onClosed(Ok(()));
                }
                Reply::Interrupted => {
                    onHead(head(MSI.len()));
                    onBytes(MSI[..8].to_vec());
                    onClosed(Err("connection interrupted".into()));
                }
            }
        }
        Ok(())
    }

    /// Tracks closure of every completed, timed-out, rejected, or cancelled source.
    fn closeHttpByteStream(&self, id: &str) -> HostResult<()> {
        self.closed.fetch_add(1, Ordering::SeqCst);
        self.pending.lock().unwrap().remove(id);
        Ok(())
    }
}

#[operit_host_api::async_trait]
impl HttpHost for SourcesHost {
    /// Keeps test data in memory.
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    /// Rejects synchronous network requests.
    async fn executeHttpRequest(&self, _: HttpRequestData) -> HostResult<HttpResponseData> {
        panic!("async only")
    }
    /// Rejects downloads outside transactional runtime storage.
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        panic!("streaming only")
    }
}

/// Creates a reachable source with a controlled sample latency and independent transfer result.
fn source(delay: usize, reply: Reply) -> Source {
    Source {
        sample: Some(MSI.to_vec()),
        delay,
        reply,
    }
}

/// Fast source interruptions and valid-looking corrupt packages advance once to the next fastest source.
#[tokio::test]
async fn retries_in_speed_order_and_discards_failed_files_before_switching() {
    let fixture = Fixture::new();
    let original = packageUrl();
    let mirror1 = format!("https://ghfast.top/{original}");
    let mirror2 = format!("https://gh.dpik.top/{original}");
    let unused = format!("https://ghproxy.net/{original}");
    let html = format!("https://gh-proxy.com/{original}");
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([
            (original.clone(), source(1, Reply::Interrupted)),
            (
                mirror1.clone(),
                source(40, Reply::Bytes([MSI, b"corrupt"].concat())),
            ),
            (mirror2.clone(), source(100, Reply::Bytes(MSI.to_vec()))),
            (unused, source(200, Reply::Bytes(MSI.to_vec()))),
            (
                html,
                Source {
                    sample: Some(b"<html>gateway</html>".to_vec()),
                    delay: 0,
                    reply: Reply::Interrupted,
                },
            ),
        ]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let output = format!("{RUNTIME_APPLICATION_UPDATES_DIR_PATH}/source-test/{NAME}");
    let hash = format!("{:x}", Sha256::digest(MSI));
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    downloadUpdatePackage(
        &original,
        &output,
        NAME,
        &context,
        HttpDownloadControl::new(),
        Some(&hash),
        move |event| sink.lock().unwrap().push(event),
    )
    .await
    .unwrap();
    assert_eq!(
        *host.downloads.lock().unwrap(),
        [original, mirror1, mirror2]
    );
    assert_eq!(fixture.storage.readBytes(&output).unwrap(), MSI);
    assert_eq!(fixture.storage.pending.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.storage.discarded.load(Ordering::SeqCst), 2);
    assert_eq!(
        host.opened.load(Ordering::SeqCst),
        host.closed.load(Ordering::SeqCst)
    );
    assert_eq!(
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(
                event,
                FullUpdateProgressEvent::StageChanged {
                    stage: FullUpdateStage::SelectingSource,
                    ..
                }
            ))
            .count(),
        3
    );
}

/// All probes are concurrent and cancellation closes every pending request before any package is written.
#[tokio::test]
async fn cancellation_stops_parallel_probes_without_starting_a_download() {
    let fixture = Fixture::new();
    let url = packageUrl();
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([
            (
                url.clone(),
                Source {
                    sample: None,
                    delay: 0,
                    reply: Reply::Interrupted,
                },
            ),
            (
                format!("https://ghfast.top/{url}"),
                Source {
                    sample: None,
                    delay: 0,
                    reply: Reply::Interrupted,
                },
            ),
        ]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let control = HttpDownloadControl::new();
    let mut pending = Box::pin(GithubReleaseUtil::downloadAndPrepareFullUpdateControlled(
        url,
        NAME.into(),
        &context,
        control.clone(),
        |_| {},
    ));
    assertPending(pending.as_mut());
    assert_eq!(host.pending.lock().unwrap().len(), 2);
    assert_eq!(host.opened.load(Ordering::SeqCst), crate::UpdateSources::downloadSources().len());
    control.cancel();
    assert_eq!(pending.await.unwrap_err(), "UPDATE_CANCELLED");
    assert!(host.pending.lock().unwrap().is_empty());
    assert!(host.downloads.lock().unwrap().is_empty());
    assert_eq!(
        host.opened.load(Ordering::SeqCst),
        host.closed.load(Ordering::SeqCst)
    );
    fixture.assertOnlyOtherTask();
}

/// Exhausted sources never publish a package whose hash disagrees with authenticated release metadata.
#[tokio::test]
async fn exhausted_corrupt_sources_leave_no_installable_package() {
    let fixture = Fixture::new();
    let url = packageUrl();
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([(url.clone(), source(1, Reply::Bytes([MSI, b"bad"].concat())))]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let output = format!("{RUNTIME_APPLICATION_UPDATES_DIR_PATH}/source-test/{NAME}");
    let error = downloadUpdatePackage(
        &url,
        &output,
        NAME,
        &context,
        HttpDownloadControl::new(),
        Some(&format!("{:x}", Sha256::digest(MSI))),
        |_| {},
    )
    .await
    .unwrap_err();
    assert!(error.starts_with("UPDATE_INTEGRITY:"));
    assert!(!fixture.storage.exists(&output).unwrap());
    assert_eq!(fixture.storage.discarded.load(Ordering::SeqCst), 1);
    fixture.assertOnlyOtherTask();
}

/// A Host deadline terminates an unresponsive probe even when the transport emits no callbacks.
#[tokio::test]
async fn host_deadline_closes_a_stalled_probe() {
    let fixture = Fixture::new();
    let url = packageUrl();
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([(
            url.clone(),
            Source {
                sample: None,
                delay: 0,
                reply: Reply::Interrupted,
            },
        )]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let mut pending = Box::pin(crate::UpdateSources::ranked(
        &url,
        NAME,
        &context,
        HttpDownloadControl::new(),
        false,
        None,
    ));
    assertPending(pending.as_mut());
    assert_eq!(host.pending.lock().unwrap().len(), 1);
    host.clock.expire();
    let error = pending.await.unwrap_err();
    assert!(error.starts_with("Download source timed out"));
    assert!(host.pending.lock().unwrap().is_empty());
    assert_eq!(
        host.opened.load(Ordering::SeqCst),
        host.closed.load(Ordering::SeqCst)
    );
}

/// A valid package header followed by a deadline must never qualify a source for download.
#[tokio::test]
async fn timed_out_partial_200_sample_is_excluded_from_ranked_sources() {
    let fixture = Fixture::new();
    let url = packageUrl();
    let mirror = format!("https://ghfast.top/{url}");
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([
            (
                url.clone(),
                Source {
                    sample: None,
                    delay: 0,
                    reply: Reply::Interrupted,
                },
            ),
            (mirror.clone(), source(10, Reply::Bytes(MSI.to_vec()))),
        ]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let mut pending = Box::pin(crate::UpdateSources::ranked(
        &url,
        NAME,
        &context,
        HttpDownloadControl::new(),
        false,
        None,
    ));
    assertPending(pending.as_mut());
    let callbacks = host
        .pending
        .lock()
        .unwrap()
        .values()
        .next()
        .unwrap()
        .clone();
    (callbacks.head)(head(65536));
    (callbacks.bytes)(MSI[..8].to_vec());
    host.clock.expire();
    assert_eq!(pending.await.unwrap(), [mirror]);
    assert!(host.pending.lock().unwrap().is_empty());
    assert!(host.downloads.lock().unwrap().is_empty());
    assert_eq!(
        host.opened.load(Ordering::SeqCst),
        host.closed.load(Ordering::SeqCst)
    );
}

/// Even a clean EOF cannot validate an HTTP 200 sample shorter than its declared size.
#[tokio::test]
async fn truncated_200_sample_is_rejected_before_a_package_download() {
    let fixture = Fixture::new();
    let url = packageUrl();
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([(
            url.clone(),
            Source {
                sample: None,
                delay: 0,
                reply: Reply::Interrupted,
            },
        )]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let mut pending = Box::pin(crate::UpdateSources::ranked(
        &url,
        NAME,
        &context,
        HttpDownloadControl::new(),
        false,
        None,
    ));
    assertPending(pending.as_mut());
    let callbacks = host
        .pending
        .lock()
        .unwrap()
        .values()
        .next()
        .unwrap()
        .clone();
    (callbacks.head)(head(65536));
    (callbacks.bytes)(MSI[..8].to_vec());
    (callbacks.closed)(Ok(()));
    assert!(pending
        .await
        .unwrap_err()
        .starts_with("Incomplete download source sample"));
    assert!(host.downloads.lock().unwrap().is_empty());
    assert!(host.pending.lock().unwrap().is_empty());
}

/// A normal HTTP 200 response qualifies after delivering the entire bounded sample.
#[tokio::test]
async fn complete_200_sample_is_accepted_without_waiting_for_the_full_package() {
    let fixture = Fixture::new();
    let url = packageUrl();
    let host = Arc::new(SourcesHost {
        sources: BTreeMap::from([(
            url.clone(),
            Source {
                sample: None,
                delay: 0,
                reply: Reply::Interrupted,
            },
        )]),
        ..Default::default()
    });
    let context = fixture
        .context
        .clone()
        .withHttpHost(host.clone())
        .withHostRuntimeTaskSchedulerHost(host.clock.clone());
    let mut pending = Box::pin(crate::UpdateSources::ranked(
        &url,
        NAME,
        &context,
        HttpDownloadControl::new(),
        false,
        None,
    ));
    assertPending(pending.as_mut());
    let callbacks = host
        .pending
        .lock()
        .unwrap()
        .values()
        .next()
        .unwrap()
        .clone();
    host.clock.0.fetch_add(9_000, Ordering::SeqCst);
    (callbacks.head)(head(1024 * 1024));
    let mut sample = MSI.to_vec();
    sample.resize(64 * 1024, 0);
    (callbacks.bytes)(sample);
    assertPending(pending.as_mut());
    (callbacks.bytes)(vec![0; (512 - 64) * 1024]);
    assert_eq!(pending.await.unwrap(), [url]);
    assert!(host.pending.lock().unwrap().is_empty());
    assert_eq!(
        host.opened.load(Ordering::SeqCst),
        host.closed.load(Ordering::SeqCst)
    );
}

/// Downloads the public Android preview.48 delta through production ranking and checks its release hash.
#[tokio::test]
#[ignore = "downloads a public 14 MB release asset over the real network"]
async fn public_preview48_android_update_uses_real_http_and_verified_patch() {
    let fixture = Fixture::new();
    let context = fixture
        .context
        .clone()
        .withHttpHost(Arc::new(operit_host_native_http::NativeHttpHost::new()))
        .withHostRuntimeTaskSchedulerHost(Arc::new(
            operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
        ));
    let base = "https://github.com/AAswordman/Operit2-nightly/releases/download/v2.0.0-preview.48/";
    let manifestName = "operit2-app-android-arm64-v8a-2.0.0-preview.48.apk.update.json";
    let manifestUrl = format!("{base}{manifestName}");
    let sources = crate::UpdateSources::ranked(
        &manifestUrl,
        manifestName,
        &context,
        HttpDownloadControl::new(),
        false,
        None,
    )
    .await
    .unwrap();
    eprintln!("Reachable real manifest sources: {sources:#?}");
    let manifest = Arc::new(Mutex::new(Vec::new()));
    let sink = manifest.clone();
    crate::UpdateHttp::request(
        context.httpHost.clone().unwrap(),
        updateHttpRequest(&sources[0], "GET"),
        HttpDownloadControl::new(),
        move |event| {
            match event {
                UpdateHttpEvent::Head(head) => {
                    eprintln!("Real manifest GET status: {}", head.statusCode);
                    assert_eq!(head.statusCode, 200);
                }
                UpdateHttpEvent::Bytes(bytes) => sink.lock().unwrap().extend(bytes),
            }
            Ok(())
        },
    )
    .await
    .unwrap();
    let manifest: serde_json::Value = serde_json::from_slice(&manifest.lock().unwrap()).unwrap();
    assert_eq!(manifest["version"], "2.0.0-preview.48");
    let patch = &manifest["patches"][0];
    let name = patch["assetName"].as_str().unwrap();
    let hash = patch["sha256"].as_str().unwrap();
    assert_eq!(
        hash,
        "65942315bf2ab468f2019ccbc354bd8e4e5a823f7e1b4d2aa729a49bc34aafe7"
    );
    let output = format!("{RUNTIME_APPLICATION_UPDATES_DIR_PATH}/live-source-test/{name}");
    downloadUpdatePackage(
        &format!("{base}{name}"),
        &output,
        name,
        &context,
        HttpDownloadControl::new(),
        Some(hash),
        |_| {},
    )
    .await
    .unwrap();
    let bytes = fixture.storage.readBytes(&output).unwrap();
    assert_eq!(bytes.len() as u64, patch["size"].as_u64().unwrap());
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), hash);
    eprintln!("Verified real patch: {} bytes, SHA-256 {hash}", bytes.len());
}
