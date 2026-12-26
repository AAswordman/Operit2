# Building Operit2

This file describes how to build, run, and package Operit2 from the repository root.

Rust build warnings are currently expected. Treat command exit status as the signal for build success.

## Repository Layout

```text
apps/cli                  Rust CLI/TUI entry
apps/flutter/app          Flutter app entry
core/crates               Shared Rust runtime crates
hosts                     Native host implementations
tools/release             Release build and publish scripts
tools/release/RELEASE_SPEC.md Version, tag, channel, and asset naming rules
```

## Requirements

Common tools:

```text
Rust stable toolchain with rustup
Python virtual environment at .venv
Node.js 24 with Corepack enabled
pnpm 12.23.0 for plugins/packages/buildin/workflow
Git
```

Windows desktop CLI builds:

```text
Visual Studio 2022 C++ build tools
MSVC x64 and ARM64 components
LLVM clang at C:\Program Files\LLVM\bin\clang.exe
CMake and Ninja
Perl (Git for Windows ships one on PATH), NASM and libclang from
`tools/build_scripts/prepare_tls_toolchain.py` (the `tls-profiles` host feature, see below)
```

The GNU toolchain is not a supported alternative; see
"Windows GNU Toolchain Troubleshooting" below if you must use it.

Linux desktop App builds:

```text
CMake, Ninja, pkg-config, clang, and GTK development headers
Perl and libclang (the `tls-profiles` host feature, see below; the distribution's `perl` and
`libclang-dev` packages cover both)
GStreamer development headers exposing gstreamer-1.0, gstreamer-app-1.0, and
gstreamer-audio-1.0 through pkg-config
WebKitGTK 4.1 development headers exposing pkg-config package webkit2gtk-4.1
```

### TLS profiles for packages (`tls-profiles`)

Desktop hosts (Windows, Linux, macOS) and the Android bridge build
`operit-host-native-http` with its `tls-profiles` feature, which lets a package that declares
`network.tls_profiles` in its manifest present another program's TLS client
(`RequestBuilder.tlsProfile`). The client is BoringSSL, built from source by `boring-sys`, so
the build needs:

```text
CMake and Ninja (BoringSSL's build)
Perl (BoringSSL generates its assembly with it on every platform)
NASM on x86_64 Windows (assembles the generated files there)
libclang (bindgen)
```

Windows ships neither NASM nor libclang, so `tools/build_scripts/prepare_tls_toolchain.py`
installs NASM 2.16.03 under `.ci-tools/nasm` and a libclang under `.ci-tools/libclang`:

```powershell
.venv\Scripts\python.exe tools\build_scripts\prepare_tls_toolchain.py
```

Nothing else needs configuring: every Windows cargo build goes through
`tools/build_scripts/cargo_build.py`, which puts `.ci-tools/nasm` on `PATH` and that
libclang into `LIBCLANG_PATH` when these managed tools are installed, preserving an explicit `LIBCLANG_PATH`.
It does not infer enabled Cargo features from manifest text or require TLS tools for ordinary builds;
BoringSSL checks its toolchain when Cargo actually builds `tls-profiles`. Linux and macOS use the distribution's `perl` and
`libclang-dev`; the script still provides a libclang where the distribution has none.

Android builds the feature through the toolchain Gradle already passes to cargo
(`ANDROID_NDK_HOME`, which `boring-sys` turns into the NDK's CMake toolchain, and
`LIBCLANG_PATH` for bindgen); its trust roots are Android's own CA store, the PEM files under
`/system/etc/security/cacerts` and the Conscrypt module. iOS and OpenHarmony hosts are built
without the feature and answer
"This host does not present TLS profiles" to such requests; the Windows desktop CLI, the
Flutter bridge (`apps/flutter/native/operit-flutter-bridge/Cargo.toml`, desktop and Android
targets) and `hosts/{windows,linux,apple}` enable it. Without the toolchain pieces above,
build only the targets that need them: `cargo check -p operit-host-native-http` without
`--features tls-profiles` never builds BoringSSL.

TLS profiles configure the BoringSSL handshake; Hyper handles HTTP/1.1 encoding and
decoding. Header values are preserved, while header casing and ordering follow the
HTTP library. Profiled requests share ordinary requests' body encoding (including
multipart), response consumers, cancellation and file downloads. Redirects use URL
resolution and remove credentials when the destination origin changes. Profiles
remain direct connections without proxy support or connection pooling.

Flutter app builds:

```text
Flutter SDK
apps/flutter/app/android/local.properties with flutter.sdk
tools/release/secrets/android-signing.properties for Android release signing
```

GitHub publishing:

```text
tools/release/secrets/github.env
```

Required keys:

```text
GITHUB_TOKEN
GITHUB_API_URL
```

## Windows GNU Toolchain Troubleshooting

The Windows requirements above ask for the MSVC toolchain. Building with the
GNU toolchain (`x86_64-pc-windows-gnu`) instead hits a chain of failures whose
error messages do not point at the fix. The symptoms and fixes below were
recorded from an actual build session (rustup `stable-x86_64-pc-windows-gnu`;
this section only covers x86_64).

### Missing `as.exe` in the rustup self-contained directory

