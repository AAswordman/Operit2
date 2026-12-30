// ignore_for_file: file_names
part of 'PerformancePanel.dart';

/// Identifies instrumented plugin and tool boundaries by their explicit recorder category.
bool _isPlugin(ProfileRow call) => const {
  'tool',
  'plugin',
  'registration',
  'ipc',
  'engine',
  'background',
}.contains(call['kind']);

/// Distinguishes completed errors from normal pending futures.
bool _failed(ProfileRow call) =>
    call['state'] == 'error' || call['state'] == 'cancelled';

/// Matches a user-entered query against public call metadata only.
bool _matches(ProfileRow row, String query) =>
    query.isEmpty ||
    [row['tid'], row['name'], row['package'], row['kind'], row['state']]
        .whereType<Object>()
        .any((item) => item.toString().toLowerCase().contains(query));

/// Uses a shared separator and tabular numbers in expanded detail rows.
class _Line extends StatelessWidget {
  const _Line(this.title, this.detail);
  final String title;
  final String detail;

  /// Allows either side to wrap without pushing the opposite value off screen.
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 4),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(flex: 2, child: _caption(context, title)),
        const SizedBox(width: 8),
        Expanded(
          flex: 3,
          child: Text(
            detail,
            textAlign: TextAlign.end,
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
        ),
      ],
    ),
  );
}

/// Builds nested rows and stack text only when requested.
class _Disclosure extends StatefulWidget {
  const _Disclosure({
    super.key,
    required this.title,
    required this.detail,
    required this.icon,
    required this.body,
    this.subtitle,
    this.alert = false,
  });
  final String title;
  final String detail;
  final String? subtitle;
  final IconData icon;
  final bool alert;
  final Widget Function() body;

  /// Keeps the disclosure state attached to its call or thread identity.
  @override
  State<_Disclosure> createState() => _DisclosureState();
}

class _DisclosureState extends State<_Disclosure> {
  bool _open = false;

  /// Makes the whole header tappable and keeps long package names accessible.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tint = widget.alert
        ? theme.colorScheme.error
        : theme.colorScheme.primary;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Divider(
          color: theme.colorScheme.outlineVariant.withValues(alpha: 0.38),
          height: 1,
        ),
        Semantics(
          button: true,
          expanded: _open,
          child: InkWell(
            onTap: () => setState(() => _open = !_open),
            borderRadius: BorderRadius.circular(9),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 10),
              child: Row(
                children: [
                  DecoratedBox(
                    decoration: BoxDecoration(
                      color: tint.withValues(alpha: 0.1),
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: Padding(
                      padding: const EdgeInsets.all(6),
                      child: Icon(widget.icon, color: tint, size: 16),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          widget.title,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            fontWeight: FontWeight.w600,
                          ),
                          maxLines: _open ? null : 2,
                          overflow: _open ? null : TextOverflow.ellipsis,
                        ),
                        if (widget.subtitle case final String s)
                          Text(
                            s,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                            maxLines: _open ? null : 2,
                            overflow: _open ? null : TextOverflow.ellipsis,
                          ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 5),
                  ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 95),
                    child: Text(
                      widget.detail,
                      textAlign: TextAlign.end,
                      style: theme.textTheme.labelMedium?.copyWith(
                        color: tint,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                  Icon(
                    _open ? Icons.expand_less : Icons.expand_more,
                    size: 18,
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ],
              ),
            ),
          ),
        ),
        if (_open)
          Padding(
            padding: const EdgeInsets.only(bottom: 10),
            child: widget.body(),
          ),
      ],
    );
  }
}

class _Hotspots extends StatelessWidget {
  const _Hotspots({required this.calls});
  final List<ProfileRow> calls;

