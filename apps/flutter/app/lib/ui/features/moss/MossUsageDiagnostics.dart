// ignore_for_file: file_names

import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';

import '../../../core/host/FileSaveService.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'MossConversation.dart';
import 'MossRequestEvidence.dart';
import 'MossUsageSnapshot.dart';

enum MossUsageOrigin { local, remote, unknown }

MossUsageOrigin mossUsageOrigin(String localNodeId, String originNodeId) {
  if (localNodeId.trim().isEmpty || originNodeId.trim().isEmpty) {
    return MossUsageOrigin.unknown;
  }
  return localNodeId == originNodeId
      ? MossUsageOrigin.local
      : MossUsageOrigin.remote;
}

String _utc(int millis) =>
    DateTime.fromMillisecondsSinceEpoch(millis, isUtc: true).toIso8601String();

/// Export the frozen observation and matched receipts. Only explicit fields
/// from the projections enter the report, never raw logs or message bodies.
class MossUsageDiagnostics {
  MossUsageDiagnostics(
    this.snapshot, {
    required this.from,
    required this.through,
    this.local,
  }) {
    if (from.isAfter(through) || through.isAfter(snapshot.capturedAt)) {
      throw ArgumentError('Invalid time interval for this snapshot');
    }
  }

  final MossUsageSnapshot snapshot;
  final DateTime from;
  final DateTime through;
  final MossLocalDiagnostics? local;

  bool _inRange(int millis) =>
      millis >= from.millisecondsSinceEpoch &&
      millis <= through.millisecondsSinceEpoch;

  late final List<MossTurnSample>? turns = snapshot.turns
      ?.where((turn) => _inRange(turn.timestamp))
      .toList(growable: false);

  late final List<UsageRequestRecord>? requests = snapshot.requests
      ?.where((row) => _inRange(row.createdAtMs))
      .toList(growable: false);

  /// Separate local observations, never counted as ledger rows or used to
  /// attribute a message. Their own epoch is the only time anchor available.
  late final List<MossRequestEvidence>? withoutReceipt = local?.withoutReceipt
      .where(
        (event) =>
            event.nodeId == snapshot.localNodeId && _inRange(event.startedAtMs),
      )
      .toList(growable: false);

  /// A synchronized message can carry a remote receipt independently of Core.
  /// Index both sources independently. A disagreement cannot establish scope.
  late final Map<String, MossRequestEvidence?> _byReply = _indexReplies();

  Map<String, MossRequestEvidence?> _indexReplies() {
    final result = <String, MossRequestEvidence?>{};
    if (turns == null) return result;
    for (final turn in turns!) {
      final request = turn.lastRequest;
      final id = request?.receipt?.id;
      if (id == null || !_inRange(turn.completedAt)) continue;
      result[id] = result.containsKey(id) ? null : request;
    }
    return result;
  }

  MossRequestEvidence? _messageMatch(UsageRequestRecord row) {
    final record = _byReply[row.id];
    return record != null && record.matches(row) ? record : null;
  }

  MossRequestEvidence? _localMatch(UsageRequestRecord row) {
    if (mossUsageOrigin(snapshot.localNodeId, row.originNodeId) !=
        MossUsageOrigin.local) {
      return null;
    }
    final record = local?.match(row);
    return record?.nodeId == snapshot.localNodeId ? record : null;
  }

  MossRequestEvidence? attribution(UsageRequestRecord row) {
    // A second source cannot disambiguate repeated receipts in the first.
    if ((_byReply.containsKey(row.id) && _byReply[row.id] == null) ||
        (row.originNodeId == snapshot.localNodeId &&
            local?.hasDuplicate(row.id) == true)) {
      return null;
    }
    final sources = [_messageMatch(row), _localMatch(row)].nonNulls.toList();
    if (sources.isEmpty) return null;
    final scopes = sources
        .map(
          (record) => (
            record.background,
            record.index,
            record.details['executionId'],
            record.details['userTimestamp'],
            record.details['turnId'],
            record.details['taskId'],
            record.details['stepId'],
            record.details['windowEstimate'],
          ),
        )
        .toSet();
    return scopes.length == 1 ? sources.first : null;
  }

