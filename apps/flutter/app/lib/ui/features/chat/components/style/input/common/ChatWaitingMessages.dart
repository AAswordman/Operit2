// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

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
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final hint = context.l10n.chatWaitingWithdrawHint;
    final color = dark ? Colors.grey.shade300 : Colors.grey.shade700;
    return ConstrainedBox(
      constraints: BoxConstraints(
        maxHeight: MediaQuery.sizeOf(context).height * .18,
      ),
      child: ListView.builder(
        primary: false,
        shrinkWrap: true,
        reverse: true,
        padding: const EdgeInsetsDirectional.only(start: 48, end: 14),
        itemCount: messages.length,
        itemBuilder: (context, index) {
          final item = messages[messages.length - 1 - index];
          final text = [
            if (item.text.isNotEmpty) item.text,
            for (final file in item.attachments) file.fileName,
          ].join(' · ');
          return Align(
            alignment: AlignmentDirectional.centerEnd,
            child: Padding(
              padding: const EdgeInsets.only(bottom: 5),
              child: Material(
                color: dark ? Colors.grey.shade800 : Colors.grey.shade200,
                borderRadius: BorderRadius.circular(14),
                clipBehavior: Clip.antiAlias,
                child: InkWell(
                  key: ValueKey('chat.waiting.${item.id}'),
                  onLongPress: onWithdraw == null
                      ? null
                      : () => onWithdraw!(item.id),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 12,
                      vertical: 7,
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.end,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          text,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            color: color,
                          ),
                        ),
                        Text(
                          hint,
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: color,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}
