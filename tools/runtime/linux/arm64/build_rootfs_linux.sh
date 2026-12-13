#!/usr/bin/env bash
set -euo pipefail
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_dir="$(cd "$script_dir/../../../.." && pwd)"
exec bash "$script_dir/../build_rootfs_linux.sh" aarch64 "$repo_dir/apps/flutter/app/ios/Runner/arm64-rootfs.tar.gz" ios
