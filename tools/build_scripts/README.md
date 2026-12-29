# Operit2 build scripts

Local builds and GitHub Actions use the same Python entry points. Scripts are
named by their product, platform, or operation; there are no separate
`_action.py` / `_local.py` platform wrappers.

Build outputs and transient logs belong under `tools/release/work` and
`tools/release/dist`. Private credentials belong under `tools/release/secrets`.
These ignored directories are not used to store reusable build scripts.

Release package filenames use
`operit2-<product>-<platform>-<architecture>-<release-version>.<extension>`.
`release_artifacts.py` validates the shared App runtime and CLI version and keeps
prerelease identifiers and compound extensions intact. App packages for macOS
use `operit2-app-macos-universal-<sandbox|unsandbox>-<release-version>.zip`.
Sandbox App Store installers use the same naming rule with `.pkg`. macOS CLI
packages retain their target architecture and `.tar.gz` naming. Build and verification scripts must not write separate `.sha256`
files or `SHA256SUMS` lists for release packages. Verification results may
include hashes in the existing build manifest.

## Entry points

The standalone CLI executable and installed command remain `operit2` (`operit`
is also installed). Linux and Windows App bundles include a small native console
launcher named `operit2-cli` and a dedicated `operit-core` gateway launcher. Both load the existing Flutter bridge library's
`operit_desktop_cli_main` export; it does not link another Core or start Flutter.
Desktop runners forward headless subcommands to the CLI launcher; App startup and
desktop CLI/TUI gateway launches use `operit-core`. CMake builds the
bridge with `desktop-cli`, which links the shared CLI library without embedding
another copy of plugin assets. The CLI uses `data/flutter_assets` in the App.

`operit2 cli install` from the desktop distribution installs the small launcher
as `operit2` and `operit`, with a matching `.runtime` file binding each command to
the App directory. No Core DLL or resource tree is copied. These commands depend
on that App installation; update it through the desktop settings. Moving the App
requires reinstalling the command bindings. Standalone CLI archives remain
self-contained, keep the `operit2` name, and retain their own update mechanism.

Windows, Linux and macOS desktop frontends attach to the identity gateway. Startup uses
the entry point shipped in the same App and passes `OPERIT_GATEWAY_PROFILE`
with the exact identity and runtime/workspace base roots. This launch profile
is process-local and does not rewrite the standalone CLI's `storage.json`.
On macOS, the App's linked Core handles `gateway` before Flutter initialization;
no second statically linked CLI Core is packaged. Gateway host assembly reuses
the platform's complete native Host bundle, including screen capture and input.

- `build_flutter_<platform>.py`: Flutter builds for Android, iOS, Linux, macOS,
  OpenHarmony, and Windows.
- `build_cli_<platform>.py`: CLI builds for Linux, macOS, and Windows.
- `build_cli_current.py`: CLI build for the current host platform.
- `build_relay.py`: standalone Windows x86_64 and static musl Linux x86_64 relay archives, using the shared release version. Run on the target host; Linux requires `rustup target add x86_64-unknown-linux-musl`. Deployment scripts, documentation and a build manifest are included; credentials are generated only when deployed.
- `build_cli_linux_debian12.py`: glibc 2.36-compatible Linux CLI build inside a Debian 12 container (`containers/debian12/`). The image is provisioned through `podman run` + `commit`, avoiding kernel-overlayfs build-context mounts. The container builds in a workspace mirrored from the tracked files and prepares every ignored path itself, so the result does not depend on host-installed tools or generated state.
- `build_local.py`: existing current-host App/CLI/ESP32 dispatcher.
- `build_apple_release.py`: Apple release asset dispatcher.
- `build_esp32.py`: ESP32 firmware builder.
- `build_android_module.py`: forwards to `apps/android-module/build.py`, whose canonical output is a module folder.
- `build_android_module_release.py`: builds that folder and stages its installer ZIP as `operit2-module-android-arm64-v8a-<release-version>.zip`.
- `check_build_environment.py`: shared local/CI environment checker.
- `common.py`, `cli_common.py`, and `appstore_connect_common.py`: shared helpers.

