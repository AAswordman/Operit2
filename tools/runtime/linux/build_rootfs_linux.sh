#!/usr/bin/env bash
set -euo pipefail
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_dir="$(cd "$script_dir/../../.." && pwd)"
architecture="${1:?Select aarch64 or x86}"
[[ "$(uname -s)" == Linux && "$EUID" -eq 0 ]] || { echo 'Run this build as root on Linux.' >&2; exit 1; }
case "$architecture" in
    aarch64) manifest="$script_dir/arm64/rootfs.json"; node_version=24 ;;
    x86) manifest="$script_dir/ish/rootfs.json"; node_version=20 ;;
    *) echo "Unsupported guest architecture: $architecture" >&2; exit 1 ;;
esac
output="${2:-$script_dir/build/rootfs-$architecture.tar.gz}"
readarray -t metadata < <(python3 - "$manifest" <<'PY'
import json, sys
metadata = json.load(open(sys.argv[1]))
print(metadata['url'])
print(metadata['sha256'])
PY
)
url="${metadata[0]}"
checksum="${metadata[1]}"
mirror="${url%/releases/*}"
work="$(mktemp -d /var/tmp/operit-linux-rootfs.XXXXXX)"
root="$work/root"
mounted=()
temporary=""
# Releases only this invocation's mounts before deleting its checked private build tree.
cleanup() {
    local result=$? index
    trap - EXIT
    for ((index=${#mounted[@]}-1; index>=0; index--)); do
        if ! umount "${mounted[$index]}"; then echo "Retained mounted build tree: $work" >&2; exit 1; fi
    done
    [[ "$work" == /var/tmp/operit-linux-rootfs.* && "$work" != /var/tmp ]] || exit 1
    rm -rf -- "$work"
    if [[ -n "$temporary" ]]; then rm -f -- "$temporary"; fi
    exit "$result"
}
trap cleanup EXIT
curl --ipv4 --fail --location --retry 3 "$url" -o "$work/base.tar.gz"
printf '%s  %s\n' "$checksum" "$work/base.tar.gz" | sha256sum --check -
mkdir "$root"
tar --numeric-owner -xzf "$work/base.tar.gz" -C "$root"
mkdir -p "$root"/{dev,proc,sys,tmp,root,home/operit,mnt/host-root,host-root}
chmod 1777 "$root/tmp"
cp /etc/resolv.conf "$root/etc/resolv.conf"
printf '%s/main\n%s/community\n' "$mirror" "$mirror" > "$root/etc/apk/repositories"
mount --bind /dev "$root/dev"; mounted+=("$root/dev")
mount -t proc proc "$root/proc"; mounted+=("$root/proc")
guest=(chroot "$root")
if [[ "$architecture" == aarch64 && "$(uname -m)" != aarch64 ]]; then
    command -v qemu-aarch64-static >/dev/null
    grep -qs '^flags:.*F' /proc/sys/fs/binfmt_misc/qemu-aarch64 || { echo 'Enable persistent AArch64 binfmt support.' >&2; exit 1; }
    install -m755 "$(command -v qemu-aarch64-static)" "$root/tmp/operit-qemu"
    guest+=(/tmp/operit-qemu)
fi
# Runs signed Alpine package installation with no inherited host loader configuration.
run_guest() { env -i HOME=/root LANG=C.UTF-8 PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin "${guest[@]}" "$@"; }
packages=(bash bash-completion "nodejs~$node_version" npm python3 py3-pip py3-virtualenv
    ca-certificates ca-certificates-bundle curl wget git openssh-client coreutils findutils diffutils
    grep sed gawk file tree less nano vim jq tar gzip bzip2 xz zstd zip unzip util-linux procps
    iproute2 iputils bind-tools openssl tzdata build-base linux-headers pkgconf cmake sqlite poppler-utils)
if [[ "$architecture" == aarch64 ]]; then
    packages+=(pnpm uv tesseract-ocr tesseract-ocr-data-eng tesseract-ocr-data-chi_sim
        tesseract-ocr-data-chi_tra tesseract-ocr-data-jpn tesseract-ocr-data-kor font-noto font-noto-cjk)
fi
run_guest /sbin/apk --arch "$architecture" --no-cache add "${packages[@]}"
run_guest /bin/busybox --install -s
run_guest /usr/sbin/update-ca-certificates
run_guest /usr/bin/python3 -c 'assert 6 * 7 == 42'
run_guest /usr/bin/node --jitless -p '6 * 7'
if [[ "$architecture" == aarch64 ]]; then
    python3 "$repo_dir/tools/runtime/node24/verify_alpine_node24.py" "$root/lib/apk/db/installed"
fi
for ((index=${#mounted[@]}-1; index>=0; index--)); do umount "${mounted[$index]}"; done
mounted=()
rm -f "$root/tmp/operit-qemu"
printf '' > "$root/etc/resolv.conf"
mkdir -p "$(dirname "$output")"
temporary="$(mktemp "$(dirname "$output")/.rootfs-$architecture.XXXXXX")"
tar --sort=name --numeric-owner --owner=0 --group=0 -C "$root" -cf - . | gzip -n > "$temporary"
chmod 644 "$temporary"
mv "$temporary" "$output"; temporary=""
sha256sum "$output" > "$output.sha256"
printf 'Built %s\n' "$output"
