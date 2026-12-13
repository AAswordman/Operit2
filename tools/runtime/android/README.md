# Android Runtime Tooling

This directory prepares the Android phone runtime binaries:

- BusyBox 1.38.0
- Termux PRoot v5.1.107.78
- talloc 2.4.3 for PRoot
- Bash 5.3 source archive
- Android NDK r29-beta4 for WSL builds
- Alpine 3.23.8 minirootfs with bash, python3, Node.js 24, npm, uv, pnpm, and ca-certificates

Build instructions are in [BUILDING.md](BUILDING.md).

The packaged rootfs includes `/etc/resolv.conf` with `nameserver 223.5.5.5`
so freshly installed PRoot environments can resolve domains for terminal commands
and MCP processes. This configuration is generated with the rootfs; no migration
is applied to existing environments.

The Android Host starts PRoot with `--link2symlink` for both terminal sessions
and managed processes, including profiles with a custom rootfs. This enables
PRoot's existing hard-link emulation on Android systems whose SELinux policy
denies real hard links, supporting operations such as dpkg database backups.
The option takes effect when a new PRoot process starts; existing sessions must
be restarted. It does not require rebuilding PRoot or reinstalling the rootfs.

PRoot edits live in:

```text
tools/runtime/android/sources/termux-proot-operit
```

Normal builds apply `patches/termux-proot-operit-android.patch` to a fresh
copy of upstream PRoot. Use the explicit sync command in [BUILDING.md](BUILDING.md)
to export local edits before building. Gradle and the APK release check reject
PRoot binaries missing the Host's `--operit-document-fs` option.

Intermediate build files are written under Fedora WSL:

```text
~/.cache/operit-android-runtime/build/assistance2
```

Compiled binaries are copied to:

```text
apps/flutter/app/android/app/src/main/jniLibs/<abi>/liboperit_busybox.so
apps/flutter/app/android/app/src/main/jniLibs/<abi>/liboperit_proot.so
apps/flutter/app/android/app/src/main/jniLibs/<abi>/liboperit_loader.so
apps/flutter/app/android/app/src/main/assets/android-runtime/<abi>/rootfs.tar.gz.bin
apps/flutter/app/android/app/src/main/assets/android-runtime/<abi>/rootfs.tar.gz.bin.sha256
```
