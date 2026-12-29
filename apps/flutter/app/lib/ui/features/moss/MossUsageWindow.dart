// ignore_for_file: file_names
part of 'MossUsagePanel.dart';

class _WindowOverview extends StatelessWidget {
  const _WindowOverview(this.snapshot, this.onRequests);
  final MossUsageSnapshot snapshot;
  final VoidCallback onRequests;

  @override
  Widget build(BuildContext context) {
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final window = snapshot.window;
    final parts = window?.summary.breakdown;
    final turn = snapshot.lastClosedTurn;
    final rate = turn?.counts.hitRate;
    final short = _shortDesktop(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _Capacity(snapshot),
        const SizedBox(height: 12),
        _Section(
          title: t('窗口构成', 'Window composition', 'Composition de la fenêtre'),
          icon: Icons.layers_outlined,
          tint: mossSky,
          child: parts == null
              ? Text(
                  t(
                    '当前快照没有分项估算。',
                    'No breakdown for this snapshot.',
                    'Aucune répartition pour cet instantané.',
                  ),
                  style: _caption,
                )
              : _Composition(parts),
        ),
        const SizedBox(height: 12),
        MossPress(
          key: const ValueKey('moss-usage-open-requests'),
          onTap: onRequests,
          child: Container(
            padding: EdgeInsets.symmetric(
              horizontal: 16,
              vertical: short ? 9 : 14,
            ),
            decoration: mossPlate(mossMint),
            child: Row(
              children: [
                const Icon(Icons.bolt_rounded, size: 21, color: mossMint),
                const SizedBox(width: 9),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        t(
                          '上轮缓存命中',
                          'Last turn cache hits',
                          'Cache du dernier tour',
                        ),
                        style: _label,
                      ),
                      const SizedBox(height: 3),
                      Text(
                        t(
                          '查看请求、耗时与压缩',
                          'View requests, timing and compaction',
                          'Requêtes, durées et compression',
                        ),
                        style: _caption,
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 4),
                Text(
                  rate == null ? '—' : _percent(rate),
                  style: _digits.copyWith(color: mossMint, fontSize: 17),
                ),
                const Icon(
                  Icons.chevron_right_rounded,
                  size: 20,
                  color: mossMuted,
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

bool _shortDesktop(BuildContext context) {
  final size = MediaQuery.sizeOf(context);
  return size.width >= 600 && size.height < 820;
}

class _Capacity extends StatelessWidget {
  const _Capacity(this.snapshot);
  final MossUsageSnapshot snapshot;

  @override
  Widget build(BuildContext context) {
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final window = snapshot.window;
    final fraction = window?.fraction;
    final model = snapshot.binding?.modelId;
    final alert = fraction != null && fraction >= 1;
    final tint = alert ? mossRose : mossGold;
    final scale = MediaQuery.textScalerOf(context).scale(13) / 13;
    final short = _shortDesktop(context);
    return Container(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(24),
        border: Border.all(color: tint.withValues(alpha: .26)),
        gradient: const LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [Color(0xff234562), Color(0xff11273f), Color(0xff132034)],
        ),
      ),
      child: LayoutBuilder(
        builder: (context, box) {
          final stacked = box.maxWidth < 270 * scale;
          final spacious = box.maxWidth >= 500;
          final diameter = stacked
              ? 158.0
              : spacious
              ? short
                    ? 144.0
                    : 190.0
              : (box.maxWidth * .4).clamp(108.0, 146.0);
          final dial = SizedBox.square(
            dimension: diameter,
            child: RepaintBoundary(
              child: CustomPaint(
                painter: _Orbit(fraction, tint),
                child: Center(
                  child: SizedBox(
                    width: diameter * .66,
                    height: diameter * .48,
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(
                            fraction == null ? '—' : _percent(fraction),
                            style: _digits.copyWith(
                              fontSize: spacious ? 31 : 24,
                              letterSpacing: -.8,
                              height: 1.2,
                              color: tint,
                            ),
                          ),
                          const SizedBox(height: 3),
                          Text(
                            t('预计占用', 'Est. used', 'Utilisation est.'),
                            style: _caption,
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          );
          final details = Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: stacked
                ? CrossAxisAlignment.center
                : CrossAxisAlignment.start,
            children: [
              Text(
                t('预计剩余', 'Estimated free', 'Reste estimé'),
                style: _caption,
              ),
              Wrap(
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 6,
                children: [
                  Text(
                    _number(window?.remaining),
                    style: _digits.copyWith(
                      fontSize: spacious ? 33 : 23,
                      letterSpacing: -.65,
                      height: 1.3,
                    ),
                  ),
                  const Text('tokens', style: _caption),
                ],
              ),
              const SizedBox(height: 6),
              Text(
                t('已用 / 上限', 'Used / limit', 'Utilisé / limite'),
                style: _caption,
              ),
              Text(
                '${_number(window?.estimate)} / ${_number(window?.limit)}',
                style: _digits.copyWith(fontSize: spacious ? 16 : 13),
              ),
              if (window == null)
                Text(_unavailable(context), style: _caption)
              else if (alert || fraction == null)
                Text(
                  alert
                      ? t('已达到模型上限', 'At or above the limit', 'Limite atteinte')
                      : t(
                          '容量信息不完整',
                          'Incomplete capacity data',
                          'Capacité incomplète',
                        ),
                  style: _caption.copyWith(color: tint),
                ),
            ],
          );
          return Column(
            children: [
              ClipRRect(
                borderRadius: const BorderRadius.vertical(
                  top: Radius.circular(23),
                ),
                child: CustomPaint(
                  painter: const _Horizon(),
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(
                      10,
                      stacked || short ? 6 : 12,
                      12,
                      short ? 5 : 10,
                    ),
                    child: stacked
                        ? SizedBox(
                            width: double.infinity,
                            child: Column(children: [dial, details]),
                          )
                        : Row(
                            children: [
                              if (spacious) const SizedBox(width: 18),
                              dial,
                              SizedBox(width: spacious ? 32 : 8),
                              Expanded(child: details),
                            ],
                          ),
                  ),
                ),
              ),
              const ColoredBox(
                color: Color(0x20cee5ff),
                child: SizedBox(height: 1, width: double.infinity),
              ),
              Container(
                width: double.infinity,
                padding: const EdgeInsets.fromLTRB(16, 10, 16, 13),
                decoration: const BoxDecoration(
                  color: Color(0x3c071523),
                  borderRadius: BorderRadius.vertical(
                    bottom: Radius.circular(23),
                  ),
                ),
                child: Wrap(
                  spacing: 18,
                  runSpacing: 5,
                  children: [
                    _Source(
                      Icons.memory_rounded,
                      t('模型', 'Model', 'Modèle'),
                      model == null || model.isEmpty ? '—' : model,
                    ),
                    _Source(
                      Icons.route_outlined,
                      t('路由', 'Route', 'Route'),
                      _node(context, snapshot, snapshot.route?.activeNodeId),
                    ),
                  ],
                ),
              ),
            ],
          );
        },
      ),
    );
  }
}

class _Source extends StatelessWidget {
  const _Source(this.icon, this.label, this.value);
  final IconData icon;
  final String label, value;
  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      Icon(icon, color: mossSky, size: 16),
      const SizedBox(width: 6),
      Flexible(
        child: Text.rich(
          TextSpan(
            children: [
              TextSpan(text: '$label  '),
              TextSpan(
                text: value,
                style: const TextStyle(color: mossWhite),
              ),
            ],
          ),
          style: _caption,
        ),
      ),
    ],
  );
}

/// A fixed landscape on the edge of the gauge, separate from its data marks.
class _Horizon extends CustomPainter {
  const _Horizon();

  @override
  void paint(Canvas c, Size size) {
    final w = size.width;
    final h = size.height;
    final area = Offset.zero & size;
    final sky = Paint()
      ..shader = const RadialGradient(
        center: Alignment(.9, .46),
        radius: .78,
        colors: [Color(0x554da2c6), Color(0x08285682), Color(0x00285682)],
      ).createShader(area);
    c.drawRect(area, sky);
    final pen = Paint();
    final stars = math.Random(83);
    for (int i = 0; i < 48; i++) {
      final p = Offset(w * stars.nextDouble(), h * .82 * stars.nextDouble());
      final bright = p.dx >= w * .77 || p.dy < 12;
      c.drawCircle(
        p,
        bright ? .95 : .55,
        pen..color = mossSky.withValues(alpha: bright ? .54 : .21),
      );
    }
    if (w > 570) {
      final points = [
        Offset(w - 146, h * .41),
        Offset(w - 108, h * .27),
        Offset(w - 75, h * .35),
        Offset(w - 43, h * .16),
        Offset(w - 19, h * .22),
      ];
      for (final (i, p) in points.indexed) {
        if (i > 0) {
          c.drawLine(
            points[i - 1],
            p,
            pen
              ..color = const Color(0x63bde1fb)
              ..strokeWidth = .8,
          );
        }
        c.drawCircle(p, 1.6, pen..color = mossSky);
      }
      final north = points[2];
      c.drawCircle(
        north,
        20,
        Paint()
          ..shader = const RadialGradient(
            colors: [Color(0x8ff4d290), Color(0x00f4d290)],
          ).createShader(Rect.fromCircle(center: north, radius: 20)),
      );
      c.drawPath(
        Path()
          ..moveTo(north.dx, north.dy - 9)
          ..relativeLineTo(1.6, 7.4)
          ..relativeLineTo(5.4, 1.6)
          ..relativeLineTo(-5.4, 1.6)
          ..relativeLineTo(-1.6, 7.4)
          ..relativeLineTo(-1.6, -7.4)
          ..relativeLineTo(-5.4, -1.6)
          ..relativeLineTo(5.4, -1.6)
          ..close(),
        pen..color = const Color(0xffffe8bc),
      );
    }
    // Ridgelines fade before the readout and stay shallow on a handset.
    final height = w > 465 ? 68.0 : 25.0;
    for (var layer = 0; layer < 3; layer++) {
      final path = Path()..moveTo(w, h);
      final edge = math.min(350.0, w * .72);
      final noise = math.Random(51 + layer);
      for (int i = 0; i <= 76; i++) {
        final f = i / 76;
        final silhouette =
            .93 -
            .22 * layer +
            .12 * math.sin(f * 14 + layer * 2.1) +
            .06 * math.sin(f * 37) +
            .064 * noise.nextDouble();
        path.lineTo(w - f * edge, h - height * (1 - f) * silhouette);
      }
      c.drawPath(
        path..close(),
        pen
          ..color = const [
            Color(0x405487ac),
            Color(0x85132948),
            Color(0xaf091d32),
          ][layer],
      );
    }
  }

  @override
  bool shouldRepaint(_Horizon old) => false;
}

/// One fixed scale. The light is located at the true end of the arc even for
/// tiny fractions. Unknown windows have neither a progress arc nor a marker.
class _Orbit extends CustomPainter {
  const _Orbit(this.fraction, this.tint);
  final double? fraction;
  final Color tint;

  @override
  void paint(Canvas canvas, Size size) {
    const start = math.pi * .68;
    const sweep = math.pi * 1.64;
    final center = size.center(Offset.zero);
    canvas.save();
    canvas.translate(center.dx, center.dy);
    canvas.scale(size.shortestSide / 200);
    final paint = Paint()..isAntiAlias = true;
    Offset point(double r, double a) =>
        Offset(r * math.cos(a), r * math.sin(a));
    void light(Offset at, double r, Color color) {
      final area = Rect.fromCircle(center: at, radius: r);
      canvas.drawCircle(
        at,
        r,
        Paint()
          ..shader = RadialGradient(
            colors: [color, color.withValues(alpha: 0)],
          ).createShader(area),
      );
    }

    light(Offset.zero, 100, const Color(0x433383bf));
    final globe = Rect.fromCircle(center: Offset.zero, radius: 72);
    canvas.drawCircle(
      Offset.zero,
      72,
      Paint()
        ..shader = const RadialGradient(
          center: Alignment(.24, -.45),
          radius: .84,
          colors: [
            Color(0xff142c45),
            Color(0xff0e2239),
            Color(0xff264566),
            Color(0xff6083a0),
          ],
          stops: [0, .62, .93, 1],
        ).createShader(globe),
    );
    paint.style = PaintingStyle.stroke;
    paint.strokeWidth = 1;
    canvas.drawCircle(Offset.zero, 72, paint..color = const Color(0x48afdcff));
    for (var i = 0; i <= 60; i++) {
      final a = start + sweep * i / 60;
      final major = i % 6 == 0;
      canvas.drawLine(
        point(90, a),
        point(major ? 98 : 94, a),
        paint
          ..color = major ? const Color(0xa5bce1ff) : const Color(0x4ebce1ff)
          ..strokeWidth = major ? 1.6 : .9,
      );
    }
    const ring = Rect.fromLTWH(-81, -81, 162, 162);
    paint
      ..strokeWidth = 6
      ..strokeCap = StrokeCap.round
      ..color = const Color(0x396795b7);
    canvas.drawArc(ring, start, sweep, false, paint);
    final value = fraction;
    if (value != null) {
      final length = sweep * value.clamp(0.0, 1.0);
      final end = point(81, start + length);
      canvas.drawArc(ring, start, length, false, paint..color = tint);
      light(end, 19, tint.withValues(alpha: .55));
      canvas.drawCircle(end, 5.2, Paint()..color = tint);
      canvas.drawCircle(end, 2.6, Paint()..color = const Color(0xfffffff6));
    }
    // A fine, tilted orbit, pin stars and a compass marker below the readout.
    canvas.save();
    canvas.clipPath(Path()..addOval(globe));
    canvas.drawArc(
      const Rect.fromLTWH(-93, -35, 179, 93),
      .48,
      2.3,
      false,
      paint
        ..strokeWidth = .9
        ..color = const Color(0x5682cfff),
    );
    for (var i = 0; i < 24; i++) {
      final star = point(51.0 + (i * 17) % 19, .28 + i * 2.4);
      if (star.dy.abs() >= 36) {
        canvas.drawCircle(
          star,
          i % 3 == 0 ? 1.2 : .74,
          Paint()..color = const Color(0xacbef0ff),
        );
      }
    }
    canvas.restore();
    light(const Offset(0, 84), 13, tint.withValues(alpha: .27));
    canvas.drawPath(
      Path()
        ..moveTo(0, 76)
        ..lineTo(2, 82)
        ..lineTo(7, 84)
        ..lineTo(2, 86)
        ..lineTo(0, 92)
        ..lineTo(-2, 86)
        ..lineTo(-7, 84)
        ..lineTo(-2, 82)
        ..close(),
      Paint()..color = tint,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(_Orbit old) =>
      fraction != old.fraction || tint != old.tint;
}

class _Composition extends StatelessWidget {
  const _Composition(this.parts);
  final ContextWindowBreakdown parts;

  @override
  Widget build(BuildContext context) {
    String t(String zh, String en, String fr) => _text(context, zh, en, fr);
    final items = [
      (t('工具', 'Tools', 'Outils'), parts.toolTokens, mossGold),
      (
        t('会话内容', 'Conversation', 'Conversation'),
        parts.conversationTokens,
        mossSky,
      ),
      (
        t('系统提示词', 'System prompt', 'Instructions'),
        parts.systemPromptTokens,
        mossLilac,
      ),
      (
        t('工具结果', 'Tool results', 'Résultats'),
        parts.toolResultTokens,
        mossMint,
      ),
      (t('文件', 'Files', 'Fichiers'), parts.fileTokens, mossRose),
    ]..sort((a, b) => b.$2.compareTo(a.$2));
    final total = items.fold<int>(0, (sum, item) => sum + item.$2);
    final showDistribution = total > 0 && items.every((item) => item.$2 >= 0);
    return Column(
      children: [
        if (showDistribution) ...[
          ClipRRect(
            borderRadius: BorderRadius.circular(6),
            child: SizedBox(
              height: 10,
              child: Row(
                children: [
                  for (final (_, count, color) in items)
                    if (count > 0)
                      Expanded(
                        flex: count,
                        child: ColoredBox(
                          color: color,
                          child: const SizedBox.expand(),
                        ),
                      ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 10),
        ],
        for (final (label, count, color) in items)
          Padding(
            padding: EdgeInsets.symmetric(
              vertical: _shortDesktop(context) ? 3 : 5,
            ),
            child: Row(
              children: [
                DecoratedBox(
                  decoration: BoxDecoration(
                    color: color,
                    shape: BoxShape.circle,
                  ),
                  child: const SizedBox.square(dimension: 7),
                ),
                const SizedBox(width: 9),
                Expanded(
                  child: Text(
                    label,
                    style: _caption.copyWith(color: mossWhite, fontSize: 13),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    _number(count),
                    textAlign: TextAlign.end,
                    style: _digits.copyWith(fontSize: 14),
                  ),
                ),
                if (showDistribution)
                  SizedBox(
                    width: MediaQuery.textScalerOf(
                      context,
                    ).scale(60).clamp(60.0, 100.0),
                    child: Text(
                      _percent(count / total),
                      style: _caption,
                      textAlign: TextAlign.end,
                    ),
                  ),
              ],
            ),
          ),
      ],
    );
  }
}
