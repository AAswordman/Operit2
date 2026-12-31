// ignore_for_file: file_names

import 'package:flutter/widgets.dart';
import '../../../common/markdown/MarkdownNodeGrouper.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart'
    show MessagePart;

/// Owned by one chat screen. Never retains stream subscriptions or elements.
class LiveReplySnapshots {
  final _nodes = <(String, String), Map<String, List<MarkdownNodeStable>>>{};
  final _entries = <(String, String), List<MessagePart>>{};

  List<MessagePart>? read(String chat, String id) => _entries[(chat, id)];

  Map<String, List<MarkdownNodeStable>>? nodes(String chat, String id) =>
      _nodes[(chat, id)];

  void save(
    String chat,
    String id,
    List<MessagePart> parts,
    Map<String, List<MarkdownNodeStable>> nodes,
  ) {
    if (parts.isEmpty) return;
    _nodes[(chat, id)] = nodes;
    _nodes.removeWhere((key, _) => key.$1 == chat && key.$2 != id);
    _entries[(chat, id)] = List.unmodifiable(parts);
    _entries.removeWhere((key, _) => key.$1 == chat && key.$2 != id);
  }

  void remove(String chat, String id) {
    _entries.remove((chat, id));
    _nodes.remove((chat, id));
  }

  void retainActive(List<String> chats) {
    final active = chats.toSet();
    _entries.removeWhere((key, _) => !active.contains(key.$1));
    _nodes.removeWhere((key, _) => !active.contains(key.$1));
  }

  void clear() {
    _entries.clear();
    _nodes.clear();
  }
}

/// Makes the window-scoped chat runtime available to descendant renderers.
class ChatRuntimeScope extends InheritedWidget {
  const ChatRuntimeScope({
    super.key,
    required this.chatCore,
    required this.chatId,
    this.snapshots,
    required super.child,
  });

  final GeneratedChatRuntimeHolderMainCoreProxy chatCore;
  final String? chatId;
  final LiveReplySnapshots? snapshots;

  static GeneratedChatRuntimeHolderMainCoreProxy? maybeOf(
    BuildContext context,
  ) {
    return context
        .dependOnInheritedWidgetOfExactType<ChatRuntimeScope>()
        ?.chatCore;
  }

  /// Reads the chat id associated with the current chat surface.
  static String? maybeChatIdOf(BuildContext context) {
    return context
        .dependOnInheritedWidgetOfExactType<ChatRuntimeScope>()
        ?.chatId;
  }

  @override
  bool updateShouldNotify(ChatRuntimeScope oldWidget) {
    return oldWidget.chatCore != chatCore ||
        oldWidget.chatId != chatId ||
        oldWidget.snapshots != snapshots;
  }
}
