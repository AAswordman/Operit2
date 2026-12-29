// ignore_for_file: file_names

import 'dart:convert';

import 'package:crypto/crypto.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'MossUsageCounts.dart';

/// Stable aliases let users compare copies on other nodes without publishing
/// device names, raw node IDs, model configuration IDs or prompt fingerprints.
String? mossUsageAlias(String kind, String value) {
  if (value.trim().isEmpty) return null;
  final bytes = utf8.encode('operit2.moss.$kind\u0000$value');
  return sha256.convert(bytes).toString().substring(0, 16);
}

int? _token(Object? value) => value is int && value >= 0 ? value : null;

MossUsageCounts _displayCounts(Map values, {required bool provider}) {
  final input = _token(values[provider ? 'totalInputTokens' : 'input']);
  final cached = _token(values[provider ? 'cachedInputTokens' : 'cachedInput']);
  final uncached = _token(
    values[provider ? 'uncachedInputTokens' : 'uncachedInput'],
  );
  final invalidSplit =
      input != null &&
      ((cached != null && cached > input) ||
          (uncached != null && uncached > input));
  return MossUsageCounts(
    input: input,
    cached: invalidSplit ? null : cached,
    uncached: invalidSplit ? null : uncached,
    output: _token(values[provider ? 'outputTokens' : 'output']),
  );
}

/// A delivered task has its own execution counters. The enclosing message
/// belongs to the receiving chat and its flattened counters do not describe
/// this execution. Read just the display fields on the transcript hot path.
class MossBackgroundUsage {
  const MossBackgroundUsage._({
    required this.worker,
    this.attempt,
    this.allAttempts,
    this.requests,
    this.total,
    this.index,
    this.reported,
    this.conflict = false,
  });

  final String? worker;
  final int? attempt;
  final MossUsageCounts? allAttempts;
  final int? requests;
  final MossUsageCounts? total;
  final int? index;
  final MossUsageCounts? reported;
  final bool conflict;

  bool get hasData => total?.hasData == true || reported?.hasData == true;

  static bool isResult(ChatMessage message) {
    final extensions = message.pluginExtensions;
    return message.sender == 'ai' &&
        message.contentStream == null &&
        extensions.containsKey('host.moss.schedule') &&
        !extensions.containsKey('host.moss.intervention') &&
        !extensions.containsKey('host.chat.scheduled');
  }

  static MossBackgroundUsage? fromMessage(ChatMessage message) {
    if (!isResult(message)) return null;
    final extensions = message.pluginExtensions;
    final schedule = extensions['host.moss.schedule'];
    if (schedule is! Map) return const MossBackgroundUsage._(worker: null);
    final worker = switch (schedule['worker']) {
      final String id when id.trim().isNotEmpty && id == id.trim() => id,
      _ => null,
    };
    final data = extensions[MossRequestEvidence.extensionKey];
    if (data is! Map) return MossBackgroundUsage._(worker: worker);

    // A foreground handoff can carry the earlier foreground diagnostics.
    // Never present them as a second background execution. Older deliveries
    // can omit identifiers, but any identifiers present must agree.
    final ledger = data['ledger'];
    final origin = ledger is Map ? ledger['originNodeId'] : null;
    bool disagrees(Object? a, Object? b) => a != null && b != null && a != b;
    if (disagrees(data['unattended'], true) ||
        disagrees(schedule['taskId'], data['taskId']) ||
        disagrees(schedule['dueAt'], data['dueAt']) ||
        disagrees(worker, data['nodeId']) ||
        disagrees(worker, origin) ||
        disagrees(data['nodeId'], origin)) {
      return MossBackgroundUsage._(worker: worker, conflict: true);
    }

    final turn = data['turn'];
    final index = data['requestIndex'];
    final usage = data['reportedUsage'];
    final attempt = _token(schedule['attempt']);
    final totals = data['backgroundTotals'];
    MossUsageCounts? combined;
    int? requests;
    if (totals is Map && attempt != null && attempt > 1 &&
        totals['last'] == attempt && data['unattended'] == true &&
        data['taskId'] is String && data['dueAt'] is int &&
        schedule['taskId'] == data['taskId'] && schedule['dueAt'] == data['dueAt'] &&
        totals['tokens'] is Map && totals['requests'] is int &&
        index is int && index > 0 && (totals['requests'] as int) >= index + attempt - 1) {
      final counts = _displayCounts(totals['tokens'] as Map, provider: false);
      if (counts.input != null && counts.output != null && counts.cached != null &&
          counts.uncached != null && counts.cached! + counts.uncached! == counts.input) {
        combined = counts;
        requests = totals['requests'] as int;
      }
    }
    return MossBackgroundUsage._(
      worker: worker,
      attempt: attempt,
      allAttempts: combined,
      requests: requests,
      total: turn is Map ? _displayCounts(turn, provider: false) : null,
      index: index is int && index > 0 ? index : null,
      reported: usage is Map ? _displayCounts(usage, provider: true) : null,
    );
  }
}

