//! Gateway round-trip latency benchmark. Not part of the default suite; run
//! it explicitly with:
//!
//! ```text
//! cargo test --manifest-path apps/cli/Cargo.toml gateway_bench \
//!     -- --ignored --nocapture --test-threads=1
//! ```
//!
//! The bench spawns the real `gateway run --no-listen` binary against an
//! isolated identity (own config/data/runtime dirs plus a private session
//! bus) and measures how long one client message takes to come back:
//!
//! 1. raw Unix-socket echo, one connection per message (protocol shape)
//! 2. raw Unix-socket echo, one persistent connection
//! 3. gateway `ping` control op (full transport, zero Core work)
//! 4. `proxy-call` of an in-memory generated method (`getAiPermissionMode`)
//! 5. `proxy-call` of an in-memory flow snapshot (`chatHistoriesFlowSnapshot`)
//! 6. light `run` command (`version`) as the realistic command-shaped RTT
//! 7. watch push latency: `chat new` mutation until the pushed event lands
//!
//! It mutates process environment variables; keep `--test-threads=1` so no
//! other test observes the mutated environment.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::core_proxy::CliCoreBackend;
use crate::gateway::GatewayCoreLinkClient;
use operit_proxy_local::GeneratedCoreProxy;

/// One latency sample set with the percentiles that matter for a 0.5ms budget.
fn print_stats(label: &str, mut samples: Vec<Duration>) {
    samples.sort();
    let count = samples.len();
    if count == 0 {
        println!("{label:<46} no samples");
        return;
    }
    let sum: Duration = samples.iter().sum();
    let pick = |fraction: f64| -> Duration {
        let index = ((count as f64 * fraction) as usize).min(count - 1);
        samples[index]
    };
    let micros = |value: Duration| value.as_nanos() as f64 / 1_000.0;
    println!(
        "{label:<46} n={count:<5} min={:7.1} p50={:7.1} p90={:7.1} p99={:7.1} max={:7.1} mean={:7.1} (µs)",
        micros(samples[0]),
        micros(pick(0.50)),
        micros(pick(0.90)),
        micros(pick(0.99)),
        micros(samples[count - 1]),
        micros(sum / count as u32),
    );
}

/// Runs `body` `rounds` times sequentially, collecting one duration per round.
async fn measure<T, R>(rounds: usize, mut body: impl FnMut() -> R) -> Vec<Duration>
where
    R: std::future::Future<Output = T>,
{
    let mut samples = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        let started = Instant::now();
        body().await;
        samples.push(started.elapsed());
    }
    samples
}

/// Echo server answering exactly one message per connection (the control
/// protocol's connection shape).
async fn spawn_echo_one_connection_per_message(socket: &Path) -> tokio::task::JoinHandle<()> {
    let listener = tokio::net::UnixListener::bind(socket).expect("echo socket bind");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break };
            let mut buffer = vec![0u8; 512];
            if let Ok(read) = stream.read(&mut buffer).await {
                if read > 0 {
                    let _ = stream.write_all(&buffer[..read]).await;
                    let _ = stream.flush().await;
                }
            }
        }
    })
}

/// Echo server answering many messages over one persistent connection.
async fn spawn_echo_persistent(socket: &Path) -> tokio::task::JoinHandle<()> {
    let listener = tokio::net::UnixListener::bind(socket).expect("echo socket bind");
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else { break };
            let (read_half, mut write_half) = tokio::io::split(stream);
            let mut reader = BufReader::new(read_half);
            tokio::spawn(async move {
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            if write_half.write_all(line.as_bytes()).await.is_err() {
                                break;
                            }
                            let _ = write_half.flush().await;
                        }
                    }
                }
            });
        }
    })
}

/// Sends one newline-framed JSON control request and reads one response line.
async fn raw_request(
    socket: &Path,
    identity_id: &str,
    op: &str,
    argv: Vec<String>,
    payload: serde_json::Value,
) -> Result<serde_json::Value, String> {
    let mut stream = UnixStream::connect(socket)
        .await
        .map_err(|error| format!("bench connect failed: {error}"))?;
    let request = serde_json::json!({
        "op": op,
        "argv": argv,
        "identityId": identity_id,
        "payload": payload,
    })
    .to_string()
        + "\n";
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| format!("bench write failed: {error}"))?;
    stream
        .flush()
        .await
        .map_err(|error| format!("bench flush failed: {error}"))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(30), reader.read_line(&mut line))
        .await
        .map_err(|_| "bench response timed out".to_string())?
        .map_err(|error| format!("bench read failed: {error}"))?;
    if read == 0 {
        return Err("bench connection closed without a response".to_string());
    }
    serde_json::from_str(line.trim()).map_err(|error| format!("bench response parse: {error}"))
}

