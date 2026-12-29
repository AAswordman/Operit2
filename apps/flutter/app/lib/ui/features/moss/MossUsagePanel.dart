// ignore_for_file: file_names

import 'dart:math' as math;
import 'package:flutter/material.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../l10n/AppLocalization.dart';
import 'MossMemoryControls.dart';
import 'MossPress.dart';
import 'MossRequestEvidence.dart';
import 'MossTimeline.dart';
import 'MossUsageCounts.dart';
import 'MossUsageDiagnostics.dart';
import 'MossUsageSnapshot.dart';

part 'MossUsageWindow.dart';
part 'MossUsageRequests.dart';

String _text(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossUsageLabel(BuildContext context) =>
    _text(context, '上下文管理', 'Context manager', 'Gestion du contexte');

Future<void> showMossUsage(
  BuildContext context, {
  required GeneratedCoreProxyClients clients,
  required String localNodeId,
  required DateTime openedAt,
}) => showDialog<void>(
  context: context,
  barrierColor: const Color(0x99030a13),
  builder: (_) => MossUsagePanel(
    clients: clients,
    localNodeId: localNodeId,
    openedAt: openedAt,
  ),
);

String _time(DateTime date) =>
    date.toLocal().toIso8601String().split('.').first.replaceFirst('T', ' ');

String _percent(double fraction) {
  if (fraction > 0 && fraction < .001) return '<0.1%';
  if (fraction < 1 && fraction > .999) return '>99.9%';
  if (fraction > 1 && fraction < 1.001) return '>100%';
  return '${(fraction * 100).toStringAsFixed(1)}%';
}

String _number(int? value) {
  if (value == null) return '—';
  return value.toString().replaceAllMapped(
    RegExp(r'(\d)(?=(?:\d{3})+$)'),
    (m) => '${m[1]},',
  );
}

String _node(BuildContext context, MossUsageSnapshot snapshot, String? id) {
  if (id == null || id.trim().isEmpty) {
    return _text(context, '节点未知', 'Unknown node', 'Nœud inconnu');
  }
  final source = switch (mossUsageOrigin(snapshot.localNodeId, id)) {
    MossUsageOrigin.local => _text(context, '本机', 'Local', 'Local'),
    MossUsageOrigin.remote => _text(
      context,
      '其他节点',
      'Other node',
      'Autre nœud',
    ),
    MossUsageOrigin.unknown => _text(context, '来源未知', 'Unknown', 'Inconnu'),
  };
  final name = snapshot.deviceNames?[id];
  return [
    source,
    if (name != null && name != id) name,
    mossUsageAlias('node', id)!.substring(0, 8),
  ].join(' · ');
}

String _unavailable(BuildContext context) => _text(
  context,
  '无法读取，请刷新重试',
  'Could not read. Refresh to retry.',
  'Lecture impossible. Actualisez pour réessayer.',
);

const _caption = TextStyle(color: mossMuted, fontSize: 12, height: 1.5);
const _label = TextStyle(
  color: mossWhite,
  fontSize: 15,
  height: 1.4,
  fontWeight: FontWeight.w600,
);
const _digits = TextStyle(
  color: mossWhite,
  fontSize: 15,
  fontWeight: FontWeight.w600,
  fontFeatures: [FontFeature.tabularFigures()],
);

enum _UsageTab { overview, requests, diagnostics }

/// The three views share one observation. Only an explicit refresh replaces it.
class MossUsagePanel extends StatefulWidget {
  const MossUsagePanel({
    super.key,
    required this.clients,
    required this.localNodeId,
    required this.openedAt,
  });

  final GeneratedCoreProxyClients clients;
  final String localNodeId;
  final DateTime openedAt;

  @override
  State<MossUsagePanel> createState() => _MossUsagePanelState();
}

class _MossUsagePanelState extends State<MossUsagePanel> {
  late Future<MossUsageSnapshot> _read = _capture();
  _UsageTab _tab = _UsageTab.overview;

  @override
  void didUpdateWidget(MossUsagePanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients.bridge != widget.clients.bridge ||
        oldWidget.localNodeId != widget.localNodeId) {
      _read = _capture();
      _tab = _UsageTab.overview;
    }
  }

  Future<MossUsageSnapshot> _capture() =>
      MossUsageSnapshot.read(widget.clients, widget.localNodeId);

  @override
  Widget build(BuildContext context) {
    final size = MediaQuery.sizeOf(context);
    final compact = size.width < 600;
    final pad = compact ? 14.0 : 22.0;
    final radius = BorderRadius.circular(compact ? 24 : 30);
    return Theme(
      data: mossNightTheme(context),
      child: Dialog(
        constraints: const BoxConstraints(maxWidth: 736, maxHeight: 808),
        insetPadding: EdgeInsets.symmetric(
          horizontal: compact ? 6 : 24,
          vertical: size.height < 540
              ? 4
              : !compact && size.height < 780
              ? 8
              : 16,
        ),
        backgroundColor: const Color(0xff09182b),
        elevation: 0,
        shape: RoundedRectangleBorder(borderRadius: radius),
        clipBehavior: Clip.antiAlias,
        child: DecoratedBox(
          decoration: BoxDecoration(
            gradient: const LinearGradient(
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
              colors: [Color(0xff182f48), Color(0xff0a1b2e), Color(0xff081424)],
              stops: [0, .43, 1],
            ),
            border: Border.all(color: const Color(0x38b3d9ff)),
            borderRadius: radius,
          ),
          child: FutureBuilder<MossUsageSnapshot>(
            future: _read,
            builder: (context, state) {
              final ready = state.connectionState == ConnectionState.done;
              final data = ready ? state.data : null;
              final short = size.height < 440;
              return Column(
                children: [
                  Padding(
                    padding: EdgeInsets.fromLTRB(
                      pad + 3,
                      short ? 2 : 12,
                      pad - 4,
                      short ? 2 : 10,
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                mossUsageLabel(context),
                                style: _label.copyWith(
                                  fontSize: 19,
                                  letterSpacing: -.25,
                                ),
                              ),
                              if (!short && data != null)
                                Text(_time(data.capturedAt), style: _caption),
                            ],
                          ),
                        ),
                        MemoryTool(
                          tooltip: context.l10n.refresh,
                          icon: const Icon(Icons.refresh_rounded),
                          onPressed: ready
                              ? () {
                                  final next = _capture();
                                  setState(() {
                                    _read = next;
                                  });
                                }
                              : null,
                        ),
                        const SizedBox(width: 2),
                        MemoryTool(
                          tooltip: context.l10n.close,
                          icon: const Icon(Icons.close_rounded),
                          onPressed: () => Navigator.of(context).pop(),
                        ),
                      ],
                    ),
                  ),
                  Padding(
                    padding: EdgeInsets.symmetric(horizontal: pad),
                    child: _Tabs(_tab, (next) => setState(() => _tab = next)),
                  ),
                  const SizedBox(height: 4),
                  if (!ready)
                    const MemoryProgress()
                  else if (data == null)
                    Expanded(child: Center(child: Text(_unavailable(context))))
                  else
                    Expanded(
                      child: _UsagePages(
                        key: ObjectKey(data),
                        snapshot: data,
                        tab: _tab,
                        pad: pad,
                        clients: widget.clients,
                        openedAt: widget.openedAt,
                        onRequests: () =>
                            setState(() => _tab = _UsageTab.requests),
                      ),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}

class _Tabs extends StatelessWidget {
  const _Tabs(this.active, this.select);
  final _UsageTab active;
  final ValueChanged<_UsageTab> select;

  @override
  Widget build(BuildContext context) {
    final names = [
      _text(context, '概览', 'Overview', 'Aperçu'),
      _text(context, '请求', 'Requests', 'Requêtes'),
      _text(context, '诊断', 'Diagnostics', 'Diagnostic'),
    ];
    final icons = [
      Icons.radar_rounded,
      Icons.stacked_line_chart_rounded,
      Icons.fact_check_outlined,
    ];
    final wide =
        MediaQuery.sizeOf(context).width >= 600 &&
        MediaQuery.textScalerOf(context).scale(13) < 18;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: const Color(0x89051221),
        borderRadius: BorderRadius.circular(24),
        border: Border.all(color: const Color(0x1bb5dfff)),
      ),
      child: Row(
        children: [
          for (final tab in _UsageTab.values)
            Expanded(
              child: MossPress(
                key: ValueKey('moss-usage-${tab.name}'),
                selected: tab == active,
                onTap: () => select(tab),
                child: AnimatedContainer(
                  duration: MediaQuery.disableAnimationsOf(context)
                      ? Duration.zero
                      : const Duration(milliseconds: 160),
                  margin: const EdgeInsets.all(3),
                  constraints: const BoxConstraints(minHeight: 38),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 4,
                    vertical: 7,
                  ),
                  decoration: BoxDecoration(
                    color: tab == active
                        ? const Color(0xff2a4056)
                        : Colors.transparent,
                    borderRadius: BorderRadius.circular(22),
                    border: Border.all(
                      color: tab == active
                          ? const Color(0x66eec78e)
                          : Colors.transparent,
                    ),
                  ),
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      if (wide) ...[
                        Icon(
                          icons[tab.index],
                          color: tab == active ? mossGold : mossMuted,
                          size: 16,
                        ),
                        const SizedBox(width: 7),
                      ],
                      Flexible(
                        child: Text(
                          names[tab.index],
                          textAlign: TextAlign.center,
                          style: _label.copyWith(
                            fontSize: 13,
                            color: tab == active ? mossGold : mossMuted,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// Retain a chosen diagnostic interval and scroll offset when comparing tabs.
/// Do not build any hidden chart, request breakdown or export projection eagerly.
class _UsagePages extends StatefulWidget {
  const _UsagePages({
    super.key,
    required this.snapshot,
    required this.tab,
    required this.pad,
    required this.clients,
    required this.openedAt,
    required this.onRequests,
  });
  final MossUsageSnapshot snapshot;
  final _UsageTab tab;
  final double pad;
  final GeneratedCoreProxyClients clients;
  final DateTime openedAt;
  final VoidCallback onRequests;
  @override
  State<_UsagePages> createState() => _UsagePagesState();
}

class _UsagePagesState extends State<_UsagePages> {
  final _visited = <_UsageTab>{};
  @override
  Widget build(BuildContext context) {
    _visited.add(widget.tab);
    return IndexedStack(
      index: widget.tab.index,
      sizing: StackFit.expand,
      children: [
        for (final tab in _UsageTab.values)
          if (!_visited.contains(tab))
            const SizedBox.shrink()
          else
            TickerMode(
              enabled: tab == widget.tab,
              // Changing the interval can shrink the report below the viewport.
              // Keep the same sliver semantics boundary on both sides of that change.
              child: ListView(
                primary: false,
                padding: EdgeInsets.fromLTRB(widget.pad, 10, widget.pad, 20),
                children: [
                  switch (tab) {
                    _UsageTab.overview => _WindowOverview(
                      widget.snapshot,
                      widget.onRequests,
                    ),
                    _UsageTab.requests => _Requests(widget.snapshot),
                    _UsageTab.diagnostics => _Section(
                      title: _text(
                        context,
                        '诊断摘要',
                        'Diagnostic summary',
                        'Résumé de diagnostic',
                      ),
                      icon: Icons.fact_check_outlined,
                      tint: mossLilac,
                      child: _MossExport(
                        clients: widget.clients,
                        snapshot: widget.snapshot,
                        openedAt: widget.openedAt,
                      ),
                    ),
                  },
                ],
              ),
            ),
      ],
    );
  }
}

class _Section extends StatelessWidget {
  const _Section({
    required this.title,
    required this.icon,
    required this.tint,
    required this.child,
  });
  final String title;
  final IconData icon;
  final Color tint;
  final Widget child;
  @override
  Widget build(BuildContext context) => Container(
    decoration: mossPlate(tint),
    padding: const EdgeInsets.all(16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Icon(icon, size: 19, color: tint),
            const SizedBox(width: 8),
            Expanded(child: Text(title, style: _label)),
          ],
        ),
        const SizedBox(height: 12),
        child,
      ],
    ),
  );
}

class _MossExport extends StatefulWidget {
  const _MossExport({
    required this.clients,
    required this.snapshot,
    required this.openedAt,
  });

  final GeneratedCoreProxyClients clients;
  final MossUsageSnapshot snapshot;
  final DateTime openedAt;

  @override
  State<_MossExport> createState() => _MossExportState();
}

class _MossExportState extends State<_MossExport> {
  late DateTime _from = widget.openedAt;
  late DateTime _through = widget.snapshot.capturedAt;
  bool _inspected = false;
  bool _busy = false;
  String? _result;

  MossUsageDiagnostics? _projection;
  MossUsageDiagnostics get _report => _projection ??= MossUsageDiagnostics(
    widget.snapshot,
    from: _from,
    through: _through,
  );

  void _selectRange(DateTime from, DateTime through) {
    if (from == _from && through == _through) return;
    setState(() {
      _from = from;
      _through = through;
      _projection = null;
      _inspected = false;
      _result = null;
    });
  }

  Future<void> _pickBoundary({required bool start}) async {
    final current = (start ? _from : _through).toLocal();
    final day = await showDatePicker(
      context: context,
      initialDate: current,
      firstDate: DateTime(1970),
      lastDate: widget.snapshot.capturedAt.toLocal(),
    );
    if (!mounted || day == null) return;
    final time = await showTimePicker(
      context: context,
      initialTime: TimeOfDay.fromDateTime(current),
    );
    if (!mounted || time == null) return;
    final minute = DateTime(
      day.year,
      day.month,
      day.day,
      time.hour,
      time.minute,
    ).toUtc();
    final end = minute.add(const Duration(milliseconds: 59999));
    final captured = widget.snapshot.capturedAt;
    if (minute.isAfter(captured) ||
        (start && minute.isAfter(_through)) ||
        (!start && end.isBefore(_from))) {
      setState(
        () => _result = _text(
          context,
          '时间范围超出快照或起止倒置',
          'Select an ordered range ending by the snapshot time.',
          'Choisissez une période valide avant la capture.',
        ),
      );
      return;
    }
    _selectRange(
      start ? minute : _from,
      start ? _through : (end.isAfter(captured) ? captured : end),
    );
  }

  Future<void> _inspect({required bool save}) async {
    setState(() {
      _result = null;
      _busy = true;
    });
    try {
      MossLocalDiagnostics? local;
      try {
        local = await MossLocalDiagnostics.read(
          widget.clients,
          localNodeId: widget.snapshot.localNodeId,
          from: _from,
          through: _through,
        );
      } catch (_) {
        // Keep the message and ledger observations even when Core is unavailable.
      }
      if (!mounted) return;
      final report = MossUsageDiagnostics(
        widget.snapshot,
        from: _from,
        through: _through,
        local: local,
      );
      setState(() {
        _projection = report;
        _inspected = true;
      });
      if (!save) return;
      final path = await report.save();
      if (mounted && path != null) {
        setState(() => _result = context.l10n.savedTo(path));
      }
    } catch (_) {
      if (mounted) setState(() => _result = context.l10n.chatShareSaveFailed);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final snapshot = widget.snapshot;
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final until = snapshot.capturedAt;
    final ranges = {
      widget.openedAt: t('本次打开', 'Since opening', 'Depuis l’ouverture'),
      until.subtract(const Duration(minutes: 15)): '15 min',
      until.subtract(const Duration(hours: 1)): '1 h',
      until.subtract(const Duration(hours: 24)): '24 h',
    };
    final report = _report;
    final turns = report.turns?.length;
    final requests = report.requests?.length;
    final matched = report.matched;
    final foreground = matched
        ?.where((row) => report.attribution(row)?.background == false)
        .length;
    final latest = report.requests?.lastOrNull;
    final evidence = latest == null ? null : report.attribution(latest);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(_node(context, snapshot, snapshot.localNodeId), style: _caption),
        const SizedBox(height: 10),
        Wrap(
          spacing: 6,
          runSpacing: 2,
          children: [
            for (final range in ranges.entries)
              MemoryPill(
                selected: _through == until && _from == range.key,
                onPressed: _busy ? null : () => _selectRange(range.key, until),
                child: Text(range.value),
              ),
          ],
        ),
        const SizedBox(height: 8),
        Wrap(
          spacing: 12,
          runSpacing: 4,
          children: [
            for (final start in [true, false])
              MemoryPill.icon(
                onPressed: _busy ? null : () => _pickBoundary(start: start),
                icon: const Icon(Icons.calendar_today_outlined, size: 15),
                label: Text(
                  "${start ? t('从', 'From', 'Du') : t('至', 'Through', 'Au')} "
                  "${_time(start ? _from : _through)}",
                ),
              ),
          ],
        ),
        const SizedBox(height: 14),
        Text(
          "${t('可见回复', 'Visible replies', 'Réponses visibles')} "
          "${turns ?? '—'} · ${t('账本请求', 'Requests', 'Requêtes')} "
          "${requests ?? '—'}",
        ),
        const SizedBox(height: 5),
        Text(
          t(
            '按回执核对当前消息窗口和可见账本。点击核对或导出时，仅向本机 Core 查询所选时段的诊断。导出使用代号，不含正文、原始日志或密钥。',
            'Receipts link visible messages and ledger entries. Check or export queries only this device for the selected interval. IDs are pseudonymized. No text, raw logs or keys are exported.',
            'Les reçus relient les messages et le registre visibles. La vérification ou l’export interroge uniquement cet appareil pour la période choisie. Identifiants pseudonymisés, sans contenu, journaux bruts ni clés.',
          ),
          style: _caption,
        ),
        if (_inspected || (matched != null && matched.isNotEmpty)) ...[
          const SizedBox(height: 8),
          if (report.withoutReceipt case final events? when events.isNotEmpty)
            Text(
              "${t('无回执的本机诊断', 'Local events without receipts', 'Événements locaux sans reçu')} "
              "${events.length} · ${t('单独列出', 'Listed separately', 'Listés séparément')}",
            ),
          if (_inspected) ...[
            if (report.local == null)
              Text(
                t(
                  '本机诊断不可用，覆盖范围未知',
                  'Local diagnostics unavailable. Coverage unknown.',
                  'Diagnostic local indisponible. Couverture inconnue.',
                ),
              ),
            Text(
              "${t('本机轮转档', 'Local archive', 'Archive locale')} · "
              "${switch (report.local?.archived) {
                true => t('已读取', 'Read', 'Lue'),
                false => t('未读取', 'Not read', 'Non lue'),
                null => t('未知', 'Unknown', 'Inconnu'),
              }}",
            ),
            if (report.local?.evictionSeen == true)
              Text(
                t(
                  '检测到记录清理，早期回执可能缺失',
                  'Older receipts may be missing after log rotation.',
                  'Des reçus anciens peuvent manquer après la rotation.',
                ),
              ),
          ],
          Text(
            "${t('已匹配', 'Matched', 'Correspondances')} "
            "${matched?.length ?? '—'} / ${requests ?? '—'} · "
            "${t('未核对', 'Unverified', 'Non vérifiées')} ${report.unverifiedRequests ?? '—'}",
          ),
          if (matched == null)
            Text(
              t(
                '无法读取账本，归属未知',
                'Ledger unavailable. Scope unknown.',
                'Registre indisponible. Origine inconnue.',
              ),
            )
          else ...[
            Text(
              "${t('前台', 'Foreground', 'Premier plan')} $foreground · "
              "${t('后台', 'Background', 'Arrière-plan')} ${matched.length - foreground!}",
            ),
            if (evidence != null)
              Text(
                "${t('范围内最新请求', 'Latest in range', 'Dernière de la période')} · "
                "${evidence.background ? t('后台', 'Background', 'Arrière-plan') : t('前台', 'Foreground', 'Premier plan')} "
                "#${evidence.index} · "
                "${t('发送估算', 'Estimated input', 'Entrée estimée')} "
                "${evidence.details['windowEstimate'] ?? '—'}",
              ),
          ],
        ],
        const SizedBox(height: 12),
        if (_busy) const MemoryProgress(),
        Wrap(
          spacing: 8,
          children: [
            if (!_inspected || report.local == null)
              MemoryPill(
                key: const ValueKey('moss-usage-inspect'),
                onPressed: _busy ? null : () => _inspect(save: false),
                child: Text(
                  t('核对本机请求', 'Check local requests', 'Vérifier les requêtes'),
                ),
              ),
            MemoryPill.icon(
              primary: true,
              key: const ValueKey('moss-usage-export'),
              onPressed: _busy ? null : () => _inspect(save: true),
              icon: const Icon(Icons.file_download_outlined, size: 18),
              label: Text(t('导出 JSON', 'Export JSON', 'Exporter JSON')),
            ),
          ],
        ),
        if (_result != null)
          Padding(
            padding: const EdgeInsets.only(top: 10),
            child: Text(_result!, style: _caption),
          ),
      ],
    );
  }
}
