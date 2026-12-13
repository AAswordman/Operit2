#!/usr/bin/env python3
"""Build Linux CLI archives in Debian 12 from tracked sources and container-owned tools.

The container's objdump verifies the Debian 12 GLIBC baseline before packaging.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

from cli_common import cli_target, host_arch, package_cli_binary
from common import reset_dir

IMAGE_TAG = "operit2-build:debian12"
DEB12_WORK_DIR = REPO_ROOT / "tools" / "release" / "work" / "debian12"
WORKSPACE_DIR = DEB12_WORK_DIR / "workspace"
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
    """Select an installed runtime and honor its explicit per-user storage configuration."""
    candidates = ("podman", "docker") if explicit == "auto" else (explicit,)
    runtime = next((name for name in candidates if shutil.which(name)), None)
    if runtime is None:
        raise RuntimeError(f"Container runtime not found: {', '.join(candidates)}")
    if runtime == "podman" and not os.environ.get("CONTAINERS_STORAGE_CONF"):
        config = Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config")) / "containers/storage.conf"
        if config.is_file():
            os.environ["CONTAINERS_STORAGE_CONF"] = str(config)
    return runtime


def image_exists(runtime: str, tag: str) -> bool:
    command = subprocess.run([runtime, "image", "inspect", tag], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    return command.returncode == 0


# Provisions the build image without `podman build`: buildah mounts the build
# context through kernel overlayfs, which kernels without the overlay module
# cannot service. A scratch container plus `commit` has no such dependency.
def build_image(runtime: str, args: argparse.Namespace, arch: str) -> None:
    base_image = args.base_image or "docker.io/library/debian:12"
    container_platform = "linux/amd64" if arch == "x86_64" else "linux/arm64"
    print(f"Pulling base image {base_image}", flush=True)
    subprocess.run([runtime, "pull", "--platform", container_platform, base_image], check=True)
    setup_container = f"operit2-build-debian12-setup-{arch}"
    subprocess.run([runtime, "rm", "-f", setup_container], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    run_command = [
        runtime, "run", "--platform", container_platform, "--name", setup_container, "--network", "host",
        "-v", f"{REPO_ROOT}:/work:ro",
    ]
    if args.apt_mirror:
        run_command += ["-e", f"DEBIAN_MIRROR={args.apt_mirror}"]
    run_command += passthrough_environment(args)
    run_command += [base_image, "bash", "/work/tools/build_scripts/containers/debian12/image-setup.sh"]
    print("Provisioning image contents", flush=True)
    subprocess.run(run_command, check=True)
    subprocess.run([
        runtime, "commit",
        "--change", 'ENV PATH="/opt/operit-cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"',
        "--change", "ENV COREPACK_ENABLE_DOWNLOAD_PROMPT=0",
        "--change", "ENV RUSTUP_HOME=/opt/operit-rustup",
        "--change", "ENV CARGO_HOME=/opt/operit-cargo",
        "--change", "WORKDIR /work",
        setup_container, native_ui_image_tag(arch),
    ], check=True)
    subprocess.run([runtime, "rm", "-f", setup_container], check=True)


def git_files(directory: Path) -> set[str]:
    """Read tracked paths from the real index, including staged additions and working edits."""
    raw = subprocess.check_output(["git", "-C", str(directory), "ls-files", "-z"])
    return {os.fsdecode(name) for name in raw.split(b"\0") if name}


def reset_workspace_entry(path: Path) -> None:
    """Remove a workspace entry of any shape; tracked paths are files or symlinks,
    but an interrupted sync or an upstream file-to-symlink reshape can leave a
    stale directory in their place which git's index no longer lists."""
    if path.is_dir() and not path.is_symlink():
        shutil.rmtree(path)
    else:
        path.unlink(missing_ok=True)


def sync_workspace(repo_root: Path, workspace: Path) -> None:
    """Copy only tracked sources while retaining caches created by the container itself."""
    names = {name for name in git_files(repo_root) if (repo_root / name).exists() or (repo_root / name).is_symlink()}
    workspace.mkdir(parents=True, exist_ok=True)
    if not (workspace / ".git").is_dir():
        subprocess.run(["git", "-C", str(workspace), "init", "--quiet"], check=True)
    previous = git_files(workspace)
    for name in previous - names:
        reset_workspace_entry(workspace / name)
    for name in names:
        source, target = repo_root / name, workspace / name
        target.parent.mkdir(parents=True, exist_ok=True)
        # shutil.copy2 resolves the destination *inside* an existing directory,
        # so a stale entry at the tracked path must go before the copy or it
        # raises FileExistsError on the remnant (e.g. tools/runtime/ios/arm64).
        reset_workspace_entry(target)
        if source.is_symlink() and not source.resolve().is_relative_to(repo_root.resolve()):
            raise RuntimeError(f"Tracked symlink leaves the source tree: {source}")
        shutil.copy2(source, target, follow_symlinks=False)
    for option, paths in [("--force-remove", previous - names), ("--add", names)]:
        subprocess.run(["git", "-C", str(workspace), "update-index", "-z", option, "--stdin"],
            input=b"".join(os.fsencode(name) + b"\0" for name in sorted(paths)), check=True)


