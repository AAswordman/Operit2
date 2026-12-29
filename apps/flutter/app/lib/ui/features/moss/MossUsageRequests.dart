// ignore_for_file: file_names
part of 'MossUsagePanel.dart';

class _Requests extends StatelessWidget {
  const _Requests(this.snapshot);
  final MossUsageSnapshot snapshot;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final turn = snapshot.lastClosedTurn;
    final last = turn?.lastRequest;
    final background = snapshot.latestBackground;
    final request = snapshot.latestRequest;
    final unavailable = _unavailable(context);
    String node(String? id) => _node(context, snapshot, id);

    bool repeated(UsageRequestRecord row, MossRequestEvidence? evidence) {
      if (evidence == null || !evidence.matches(row)) return false;
      final counts = evidence.reported;
      final raw = row.reportedUsage;
      return counts != null &&
          raw != null &&
          counts.input == raw.totalInputTokens &&
          counts.cached == raw.cachedInputTokens &&
          counts.uncached == raw.uncachedInputTokens &&
          counts.output == raw.outputTokens;
    }

    String elapsed(Object? value) {
      if (value is! int || value < 0) return '—';
      if (value < 1000) return '$value ms';
      if (value < 60000) return '${(value / 1000).toStringAsFixed(1)} s';
      return '${value ~/ 60000} min ${value ~/ 1000 % 60} s';
    }

    String status(String value) => switch (value) {
      'COMPLETED' => l10n.settingsUsageStatusCompleted,
      'CANCELLED' => l10n.settingsUsageStatusCancelled,
      'FAILED' => l10n.settingsUsageStatusFailed,
      _ => '—',
    };

