// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, showOperitDialog;

import '../../../common/ApiErrorText.dart';
import '../../../common/components/OperitDialog.dart';
import 'ChatCompactionMessage.dart';
import 'part/ChatActivityRowStyle.dart';
import 'style/cursor/CursorMessageLayout.dart';

/// Pairs a short failure reason with the current retry or the continue action.
class ChatReplyStatus extends StatefulWidget {
  /// An attempt is present only while Core is retrying the request.
  const ChatReplyStatus({
    super.key,
    required this.message,
    required this.attempt,
    required this.onContinue,
  });

  final String message;
  final int? attempt;
  final Future<void> Function()? onContinue;

  /// Tracks the submission while the conversation owns the reply state.
  @override
  State<ChatReplyStatus> createState() => _ChatReplyStatusState();
}

class _ChatReplyStatusState extends State<ChatReplyStatus> {
  bool _sending = false;
  String? _sendError;

  /// Prevents duplicate submissions and reports any failure in the same row.
  Future<void> _continueReply() async {
    if (_sending) return;
    setState(() => _sending = true);
    try {
      await widget.onContinue!();
    } catch (error) {
      _sendError = error.toString();
    } finally {
      if (mounted) setState(() => _sending = false);
    }
  }

  /// Keeps selectable diagnostics outside the transcript's scroll layout.
  Future<void> _showDetails(String title, String message) {
    final l10n = context.l10n;
    return showOperitDialog<void>(
      context: context,
      builder: (_) => OperitDialogScaffold(
        title: title,
        showCloseButton: true,
        child: SelectableText(
          chatCompactionMessage(l10n, message) ?? apiErrorText(message, l10n),
        ),
      ),
    );
  }

  /// Reserves space for the attempt or action when the reason is long.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colors = Theme.of(context).colorScheme;
    final attempt = widget.attempt;
    final message = _sendError ?? widget.message;
    final explanation = apiErrorExplanation(
      apiErrorHttpStatus(message),
      l10n,
      original: message,
    );
    final reason =
        explanation?.title ?? chatCompactionMessage(l10n, message) ?? message;
    final status = attempt == null
        ? l10n.chatReplyInterrupted
        : l10n.chatReplyRetrying(attempt);
    final style = ChatActivityRowStyle.textStyle(context);
    final actionStyle = style.copyWith(
      color: colors.primary,
      fontWeight: OperitFontWeight.medium,
    );
    return CursorMessageLayout(
      verticalPadding: 0,
      child: Semantics(
        liveRegion: true,
        child: Row(
          children: [
            Flexible(
              child: InkWell(
                onTap: () => _showDetails(status, message),
                borderRadius: BorderRadius.circular(6),
                child: Padding(
                  padding: ChatActivityRowStyle.headerPadding,
                  child: Text(
                    reason,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: style.copyWith(color: colors.onSurfaceVariant),
                  ),
                ),
              ),
            ),
            if (attempt != null)
              Padding(
                padding: const EdgeInsetsDirectional.only(start: 12),
                child: Text(status, style: actionStyle),
              )
            else if (widget.onContinue != null)
              TextButton(
                onPressed: _sending ? null : _continueReply,
                style: TextButton.styleFrom(
                  textStyle: actionStyle,
                  minimumSize: const Size(48, 32),
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                ),
                child: Text(l10n.chatContinueReply),
              ),
          ],
        ),
      ),
    );
  }
}
