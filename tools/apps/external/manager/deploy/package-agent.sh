#!/usr/bin/env bash
set -euo pipefail

[[ $# == 1 ]] || { printf 'Usage: package-agent.sh OUTPUT_DIRECTORY\n' >&2; exit 2; }
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
output=$(realpath -- "$1")
version=$(node -p 'require(process.argv[1]).version' "$root/package.json")
staging=$(mktemp -d)
trap 'rm -rf -- "$staging"' EXIT
cd -- "$root"
tar --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner -cf - \
    package.json package-lock.json src/node src/shared deploy | gzip -n > "$staging/operit-manager-$version.tar.gz"
name="operit-manager-$version.tar.gz"
install -m 0644 "$staging/$name" "$output/$name"
install -m 0644 deploy/install-agent.sh "$output/install-agent.sh"
(cd -- "$output" && sha256sum -- "$name" > "$name.sha256")