/// The same diagnostics object is attached to the selected message and emitted
/// for each local request. A provider report does not depend on a ledger write.
class MossRequestEvidence {
  MossRequestEvidence._({
    required this.receipt,
    required this.source,
    required this.status,
    required this.background,
    required this.index,
    required this.startedAtMs,
    required this.nodeId,
    required this.modelId,
    required this.providerId,
    required this.reported,
    required this.details,
  });

  static const extensionKey = 'host.moss.usage';
  final ({String id, String origin, int recordedAt})? receipt;
  final String source;
  final String status;
  final bool background;
  final int index;
  final int startedAtMs;
  final String? nodeId;
  final String? modelId;
  final String? providerId;
  final MossUsageCounts? reported;
  final Map<String, Object?> details;

  bool matches(UsageRequestRecord row) =>
      receipt?.id == row.id &&
      receipt?.origin == row.originNodeId &&
      receipt?.recordedAt == row.createdAtMs &&
      source == row.source.value &&
      status == row.status.value;

  Map<String, Object?> toJson() => {
    'source': source,
    'status': status,
    'unattended': background,
    'requestIndex': index,
    'node': nodeId == null ? null : mossUsageAlias('node', nodeId!),
    'model': modelId == null ? null : mossUsageAlias('model', modelId!),
    'provider': providerId == null
        ? null
        : mossUsageAlias('provider', providerId!),
    'ledger': receipt == null
        ? null
        : {
            'request': mossUsageAlias('request', receipt!.id),
            'originNode': mossUsageAlias('node', receipt!.origin),
            'createdAtMs': receipt!.recordedAt,
          },
    ...details,
  };

  static const _budget = [
    'base',
    'deviceModel',
    'recent',
    'digest',
    'memory',
    'currentInput',
    'toolDefinitions',
    'toolCalls',
    'toolResults',
    'attachments',
  ];
  static const _counters = ['input', 'cachedInput', 'uncachedInput', 'output'];
  static const _reasons = {
    'answer',
    'tool_calls',
    'thinking_only',
    'empty',
    'cancelled',
    'invalid_stream',
    'stream_error',
    'provider_error',
  };

  static Map<String, int>? _numbers(Object? data, List<String> keys) {
    if (data is! Map) return null;
    return {
      for (final key in keys)
        if (data[key] is int) key: data[key] as int,
    };
  }

