import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import test from 'node:test';

const source = readFileSync(new URL('../../apps/flutter/app/ios/Runner/AppleRuntimeChannel.swift', import.meta.url), 'utf8');

test('iOS runtime channel retains startup, storage and FFI dispatch', () => {
  for (const method of ['dataRescue', 'connectCoreFfi', 'localRuntimeStorageDefaults', 'restartApplication']) {
    assert.match(source, new RegExp(`case "${method}":`), `${method} is missing`);
  }
  assert.match(source, /command\?\["operation"\] as\? String == "launchMode"/);
  assert.match(source, /operit_flutter_bridge_data_rescue\(root, request\)/);
  assert.match(source, /operit_flutter_bridge_ffi_connect\(handle\)/);
});

test('Apple TTS channels answer the playback state command used by both hosts', () => {
  const bridge = readFileSync(new URL('../../apps/flutter/native/operit-flutter-bridge/src/FlutterOwnerCapabilities.rs', import.meta.url), 'utf8');
  const apple = readFileSync(new URL('../../hosts/apple/src/tools/tts/mod.rs', import.meta.url), 'utf8');
  const macos = readFileSync(new URL('../../apps/flutter/app/macos/Runner/AppleRuntimeChannel.swift', import.meta.url), 'utf8');
  for (const host of [bridge, apple]) {
    assert.match(host, /async fn speechState\([^{}]*\{[^}]*"state"/);
  }
  for (const channel of [source, macos]) {
    assert.match(channel, /case "state":\s*result\(ttsStatus\(/);
  }
});
