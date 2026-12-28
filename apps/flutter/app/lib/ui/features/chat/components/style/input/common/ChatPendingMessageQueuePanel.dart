// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../../../theme/OperitTheme.dart';
import 'PendingQueueMessageItem.dart';

/// Displays queued messages with the same surface and controls as the composer.
class ChatPendingMessageQueuePanel extends StatelessWidget {
  const ChatPendingMessageQueuePanel({
    super.key,
    required this.queuedMessages,
    required this.expanded,
    required this.onExpandedChange,
    required this.onDeleteMessage,
    required this.onEditMessage,
    required this.onSendMessage,
    this.onGuideMessage,
    this.canGuide = false,
  });

  final List<PendingQueueMessageItem> queuedMessages;
  final bool expanded;
  final ValueChanged<bool>? onExpandedChange;
  final ValueChanged<int>? onDeleteMessage;
  final ValueChanged<int>? onEditMessage;
  final ValueChanged<int>? onSendMessage;
  final ValueChanged<int>? onGuideMessage;
  final bool canGuide;

  @override
  Widget build(BuildContext context) {
    if (queuedMessages.isEmpty) return const SizedBox.shrink();

    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final title = context.l10n.chatPendingQueueTitle(queuedMessages.length);
    final header = _PendingQueueHeader(
      title: title,
      expanded: expanded,
      onTap: onExpandedChange == null
          ? null
          : () => onExpandedChange!(!expanded),
    );
    final child = expanded
        ? Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              header,
              Divider(
                height: 1,
                thickness: 0.6,
                color: Theme.of(
                  context,
                ).colorScheme.outlineVariant.withValues(alpha: 0.24),
              ),
              ConstrainedBox(
                constraints: const BoxConstraints(maxHeight: 200),
                child: ListView.separated(
                  padding: const EdgeInsets.fromLTRB(4, 6, 4, 4),
                  shrinkWrap: true,
                  itemCount: queuedMessages.length,
                  separatorBuilder: (_, _) => const SizedBox(height: 4),
                  itemBuilder: (context, index) {
                    final item = queuedMessages[index];
                    return _PendingQueueMessageTile(
                      item: item,
                      onDeleteMessage: onDeleteMessage,
                      onEditMessage: onEditMessage,
                      onSendMessage: onSendMessage,
                      onGuideMessage:
                          canGuide &&
                              item.attachments.isEmpty &&
                              item.replyToMessage == null
                          ? onGuideMessage
                          : null,
                    );
                  },
                ),
              ),
            ],
          )
        : header;

    return ThemeComposerCard(
      key: const ValueKey('chat.pending-queue.inset'),
      inputStyle: snapshot.inputStyle,
      floating: snapshot.chatInputFloating,
      surfaceStyle: snapshot.surfaceStyleFor(ThemeSurfaceRegion.input),
      backgroundColor: snapshot.inputBackgroundColor == null
          ? null
          : Color(snapshot.inputBackgroundColor!),
      roundedCorners: snapshot.inputRoundedCornersEnabled,
      imageStyle: buildThemeInputImageStyle(snapshot),
      surfaceKey: const ValueKey('chat.pending-queue.surface'),
      child: child,
    );
  }
}

class _PendingQueueHeader extends StatelessWidget {
  const _PendingQueueHeader({
    required this.title,
    required this.expanded,
    required this.onTap,
  });

  final String title;
  final bool expanded;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Material(
      color: Colors.transparent,
      child: InkWell(
        key: const ValueKey('chat.pending-queue.header'),
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
          child: Row(
            children: <Widget>[
              Icon(
                Icons.schedule_rounded,
                size: 16,
                color: scheme.onSurfaceVariant,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelMedium?.copyWith(
                    color: scheme.onSurface,
                    fontWeight: OperitFontWeight.bold,
                    height: 1,
                  ),
                ),
              ),
              Icon(
                expanded
                    ? Icons.keyboard_arrow_down_rounded
                    : Icons.keyboard_arrow_up_rounded,
                size: 20,
                color: scheme.onSurfaceVariant,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _PendingQueueMessageTile extends StatelessWidget {
  const _PendingQueueMessageTile({
    required this.item,
    required this.onDeleteMessage,
    required this.onEditMessage,
    required this.onSendMessage,
    this.onGuideMessage,
  });

  final PendingQueueMessageItem item;
  final ValueChanged<int>? onDeleteMessage;
  final ValueChanged<int>? onEditMessage;
  final ValueChanged<int>? onSendMessage;
  final ValueChanged<int>? onGuideMessage;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final textColor = scheme.onSurfaceVariant;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.surface.withValues(alpha: 0.5),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(4, 3, 2, 3),
        child: Row(
          children: <Widget>[
            ThemeComposerIconTarget(
              icon: Icons.edit_note_rounded,
              tooltip: context.l10n.chatQueueWithdrawToEditor,
              color: textColor,
              size: 16,
              targetSize: 32,
              onTap: onEditMessage == null
                  ? null
                  : () => onEditMessage!(item.id),
            ),
            const SizedBox(width: 4),
            Expanded(
              child: Text(
                item.text,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  color: scheme.onSurface.withValues(alpha: 0.88),
                  height: 1.35,
                ),
              ),
            ),
            if (item.attachments.isNotEmpty) ...<Widget>[
              Icon(Icons.attach_file_rounded, size: 15, color: textColor),
              const SizedBox(width: 2),
              Text(
                '${item.attachments.length}',
                style: Theme.of(
                  context,
                ).textTheme.labelSmall?.copyWith(color: textColor),
              ),
              const SizedBox(width: 2),
            ],
            if (onGuideMessage != null)
              ThemeComposerIconTarget(
                icon: Icons.call_split_rounded,
                tooltip: context.l10n.chatGuideCurrentTurn,
                color: textColor,
                size: 16,
                targetSize: 32,
                onTap: () => onGuideMessage!(item.id),
              ),
            ThemeComposerIconTarget(
              icon: Icons.arrow_upward_rounded,
              tooltip: context.l10n.chatWaitForTool,
              color: textColor,
              size: 16,
              targetSize: 32,
              onTap: onSendMessage == null
                  ? null
                  : () => onSendMessage!(item.id),
            ),
            ThemeComposerIconTarget(
              icon: Icons.close_rounded,
              tooltip: context.l10n.delete,
              color: textColor,
              size: 16,
              targetSize: 32,
              onTap: onDeleteMessage == null
                  ? null
                  : () => onDeleteMessage!(item.id),
            ),
          ],
        ),
      ),
    );
  }
}
