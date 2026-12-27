// ignore_for_file: file_names

import 'dart:convert';

import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/common/ApiErrorText.dart';

/// Formats errors caught by a compaction action without exposing Core stack traces.
String chatCompactionFailure(AppLocalizations l10n, Object error) {
  final event = chatCompactionMessage(l10n, error);
  if (event != null) return event;
  final reason = error is CoreLinkError
      ? '[${error.code}] ${_failureReason(l10n, error.message)}'
      : _failureReason(l10n, error.toString());
  return l10n.chatCompactionFailed(reason);
}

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
  const failed = 'chat.summary.failed:';
  if (key.startsWith(failed)) {
    final reason = _failureReason(l10n, key.substring(failed.length));
    return l10n.chatCompactionFailed(reason);
  }
  const connection = 'chat.summary.connection:';
  if (key.startsWith(connection)) {
    final reason = _failureReason(l10n, key.substring(connection.length));
    return '$reason\n${l10n.chatCompactionConnection}'.trimLeft();
  }
  return switch (key) {
    'chat.summary.position' => l10n.chatCompactionPosition,
    'chat.summary.busy' => l10n.chatCompactionBusy,
    'chat.summary.unavailable' => l10n.chatCompactionUnavailable,
    'chat.summary.noContent' => l10n.chatCompactionFailed(
      l10n.chatCompactionNoContent,
    ),
    'chat.summary.timeout' => l10n.chatCompactionTimeout,
    'chat.summary.cancelled' => l10n.chatCompactionCancelled,
    'chat.summary.retry' => l10n.chatCompactionRetry,
    _ => null,
  };
}

/// Pairs the localized HTTP status with the provider's specific failure.
String _failureReason(AppLocalizations l10n, String reason) {
  final status = apiErrorHttpStatus(reason);
  final explanation = apiErrorExplanation(status, l10n, original: reason);
  if (status == null || explanation == null) {
    return _providerDetail(reason.trim());
  }
  final title = l10n.apiErrorHttpTitle(status, explanation.title);
  final response = reason.substring(reason.indexOf('$status') + 3).trimLeft();
  final body = response.replaceFirst(RegExp(r'^[^:{\n]*:\s*'), '');
  return '$title\n${_providerDetail(body)}'.trimRight();
}

/// Shows the error code and message without dumping the entire response into a toast.
String _providerDetail(String body) {
  final text = body.replaceFirst(RegExp(r'^request failed:\s*'), '');
  if (!text.startsWith('{')) return text;
  try {
    final payload = jsonDecode(text);
    final error = switch (payload) {
      {'error': final value} => value,
      _ => payload,
    };
    if (error is String) return error;
    if (error is Map) {
      final code = error['code'];
      final type = error['type'];
      final message = error['message'];
      return [
        if (code is String || code is num) '[$code]',
        if (type is String && type != code) type,
        if (message is String) message,
      ].join(' ');
    }
  } on FormatException {
    // Provider text can start with a brace without being JSON.
  }
  return text;
}
