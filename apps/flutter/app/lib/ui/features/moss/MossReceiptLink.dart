// ignore_for_file: file_names

import 'dart:collection';

import 'package:flutter/foundation.dart' show mapEquals;
import 'package:flutter/widgets.dart' show StringCharacters;

import '../../../core/proxy/generated/CoreProxyModels.g.dart';

typedef MossReceiptKey = ({String worker, String id, int dueAt});
typedef MossAskAnchor = ({MossReceiptKey run, String? request});
typedef MossReceiptResult = ({
  int timestamp,
  int variant,
  String revision,
  String status,
});

String? mossReceiptRevision(Object? value) =>
    value is String && value.isNotEmpty && value.trim() == value ? value : null;

MossReceiptKey? mossReceiptOccurrence(Object? value, {bool summary = false}) {
  if (value is! Map) return null;
  final worker = value['worker'];
  final id = value[summary ? 'taskId' : 'id'];
  final due = value['dueAt'];
  if (worker is! String ||
      worker.isEmpty ||
      worker.trim() != worker ||
      id is! String ||
      id.isEmpty ||
      id.trim() != id ||
      due is! int ||
      due <= 0 ||
      due > 8640000000000000) {
    return null;
  }
  return (worker: worker, id: id, dueAt: due);
}

bool mossIsAskStatus(Object? status) =>
    status == 'waiting_user' || status == 'waiting_login';

/// Only native task metadata can attach a form to an assistant reply.
MossAskAnchor? _askAnchor(ChatMessage message) {
  if (message.sender != 'ai' || message.contentStream != null ||
      message.completedAt <= 0) {
    return null;
  }
  final extensions = message.pluginExtensions;
  final notice = extensions['host.moss.intervention'];
  if (notice != null) {
    if (notice is! Map || !mossIsAskStatus(notice['status'])) return null;
    final run = mossReceiptOccurrence(notice, summary: true);
    final request = mossReceiptRevision(notice['requestId']);
    return run == null || request == null ? null : (run: run, request: request);
  }
  if (extensions.containsKey('host.moss.schedule')) return null;
  final receipt = extensions['host.moss.receipt'];
  if (receipt is! Map || !mossIsAskStatus(receipt['status'])) return null;
  final run = mossReceiptOccurrence(receipt);
  final request = mossReceiptRevision(receipt['requestId']);
  if (run == null || (receipt.containsKey('requestId') && request == null)) return null;
  return (run: run, request: request);
}

/// Only the public task title is displayable. Never derive labels from a
/// nearby user message, tool parameters, result text or a node identifier.
String mossReceiptTitle(Map receipt) {
  final title = (receipt['title'] as String).trim().replaceAll(
    RegExp(r'\s+'),
    ' ',
  );
  for (final field in const ['worker', 'id']) {
    final id = receipt[field] as String;
    if (title == id || (id.length >= 3 && title.contains(id))) return '';
  }
  final chars = title.characters;
  return chars.length <= 22 ? title : '${chars.take(21)}…';
}

/// Immutable side information for one selected receipt. A cached row must
/// change when a result elsewhere in the window appears, changes or leaves.
class MossReceiptLink {
  const MossReceiptLink(
    this.occurrence,
    this.title,
    this.systemPart,
    this.results,
  );

  final MossReceiptKey occurrence;
  final String title;
  final String? systemPart;
  final Map<String, MossReceiptResult?> results;

  bool sameAs(MossReceiptLink? other) =>
      other != null &&
      occurrence == other.occurrence &&
      title == other.title &&
      systemPart == other.systemPart &&
      mapEquals(results, other.results);

  MossReceiptResult? resultFor(String? revision) {
    if (revision != null) return results[revision];
    return results.length == 1 ? results.values.single : null;
  }
}

