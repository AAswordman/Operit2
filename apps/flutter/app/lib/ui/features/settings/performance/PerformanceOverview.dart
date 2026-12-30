// ignore_for_file: file_names
part of 'PerformancePanel.dart';

class _Overview extends StatelessWidget {
  const _Overview({required this.report});
  final ProfileRow report;

  /// Separates OS process counters, Flutter pipeline timings and nested application calls.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final frames = report['clientFrames'] as ProfileRow;
    final slow = profileRows(frames, 'slow');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Resources(report: report),
        SatinSectionCard(
          title: l.perfFrames,
          icon: Icons.animation_outlined,
          children: [
            if (frames['count'] == 0)
              _caption(context, l.perfNoFrames)
            else ...[
              _Metrics(
                values: [
                  (l.perfSlow, '${frames['over']} / ${frames['count']}'),
                  (l.perfBudget, _duration(frames['budgetUs'])),
                  ('Build ↑', _duration(frames['maxBuildUs'])),
                  ('Raster ↑', _duration(frames['maxRasterUs'])),
                ],
              ),
              const SizedBox(height: 8),
              _caption(context, l.perfSlowHint),
              if (slow.isNotEmpty)
                _Disclosure(
                  title: l.perfSlow,
                  detail: '${slow.length}',
                  icon: Icons.speed_rounded,
                  body: () => Column(
                    children: [
                      for (final frame in slow.reversed.take(20))
                        _Line(
                          _time(frame['finishUs'] ~/ 1000),
                          'Build ${_duration(frame['buildUs'])} · Raster ${_duration(frame['rasterUs'])}',
                        ),
                    ],
                  ),
                ),
            ],
          ],
        ),
        _Hotspots(
          calls: profileRows(report, 'calls').where(_isPlugin).toList(),
        ),
        _LifetimeCard(report: report),
      ],
    );
  }
}

class _Resources extends StatefulWidget {
  const _Resources({required this.report});
  final ProfileRow report;

  /// Associates a chart cursor with a specific sample timestamp.
  @override
  State<_Resources> createState() => _ResourcesState();
}

class _ResourcesState extends State<_Resources> {
  int? _at;

  /// Scrubs both series together so a spike can be correlated with a thread and UI visibility.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final theme = Theme.of(context);
    final samples = profileRows(widget.report, 'samples');
    final index = samples.indexWhere((s) => s['atMs'] == _at);
    final selected = index < 0 ? samples.length - 1 : index;
    final row = samples[selected];
    final wasm = row['wasmBytes'] != null;
    final hot = profileRows(row, 'hotThreads');
    final state = row['visible'] as bool?;
    return SatinSectionCard(
      title: l.perfResources,
      icon: Icons.insights_rounded,
      action: InkWell(
        onTap: () => setState(() => _at = null),
        child: Text(
          _time(row['atMs']),
          style: theme.textTheme.labelMedium?.copyWith(
            color: theme.colorScheme.primary,
            fontFeatures: const [FontFeature.tabularFigures()],
          ),
        ),
      ),
      children: [
        LayoutBuilder(
          builder: (context, box) {
            final width = box.maxWidth;
            final sideBySide = width >= 300;

            /// Maps pointer positions to readings on the actual elapsed time axis.
            void scrub(Offset offset) {
              final slot = sideBySide ? (width - 10) / 2 : width;
              final x = sideBySide && offset.dx > slot + 5
                  ? offset.dx - slot - 10
                  : offset.dx;
              final ms =
                  samples.first['atMs'] +
                  (samples.last['atMs'] - samples.first['atMs']) *
                      (x / slot).clamp(0, 1);
              final nearest = samples.reduce(
                (a, b) =>
                    (a['atMs'] - ms).abs() < (b['atMs'] - ms).abs() ? a : b,
              );
              setState(() => _at = nearest['atMs']);
            }

            return GestureDetector(
              onTapDown: (e) => scrub(e.localPosition),
              onHorizontalDragUpdate: (e) => scrub(e.localPosition),
              onDoubleTap: () => setState(() => _at = null),
              child: Wrap(
                spacing: 10,
                runSpacing: 8,
                children: [
                  for (final (key, name, color) in [
                    ('cpu', 'CPU', theme.colorScheme.primary),
                    (
                      wasm ? 'wasmBytes' : 'rssBytes',
                      wasm ? 'Wasm' : l.perfMemory,
                      theme.colorScheme.tertiary,
                    ),
                  ])
                    Container(
                      width: sideBySide ? (width - 10) / 2 : width,
                      padding: const EdgeInsets.fromLTRB(10, 8, 10, 6),
                      decoration: BoxDecoration(
                        color: color.withValues(alpha: 0.07),
                        border: Border.all(
                          color: color.withValues(alpha: 0.14),
                        ),
                        borderRadius: BorderRadius.circular(11),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          _caption(context, name),
                          Text(
                            key == 'cpu' ? _cpu(row[key]) : _memory(row[key]),
                            style: theme.textTheme.titleLarge?.copyWith(
                              fontWeight: FontWeight.w600,
                              color: color,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                          const SizedBox(height: 6),
                          SizedBox(
                            height: 54,
                            width: double.infinity,
                            child: CustomPaint(
                              painter: _SeriesPainter(
                                samples,
                                key,
                                color,
                                selected,
                              ),
                            ),
                          ),
                          const SizedBox(height: 3),
                          _Range(samples: samples, field: key),
                        ],
                      ),
                    ),
                ],
              ),
            );
          },
        ),
        const SizedBox(height: 8),
        if (state != null || hot.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: _caption(
              context,
              [
                if (state != null) state ? l.perfForeground : l.perfBackground,
                if (row['threadCount'] != null)
                  '${l.perfThreads} ${row['threadCount']}',
                if (hot.isNotEmpty)
                  '↑ ${hot.first['name'] ?? 'TID ${hot.first['tid']}'}  ${_cpu(hot.first['cpu'])}',
              ].join('  ·  '),
            ),
          ),
        _caption(context, l.perfRateHint),
      ],
    );
  }
}

