// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;

import 'package:operit2/ui/theme/OperitTheme.dart';
import '../../ThemedChatMessage.dart';

import 'PendingQueueMessageItem.dart';

/// Uncommitted messages stay outside the selectable transcript.
class ChatWaitingMessages extends StatelessWidget {
  const ChatWaitingMessages({
    super.key,
    required this.messages,
    this.onWithdraw,
  });

  final List<PendingQueueMessageItem> messages;
  final ValueChanged<int>? onWithdraw;

  @override
  Widget build(BuildContext context) {
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    return ConstrainedBox(
      constraints: BoxConstraints(
        maxHeight: MediaQuery.sizeOf(context).height * .28,
      ),
      child: ListView.builder(
        primary: false,
        shrinkWrap: true,
        reverse: true,
        padding: EdgeInsets.symmetric(
          horizontal: snapshot.chatContentHorizontalPadding,
        ),
        itemCount: messages.length,
        itemBuilder: (context, index) {
          final item = messages[messages.length - 1 - index];
          return ChatWaitingMessageItem(item: item, onWithdraw: onWithdraw);
        },
      ),
    );
  }
}

/// One faded user message waiting for the active tool turn to finish.
class ChatWaitingMessageItem extends StatelessWidget {
  const ChatWaitingMessageItem({
    super.key,
    required this.item,
    this.onWithdraw,
  });

  final PendingQueueMessageItem item;
  final ValueChanged<int>? onWithdraw;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final text = [
      if (item.text.isNotEmpty) item.text,
      for (final file in item.attachments) file.fileName,
    ].join(' · ');
    return GestureDetector(
      key: ValueKey('chat.waiting.${item.id}'),
      behavior: HitTestBehavior.opaque,
      onLongPress: onWithdraw == null ? null : () => onWithdraw!(item.id),
      child: IgnorePointer(
        child: Opacity(
          opacity: .65,
          child: buildThemedChatMessage(
            snapshot: snapshot,
            colorScheme: theme.colorScheme,
            enableDialogs: false,
            message: core.ChatMessage(
              sender: 'user',
              parts: [
                core.MessagePart(
                  partId: 'waiting-${item.id}',
                  sequence: 0,
                  kind: core.MessagePartKind.markdown,
                  content: text,
                  toolCallId: null,
                  toolName: null,
                  attributes: const {},
                ),
              ],
              timestamp: item.id,
              roleName: '',
              pluginExtensions: const {},
              selectedVariantIndex: 0,
              variantCount: 1,
              provider: '',
              modelName: '',
              inputTokens: 0,
              outputTokens: 0,
              cachedInputTokens: 0,
              sentAt: 0,
              waitDurationMs: 0,
              outputDurationMs: 0,
              completedAt: 0,
              displayMode: core.ChatMessageDisplayMode.normal,
              isFavorite: false,
              contentStream: null,
            ),
          ),
        ),
      ),
    );
  }
}