App/full release runs and Android Flutter Build in GitHub Actions include both
the ordinary Android APK and the Android module ZIP. They build serially using
the same platform build name/number and separate `operitRuntime` values. The
module's `module.prop` uses the shared Cargo release version and the Flutter
build number as `versionCode`. The folder is retained under
`tools/release/work/android-module/module-arm64-v8a`; only the installer ZIP is
staged in `tools/release/dist`. Its root directly contains `module.prop`.

To build only the module release using the current version sources:

```powershell
.venv/Scripts/python.exe tools/build_scripts/build_android_module_release.py --enforce-lockfile
```

The same Android signing material and build prerequisites as the ordinary APK
are required. This command builds packages without installing them on a phone.

## Windows PowerShell 7 runtime

The Windows App downloads the pinned PowerShell 7 ZIP from GitHub Releases on
first use of the `powershell` terminal. The Windows host verifies SHA-256 before
extracting it into `cache/powershell` under the runtime storage root. Subsequent
sessions use the installed copy offline. Opening the terminal again after a
network failure resumes the partial download. Connection, read-idle, and total
download deadlines are 15 seconds, 30 seconds, and 10 minutes, respectively.

The CLI ZIP includes the same self-contained distribution under `powershell/`
for offline use. Windows PowerShell 5.1 remains in use for internal Windows
system integration scripts. For standalone development binaries (including
Rust terminal tests), run
`.venv/Scripts/python.exe tools/build_scripts/windows_powershell.py --destination <binary-directory>`.
Rust test executables run from `target/debug/deps`, so stage their runtime there.

## Windows local inference

CMake runs `PatchMnnBuild.cmake` before reading MNN's build rules on each
configuration. This covers downloads, cached trees and directories supplied
through `OPERIT_MNN_SOURCE`. The parent project supplies MSVC's `/utf-8` option
for C and C++. The patch removes MNN's duplicate charset settings to prevent
compiler error D8016.

## Windows Bash runtime

Windows App MSI and CLI ZIP packages include Bash and common Unix commands
selected from checksum-pinned PortableGit under `bash/`, including their transitive
DLL dependencies, terminal descriptions, and upstream licenses. Git, Git GUI,
Perl, Vim aliases, and development files are excluded. The Windows host starts
`bash/bin/bash.exe` beside the executable and does not require a system Git
installation or Git on PATH. Both x86_64 and aarch64 CLI packages stage their
corresponding runtime. Flutter's normal Windows CMake build stages the runtime
for Debug, Profile and Release, including `fvm flutter run -d windows`. This is
an independent incremental target; Dart-only builds do not recopy a complete
runtime or rebuild Rust to prepare Bash. Missing required runtime files trigger
preparation again. The same preparation script can stage standalone development
binaries with `.venv/Scripts/python.exe tools/build_scripts/windows_bash.py --destination <binary-directory>`.

## Generated plugin assets

Every App/CLI build prepares ToolPkg files from `plugins/packages/`
in `core/crates/runtime/application/assets/plugins/{buildin,external}`.
`prepare_plugin_assets()` in `common.py` runs
`plugins/tools/sync_plugin_packages.py --source runtime --no-hot-reload`; the
CLI entry points call it before `cargo build`. CLI explicitly enables
`operit-runtime/embedded-plugin-assets` to keep its bundled packages inside the
executable. Flutter hooks also pass `--flutter-assets`, which stages the same
prepared files in `apps/flutter/app/assets/operit/plugins/{buildin,external}`.
Plugin compilation and archive creation run in parallel within each source group,
using up to four workers by default. The sync script accepts
`--jobs N` to set concurrency, including `--jobs 1` for serial execution. Each
package installs its dependencies before building; SDK types are generated before
the workers start, and parsing validation runs after all artifacts succeed.
Flutter packages those files as application resources; its Rust bridge contains
only their names, resource keys, byte lengths and SHA-256 fingerprints.
`verify_cli_plugin_assets()` rejects a packaged CLI
whose binary omits any generated asset name. Do not commit or reuse stale
asset directories across machines.

