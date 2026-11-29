#!/usr/bin/env python3
from app_build_options import add_app_build_options, apply_app_build_options, flutter_build_options

import argparse
import os
import shutil
import sys
from pathlib import Path

from common import (
    DIST_DIR,
    REPO_ROOT,
    release_asset_name,
    FLUTTER_APP_DIR,
    compress_tar_gz,
    flutter_command,
    flutter_pub_get,
    prepare_plugin_assets,
    require_command,
    host_arch,
    run,
)

CLI_MANIFEST = REPO_ROOT / "apps" / "cli" / "Cargo.toml"
CLI_BINARY_NAME = "operit2-cli"


# Builds the CLI binary and stages it beside the GUI executable so one app
# installation also serves the TUI, the gateway, and headless CLI commands.
def stage_cli_into_bundle(bundle: Path) -> None:
    require_command("cargo")
    prepare_plugin_assets()
    run([
        "cargo",
        "build",
        "--release",
        "--manifest-path",
        str(CLI_MANIFEST),
        "--bin",
        CLI_BINARY_NAME,
    ])
    binary = REPO_ROOT / "apps" / "cli" / "target" / "release" / CLI_BINARY_NAME
    if not binary.is_file():
        raise RuntimeError(f"CLI binary was not produced: {binary}")
    destination = bundle / CLI_BINARY_NAME
    shutil.copy2(binary, destination)
    os.chmod(destination, 0o755)
    print(f"Bundled CLI: {destination}", flush=True)


# Parses command-line options for the Linux Flutter build.
def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Build the Operit2 Linux Flutter app.")
    parser.add_argument("--build-name")
    parser.add_argument("--build-number")
    parser.add_argument("--archive-path", type=Path)
    parser.add_argument("--enforce-lockfile", action="store_true")
    add_app_build_options(parser)
    return parser.parse_args()


# Builds the Linux Flutter app and writes a release archive.
def main() -> int:
    args = parse_args()
    apply_app_build_options(args)
    prepare_plugin_assets(flutter_assets=True)
    flutter_pub_get(enforce_lockfile=args.enforce_lockfile)
    command = [flutter_command(), "build", "linux", "--release", "--no-pub"]
    command.extend(flutter_build_options(args))
    if args.build_name:
        command.extend(["--build-name", args.build_name])
    if args.build_number:
        command.extend(["--build-number", args.build_number])
    run(command, cwd=FLUTTER_APP_DIR)
    bundle = FLUTTER_APP_DIR / "build" / "linux" / "x64" / "release" / "bundle"
    stage_cli_into_bundle(bundle)
    archive_path = args.archive_path or DIST_DIR / release_asset_name("app", "linux", host_arch(), "tar.gz")
    compress_tar_gz(bundle, archive_path)
    print(f"Linux archive: {archive_path}", flush=True)
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1)
