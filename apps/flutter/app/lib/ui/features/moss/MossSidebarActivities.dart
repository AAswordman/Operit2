// ignore_for_file: file_names

part of 'MossSidebar.dart';

class _SidebarActivities extends StatefulWidget {
  const _SidebarActivities({required this.feed, required this.clients});

  final MossActivityFeed feed;
  final GeneratedCoreProxyClients clients;

  @override
  State<_SidebarActivities> createState() => _SidebarActivitiesState();
}

class _SidebarActivitiesState extends State<_SidebarActivities> {
  static const _limit = 4;
  bool _expanded = false;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.feed,
    builder: (context, _) {
      final items = widget.feed.items;
      if (items.isEmpty) return const SliverToBoxAdapter();
      final colors = MossChrome.of(context);
      final more = items.length > _limit;
      final count = more && !_expanded ? _limit : items.length;
      final pending = widget.feed.pending;
      final heading = pending > 0
          ? _text(
              context,
              '$pending 项待处理',
              '$pending need you',
              '$pending à traiter',
            )
          : _text(context, '当前任务', 'Current tasks', 'Tâches en cours');
      final labels = _activityLabels(items, mossTasksLabel(context));
      return SliverPadding(
        padding: const EdgeInsets.fromLTRB(12, 9, 12, 0),
        sliver: SliverList.builder(
          itemCount: count + 1,
          itemBuilder: (context, index) {
            if (index == 0) {
              final header = Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 14,
                  vertical: 6,
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        heading,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 12,
                          fontWeight: FontWeight.w500,
                          color: pending > 0 ? colors.attention : colors.muted,
                        ),
                      ),
                    ),
                    if (more) ...[
                      Text(
                        _expanded
                            ? _text(context, '收起', 'Less', 'Moins')
                            : '+${items.length - _limit}',
                        style: TextStyle(fontSize: 12, color: colors.accent),
                      ),
                      Icon(
                        _expanded
                            ? Icons.expand_less_rounded
                            : Icons.expand_more_rounded,
                        size: 16,
                        color: colors.accent,
                      ),
                    ],
                  ],
                ),
              );
              if (!more) return header;
              return Semantics(
                expanded: _expanded,
                child: MossPress(
                  key: const ValueKey('moss-sidebar-toggle-tasks'),
                  minimumSize: _sidebarRowSize(context),
                  onTap: () => setState(() => _expanded = !_expanded),
                  child: header,
                ),
              );
            }
            final item = items[index - 1];
            return _ActivityRow(
              key: ValueKey(('moss-sidebar-run', item.run)),
              item: item,
              title: labels[index - 1],
              clients: widget.clients,
            );
          },
        ),
      );
    },
  );
}

/// Distinguish identical public titles by their trigger time, not by the
/// mutable progress timestamp. Same-minute ties use stable occurrence order.
List<String> _activityLabels(List<MossActivity> items, String unnamed) {
  final labels = [
    for (final item in items) item.title.isEmpty ? unnamed : item.title,
  ];
  final names = <String, List<int>>{};
  for (final (i, label) in labels.indexed) {
    (names[label] ??= []).add(i);
  }
  for (final indexes in names.values) {
    if (indexes.length == 1) continue;
    final minutes = <String, List<int>>{};
    for (final i in indexes) {
      final time = mossClock(items[i].run.dueAt);
      (minutes[time] ??= []).add(i);
    }
    for (final entry in minutes.entries) {
      final group = entry.value;
      group.sort((a, b) {
        final x = items[a].run;
        final y = items[b].run;
        final due = x.dueAt.compareTo(y.dueAt);
        if (due != 0) return due;
        final worker = x.worker.compareTo(y.worker);
        return worker == 0 ? x.id.compareTo(y.id) : worker;
      });
      for (final (position, i) in group.indexed) {
        final suffix = group.length == 1 ? '' : ' · ${position + 1}';
        labels[i] = '${entry.key}$suffix  ${labels[i]}';
      }
    }
  }
  return labels;
}

class _ActivityRow extends StatelessWidget {
  const _ActivityRow({
    super.key,
    required this.item,
    required this.title,
    required this.clients,
  });

  final MossActivity item;
  final String title;
  final GeneratedCoreProxyClients clients;

  String _progress(BuildContext context) {
    String tr(String zh, String en, String fr) => _text(context, zh, en, fr);
    final steps = item.completedSteps;
    return switch (item.status) {
      'running' when item.totalSteps != null => '$steps/${item.totalSteps}',
      'running' when steps > 0 => tr('$steps 步', '$steps steps', '$steps ét.'),
      'waiting_approval' => tr('待审批', 'Review', 'Valider'),
      'waiting_login' => tr('待登录', 'Sign in', 'Connexion'),
      'waiting_user' => tr('待回复', 'Reply', 'Répondre'),
      'blocked' || 'interrupted' => tr('待核实', 'Check', 'Vérifier'),
      'waiting_device' => tr('等设备', 'Device', 'Appareil'),
      'waiting_external' => tr('等回复', 'Waiting', 'Attente'),
      'waiting_event' || 'unconfirmed' => tr('等待中', 'Waiting', 'Attente'),
      'publishing' => tr('发送中', 'Sending', 'Envoi'),
      _ => mossStatusLabel(context, item.status),
    };
  }

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    final tint = item.needsUser
        ? colors.attention
        : item.status == 'running'
        ? colors.accent
        : colors.muted;
    final status = mossStatusLabel(context, item.status);
    final time = DateTime.fromMillisecondsSinceEpoch(item.run.dueAt);
    final date = MaterialLocalizations.of(context).formatShortDate(time);
    return Tooltip(
      message: '$title · $status\n$date ${mossClock(item.run.dueAt)}',
      child: MossPress(
        minimumSize: _sidebarRowSize(context),
        onTap: () => openMossScheduleDialog(
          context,
          clients: clients,
          initialTask: item.run,
        ),
        child: Padding(
          padding: const EdgeInsetsDirectional.fromSTEB(15, 4, 13, 4),
          child: Row(
            children: [
              MossTaskGlyph(item.status, color: tint),
              const SizedBox(width: 11),
              Expanded(
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: colors.text,
                    fontSize: 13.5,
                    fontWeight: FontWeight.w500,
                  ),
                ),
              ),
              const SizedBox(width: 6),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 76),
                child: Text(
                  _progress(context),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(
                    color: tint,
                    fontSize: 12,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