The rustup GNU toolchain ships a minimal
`lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained\` directory without a
working assembler (`ld.exe` and `dlltool.exe` are present), so link steps that
go through `dlltool`-generated import libraries fail.

Fix: copy `as.exe` and `ar.exe` from the MSYS2 `mingw-w64-x86_64-binutils`
package into the self-contained directory. The directory is managed by rustup,
so re-apply this after every `rustup update`.

### The bundled `gcc.exe` cannot compile C sources

The self-contained directory ships both `gcc.exe` and
`x86_64-w64-mingw32-gcc.exe`; they are the same linker driver, and its bundled
notice states it cannot compile C:

```text
gcc.exe contained in this folder cannot be used for compiling C files - it is
only used as a linker. In order to be able to compile projects containing C
code use the GCC provided by MinGW or Cygwin.
```

Crates that compile C code through `cc` therefore fail even though a GCC
binary exists under both names.

Fix: point `cc` at a real MinGW or Cygwin GCC (for example, prefix the MSYS2
`mingw64\bin` directory to `PATH` or set `CC`), or switch to the MSVC
toolchain as the requirements section specifies.

### Missing DLLs: `libintl-8.dll`, `libiconv-2.dll`, `zlib1.dll`, `libzstd.dll`

If `as.exe` was copied into the self-contained directory (instead of using an
MSYS2 `mingw64\bin` on `PATH`, which carries all of its runtime DLLs), it may
still fail to start because it depends on `libintl-8.dll`, which depends on
`libiconv-2.dll`; similar gaps appear for `zlib1.dll` and `libzstd.dll`.

Fix: copy the runtime DLLs shipped by the matching MSYS2 packages
(`mingw-w64-x86_64-gettext-runtime`, `mingw-w64-x86_64-libiconv`,
`mingw-w64-x86_64-zlib`, `mingw-w64-x86_64-zstd`) into the self-contained
directory, including transitive dependencies such as `libcharset-1.dll` and
`libasprintf-0.dll`. To enumerate a binary's DLL imports and chase missing
ones, run `llvm-objdump --private-headers <file>`; the rustup toolchain ships
`llvm-objdump.exe` one directory above self-contained. Re-apply after
`rustup update`.

The MSVC toolchain (see Requirements) avoids this entire class of problems
and remains the supported configuration for Windows builds.

## Pinned Build Inputs and Source of Truth

The following values are the repository build contract. The baseline was
validated on September 27, 2026; later dependency changes still require their
platform builds and runtime smoke tests. Keep these values synchronized with
the referenced source files and CI workflows when changing a build dependency.

| Input | Version or pin | Source of truth |
| --- | --- | --- |
| Flutter SDK | AAswordman/flutter-ohos, 3.41.10-ohos-0.0.2-beta.operit.25.2 | `apps/flutter/app/.fvmrc`, installed through FVM |
| FVM | 4.3.0 | `FVM_VERSION` in the Flutter CI workflows; Dart pub global package |
| Dart SDK | `^3.10.8` | `apps/flutter/app/pubspec.yaml`; supplied by the pinned Flutter SDK |
| Rust toolchain | 1.95.0 | `RUST_TOOLCHAIN_VERSION` in `.github/workflows/`; rustup |
| Node.js | 24 | `actions/setup-node` in the CI workflows |
| Java | Temurin 17 | `actions/setup-java` in `.github/workflows/android-flutter-build.yml` |
| Gradle | 8.14 | `apps/flutter/app/android/gradle/wrapper/gradle-wrapper.properties` |
| Workflow package manager | pnpm 12.23.0 | `plugins/packages/buildin/workflow/package.json` |

Dependency source rules:

- Dart dependency versions and hosted-package checksums are recorded in
  `apps/flutter/app/pubspec.lock`. Hosted packages use `https://pub.dev`.
- Local Dart packages are resolved from `apps/flutter/thirdparty`; Git Dart
  packages use the repository URL and commit recorded in `pubspec.yaml` and
  `pubspec.lock`.
- Workflow JavaScript dependencies are pinned by `package.json` and resolved by
  `plugins/packages/buildin/workflow/pnpm-lock.yaml`. The generated license
  inventory is `resources/THIRD_PARTY_NOTICES.txt` and must be regenerated from
  that lockfile, not edited by hand.
- Native runtime source archives are declared by their fetch/build scripts with
  an upstream URL and SHA-256 value. The script and its checksum are the source
  of truth for the downloaded artifact.
- CI runner images are part of the build environment: `ubuntu-24.04`,
  `windows-2025`, and `macos-15` as declared by `.github/workflows/`.

When a dependency or toolchain changes, update its lockfile or pinned source
entry in the same change as this documentation. Merge conflicts in generated
lockfiles must preserve both the dependency graph change and the repository's
source policy.

### Terminal Node.js versions

Android, iOS/ARM64, OpenHarmony, and Web runtime builders target Node.js 24 from
Alpine v3.23 and reject an installed APK database with another Node major.
Their generated rootfs/initramfs artifacts must be rebuilt; CI `setup-node`
only selects the build host's Node. Desktop terminals use the user's system
shell and Node installation, not an app-bundled Node runtime. Use Node.js 24
on those hosts; CI configuration alone cannot upgrade an end user's machine.

## iOS Runtime Source Pins

The iOS runtime is built from the independent C++ sources under
`hosts/common/operit-linux-runtime/backends/arm64`. It has no iSH or external ARM64 emulator dependency.
`tools/runtime/linux/arm64/build.sh` builds the host CLI, iOS device/simulator static
libraries and `OperitArm64.xcframework`. Runner invokes the same build through
`apps/flutter/app/ios/build_arm64_runtime.sh`.