Core reads packages on demand through `BundledAssetSource` and the registered
`BundledResourceHost`. Android reads APK assets; the privileged Android module
reads the same entries directly from its deployed APK. Windows/Linux and Apple
apps read their installed Flutter resource bundle. OpenHarmony owns a native
resource manager, and Web reads static Flutter assets in the Core worker.
Packaged reads validate length and SHA-256 against the compiled index. Missing,
stale or inaccessible resources are reported as package errors. Resources are
neither copied into mutable storage at startup nor retained as a second complete
package set in memory. Installed and user-updated plugins continue to use the VFS.

## Flutter bridge release loading

The bridge release profile uses size optimization, fat LTO and one codegen unit.
This targets Rust code size; startup time and throughput still need measurements
on each platform. Android's Gradle release/profile tasks set
`CARGO_PROFILE_RELEASE_STRIP=symbols`; Cargo does not support per-target profile
tables in `Cargo.toml`. Other platforms retain their existing symbol settings,
and the bridge keeps panic unwinding for its JNI and transport error boundaries.

Android compresses JNI libraries inside the APK and extracts them during
installation with `useLegacyPackaging=true`. BusyBox, Bash, proot, the loader and
Shizuku execute from `nativeLibraryDir`, so packaging must produce real files in
that directory; loading libraries directly from the APK leaves those paths absent
and prevents Core Runtime startup. The bridge loads through `OperitRuntimeNative` when
the runtime first needs it. Application startup does not preinitialize that class:
a failed JVM class initializer cannot be retried by accessing the same class again.
Compare the packaged library size and real device cold-start timings before
claiming a size or latency reduction.

Android Debug, Profile and Release builds check every merged arm64-v8a and
x86_64 native library before stripping and packaging. The check includes SDK
prebuilts, the Flutter engine, Rust libraries and native executables. All ELF
LOAD segments must have at least 16 KB alignment and congruent file offsets
and virtual addresses. Ordinary App and Android module release entry points
also check the final APK, including 16 KB ZIP alignment for uncompressed native
libraries. Compressed libraries retain installation-time extraction.

To inspect an existing APK or merged JNI directory without building:

```powershell
.venv/Scripts/python.exe tools/build_scripts/android_native_pages.py path/to/app.apk
```

## OpenHarmony native libraries

The HAP build uses the API 18 native SDK configured in the OHOS project's
`local.properties` and a current `ld.lld` on `PATH`. V8's Chromium compiler emits
ELF CREL relocations, which the SDK's bundled LLD 15 cannot read. The final Rust
link uses the selected LLD with the SDK sysroot and compiler builtins, and rejects
undefined symbols.

Provide a V8 archive and its matching generated Rust bindings for
the selected target (`aarch64-unknown-linux-ohos` or
`x86_64-unknown-linux-ohos`) through `RUSTY_V8_ARCHIVE` and
`RUSTY_V8_SRC_BINDING_PATH`. Set `RUSTY_V8_ARCHIVE_SHA256` to the archive's SHA-256.
Both artifacts must come from the locked V8 version, built against the OHOS
sysroot; Android and GNU/Linux artifacts have a different ABI.

Local native source caches can be supplied through `OPERIT_LLAMA_SOURCE`,
`OPERIT_MNN_SOURCE`, and `OPERIT_KLEIDIAI_SOURCE` (KleidiAI 1.16.0 for MNN 3.6.1).
Use CMake-style forward slashes in these paths. The OHOS engine uses the SDK's
C++ headers, aligns their namespace with the SDK's `__n1` ABI, and uses
`sched_setaffinity` for inference thread affinity. Its static C++ runtime stays
private behind the three exported inference C functions. Packaging includes both `liboperit_flutter_bridge.so` and
`liboperit_local_llm.so`.

The entry module enables `compressNativeLibs` so the HAP stores shared libraries
with compression. Terminal packaging uses a small Alpine rootfs with Bash,
Python, Node/npm and apk; ARM64 adds uv/pnpm, Poppler, Tesseract, five pinned
`tessdata_fast` OCR models and one CJK font. GCC, CMake and other build tools can
be installed into the guest with apk when needed. The full iOS rootfs profile is
kept separate. The selected Linux runtime and checksummed rootfs are packaged
under `resources/rawfile/ohos-linux/`. Native libraries are checked for missing
dependencies and target ABI mismatches.

Select the build architecture from the repository root:

