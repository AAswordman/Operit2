# Shared Linux runtimes

The execution cores belong here so iOS, macOS and OpenHarmony can use the same
implementations. Platform UI, directory grants and event-loop ownership remain
in each platform Host.

```text
operit-linux-runtime/
  include/operit/       shared embedding interface
  backends/
    arm64/             Operit's ARM64 Linux runtime and its existing C API
    ish/               iSH adapter and pinned upstream build
  cmake/               dependency and cross-compilation support
  sources.lock.json    exact upstream revisions and archive digests
```

ARM64 hosts build the Operit backend. x86 and x86-64 hosts build iSH, whose Linux
guest ABI is **32-bit x86**. Selecting the backend never changes an installed
root filesystem's architecture. Their root filesystems and package databases
must remain separate.

`hosts/ios/linux-runtime` is a compatibility source link for existing build
entry points; the implementation has one canonical location under `backends/arm64`.
Shared build tooling is under `tools/runtime/linux/`. Existing workflow files
continue to use compatibility links.