| Component | Pin | Source and integrity |
| --- | --- | --- |
| Runtime | Repository sources, C++17 | `hosts/common/operit-linux-runtime/backends/arm64/CMakeLists.txt` |
| Alpine minirootfs | 3.23.6, aarch64 | Archive URL and SHA-256 in `tools/runtime/linux/arm64/rootfs.json` |
| Alpine packages | v3.23 main/community, aarch64 | Signed APK packages installed by `tools/runtime/linux/arm64/build_rootfs_linux.sh` |
| Node.js | Major 24 | Installed APK database checked by `tools/runtime/node24/verify_alpine_node24.py` |

Build the complete development root on Linux using
`sudo bash tools/runtime/linux/arm64/build_rootfs_linux.sh`. The script supports
native AArch64 Linux and x86_64 Linux with qemu-user-static/binfmt configured for
the build. QEMU is a build tool and is not embedded in the iOS app. The resulting
`Runner/arm64-rootfs.tar.gz` and SHA-256 sidecar are consumed by the iOS workflow.
`package_rootfs.py` validates externally supplied AArch64 archives before publishing
them to Runner.

The iOS workflows use `macos-15`, Xcode's iOS SDK, CMake and the Apple Clang
compiler. Keep their build commands synchronized with
`.github/workflows/ios-flutter-build.yml`, `ios-app-package-build.yml` and
`ios-arm64-runtime.yml`.

## Generated Plugin Assets

`core/crates/runtime/application/assets/plugins/{buildin,external}` is generated
at build time and gitignored. `operit-runtime`'s `build.rs` embeds those files
into every binary, so they must be regenerated from `plugins/packages/` before
compiling:

```bash
python3 plugins/tools/sync_plugin_packages.py --source runtime --no-hot-reload
```

Flutter platform builds run this automatically through their native build hooks,
and the CLI build scripts (`build_cli_*.py`, `tools/release/build_release.py`)
run it before `cargo build`. Running `cargo build --release` by hand without that
step fails in `build.rs` when assets are missing or stale; debug `cargo check`
only warns. CLI packaging also rejects a binary that omits any generated asset
name. Never copy this directory between machines: a stale snapshot builds a
binary whose plugin set silently differs from the source tree.

## Built-In Workflow Plugin

The workflow plugin is a pnpm project. Its `package.json` pins the package
manager to pnpm 12.23.0; use Corepack so local commands honor that pin. The
pnpm lockfile is the dependency source of truth. Do not use npm in this package.

From the workflow package directory:

```powershell
corepack pnpm --version
corepack pnpm install --frozen-lockfile
corepack pnpm run pack:toolpkg
corepack pnpm run test:web
```

`plugins/tools/sync_plugin_packages.py` invokes the package build through
Corepack, so automated synchronization uses the version pinned in `package.json`.

## Rust Targets

Windows CLI release builds use:

```powershell
rustup target add x86_64-pc-windows-msvc
rustup target add aarch64-pc-windows-msvc
```

Fedora WSL Linux CLI release builds use these Rust targets:

```bash
rustup target add x86_64-unknown-linux-musl
rustup target add aarch64-unknown-linux-gnu
sudo dnf install -y musl-gcc musl-devel musl-libc-static gcc-aarch64-linux-gnu sysroot-aarch64-fc43-glibc
```

The aarch64 Linux CLI release requires an `aarch64-linux-gnu-gcc` cross C compiler and
the Fedora `/usr/aarch64-redhat-linux/sys-root/fc43` sysroot. The build release script injects
the sysroot's `limits.h` while compiling C dependencies because Fedora's cross compiler
is built without target headers.

## Debian 12 Linux CLI Build Container

`build_cli_linux_debian12.py` builds the Linux CLI inside a Debian 12
container. Binaries link against Debian 12's glibc (2.36) and require the
GCC 12 C++ runtime (`GLIBCXX_3.4.30`), so they run on Debian 12, Ubuntu
22.04, and newer distributions that reject binaries built on newer hosts
(`GLIBC_2.xx not found`). Packaging, installer files, embedded plugin
assets, and artifact naming match `build_cli_linux.py`; the release-standard
x86_64 musl build stays available there. The driver rejects a packaged
binary that references glibc symbols newer than 2.36.

Prerequisites: `git`, Python 3, and `podman` (rootless, preferred) or
`docker`; nothing else has to be installed on the host. The image is
provisioned by running `containers/debian12/image-setup.sh` in a scratch
container and committing it, so kernels without the overlayfs module (where
`podman build` cannot mount its build context) are supported; container
storage itself uses the btrfs driver on btrfs filesystems. When podman's
default storage configuration is unusable, the driver falls back to
`CONTAINERS_STORAGE_CONF=~/.config/containers/storage.conf` (set
`driver = "btrfs"` there on btrfs hosts).

```bash
# Host architecture; use --arches all for x86_64 + aarch64
python3 tools/build_scripts/build_cli_linux_debian12.py

# On a restricted network, point the first image build at reachable mirrors
# and export rustup mirror variables for the container:
python3 tools/build_scripts/build_cli_linux_debian12.py \
  --base-image docker.m.daocloud.io/library/debian:12 \
  --apt-mirror mirrors.ustc.edu.cn \
  --rebuild-image
export RUSTUP_DIST_SERVER=https://mirrors.ustc.edu.cn/rust-static
export RUSTUP_UPDATE_ROOT=https://mirrors.ustc.edu.cn/rust-static/rustup
# Slow npm downloads: forward a registry mirror into the container.
python3 tools/build_scripts/build_cli_linux_debian12.py \
  --env npm_config_registry=https://registry.npmmirror.com
```

