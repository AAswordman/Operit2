// ignore_for_file: file_names
import '../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';

/// Stores the pause allowance: zero means manual stop, otherwise 1–10 seconds.
class VoiceInputPreferences {
  /// Uses the existing Core preference owner for persistence and observation.
  const VoiceInputPreferences({
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
  }) : _clients = clients;
  final GeneratedCoreProxyClients _clients;
  static const _file = 'user_preferences.preferences.json';
  static const _key = 'voice_input_silence_seconds';

  /// Reads the setting once before starting a capture.
  Future<int> load() async => _decode(
    await _clients.preferencesPreferenceStorageManager.getPreferences(
      fileName: _file,
      keys: const [_key],
    ),
  );

  /// Observes the initial value and committed changes from other windows.
  Stream<int> watch() => _clients.preferencesPreferenceStorageManager
      .preferencesFlow(fileName: _file)
      .map(_decode)
      .distinct();

  /// Commits one validated pause allowance without a separate stop-mode flag.
  Future<void> save(int seconds) async {
    _decode({_key: seconds});
    await _clients.preferencesPreferenceStorageManager.setPreferences(
      fileName: _file,
      values: {_key: seconds},
    );
  }

  /// Defaults new installations to manual stopping and rejects malformed values.
  static int _decode(Map<String, Object?> values) => switch (values[_key]) {
    null => 0,
    final int seconds when seconds >= 0 && seconds <= 10 => seconds,
    final value => throw FormatException(
      'Invalid voice input pause allowance: $value',
    ),
  };
}
