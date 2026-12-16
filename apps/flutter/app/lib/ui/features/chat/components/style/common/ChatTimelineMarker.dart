// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../viewmodel/ChatViewModel.dart';

/// Frames a non-conversational event without adding a speaker or a bubble.
class ChatTimelineMarker extends StatelessWidget {
  /// Shares the same typography, spacing and rules for automatic turns and switches.
  const ChatTimelineMarker({
    super.key,
    required this.child,
    required this.textColor,
  });

  final Widget child;
  final Color textColor;

  /// Builds the shared compact divider and label row.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final rule = Expanded(
      child: Divider(
        color: theme.colorScheme.primary.withValues(alpha: 0.28),
        thickness: 1,
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: LayoutBuilder(
        builder: (context, constraints) => Row(
          children: [
            rule,
            const SizedBox(width: 8),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: math.max(0.0, constraints.maxWidth - 16) * 0.8,
              ),
              child: DefaultTextStyle.merge(
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: textColor.withValues(alpha: 0.72),
                  fontWeight: OperitFontWeight.medium,
                ),
                child: child,
              ),
            ),
            const SizedBox(width: 8),
            rule,
          ],
        ),
      ),
    );
  }
}

/// Gives each device its own truncation budget and keeps the direction visible.
class SwitchMessageMarker extends StatelessWidget {
  /// Renders only the public labels, never the private prompt snapshots.
  const SwitchMessageMarker({super.key, required this.message});

  final ChatUiMessage message;

  /// Keeps both device labels visible within the available transcript width.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Tooltip(
          message: message.displayText,
          child: ChatTimelineMarker(
            textColor: colors.onSurface,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                for (final part in message.parts)
                  if (part.partId == 'direction')
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      child: Icon(
                        Icons.arrow_forward_rounded,
                        size: 15,
                        color: colors.primary,
                      ),
                    )
                  else
                    Flexible(
                      child: Text(
                        part.content,
                        style: part.partId == 'to'
                            ? TextStyle(color: colors.primary)
                            : null,
                      ),
                    ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
