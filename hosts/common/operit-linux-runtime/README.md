# Shared Linux runtimes

The execution cores belong here so iOS, macOS and OpenHarmony can use the same
implementations. Platform UI, directory grants and event-loop ownership remain
in each platform Host.

```text
operit-linux-runtime/
  include/operit/       asynchronous terminal C interface and owned socket transport
  backends/
    arm64/             Operit's ARM64 Linux runtime and its existing C API
    ish/               iSH adapter and pinned upstream build
  cmake/               dependency and cross-compilation support
  sources.lock.json    exact upstream revisions and archive digests
```

ARM64 hosts build the Operit backend. x86-64 hosts build iSH, whose Linux
guest ABI is **32-bit x86**. Selecting the backend never changes an installed
root filesystem's architecture. Their root filesystems and package databases
must remain separate.

`hosts/ios/linux-runtime` is a compatibility source link for existing build
entry points; the implementation has one canonical location under `backends/arm64`.
Shared build tooling is under `tools/runtime/linux/`. Existing workflow files
continue to use compatibility links.

Downloaded iSH and SQLite sources, build directories, unpacked root filesystems
and local reports are excluded by the adjacent `.gitignore`. The source lock,
build definitions, platform adapters and maintained tests remain versioned.

The terminal adapter executes each engine on private workers. Public I/O uses a
nonblocking full-duplex socket; resize, cancellation and exit status use queued
control and atomic receipts. Engine-internal thread synchronization is retained
with the user's explicit exception; Host and business code keep their async flow.

`tools/runtime/linux/build_rootfs_linux.sh` installs signed Alpine packages on a
Linux build host. ARM64 uses Alpine 3.23 and Node 24; iSH uses the 32-bit x86 Alpine
3.20 environment and Node 20 with JIT disabled. The iSH image converter stores
Linux modes and symlinks in fakefs metadata and writes image hardlink aliases as
guest symlinks, avoiding host hardlink privileges. Mutable guest filesystems are
installed once and remain separate by architecture.
