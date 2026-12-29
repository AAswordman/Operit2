# operit-local-models

`operit-local-models` owns Operit's local model contracts. It is the sibling
crate to `operit-providers`: provider code talks to remote APIs and external
services, while this crate describes model files installed on the user's device
and the local inference sessions that consume them.

The crate implements STT/TTS asset management, model download, verification,
installation inventory and engine selection. Native inference and engine processes
belong to `operit-host-local-inference`; Core sends VFS file capabilities to that Host.

The crate intentionally models local assets, not cloud API providers. A model
entry names its kind, compatible engine, license, declared files, byte sizes,
checksums, and concrete source ids. Installation downloads the declared files,
verifies them, writes runtime data, and records the installed model in the
registry.

## Responsibilities

- Define local model manifests, file metadata, engine identifiers, model kinds,
  and installed registry records.
- Provide built-in manifest entries for local models shipped through external
  model repositories.
- Submit manifest-declared files to the injected `HttpHost` download manager
  and verify installed bytes against declared checksums.
- Verify and delete installed local models through registry-aware operations.
- Provide storage path helpers for model files under the runtime data tree.
- Define STT, TTS, and local chat inference session interfaces.
- Define `LocalModelRuntimeSupport`, the local-model-side contract implemented
  by `operit-runtime`.
- Keep model assets out of the application binary; models are installed as
  runtime data.

## Main Modules

- `src/LocalModelManifest.rs`: model kind, engine kind, manifest records, and
  file checksum helpers.
- `src/LocalModelCatalog.rs`: built-in local model manifests.
- `src/LocalModelHub.rs`: Hugging Face and ModelScope repository search, file
  tree inspection, and automatic driver manifest inference.
- `src/LocalModelDownload.rs`: manifest-driven local model installation and
  download progress mapping.
- `src/LocalModelRegistry.rs`: installed model records and registry snapshot
  queries.
- `src/LocalModelRegistryStore.rs`: registry persistence without creating a
  network client.
- `src/LocalModelStorage.rs`: storage path construction and path segment
  validation.
- `src/LocalInference.rs`: local STT, TTS, and chat request/session contracts.
- `src/runtime_support.rs`: runtime-owned operations requested by the local
  model crate.

## Built-in Catalog

