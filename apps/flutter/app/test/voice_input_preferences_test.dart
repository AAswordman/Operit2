import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/VoiceInputPreferences.dart';

import 'support/voice_input_preferences.dart';

void main() {
  test('missing preferences default to manual with a saved auto time of 3 seconds', () async {
    final bridge = VoiceInputPreferenceBridge();
    final settings = await bridge.preferences.load();
    expect(settings.stopMode, VoiceInputStopMode.manual);
    expect(settings.silenceSeconds, 3);
    expect(settings.silenceMilliseconds, isNull);
    expect(bridge.writes, isEmpty);
  });

  test('auto boundaries survive reload and manual mode retains the chosen time', () async {
    final bridge = VoiceInputPreferenceBridge()..values['unrelated'] = true;
    for (final seconds in <int>[1, 3, 10]) {
      await bridge.preferences.save(VoiceInputSettings(stopMode: VoiceInputStopMode.automatic, silenceSeconds: seconds));
      expect((await bridge.preferences.load()).silenceMilliseconds, seconds * 1000);
      expect(bridge.writes.last, <String, Object?>{
        'voice_input_stop_mode': 'automatic',
        'voice_input_silence_seconds': seconds,
      });
    }
    await bridge.preferences.save(const VoiceInputSettings(silenceSeconds: 10));
    final manual = await bridge.preferences.load();
    expect(manual.silenceSeconds, 10);
    expect(manual.silenceMilliseconds, isNull);
    expect(bridge.values['unrelated'], isTrue);
  });

  test('malformed mode and seconds are rejected without silently resetting', () async {
    final bridge = VoiceInputPreferenceBridge();
    for (final invalid in <Map<String, Object?>>[
      {'voice_input_stop_mode': 'unknown'},
      {'voice_input_stop_mode': true},
      {'voice_input_silence_seconds': '3'},
      {'voice_input_silence_seconds': 3.5},
      {'voice_input_silence_seconds': 0},
      {'voice_input_silence_seconds': 11},
    ]) {
      bridge.publish(invalid);
      await expectLater(bridge.preferences.load(), throwsFormatException);
      expect(bridge.values, invalid);
    }
    expect(bridge.writes, isEmpty);
  });

  test('watch sees committed peer edits and ignores unrelated changes', () async {
    final bridge = VoiceInputPreferenceBridge();
    final observed = <VoiceInputSettings>[];
    final subscription = bridge.preferences.watch().listen(observed.add);
    await Future<void>.delayed(Duration.zero);
    bridge.publish({'unrelated': true});
    await Future<void>.delayed(Duration.zero);
    expect(observed.length, 1);
    bridge.publish({'voice_input_stop_mode': 'automatic', 'voice_input_silence_seconds': 7});
    await Future<void>.delayed(Duration.zero);
    expect(observed.last.silenceMilliseconds, 7000);
    await subscription.cancel();
    expect(bridge.activeWatches, 0);
    expect(bridge.writes, isEmpty);
  });

  test('read and write failures keep their causes and never commit', () async {
    final bridge = VoiceInputPreferenceBridge();
    final error = StateError('preference storage failed');
    bridge.readError = error;
    await expectLater(bridge.preferences.load(), throwsA(same(error)));
    bridge.writeError = error;
    await expectLater(bridge.preferences.save(const VoiceInputSettings()), throwsA(same(error)));
    expect(bridge.values, isEmpty);
    expect(bridge.writes, isEmpty);
  });
}