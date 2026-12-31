# Android Runtime Tooling

This directory prepares the Android phone runtime binaries:

- BusyBox 1.38.0
- Termux PRoot v5.1.107.78
- talloc 2.4.3 for PRoot
- Bash 5.3 source archive
- Android NDK r29-beta4 for WSL builds
- Alpine 3.23.8 minirootfs with bash, python3, Node.js 24, npm, uv, pnpm, and ca-certificates

Build instructions are in [BUILDING.md](BUILDING.md).

## Native Android Bash

In **Settings → Workspace and browser → Terminal profiles**, add an **Enhanced
native Android Bash** profile. With **Full** tool permissions, each new manual
or AI session uses authorized Root first, then authorized Shizuku, then the app
UID. Other permission modes run native Bash as the app. Reopen an existing
terminal to change its identity. `id` reports the active UID.

Root and app sessions use `files/android-bash/home`. Shizuku runs as Android
shell (UID 2000), with a separate `~/.bashrc` and home under
`/data/local/tmp/operit-bash-<app uid>/home`. Bash and BusyBox are linked from
Operit's APK. Interactive sessions load `.bashrc`; individual
commands use `bash -c`. Keep `PROMPT_COMMAND` intact so Operit can track exit
codes and directory changes. The system `sh` profile retains its separate
Root/Shizuku policy. Selecting a default affects new workspace and AI sessions.

The optional **MT terminal extension** switch requires the signed ARM64
`bin.mt.termex` package on the device hosting the terminal (tested layout:
v3.8). Install it through [MT Manager](https://mt2.cn/guide/file/terminal.html)
and reopen the profile to refresh detection. The Android package manager owns
the executables. Operit links the installed commands and stages libraries and
configuration in its private code cache (under the shell-owned directory for
Shizuku), checking Coreutils on first use. Enabled tools and interactive
startup files run with the selected session's privileges.
The extension's shell and privilege wrappers are excluded. After removal,
disable the switch or reinstall the extension before starting another session.

To check the active environment, run `echo "$BASH_VERSION"`, `id`,
`command -v ls` and `ls --version`. With the extension enabled, `ls` should
resolve under `mtermex` and report GNU Coreutils.

## PRoot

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