The container builds a copy of tracked sources, including uncommitted edits,
under `tools/release/work/debian12/workspace/`. Stage new files with `git add`
to include them. Host virtualenvs, tool installations and generated assets are
excluded; the container prepares its own pinned tools and keeps its own caches.
The driver checks GLIBC symbols using the container's `objdump`.
Emscripten has no Linux arm64 binaries: build x86_64 first (`--arches all`
already does this) to populate the shared USearch module before an arm64 build.

Rustup, the pinned toolchain (`RUST_TOOLCHAIN_VERSION`, default `1.95.0`),
Cargo downloads and pnpm caches live under `tools/release/work/debian12/`.
Each build explicitly selects the pin. aarch64 uses `gcc-aarch64-linux-gnu` and needs no additional
sysroot. `--shell` opens the container with the same mounts for debugging.

## Local CLI Checks

Run from the repository root.

```powershell
cargo check --manifest-path apps/cli/Cargo.toml
cargo run --manifest-path apps/cli/Cargo.toml --bin operit2 -- cli version
```

Run the TUI:

```powershell
cargo run --manifest-path apps/cli/Cargo.toml --bin operit2 -- tui
```

Run update checks:

```powershell
cargo run --manifest-path apps/cli/Cargo.toml --bin operit2 -- cli update target
cargo run --manifest-path apps/cli/Cargo.toml --bin operit2 -- cli update check 0.0.0-preview.0
cargo run --manifest-path apps/cli/Cargo.toml --bin operit2 -- tui --update-current-version 0.0.0-preview.0
```

## Build Release Script

Interactive release helper:

```powershell
.\.venv\Scripts\python.exe tools\release\release_interactive.py
```

Direct build release script:

```powershell
.\.venv\Scripts\python.exe tools\release\build_release.py
```

Environment check only:

```powershell
.\.venv\Scripts\python.exe tools\build_scripts\build_local.py --products all --cli-arches host --check
.\.venv\Scripts\python.exe tools\release\build_release.py --scope full --cli-arches all --check-environment
```

Scopes:

```powershell
.\.venv\Scripts\python.exe tools\release\build_release.py --scope cli
.\.venv\Scripts\python.exe tools\release\build_release.py --scope app
.\.venv\Scripts\python.exe tools\release\build_release.py --scope full
.\.venv\Scripts\python.exe tools\release\build_release.py --scope none --no-wsl
```

Build only:

```powershell
.\.venv\Scripts\python.exe tools\release\build_release.py --scope cli
```

`tools/release/dist` is the shared staging directory for local, SSH-collected,
and GitHub Actions assets. `build_release.py` keeps existing staged files so
platform builds can be composed. Start a new staged set explicitly with:

```powershell
.\.venv\Scripts\python.exe tools\release\build_release.py --scope cli --clean-dist
```

Release environment assumptions:

```text
Local Windows build_release.py:
  Builds Android, OpenHarmony, Windows App, Windows CLI, and WSL Linux assets.
  Requires Windows build tools, Android/OpenHarmony signing files, and Fedora WSL
  when WSL Linux assets are selected.

Local build_local.py:
  Builds only the current host App and/or CLI after checking the current host
  requirements. macOS can add unsigned iOS with --include-ios.

GitHub Actions:
  Apple Release Build, macOS Flutter Build, iOS Flutter Build, Windows Release
  Build, Linux Release Build, and Android Flutter Build are manual cloud
  entrypoints. Artifacts downloaded from cloud runs are collected into
  tools/release/dist with download_action_artifacts.py.
```

Cloud build composition:

```text
1. Trigger the platform workflows needed for this release.
2. Wait for every selected workflow to succeed.
3. Collect every run into tools/release/dist with one --run-id per run.
4. Run publish_dist.py only when the collected files are ready to publish.
```

Successful App and full builds advance the Flutter build number in
`apps/flutter/app/pubspec.yaml` after their assets are packaged. CLI-only builds do not
change it.

CLI architecture selection:

```powershell
.\.venv\Scripts\python.exe tools\release\build_release.py --scope cli --cli-arches host
.\.venv\Scripts\python.exe tools\release\build_release.py --scope cli --cli-arches all
```

On Windows, `--cli-arches all` builds:

```text
operit2-cli-windows-x86_64-<release-version>.zip
operit2-cli-windows-aarch64-<release-version>.zip
operit2-cli-linux-x86_64-<release-version>.tar.gz
operit2-cli-linux-aarch64-<release-version>.tar.gz
```

Cloud workflows are independent manual `workflow_dispatch` entrypoints. The
Apple aggregate workflow invokes the reusable macOS and iOS workflows; the
other workflows build exactly one platform family:

```text
Apple Release Build       macOS App, macOS CLI, and unsigned iOS App
macOS Flutter Build       macOS App and/or CLI
iOS Flutter Build         unsigned iOS App
Windows Release Build     Windows App and/or CLI
Linux Release Build       Linux App and/or CLI
Android Flutter Build     signed Android APKs
```

