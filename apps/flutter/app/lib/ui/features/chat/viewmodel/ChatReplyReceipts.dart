// ignore_for_file: file_names

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';

/// Tracks completed AI revisions and read receipts as independently merged keys.
class ChatReplyReceipts {
  /// Uses the same space as the chat surface or drawer.
  ChatReplyReceipts(GeneratedCoreProxyClients clients)
    : _store = clients.preferencesPreferenceStorageManager;

  static const fileName = 'chat_replies.preferences.json';
  final GeneratedPreferencesPreferenceStorageManagerCoreProxy _store;

  /// Projects only replies that no device has acknowledged yet.
  static Map<String, String> unread(Map<String, Object?> values) {
    final replies = <String, String>{};
    for (final entry in values.entries) {
      if (!entry.key.startsWith('reply:')) continue;
      final id = entry.key.substring('reply:'.length);
      if (values['read:$id'] != entry.value) {
        replies[id] = entry.value as String;
      }
    }
    return replies;
  }

  /// Observes both local writes and changes synchronized from peers.
  Stream<Map<String, String>> watch() =>
      _store.preferencesFlow(fileName: fileName).map(unread);

  /// Acknowledges the exact revision seen, never a newer reply in flight.
  Future<void> acknowledge(String chatId, String revision) =>
      _store.setPreference(fileName: fileName, key: 'read:$chatId', value: revision);
}
