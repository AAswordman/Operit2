# Optional app build features

The Android, Windows, Linux, macOS, iOS and OpenHarmony build scripts accept the
same three options. Existing platform signing and packaging requirements apply.

| Option | Default | Effect |
| --- | --- | --- |
| `--without-llama` | llama.cpp enabled | Does not fetch, compile or link llama.cpp/ggml |
| `--without-mnn` | MNN enabled | Does not fetch, compile or link MNN |
| `--enable-chat-message-projection` | projection disabled | Enables plugin transformations of displayed message text |

For example, from the repository root:

```powershell
.venv/Scripts/python.exe tools/build_scripts/build_flutter_android.py --without-llama --without-mnn
.venv/Scripts/python.exe tools/build_scripts/build_flutter_windows.py --without-llama --without-mnn
```

Each engine can also be disabled independently. Both switches leave the small
`operit_local_llm` C ABI adapter in the existing package layout. With both engines
disabled, it has no fetched engine dependencies and returns an explicit disabled
error. This does not disable platform speech hosts or remote model providers.

The underlying Cargo build reads `OPERIT_ENABLE_LLAMA` and `OPERIT_ENABLE_MNN`.
Both default to enabled. Accepted values are `1` / `0`, `true` / `false`, and
`ON` / `OFF`. Cargo tracks these environment variables, and the platform scripts
also update an ignored build input so the incremental Windows build notices a
switch change before deciding whether to run Cargo.

Direct Flutter builds use the compile-time Dart constant:

```powershell
fvm flutter build apk --dart-define=OPERIT_CHAT_MESSAGE_PROJECTION=false
```

`false` is already the default. Set it to `true` to restore projection. Disabling
projection renders canonical messages directly, opens no transform-revision
subscription and sends no display-projection RPCs. Edit, copy, persistence and
model-request data retain their existing canonical source. XML renderers and
plugin message slots such as the file-change summary remain available.

Focused projection tests cover both build modes:

```powershell
fvm flutter test test/transformed_chat_message_test.dart
fvm flutter test test/transformed_chat_message_test.dart --dart-define=OPERIT_CHAT_MESSAGE_PROJECTION=true
```

Local Windows checks exercised the no-engine C ABI library (10,752 bytes) and
compiled the C++ adapter with each engine enabled independently. They do not
constitute a packaged build on every platform or model-generation validation.
