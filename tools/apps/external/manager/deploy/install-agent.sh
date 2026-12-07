#!/usr/bin/env bash
set -euo pipefail
umask 077

[[ $# == 2 && $2 =~ ^[0-9a-f]{64}$ ]] || { printf 'Usage: install-agent.sh PACKAGE.tar.gz SHA256\n' >&2; exit 2; }
[[ $EUID != 0 ]] || { printf 'Run the installer as the rootless node service account.\n' >&2; exit 1; }
node -e 'if (Number(process.versions.node.split(".")[0]) < 24) process.exit(1)'
archive=$(realpath -- "$1")
read -r checksum _ < <(sha256sum -- "$archive")
[[ $checksum == "$2" ]] || { printf 'Manager archive checksum mismatch.\n' >&2; exit 1; }
root="$HOME/.local/share/operit-manager"
config="$HOME/.config/operit-manager"
units="$HOME/.config/systemd/user"
mkdir -p -- "$root/releases" "$config" "$units"
exec 9>"$root/.install.lock"
flock -x 9
stage=$(mktemp -d "$root/.install.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
tar --extract --gzip --no-same-owner --no-same-permissions --file "$archive" --directory "$stage"
version=$(node -p 'require(process.argv[1]).version' "$stage/package.json")
[[ ${#version} -le 64 && $version =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[a-z0-9]+([.-][a-z0-9]+)*)?$ ]]
release="$root/releases/$version"
if [[ -d $release ]]; then
    [[ $(cat -- "$release/.archive-sha256") == "$checksum" ]] || {
        printf 'This manager version is already installed with a different archive.\n' >&2; exit 1;
    }
else
    npm ci --prefix "$stage" --omit=dev --ignore-scripts --no-audit --no-fund
    node --check "$stage/src/node/main.ts"
    printf '%s\n' "$checksum" > "$stage/.archive-sha256"
    mv -T -- "$stage" "$release"
    stage=$(mktemp -d "$root/.install.XXXXXXXX")
fi
if [[ ! -e "$config/manager.env" ]]; then
    install -m 0600 "$release/deploy/manager.env.example" "$config/manager.env"
fi
ln -s -- "releases/$version" "$stage/current"
mv -Tf -- "$stage/current" "$root/current"
install -m 0644 "$release/deploy/operit-manager.service" "$units/operit-manager.service"
systemctl --user daemon-reload
systemctl --user try-restart operit-manager.service
printf 'Operit node manager %s installed. Configuration: %s/manager.env\n' "$version" "$config"
