#!/usr/bin/env python3
"""Build the Linux CLI inside a Debian 12 container.

Binaries linked in Debian 12 keep their glibc symbol references within the
2.36 baseline, so they run on distributions that reject binaries built on
newer hosts (`GLIBC_2.xx not found`). Packaging and embedded plugin assets
match the regular Linux CLI build; the musl release build stays available
through build_cli_linux.py.

The container never builds in the host checkout. The driver mirrors the files
git tracks into a container-owned workspace and mounts it as /work, so every
ignored path (virtualenvs, tool caches, node_modules, generated assets) is
prepared inside the container from pinned versions and nothing the host
happens to have installed or generated can reach the build.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import stat
import subprocess
import sys
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

from cli_common import host_arch, verify_cli_plugin_assets, write_cli_installer_files
from common import (
    DIST_DIR,
    compress_tar_gz,
    copy_required_file,
    release_asset_name,
    reset_dir,
)

CONTAINER_DIR = SCRIPTS_DIR / "containers" / "debian12"
IMAGE_TAG = "operit2-build:debian12"
DEB12_WORK_DIR = REPO_ROOT / "tools" / "release" / "work" / "debian12"
# The container's /work: the tracked source files plus everything the container prepares.
WORKSPACE_DIR = DEB12_WORK_DIR / "workspace"
SOURCE_MANIFEST = DEB12_WORK_DIR / "source-manifest.json"
# The shared Cargo target directory, nested inside the workspace mount.
TARGET_SUBDIR = DEB12_WORK_DIR.relative_to(REPO_ROOT) / "target"
RUST_TARGETS = {
    "x86_64": "x86_64-unknown-linux-gnu",
    "aarch64": "aarch64-unknown-linux-gnu",
}
DEBIAN_GLIBC_VERSION = (2, 36)
# Forwarded into the container when present on the host: proxies for the
# default endpoints, the rustup mirrors for restricted networks, and the
# release-pinned toolchain version.
PASSTHROUGH_ENV_VARS = (
    "RUST_TOOLCHAIN_VERSION",
    "RUSTUP_DIST_SERVER",
    "RUSTUP_UPDATE_ROOT",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
)


def native_ui_image_tag(arch: str) -> str:
    """Keep architecture-specific native runtime builders separate from older CLI-only images."""
    return f"{IMAGE_TAG}-{arch}-native-ui-v1"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--arches", default="host", choices=["host", "all", "x86_64", "aarch64"])
    parser.add_argument("--runtime", default="auto", choices=["auto", "docker", "podman"])
    parser.add_argument("--base-image", default=None, help="Base image for the initial container build (default: docker.io/library/debian:12)")
    parser.add_argument("--apt-mirror", default=None, help="Scheme-less Debian mirror base used while building the image, e.g. mirrors.ustc.edu.cn (requires --rebuild-image to apply later)")
    parser.add_argument("--env", action="append", default=[], metavar="KEY=VALUE", help="Additional environment variable forwarded into the container")
    parser.add_argument("--rebuild-image", action="store_true", help="Rebuild the container image even when it already exists")
    parser.add_argument("--shell", action="store_true", help="Open an interactive shell in the container instead of building")
    return parser.parse_args()


def selected_arches(arch_mode: str) -> list[str]:
    if arch_mode == "host":
        return [host_arch()]
    if arch_mode == "all":
        return list(RUST_TARGETS)
    return [arch_mode]


def select_runtime(explicit: str) -> str:
    if explicit != "auto":
        if shutil.which(explicit) is None:
            raise RuntimeError(f"Container runtime not found: {explicit}")
        return explicit
    for name in ("podman", "docker"):
        if shutil.which(name) is not None:
            return name
    raise RuntimeError("Neither podman nor docker was found; install podman for rootless builds")


# Returns extra environment for every runtime subprocess. Rootless podman
# fails on btrfs home filesystems when a distro drop-in pins the overlay
# driver; the user storage configuration (btrfs on such machines) is the
# working fallback.
def runtime_extra_env(runtime: str) -> dict[str, str]:
    if runtime != "podman":
        return {}
    probe = subprocess.run([runtime, "info"], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    if probe.returncode == 0 and "overwritten by graph driver" not in (probe.stderr or ""):
        return {}
    custom_home = os.environ.get("XDG_CONFIG_HOME")
    config_home = Path(custom_home) if custom_home else Path.home() / ".config"
    candidate = config_home / "containers" / "storage.conf"
    if candidate.is_file():
        trial = {**os.environ, "CONTAINERS_STORAGE_CONF": str(candidate)}
        retry = subprocess.run([runtime, "info"], env=trial, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if retry.returncode == 0:
            print(f"podman's default storage configuration is unusable; using CONTAINERS_STORAGE_CONF={candidate}", flush=True)
            return {"CONTAINERS_STORAGE_CONF": str(candidate)}
    raise RuntimeError(
        f"Container storage is not configured: '{runtime} info' failed. On btrfs filesystems set"
        ' driver = "btrfs" in ~/.config/containers/storage.conf, then export'
        " CONTAINERS_STORAGE_CONF=~/.config/containers/storage.conf"
    )


def image_exists(runtime: str, tag: str, extra_env: dict[str, str]) -> bool:
    command = subprocess.run([runtime, "image", "inspect", tag], env={**os.environ, **extra_env}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return command.returncode == 0


# Provisions the build image without `podman build`: buildah mounts the build
# context through kernel overlayfs, which kernels without the overlay module
# cannot service. A scratch container plus `commit` has no such dependency.
def build_image(runtime: str, args: argparse.Namespace, extra_env: dict[str, str], arch: str) -> None:
    base_image = args.base_image or "docker.io/library/debian:12"
    container_platform = "linux/amd64" if arch == "x86_64" else "linux/arm64"
    env = {**os.environ, **extra_env}
    print(f"Pulling base image {base_image}", flush=True)
    subprocess.run([runtime, "pull", "--platform", container_platform, base_image], check=True, env=env)
    setup_container = f"operit2-build-debian12-setup-{arch}"
    subprocess.run([runtime, "rm", "-f", setup_container], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    run_command = [
        runtime, "run", "--platform", container_platform, "--name", setup_container, "--network", "host",
        "-v", f"{REPO_ROOT}:/work:ro",
    ]
    if args.apt_mirror:
        run_command += ["-e", f"DEBIAN_MIRROR={args.apt_mirror}"]
    for name in PASSTHROUGH_ENV_VARS:
        value = os.environ.get(name)
        if value:
            run_command += ["-e", f"{name}={value}"]
    run_command += [base_image, "bash", "/work/tools/build_scripts/containers/debian12/image-setup.sh"]
    print("Provisioning image contents", flush=True)
    subprocess.run(run_command, check=True, env=env)
    subprocess.run([
        runtime, "commit",
        "--change", 'ENV PATH="/opt/operit-cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"',
        "--change", "ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0",
        "--change", "ENV RUSTUP_HOME=/opt/operit-rustup",
        "--change", "ENV CARGO_HOME=/opt/operit-cargo",
        "--change", "WORKDIR /work",
        setup_container, native_ui_image_tag(arch),
    ], check=True, env=env)
    subprocess.run([runtime, "rm", "-f", setup_container], check=True, env=env)


def _git(directory: Path, *arguments: str, stdin: bytes | None = None) -> bytes:
    try:
        completed = subprocess.run(
            ["git", *arguments], cwd=str(directory), check=True, input=stdin,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        )
    except subprocess.CalledProcessError as error:
        detail = error.stderr.decode("utf-8", errors="replace").strip()
        raise RuntimeError(f"git {' '.join(arguments)} failed in {directory}: {detail}") from error
    return completed.stdout


def _decoded_paths(raw: bytes) -> list[str]:
    return sorted({record.decode("utf-8", "surrogateescape") for record in raw.split(b"\0") if record})


# Lists the files git tracks that still exist in the working tree. Tracked
# paths carry uncommitted edits, so the workspace mirrors the checkout, while
# files git ignores or does not track never enter the container.
def tracked_source_files(repo_root: Path) -> list[str]:
    names = _decoded_paths(_git(repo_root, "ls-files", "-z", "--cached"))
    return [name for name in names if (repo_root / name).is_file()]


# Lists untracked entries git does not ignore, collapsed to their topmost
# directory, for a notice about files the container build cannot see. Empty
# directories and directories holding only ignored files are not reported.
def untracked_source_entries(repo_root: Path) -> list[str]:
    return _decoded_paths(_git(
        repo_root, "ls-files", "-z", "--others", "--exclude-standard", "--directory", "--no-empty-directory",
    ))


# Size, modification time and permission bits identify a changed source file
# without hashing its content.
def source_stamp(path: Path) -> list[int]:
    status = path.lstat()
    return [status.st_size, status.st_mtime_ns, stat.S_IMODE(status.st_mode)]


# Returns the tracked paths to copy and the obsolete paths to remove. The
# stamps recorded by the previous sync are the baseline, not the workspace
# file, because builds legitimately rewrite tracked generated files there.
def plan_source_update(
    previous: dict[str, list[int]], current: dict[str, list[int]],
) -> tuple[list[str], list[str]]:
    copy = sorted(name for name, stamp in current.items() if previous.get(name) != stamp)
    remove = sorted(name for name in previous if name not in current)
    return copy, remove


def _copy_source_file(source: Path, target: Path) -> None:
    if target.is_dir() and not target.is_symlink():
        raise RuntimeError(f"Container workspace path is a directory but the checkout tracks a file: {target}")
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.is_symlink() or target.exists():
        target.unlink()
    if source.is_symlink():
        resolved = os.readlink(source)
        if os.path.isabs(resolved):
            raise RuntimeError(f"Tracked symlink cannot be mirrored into the container: {source} -> {resolved}")
        target.symlink_to(resolved)
    else:
        shutil.copy2(source, target)


# The plugin packer enumerates package contents with `git ls-files`, so the
# workspace keeps a git index holding exactly the mirrored files. It stores no
# history: nothing in the container build reads commits.
def register_source_files(workspace: Path, *, added: list[str], removed: list[str]) -> None:
    if not (workspace / ".git").is_dir():
        workspace.mkdir(parents=True, exist_ok=True)
        _git(workspace, "init", "--quiet", "--initial-branch=operit-workspace")
    for option, names in (("--force-remove", removed), ("--add", added)):
        if names:
            _git(workspace, "update-index", "-z", option, "--stdin",
                 stdin=b"".join(name.encode("utf-8", "surrogateescape") + b"\0" for name in names))


# Mirrors the tracked source files into the container-owned workspace and
# returns the number of files copied. Build artifacts and tool caches the
# container keeps in the workspace are left untouched.
def sync_workspace(
    repo_root: Path, workspace: Path = WORKSPACE_DIR, manifest: Path = SOURCE_MANIFEST,
) -> int:
    current = {name: source_stamp(repo_root / name) for name in tracked_source_files(repo_root)}
    previous: dict[str, list[int]] = {}
    if manifest.is_file() and (workspace / ".git").is_dir():
        try:
            previous = json.loads(manifest.read_text(encoding="utf-8"))
        except ValueError:
            previous = {}
    copy, remove = plan_source_update(previous, current)
    for name in remove:
        obsolete = workspace / name
        if obsolete.is_symlink() or obsolete.is_file():
            obsolete.unlink()
    for name in copy:
        _copy_source_file(repo_root / name, workspace / name)
    if copy or remove:
        register_source_files(workspace, added=copy, removed=remove)
        manifest.parent.mkdir(parents=True, exist_ok=True)
        manifest.write_text(json.dumps(current, sort_keys=True), encoding="utf-8")
    return len(copy)


def passthrough_environment(args: argparse.Namespace) -> list[str]:
    entries = []
    for name in PASSTHROUGH_ENV_VARS:
        value = os.environ.get(name)
        if value:
            entries += ["-e", f"{name}={value}"]
    for entry in args.env:
        if "=" not in entry:
            raise RuntimeError(f"--env expects KEY=VALUE, got: {entry}")
        entries += ["-e", entry]
    return entries


# Returns the complete argument list for one container invocation: the
# workspace and cache mounts, the forwarded environment, the image, and then
# `command`. The Cargo target directory is nested inside the workspace mount
# so it stays a build artifact shared by all architectures and survives a
# workspace reset.
def container_command(runtime: str, args: argparse.Namespace, command: list[str], arch: str) -> list[str]:
    cache = DEB12_WORK_DIR / arch
    cache.joinpath("rustup").mkdir(parents=True, exist_ok=True)
    cache.joinpath("cargo-home").mkdir(parents=True, exist_ok=True)
    (DEB12_WORK_DIR / "target").mkdir(parents=True, exist_ok=True)
    (WORKSPACE_DIR / TARGET_SUBDIR).mkdir(parents=True, exist_ok=True)
    run_command = [runtime, "run", "--rm", "--network", "host"]
    if runtime == "podman":
        run_command += ["--userns=keep-id"]
    else:
        run_command += ["--user", f"{os.getuid()}:{os.getgid()}"]
    run_command += [
        "-v", f"{WORKSPACE_DIR}:/work",
        "-v", f"{DEB12_WORK_DIR / 'target'}:/work/{TARGET_SUBDIR.as_posix()}",
        "-v", f"{cache / 'rustup'}:/opt/operit-rustup",
        "-v", f"{cache / 'cargo-home'}:/opt/operit-cargo",
        "-e", "HOME=/opt/operit-cargo/home",
        "-e", f"CARGO_TARGET_DIR=/work/{TARGET_SUBDIR.as_posix()}",
    ]
    return run_command + passthrough_environment(args) + [native_ui_image_tag(arch), *command]


# Runs one container invocation against the workspace after refreshing its
# source files. Paths in `export_paths` are copied from the workspace back to
# the checkout afterwards, for callers that consume in-tree build outputs.
def run_in_container(
    runtime: str, args: argparse.Namespace, command: list[str], extra_env: dict[str, str], arch: str,
    *, export_paths: tuple[str, ...] = (),
) -> None:
    copied = sync_workspace(REPO_ROOT)
    print(f"Container workspace {WORKSPACE_DIR}: {copied} tracked file(s) updated", flush=True)
    run_command = container_command(runtime, args, command, arch)
    print(f"Building CLI in Debian 12 container: {' '.join(run_command[:2])}", flush=True)
    subprocess.run(run_command, check=True, env={**os.environ, **extra_env})
    for relative in export_paths:
        destination = REPO_ROOT / relative
        reset_dir(destination)
        shutil.copytree(WORKSPACE_DIR / relative, destination, dirs_exist_ok=True)


# Reads the dynamic symbol table with the container's objdump, so the host
# needs no binutils.
def glibc_symbol_table(
    runtime: str, args: argparse.Namespace, arch: str, binary_path: Path, extra_env: dict[str, str],
) -> str:
    relative = binary_path.relative_to(REPO_ROOT).as_posix()
    completed = subprocess.run(
        container_command(runtime, args, ["objdump", "-T", f"/work/{relative}"], arch),
        env={**os.environ, **extra_env}, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    if completed.returncode != 0:
        raise RuntimeError(f"objdump failed on {binary_path}: {completed.stderr.strip()}")
    return completed.stdout


# Returns the highest GLIBC symbol version referenced in objdump output.
def highest_glibc_version(text: str) -> tuple[int, ...] | None:
    versions = [tuple(int(part) for part in found.split(".")) for found in re.findall(r"GLIBC_([0-9.]+)", text)]
    if not versions:
        return None
    return max(versions)


# Fails when the binary references glibc symbols newer than Debian 12 ships.
def verify_glibc_version(symbol_table: str, binary_path: Path) -> str:
    highest = highest_glibc_version(symbol_table)
    if highest is None:
        raise RuntimeError(f"No glibc symbol versions found in {binary_path}")
    if highest > DEBIAN_GLIBC_VERSION:
        formatted = ".".join(str(part) for part in highest)
        raise RuntimeError(f"{binary_path} references GLIBC_{formatted}, newer than the Debian 12 baseline")
    return ".".join(str(part) for part in highest)


def package_target(arch: str, runtime: str, args: argparse.Namespace, extra_env: dict[str, str]) -> Path:
    rust_target = RUST_TARGETS[arch]
    binary_path = DEB12_WORK_DIR / "target" / rust_target / "release" / "operit2"
    if not binary_path.is_file():
        raise RuntimeError(f"Expected container build output not found: {binary_path}")
    verify_cli_plugin_assets(binary_path)
    glibc_version = verify_glibc_version(
        glibc_symbol_table(runtime, args, arch, binary_path, extra_env), binary_path)

    package_dir = DEB12_WORK_DIR / "package" / f"cli-linux-{arch}"
    reset_dir(package_dir)
    copy_required_file(binary_path, package_dir / "operit2")
    shutil.copytree(binary_path.with_name("operit-linux-ui"), package_dir / "operit-linux-ui")
    write_cli_installer_files(package_dir, "linux")
    os.chmod(package_dir / "operit2", 0o755)
    for name in ("install.sh", "uninstall.sh"):
        os.chmod(package_dir / name, 0o755)
    package_path = DIST_DIR / release_asset_name("cli", "linux", arch, "tar.gz")
    compress_tar_gz(package_dir, package_path)
    print(f"CLI binary: {binary_path} (glibc <= {glibc_version})", flush=True)
    print(f"CLI archive: {package_path}", flush=True)
    return package_path


def report_untracked_sources(repo_root: Path) -> None:
    untracked = untracked_source_entries(repo_root)
    if untracked:
        shown = ", ".join(untracked[:8]) + (f", and {len(untracked) - 8} more" if len(untracked) > 8 else "")
        print(f"Not part of the container build (untracked; git add if needed): {shown}", flush=True)


def main() -> int:
    args = parse_args()
    if shutil.which("git") is None:
        raise RuntimeError("git is required: the container build mirrors the files git tracks")
    runtime = select_runtime(args.runtime)
    extra_env = runtime_extra_env(runtime)
    report_untracked_sources(REPO_ROOT)
    for arch in selected_arches(args.arches):
        tag = native_ui_image_tag(arch)
        if args.rebuild_image:
            subprocess.run([runtime, "rmi", tag], env={**os.environ, **extra_env}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if args.rebuild_image or not image_exists(runtime, tag, extra_env):
            build_image(runtime, args, extra_env, arch)
        if args.shell:
            run_in_container(runtime, args, ["bash"], extra_env, arch)
            return 0
        run_in_container(runtime, args, ["bash", "/work/tools/build_scripts/containers/debian12/container-build.sh", arch], extra_env, arch)
        package_target(arch, runtime, args, extra_env)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