  /// Groups exact names and owners, preserving separate timings for nested engine stages.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final groups = <(String?, String, String), List<ProfileRow>>{};
    for (final call in calls) {
      final key = (
        call['package'] as String?,
        call['kind'] as String,
        call['name'] as String,
      );
      (groups[key] ??= []).add(call);
    }
    final stats = groups.entries.map((entry) {
      final times = entry.value.map((c) => c['durationUs'] as int).toList()
        ..sort();
      return (
        key: entry.key,
        times: times,
        total: times.reduce((a, b) => a + b),
        failed: entry.value.where(_failed).length,
      );
    }).toList()..sort((a, b) => b.total.compareTo(a.total));
    if (stats.isEmpty) return const SizedBox.shrink();
    return SatinSectionCard(
      title: l.perfHotspots,
      icon: Icons.local_fire_department_outlined,
      children: [
        for (final s in stats.take(5)) ...[
          _Disclosure(
            key: ValueKey(s.key),
            title: s.key.$3,
            subtitle:
                '${s.key.$1 == null ? '' : '${s.key.$1} · '}${s.key.$2} × ${s.times.length}',
            detail: _duration(s.total),
            icon: Icons.timelapse,
            alert: s.failed > 0,
            body: () => _Metrics(
              values: [
                ('P50', _duration(s.times[(s.times.length - 1) ~/ 2])),
                ('P95', _duration(s.times[(s.times.length * .95).ceil() - 1])),
                ('Max', _duration(s.times.last)),
                (l.perfFailed, '${s.failed}'),
              ],
            ),
          ),
          LinearProgressIndicator(
            value: s.total / math.max(1, stats.first.total),
            minHeight: 3,
            borderRadius: BorderRadius.circular(3),
            backgroundColor: Theme.of(
              context,
            ).colorScheme.primary.withValues(alpha: .07),
          ),
        ],
        const SizedBox(height: 9),
        _caption(context, l.perfCallHint),
      ],
    );
  }
}

class _CallRow extends StatelessWidget {
  const _CallRow({
    super.key,
    required this.call,
    required this.byId,
    required this.origin,
  });
  final ProfileRow call;
  final Map<int, ProfileRow> byId;
  final int origin;

  /// Follows captured parent ids only, including a reference when an older parent rolled out.
  String _chain() {
    final path = <String>[];
    ProfileRow? cursor = call;
    while (cursor != null && path.length < 32) {
      path.add('#${cursor['id']}  ${cursor['kind']} · ${cursor['name']}');
      final parent = cursor['parent'] as int;
      cursor = byId[parent];
      if (parent != 0 && cursor == null) path.add('#$parent …');
    }
    return path.reversed.join('\n  > ');
  }

  /// Exposes wall time, poll time, queue duration, thread association and the entry stack.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final at = _time(origin + (call['startUs'] as int) ~/ 1000);
    final tid = call['tid'];
    final icon = switch (call['kind']) {
      'task' => Icons.work_outline,
      'lock' => Icons.lock_clock_outlined,
      'core' => Icons.hub_outlined,
      'tool' => Icons.build_outlined,
      _ => Icons.extension_outlined,
    };
    return _Disclosure(
      title: call['name'],
      detail: _duration(call['durationUs']),
      icon: icon,
      alert: _failed(call),
      subtitle: [
        if (call['package'] != null) call['package'],
        call['kind'],
        call['state'],
        if (tid != null) 'TID $tid',
      ].join(' · '),
      body: () => Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          _Line(
            '#${call['id']} · $at',
            '${call['state']}  ·  ${_duration(call['durationUs'])}',
          ),
          _Line(
            l.perfBusy,
            '${_duration(call['busyUs'])}  ·  ${call['polls']} polls',
          ),
          _Line('Max poll', _duration(call['maxPollUs'])),
          if (call['queueUs'] != null)
            _Line(l.perfQueue, _duration(call['queueUs'])),
          _caption(context, l.perfChain),
          const SizedBox(height: 5),
          _CodeBlock('${_chain()}\n${call['site']}'),
          if (call['stack'] case final String stack) ...[
            const SizedBox(height: 9),
            _caption(context, l.perfStack),
            const SizedBox(height: 5),
            _CodeBlock(stack),
          ],
        ],
      ),
    );
  }
}

/// Maps a stable recording id to each retained call for parent and thread drill-down.
Map<int, ProfileRow> _indexCalls(ProfileRow report) => {
  for (final c in profileRows(report, 'calls')) c['id'] as int: c,
};

enum _Scope { all, plugins, tasks, failures }

class _CallInspector extends StatefulWidget {
  const _CallInspector({required this.report});
  final ProfileRow report;

  /// Keeps the current filters as the preview updates.
  @override
  State<_CallInspector> createState() => _CallInspectorState();
}

class _CallInspectorState extends State<_CallInspector> {
  _Scope _scope = _Scope.all;
  bool _longest = false;
  String _query = '';

