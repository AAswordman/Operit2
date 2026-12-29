// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart'
    show ChatMessage, MessagePart, MessagePartKind;
import 'MossConversation.dart';
import 'MossReceiptLink.dart';
import 'MossScheduleDialog.dart';

typedef _Progress = ({
  String status,
  int? steps,
  String? revision,
  String? requestId,
  String? answerRevision,
});

/// A small, immutable view for navigation. The worker and due time stay
/// attached to a tap even if another occurrence of the same task arrives.
typedef MossActivity = ({
  MossTaskOccurrence run,
  String title,
  String status,
  int updatedAt,
  bool needsUser,
  int completedSteps,
  int? totalSteps,
});

String mossStatusLabel(BuildContext context, String value) {
  final lang = Localizations.localeOf(context).languageCode;
  String t(String zh, String en, String fr) => switch (lang) {
    'zh' => zh,
    'fr' => fr,
    _ => en,
  };
  return switch (value) {
    'pending' => t(
      '等待前置步骤',
      'Waiting for prerequisites',
      'En attente des prérequis',
    ),
    'dispatching' => t('派发中', 'Dispatching', 'Envoi'),
    'unconfirmed' => t('等待设备回执', 'Awaiting receipt', 'Confirmation attendue'),
    'queued' => t('排队中', 'Queued', 'En attente'),
    'running' => t('执行中', 'Running', 'En cours'),
    'pausing' => t('暂停中', 'Pausing', 'Mise en pause'),
    'paused' => t('已暂停', 'Paused', 'En pause'),
    'resuming' => t('等待继续', 'Resuming', 'Reprise'),
    'waiting_user' => t('等你补充', 'Needs input', 'Réponse attendue'),
    'waiting_login' => t('等你登录', 'Sign-in required', 'Connexion requise'),
    'waiting_approval' => t('等你审批', 'Needs approval', 'Approbation requise'),
    'waiting_external' => t(
      '等待外部回复',
      'Waiting for agent',
      'En attente de réponse',
    ),
    'waiting_device' => t('等待设备上线', 'Waiting for device', 'Appareil attendu'),
    'waiting_event' => t('等待事件', 'Waiting for event', 'Événement attendu'),
    'blocked' => t('步骤待处理', 'Step blocked', 'Étape bloquée'),
    'interrupted' => t('中断，待核实', 'Interrupted', 'Interrompue'),
    'cancelling' => t('正在取消', 'Cancelling', 'Annulation'),
    'cancelled' => t('已取消', 'Cancelled', 'Annulée'),
    'publishing' => t('等待发送摘要', 'Summary pending', 'Résumé en attente'),
    'failed' => t('未完成', 'Failed', 'Échec'),
    'completed' => t('已完成', 'Completed', 'Terminée'),
    'ambiguous' => t('任务状态待核实', 'Status unconfirmed', 'État à confirmer'),
    'removing' => t('正在移除', 'Removing', 'Suppression'),
    _ => t('查看任务', 'View task', 'Voir la tâche'),
  };
}

/// Exclude terminal and future runs. A plan represents its ordinary steps.
/// If a step requires a person, surface that exact step instead of its parent.
List<MossActivity> mossActivities(Object? snapshot) {
  if (snapshot is! List) return const [];
  final candidates = <MossTaskOccurrence, MossActivity>{};
  final grouped = <MossTaskOccurrence, (String, String)>{};
  final plans = <(String, String)>{};
  final seen = <MossTaskOccurrence>{};
  for (final raw in snapshot) {
    if (raw is! Map || raw['snapshot'] != true) continue;
    final run = mossReceiptOccurrence(raw);
    if (run == null) continue;
    if (!seen.add(run)) {
      candidates.remove(run);
      continue;
    }
    final status = raw['status'];
    if (status is! String) continue;
    final needs = const {
      'waiting_approval',
      'waiting_login',
      'waiting_user',
      'interrupted',
      'blocked',
    }.contains(status);
    if (!needs &&
        !const {
          'queued',
          'dispatching',
          'unconfirmed',
          'running',
          'resuming',
          'pausing',
          'waiting_external',
          'waiting_device',
          'waiting_event',
          'cancelling',
          'publishing',
          'removing',
        }.contains(status)) {
      continue;
    }
    final title = raw['title'] is String ? mossReceiptTitle(raw) : '';
    final updated = raw['updatedAt'];
    final completed = raw['completedSteps'];
    final steps = raw['steps'];
    candidates[run] = (
      run: run,
      title: title,
      status: status,
      updatedAt: updated is int ? updated : 0,
      needsUser: needs,
      completedSteps: completed is int && completed > 0 ? completed : 0,
      totalSteps: raw['plan'] == true && steps is List && steps.isNotEmpty
          ? steps.length
          : null,
    );
    if (raw['plan'] == true) plans.add((run.worker, run.id));
    if (raw['group'] case {
      'coordinator': String coordinator,
      'planId': String id,
    }) {
      grouped[run] = (coordinator, id);
    }
  }
  final waiting = <(String, String)>{
    for (final item in candidates.values)
      if (item.needsUser && grouped.containsKey(item.run)) grouped[item.run]!,
  };
  final result = candidates.values.where((item) {
    final parent = grouped[item.run];
    if (parent != null &&
        (plans.contains(parent) || waiting.contains(parent))) {
      return item.needsUser;
    }
    return !waiting.contains((item.run.worker, item.run.id));
  }).toList();
  result.sort((a, b) {
    if (a.needsUser != b.needsUser) return a.needsUser ? -1 : 1;
    final time = b.updatedAt.compareTo(a.updatedAt);
    if (time != 0) return time;
    final due = b.run.dueAt.compareTo(a.run.dueAt);
    if (due != 0) return due;
    final device = a.run.worker.compareTo(b.run.worker);
    return device == 0 ? a.run.id.compareTo(b.run.id) : device;
  });
  return List.unmodifiable(result);
}

