# PR #599 runtime gateway integration and latency validation

The integration keeps identity-scoped Core ownership and mandatory Linux/macOS desktop gateway attachment. The App starts the gateway entry point shipped in its own distribution with an explicit identity/runtime/workspace profile. It never requires a separately installed CLI or rewrites that CLI's storage configuration. Linux uses the small bundled launcher and existing bridge library. macOS dispatches `gateway` through the same statically linked App Core before creating Flutter.

Chat delegates receive storage before construction; cloned message processors retain their own model and function settings. The coordinator receives the same history and hook dependencies. Cancellation identifies its runtime before looking up a chat operation. Browser owner hosts are shared by the Flutter bridge and App-launched gateway, preserving upload validation and resource resolution; standalone CLI browser automation keeps its native host.

## Standard Link transport

The previous gateway proxy protocol has been deleted: there are no gateway
`proxy-call`, `proxy-watch-*`, or `proxy-push-*` operations, Base64 payloads,
JSON watch/push envelopes, or legacy payload decoders. The separate JSON
`run-stream` command transport has also been removed. CLI command progress now
uses the generated `runCoreCommandStream` through standard Link Watch messages
and the same consumer used by local execution.

The private binary endpoint carries the existing `CoreLinkRequest` and
`CoreLinkResponse` schema with the existing Link codec. The server delegates
Call, Watch and Push lifecycle/order to `CoreLinkSession`. Its carrier adapter
only handles the standard four-byte length prefix and bounded byte-stream reads;
it defines no additional operation or application payload envelope.

Ordinary calls and snapshots multiplex over one persistent binary connection
shared by client clones. The server executes independent requests concurrently;
Watch/Push lifecycle and ordering remain owned by `CoreLinkSession`. Ready
standard frames are coalesced into socket writes without a new batch envelope.
Reads retain coalesced frames rather than performing two reads per small frame.
The RPC admission bound is 1,024 in-flight requests. Cancellation consumes the
original correlation's eventual reply without replaying the operation.
Transport failure terminates pending requests and does not silently reconnect.
Watches and pushes retain dedicated connections for their lifetimes.

The production FFI uses four persistent consumers on the existing Host executor,
bounded ingress and active-request counts, concurrent request polling, and
batched ready responses. A blocking call leaves the other consumers and stream
owner available. The Dart transport submits directly after initialization,
avoiding an additional await of the already established connection.

Owned Link decoding retains binary fields as slices of the socket receive
allocation. The production Rust-to-Dart FFI can share those retained bytes.
The cross-process socket remains a kernel transport: this is not a claim of
cross-process shared memory or completely zero-copy transmission.

Six adapter tests cover connection reuse, concurrent binary calls, original
service errors, standard Watch/Push lifecycle, cancellation, partial/coalesced
frames, invalid lengths and allocation identity during binary decoding.

## Latency measurement

Measured on 2026-12-01 on Windows and Fedora Linux 43 under WSL2. Each
request family warms up with 100 successful responses, then measures 1,000
sequential requests. Concurrent throughput warms one burst and measures ten
bursts of **100 independent requests**, timing from submission to completion of
all 100 decoded Dart responses. Complete response checks occur after each burst.
No service result is cached or replaced, and no synthetic batch API is used.

The release harness compiles the exact production App bridge, codec and logger
sources with Flutter AOT. Its only mock is the one-time platform bootstrap,
which supplies the real native fixture's function table. That fixture selects
the production gateway client and FFI implementation. The gateway runs the real
application Core with an isolated identity and explicit custom roots. Widget
rendering and model inference are outside the measurement.

| AOT release: complete Core → standard Link → FFI → App Dart path | Median total for 100 concurrent | Fastest batch | Slowest batch |
| --- | ---: | ---: | ---: |
| Permission read | 4.349 ms | 3.147 ms | 4.973 ms |
| Chat history snapshot | 3.878 ms | 3.565 ms | 4.854 ms |

All 20 measured bursts in the final reproduction completed below 5 ms. This is
an observed result on this machine, not a real-time guarantee: a preceding run
of the same final code recorded a 5.575 ms permission burst. The old JSON gateway
baseline took 59.0 ms and 24.4 ms respectively for 100 concurrent requests.

The final AOT sequential median is 1.873 ms for permission and 1.837 ms for
history, with p99 2.800/2.152 ms. Improving batch throughput does not establish a
1 ms bound for sequential round trips. The earlier test-VM measurements around
1 ms cannot be substituted for this release measurement.

A native-only standard Link measurement, excluding Dart/FFI, completed ten
100-request bursts with median 2.238 ms for permission and 1.862 ms for history
(range 1.609–2.838 ms across both workloads). This run preceded the final
coalesced-read optimization and is retained as stage-level evidence.
The native command-stream benchmark also checks `runCoreCommandStream` through
the shared production consumer; chat creation plus a database-driven history
event costs about 33 ms and must not be presented as raw transfer latency.

Flutter test-VM evidence is kept separately. The final Linux test-VM burst
medians were 23.553/17.993 ms; its single-call medians were 1.396/1.164 ms.
Windows FFI-only deterministic echo medians were 0.346/0.248/0.292 ms for
0/1 KiB/64 KiB; concurrent totals were 10.7/8.2/19.6 ms. These tests validate
transport integrity and finalizers under a debug/JIT VM; the native source is
release code. They are not the AOT release acceptance result.

## Validation

- Six standard Link adapter tests passed: binary identity, fragmented/coalesced
  frames, bounds, connection reuse, 100 concurrent calls, original service errors,
  Watch/Push lifecycle, and cancellation without blocking an independent call.
- Windows production FFI/Dart stress suite: six passed, one Unix gateway-only
  test skipped. Covers concurrent bytes and slices under allocation pressure,
  stream delivery/cancellation, source errors/panics and persisted failure logs.
- Native mixed-call/stream regression passed: a blocking call and blocking source
  both report ANR, while eight healthy streams and fast calls continue; recovery
  and closes pass. Its maximum healthy round was 1 ms in this run.
- Windows CLI tests compilation and desktop bridge `cargo check` passed.
- Real Linux release gateway, native benchmark, end-to-end test-VM benchmark and
  AOT release harness passed. The `--aot` reproduction helper was executed.
- Earlier runtime identity assembly, per-identity stores, browser upload and
  desktop launcher tests passed before the transport replacement.

## Reproduce

Prepare plugin/model assets and use FVM for Flutter commands. On Linux with D-Bus and the built CLI:

```sh
python tools/benchmarks/benchmark_gateway_app.py --aot --binary /absolute/path/to/operit2 --output /absolute/path/to/results.json
```

With `--aot`, the helper builds a minimal Linux Flutter release host using the
production App Dart sources; GTK build dependencies and `xvfb-run` are required.
Omit `--aot` for the Flutter test-VM benchmark. The helper creates a private D-Bus session and identity with custom storage roots, checks that standalone CLI configuration was not created, and always requests gateway shutdown. An isolated Flutter harness imports the exact App Dart sources while avoiding unrelated plugin asset build hooks.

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
