// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../viewmodel/ChatViewModel.dart';
import 'ChatTimelineMarker.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Displays an automatic user turn without rendering its source or attachments.
class HiddenUserMessagePlaceholder extends StatelessWidget {
  /// Creates the shared placeholder with optional source inspection.
  const HiddenUserMessagePlaceholder({
    super.key,
    required this.message,
    required this.textColor,
    required this.enableDialogs,
  });

  final ChatUiMessage message;
  final Color textColor;
  final bool enableDialogs;

  /// Builds the same compact marker for both transcript styles.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: enableDialogs ? () => _showSource(context) : null,
      child: ChatTimelineMarker(
        textColor: textColor,
        child: Text(l10n.autoTriggeredUserMessage),
      ),
    );
  }

  /// Opens the complete stored source without interpreting embedded markup.
  Future<void> _showSource(BuildContext context) {
    final l10n = context.l10n;
    return showOperitDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.hiddenUserMessage),
        content: SingleChildScrollView(child: Text(message.displayText)),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: Text(l10n.close),
          ),
        ],
      ),
    );
  }
}