class MossActivityFeed extends ChangeNotifier {
  MossActivityFeed._(this._source);
  static MossActivityFeed of(GeneratedCoreProxyClients clients) =>
      _TaskUpdates.of(clients).activity;
  final _TaskUpdates _source;
  List<MossActivity> _items = const [];
  List<MossActivity> get items => _items;
  bool get failed => _source.failed;
  ({String revision, String request})? question(MossTaskOccurrence run) {
    final row = _source.rows[run];
    if (row == null || !mossIsAskStatus(row.status) ||
        row.requestId == null || row.revision == null) {
      return null;
    }
    return (revision: row.revision!, request: row.requestId!);
  }

  Listenable changesFor(MossTaskOccurrence run) => _source.forRun(run);

  bool wasAnswered(MossTaskOccurrence run, String request) =>
      _source.answeredRequests[run] == request;

  void markAnswered(MossTaskOccurrence run, String request) {
    final current = _source.rows[run]?.requestId;
    if (current != null && current != request) return;
    _source.answeredRequests[run] = request;
    _source._notifyRun(run);
  }
  int get pending => items.takeWhile((item) => item.needsUser).length;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    _source._ensureWatch();
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    _source._releaseWatch();
  }

  bool get _inUse => hasListeners;
  void _publish(List<MossActivity> next, bool errorChanged) {
    if (!errorChanged && listEquals(next, _items)) return;
    _items = next;
    notifyListeners();
  }
}

/// Mounted receipts on one bridge share a single local subscription. Retain
/// only public titles, status and progress, never task instructions or result text.
class _TaskUpdates {
  _TaskUpdates(this.clients);
  final GeneratedCoreProxyClients clients;
  static final _feeds = Expando<_TaskUpdates>();
  static _TaskUpdates of(GeneratedCoreProxyClients clients) =>
      _feeds[clients.bridge] ??= _TaskUpdates(clients);

  StreamSubscription<Object?>? _watch;
  Map<MossTaskOccurrence, _Progress> rows = const {};
  final answeredRequests = <MossTaskOccurrence, String>{};
  bool failed = false;

  late final activity = MossActivityFeed._(this);
  final _signals = <MossTaskOccurrence, Set<_ReceiptSignal>>{};

  _ReceiptSignal forRun(MossTaskOccurrence key) =>
      _signals[key]?.firstOrNull ?? _ReceiptSignal(this, key);

  void _start(_ReceiptSignal signal) {
    _signals.putIfAbsent(signal.key, () => {}).add(signal);
    _ensureWatch();
  }

  void _notifyRun(MossTaskOccurrence run) {
    for (final signal in _signals[run]?.toList(growable: false) ?? const <_ReceiptSignal>[]) {
      signal.changed();
    }
  }

  void _ensureWatch() {
    _watch ??= clients.chatRuntimeHolderMain.mossTasksFlow().listen(
      _update,
      onError: (Object _) => _update(null),
      onDone: () => _update(null),
    );
  }

