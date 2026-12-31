// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../theme/OperitTheme.dart';
import '../viewmodel/ChatViewModel.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Shows the stored reply and tool protocol as selectable, read-only source.
Future<void> showOriginalReplyDialog(
  BuildContext context,
  ChatUiMessage message,
) {
  final l10n = context.l10n;
  final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
  final source = message.assistantReplySource(
    showThinkingProcess: snapshot.showThinkingProcess,
  );
  return showOperitDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: Text(l10n.chatViewOriginalReply),
      content: SingleChildScrollView(child: SelectableText(source)),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.close),
        ),
      ],
    ),
  );
}
