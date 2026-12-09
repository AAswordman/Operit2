#!/usr/bin/env python3
"""Fetch the pinned OpenHarmony V8 source into an external build cache."""
from __future__ import annotations

import os
from pathlib import Path
import subprocess
import sys


V8_REPOSITORY = "https://gitcode.com/openharmony-tpc/chromium_v8.git"
V8_REVISION = "ca418acc00da96fd31f56ea71218fc25fc8b7e39"


def cache_root() -> Path:
    """Returns the per-user cache root outside the source checkout."""
    if sys.platform == "win32":
        base = Path(os.environ["LOCALAPPDATA"])
    elif sys.platform == "darwin":
        base = Path.home() / "Library" / "Caches"
    else:
        base = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache"))
    return base / "Operit" / "ohos-v8"


def run_git(arguments: list[str], cwd: Path | None = None) -> str:
    """Runs Git and reports the exact command when source preparation fails."""
    result = subprocess.run(
        ["git", *arguments], cwd=cwd, text=True,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    if result.returncode:
        print(result.stderr, file=sys.stderr)
        result.check_returncode()
    return result.stdout.strip()


def prepare_source() -> Path:
    """Checks out the immutable V8 revision outside the project directory."""
    root = cache_root()
    source = root / "chromium_v8" / V8_REVISION
    source.parent.mkdir(parents=True, exist_ok=True)
    if not (source / ".git").exists():
        run_git(["init", source])
        run_git(["remote", "add", "origin", V8_REPOSITORY], cwd=source)
    present = subprocess.run(["git", "cat-file", "-e", V8_REVISION + "^{commit}"],
                             cwd=source, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if present.returncode:
        run_git(["fetch", "--depth=1", "--filter=blob:none", "origin", V8_REVISION], cwd=source)
    run_git(["sparse-checkout", "disable"], cwd=source)
    run_git(["checkout", "--force", "--detach", V8_REVISION], cwd=source)
    actual = run_git(["rev-parse", "HEAD"], cwd=source)
    if actual != V8_REVISION:
        raise RuntimeError(f"OpenHarmony V8 source revision mismatch: {actual}")
    required = (source / "include" / "v8.h", source / "src" / "api" / "api.cc")
    missing = [path for path in required if not path.is_file()]
    if missing:
        raise RuntimeError("OpenHarmony V8 source checkout is incomplete: " + ", ".join(map(str, missing)))
    return source


if __name__ == "__main__":
    print(prepare_source())