  void _update(Object? snapshot) {
    final next = <MossTaskOccurrence, _Progress>{};
    if (snapshot is List) {
      final duplicates = <MossTaskOccurrence>{};
      for (final row in snapshot) {
        if (row is! Map || row['snapshot'] != true) continue;
        final key = mossReceiptOccurrence(row);
        final status = row['status'];
        if (key == null || status is! String) continue;
        if (next.containsKey(key)) duplicates.add(key);
        final steps = row['completedSteps'];
        next[key] = (
          status: status,
          steps: steps is int ? steps : null,
          revision: mossReceiptRevision(row['revision']),
          requestId: mossReceiptRevision(row['requestId']),
          answerRevision: mossReceiptRevision(mossAnswerRevision(row)),
        );
      }
      for (final key in duplicates) {
        next[key] = (
          status: 'ambiguous',
          steps: null,
          revision: null,
          requestId: null,
          answerRevision: null,
        );
      }
    }
    final error = snapshot is! List;
    final previous = rows;
    final errorChanged = error != failed;
    failed = error;
    rows = next;
    if (!error) {
      answeredRequests.removeWhere((run, request) => next[run]?.requestId != request);
    }
    final changedWait = {...previous.keys, ...next.keys}.any((key) =>
        previous[key]?.requestId != next[key]?.requestId ||
        (next[key]?.requestId != null && previous[key]?.revision != next[key]?.revision));
    activity._publish(mossActivities(snapshot), errorChanged || changedWait);
    for (final run in _signals.keys.toList(growable: false)) {
      if (errorChanged || previous[run] != next[run]) {
        _notifyRun(run);
      }
    }
  }

  void _stop(_ReceiptSignal signal) {
    final listeners = _signals[signal.key];
    if (listeners == null || !listeners.remove(signal)) return;
    if (listeners.isEmpty) _signals.remove(signal.key);
    _releaseWatch();
  }

  void _releaseWatch() {
    if (_signals.isNotEmpty || activity._inUse) return;
    activity._items = const [];
    unawaited(_watch?.cancel());
    _watch = null;
    rows = const {};
    failed = false;
  }
}

/// A new snapshot for another job must not rebuild this receipt or its dialog.
class _ReceiptSignal extends ChangeNotifier {
  _ReceiptSignal(this.feed, this.key);
  final _TaskUpdates feed;
  final MossTaskOccurrence key;

  void changed() => notifyListeners();

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    feed._start(this);
  }

  @override
  void removeListener(VoidCallback listener) {
    super.removeListener(listener);
    if (!hasListeners) feed._stop(this);
  }
}

/// A versioned result in the window can confirm an offline receipt. If a
/// public snapshot exists, it must confirm the very same version and outcome.
MossReceiptResult? _delivery(
  MossReceiptLink? link,
  Map receipt,
  _Progress? current,
) {
  if (link == null) return null;
  final pinned = mossReceiptRevision(receipt['revision']);
  if (receipt.containsKey('revision') && pinned == null) return null;
  if (current != null && current.revision == null) return null;
  final result = link.resultFor(current?.revision ?? pinned);
  if (result == null || (pinned != null && pinned != result.revision)) {
    return null;
  }
  if (current != null) return current.status == result.status ? result : null;
  if (receipt['status'] == 'cancelled' || receipt['status'] == 'failed') {
    return null;
  }
  return result;
}

/// Render a display-only replacement for a single proven system part. Keep
/// plugin edits, real Markdown, counters and all canonical actions intact.
ChatMessage _terminalMessage(
  ChatMessage original,
  ChatMessage display,
  String? partId,
  String caption,
) {
  if (partId == null ||
      display.sender != 'ai' ||
      display.contentStream != null ||
      display.timestamp != original.timestamp ||
      display.selectedVariantIndex != original.selectedVariantIndex) {
    return display;
  }
  final source = original.parts.where((p) => p.partId == partId).singleOrNull;
  final part = display.parts.where((p) => p.partId == partId).singleOrNull;
  if (source == null ||
      part == null ||
      part.kind != MessagePartKind.markdown ||
      part.incomplete ||
      part.sequence != source.sequence ||
      part.content != source.content) {
    return display;
  }
  // Public task titles are plain text, even inside a Markdown bubble.
  final plain = caption.replaceAllMapped(
    RegExp(r'[\\`*_{}\[\]<>~|]'),
    (match) => '\\${match[0]}',
  );
  return mossMessageWithParts(display, [
    for (final p in display.parts)
      if (p.partId == partId)
        MessagePart(
          partId: p.partId,
          sequence: p.sequence,
          kind: p.kind,
          content: p.content.startsWith('\n\n') ? '\n\n$plain' : plain,
          toolCallId: p.toolCallId,
          toolName: p.toolName,
          attributes: p.attributes,
          arguments: p.arguments,
          providerData: p.providerData,
        )
      else
        p,
  ]);
}

