#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"
FLUTTER_APP_DIR="$REPO_ROOT/apps/flutter/app"

# Allow an explicit local tool root, and recognize the prepared Codex Cloud root.
OPERIT_BUILD_TOOL_ROOT="${OPERIT_BUILD_TOOL_ROOT:-}"
if [[ -z "$OPERIT_BUILD_TOOL_ROOT" && -d /workspace/apkhome ]]; then
  OPERIT_BUILD_TOOL_ROOT=/workspace/apkhome
fi

if [[ -n "$OPERIT_BUILD_TOOL_ROOT" ]]; then
  if [[ -n "${OPERIT_BUILD_JAVA_HOME:-}" ]]; then
    JAVA_HOME="$OPERIT_BUILD_JAVA_HOME"
  elif [[ ( -z "${JAVA_HOME:-}" || ! -x "$JAVA_HOME/bin/javac" ) && \
      -x "$OPERIT_BUILD_TOOL_ROOT/jdk21-headless/usr/lib/jvm/java-21-openjdk-amd64/bin/javac" ]]; then
    JAVA_HOME="$OPERIT_BUILD_TOOL_ROOT/jdk21-headless/usr/lib/jvm/java-21-openjdk-amd64"
  fi
  if [[ -n "${JAVA_HOME:-}" && -x "$JAVA_HOME/bin/javac" ]]; then
    export JAVA_HOME
    PATH="$JAVA_HOME/bin:$PATH"
  fi

  if [[ -n "${OPERIT_BUILD_CARGO_HOME:-}" ]]; then
    CARGO_HOME="$OPERIT_BUILD_CARGO_HOME"
    export CARGO_HOME
  elif [[ -z "${CARGO_HOME:-}" && -x "$OPERIT_BUILD_TOOL_ROOT/operit-cargo/bin/cargo" ]]; then
    CARGO_HOME="$OPERIT_BUILD_TOOL_ROOT/operit-cargo"
    export CARGO_HOME
  fi
  if [[ -n "${CARGO_HOME:-}" && -x "$CARGO_HOME/bin/cargo" ]]; then
    PATH="$CARGO_HOME/bin:$PATH"
  fi
  if [[ -n "${OPERIT_BUILD_RUSTUP_HOME:-}" ]]; then
    RUSTUP_HOME="$OPERIT_BUILD_RUSTUP_HOME"
    export RUSTUP_HOME
  elif [[ -z "${RUSTUP_HOME:-}" && -d "$OPERIT_BUILD_TOOL_ROOT/operit-rustup/toolchains" ]]; then
    RUSTUP_HOME="$OPERIT_BUILD_TOOL_ROOT/operit-rustup"
    export RUSTUP_HOME
  fi
  if [[ -x "$OPERIT_BUILD_TOOL_ROOT/.pub-cache/bin/fvm" ]]; then
    PATH="$OPERIT_BUILD_TOOL_ROOT/.pub-cache/bin:$PATH"
  fi
  if [[ -n "${OPERIT_BUILD_PUB_CACHE:-}" ]]; then
    PUB_CACHE="$OPERIT_BUILD_PUB_CACHE"
    export PUB_CACHE
  elif [[ -z "${PUB_CACHE:-}" && -d "$OPERIT_BUILD_TOOL_ROOT/.pub-cache" ]]; then
    PUB_CACHE="$OPERIT_BUILD_TOOL_ROOT/.pub-cache"
    export PUB_CACHE
  fi
  if [[ -n "${OPERIT_BUILD_GRADLE_HOME:-}" ]]; then
    GRADLE_USER_HOME="$OPERIT_BUILD_GRADLE_HOME"
    export GRADLE_USER_HOME
  elif [[ -z "${GRADLE_USER_HOME:-}" && -d "$OPERIT_BUILD_TOOL_ROOT/.gradle" ]]; then
    GRADLE_USER_HOME="$OPERIT_BUILD_TOOL_ROOT/.gradle"
    export GRADLE_USER_HOME
  fi
fi

# Use the FVM cache that contains this checkout's already selected SDK.
FLUTTER_SDK="$(readlink -f "$FLUTTER_APP_DIR/.fvm/flutter_sdk" 2>/dev/null || true)"
if [[ -x "$FLUTTER_SDK/bin/flutter" ]]; then
  PATH="$FLUTTER_SDK/bin:$PATH"
  if [[ -z "${FVM_CACHE_PATH:-}" ]]; then
    FVM_CACHE_PATH="$(dirname "$(dirname "$FLUTTER_SDK")")"
    export FVM_CACHE_PATH
  fi
