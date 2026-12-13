#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_dir="$(cd "$script_dir/../../.." && pwd)"
version="$(python3 - "$repo_dir/tools/runtime/alpine-rootfs.json" <<'PY'
import json, sys
with open(sys.argv[1], encoding='utf-8') as source:
    print(json.load(source)['version'])
PY
)"
output="$repo_dir/apps/flutter/app/ohos/entry/src/main/resources/rawfile/ohos-vroot/alpine-minirootfs-$version-aarch64.tar.gz"

exec bash "$repo_dir/tools/runtime/linux/build_rootfs_linux.sh" aarch64 "$output"