/// The caption and the action resolve from the same occurrence snapshot.
class MossTaskReceipt extends StatelessWidget {
  const MossTaskReceipt({
    super.key,
    required this.clients,
    required this.message,
    this.link,
    this.displayMessage,
    this.messageBuilder,
    this.onViewResult,
    this.showActions = true,
  });

  static const extensionKey = 'host.moss.receipt';
  final GeneratedCoreProxyClients clients;
  final ChatMessage message;
  final MossReceiptLink? link;
  final ChatMessage? displayMessage;
  final Widget Function(ChatMessage)? messageBuilder;
  final ValueChanged<int>? onViewResult;
  final bool showActions;

  @override
  Widget build(BuildContext context) {
    final extensions = message.pluginExtensions;
    final receipt = extensions[extensionKey];
    final occurrence = mossReceiptOccurrence(receipt);
    final display = displayMessage ?? message;
    if (message.sender != 'ai' ||
        message.contentStream != null ||
        extensions.containsKey('host.moss.schedule') ||
        extensions.containsKey('host.moss.intervention') ||
        occurrence == null ||
        receipt is! Map ||
        receipt['title'] is! String ||
        receipt['status'] is! String) {
      return messageBuilder?.call(display) ?? const SizedBox.shrink();
    }
    final projection = link?.occurrence == occurrence ? link : null;
    final title = projection?.title ?? mossReceiptTitle(receipt);
    final initial = receipt['status'] as String;
    final updates = _TaskUpdates.of(clients);
    final lang = Localizations.localeOf(context).languageCode;
    String t(String zh, String en, String fr) => switch (lang) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };
    String state(String value) => mossStatusLabel(context, value);

    final changes = updates.forRun(occurrence);
    return ListenableBuilder(
      listenable: changes,
      child: messageBuilder?.call(display),
      builder: (context, originalBody) {
        final current = updates.rows[occurrence];
        final delivered = _delivery(projection, receipt, current);
        final status = current?.status ?? delivered?.status ?? initial;
        final completed = status == 'completed';
        final terminal =
            completed || status == 'failed' || status == 'cancelled';
        final steps = current?.steps;
        final caption = [
          if (title.isNotEmpty) title else t('后台任务', 'Task', 'Tâche'),
          state(status),
        ].join(' · ');
        final rendered = terminal && messageBuilder != null
            ? _terminalMessage(
                message,
                display,
                projection?.systemPart,
                caption,
              )
            : display;
        final replaced = !identical(rendered, display);
        final label = completed
            ? t('查看结果', 'View result', 'Voir le résultat')
            : replaced
            ? t('查看任务', 'View task', 'Voir la tâche')
            : [
                if (current != null || delivered != null) ...[
                  t('任务快照', 'Task snapshot', 'Instantané'),
                  state(status),
                  if (steps != null && steps > 0)
                    t('$steps 步', '$steps steps', '$steps étapes'),
                ] else if (updates.failed)
                  t('任务状态不可用', 'Status unavailable', 'État indisponible')
                else ...[
                  t('接单时', 'At dispatch', 'À l’envoi'),
                  state(initial),
                ],
                if (title.isNotEmpty) title,
              ].join(' · ');
        final body = replaced ? messageBuilder!(rendered) : originalBody;
        if (!showActions) return body ?? const SizedBox.shrink();
        final actions = Wrap(
          spacing: 6,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            if (completed && !replaced) Text(caption),
            TextButton.icon(
              key: ValueKey(occurrence),
              onPressed: () {
                if (updates.rows[occurrence] != current) return;
                if (completed && delivered != null && onViewResult != null) {
                  onViewResult!(delivered.timestamp);
                  return;
                }
                openMossScheduleDialog(
                  context,
                  clients: clients,
                  initialTask: occurrence,
                );
              },
              icon: Icon(
                completed ? Icons.open_in_new : Icons.assignment_outlined,
                size: 17,
              ),
              label: Text(label, textAlign: TextAlign.start),
            ),
            if (current?.answerRevision case final revision?)
              TextButton.icon(
                key: ValueKey(('moss-full-answer', occurrence)),
                onPressed: () => showMossTaskAnswer(
                  context,
                  clients: clients,
                  worker: occurrence.worker,
                  id: occurrence.id,
                  dueAt: occurrence.dueAt,
                  revision: revision,
                  changes: changes,
                  isCurrent: () =>
                      updates.rows[occurrence]?.answerRevision == revision,
                ),
                icon: const Icon(Icons.article_outlined, size: 17),
                label: Text(
                  t('打开完整答复', 'Open full answer', 'Ouvrir la réponse complète'),
                ),
              ),
          ],
        );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            ?body,
            Padding(padding: const EdgeInsets.only(top: 4), child: actions),
          ],
        );
      },
    );
  }
}
