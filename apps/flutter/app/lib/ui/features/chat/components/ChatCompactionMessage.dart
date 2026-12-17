// ignore_for_file: file_names

import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/l10n/AppLocalization.dart';

/// Localizes Core summary events without interpreting unrelated provider text.
String? chatCompactionMessage(AppLocalizations l10n, Object error) {
  final key = error is CoreLinkError ? error.message : error.toString();
  const limitPrefix = 'chat.context.limit:';
  if (key.startsWith(limitPrefix)) {
    final limit = key.substring(limitPrefix.length);
    final reason = limit.isEmpty
        ? l10n.chatContextLimitUnknown
        : l10n.chatContextLimitKnown(limit);
    return '$reason\n${l10n.chatContextLimitHelp}';
  }
  const empty = 'chat.summary.empty:';
  if (key.startsWith(empty)) {
    return l10n.chatCompactionEmpty(key.substring(empty.length));
  }
  return switch (key) {
    'chat.summary.position' => l10n.chatCompactionPosition,
    'chat.summary.busy' => l10n.chatCompactionBusy,
    'chat.summary.unavailable' => l10n.chatCompactionUnavailable,
    'chat.summary.connection' => l10n.chatCompactionConnection,
    'chat.summary.timeout' => l10n.chatCompactionTimeout,
    'chat.summary.cancelled' => l10n.chatCompactionCancelled,
    'chat.summary.retry' => l10n.chatCompactionRetry,
    'chat.summary.failed' => l10n.chatCompactionFailed,
    _ => null,
  };
}