  late final List<UsageRequestRecord>? matched = requests
      ?.where((row) => attribution(row) != null)
      .toList(growable: false);

  int? get unverifiedRequests =>
      matched == null ? null : requests!.length - matched!.length;

  Map<String, Object?> toJson() {
    final includesCapture = through.isAtSameMomentAs(snapshot.capturedAt);
    final window = includesCapture ? snapshot.window : null;
    final breakdown = window?.summary.breakdown;
    final binding = includesCapture ? snapshot.binding : null;
    final route = includesCapture ? snapshot.route : null;
    return {
      'schema': 'operit2.moss.usage.v1',
      'chatId': mossConversationId,
      'observedOnNode': mossUsageAlias('node', snapshot.localNodeId),
      'fromUtcInclusive': from.toUtc().toIso8601String(),
      'throughUtcInclusive': through.toUtc().toIso8601String(),
      'capturedAtUtc': snapshot.capturedAt.toUtc().toIso8601String(),
      'routeAtCapture': route == null
          ? null
          : {
              'activeNode': mossUsageAlias('node', route.activeNodeId),
              'ownerNode': mossUsageAlias('node', route.ownerNodeId),
              'ownerReachable': route.ownerReachable,
              'generation': route.generation,
            },
      'bindingAtCapture': binding == null
          ? null
          : {
              'model': mossUsageAlias('model', binding.modelId),
              'provider': mossUsageAlias('provider', binding.providerId),
            },
      'windowAtCapture': window == null
          ? null
          : {
              'source': 'chatInputMenuSummary',
              'estimatedInputTokens': window.estimate,
              'maxContextTokens': window.limit,
              'estimatedRemainingTokens': window.remaining,
              'breakdown': breakdown == null
                  ? null
                  : {
                      'systemPromptTokens': breakdown.systemPromptTokens,
                      'toolTokens': breakdown.toolTokens,
                      'fileTokens': breakdown.fileTokens,
                      'toolResultTokens': breakdown.toolResultTokens,
                      'conversationTokens': breakdown.conversationTokens,
                    },
            },
      'replyWindow': {
        'source': 'chatMessagesFlow',
        'readable': turns != null,
        'timeField': 'messageCreatedAtUtc',
        'hasOlderHistory': snapshot.hasOlder,
        'hasNewerHistory': snapshot.hasNewer,
        'zeroCounterPresenceKnown': false,
        'uncachedDefinition': 'inputMinusCacheHits',
        'returned': turns?.length,
        'firstUtc': turns == null || turns!.isEmpty
            ? null
            : _utc(turns!.first.timestamp),
        'lastUtc': turns == null || turns!.isEmpty
            ? null
            : _utc(turns!.last.timestamp),
        'rows': turns?.map(_turn).toList(growable: false),
      },
      'requestLedger': {
        'source': 'getRequestRecordsByChat',
        'readable': requests != null,
        'scope': 'observedChatAndToolRequests',
        'timeField': 'recordedAtUtc',
        'allNodesComplete': null,
        'returned': requests?.length,
        'firstUtc': requests == null || requests!.isEmpty
            ? null
            : _utc(requests!.first.createdAtMs),
        'lastUtc': requests == null || requests!.isEmpty
            ? null
            : _utc(requests!.last.createdAtMs),
        'rows': requests?.map(_request).toList(growable: false),
      },
      'diagnosticCoverage': {
        'messageSource': MossRequestEvidence.extensionKey,
        'localSource': MossLocalDiagnostics.command,
        'localReadable': local != null,
        'archived': local?.archived,
        'evictionMarkerSeen': local?.evictionSeen,
        // Reading a rotated file does not prove complete coverage.
        'complete': null,
        'withoutReceiptByStartTime': withoutReceipt
            ?.map((event) => event.toJson())
            .toList(growable: false),
        'matchedReceipts': matched?.length,
        'totalRequests': requests?.length,
        'unverifiedRequests': unverifiedRequests,
        'messageMatches': turns == null
            ? null
            : requests?.where((row) => _messageMatch(row) != null).length,
        'localMatches': local == null
            ? null
            : requests?.where((row) => _localMatch(row) != null).length,
        'firstMatchedRecordUtc': matched == null || matched!.isEmpty
            ? null
            : _utc(matched!.first.createdAtMs),
        'lastMatchedRecordUtc': matched == null || matched!.isEmpty
            ? null
            : _utc(matched!.last.createdAtMs),
      },
    };
  }