Android Flutter Build requires these repository secrets before it can run:

```text
ANDROID_RELEASE_KEYSTORE_BASE64
ANDROID_RELEASE_STORE_PASSWORD
ANDROID_RELEASE_KEY_ALIAS
ANDROID_RELEASE_KEY_PASSWORD
```

`ANDROID_RELEASE_KEYSTORE_BASE64` is the Base64 encoding of the Android release
keystore. The workflow writes the signing material only inside its runner.

OpenHarmony has no GitHub Actions workflow yet. Its SDK and command-line tools
are not currently distributed from a reproducible URL available to this
repository, so a cloud workflow cannot provision a valid toolchain. The local
OpenHarmony procedure below remains the supported build path until that SDK
distribution source and the signing secrets are supplied.

```powershell
gh workflow run "Apple Release Build" -f products=all -f include_ios=true
gh workflow run "macOS Flutter Build" -f products=all
gh workflow run "iOS Flutter Build"
gh workflow run "Windows Release Build" -f products=all -f cli_arches=all
gh workflow run "Linux Release Build" -f products=all -f cli_arches=all
gh workflow run "Android Flutter Build"
.\.venv\Scripts\python.exe tools\release\download_action_artifacts.py --run-id <apple-run-id> --run-id <windows-run-id> --run-id <linux-run-id> --run-id <android-run-id>
```

`download_action_artifacts.py` accepts only completed successful runs and copies
their release archives into the existing `tools/release/dist` staging directory.

Collaborators can still build the current host locally with one Python command.
Run it from the repository root. On Windows, use the project virtual environment.
On macOS and Linux, use the active Python 3 environment.

```powershell
.\.venv\Scripts\python.exe tools\build_scripts\build_local.py --products all --cli-arches host
```

```bash
python3 tools/build_scripts/build_local.py --products all --cli-arches host
python3 tools/build_scripts/build_local.py --products app --include-ios
```

Local Apple builds require Xcode, Rust, FVM, Node/npm, and Python 3 on the macOS
host. Apple outputs include:

```text
operit2-app-macos-universal-<release-version>.zip
operit2-app-ios-arm64-<release-version>.zip
operit2-cli-macos-x86_64-<release-version>.tar.gz
operit2-cli-macos-aarch64-<release-version>.tar.gz
```

The output directory is:

```text
tools/release/dist
```

Each CLI archive contains:

```text
operit2 or operit2.exe
install.sh or install.bat
uninstall.sh or uninstall.bat
README.txt
```

Skip WSL Linux packaging:

```powershell
.\.venv\Scripts\python.exe tools\release\build_release.py --scope cli --cli-arches all --no-wsl
```

## Publishing

Publish the already-built files in `tools/release/dist` to GitHub Release:

```powershell
.\.venv\Scripts\python.exe tools\release\publish_dist.py
```

Validate the staged files and GitHub credentials without uploading:

```powershell
.\.venv\Scripts\python.exe tools\release\publish_dist.py --check-only
```

Publish staged files as a draft:

```powershell
.\.venv\Scripts\python.exe tools\release\publish_dist.py --draft
```

The build release script reads versions from:

```text
apps/cli/Cargo.toml
core/crates/operit-runtime/Cargo.toml
apps/flutter/app/pubspec.yaml
```

Version, tag, build number, and updater asset rules are defined in:

```text
tools/release/RELEASE_SPEC.md
```

## Flutter App

The build release script builds app packages through Flutter. Local checks can be run from:

```powershell
cd apps\flutter\app
fvm install --skip-pub-get
fvm dart pub get --enforce-lockfile
```

### Dart Proxy Codegen

`lib/core/proxy/generated/*.g.dart` is generated at build time and gitignored.
The app build scripts (`build_flutter_android.py`, `build_flutter_ios.py`,
`build_flutter_macos.py`) regenerate it before `pub get`. Direct Windows and
macOS Flutter builds also build the Rust bridge before Flutter assembles Dart,
so `flutter run -d macos` and `flutter build macos` generate the proxy automatically.
For `flutter analyze`, `fvm dart pub get`, or other platform builds outside those
scripts on a clean checkout, generate it first to avoid
`uri_has_not_been_generated` errors:

```powershell
cargo check --manifest-path core/crates/proxy/local/Cargo.toml --quiet
```

Run this from the repository root; the relative manifest path resolves against
the current working directory.

Windows app release build:

```powershell
fvm flutter build windows --release --no-pub --build-name 2.0.0 --build-number 1
```

Android release build requires signing values in:

```text
tools/release/secrets/android-signing.properties
```

Keep the Android release keystore and properties outside git and back them up:

```text
tools/release/secrets/operit2-release.keystore
tools/release/secrets/android-signing.properties
```

### Local Windows Android Build

Building the Android APK outside CI needs extra prerequisites that the CI runners
provide implicitly:

1. **Developer Mode** (Settings → Privacy & security → For developers). FVM creates
   a directory symbolic link for the pinned SDK (`.fvm/flutter_sdk`); without the
   privilege `fvm install` fails with `errno 1314`. A directory junction is not a
   substitute — the staging check uses `Path.is_symlink()`.