```powershell
# ARM64 devices
.venv\Scripts\python.exe tools/build_scripts/build_flutter_ohos.py --target-platform ohos-arm64 --enforce-lockfile

# x86_64 emulator
.venv\Scripts\python.exe tools/build_scripts/build_flutter_ohos.py --target-platform ohos-x64 --enforce-lockfile
```

ARM64 remains the default target. Each target selects its Rust triple, Flutter
engine HAR, CMake ABI, packaged native libraries, HNP directory and output filename.
The Hvigor plugin reads Flutter's `TARGET_PLATFORM` parameter and sets native ABI
filters in memory. Both engine dependencies stay declared in the manifests;
switching targets does not rewrite architecture settings or remove cached libraries.
Before signing, the build checks that all required native libraries are present and
that every packaged ELF matches the selected ABI. The same selection works with
`fvm flutter build hap --target-platform ohos-x64` from `apps/flutter/app` after
staging the required Rust libraries, HARs and terminal packages.

## Apple release helpers

```bash
# Build Flutter artifacts
python3 tools/build_scripts/build_flutter_ios.py --build-name 2.0.0 --build-number 15
python3 tools/build_scripts/build_flutter_macos.py --type sandbox --build-name 2.0.0 --build-number 15
python3 tools/build_scripts/build_flutter_macos.py --type unsandbox --build-name 2.0.0 --build-number 15

# Sign the sandbox app for App Store Connect (.pkg)
python3 tools/build_scripts/sign_macos.py --type sandbox

# Sign the unsandbox app with Developer ID (.zip)
python3 tools/build_scripts/sign_macos.py --type unsandbox
# Optionally notarize using credentials already stored in the keychain
python3 tools/build_scripts/sign_macos.py --type unsandbox --notary-profile OperitDeveloperID

# Current-host dispatcher: build just the unrestricted macOS app
python3 tools/build_scripts/build_local.py --products app --macos-type unsandbox
# Apple release dispatcher builds both macOS types by default
python3 tools/build_scripts/build_apple_release.py --build-name 2.0.0 --build-number 15 --products app

# Validate or upload an .ipa/.pkg
python3 tools/build_scripts/validate_appstore.py path/to/App.ipa
python3 tools/build_scripts/upload_appstore.py path/to/App.ipa
```

`build_flutter_macos.py` defaults to `sandbox`. Builds are checked against the
actual signed `com.apple.security.app-sandbox` value before archiving, and each
App is retained at `tools/release/work/macos/<type>/Operit2.app`. Signing reads
that type's retained App and writes to `tools/release/work/macos-sign/<type>/`.
Do not re-sign a different type's App instead of rebuilding it. Sandbox signing
uses the App Store profile and distribution/installer certificates; unsandbox
uses Developer ID Application, Hardened Runtime and no App Store profile.
Without `--notary-profile`, a signed unsandbox archive is not yet notarized.

Unsandbox Debug/Profile and Release entitlements disable library validation while
keeping Hardened Runtime enabled. Ad-hoc signatures have no Team ID, so they cannot
satisfy the same-Team requirement when loading bundled non-Apple frameworks.
The exception also permits libraries signed by other developers; App Sandbox is
independent of this setting. Packaging checks the actual signed entitlement and
rejects unsandbox bundles that are missing it. Rebuild older bundles before signing.

Both the Flutter build packager and the Developer ID ZIP signer extract the final
ZIP, verify its nested signatures, and launch the extracted executable. An exit
within 15 seconds fails packaging and includes captured console output. This
opens the app using the current macOS user's normal application data, then stops
the check process. Run release packaging under a dedicated macOS user with a GUI
session. Startup survival detects immediate loader/signing crashes; it does not
verify UI readiness, full functionality, or downloaded-file Gatekeeper approval.
Developer ID signing and notarization remain separate release requirements.

The unsandbox Flutter packager also creates a compressed `.dmg` alongside its
ZIP. The disk image contains `Operit2.app` and an `/Applications` shortcut for
drag-to-install. Packaging verifies the image checksum, mounts it read-only,
checks the mounted app's signatures and startup survival, and detaches it.
The macOS workflow uploads the DMG as a separate `operit2-macos-dmg-<sha>` artifact.
CI uses ad-hoc signatures; creating a disk image does not provide Developer ID
signing or Apple notarization for downloaded-file Gatekeeper approval.