class _Range extends StatelessWidget {
  const _Range({required this.samples, required this.field});
  final List<ProfileRow> samples;
  final String field;

  /// Prints measured extrema for the visible time range.
  @override
  Widget build(BuildContext context) {
    final values = samples.map((s) => s[field]).whereType<num>();
    if (values.isEmpty) return _caption(context, '—');
    final format = field == 'cpu' ? _cpu : _memory;
    return _caption(
      context,
      '${format(values.reduce(math.min))} – ${format(values.reduce(math.max))}',
    );
  }
}

class _SeriesPainter extends CustomPainter {
  _SeriesPainter(this.samples, this.field, this.color, this.selected);
  final List<ProfileRow> samples;
  final String field;
  final Color color;
  final int selected;

  /// Leaves breaks for missing readings and long pauses instead of drawing invented values.
  @override
  void paint(Canvas canvas, Size size) {
    final values = samples.map((s) => s[field]).whereType<num>();
    if (values.isEmpty || size.isEmpty) return;
    final low = field == 'cpu'
        ? 0.0
        : values.reduce(math.min).toDouble() * 0.98;
    final range = math.max(1.0, values.reduce(math.max) - low);
    final first = samples.first['atMs'] as int;
    final span = math.max(1, (samples.last['atMs'] as int) - first);
    final line = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.8
      ..strokeJoin = StrokeJoin.round
      ..strokeCap = StrokeCap.round;
    final fill = Paint()
      ..shader = LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [color.withValues(alpha: 0.24), color.withValues(alpha: 0.01)],
      ).createShader(Offset.zero & size);
    final tick = Paint()
      ..color = color.withValues(alpha: 0.23)
      ..strokeWidth = 1;
    final h = size.height - 6;
    final path = Path();
    Offset? cursor;
    double? startX;
    double endX = 0;

    /// Closes the translucent area below a continuous run of samples.
    void flush() {
      if (startX == null) return;
      canvas.drawPath(path, line);
      path
        ..lineTo(endX, size.height)
        ..lineTo(startX!, size.height)
        ..close();
      canvas.drawPath(path, fill);
      path.reset();
      startX = null;
    }

    for (var i = 0; i < samples.length; i++) {
      final sample = samples[i];
      final time = sample['atMs'] as int;
      final v = sample[field] as num?;
      if (v == null || (i > 0 && time - samples[i - 1]['atMs'] > 2500)) flush();
      if (v == null) continue;
      final x = (2 + (time - first) * (size.width - 4) / span).clamp(
        0.0,
        size.width,
      );
      final y = 3 + h * (1 - (v - low) / range);
      if (startX == null) {
        path.moveTo(x, y);
        startX = x;
      } else {
        path.lineTo(x, y);
      }
      endX = x;
      if (i == selected) cursor = Offset(x, y);
    }
    flush();
    if (cursor != null) {
      canvas.drawLine(
        Offset(cursor.dx, 0),
        Offset(cursor.dx, size.height),
        tick,
      );
      canvas.drawCircle(cursor, 3, Paint()..color = color);
    }
  }

  /// Repaints only when the cursor, color or underlying series changes.
  @override
  bool shouldRepaint(_SeriesPainter oldDelegate) =>
      oldDelegate.samples != samples ||
      oldDelegate.selected != selected ||
      oldDelegate.color != color ||
      oldDelegate.field != field;
}

class _LifetimeCard extends StatelessWidget {
  const _LifetimeCard({required this.report});
  final ProfileRow report;

  /// Keeps true visibility separate from transient focus and lifecycle events.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final started = report['coreStartedMs'] as int?;
    final events = profileRows(report, 'lifecycle');
    return SatinSectionCard(
      title: l.perfLifecycle,
      icon: Icons.history_rounded,
      children: [
        if (started != null)
          _Line(l.perfUptime, _elapsed(report['nowMs'] - started)),
        if (started != null)
          _Line(
            'Core',
            DateTime.fromMillisecondsSinceEpoch(started).toString(),
          ),
        if (report['lastHeartbeat'] case final ProfileRow beat) ...[
          _Line(
            l.perfLastBeat,
            DateTime.fromMillisecondsSinceEpoch(beat['atMs']).toString(),
          ),
          _caption(
            context,
            [
              if (beat['visible'] != null)
                beat['visible'] == true ? l.perfForeground : l.perfBackground,
              if (beat['pid'] != null) 'PID ${beat['pid']}',
              'CPU ${_cpu(beat['cpu'])}',
              _memory(beat['rssBytes'] ?? beat['wasmBytes']),
            ].join(' · '),
          ),
          const SizedBox(height: 6),
        ],
        for (final e in events.reversed.take(5))
          _Line(_time(e['atMs']), _eventName(l, e['name'])),
      ],
    );
  }
}

/// Distinguishes the authoritative window visibility signal from raw lifecycle names.
String _eventName(AppLocalizations l, String name) => switch (name) {
  'visible' => l.perfForeground,
  'hidden' => l.perfBackground,
  _ => name,
};