fi
export PATH

# Flutter's SDK locator needs an environment variable before Gradle starts.
ANDROID_SDK_DIR="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$ANDROID_SDK_DIR" && -f "$FLUTTER_APP_DIR/android/local.properties" ]]; then
  ANDROID_SDK_DIR="$(awk -F= '$1 == "sdk.dir" { print substr($0, index($0, "=") + 1); exit }' \
    "$FLUTTER_APP_DIR/android/local.properties")"
fi
if [[ -n "$ANDROID_SDK_DIR" && -d "$ANDROID_SDK_DIR" ]]; then
  ANDROID_HOME="${ANDROID_HOME:-$ANDROID_SDK_DIR}"
  ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-$ANDROID_SDK_DIR}"
  export ANDROID_HOME ANDROID_SDK_ROOT

  # Some plugin asset builds call `clang` directly, while Android NDKs expose
  # versioned binaries such as clang-19. Add a stable command shim for them.
  NDK_CLANG=""
  NDK_CLANG_BIN_DIR=""
  for NDK_BIN_DIR in "$ANDROID_SDK_DIR"/ndk/*/toolchains/llvm/prebuilt/*/bin; do
    [[ -d "$NDK_BIN_DIR" ]] || continue
    for CANDIDATE_CLANG in "$NDK_BIN_DIR"/clang-[0-9]*; do
      if [[ -x "$CANDIDATE_CLANG" ]]; then
        NDK_CLANG="$CANDIDATE_CLANG"
        NDK_CLANG_BIN_DIR="$NDK_BIN_DIR"
      fi
    done
  done
  if [[ -n "$NDK_CLANG" ]]; then
    NDK_CLANG_VERSION="${NDK_CLANG##*-}"
    NDK_CLANGXX="$(dirname "$NDK_CLANG")/clang++-$NDK_CLANG_VERSION"
    NDK_CLANG_SHIM_DIR="$REPO_ROOT/tools/release/work/build-tools"
    mkdir -p "$NDK_CLANG_SHIM_DIR"
    ln -sfn "$NDK_CLANG" "$NDK_CLANG_SHIM_DIR/clang"
    if [[ -x "$NDK_CLANGXX" ]]; then
      ln -sfn "$NDK_CLANGXX" "$NDK_CLANG_SHIM_DIR/clang++"
    fi
    PATH="$NDK_CLANG_SHIM_DIR:$NDK_CLANG_BIN_DIR:$PATH"
  fi
fi

# Use the workspace's LLVM 21 runtime for bindgen when the system has no libclang.
if [[ -z "${LIBCLANG_PATH:-}" && -n "$OPERIT_BUILD_TOOL_ROOT" ]]; then
  WORKSPACE_LLVM_LIB="$OPERIT_BUILD_TOOL_ROOT/llvm21/usr/lib/x86_64-linux-gnu"
  if [[ -f "$WORKSPACE_LLVM_LIB/libclang-21.so.21" ]]; then
    OPERIT_LIBCLANG_DIR="$WORKSPACE_LLVM_LIB"
    LIBCLANG_PATH="$WORKSPACE_LLVM_LIB"
    LD_LIBRARY_PATH="$WORKSPACE_LLVM_LIB${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export OPERIT_LIBCLANG_DIR LIBCLANG_PATH LD_LIBRARY_PATH
  fi
fi

# Flutter and Dart need a writable config directory on managed cloud machines.
if [[ -z "${XDG_CONFIG_HOME:-}" || ! -w "$XDG_CONFIG_HOME" ]]; then
  XDG_CONFIG_HOME="$REPO_ROOT/tools/release/work/build-config"
  export XDG_CONFIG_HOME
fi
mkdir -p "$XDG_CONFIG_HOME"
export FLUTTER_SUPPRESS_ANALYTICS=true
COREPACK_HOME="$REPO_ROOT/tools/release/work/corepack"
mkdir -p "$COREPACK_HOME"
export COREPACK_HOME

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust/Cargo is required. Put cargo on PATH or set OPERIT_BUILD_TOOL_ROOT." >&2
  exit 1
fi
if ! command -v fvm >/dev/null 2>&1; then
  echo "FVM is required. Put fvm on PATH or set OPERIT_BUILD_TOOL_ROOT." >&2
  exit 1
fi

exec python3 "$REPO_ROOT/tools/build_scripts/build_flutter_android.py" \
  --enforce-lockfile "$@"