Direct `flutter run`, VS Code Run (including profile/release), and Xcode Runner
builds default to **unsandbox**. Release scripts override a custom Runner setting
through a temporary `XCODE_XCCONFIG_FILE`; they do not edit the project or impose
application entitlements on CocoaPods frameworks. Existing xcconfig overrides
are included before the selected type. CI and the release publisher build both
types; other platform and CLI names are unchanged.

`macos/flutter_assemble.sh` confines a `lipo` compatibility wrapper to Flutter
assemble. It verifies each requested architecture individually because Xcode 27
rejects Flutter's multi-architecture `-verify_arch` invocation. All other `lipo`
commands pass through to the selected Xcode toolchain. The SDK itself is unchanged.

The application reads isolation from the running process signature. The
unsandbox Host registers native zsh/bash login PTYs with controlling-terminal
job control and exposes the native `/` filesystem through VFS `/virtual/macos`.
The sandbox Host retains its no-controlling-TTY PTY adapter and folder bookmarks.
AI permission modes and approvals apply to both; unsandbox remains subject to
the current account and macOS privacy permissions.

The App Store Connect scripts read the ignored file
`tools/release/secrets/appstoreconnect/appstoreconnect.env`. No credentials are
stored in tracked build scripts.

## iOS V8 runtime

The iOS Rust bridge runs `prepare_ios_v8.py` before compiling Rust. It builds the
V8 version pinned in the bridge's `Cargo.lock` from source and supplies the
resulting static library and generated Rust bindings together. The embedded
startup snapshot comes from that same build. This avoids the incompatible
snapshot in the previously used precompiled iOS archive.

The iOS build uses compile-time jitless mode with Sparkplug, Maglev and TurboFan
disabled. WebAssembly runs through V8's DrumBrake interpreter. The reviewed
`patches/v8-152.2.0-ios-wasm-interpreter.patch` supports full-width references
without pointer compression, including reference fields, array fills and imported
multi-value reference returns and correct ARM64/x64 Smi tagging of return counts.
The helper rejects unreviewed V8 versions or
unexpected changes to the patched source. The patch digest is part of the cache
identity.

Explicit DrumBrake memory bounds checks are enabled. This avoids relying on a
process-wide signal trap handler and 8 GiB Wasm memory guard reservations. Pointer
compression, the sandbox and the cppgc caged heap remain disabled, avoiding their
large aligned virtual-address reservations during startup without requiring
Extended Virtual Addressing entitlements. Intl remains enabled. Temporal is disabled
because the published source crate omits its Rust vendor dependencies; current
runtime plugins do not use Temporal. These settings belong to the iOS build
layer; the common JavaScript scheduler has no Apple-specific runtime branches.

On macOS, install the source-build prerequisites with
`brew install llvm@23 lld@23`. The helper combines Homebrew's LLVM/libclang with
Xcode's iOS compiler runtimes in a local toolchain overlay. It downloads missing
ICU data from the exact revision in V8's DEPS. The first build for each iOS
architecture takes substantially longer; subsequent builds reuse
`tools/release/work/ios-v8/<v8-version>/<rust-target>/`. Library, bindings and GN
arguments are checked against a configuration manifest and SHA-256 hashes before
reuse. A preparation failure stops the build instead of downloading the old
archive. CI caches the complete artifact set and uses the same helper.

For a manual build, after installing the Rust target:

```bash
python3 tools/build_scripts/prepare_ios_v8.py \
  --target aarch64-apple-ios --env-file tools/release/work/ios-v8/device.env
```

Debug uses a regular executable with dead-code stripping and disables exporting
all global symbols. Used WebAssembly entry points and Swift-referenced Rust bridge
entry points remain linked. The iSH runtime also namespaces its
kernel printf/scanf functions so host V8 calls keep using Darwin libc. See
`tools/runtime/ios/ish/README.md` for that native regression. Build/cache checks:

```bash
python3 -m unittest discover -s tools/tests -p test_ios_v8_build.py -v
python3 -m unittest discover -s tools/tests -p test_apple_plugin_build.py -v
python3 tools/tests/run_ios_wasm_engine_smoke.py --baseline-node
python3 tools/tests/run_ios_wasm_engine_smoke.py
```

The engine smoke check uses the production Host JavaScript runtime, ToolPkg WASM
API, real USearch module and character-memory adapter. It covers scalar and i64
calls, JS callbacks, SIMD, memory growth, bounds traps, GC references, package
export permissions and repeated realm/process creation. A matching simulator
V8 cache and a booted iOS simulator are required. `--target aarch64-apple-ios`
checks device cross-compilation and native linking; signed device execution is a
separate check.

## Android V8 runtime

Android Cargo tasks use the Android SDK's `cmake;3.22.1` package for CMake and
Ninja. Install it through Android Studio's SDK Manager (SDK Tools > CMake >
3.22.1), or run `sdkmanager "cmake;3.22.1"`. Gradle sets `CMAKE` and adds that
package's `bin` directory to the Cargo task's `PATH`; no global PATH change is
needed for the embedded local inference engines.

Local inference CMake work trees live under `target/local-llm/<build-id>/` at
the repository root. The build ID hashes the full Cargo `OUT_DIR`, the native
dependency definitions and any local dependency-source overrides. Cargo targets,
profiles, feature configurations and dependency releases therefore use isolated
work trees without carrying Cargo's deep directory prefix into MNN and KleidiAI
source/object paths. In particular, updating an archive cannot reuse objects
from an older release whose timestamps are newer than the extracted sources.
Shared engines still land beside Cargo's bridge artifacts for the existing
packaging tasks.

The build script stages static archives and Windows import libraries under
`OUT_DIR/native-link` and tracks each linker input and shared runtime.
A restored Cargo target therefore carries its own native link inputs even
in a fresh container. Mount `target/local-llm` separately for each target
family to reuse CMake objects when native inputs change.