/// Writes one prebuilt newline-framed request over a fresh connection and
/// reads one response line, without re-encoding the request per sample.
async fn raw_send_line(socket: &Path, request: &str) -> Result<(), String> {
    let mut stream = UnixStream::connect(socket)
        .await
        .map_err(|error| format!("bench connect failed: {error}"))?;
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| format!("bench write failed: {error}"))?;
    stream
        .flush()
        .await
        .map_err(|error| format!("bench flush failed: {error}"))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(30), reader.read_line(&mut line))
        .await
        .map_err(|_| "bench response timed out".to_string())?
        .map_err(|error| format!("bench read failed: {error}"))?;
    if read == 0 {
        return Err("bench connection closed without a response".to_string());
    }
    Ok(())
}

/// Reads one newline-framed JSON response from an open stream connection.
async fn raw_read_frame<R>(reader: &mut BufReader<R>) -> Option<serde_json::Value>
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut line = String::new();
    let read = tokio::time::timeout(Duration::from_secs(30), reader.read_line(&mut line))
        .await
        .ok()?
        .ok()?;
    if read == 0 {
        return None;
    }
    serde_json::from_str(line.trim()).ok()
}

/// A running gateway child plus the paths it owns.
struct BenchGateway {
    child: Child,
    control_socket: PathBuf,
    identity_id: String,
    client: GatewayCoreLinkClient,
    dbus_pid: Option<u32>,
    root: PathBuf,
}