    Widget group(Color tint, IconData icon, String title, List<Widget> items) =>
        Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: _Section(
            tint: tint,
            icon: icon,
            title: title,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                for (final (index, item) in items.indexed) ...[
                  if (index > 0) const SizedBox(height: 7),
                  item,
                ],
              ],
            ),
          ),
        );

    Widget backgroundResult(MossBackgroundSample result) {
      final usage = result.usage;
      final worker = usage.worker;
      final index = usage.index;
      final total = usage.total;
      final reported = usage.reported;
      return group(
        mossLilac,
        Icons.layers_outlined,
        t(
          '当前窗口 · 最近后台结果',
          'Latest background result in this window',
          'Dernier résultat en arrière-plan dans cette fenêtre',
        ),
        [
          Text(
            [
              if (result.timestamp > 0 && result.timestamp <= 8640000000000000)
                _time(DateTime.fromMillisecondsSinceEpoch(result.timestamp)),
              if (worker == null)
                t('执行设备未知', 'Unknown worker', 'Appareil inconnu')
              else ...[
                t('执行设备', 'Worker', 'Appareil'),
                node(worker),
              ],
            ].join(' · '),
            style: _caption,
          ),
          if (usage.conflict)
            Text(
              t(
                '结果与用量来源不一致，无法核实。',
                'The result and usage sources disagree.',
                'Les sources du résultat et de la consommation diffèrent.',
              ),
            )
          else if (!usage.hasData)
            Text(
              t(
                '这条后台结果未附可核验的用量。',
                'No usage details are available for this background result.',
                'Aucune mesure disponible pour ce résultat en arrière-plan.',
              ),
            )
          else ...[
            if (usage.allAttempts case final MossUsageCounts combined) ...[
              Text(
                t(
                  '后台任务合计 · ${usage.requests} 次请求',
                  'Task total · ${usage.requests} requests',
                  'Total de la tâche · ${usage.requests} requêtes',
                ),
                style: _caption,
              ),
              _Counts(combined),
            ],
            Text(
              (usage.attempt ?? 0) > 1
                  ? t(
                      '仅第 ${usage.attempt} 次执行 · Core 计数',
                      'Attempt ${usage.attempt} only · Core counters',
                      'Exécution ${usage.attempt} uniquement · Compteurs du Core',
                    )
                  : t(
                      '后台累计 · 本次执行的 Core 计数',
                      'Background total · Core counters for this execution',
                      'Total en arrière-plan · Compteurs du Core pour cette exécution',
                    ),
              style: _caption,
            ),
            if (total != null && total.hasData)
              _Counts(total)
            else
              const Text('—'),
            Text(
              [
                "${t('末次请求', 'Last request', 'Dernière requête')}${index == null ? '' : ' #$index'}",
                t('服务商实报', 'Provider report', 'Mesures du fournisseur'),
              ].join(' · '),
              style: _caption,
            ),
            if (reported != null && reported.hasData)
              _Counts(reported)
            else
              const Text('—'),
            Text(
              t(
                '后台用量单独显示，不计入主对话累计。— 表示未知。',
                'Background usage is separate from chat totals. — means unknown.',
                'Consommation distincte du total de la conversation. — indique une valeur inconnue.',
              ),
              style: _caption,
            ),
          ],

          if (result.lastRequest case final evidence?) ...[
            _Estimate(evidence),
            _Breakdown(evidence),
          ],
        ],
      );
    }

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        group(
          mossSky,
          Icons.forum_outlined,
          t(
            '主对话 · 上轮累计',
            'Chat · Last closed turn',
            'Conversation · Dernier tour terminé',
          ),
          [
            if (snapshot.turns == null || snapshot.hasNewer == null)
              Text(unavailable)
            else if (snapshot.hasNewer == true)
              Text(
                t(
                  '正在查看旧消息，上轮不可确认',
                  'Viewing older history. Latest turn unknown.',
                  'Historique ancien. Dernier tour inconnu.',
                ),
              )
            else if (turn == null)
              Text(
                t(
                  '当前消息窗口没有已结束的回复',
                  'No closed reply in this window.',
                  'Aucune réponse terminée dans cette fenêtre.',
                ),
              )
            else ...[
              Text(
                '${_time(DateTime.fromMillisecondsSinceEpoch(turn.timestamp))} · '
                'v${turn.variant + 1} ${turn.model}',
                style: _caption,
              ),
              _Counts(turn.counts),
              Text(
                t(
                  '包含本轮所有工具往返。缓存命中计入输入，消息中未确认的数值显示为「—」。',
                  'Includes tool rounds. Input includes cache hits. Unknowns are shown as —.',
                  'Outils et cache compris. Les valeurs incertaines sont indiquées par —.',
                ),
                style: _caption,
              ),

              if (last == null)
                Text(
                  t(
                    '这条回复未附可核验的末次请求。',
                    'No verifiable last request attached to this reply.',
                    'Cette réponse ne contient aucune dernière requête vérifiable.',
                  ),
                  style: _caption,
                ),
            ],
          ],
        ),
        if (last != null)
          group(
            mossMint,
            Icons.bolt_rounded,
            "${t('末次请求', 'Last request', 'Dernière requête')} #${last.index}",
            [
              Text(
                [
                  last.background
                      ? t('后台', 'Background', 'Arrière-plan')
                      : t('前台', 'Foreground', 'Premier plan'),
                  node(last.nodeId),
                  ?last.modelId,
                  status(last.status),
                ].join(' · '),
                style: _caption,
              ),
              _Estimate(last),
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: [
                  if (last.details['firstBodyMs'] case final int ms
                      when ms >= 0)
                    MossTag(
                      "${t('首段正文', 'First text', 'Premier texte')} ${elapsed(ms)}",
                      mossSky,
                      icon: Icons.timer_outlined,
                    ),
                  if (last.details['durationMs'] case final int ms when ms >= 0)
                    MossTag(
                      "${t('总耗时', 'Total time', 'Durée')} ${elapsed(ms)}",
                      mossGold,
                      icon: Icons.schedule_rounded,
                    ),
                  if (last.details['compactedResults'] case final int n
                      when n >= 0)
                    MossTag(
                      t(
                        '压缩 $n 条旧工具结果',
                        '$n earlier tool results compacted',
                        '$n résultats antérieurs condensés',
                      ),
                      mossLilac,
                      icon: Icons.compress_rounded,
                    ),
                ],
              ),
              _Breakdown(last),
              if (last.reported case final reported?) ...[
                Text(
                  t('服务商实报', 'Provider report', 'Mesures du fournisseur'),
                  style: _caption,
                ),
                _Counts(reported),
              ] else
                Text(
                  t(
                    '服务商用量未上报',
                    'Provider usage not reported.',
                    'Aucune mesure du fournisseur.',
                  ),
                ),
              if (last.receipt == null)
                Text(
                  t('无入账回执', 'No ledger receipt.', 'Aucun reçu.'),
                  style: _caption,
                ),
            ],
          ),
        if (background != null) backgroundResult(background),
        group(
          mossGold,
          Icons.receipt_long_outlined,
          t(
            '本机账本 · 最新请求',
            'Local ledger · Latest request',
            'Registre local · Dernière requête',
          ),
          [
            if (snapshot.requests == null)
              Text(unavailable)
            else if (request == null)
              Text(
                t(
                  '本机未见对话请求记录',
                  'No chat request visible here.',
                  'Aucune requête de conversation visible ici.',
                ),
              )
            else ...[
              Text(
                '${_time(DateTime.fromMillisecondsSinceEpoch(request.createdAtMs))} · '
                '${node(request.originNodeId)}',
                style: _caption,
              ),
              Text(
                [
                  if (request.modelName.isNotEmpty) request.modelName,
                  if (request.source == UsageRequestSource.toolResultResponse)
                    l10n.settingsDataDetailedStatsSourceToolResult
                  else
                    l10n.settingsDataDetailedStatsSourceChat,
                  status(request.status.value),
                ].join(' · '),
              ),
              if (request.reportedUsage == null)
                Text(
                  t(
                    '服务商用量未上报',
                    'Provider usage not reported.',
                    'Aucune mesure du fournisseur.',
                  ),
                )
              else if (!repeated(request, last) &&
                  !repeated(request, background?.lastRequest))
                _Counts(MossUsageCounts.request(request.reportedUsage)),
              if (last?.matches(request) == true)
                Text(
                  t(
                    '与上轮末次请求为同一笔',
                    'Same request as the last one above.',
                    'Même requête que celle du dernier tour.',
                  ),
                  style: _caption,
                ),
              if (background?.lastRequest?.matches(request) == true)
                Text(
                  t(
                    '与后台结果的末次请求为同一笔',
                    'Same request as the last one in the background result',
                    'Même requête que la dernière du résultat en arrière-plan',
                  ),
                  style: _caption,
                ),
              if ((request.reportedUsage?.unreportedAttemptCount ?? 0) > 0)
                Text(
                  t(
                    '部分尝试未返回用量',
                    'Some attempts reported no usage.',
                    'Certaines tentatives sont sans mesures.',
                  ),
                ),
            ],
            Text(
              t(
                '按入账时间显示本机可见的请求，可能含后台任务。其他节点记录可能尚未同步。缓存包含在输入内，— 表示无法确认。',
                'Provider reports by record time may include background work. Other nodes may be incomplete. Input includes cache hits. — means unknown.',
                'Par date d’enregistrement, tâches de fond possibles. Les autres nœuds peuvent être incomplets. Cache inclus dans l’entrée. — indique une valeur inconnue.',
              ),
              style: _caption,
            ),
          ],
        ),
      ],
    );
  }
}