rusty_v8 publishes no prebuilt static libraries for Android targets, so the
crate's default GitHub download fails with a 404. The Android Gradle build
therefore runs `prepare_android_v8.py` before compiling Rust. It downloads the
matching bundle pinned in `v8_prebuilts.json` from
[OperitNativePrebuilts](https://github.com/AAswordman/OperitNativePrebuilts/releases)
and writes `RUSTY_V8_ARCHIVE`, `RUSTY_V8_ARCHIVE_SHA256` and
`RUSTY_V8_SRC_BINDING_PATH` into an env file; the Cargo compile tasks apply it.
Library, bindings and GN arguments are verified against a configuration
manifest and SHA-256 hashes before reuse under
`tools/release/work/android-v8/<v8-version>/<rust-target>/`.
The compressed bundle is also checked against its pinned size and SHA-256.
An unpublished configuration or a failed download is an error. Source compilation
requires an explicit `--from-source`; ordinary app builds never start it implicitly.
The first published configuration targets Android arm64, API 24 and NDK
28.2.13676358. Other target/toolchain configurations require their own pinned bundle.

Unlike iOS, Android keeps the JIT with WebAssembly enabled. The sandbox,
pointer compression and cppgc caged heap stay disabled to keep both mobile
builds on the same memory layout, and Temporal stays disabled because the
published source crate omits its Rust vendor dependencies. The NDK API level
defaults to 24 (matching the app's minSdkVersion) and can be raised with
`OPERIT_ANDROID_V8_API_LEVEL`; the value is part of the cache identity.

The Gradle task passes its selected `android.ndkDirectory` to the helper as
`OPERIT_ANDROID_V8_NDK`, so V8 and the Rust bridge use the app's configured NDK
even when the SDK is configured only in `local.properties`.
For standalone invocations, an NDK r23+ installation is required and detected from `OPERIT_ANDROID_V8_NDK`,
`ANDROID_NDK_HOME`, `$ANDROID_HOME/ndk` or `~/Android/ndk` (newest match wins).
On Linux, the helper falls back to downloading the NDK that rusty_v8's build
script pins. The detected NDK is exposed inside the crate source where both the
build script's guard and the GN `android_ndk_root` default expect it, so no
extra download happens even when the crate would fetch a Linux-only archive.
For explicit source builds, Linux needs libclang 21.1+ and `ld.lld` (`apt install llvm-21-dev lld`); the
host compiler itself is downloaded from Chromium's pinned build so the
compiler-runtime layout matches. macOS uses Homebrew LLVM (`brew install
llvm@23 lld@23`); on Windows, set `OPERIT_LIBCLANG_DIR`
to a directory containing `libclang.dll` (the Gradle build already does).
The helper also provisions the pinned `gn` and `ninja` under the cache and
passes them via `GN`/`NINJA`, because the crate's own downloader opens raw
connections that bypass proxy environment settings. `armv7-linux-androideabi`
is not supported: rusty_v8's build script maps only
the x86_64 and aarch64 Android targets. Build/cache checks:

```bash
python3 -m unittest discover -s tools/tests -p test_android_v8_build.py -v
```

For a manual build after installing the Rust target:

```bash
python3 tools/build_scripts/prepare_android_v8.py \
  --target aarch64-linux-android \
  --env-file tools/release/work/android-v8/aarch64-linux-android.env
```

Maintainers append `--from-source` to compile an unpublished configuration. Package
the verified cache with its upstream license notices before uploading a new,
immutable release asset:

```bash
python3 tools/build_scripts/package_v8_prebuilt.py \
  --cache tools/release/work/android-v8/152.2.0/aarch64-linux-android \
  --notices /path/to/pinned-upstream-notices \
  --output tools/release/work/v8-prebuilt-dist
```

Commit the resulting URL, complete configuration, size and SHA-256 to
`v8_prebuilts.json`. The V8 version, target, Android API level, NDK version and GN
options identify the artifact independently of the application release version.
Keep previous release assets available so older checkouts continue to build.
iOS retains its existing explicit source/cache preparation until its matching
jitless bundles are published.

## Local CLI development and macOS Keychain authorization

Use the local runner to build and restore the CLI's configured signing identity
before running it:

```bash
python3 tools/build_scripts/run_cli.py -- cli character list --json
python3 tools/build_scripts/run_cli.py --release -- cli chat list --json
# Sign/run an existing binary without rebuilding:
python3 tools/build_scripts/run_cli.py --no-build -- cli character list --json
```

On macOS, choose an existing real signing identity via
`OPERIT_MACOS_SIGNING_IDENTITY`, `run_cli.py --identity`, or the Git-ignored
`tools/build_scripts/cli_macos_signing.local` file:

```json
{"identity": "<certificate SHA-1 or certificate name>"}
```

Both the local runner and macOS CLI packaging use the fixed identifier
`com.operit.cli`. Direct `cargo build` does not run this post-build signing step
and can replace a trusted artifact with a new ad-hoc-signed binary. Re-run the
local runner after such a build. Approve the new signed CLI's Keychain access
with **Always Allow** only after checking the requesting program.

The helper does not export certificates/private keys, store passwords, change
Keychain ACLs, or disable encrypted preferences. An explicitly configured
signing failure stops the build rather than falling back to ad-hoc signing.
Local signing is not public-release notarization; public macOS distribution
still needs an appropriate distribution identity and its release workflow.

The role-card CLI acceptance test uses a disposable profile. Its optional AI
fixture runs on loopback and binds every functional model (including title
and memory generation) to that endpoint:

```bash
python3 tools/tests/character_cards_cli_smoke.py --mock-ai
```

## Local Flutter macOS signing

Flutter's direct `build macos` and `run -d macos` commands can use an existing
stable certificate through the optional, Git-ignored file
`apps/flutter/app/macos/Runner/Configs/Signing.local.xcconfig`:

```xcconfig
CODE_SIGN_IDENTITY = <existing certificate SHA-1 or certificate name>
OPERIT_CODE_SIGN_STYLE = Manual
DEVELOPMENT_TEAM = <team ID associated with that certificate>
```

This keeps the app's own bundle identifier and selected distribution entitlements.
Direct runs select unsandbox; packaging scripts select their explicit type.
It does not export private keys or alter Keychain ACLs. Without this local file,
the project's existing ad-hoc signing behavior is retained. A previously
unauthorized certificate may still require the user to approve its first
Keychain access; this configuration cannot bypass that permission.
