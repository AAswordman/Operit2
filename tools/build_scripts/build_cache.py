#!/usr/bin/env python3
"""Bound disposable Cargo incremental state without deleting dependency artifacts."""
from __future__ import annotations

import argparse
from contextlib import contextmanager
import errno
import os
from pathlib import Path
import shutil
import stat
import time


REPO_ROOT = Path(__file__).resolve().parents[2]
GIB = 1024 ** 3


def is_redirected(path: Path) -> bool:
    """Reject symlinks and Windows reparse points without requiring Python 3.12."""
    info = path.lstat()
    return stat.S_ISLNK(info.st_mode) or (
        os.name == "nt" and bool(info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT))


@contextmanager
def build_lock(path: Path, *, blocking: bool = False):
    """Try Cargo-compatible exclusive locking without waiting for a running build."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a+b") as handle:
        announced = False
        while True:
            try:
                if os.name == "nt":
                    import msvcrt
                    handle.seek(0)
                    msvcrt.locking(handle.fileno(), msvcrt.LK_NBLCK, 1)
                else:
                    import fcntl
                    fcntl.flock(handle.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                break
            except OSError as error:
                if error.errno not in (errno.EACCES, errno.EAGAIN, errno.EDEADLK):
                    raise
                if not blocking:
                    yield False
                    return
                if not announced:
                    print(f"BUILD-CACHE waiting for writer: {path}", flush=True)
                    announced = True
                time.sleep(0.1)
        try:
            yield True
        finally:
            if os.name == "nt":
                handle.seek(0)
                msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


def tree_usage(path: Path) -> tuple[int, float]:
    """Measure bytes and the newest modification, rejecting redirected entries."""
    size = 0
    newest = path.stat().st_mtime
    pending = [path]
    while pending:
        directory = pending.pop()
        with os.scandir(directory) as entries:
            for entry in entries:
                if is_redirected(Path(entry.path)):
                    raise ValueError(f"Cache contains a redirected path: {entry.path}")
                stat = entry.stat(follow_symlinks=False)
                newest = max(newest, stat.st_mtime)
                if entry.is_dir(follow_symlinks=False):
                    pending.append(Path(entry.path))
                else:
                    size += stat.st_size
    return size, newest


def incremental_roots(repo_root: Path) -> list[Path]:
    """Find profile caches only inside the project's explicit Cargo output roots."""
    roots = [repo_root / name for name in (
        "core/target", "apps/cli/target",
        "apps/flutter/native/operit-flutter-bridge/target", "target",
    )]
    found = []
    for root in roots:
        if not root.is_dir():
            continue
        if root.resolve() != repo_root.resolve() / root.relative_to(repo_root):
            raise ValueError(f"Cargo output root is redirected: {root}")
        for directory, children, _ in os.walk(root, followlinks=False):
            current = Path(directory)
            children[:] = [name for name in children
                           if name not in {"deps", "build", ".fingerprint", "gn_out", "gn_root"}
                           and not is_redirected(current / name)]
            if current.name == "incremental":
                if current.parent.name in {"debug", "release"}:
                    if not current.resolve().is_relative_to(repo_root.resolve()):
                        raise ValueError(f"Cache escapes repository: {current}")
                    found.append(current)
                children.clear()
    return found


def prune_incremental(path: Path, *, limit_bytes: int, max_age_days: float,
                      apply: bool, now: float) -> tuple[int, int]:
    """Evict old crate sessions under Cargo's profile lock; protect the last hour."""
    with build_lock(path.parent / ".cargo-lock") as acquired:
        if not acquired:
            print(f"BUILD-CACHE busy: {path}", flush=True)
            return 0, 0
        sessions = []
        for child in path.iterdir():
            if is_redirected(child):
                raise ValueError(f"Cache contains a redirected path: {child}")
            if child.is_dir():
                size, modified = tree_usage(child)
                sessions.append((modified, size, child))
        total = sum(size for _, size, _ in sessions)
        reclaimed = count = 0
        for modified, size, child in sorted(sessions):
            age = now - modified
            if age < 3600 or (age < max_age_days * 86400 and total <= limit_bytes):
                continue
            # Recheck the absolute deletion target while holding the build lock.
            if child.resolve().parent != path.resolve():
                raise ValueError(f"Cache deletion escapes incremental directory: {child}")
            print(f"BUILD-CACHE {'remove' if apply else 'would remove'} "
                  f"{size / GIB:.2f} GiB: {child}", flush=True)
            if apply:
                shutil.rmtree(child)
            total -= size
            reclaimed += size
            count += 1
        return count, reclaimed


def maintain_build_cache(repo_root: Path = REPO_ROOT, *, apply: bool = True,
                         force: bool = False, limit_bytes: int | None = None,
                         max_age_days: float = 14) -> tuple[int, int]:
    """Run bounded maintenance at most hourly across Flutter and script invocations."""
    if limit_bytes is None:
        limit_bytes = int(float(os.environ.get("OPERIT_BUILD_CACHE_GIB", "4")) * GIB)
    if limit_bytes < 0 or max_age_days < 0:
        raise ValueError("Cache size and age must be nonnegative")
    state = repo_root / ".ci-tools/build-cache"
    if state.resolve() != repo_root.resolve() / state.relative_to(repo_root):
        raise ValueError(f"Cache maintenance directory is redirected: {state}")
    with build_lock(state / "maintenance.lock") as acquired:
        if not acquired:
            return 0, 0
        stamp = state / "last-maintenance"
        now = time.time()
        if not force and stamp.exists() and now - stamp.stat().st_mtime < 3600:
            return 0, 0
        count = reclaimed = 0
        for path in incremental_roots(repo_root):
            removed, size = prune_incremental(path, limit_bytes=limit_bytes,
                                             max_age_days=max_age_days, apply=apply, now=now)
            count += removed
            reclaimed += size
        if apply:
            stamp.touch()
        if count:
            print(f"BUILD-CACHE {'freed' if apply else 'reclaimable'} "
                  f"{reclaimed / GIB:.2f} GiB in {count} crate caches", flush=True)
        return count, reclaimed


def main() -> None:
    """Report eligible cache files by default; delete only with explicit --apply."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--limit-gib", type=float, default=4)
    parser.add_argument("--max-age-days", type=float, default=14)
    args = parser.parse_args()
    maintain_build_cache(force=True, apply=args.apply,
                         limit_bytes=int(args.limit_gib * GIB), max_age_days=args.max_age_days)


if __name__ == "__main__":
    main()