2. **Host C compiler**. Build-dependency crates (`tree-sitter-*`, `ring`) compile C
   for the host during `cargo build`; rustup's bundled `gcc.exe` cannot compile C
   (see its bundled `GCC-WARNING.txt`). Install a full MinGW toolchain (for example
   `scoop install mingw-winlibs`) or MSVC Build Tools, and make sure it is on `PATH`
   **before** the Gradle daemon starts — the daemon caches the environment it was
   launched with, so restart it (`Stop-Process` on `java`) after changing `PATH`.
3. **pnpm 12.23.0 via corepack**. The plugin sync hook invokes `corepack pnpm`, and
   the project pins `packageManager: pnpm@12.23.0`; other pnpm installations on
   `PATH` (scoop/npm shims) shadow corepack and abort with a version check. Remove
   or align those shims. The workflow plugin dependencies must be installed
   before the Gradle plugin-sync hook runs:

   ```powershell
   cd plugins\packages\buildin\workflow
   corepack pnpm install --frozen-lockfile
   cd ..\..\..\..
   ```

4. **Android runtime (rootfs) artifacts**. `liboperit_busybox.so`, `liboperit_proot.so`,
   and `rootfs.tar.gz.bin` are produced on CI by `tools/runtime/android/build_alpine_rootfs_wsl.sh`
   and require WSL. Without them the Gradle check
   (`requiredOperitAndroidRuntimeLibraries`) fails.

5. **bindgen libclang**. The Rust bridge build runs bindgen for
   `aarch64-linux-android` (`rquickjs-sys` with the `bindgen` feature), which
   loads `libclang.dll` at build time. CI provisions it from nuget.org into
   `target/operit-build-tools` (see `android-flutter-build.yml`); locally, either
   place that package the same way or point the Gradle task at a full LLVM
   install before the daemon starts. Without it the bridge build fails with
   "Unable to find libclang".
6. **Source-built V8**. The bridge links V8 for the JavaScript runtime, and
   rusty_v8 publishes no prebuilt Android artifacts. The Gradle build runs
   `tools/build_scripts/prepare_android_v8.py` automatically; the first build
   takes substantially longer and needs an NDK r23+ installation (detected from
   `OPERIT_ANDROID_V8_NDK`, `ANDROID_NDK_HOME`, `$ANDROID_HOME/ndk` or
   `~/Android/ndk`) plus libclang 21.1+ for the bindings generation — the same
   `libclang.dll` as item 5 works. See `tools/build_scripts/README.md`.

With the prerequisites in place:

```powershell
python tools\build_scripts\build_flutter_android.py --build-name 2.0.0 --build-number 11
```

The command runs the full chain (plugin packaging, Rust bridge cross-build,
Gradle `assembleRelease`) and writes
`tools/release/dist/operit2-app-android-arm64-v8a-<release-version>.apk`.
The filename uses the full release version
(for example, `2.0.0-preview.16`), including any prerelease identifiers.
The NDK is provisioned automatically by the Android Gradle Plugin; `rustup target add aarch64-linux-android`
is still required for the Rust bridge.

Android Gradle selects the Rust bridge profile from the Android build variant:
`debug` uses Cargo's `dev` profile and its `target/<rust-target>/debug` output;
`profile` and `release` use `cargo build --release` and
`target/<rust-target>/release`. JNI libraries are staged as variant-specific
generated sources. The cached bridge in `src/main/jniLibs` is excluded from these
sources so that a Release APK cannot package a previous Debug bridge.

### Local Linux Android Build

Linux hosts build the same chain with the NDK's `linux-x86_64` prebuilt toolchain
(`*-clang` and `llvm-ar`, without the Windows `.cmd`/`.exe` suffixes). The Rust
bridge binds `LIBCLANG_PATH` to `/usr/lib` by default, where most distributions
install `libclang.so`; set `OPERIT_LIBCLANG_DIR` to override it when libclang
lives elsewhere. All other prerequisites are shared with the Windows list above:
host C compiler, pnpm 12.23.0 via corepack, Web Access bundle, plugin packaging,
and the Android runtime (rootfs) artifacts.

The source-built V8 from item 6 also applies here: install libclang 21.1+ and
`ld.lld` (Debian/Ubuntu: `apt install llvm-21-dev lld`) and make sure an NDK
r23+ is discoverable (`~/Android/ndk`, `$ANDROID_HOME/ndk` or
`ANDROID_NDK_HOME`); the host compiler is fetched automatically.

```bash
python tools/build_scripts/build_flutter_android.py --build-name 2.0.0 --build-number 11
```

## OpenHarmony Flutter App

OpenHarmony builds require the OpenHarmony Flutter SDK maintained at:

```text
https://github.com/AAswordman/flutter-ohos.git
```

