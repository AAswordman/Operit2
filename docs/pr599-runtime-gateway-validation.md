# PR #599 runtime gateway integration and latency validation

The integration keeps identity-scoped Core ownership and mandatory Linux/macOS desktop gateway attachment. The App starts the gateway entry point shipped in its own distribution with an explicit identity/runtime/workspace profile. It never requires a separately installed CLI or rewrites that CLI's storage configuration. Linux uses the small bundled launcher and existing bridge library. macOS dispatches `gateway` through the same statically linked App Core before creating Flutter.

Chat delegates receive storage before construction; cloned message processors retain their own model and function settings. The coordinator receives the same history and hook dependencies. Cancellation identifies its runtime before looking up a chat operation. Browser owner hosts are shared by the Flutter bridge and App-launched gateway, preserving upload validation and resource resolution; standalone CLI browser automation keeps its native host.

## Latency measurement

Measured on 2026-12-01 on this Windows machine and Fedora Linux 43 under WSL2. Each request family warms up with 100 successful responses, then measures 1,000 sequential requests in ten batches of 100. All responses are checked; byte assertions run outside the measured transfer interval. A separate burst submits 100 concurrent requests. Times are round trips ending at the production Dart App proxy; they exclude widget rendering and model inference. No absolute latency assertion turns OS scheduling noise into a flaky test.

| Path | p50 | p95 | p99 | Maximum |
| --- | ---: | ---: | ---: | ---: |
| Real Linux gateway → production FFI → App Dart: permission read | 1.193 ms | 1.580 ms | 2.111 ms | 3.087 ms |
| Real Linux gateway → production FFI → App Dart: chat history snapshot | 1.190 ms | 1.615 ms | 2.610 ms | 3.865 ms |
| Windows production FFI → App Dart, empty binary payload | 0.380 ms | 0.545 ms | 0.934 ms | 2.945 ms |
| Windows production FFI → App Dart, 1 KiB binary payload | 0.256 ms | 0.413 ms | 0.547 ms | 2.058 ms |
| Windows production FFI → App Dart, 64 KiB binary payload | 0.302 ms | 0.457 ms | 0.648 ms | 1.297 ms |

The Windows transport test uses a deterministic source instead of application business logic and excludes the gateway hop. The Linux end-to-end test uses a real gateway Core; only the native fixture's application wrapper selects the production gateway client. Native scheduling, framing, byte ownership, Dart ReceivePort delivery, and the App's FFI proxy remain production code.

A batch of 100 sequential gateway calls takes 117–151 ms for permission reads and 115–143 ms for history snapshots. Concurrent bursts of 100 complete in 59.0 ms and 24.4 ms respectively. These are batch totals, not per-request latencies. The Windows fixture completes concurrent bursts of 100 in 11.1–16.3 ms. Its stream of 100 items, including stream opening, completes in 7.9–15.2 ms across the tested sizes.

The separate native gateway benchmark reports permission p50/p99 0.458/0.848 ms and history snapshot p50/p99 0.436/0.760 ms. A command catalog query is slower (p50 1.146 ms), and `chat new` followed by a history event costs p50 35.3 ms because it includes database and command work. These business operations must not be presented as raw transfer latency.

The complete gateway/App path is close to a 1 ms typical round-trip target, with 2–4 ms tails in this run. It does not guarantee every request below 1 ms or a total of 1 ms for 100 requests. Results are development test-VM evidence, not an installed release App or a macOS measurement.

## Reproduce

Prepare plugin/model assets and use FVM for Flutter commands. On Linux with D-Bus and the built CLI:

```sh
python tools/benchmark_gateway_app.py --binary /absolute/path/to/operit2 --output /absolute/path/to/results.json
```

The helper creates a private D-Bus session and identity with custom storage roots, checks that standalone CLI configuration was not created, and always requests gateway shutdown. An isolated Flutter harness imports the exact App Dart sources while avoiding unrelated plugin asset build hooks.

For native-to-Dart transport and stress checks, run from `apps/flutter/app`:

```sh
OPERIT_FFI_STRESS_ROUNDS=3 OPERIT_FFI_BENCH_OUTPUT=/absolute/path/to/ffi.json \
fvm flutter test --no-pub --no-test-assets test/core/bridge/ffi_core_receiver_stress_test.dart
```

For the native gateway benchmark:

```sh
cargo build --manifest-path apps/cli/Cargo.toml --release --bin operit2
cargo test --manifest-path apps/cli/Cargo.toml --release --lib gateway_bench -- --ignored --nocapture --test-threads=1
```

Raw results are in `validation/pr599/`. The macOS entry point and signing/sandbox lifecycle require a macOS build/device check. Full desktop release packaging and UI browser interaction were not executed on this Windows host.
