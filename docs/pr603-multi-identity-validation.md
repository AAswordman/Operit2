# Multi-identity gateway and live switch integration

PRs #599, #602 and #603 from h4rm00n are retained as merge ancestry. The follow-up integration keeps their lazy multi-identity ownership and live client replacement, using the standard binary CoreLink transport already implemented on this branch.

## Behavior

- One gateway serves a configured runtime/workspace storage profile. Endpoint namespaces include the complete storage roots, so identical identity names in different profiles cannot collide. Windows named pipes include the same ownership namespace.
- An admission request assembles a target identity once, takes its exclusive owner lock and returns its standard Link endpoint. Application calls, snapshots, watches, pushes and CLI command streams use existing CoreLink messages over persistent binary connections. There is no JSON proxy data path, Base64 proxy envelope or legacy endpoint fallback.
- Live desktop switching validates both roots, admits the target before replacing dispatch, serializes selection changes and restores the old selection if persistence fails. Embedded Hosts explicitly declare their restart requirement. Actual switch errors propagate without an automatic restart.
- FFI calls, snapshots and stream openings capture their identity client at submission. Existing calls and streams retain their original owner.
- Browser/Compose/notification owner interactions are partitioned by runtime. Old owner subscriptions are retired before dispatch changes; pairing dialogs and retained preference observers are rebound. Work snapshots and stop operations enforce runtime ownership. Provider check-in preferences, authorization, loops and usage probing use the requesting storage host.
- Gateway logs are process-owned files under its profile endpoint directory, rather than the first identity's log directory. App, CLI and TUI admission opens a persistent standard Link connection, including while the frontend is idle. Connections and authenticated remote peers do not control the process lifetime. The gateway keeps running until an explicit stop — the `shutdown` control operation (`operit2 gateway stop`, the TUI's `/exit core`, the app tray's stop-core exit, or restart-to-install), Ctrl+C in a foreground run, or a host termination signal. A later frontend attaches to the surviving gateway instead of starting a fresh one. Explicit foreground `link listen` remains owned by its invoking process.
- Restart-to-install requests gateway shutdown through the platform Host before closing the frontend, allowing the installer helper waiting on the gateway PID to proceed. Shutdown failures keep the update frontend open and surface the error; failed protocol probes are never treated as successful shutdowns.

## Validation

- Windows CLI test-target check and desktop bridge library check passed before the final main merge.
- Standard Link tests: 7 passed, covering shared binary data, cancellation, framing, persistent calls, streams and endpoint ownership.
- Production transport fixture: 19 passed, 1 ignored, including a blocked call alongside active streams.
- Flutter FFI stress, bootstrap and identity transaction checks: 13 passed, 1 Unix-only test skipped on Windows. Owner delivery, notification and switch tests: 18 passed.
- Two bridge regressions passed: captured call/stream ownership and rejection of foreign owner acknowledgements/responses.
- Focused Dart analysis: no issues. Linux runner C++ syntax check passed.
- Linux release bridge check and real AOT Core-to-App run passed. The helper admitted a fresh identity with 8 concurrent requests, confirmed exactly one Core, checked two real chat stores in both directions, rejected an unsafe identity and rejected an already-held identity owner lock. Test chats were deleted before latency measurement.

The reproducible command on Linux is `python tools/benchmarks/benchmark_gateway_app.py --aot --binary <release-operit2> --output <result.json>`. The harness uses a private D-Bus, disposable explicit storage profile, production Core, binary Link, production FFI and App Dart proxy in an AOT Flutter host. It does not render widgets.

| Real Core operation | Single request p50 | 100 concurrent, whole batch median | Batch range, 10 batches |
| --- | ---: | ---: | ---: |
| Permission read | 1.899 ms | 4.459 ms | 3.604–5.783 ms |
| Chat history snapshot | 1.863 ms | 3.982 ms | 3.563–4.890 ms |

Raw measurements are in `docs/validation/pr603/`. These results meet the approximate batch target, with an observed permission tail above 5 ms; they do not establish a hard latency bound. An earlier run retained the isolation test chats and measured larger history payloads at 6–7 ms per batch; the final run clears those chats to match the prior empty-history baseline.

Installed GUI interaction, macOS compilation/signing and mobile runtime behavior were not exercised. A direct `core/Cargo.toml` unit-test invocation was blocked by its existing serde_json 1.0.149/1.0.150 dependency split; the bridge dependency graph compiled and exercised the owner-isolation regression instead.