  /// Combines scope, keyword filtering and duration sorting over retained calls.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final index = _indexCalls(widget.report);
    final calls = index.values
        .where(
          (call) =>
              _matches(call, _query) &&
              switch (_scope) {
                _Scope.all => true,
                _Scope.plugins => _isPlugin(call),
                _Scope.tasks =>
                  call['kind'] == 'task' || call['kind'] == 'background',
                _Scope.failures => _failed(call),
              },
        )
        .toList();
    final order = _longest ? 'durationUs' : 'id';
    calls.sort((a, b) => (b[order] as int).compareTo(a[order] as int));
    return Column(
      children: [
        SatinSectionCard(
          title: l.perfCalls,
          icon: Icons.account_tree_outlined,
          children: [
            _Search(onChanged: (v) => setState(() => _query = v)),
            const SizedBox(height: 8),
            Wrap(
              spacing: 6,
              runSpacing: 4,
              children: [
                for (final (scope, label) in [
                  (_Scope.all, l.perfAll),
                  (_Scope.plugins, l.perfPlugins),
                  (_Scope.tasks, l.perfTasks),
                  (_Scope.failures, l.perfFailed),
                ])
                  ChoiceChip(
                    label: Text(label),
                    selected: _scope == scope,
                    onSelected: (_) => setState(() => _scope = scope),
                    showCheckmark: false,
                    visualDensity: VisualDensity.compact,
                    materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  ),
              ],
            ),
          ],
        ),
        SatinSectionCard(
          title: '${l.perfCalls} · ${calls.length}',
          icon: Icons.format_list_bulleted_rounded,
          children: [
            SatinSegmentedControl<bool>(
              compact: true,
              value: _longest,
              items: [
                (value: false, icon: null, label: l.perfRecent),
                (value: true, icon: null, label: l.perfLongest),
              ],
              onChanged: (v) => setState(() => _longest = v),
            ),
            const SizedBox(height: 8),
            _PagedRows(
              count: calls.length,
              builder: (i) => _CallRow(
                key: ValueKey(calls[i]['id']),
                call: calls[i],
                byId: index,
                origin: widget.report['startedMs'],
              ),
            ),
          ],
        ),
        _Hotspots(calls: calls),
      ],
    );
  }
}

class _ThreadInspector extends StatefulWidget {
  const _ThreadInspector({required this.report});
  final ProfileRow report;

  /// Creates an independent thread name and id filter.
  @override
  State<_ThreadInspector> createState() => _ThreadInspectorState();
}

class _ThreadInspectorState extends State<_ThreadInspector> {
  String _query = '';

  /// Links each OS row to calls by their last observed worker id, including pending tasks.
  @override
  Widget build(BuildContext context) {
    final report = widget.report;
    final l = context.l10n;
    final index = _indexCalls(report);
    final threads = profileRows(
      report,
      'threads',
    ).where((t) => _matches(t, _query)).toList();
    final byThread = <int, List<ProfileRow>>{};
    for (final call in index.values) {
      if (call['tid'] case final int id) (byThread[id] ??= []).add(call);
    }
    return SatinSectionCard(
      title: '${l.perfThreads} · ${threads.length}',
      icon: Icons.memory_rounded,
      children: [
        _caption(
          context,
          '${_time(report['threadsAtMs'])}  ·  ${l.perfThreadHint}',
        ),
        const SizedBox(height: 9),
        _Search(onChanged: (v) => setState(() => _query = v)),
        const SizedBox(height: 10),
        _PagedRows(
          count: threads.length,
          builder: (i) {
            final row = threads[i];
            final tid = row['tid'];
            final calls = byThread[tid] ?? const <ProfileRow>[];
            return _Disclosure(
              key: ValueKey(tid),
              title: row['name'] ?? 'TID $tid',
              subtitle:
                  '${row['name'] == null ? '' : 'TID $tid · '}${row['state']} · ${l.perfCalls} ${calls.length}',
              detail: _cpu(row['cpu']),
              icon: Icons.lan_outlined,
              body: () => Column(
                children: [
                  _Line('CPU · Σ', _duration(row['cpuUs'])),
                  if (calls.isNotEmpty)
                    _PagedRows(
                      count: calls.length,
                      builder: (i) => _CallRow(
                        key: ValueKey(calls[i]['id']),
                        call: calls[i],
                        byId: index,
                        origin: report['startedMs'],
                      ),
                    ),
                ],
              ),
            );
          },
        ),
      ],
    );
  }
}

class _Search extends StatelessWidget {
  const _Search({required this.onChanged});
  final ValueChanged<String> onChanged;