/// Keep the index on the display window, outside ChatMessage and its persisted
/// extensions. Tool parts are consulted during projection only, never retained.
class MossReceiptWindow extends UnmodifiableListView<ChatMessage> {
  MossReceiptWindow(List<ChatMessage> visible, Map<int, ChatMessage> originals)
    : super(visible) {
    final latestAsk = <MossAskAnchor, int>{};
    final explicitRuns = <MossReceiptKey>{};
    for (var i = 0; i < visible.length; i++) {
      final anchor = _askAnchor(visible[i]);
      if (anchor == null) continue;
      if (anchor.request != null) {
        explicitRuns.add(anchor.run);
        final legacy = latestAsk.remove((run: anchor.run, request: null));
        if (legacy != null) _asks.remove(legacy);
      } else if (explicitRuns.contains(anchor.run)) {
        continue;
      }
      final previous = latestAsk[anchor];
      if (previous != null) _asks.remove(previous);
      _asks[i] = anchor;
      latestAsk[anchor] = i;
    }
    final results = <MossReceiptKey, Map<String, MossReceiptResult?>>{};
    final names = <String, Set<MossReceiptKey>>{};
    final times = <(String, String), Map<MossReceiptKey, int>>{};
    for (final message in visible) {
      if (message.sender != 'ai' ||
          message.contentStream != null ||
          message.timestamp <= 0 ||
          message.completedAt <= 0 ||
          message.selectedVariantIndex < 0 ||
          message.selectedVariantIndex >= message.variantCount) {
        continue;
      }
      final extensions = message.pluginExtensions;
      final summary = extensions['host.moss.schedule'];
      if (summary is! Map ||
          extensions.containsKey('host.moss.intervention') ||
          extensions.containsKey('host.moss.receipt')) {
        continue;
      }
      final key = mossReceiptOccurrence(summary, summary: true);
      final revision = mossReceiptRevision(summary['revision']);
      final succeeded = summary['succeeded'];
      if (key == null ||
          revision == null ||
          succeeded is! bool ||
          (succeeded && summary['failure'] != null)) {
        continue;
      }
      final versions = results.putIfAbsent(key, () => {});
      // Two different messages claiming the same revision are ambiguous.
      versions[revision] = versions.containsKey(revision)
          ? null
          : (
              timestamp: message.timestamp,
              variant: message.selectedVariantIndex,
              revision: revision,
              status: succeeded ? 'completed' : 'failed',
            );
    }

    final receipts =
        <int, ({MossReceiptKey key, String title, String? part})>{};
    for (final entry in originals.entries) {
      final message = entry.value;
      final extensions = message.pluginExtensions;
      final receipt = extensions['host.moss.receipt'];
      final key = mossReceiptOccurrence(receipt);
      if (key == null ||
          receipt is! Map ||
          receipt['title'] is! String ||
          receipt['status'] is! String ||
          extensions.containsKey('host.moss.schedule') ||
          extensions.containsKey('host.moss.intervention')) {
        continue;
      }
      final title = mossReceiptTitle(receipt);
      names.putIfAbsent(title, () => {}).add(key);
      receipts[entry.key] = (
        key: key,
        title: title,
        part: _systemPart(message, visible[entry.key], key),
      );
    }
    for (final entry in receipts.entries) {
      final row = entry.value;
      if (names[row.title]!.length <= 1) continue;
      final time = _triggerTime(row.key.dueAt);
      final group = times.putIfAbsent((row.title, time), () => {});
      group.putIfAbsent(row.key, () => group.length + 1);
    }
    for (final entry in receipts.entries) {
      final row = entry.value;
      var title = row.title;
      if (names[title]!.length > 1) {
        final time = _triggerTime(row.key.dueAt);
        final group = times[(title, time)]!;
        title = [
          if (title.isNotEmpty) title,
          time,
          if (group.length > 1) '#${group[row.key]}',
        ].join(' · ');
      }
      _links[entry.key] = MossReceiptLink(
        row.key,
        title,
        row.part,
        Map.unmodifiable(results[row.key] ?? const {}),
      );
    }
  }

  final _links = <int, MossReceiptLink>{};
  final _asks = <int, MossAskAnchor>{};

  MossReceiptLink? receiptAt(int index) => _links[index];
  MossAskAnchor? askAt(int index) => _asks[index];
}

String _triggerTime(int dueAt) {
  final time = DateTime.fromMillisecondsSinceEpoch(dueAt);
  String two(int n) => n.toString().padLeft(2, '0');
  return '${two(time.month)}/${two(time.day)} '
      '${two(time.hour)}:${two(time.minute)}:${two(time.second)}';
}

/// Only the reserved handoff marker or a structurally confirmed, standalone
/// admission can change. A model's independent answer stays in the transcript.
String? _systemPart(ChatMessage raw, ChatMessage visible, MossReceiptKey key) {
  final ext = raw.pluginExtensions;
  final turn = ext['host.moss.turn'];
  if (turn is! Map || raw.contentStream != null) return null;
  final receipt = ext['host.moss.receipt'] as Map;
  if (receipt['status'] == 'failed' || receipt['status'] == 'cancelled') {
    return null;
  }
  final parts = visible.parts.where((p) => p.content.trim().isNotEmpty);
  final handoff =
      key.id == 'turn-${raw.timestamp}' &&
      turn['worker'] == key.worker &&
      turn['userTimestamp'] == key.dueAt;
  if (handoff && turn['status'] == 'background') {
    final last = parts.lastOrNull;
    if (last != null &&
        !last.incomplete &&
        last.partId == 'moss-status-${last.sequence}') {
      return last.partId;
    }
  }
  final part = parts.singleOrNull;
  if (part == null ||
      part.incomplete ||
      part.partId != 'part-${part.sequence}') {
    return null;
  }
  if (handoff &&
      turn['status'] == 'settling' &&
      raw.completedAt == 0 &&
      receipt['status'] == 'running' &&
      raw.parts.length == 1) {
    return part.partId;
  }
  if (turn['status'] != 'completed' || raw.completedAt <= 0) return null;
  final usage = ext['host.moss.usage'];
  if (raw.provider == 'Operit' &&
      raw.modelName == 'MOSS' &&
      usage == null &&
      raw.parts.length == 1 &&
      raw.inputTokens == 0 &&
      raw.outputTokens == 0 &&
      raw.cachedInputTokens == 0) {
    return part.partId;
  }
  if (usage is! Map ||
      usage['reason'] != 'tool_calls' ||
      usage['status'] != 'COMPLETED' ||
      usage['unattended'] != false ||
      usage['firstBodyMs'] != null ||
      turn['id'] is! String ||
      turn['userTimestamp'] is! int ||
      usage['turnId'] != turn['id'] ||
      usage['userTimestamp'] != turn['userTimestamp']) {
    return null;
  }
  final result = raw.parts
      .where(
        (p) =>
            p.sequence == part.sequence - 1 &&
            p.kind == MessagePartKind.toolResult &&
            p.toolName == 'manage_moss_schedules' &&
            p.attributes['status'] == 'success' &&
            !p.incomplete,
      )
      .singleOrNull;
  final callId = result?.toolCallId;
  if (callId == null || callId.isEmpty) return null;
  final call = raw.parts
      .where(
        (p) =>
            p.kind == MessagePartKind.toolCall &&
            p.toolName == 'manage_moss_schedules' &&
            p.toolCallId == callId &&
            p.sequence < part.sequence - 1 &&
            !p.incomplete,
      )
      .singleOrNull;
  return call == null ? null : part.partId;
}