The default build uses the Operit fork release **3.41.10-ohos-0.0.2-beta.operit.25.2** configured in
`apps/flutter/app/.fvmrc`. FVM installs the tagged source at
`.fvm/flutter_sdk`. Android resolves the Java embedding and native engine using
the engine revision reported by the selected Flutter SDK, so the Dart AOT snapshot
and runtime always come from the same SDK revision. The Java embedding patch is built from SDK commit
`ef35f4ca811d617e15aa7a561326a85a8bc81e92`; its native Android engines are reused
from Operit `.25` at commit `12f5ea50fd4f376e75df615946dfb08c7e84e5eb`.
The operit.23 release retains in-flight Impeller HostBuffer allocations until
GPU submission retirement, preventing premature reuse across frames.
The operit.24 release explicitly resets SurfaceControl damage on full repaints.
The Android Vulkan backend preserves pixels outside the damaged rectangle on
both AHB and KHR swapchains. On Adreno, partial MSAA updates copy only the
damaged region from a reusable resolve texture.
OpenHarmony downloads six native engine and ArkUI embedding archives from
the `.25.2` release, covering arm64 and x64 in Debug, Profile, and Release. The WebView
uses native ArkUI display composition and native input; Flutter content above it
is rendered into transparent overlay surfaces. This requires engine `.19` or later.
Keep the SDK's platform compiler selection: Android and desktop use
`desktop-compiler`, while OpenHarmony uses its matching OHOS Dart toolchain.
The SDK's Windows engine cache downloads its Debug, Profile, and Release
archives from the `operit.14` release.
After checkout, run `fvm install --skip-pub-get` and
`fvm flutter precache --web --ohos` from `apps/flutter/app`.

The user environment must provide:

- FVM `4.3.0` through the Pub cache `bin` directory on `PATH`.
- `dart` through a Flutter or Dart SDK `bin` directory on `PATH` so the FVM
  launcher can start.
- `OHOS_SDK_HOME` pointing to the OpenHarmony SDK root.
- The selected OpenHarmony SDK `toolchains` directory on `PATH` for `hdc`.

Restart the terminal or IDE after changing user environment variables so new
processes inherit them.

The Windows user environment used for local OpenHarmony builds should keep
these values stable:

```text
HOS_SDK_HOME=%USERPROFILE%\harmony-tools\harmonyos-sdk
OHOS_SDK_HOME=%USERPROFILE%\harmony-tools\harmonyos-sdk
DEVECO_SDK_HOME=%USERPROFILE%\harmony-tools\harmonyos-sdk
```

Add these directories to the user `PATH`:

```text
%USERPROFILE%\harmony-tools\commandline-tools-2.0.0.2\command-line-tools\bin
%USERPROFILE%\harmony-tools\ohcommandline-tools-2.0.0.2\oh-command-line-tools\bin
%LOCALAPPDATA%\Pub\Cache\bin
```

The project-local OpenHarmony properties file should point at the same SDK and
the FVM-selected Flutter SDK:

```text
apps/flutter/app/ohos/local.properties
hwsdk.dir=<user-home>\\harmony-tools\\harmonyos-sdk
flutter.sdk=<repo-root>\\apps\\flutter\\app\\.fvm\\flutter_sdk
```

The SDK root must contain a numeric API directory with all build components.
The currently validated layout is:

```text
%USERPROFILE%\harmony-tools\harmonyos-sdk\18\ets
%USERPROFILE%\harmony-tools\harmonyos-sdk\18\js
%USERPROFILE%\harmony-tools\harmonyos-sdk\18\native
%USERPROFILE%\harmony-tools\harmonyos-sdk\18\previewer
%USERPROFILE%\harmony-tools\harmonyos-sdk\18\toolchains
```

Do not point this project at `%USERPROFILE%\harmony-tools\openharmony-sdk\9`;
that older SDK does not match the current OpenHarmony API 18 project files.

The FVM-selected SDK must expose the `ohos` platform and the `hap` build
command. Verify the selected SDK and DevEco environment from the Flutter app
directory:

```powershell
cd apps\flutter\app
fvm install --skip-pub-get
fvm flutter doctor -v
fvm flutter config
```

`fvm flutter doctor -v` must report both Flutter and OpenHarmony toolchains.

Generate the OpenHarmony application module once with the selected SDK:

```powershell
cd apps\flutter\app
fvm flutter create --platforms ohos .
```

The Web frontend is the standard Flutter Web project under
`apps/flutter/app/web`. The dedicated `Deploy Web Experience` GitHub Actions
workflow still builds this frontend and publishes `apps/flutter/app/build/web`
to the `gh-pages` branch for `web.operit.app`.

The Web build hook also compiles the Rust browser runtime and synchronizes the
built-in plugins. From a clean checkout, prepare its dependencies at the repository
root (use `python3` instead of `python` if required by your shell):

```sh
python -m venv .venv
npm install --prefix .ci-tools/typescript --no-audit --no-fund typescript@5.9.3
cd plugins/packages/buildin/workflow
corepack pnpm install --frozen-lockfile
cd ../../../..
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.122 --locked
```

The `wasm-bindgen` CLI version must match the bridge's `Cargo.lock`. The build hook
downloads the pinned WASI SDK and browser guest assets; the first build requires
network access. Later builds reuse cached BIOS resources only after verifying their
pinned SHA-256 digests again. The deployment workflow performs the same dependency
preparation.

Build it locally with the same command used by GitHub Actions:

```sh
cd apps/flutter/app
fvm flutter build web --release --no-wasm-dry-run --base-href /
```

For a quicker Rust-only check, run these from the repository root. Both are needed:
the host crate does not compile all of the Flutter Web ABI adapters.

```sh
cargo check --locked --manifest-path hosts/web/Cargo.toml --target wasm32-unknown-unknown
cargo check --locked --manifest-path apps/flutter/native/operit-flutter-bridge/Cargo.toml --target wasm32-unknown-unknown
```

To trigger the GitHub Pages deployment manually:

```powershell
gh workflow run "Deploy Web Experience"
```

Native app and CLI release builds do not compile, copy, or package a Web
frontend bundle. They expose only the Link Access service; users open
`https://web.operit.app/?accessUrl=...&token=...`.

