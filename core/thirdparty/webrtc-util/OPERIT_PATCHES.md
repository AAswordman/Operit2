# Operit compatibility patch

Source: `webrtc-util` 0.12.0 from crates.io, licensed MIT OR Apache-2.0.

The upstream Unix dependency enables all `nix` 0.26 default features. Those
include Linux APIs absent from the OpenHarmony libc, and its socket bindings
use an incompatible control-message length type on OpenHarmony.

Use `nix` 0.30 with only the `net` feature required by interface discovery.
The WebRTC utility source is unchanged.