  /// CoreLink maps need not be `Map<String, dynamic>`. Do not decode JSON strings
  /// or infer a missing measurement from another counter.
  static MossRequestEvidence? parse(Object? data) {
    if (data is! Map) return null;
    final started = data['startedAtMs'];
    final index = data['requestIndex'];
    final background = data['unattended'];
    final source = data['source'];
    final status = data['status'];
    if (started is! int ||
        started <= 0 ||
        started > 8640000000000000 ||
        index is! int ||
        index < 1 ||
        background is! bool ||
        source is! String ||
        status is! String ||
        (source != UsageRequestSource.chatResponse.value &&
            source != UsageRequestSource.toolResultResponse.value) ||
        !UsageRequestStatus.values.any((entry) => entry.value == status)) {
      return null;
    }
    final receipt = switch (data['ledger']) {
      {
        'id': final String id,
        'originNodeId': final String origin,
        'createdAtMs': final int time,
      }
          when id.isNotEmpty && origin.trim().isNotEmpty && time > 0 =>
        (id: id, origin: origin, recordedAt: time),
      _ => null,
    };
    final reason = data['reason'];
    final prefix = data['prefix'];
    final usage = data['reportedUsage'];
    const providerCounters = [
      'totalInputTokens',
      'cachedInputTokens',
      'uncachedInputTokens',
      'outputTokens',
      'reasoningTokens',
      'cacheWriteTokens',
      'attemptCount',
      'unreportedAttemptCount',
    ];
    final values = usage is Map
        ? <String, int?>{
            for (final key in providerCounters)
              key: usage[key] is int ? usage[key] as int : null,
          }
        : null;
    String? label(String key) =>
        data[key] is String ? data[key] as String : null;
    return MossRequestEvidence._(
      receipt: receipt,
      source: source,
      status: status,
      background: background,
      index: index,
      startedAtMs: started,
      nodeId: label('nodeId'),
      modelId: label('modelId'),
      providerId: label('providerId'),
      reported: values == null ? null : _displayCounts(values, provider: true),
      details: {
        'startedAtUtc': DateTime.fromMillisecondsSinceEpoch(
          started,
          isUtc: true,
        ).toIso8601String(),
        'reason': _reasons.contains(reason) ? reason : null,
        for (final key in const ['turnId', 'taskId', 'stepId', 'executionId'])
          key: data[key] is String
              ? mossUsageAlias(key, data[key] as String)
              : null,
        for (final key in const [
          'dueAt',
          'userTimestamp',
          'windowEstimate',
          'windowChange',
          'remainingEstimate',
          'modelLimit',
          'softLimit',
          'compactedResults',
          'firstBodyMs',
          'durationMs',
        ])
          key: data[key] is int ? data[key] : null,
        'estimates': _numbers(data['estimates'], _budget),
        'changes': _numbers(data['changes'], _budget),
        'requestCounters': _numbers(data['request'], _counters),
        'turnCountersThroughRequest': _numbers(data['turn'], _counters),
        'reportedUsage': usage is! Map
            ? null
            : {
                ...?values,
                for (final key in const [
                  'reasoningIncludedInOutput',
                  'cacheWriteSeparateBilling',
                ])
                  if (usage[key] is bool) key: usage[key],
              },
        if (prefix is Map)
          'prefixAliases': {
            for (final key in const [
              'base',
              'deviceModel',
              'memory',
              'toolDefinitions',
            ])
              if (prefix[key] is String)
                key: mossUsageAlias('prefix.$key', prefix[key] as String),
          },
      },
    );
  }
}

/// Interval selected by the user. Core scopes the records to the local
/// identity and reads the available files before returning structured data.
class MossLocalDiagnostics {
  MossLocalDiagnostics._(
    this._records,
    this.withoutReceipt,
    this.archived,
    this.evictionSeen,
  );

  static const command = 'usage_diagnostics';
  final Map<String, MossRequestEvidence?> _records;
  final List<MossRequestEvidence> withoutReceipt;
  final bool archived;
  final bool evictionSeen;

  bool hasDuplicate(String id) =>
      _records.containsKey(id) && _records[id] == null;

  MossRequestEvidence? match(UsageRequestRecord row) {
    final record = _records[row.id];
    return record != null && record.matches(row) ? record : null;
  }

  static Future<MossLocalDiagnostics> read(
    GeneratedCoreProxyClients clients, {
    required String localNodeId,
    required DateTime from,
    required DateTime through,
  }) async {
    if (localNodeId.trim().isEmpty ||
        from.millisecondsSinceEpoch < 0 ||
        from.isAfter(through)) {
      throw ArgumentError('Invalid local diagnostic scope');
    }
    final response = await clients.chatRuntimeHolderMain
        .manageMossSchedules(
          targetNodeId: localNodeId,
          command: {
            'kind': command,
            'fromMs': from.millisecondsSinceEpoch,
            'throughMs': through.millisecondsSinceEpoch,
          },
        )
        .timeout(const Duration(seconds: 8));
    return parse(response);
  }

  static MossLocalDiagnostics parse(Object? response) {
    if (response case {
      'archived': final bool archived,
      'evictionSeen': final bool evictionSeen,
      'records': final List items,
    }) {
      final records = <String, MossRequestEvidence?>{};
      final withoutReceipt = <MossRequestEvidence>[];
      for (final data in items) {
        if (data is! Map) {
          throw const FormatException('Invalid MOSS diagnostic record');
        }
        final evidence = MossRequestEvidence.parse(data);
        if (evidence == null) continue;
        if (data case {'ledger': null}) {
          withoutReceipt.add(evidence);
          continue;
        }
        final id = evidence.receipt?.id;
        if (id == null) continue;
        // A duplicate across files is ambiguous, even for identical times.
        records[id] = records.containsKey(id) ? null : evidence;
      }
      return MossLocalDiagnostics._(
        records,
        withoutReceipt,
        archived,
        evictionSeen,
      );
    }
    throw const FormatException('Invalid MOSS diagnostic response');
  }
}
