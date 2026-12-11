// ignore_for_file: file_names

import '../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';

/// Determines whether trailing silence may finish a chat recording.
enum VoiceInputStopMode { manual, automatic }

/// One validated snapshot, fixed for the lifetime of a recording.
class VoiceInputSettings {
  const VoiceInputSettings({
    this.stopMode = VoiceInputStopMode.manual,
    this.silenceSeconds = defaultSilenceSeconds,
  }) : assert(silenceSeconds >= minimumSilenceSeconds),
       assert(silenceSeconds <= maximumSilenceSeconds);

  static const int minimumSilenceSeconds = 1;
  static const int maximumSilenceSeconds = 10;
  static const int defaultSilenceSeconds = 3;

  final VoiceInputStopMode stopMode;
  final int silenceSeconds;

  /// A null timeout leaves stopping to the user and the capture safety limit.
  int? get silenceMilliseconds =>
      stopMode == VoiceInputStopMode.automatic ? silenceSeconds * 1000 : null;
}

/// Uses the existing synchronized preference owner, never a second file store.
class VoiceInputPreferences {
  const VoiceInputPreferences({
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
  }) : _clients = clients;

  final GeneratedCoreProxyClients _clients;
  static const String _fileName = 'user_preferences.preferences.json';
  static const String _modeKey = 'voice_input_stop_mode';
  static const String _secondsKey = 'voice_input_silence_seconds';

  /// Old installations without either key start in manual mode.
  Future<VoiceInputSettings> load() async => _decode(
    await _clients.preferencesPreferenceStorageManager.getPreferences(
      fileName: _fileName,
      keys: const <String>[_modeKey, _secondsKey],
    ),
  );

  /// Includes the initial snapshot and committed changes from other surfaces.
  Stream<VoiceInputSettings> watch() => _clients
      .preferencesPreferenceStorageManager
      .preferencesFlow(fileName: _fileName)
      .map(_decode)
      .distinct(
        (previous, next) =>
            previous.stopMode == next.stopMode &&
            previous.silenceSeconds == next.silenceSeconds,
      );

  /// Saves both fields atomically, preserving the time when switching to manual.
  Future<void> save(VoiceInputSettings settings) async {
    _validateSeconds(settings.silenceSeconds);
    await _clients.preferencesPreferenceStorageManager.setPreferences(
      fileName: _fileName,
      values: <String, Object?>{
        _modeKey: settings.stopMode.name,
        _secondsKey: settings.silenceSeconds,
      },
    );
  }

  static VoiceInputSettings _decode(Map<String, Object?> values) {
    final mode = switch (values[_modeKey]) {
      null || 'manual' => VoiceInputStopMode.manual,
      'automatic' => VoiceInputStopMode.automatic,
      final value => throw FormatException(
        'Invalid voice input stop mode: $value',
      ),
    };
    final seconds = switch (values[_secondsKey]) {
      null => VoiceInputSettings.defaultSilenceSeconds,
      final int value => value,
      final value => throw FormatException(
        'Invalid voice input silence time: $value',
      ),
    };
    if (seconds < VoiceInputSettings.minimumSilenceSeconds ||
        seconds > VoiceInputSettings.maximumSilenceSeconds) {
      throw FormatException('Voice input silence time is out of range: $seconds');
    }
    return VoiceInputSettings(stopMode: mode, silenceSeconds: seconds);
  }

  static void _validateSeconds(int seconds) {
    if (seconds < VoiceInputSettings.minimumSilenceSeconds ||
        seconds > VoiceInputSettings.maximumSilenceSeconds) {
      throw ArgumentError.value(seconds, 'silenceSeconds', 'must be within 1–10');
    }
  }
}