The chat catalog contains 27 pinned entries, including the existing
`qwen3-0.6b-gguf` (llama.cpp, Q8_0) and `qwen3-0.6b-mnn` (MNN) bundles.
The additional single-file llama.cpp entries use Q4_K_M (Qwen3.8 uses
Unsloth's UD-Q4_K_M). Each entry pins a repository commit, published filename,
byte size, SHA-256, and model-specific license. Hugging Face sources also work
with the existing HF-Mirror selection. Quantizations come from author and
community repositories; the manifest homepage identifies the publisher.

| Family | Sizes |
| --- | --- |
| Qwen3.8 | 27B (16.46 GB weights; high-memory devices, text only) |
| Qwen3.5 | 0.8B, 2B, 4B (text only) |
| Qwen3 | 0.6B (GGUF/MNN), 1.7B, 4B, 8B |
| Qwen2.5 Instruct / Qwen2.5 Coder Instruct | 0.5B, 1.5B, 3B each |
| iFlytek Spark X2.6 | 1.7B, 4B |
| SmolLM2 Instruct / SmolLM3 | 135M, 360M, 1.7B / 3B |
| MiniCPM4 | 0.5B |
| Llama 3.2 Instruct | 1B, 3B |
| Gemma 3 IT | 1B |
| LiquidAI LFM2.5 Instruct | 1.2B |
| Microsoft Phi 4 Mini Instruct | 3.8B |

`src/LocalChatCatalog.rs` holds the additional GGUF entries. Small models appear
before the larger Qwen3.8 entry. File size describes the download, not total
runtime memory. Models are downloaded on demand and do not enlarge the app.
Spark X2.6 uses its published role tokens through a dedicated text prompt
formatter, since the pinned llama.cpp template formatter does not recognize
Spark's Jinja template. Its native regression checks can be run with:

```sh
c++ -std=c++17 -Wall -Wextra -Werror native/tests/spark_chat_template_test.cpp -o /tmp/operit-spark-chat-test
/tmp/operit-spark-chat-test
```

Hub imports recognize complete GGUF files and MNN text model bundles. GGUF
imports select one quantization, preferring Q4_K_M; split GGUF shards are not
supported. MNN bundles must include their external embeddings unless the
model uses tied embeddings in the weight file.

The speech catalog includes Sherpa ONNX models:

- `sherpa-onnx-streaming-zipformer-bilingual-zh-en-2023-02-20`: bilingual
  streaming STT on Windows, Linux, macOS, Android, OpenHarmony, and iOS.
- `vits-zh-aishell3-int8`: Chinese multi-speaker TTS.
- `sherpa-onnx-vits-zh-ll`: Chinese five-speaker TTS with Sherpa rule FSTs.
- `matcha-icefall-zh-baker`: Chinese single-speaker Matcha TTS with Sherpa
  rule FSTs and the k2-fsa Vocos vocoder.
- `kitten-nano-en-v0_8-int8`: English Kitten TTS.
- `sherpa-onnx-web-paraformer-small-zh-en`: browser Paraformer STT bundle.
- `sherpa-onnx-web-vits-piper-en-us-libritts-r-medium`: browser VITS TTS
  bundle with 904 speakers.
- Engine: `SherpaOnnx` version `1.13.2`.
- Licenses: model-specific; entries carry their own license field.
- Sources: pinned Hugging Face and ModelScope repositories (plus HF-Mirror
  resolution) with declared size and SHA-256 for every file.

Native Sherpa drivers and browser bundle drivers are separate enum variants.
Catalog status and installation both validate the current platform against the
driver variant, so a Web bundle cannot be selected by a desktop or mobile
runtime and a native model cannot be selected by the browser runtime.

Windows, Linux, macOS, Android, and OpenHarmony install a checksum-verified
engine archive for the exact platform and architecture. iOS links the official
Sherpa ONNX and ONNX Runtime XCFrameworks into the signed application, and Web
uses the browser runtime carried by its installed model bundle. Embedded engine
targets still receive an installed engine registry record, but do not download
a second runtime archive during model installation.

On Unix desktops, `operit-host-local-inference` ensures the selected STT or TTS
executable has its owner execute bit before launching it. Runtime storage writes
preserve file contents without archive permission metadata, so this also repairs
engines installed by earlier versions while preserving their other permission bits.

Additional STT, TTS, chat, and embedding manifests can be added as catalog
entries or loaded by the runtime through the same manifest structure.

## Installation Model

`LocalModelInstaller` performs native filesystem installation for a runtime data
root:

1. Validate the manifest id, version, and relative file paths.
2. Submit all declared files to `HttpHost` with bounded concurrency, progress
   events, and a cancellation token.
3. Download into temporary files managed by the host.
4. Replace the target file after size and checksum validation.
5. Write the installed model registry record.

The same installer can verify installed files and delete an installed model
directory together with its registry record.

## Boundary

`operit-local-models` depends on the contracts in `operit-host-api`, but not on
any concrete Android, Apple, Linux, OpenHarmony, Windows, or web host.
It does not depend on `operit-runtime`, `operit-store`, `operit-tools`,
`operit-providers`, or UI code. Runtime-owned behavior is requested through
`LocalModelRuntimeSupport`.

`operit-providers` remains responsible for API providers, HTTP voice providers,
market API calls, and provider orchestration. Local engines such as Sherpa,
Piper, llama.cpp, and MNN belong behind this crate's local session contracts.

See `core/CRATE_BOUNDARIES.md` for the full dependency direction.

## Local chat inference and routing

In Settings > Local models, **Import from device** accepts one complete GGUF
chat model for llama.cpp or the files of an extracted, flat MNN text model bundle.
Select the MNN configuration, tokenizer, weights, and any external embeddings
together. Import copies and checks the files in runtime storage on this device.
Deleting the installed copy removes its catalog entry and leaves the selected
original files on the device.

After importing or downloading a chat model, open **Run and configure**, set
CPU threads and (for llama.cpp) context/batch sizes, and run a prompt.
**Use for chat** saves its runtime settings and selects it for the CHAT function.
The device keeps one model and its latest evaluated token sequence in memory.
GGUF reuses matching prompt tokens and evaluates the last input token for fresh
logits. MNN reuses its state when the new prompt extends the complete evaluated
sequence. The reported `inputTokens` includes `cachedInputTokens`.
**Release model memory** stops pending local inference and frees both the KV cache
and the model weights. Inference is serialized and runs off the runtime event loop.

Weights, partial downloads, model caches, custom imported manifests, and the
installation registry belong to this CoreNode. `runtime/models/local/**` and
`runtime/config/preferences/local_model_registry.preferences.json` are excluded
from Space file synchronization. Sharing a provider/model reference does not
copy a model bundle to other devices.

Each installed chat model receives an opaque inference Binding. A saved model
profile carries this Binding alongside its `modelId@version` reference.
`ChatServiceCore.generateLocalLlm` uses `target:runtime.execute` route permission
to send only the prompt, generation settings, and model reference to the device
owning the Binding. The conversation and tools can remain on the calling node.
Installing the same model and version locally preserves an explicitly saved remote
inference Binding; changing the inference device requires an explicit selection.
The target resolves its own exact installed files. An unavailable remote owner
returns an error rather than silently choosing local weights.

Local chat uses the model's native tool protocol when its **Tool call** capability
is enabled. The provider sends structured tool definitions, assistant calls and
identified tool results to the inference Host. GGUF models use llama.cpp's Jinja
chat session and grammar-aware sampling; MNN models use their effective tokenizer
template with the same template-aware response parser. The Host returns a decoded
assistant `message` alongside the raw `text` and token counts. Core consumes its
content, reasoning and typed function calls without parsing application XML.

Disabling **Tool call** explicitly selects the existing Operit XML compatibility
protocol. Models whose template cannot represent native tools report that error;
the runtime does not switch protocols automatically. A model's own native syntax
can contain tags such as Qwen's `<tool_call>`; the model template and parser own
those tags, independently of Operit's `<tool><param>` compatibility format.

The current bridge returns a complete result, including input/output token
counts. It does not yet stream individual tokens or cancel native generation.
GPU backends, multimodal inputs, and split GGUF files are not supported.

## Building and testing the embedded engines

The platform Host's default `native-llm` feature builds CPU backends with CMake 3.22+,
a C++17 compiler, and Ninja for Android/OpenHarmony cross builds. The first native build downloads SHA-256 checked source archives
for llama.cpp `v1.0.0` and MNN `3.6.1`. Existing GGUF installations keep their
model files and use the updated embedded engine when the app reads the registry.
Set `OPERIT_LLAMA_SOURCE` and
`OPERIT_MNN_SOURCE` to pre-extracted source directories for offline builds.
Android builds require `ANDROID_NDK_HOME` (or `ANDROID_NDK_ROOT`/`ANDROID_NDK`);
OpenHarmony builds require `OHOS_NATIVE_HOME`. Their SDK CMake toolchains are
selected by build.rs. Actual native inference has been verified on Windows x64;
mobile and Apple targets still require device build/runtime validation.

Contract-only consumers can use `default-features = false`. WebAssembly does
not build or expose either native engine, but can call a native model device
through the same routed provider reference.

```powershell
cargo test --manifest-path core/Cargo.toml -p operit-local-models --lib
cargo test --manifest-path core/Cargo.toml -p operit-runtime --lib LocalLlmService::tests
```

Two ignored smoke tests use real local weights. Set `OPERIT_LLAMA_TEST_MODEL`
to a complete GGUF instruct model and `OPERIT_MNN_TEST_CONFIG` to an installed
MNN bundle's config.json, then run:

```powershell
cargo test --manifest-path core/Cargo.toml -p operit-local-models --lib native -- --include-ignored --nocapture --test-threads=1
```
