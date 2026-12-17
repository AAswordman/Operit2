# PB_SBC01_H3

Operit full Core hardware runtime for the PB_SBC01_H3 Linux board.

This entry starts the full Core tree on PB_SBC01_H3, attaches board-owned
robot face capabilities through Host API, and serves the authenticated Link
endpoint for phones, desktops, and Web Access clients.

## ARMv7 Linux

The standalone Core embeds its plugin assets. Prepare the model catalog and
runtime packages as described in BUILDING.md before a release build. For
`armv7-unknown-linux-gnueabihf`, the native scheduler runs each JavaScript
realm in QuickJS on the existing worker. Other desktop targets still use V8.
The H3 ARM build uses rustls HTTP without TLS impersonation profiles and
omits the native LLM backend. It still uses the regular Core and device space.

The ARMv7 GNU hard-float executable embeds [the QuickJS third-party notices](QUICKJS_NOTICES.txt).
Run `./operit-pb-sbc01-h3 --quickjs-notices` to print them without starting Core.
Keep the notices with the executable when redistributing it. If you package
the engine separately, include the notice file in that distribution as well.

With the Rust target, an armhf cross compiler and QEMU user emulation installed,
run the shared host contract tests from the repository root on Linux.

```bash
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_LINKER=arm-linux-gnueabihf-gcc
export CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABIHF_RUNNER="qemu-arm-static -L /usr/arm-linux-gnueabihf"
cargo test --manifest-path hosts/common/operit-host-native-scheduler/Cargo.toml \
  --target armv7-unknown-linux-gnueabihf javascript_runtime -- --test-threads=1
```

Use the board sysroot for both C compilation and linking. On Ubuntu 18.04
boards with glibc 2.27, a newer cross compiler may emit references to
`__clock_gettime64` and `__localtime64_r` that the board cannot resolve.
If using such headers, select the board's 32-bit time ABI for the C dependencies
before building QuickJS and bundled SQLite.

```bash
export CFLAGS_armv7_unknown_linux_gnueabihf="-D_TIME_BITS=32"
export LIBSQLITE3_FLAGS="-D_TIME_BITS=32"
```

These settings are specific to old board images. Prefer a matching toolchain
and sysroot on current distributions. Verify a
read-only plugin call on the board after pairing. A replicated package file
alone does not prove that its registration script executed.

## Binaries

```text
operit-pb-sbc01-h3        full Core controller for PB_SBC01_H3
operit-pb-sbc01-h3-face   local console renderer for the robot face state file
```

## Run

```bash
cargo run --manifest-path edge/boards/pb_sbc01_h3/Cargo.toml --bin operit-pb-sbc01-h3
```

The PB_SBC01_H3 controller writes robot face state to:

```text
$HOME/.local/share/operit2/pb_sbc01_h3/state/robot_face_state.json
```

Start the local face renderer on the display TTY with:

```bash
cargo run --manifest-path edge/boards/pb_sbc01_h3/Cargo.toml --bin operit-pb-sbc01-h3-face -- \
  --state-file "$HOME/.local/share/operit2/pb_sbc01_h3/state/robot_face_state.json"
```

## Boundaries

- `edge/boards/pb_sbc01_h3` owns full Core startup and PB_SBC01_H3 process orchestration.
- `hosts/linux` owns Linux platform Host API implementations.
- `edge/boards/pb_sbc01_h3/board` owns PB_SBC01_H3 board-specific Host API surfaces.
- `edge/sdk/node` owns the typed board service dispatch boundary.
- `edge/sdk/proxy` owns typed board service calls from PB_SBC01_H3 code.
