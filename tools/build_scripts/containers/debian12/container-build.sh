#!/usr/bin/env bash
# Runs inside the Debian 12 container (invoked by build_cli_linux_debian12.py).
# /work is a container-owned workspace holding the repository's tracked source
# files, never the host checkout: everything under an ignored path is prepared
# below from pinned versions, so the build does not depend on what the host
# machine has installed or generated. The rustup and cargo caches live in bind
# mounts configured by the driver, so repeated builds reuse downloaded artifacts.
set -euo pipefail

usage() {
  echo "usage: container-build.sh <x86_64|aarch64>" >&2
  exit 2
}

[ $# -eq 1 ] || usage
arch="$1"

case "$arch" in
  x86_64)
    rust_target="x86_64-unknown-linux-gnu"
    export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc
    export CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc
    export CXX_x86_64_unknown_linux_gnu=x86_64-linux-gnu-g++
    export AR_x86_64_unknown_linux_gnu=x86_64-linux-gnu-ar
    ;;
  aarch64)
    rust_target="aarch64-unknown-linux-gnu"
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
    export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
    export CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++
    export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
    ;;
  *) usage ;;
esac

rust_version="${RUST_TOOLCHAIN_VERSION:-1.95.0}"

# The toolchain cache may predate the current pin, so install the pinned
# toolchain explicitly and select it for every cargo invocation instead of
# trusting the cache's default toolchain.
if ! command -v rustup >/dev/null 2>&1; then
  rustup_init="${RUSTUP_UPDATE_ROOT:-https://static.rust-lang.org/rustup}/dist/$(uname -m)-unknown-linux-gnu/rustup-init"
  curl --proto '=https' --tlsv1.2 -fsSL "$rustup_init" -o /tmp/rustup-init
  chmod +x /tmp/rustup-init
  /tmp/rustup-init -y --profile minimal --default-toolchain none --no-modify-path
fi
rustup toolchain install "$rust_version" --profile minimal
rustup target add --toolchain "$rust_version" "$rust_target"
export RUSTUP_TOOLCHAIN="$rust_version"

# Nested package scripts call plain `pnpm`; expose the corepack shim on PATH
# (this directory is a bind mount, so the image itself stays read-only for
# the non-root build user. The mount starts empty on a first build, so the
# shim directory must exist before corepack touches it).
mkdir -p /opt/operit-cargo/bin
corepack enable --install-directory /opt/operit-cargo/bin pnpm

cd /work
# character_cards packs before workflow (alphabetical order) and borrows
# workflow's node_modules through createRequire; pre-install so plugin asset
# synchronization also works from a clean checkout.
(cd plugins/packages/buildin/workflow && corepack pnpm install --frozen-lockfile)

# Build tools under ignored paths are the container's own copies, installed at
# the pins used by CI and the Flutter build hook. The TypeScript compiler
# compiles the plugin packages.
python3 - <<'PY'
import sys

sys.path.insert(0, "tools/build_scripts")
from common import ensure_typescript

ensure_typescript("5.9.3")
PY

# Packaging scripts address the interpreter through .venv/bin/python, which is
# ignored by git and therefore is linked to the container's own Python here.
python3 - <<'PY'
import sys

sys.path.insert(0, "tools/build_scripts")
from common import prepare_python_command

prepare_python_command()
PY

# Emscripten builds the USearch WASM module that character_cards embeds. The
# SDK publishes no Linux arm64 binaries and is large, so it is installed only
# when the module no longer matches its inputs and a compiler is needed.
usearch_build=plugins/packages/buildin/character_cards/vendor/usearch/build.py
usearch_status=0
usearch_log="$(.venv/bin/python "$usearch_build" 2>&1)" || usearch_status=$?
printf '%s\n' "$usearch_log"
if [ "$usearch_status" -ne 0 ]; then
  case "$usearch_log" in
    *"USearch requires Emscripten"*)
      if [ "$(uname -m)" != "x86_64" ]; then
        echo "error: Emscripten publishes no Linux $(uname -m) binaries, so the USearch module cannot be built here." >&2
        echo "Build the x86_64 target once first (--arches all keeps it first) so the module is cached in the workspace." >&2
        exit 1
      fi
      emsdk_version=4.0.10
      emsdk=/work/.ci-tools/emsdk
      if [ ! -f "$emsdk/emsdk" ]; then
        rm -rf "$emsdk"
        git -c advice.detachedHead=false clone --quiet --depth 1 \
          --branch "$emsdk_version" https://github.com/emscripten-core/emsdk.git "$emsdk"
      fi
      "$emsdk/emsdk" install "$emsdk_version"
      "$emsdk/emsdk" activate "$emsdk_version"
      .venv/bin/python "$usearch_build"
      ;;
    *)
      exit 1
      ;;
  esac
fi

# The model catalog that operit-runtime embeds is generated rather than
# tracked; release builds refresh it before compiling.
python3 tools/build_scripts/models_dev_bundle.py

python3 plugins/tools/sync_plugin_packages.py --source runtime --no-hot-reload

cargo build --release --manifest-path apps/cli/Cargo.toml --target "$rust_target"
python3 tools/build_scripts/linux_ui_runtime.py \
  --architecture "$arch" \
  --destination "tools/release/work/debian12/target/$rust_target/release/operit-linux-ui"
