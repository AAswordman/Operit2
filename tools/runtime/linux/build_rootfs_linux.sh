#!/usr/bin/env bash
set -euo pipefail
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_dir="$(cd "$script_dir/../../.." && pwd)"
architecture="${1:?Select aarch64 or x86}"
profile="${3:-ohos}"
[[ "$(uname -s)" == Linux && "$EUID" -eq 0 ]] || { echo 'Run this build as root on Linux.' >&2; exit 1; }
node_version=24
case "$architecture" in
    aarch64|x86) ;;
    *) echo "Unsupported guest architecture: $architecture" >&2; exit 1 ;;
esac
output="${2:-$script_dir/build/rootfs-$architecture.tar.gz}"
manifest="$script_dir/../alpine-rootfs.json"
readarray -t metadata < <(python3 - "$manifest" "$architecture" <<'PY'
import json, sys
with open(sys.argv[1], encoding='utf-8') as source:
    metadata = json.load(source)
rootfs = metadata['architectures'][sys.argv[2]]
print(rootfs['url'])
print(rootfs['sha256'])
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
case "$profile" in
    ohos)
        packages=(bash "nodejs~$node_version" npm python3 ca-certificates ca-certificates-bundle poppler-utils)
        if [[ "$architecture" == aarch64 ]]; then
            packages+=(pnpm uv tesseract-ocr fontconfig font-noto-cjk)
        fi
        ;;
    ios)
        packages=(bash bash-completion "nodejs~$node_version" npm python3 py3-pip py3-virtualenv
            ca-certificates ca-certificates-bundle curl wget git openssh-client coreutils findutils diffutils
            grep sed gawk file tree less nano vim jq tar gzip bzip2 xz zstd zip unzip util-linux procps
            iproute2 iputils bind-tools openssl tzdata build-base linux-headers pkgconf cmake sqlite poppler-utils)
        if [[ "$architecture" == aarch64 ]]; then
            packages+=(pnpm uv tesseract-ocr tesseract-ocr-data-eng tesseract-ocr-data-chi_sim
                tesseract-ocr-data-chi_tra tesseract-ocr-data-jpn tesseract-ocr-data-kor font-noto font-noto-cjk)
        fi
        ;;
    *) echo "Unsupported rootfs profile: $profile" >&2; exit 1 ;;
esac
run_guest /sbin/apk --arch "$architecture" --no-cache add "${packages[@]}"
run_guest /bin/busybox --install -s
run_guest /usr/sbin/update-ca-certificates
run_guest /usr/bin/python3 -c 'assert 6 * 7 == 42'
run_guest /usr/bin/node --jitless -p '6 * 7'
if [[ "$architecture" == aarch64 ]]; then
    python3 "$repo_dir/tools/runtime/node24/verify_alpine_node24.py" "$root/lib/apk/db/installed"
fi
if [[ "$profile" == ohos && "$architecture" == aarch64 ]]; then
    tessdata_commit=65727574dfcd264acbb0c3e07860e4e9e9b22185
    mkdir -p "$root/usr/share/tessdata" "$root/usr/share/fonts/operit" "$root/usr/share/licenses/tessdata-fast"
    declare -A tessdata_sha256=(
        [eng]=7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2
        [chi_sim]=a5fcb6f0db1e1d6d8522f39db4e848f05984669172e584e8d76b6b3141e1f730
        [chi_tra]=529c5b5797d64b126065cd55f2bb4c7fd7b15790798091b1ff259941a829330b
        [jpn]=1f5de9236d2e85f5fdf4b3c500f2d4926f8d9449f28f5394472d9e8d83b91b4d
        [kor]=6b85e11d9bbf07863b97b3523b1b112844c43e713df8b66418a081fd1060b3b2
    )
    for language in eng chi_sim chi_tra jpn kor; do
        model="$work/$language.traineddata"
        curl --ipv4 --fail --location --retry 3 \
            "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$tessdata_commit/$language.traineddata" \
            -o "$model"
        printf '%s  %s\n' "${tessdata_sha256[$language]}" "$model" | sha256sum --check -
        install -m644 "$model" "$root/usr/share/tessdata/$language.traineddata"
    done
    license="$work/tessdata-fast-LICENSE"
    curl --ipv4 --fail --location --retry 3 \
        "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/$tessdata_commit/LICENSE" \
        -o "$license"
    printf '%s  %s\n' cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30 "$license" | sha256sum --check -
    install -m644 "$license" "$root/usr/share/licenses/tessdata-fast/LICENSE"
    install -m644 "$root/usr/share/fonts/noto/NotoSansCJK-Regular.ttc" \
        "$root/usr/share/fonts/operit/NotoSansCJK-Regular.ttc"
    run_guest /sbin/apk --no-cache del font-noto-cjk
    run_guest /usr/bin/fc-cache -f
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
