import 'dart:io';

import '../../apps/flutter/app/lib/ui/features/chat/components/ChatToastMessage.dart';

void check(bool condition, String description) {
  if (!condition) throw StateError(description);
}

void main() {
  final histories = {
    'selected': (
      project: 'Current project',
      group: 'Current group',
      title: 'Current chat',
    ),
    'background': (
      project: 'Source project',
      group: 'Source group',
      title: 'Source chat',
    ),
  };
  String notice(String? sourceId) {
    final chatId = sourceId ?? 'selected';
    final history = histories[chatId];
    return chatToastMessage(
      'Provider failed',
      chatId: chatId,
      fallbackProjectName: 'Workspace',
      projectName: history?.project,
      groupName: history?.group,
      chatTitle: history?.title,
    );
  }

  check(
    notice('background') ==
        'Source project/Source group/Source chat\nProvider failed',
    'A background error must name its source, not the selected conversation',
  );
  check(
    notice('missing') == 'Workspace/missing\nProvider failed',
    'Missing history must retain the source ID instead of borrowing another title',
  );
  check(
    notice(null) ==
        'Current project/Current group/Current chat\nProvider failed',
    'Unscoped notices should retain the existing selected-chat fallback',
  );

  final root = File.fromUri(Platform.script).parent.parent.parent;
  String read(String path) => File('${root.path}/$path').readAsStringSync();
  final screen = read(
    'apps/flutter/app/lib/ui/features/chat/screens/AIChatScreen.dart',
  );
  final labels = screen.substring(
    screen.indexOf('  String _withChatContext('),
    screen.indexOf('  /// Publishes a composer snapshot'),
  );
  check(
    labels.contains('_chatHistoryItemsById[chatId]') &&
        labels.contains(
          'chatId == _currentChatId ? _currentChatTitle : null',
        ) &&
        labels.contains('fallbackProjectName: chatId == _currentChatId'),
    'Selected-chat fallbacks must be gated by the actual source conversation',
  );
  final watch = screen.substring(
    screen.indexOf('  void _watchToastEvent()'),
    screen.indexOf('  void _dismissToast()'),
  );
  check(
    watch.contains('event.message') &&
        watch.contains('chatId: event.chatId ?? _currentChatId'),
    'The runtime event source must reach the notice formatter',
  );
  final compact = screen.substring(
    screen.indexOf('  Future<void> _compactCurrentChat('),
    screen.indexOf('  Future<void> _forkCurrentChat()'),
  );
  check(
    RegExp('chatId: chatId').allMatches(compact).length == 3,
    'Local asynchronous compaction must retain its captured conversation',
  );
  final processing = read(
    'core/crates/runtime/application/src/services/core/MessageProcessingDelegate.rs',
  );
  check(
    processing.contains(
          'self.showToastForChat(Some(chatId.clone()), message.clone())',
        ) &&
        processing.contains('chatId: Some(self.chatId.clone())'),
    'Terminal and provider errors must preserve their originating conversation',
  );
  final viewModel = read(
    'apps/flutter/app/lib/ui/features/chat/viewmodel/ChatViewModel.dart',
  );
  check(
    viewModel.contains('Stream<core_proxy.ChatToastEvent?> watchToastEvent()'),
    'The ViewModel must preserve the typed event across the proxy boundary',
  );
  stdout.writeln(
    'PASS: source labels, missing/unscoped identity, and Core-to-UI source wiring',
  );
}