def passthrough_environment(args: argparse.Namespace) -> list[str]:
    """Forward configured mirrors, proxies and explicit build settings."""
    entries = [f"{name}={os.environ[name]}" for name in PASSTHROUGH_ENV_VARS if os.environ.get(name)]
    for entry in args.env:
        if "=" not in entry:
            raise RuntimeError(f"--env expects KEY=VALUE, got: {entry}")
    return [value for entry in entries + args.env for value in ("-e", entry)]


def run_in_container(runtime: str, args: argparse.Namespace, command: list[str], arch: str,
                     *, export_paths: tuple[str, ...] = ()) -> None:
    """Build in a source-only copy, with tool caches and Cargo artifacts owned by the builder."""
    sync_workspace(REPO_ROOT, WORKSPACE_DIR)
    cache = DEB12_WORK_DIR / arch
    mounts = [(WORKSPACE_DIR, "/work"), (DEB12_WORK_DIR / "target", f"/work/{TARGET_SUBDIR.as_posix()}"),
              (cache / "rustup", "/opt/operit-rustup"), (cache / "cargo-home", "/opt/operit-cargo")]
    (WORKSPACE_DIR / TARGET_SUBDIR).mkdir(parents=True, exist_ok=True)
    run_command = [runtime, "run", "--rm", "--network", "host"]
    run_command += ["--userns=keep-id"] if runtime == "podman" else ["--user", f"{os.getuid()}:{os.getgid()}"]
    for source, target in mounts:
        source.mkdir(parents=True, exist_ok=True)
        run_command += ["-v", f"{source}:{target}"]
    run_command += ["-e", "HOME=/opt/operit-cargo/home", "-e", f"CARGO_TARGET_DIR=/work/{TARGET_SUBDIR.as_posix()}"]
    subprocess.run(run_command + passthrough_environment(args) + [native_ui_image_tag(arch), *command],
                   check=True)
    for relative in export_paths:
        reset_dir(REPO_ROOT / relative)
        shutil.copytree(WORKSPACE_DIR / relative, REPO_ROOT / relative, dirs_exist_ok=True)


# Returns the highest GLIBC symbol version referenced in objdump output.
def highest_glibc_version(text: str) -> tuple[int, ...] | None:
    versions = [tuple(int(part) for part in found.split(".")) for found in re.findall(r"GLIBC_([0-9.]+)", text)]
    return max(versions, default=None)


# Fails when the binary references glibc symbols newer than Debian 12 ships.
def verify_glibc_version(binary_path: Path) -> str:
    highest = highest_glibc_version(binary_path.with_suffix(".symbols").read_text(encoding="utf-8"))
    if highest is None:
        raise RuntimeError(f"No glibc symbol versions found in {binary_path}")
    if highest > DEBIAN_GLIBC_VERSION:
        formatted = ".".join(str(part) for part in highest)
        raise RuntimeError(f"{binary_path} references GLIBC_{formatted}, newer than the Debian 12 baseline")
    return ".".join(str(part) for part in highest)


def main() -> int:
    args = parse_args()
    runtime = select_runtime(args.runtime)
    for arch in selected_arches(args.arches):
        tag = native_ui_image_tag(arch)
        if args.rebuild_image:
            subprocess.run([runtime, "rmi", tag], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if args.rebuild_image or not image_exists(runtime, tag):
            build_image(runtime, args, arch)
        if args.shell:
            run_in_container(runtime, args, ["bash"], arch)
            return 0
        run_in_container(runtime, args, ["bash", "/work/tools/build_scripts/containers/debian12/container-build.sh", arch], arch)
        binary = DEB12_WORK_DIR / "target" / RUST_TARGETS[arch] / "release/operit2"
        print(f"CLI binary: {binary} (glibc <= {verify_glibc_version(binary)})", flush=True)
        package_cli_binary(cli_target("linux", arch), binary, binary.with_name("operit-linux-ui"))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