Build the OpenHarmony HAP with the repository script. The script invokes the
same FVM-selected Flutter SDK and the OpenHarmony native toolchain:

The Rust toolchain uses the native OpenHarmony target:

```powershell
rustup target add aarch64-unknown-linux-ohos
```

Build the HAP through the repository build script from the repository root:

```powershell
.\.venv\Scripts\python.exe tools\build_scripts\build_flutter_ohos.py --enforce-lockfile
```

The build script stages the Rust bridge, copies the OpenHarmony Flutter engine
HAR files, patches the embedding HAR for the local API 18 SDK surface, clears
the unpacked `ohpm` embedding package, runs `flutter build hap`, and signs the
unsigned HAP with the project OpenHarmony release signing material in:

```text
tools/release/secrets/ohos-signing/ohos-signing.properties
```

Keep these OpenHarmony release signing files outside git and back them up:

```text
tools/release/secrets/ohos-signing/operit-ohos-release-app.p12
tools/release/secrets/ohos-signing/operit-ohos-release-app.cer
tools/release/secrets/ohos-signing/operit-ohos-release-profile.p12
tools/release/secrets/ohos-signing/operit-ohos-release-profile.cer
tools/release/secrets/ohos-signing/ohos-signing.properties
```

The generated per-build profile files are written under:

```text
apps/flutter/app/ohos/signing
```

That directory is ignored by git and should be treated as local build output.

The signed build output is copied to:

```text
tools/release/dist/operit2-app-ohos-arm64-<release-version>.hap
```

### Huawei developer-center upload

The registered HarmonyOS application uses `app.operit.hm` (APP ID
`6917623922565826197`). The developer center requires an `.app` bundle for
invitation testing and store submission. Use a Huawei-issued release certificate
and release Profile for this bundle name; the locally issued OpenHarmony
Profile above is for OpenHarmony distribution.

Keep the Huawei signing properties outside git. They take the same
`OHOS_APP_STORE_FILE`, `OHOS_APP_STORE_PASSWORD`, `OHOS_APP_KEY_ALIAS`,
`OHOS_APP_KEY_PASSWORD`, and `OHOS_APP_CERT_FILE` properties as developer
signing, plus `OHOS_PROFILE_FILE` pointing to the Huawei release `.p7b`.
Relative file paths resolve against the properties file.

```powershell
.\.venv\Scripts\python.exe tools\build_scripts\build_flutter_ohos.py --enforce-lockfile --release-signing-properties tools\release\secrets\harmonyos-signing\harmonyos-signing.properties --app-output tools\release\dist\operit2-harmonyos-upload.app
```

This builds the release HAP, includes the terminal packages, signs the HAP with
the supplied Huawei Profile, and packages it with its generated `pack.info`
using the SDK's `app_packing_tool.jar`, preserves the signed HAP, and signs the
resulting `.app` with the same release certificate. Upload the `.app` to the
application's software-package manager or test-version form.

The OHOS JavaScript Host uses OpenHarmony's `chromium_v8` behind its own C ABI.
Application builds use the matching prebuilt indexed in `v8_prebuilts.json`,
from `AAswordman/OperitNativePrebuilts`. The downloader checks the configuration,
compressed size, SHA-256 and both static archives before exposing them to Cargo.
An unpublished configuration stops the build explicitly.

Maintainers can compile an updated engine with:

```sh
python tools/build_scripts/prepare_ohos_v8.py --target arm64 --from-source
```

Source builds use a Linux host with Python, Git, Ninja and the OHOS native SDK
5.1.0.107. On Linux, set `OHOS_NATIVE_HOME` to its `native` directory. On Windows,
set `OPERIT_OHOS_V8_WSL` to the build distribution and
`OPERIT_OHOS_V8_LINUX_SDK` to that SDK's Linux path. A single installed Linux
distribution is selected automatically. The source builder downloads the pinned
V8, GN, Clang and engine dependencies into the per-user `Operit/ohos-v8` cache
outside the repository. It compiles V8 and the C ABI with the same C++ standard
library and embeds the startup snapshot. The OHOS Host starts V8 with `--jitless --wasm-jitless` and builds its WebAssembly
interpreter to avoid requesting executable writable memory on phones. Verify plugin
compatibility and engine initialization on a HarmonyOS device before distribution.

Package a verified source build and its upstream notices with
`package_v8_prebuilt.py`, upload the immutable archive and checksum to the
prebuilt repository, and add its generated index entry to `v8_prebuilts.json`.
`OPERIT_OHOS_V8_BUILD` names the prepared build directory for direct Cargo use;
the application build script sets it automatically.

No V8 submodule or V8 source copy is kept under `core/thirdparty`.
`core/thirdparty/webrtc-util` remains the sole vendored dependency because its
Unix manifest needs the OHOS-compatible `nix` version and feature selection.

If the Flutter command reports `Can't load Kernel binary`, clear stale FVM or
Flutter snapshot state for this app, run `fvm install --skip-pub-get` from
`apps/flutter/app`, and run the OpenHarmony build script again from the
repository root.

## Useful Cleanup

Remove release output:

```powershell
Remove-Item -Recurse -Force tools\release\dist, tools\release\work
```

Remove Rust build output for the CLI:

```powershell
Remove-Item -Recurse -Force apps\cli\target
```

Use cleanup commands only for build artifacts.