class _Counts extends StatelessWidget {
  const _Counts(this.usage);
  final MossUsageCounts usage;

  @override
  Widget build(BuildContext context) {
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final rate = usage.hitRate;
    final metrics = [
      (t('输入', 'Input', 'Entrée'), usage.input, mossWhite),
      (t('输出', 'Output', 'Sortie'), usage.output, mossWhite),
      (t('命中', 'Cached', 'En cache'), usage.cached, mossMint),
      (t('未命中', 'Uncached', 'Hors cache'), usage.uncached, mossSky),
    ];
    return Container(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(16),
        color: const Color(0x70041426),
      ),
      padding: const EdgeInsets.all(12),
      child: LayoutBuilder(
        builder: (context, box) {
          final scale = MediaQuery.textScalerOf(context).scale(17) / 17;
          final columns = box.maxWidth >= 440 * scale
              ? 4
              : box.maxWidth >= 186 * scale
              ? 2
              : 1;
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Wrap(
                runSpacing: 10,
                spacing: 8,
                children: [
                  for (final (name, count, tint) in metrics)
                    SizedBox(
                      width: (box.maxWidth - 8 * (columns - 1)) / columns,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(name, style: _caption),
                          Text(
                            _number(count),
                            style: _digits.copyWith(color: tint, fontSize: 17),
                          ),
                        ],
                      ),
                    ),
                ],
              ),
              if (rate != null) ...[
                const SizedBox(height: 12),
                Row(
                  children: [
                    Expanded(
                      child: ClipRRect(
                        borderRadius: BorderRadius.circular(4),
                        child: ColoredBox(
                          color: const Color(0x446394bd),
                          child: Align(
                            alignment: AlignmentDirectional.centerStart,
                            child: FractionallySizedBox(
                              widthFactor: rate,
                              child: const ColoredBox(
                                color: mossMint,
                                child: SizedBox(
                                  height: 5,
                                  width: double.infinity,
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                    const SizedBox(width: 10),
                    Flexible(
                      child: Text(
                        "${t('命中率', 'Hit rate', 'Taux')} ${_percent(rate)}",
                        style: _caption.copyWith(color: mossMint),
                      ),
                    ),
                  ],
                ),
              ],
            ],
          );
        },
      ),
    );
  }
}

String _change(int n) => n > 0 ? '+${_number(n)}' : _number(n);

class _Estimate extends StatelessWidget {
  const _Estimate(this.evidence);
  final MossRequestEvidence evidence;

  @override
  Widget build(BuildContext context) {
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final data = evidence.details;
    return Wrap(
      spacing: 14,
      runSpacing: 4,
      children: [
        Text(
          "${t('发送估算', 'Estimated input', 'Entrée estimée')} "
          "${_number(data['windowEstimate'] as int?)} / ${_number(data['modelLimit'] as int?)}",
          style: _digits,
        ),
        Text(
          "${t('当时余量', 'Headroom then', 'Marge initiale')} "
          "${_number(data['remainingEstimate'] as int?)}",
          style: _caption,
        ),
        if (data['windowChange'] case final int delta)
          Text(
            "${t('较前一次请求', 'Since previous request', 'Depuis la requête précédente')} "
            "${_change(delta)} tokens",
            style: _caption.copyWith(color: mossSky),
          ),
      ],
    );
  }
}

/// Deltas are supplied by the execution tracker, never computed from unrelated
/// ledger entries or by comparing a completed turn with the current window.
class _Breakdown extends StatefulWidget {
  const _Breakdown(this.evidence);
  final MossRequestEvidence evidence;
  @override
  State<_Breakdown> createState() => _BreakdownState();
}

class _BreakdownState extends State<_Breakdown> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final details = widget.evidence.details;
    final estimates = details['estimates'] as Map<String, int>?;
    final changes = details['changes'] as Map<String, int>?;
    if (estimates == null || estimates.isEmpty) return const SizedBox.shrink();
    final labels = {
      'base': t('基础指令', 'Base prompt', 'Instructions'),
      'deviceModel': t('设备与模型', 'Device and model', 'Appareil et modèle'),
      'recent': t('近期对话', 'Recent chat', 'Messages récents'),
      'digest': t('历史摘要', 'History summary', 'Résumé'),
      'memory': t('长期记忆', 'Long-term memory', 'Mémoire'),
      'currentInput': t('当前输入', 'Current input', 'Saisie'),
      'toolDefinitions': t(
        '工具定义',
        'Tool definitions',
        'Définitions des outils',
      ),
      'toolCalls': t('工具调用', 'Tool calls', 'Appels d’outils'),
      'toolResults': t('工具结果', 'Tool results', 'Résultats des outils'),
      'attachments': t('附件', 'Attachments', 'Pièces jointes'),
    };
    final entries = estimates.entries.toList()
      ..sort((a, b) => b.value.compareTo(a.value));
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Semantics(
          expanded: _open,
          child: MossPress(
            onTap: () => setState(() => _open = !_open),
            child: Row(
              children: [
                const Icon(Icons.segment_rounded, color: mossSky, size: 18),
                const SizedBox(width: 7),
                Expanded(
                  child: Text(
                    t('发送时的构成', 'Input breakdown', 'Détail à l’envoi'),
                    style: _label.copyWith(color: mossSky, fontSize: 14),
                  ),
                ),
                Icon(
                  _open ? Icons.expand_less_rounded : Icons.expand_more_rounded,
                  color: mossSky,
                  size: 18,
                ),
              ],
            ),
          ),
        ),
        if (_open) ...[
          if (changes != null && changes.isNotEmpty)
            Text(
              t(
                '右侧为同一次执行中，较前一次请求的变化。',
                'Changes are relative to the previous request in this execution.',
                'Écart avec la requête précédente de cette exécution.',
              ),
              style: _caption,
            ),
          for (final entry in entries)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 5),
              child: Row(
                children: [
                  Expanded(child: Text(labels[entry.key]!, style: _caption)),
                  Expanded(
                    child: Text(
                      _number(entry.value),
                      textAlign: TextAlign.end,
                      style: _digits,
                    ),
                  ),
                  if (changes != null && changes.isNotEmpty)
                    SizedBox(
                      width: MediaQuery.textScalerOf(
                        context,
                      ).scale(82).clamp(74.0, 100.0),
                      child: Text(
                        changes[entry.key] == null
                            ? '—'
                            : _change(changes[entry.key]!),
                        textAlign: TextAlign.end,
                        style: _caption.copyWith(
                          color: switch (changes[entry.key]) {
                            final int n when n > 0 => mossGold,
                            final int n when n < 0 => mossMint,
                            _ => mossMuted,
                          },
                        ),
                      ),
                    ),
                ],
              ),
            ),
        ],
      ],
    );
  }
}
