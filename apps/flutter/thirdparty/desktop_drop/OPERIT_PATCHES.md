# Operit patches

Vendored from desktop_drop 0.7.1 in the local pub cache. Upstream MIT license is preserved in LICENSE.

- Skip drop target callbacks while the target's render box is detached. Background routes can keep a target alive with its render object detached, and calling `globalToLocal` on it threw before any other target received the drop, so drops such as chat attachment drags did nothing.
- Isolate each raw drop listener failure so one stale target cannot suppress the remaining targets' drop events.