  /// Shares the same search treatment between the threads and calls tabs.
  @override
  Widget build(BuildContext context) => TextField(
    onChanged: (v) => onChanged(v.trim().toLowerCase()),
    style: Theme.of(context).textTheme.bodySmall,
    decoration: InputDecoration(
      prefixIcon: const Icon(Icons.search, size: 18),
      hintText: context.l10n.perfFilter,
      hintStyle: Theme.of(context).textTheme.bodySmall?.copyWith(
        color: Theme.of(context).colorScheme.onSurfaceVariant,
      ),
      isDense: true,
      filled: true,
      fillColor: SettingsSatinPalette.of(Theme.of(context)).trackFill,
      border: OutlineInputBorder(
        borderRadius: BorderRadius.circular(10),
        borderSide: BorderSide.none,
      ),
    ),
  );
}

class _PagedRows extends StatefulWidget {
  const _PagedRows({required this.count, required this.builder});
  final int count;
  final Widget Function(int) builder;

  /// Defers building long histories until the next group is requested.
  @override
  State<_PagedRows> createState() => _PagedRowsState();
}

class _PagedRowsState extends State<_PagedRows> {
  int _limit = 20;

  /// Bounds the number of live expandable controls during sampling.
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (widget.count == 0) _caption(context, context.l10n.perfEmpty),
      for (var i = 0; i < math.min(_limit, widget.count); i++)
        widget.builder(i),
      if (widget.count > _limit)
        TextButton.icon(
          icon: const Icon(Icons.expand_more),
          label: Text(
            '${context.l10n.commonExpand} · $_limit / ${widget.count}',
          ),
          onPressed: () => setState(() => _limit += 20),
        ),
    ],
  );
}

class _Timeline extends StatelessWidget {
  const _Timeline({required this.report});
  final ProfileRow report;

  /// Merges markers, visibility transitions and actual heartbeats, leaving suspend gaps visible.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final samples = profileRows(report, 'samples');
    final marks = (report['marks'] as List).cast<int>();
    final entries = <(int, Widget)>[];
    for (final (i, ms) in marks.indexed) {
      entries.add((
        ms,
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 6),
          child: Row(
            children: [
              Icon(
                Icons.flag_rounded,
                size: 16,
                color: Theme.of(context).colorScheme.primary,
              ),
              const SizedBox(width: 8),
              Expanded(child: _Line(_time(ms), '${l.perfMark} ${i + 1}')),
            ],
          ),
        ),
      ));
    }
    for (final event in profileRows(report, 'lifecycle')) {
      final ms = event['atMs'] as int;
      entries.add((ms, _Line(_time(ms), _eventName(l, event['name']))));
    }
    for (final (i, sample) in samples.indexed) {
      final ms = sample['atMs'] as int;
      final gap = i == 0 ? 0 : ms - (samples[i - 1]['atMs'] as int);
      final pause = gap > 2500;
      final hot = profileRows(sample, 'hotThreads');
      entries.add((
        ms,
        _Disclosure(
          key: ValueKey('sample-$ms-$i'),
          title: _time(ms),
          detail: _cpu(sample['cpu']),
          icon: pause ? Icons.timer_off_outlined : Icons.monitor_heart_outlined,
          alert: pause,
          subtitle: [
            if (sample['visible'] != null)
              sample['visible'] == true ? l.perfForeground : l.perfBackground,
            if (pause) '${l.perfGap} ${_duration(gap * 1000)}',
            _memory(sample['rssBytes'] ?? sample['wasmBytes']),
          ].join(' · '),
          body: () => Column(
            children: [
              _Line('CPU · Σ', _duration(sample['cpuUs'])),
              if (i > 0) _Line(l.perfGap, _duration(gap * 1000)),
              if (sample['threadCount'] != null)
                _Line(l.perfThreads, '${sample['threadCount']}'),
              for (final t in hot)
                _Line(
                  t['name'] ?? 'TID ${t['tid']}',
                  '${t['state']} · ${_cpu(t['cpu'])}',
                ),
              if (sample['error'] != null) Text(sample['error']),
            ],
          ),
        ),
      ));
    }
    entries.sort((a, b) => b.$1.compareTo(a.$1));
    return Column(
      children: [
        _LifetimeCard(report: report),
        SatinSectionCard(
          title: l.perfTimeline,
          icon: Icons.timeline,
          children: [
            _PagedRows(count: entries.length, builder: (i) => entries[i].$2),
          ],
        ),
      ],
    );
  }
}
