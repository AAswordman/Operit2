#!/usr/bin/env bash
set -euo pipefail
export PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_dir="$(cd "$script_dir/../../../.." && pwd)"
case "${PLATFORM_NAME:?Xcode PLATFORM_NAME is required}" in
    iphoneos) target=ios ;;
    iphonesimulator) target=ios-simulator ;;
    *) printf 'Unsupported ARM64 runtime platform: %s\n' "$PLATFORM_NAME" >&2; exit 1 ;;
esac
for arch in ${ARCHS:-arm64}; do
    if [[ "$arch" != arm64 ]]; then
        printf 'The iOS runtime supports arm64 devices and arm64 simulators; received %s\n' "$arch" >&2
        exit 1
    fi
done
archive="$script_dir/Runner/arm64-rootfs.tar.gz"
if [[ ! -f "$archive" || -L "$archive" ]]; then
    printf 'Missing ARM64 root archive: %s. Prepare it with tools/runtime/linux/arm64/build_rootfs_linux.sh before building iOS.\n' "$archive" >&2
    exit 1
fi
output_dir="${DERIVED_FILE_DIR:?Xcode DERIVED_FILE_DIR is required}/Arm64Runtime"
mkdir -p "$output_dir"
export OPERIT_ARM64_BUILD_DIR="$output_dir/build"
export OPERIT_ARM64_BUILD_TYPE=Release
export OPERIT_ARM64_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-16.4}"
# Xcode adds this to its script environment; nested CMake/Make must not inherit it.
unset SDKROOT
aot_profile="${OPERIT_ARM64_GUEST_AOT_PROFILE:-}"
aot_args=(
    "-DOPERIT_ARM64_GUEST_AOT_PROFILE=$aot_profile"
    "-DOPERIT_ARM64_GUEST_AOT_EXTRA_PROFILES="
    "-DOPERIT_ARM64_GUEST_AOT_ELFS="
    "-DOPERIT_ARM64_GUEST_AOT_TRACES=OFF"
    "-DOPERIT_ARM64_GUEST_AOT_COVERAGE=OFF"
)
if [[ -n "$aot_profile" ]]; then
    aot_args+=(
        "-DOPERIT_ARM64_GUEST_AOT_LIMIT=16384"
        "-DOPERIT_ARM64_GUEST_AOT_MAX_LENGTH=32"
        "-DOPERIT_ARM64_GUEST_AOT_SCORE_LENGTH=ON"
        "-DOPERIT_ARM64_GUEST_AOT_DIVERSE=ON"
        "-DOPERIT_ARM64_GUEST_AOT_BRANCHES=ON"
        "-DOPERIT_ARM64_GUEST_AOT_INDIRECT=ON"
        "-DOPERIT_ARM64_GUEST_AOT_FOLDED=ON"
        "-DOPERIT_ARM64_GUEST_AOT_INLINE_MEMORY=ON"
        "-DOPERIT_ARM64_GUEST_AOT_REGISTER_MEMORY=ON"
    )
fi
bash "$repo_dir/tools/runtime/linux/arm64/build.sh" "$target" "${aot_args[@]}"
if ! cmp -s "$OPERIT_ARM64_BUILD_DIR/liboperit_arm64.a" "$output_dir/liboperit_arm64.a"; then
    cp "$OPERIT_ARM64_BUILD_DIR/liboperit_arm64.a" "$output_dir/.liboperit_arm64.a.tmp"
    mv -f "$output_dir/.liboperit_arm64.a.tmp" "$output_dir/liboperit_arm64.a"
fi
python3 "$repo_dir/tools/runtime/linux/arm64/package_rootfs.py" \
    --archive "$archive" --output "$output_dir/arm64-rootfs.tar.gz"