impl BenchGateway {
    /// Prepares the isolated environment and starts one gateway child.
    async fn start() -> Option<BenchGateway> {
        let binary = std::env::current_exe()
            .ok()?
            .ancestors()
            .nth(2)
            .map(|dir| dir.join("operit2"))
            .filter(|path| path.is_file())?;
        let root = std::env::temp_dir().join(format!("operit-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("config")).expect("bench config dir");
        std::fs::create_dir_all(root.join("data")).expect("bench data dir");
        std::fs::create_dir_all(root.join("run")).expect("bench run dir");
        std::fs::create_dir_all(root.join("state")).expect("bench state dir");

        // The Linux host hard-requires D-Bus; give the gateway a private bus.
        let dbus_socket = root.join("run").join("dbus.sock");
        let _ = std::fs::remove_file(&dbus_socket);
        let dbus = Command::new("dbus-daemon")
            .args([
                "--session",
                "--fork",
                &format!("--address=unix:path={}", dbus_socket.display()),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        if !dbus.status.success() {
            eprintln!("bench skipped: dbus-daemon could not start");
            return None;
        }
        let dbus_pid: Option<u32> = String::from_utf8_lossy(&dbus.stdout)
            .trim()
            .lines()
            .last()
            .and_then(|line| line.trim().parse().ok());
        let bus_address = format!("unix:path={}", dbus_socket.display());
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &bus_address);
        std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", &bus_address);

        // Isolated identity + no proxy hijack of 127.0.0.1 endpoints.
        std::env::set_var("OPERIT_CLI_CONFIG_DIR", root.join("config"));
        std::env::set_var("XDG_DATA_HOME", root.join("data"));
        std::env::set_var("XDG_RUNTIME_DIR", root.join("run"));
        std::env::set_var("XDG_STATE_HOME", root.join("state"));
        std::env::remove_var("http_proxy");
        std::env::remove_var("https_proxy");
        std::env::remove_var("HTTP_PROXY");
        std::env::remove_var("HTTPS_PROXY");
        std::env::remove_var("all_proxy");
        std::env::remove_var("ALL_PROXY");

        let stdout = std::fs::File::create(root.join("gateway.out")).expect("gateway stdout");
        let stderr = std::fs::File::create(root.join("gateway.err")).expect("gateway stderr");
        let mut child = Command::new(&binary)
            .args(["gateway", "run", "--no-listen"])
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .expect("gateway child spawn");

        // Attach retry loop: the child needs several seconds to start its Core.
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut attach_attempts = 0usize;
        let client = loop {
            if Instant::now() > deadline {
                eprintln!("bench gateway did not become ready");
                let _ = child.kill();
                eprintln!(
                    "gateway stderr tail: {}",
                    std::fs::read_to_string(root.join("gateway.err")).unwrap_or_default()
                );
                return None;
            }
            match crate::gateway::attach_gateway_client().await {
                Some(client) => {
                    eprintln!("attach succeeded after {attach_attempts} attempts");
                    break client;
                }
                None => {
                    attach_attempts += 1;
                    tokio::time::sleep(Duration::from_millis(300)).await;
                }
            }
        };
        // Resolve the control endpoint exactly the way attached clients do.
        let control_socket =
            operit_host_native_common::GatewayControlClient::gateway_control_socket_path();
        let identity_id = crate::bootstrap::active_cli_identity().0.id;
        let socket_deadline = Instant::now() + Duration::from_secs(10);
        while !control_socket.exists() {
            if Instant::now() > socket_deadline {
                eprintln!("bench control socket never appeared at {}", control_socket.display());
                let _ = child.kill();
                return None;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Some(BenchGateway {
            child,
            control_socket,
            identity_id,
            client,
            dbus_pid,
            root,
        })
    }

    /// Stops the child, the private bus, and the isolated tree.
    async fn shutdown(mut self) {
        let _ = raw_request(
            &self.control_socket,
            &self.identity_id,
            "shutdown",
            Vec::new(),
            serde_json::Value::Null,
        )
        .await;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => break,
                _ => std::thread::sleep(Duration::from_millis(100)),
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(pid) = self.dbus_pid {
            let _ = Command::new("kill")
                .arg(pid.to_string())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        if std::env::var_os("OPERIT_BENCH_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

/// Opens a chatHistoriesFlow watch, then times `chat new` mutations until the
/// pushed events land on the watch connection.
async fn measure_push_latency(
    gateway: &BenchGateway,
    proxy: &mut GeneratedCoreProxy<CliCoreBackend>,
) {
    use operit_link::{CoreValue, CoreWatchRequest};

    let mut stream = match UnixStream::connect(&gateway.control_socket).await {
        Ok(stream) => stream,
        Err(error) => {
            println!("push latency skipped: connect failed: {error}");
            return;
        }
    };
    let watch = CoreWatchRequest::new(
        "bench-push-watch",
        "core/chatRuntimeHolderMain",
        "chatHistoriesFlow",
        CoreValue::emptyMap(),
    );
    let open_request = serde_json::json!({
        "op": "proxy-watch-open",
        "identityId": gateway.identity_id,
        "payload": watch,
    })
    .to_string()
        + "\n";
    if stream.write_all(open_request.as_bytes()).await.is_err() {
        println!("push latency skipped: open write failed");
        return;
    }
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    // Open ack, then the initial snapshot frame.
    let Some(ack) = raw_read_frame(&mut reader).await else {
        println!("push latency skipped: no open ack");
        return;
    };
    if ack.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
        println!("push latency skipped: open refused: {ack}");
        return;
    }
    let Some(snapshot) = raw_read_frame(&mut reader).await else {
        println!("push latency skipped: no snapshot");
        return;
    };
    if snapshot["payload"]["kind"].as_str() != Some("item") {
        println!("push latency skipped: unexpected first frame: {snapshot}");
        return;
    }

    let mut samples = Vec::new();
    for _ in 0..8 {
        let started = Instant::now();
        let response = raw_request(
            &gateway.control_socket,
            &gateway.identity_id,
            "run",
            vec!["chat".to_string(), "new".to_string(), "--json".to_string()],
            serde_json::Value::Null,
        )
        .await;
        if response.is_err() {
            println!("push latency aborted: chat new failed: {response:?}");
            return;
        }
        // Read frames until the next pushed item after the mutation.
        loop {
            let Some(frame) = raw_read_frame(&mut reader).await else {
                println!("push latency aborted: watch stream ended");
                return;
            };
            let kind = frame["payload"]["kind"].as_str();
            if kind == Some("item") {
                break;
            }
            if kind == Some("closed") {
                println!("push latency aborted: watch closed");
                return;
            }
        }
        samples.push(started.elapsed());
    }
    print_stats("watch push: chat new -> event", samples);
    // Cancel the watch so the server side does not leak the connection.
    let _ = write_half.shutdown().await;
}

#[tokio::test]
#[ignore = "latency benchmark; run explicitly with --ignored --nocapture --test-threads=1"]
async fn gateway_roundtrip_latency_bench() {
    let Some(gateway) = BenchGateway::start().await else {
        eprintln!("bench skipped: environment could not be prepared");
        return;
    };
    println!("gateway ready (pid {:?})", gateway.child.id());

    // 1+2: raw socket floors with the two connection shapes.
    let per_message_socket = gateway.root.join("run").join("echo-per-message.sock");
    let persistent_socket = gateway.root.join("run").join("echo-persistent.sock");
    let _echo_server = spawn_echo_one_connection_per_message(&per_message_socket).await;
    let _echo_server_persistent = spawn_echo_persistent(&persistent_socket).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let samples = measure(2000, || async {
        let mut stream = UnixStream::connect(&per_message_socket).await.unwrap();
        stream.write_all(b"ping\n").await.unwrap();
        stream.flush().await.unwrap();
        let mut buffer = [0u8; 16];
        stream.read(&mut buffer).await.unwrap();
    })
    .await;
    print_stats("raw uds echo, conn per message", samples);
    let samples = measure(2000, || async {
        let mut stream = UnixStream::connect(&persistent_socket).await.unwrap();
        stream.write_all(b"ping\n").await.unwrap();
        stream.flush().await.unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
    })
    .await;
    print_stats("raw uds echo, persistent conn", samples);

    // 3: full transport via the `ping` control op (no Core work).
    let socket = gateway.control_socket.clone();
    let identity_id = gateway.identity_id.clone();
    let samples = measure(1000, || {
        raw_request(&socket, &identity_id, "ping", Vec::new(), serde_json::Value::Null)
    })
        .await;
    print_stats("gateway ping (fresh conn each)", samples);

    // 4+5: generated proxy-call of in-memory Core methods.
    let mut proxy = GeneratedCoreProxy::new(CliCoreBackend::Remote(gateway.client.clone()));
    match proxy
        .permissions_tool_permission_system()
        .getAiPermissionMode()
        .await
    {
        Ok(mode) => println!("sanity: ai permission mode = {}", mode.name()),
        Err(error) => println!("sanity warning: getAiPermissionMode failed: {error}"),
    }
    let mut samples = Vec::with_capacity(500);
    for _ in 0..500 {
        let started = Instant::now();
        let _ = proxy
            .permissions_tool_permission_system()
            .getAiPermissionMode()
            .await;
        samples.push(started.elapsed());
    }
    print_stats("proxy-call getAiPermissionMode", samples);
    let mut samples = Vec::with_capacity(300);
    for _ in 0..300 {
        let started = Instant::now();
        let _ = proxy
            .chat_runtime_holder_main()
            .chatHistoriesFlowSnapshot()
            .await;
        samples.push(started.elapsed());
    }
    print_stats("proxy-call chatHistoriesFlowSnapshot", samples);

    // 6: realistic command-shaped RTT.
    let mut samples = Vec::with_capacity(200);
    for _ in 0..200 {
        let started = Instant::now();
        let _ = proxy.runCoreCommand(&["version".to_string()]).await;
        samples.push(started.elapsed());
    }
    print_stats("run command 'version'", samples);

    // 7: watch push latency - mutate chat state and time the pushed event.
    measure_push_latency(&gateway, &mut proxy).await;

    // 8: sustained sequential proxy-calls in batches — per-batch percentiles
    // must stay flat, proving O(n) total with no per-call degradation over time.
    println!("sustained proxy-calls, 5 batches of 1000:");
    for batch in 0..5 {
        let mut samples = Vec::with_capacity(1000);
        for _ in 0..1000 {
            let started = Instant::now();
            let _ = proxy
                .permissions_tool_permission_system()
                .getAiPermissionMode()
                .await;
            samples.push(started.elapsed());
        }
        print_stats(&format!("  batch {} / 5", batch + 1), samples);
    }

    // 9: payload scaling — one prebuilt request per size, fresh connection per
    // sample; RTT must grow linearly with frame size (transport O(n)).
    for size in [1_024usize, 16_384, 131_072, 524_288] {
        let request = serde_json::json!({
            "op": "ping",
            "argv": Vec::<String>::new(),
            "identityId": gateway.identity_id,
            "payload": serde_json::Value::String("x".repeat(size)),
        })
        .to_string()
            + "\n";
        let samples = measure(60, || {
            raw_send_line(&gateway.control_socket, &request)
        })
        .await;
        print_stats(
            &format!("ping RTT, frame ≈ {} KiB", request.len() / 1024),
            samples,
        );
    }

    gateway.shutdown().await;
}