  Map<String, Object?> _turn(MossTurnSample turn) => {
    'messageCreatedAtUtc': _utc(turn.timestamp),
    'selectedVariantIndex': turn.variant,
    'completedAtUtc': turn.completedAt > 0 && _inRange(turn.completedAt)
        ? _utc(turn.completedAt)
        : null,
    'completedAfterRange': turn.completedAt > through.millisecondsSinceEpoch,
    'model': mossUsageAlias('model', turn.model),
    'waitDurationMs': turn.waitMs > 0 && _inRange(turn.completedAt)
        ? turn.waitMs
        : null,
    'outputDurationMs': turn.outputMs > 0 && _inRange(turn.completedAt)
        ? turn.outputMs
        : null,
    'turnTotal': turn.counts.hasData && _inRange(turn.completedAt)
        ? turn.counts.toJson()
        : null,
    'lastRequest': _inRange(turn.completedAt)
        ? turn.lastRequest?.toJson()
        : null,
  };

  Map<String, Object?> _request(UsageRequestRecord row) {
    final usage = row.reportedUsage;
    return {
      'request': mossUsageAlias('request', row.id),
      'recordedAtUtc': _utc(row.createdAtMs),
      'originNode': mossUsageAlias('node', row.originNodeId),
      'origin': mossUsageOrigin(snapshot.localNodeId, row.originNodeId).name,
      'provider': mossUsageAlias('provider', row.providerId),
      'model': mossUsageAlias('model', row.modelName),
      'source': row.source.value,
      'status': row.status.value,
      'matchedMessage': _messageMatch(row) != null,
      'attribution': switch (attribution(row)?.background) {
        true => 'background',
        false => 'foreground',
        null => null,
      },
      'matchedDiagnostic': _localMatch(row)?.toJson(),
      'waitDurationMs': row.waitDurationMs,
      'outputDurationMs': row.outputDurationMs,
      'totalDurationMs': row.totalDurationMs,
      'reportedUsage': usage == null
          ? null
          : {
              'totalInputTokens': usage.totalInputTokens,
              'cachedInputTokens': usage.cachedInputTokens,
              'uncachedInputTokens': usage.uncachedInputTokens,
              'outputTokens': usage.outputTokens,
              'cacheWriteTokens': usage.cacheWriteTokens,
              'cacheWriteSeparateBilling': usage.cacheWriteSeparateBilling,
              'reasoningTokens': usage.reasoningTokens,
              'reasoningIncludedInOutput': usage.reasoningIncludedInOutput,
              'attemptCount': usage.attemptCount,
              'unreportedAttemptCount': usage.unreportedAttemptCount,
            },
    };
  }

  Future<String?> save() {
    final date = snapshot.capturedAt.toUtc().toIso8601String().replaceAll(
      ':',
      '',
    );
    final data = const JsonEncoder.withIndent('  ').convert(toJson());
    return FileSaveService.saveBytes(
      bytes: Uint8List.fromList(utf8.encode(data)),
      name: 'moss-usage-$date.json',
      mimeType: 'application/json',
      acceptedTypeGroups: const [
        XTypeGroup(label: 'JSON', extensions: ['json']),
      ],
    );
  }
}
