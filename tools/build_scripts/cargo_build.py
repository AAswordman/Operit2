#!/usr/bin/env python3
"""Run Cargo with source paths that are safe to ship in diagnostics and symbols."""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys
from collections.abc import Mapping, Sequence

from models_dev_bundle import prepare_build_catalog
from build_cache import maintain_build_cache


REPO_ROOT = Path(os.path.abspath(__file__)).parents[2]


def cargo_argument(command: Sequence[str], name: str) -> str | None:
    args = [str(arg) for arg in command]
    for index, value in enumerate(args):
        if value.startswith(name + "="):
            return value[len(name) + 1:]
        if value == name and index + 1 < len(args):
            return args[index + 1]
    return None


def tls_toolchain_environment(env: dict[str, str], command: Sequence[str], cwd: Path | None) -> dict[str, str]:
    """Places the pieces BoringSSL needs (the tls-profiles host feature) where cargo finds them.

    boring-sys runs bindgen, which loads libclang, and assembles with NASM. Windows ships
    neither, so tools/build_scripts/prepare_tls_toolchain.py keeps both under .ci-tools, and
    this puts them in front of cargo for the manifests that build desktop targets. Android
    builds take the toolchain from Gradle (ANDROID_NDK_HOME, the NDK's CMake toolchain and
    LIBCLANG_PATH); iOS, OpenHarmony and Wasm targets never build BoringSSL; Linux and macOS
    use their system packages.
    """
    if sys.platform != "win32":
        return env
    target = cargo_argument(command, "--target") or env.get("CARGO_BUILD_TARGET") or ""
    if any(name in target for name in ("android", "ohos", "ios", "wasm32")):
        return env
    manifest = Path(cargo_argument(command, "--manifest-path") or (cwd or Path.cwd()) / "Cargo.toml")
    if not manifest.is_file() or "tls-profiles" not in manifest.read_text(encoding="utf-8"):
        return env
    nasm = REPO_ROOT / ".ci-tools" / "nasm" / "nasm.exe"
    libclang = REPO_ROOT / ".ci-tools" / "libclang" / "Lib" / "site-packages" / "clang" / "native"
    if not nasm.is_file() or not (libclang / "libclang.dll").is_file():
        raise SystemExit(
            "BoringSSL's build needs NASM and libclang under .ci-tools: run "
            ".venv/Scripts/python.exe tools/build_scripts/prepare_tls_toolchain.py")
    env["PATH"] = os.pathsep.join([str(nasm.parent), env.get("PATH", "")])
    env["LIBCLANG_PATH"] = str(libclang)
    return env


def cargo_build_environment(
    command: Sequence[str, Path],
    environment: Mapping[str, str] | None = None,
    *,
    repo_root: Path = REPO_ROOT,
    cwd: Path | None = None,
) -> dict[str, str]:
    env = tls_toolchain_environment(dict(os.environ if environment is None else environment), command, cwd)
    args = [str(arg) for arg in command]

    def argument(name: str) -> str | None:
        return cargo_argument(args, name)

    def absolute(path: Path) -> Path:
        return Path(os.path.abspath(path if path.is_absolute() else (cwd or Path.cwd()) / path))

    # Match Cargo's environment flag precedence. Encoded flags keep paths with
    # spaces intact, including generated sources included through OUT_DIR.
    if "CARGO_ENCODED_RUSTFLAGS" in env:
        flags = [flag for flag in env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f") if flag]
    else:
        rustflags = env.get("RUSTFLAGS")
        if rustflags is None:
            target = argument("--target") or env.get("CARGO_BUILD_TARGET")
            if target:
                rustflags = env.get(f"CARGO_TARGET_{target.upper().replace('-', '_')}_RUSTFLAGS")
        flags = (rustflags if rustflags is not None else "-Awarnings").split()

    home = Path.home()
    mappings = [
        (home, "/build-home"),
        (Path(env.get("CARGO_HOME") or home / ".cargo"), "/cargo"),
        (Path(env.get("RUSTUP_HOME") or home / ".rustup"), "/rustup"),
    ]
    target_dir = argument("--target-dir") or env.get("CARGO_TARGET_DIR") or env.get("CARGO_BUILD_TARGET_DIR")
    if target_dir and not absolute(Path(target_dir)).is_relative_to(repo_root):
        mappings.append((absolute(Path(target_dir)), "/operit-target"))
    # rustc uses the last matching mapping: keep repository paths more useful
    # than the general home/cache mappings, also for a symlinked checkout.
    mappings.append((repo_root, "/operit"))
    for source, destination in mappings:
        source = absolute(source)
        for path in dict.fromkeys((source, source.resolve())):
            for prefix in dict.fromkeys((str(path), path.as_posix())):
                flag = f"--remap-path-prefix={prefix}={destination}"
                if flag not in flags:
                    flags.append(flag)
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    env.pop("RUSTFLAGS", None)
    # Line tables preserve source locations and backtraces without full type symbols.
    env.setdefault("CARGO_PROFILE_DEV_DEBUG", "1")
    env.setdefault("CARGO_PROFILE_TEST_DEBUG", "1")
    return env


def main() -> int:
    command = sys.argv[1:]
    if not command:
        raise SystemExit("usage: cargo_build.py <cargo executable> <arguments...>")
    maintain_build_cache(REPO_ROOT)
    prepare_build_catalog(command)
    return subprocess.run(command, env=cargo_build_environment(command)).returncode


if __name__ == "__main__":
    raise SystemExit(main())
