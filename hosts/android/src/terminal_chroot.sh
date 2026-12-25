set -eu
rootfs=$1
request=$2
classpath=$3
native_library_dir=$4
shift 4

# Requires Root and private propagation before mounting anything.
[ "$(/system/bin/id -u)" = 0 ] || exit 126
# Resolve private app paths as Root and use the same directory for mounts and chroot.
rootfs=$(/system/bin/realpath "$rootfs") || exit 125
[ -d "$rootfs" ] && [ "$rootfs" != / ] || {
    printf 'chroot requires a dedicated rootfs directory: %s\n' "$rootfs" >&2
    exit 125
}
[ -f "$rootfs/bin/bash" ] || {
    printf 'chroot rootfs must contain /bin/bash: %s\n' "$rootfs" >&2
    exit 125
}
/system/bin/mount -o rprivate none /

# Reject guest symlinks component by component, before creating a mount point.
guest_directory() {
    destination=$rootfs
    remaining=${1#/}
    while [ -n "$remaining" ]; do
        component=${remaining%%/*}
        case "$component" in
            ''|.|..) return 125 ;;
        esac
        destination=$destination/$component
        if [ -L "$destination" ]; then
            printf 'chroot mount target is a symlink: %s\n' "$1" >&2
            return 125
        fi
        if [ ! -d "$destination" ]; then
            /system/bin/mkdir -- "$destination" || return
        fi
        case "$remaining" in
            */*) remaining=${remaining#*/} ;;
            *) remaining= ;;
        esac
    done
}

while [ "$#" -gt 0 ]; do
    [ -d "$1" ] || { printf 'chroot mount source is not a directory: %s\n' "$1" >&2; exit 125; }
    guest_directory "$2"
    /system/bin/mount -o "$3" "$1" "$destination"
    shift 3
done

# Android root managers keep their executable and daemon endpoints in this private tree.
if [ -d /data/adb ]; then
    guest_directory /data/adb
    /system/bin/mount -o rbind /data/adb "$destination"
fi

# Loads only trusted host code as root; native code drops identity before guest exec.
export CLASSPATH=$classpath LD_LIBRARY_PATH=$native_library_dir
exec /system/bin/app_process / app.operit.AndroidChrootProcess \
    "$native_library_dir/liboperit_flutter_bridge.so" "$rootfs" "$request"
