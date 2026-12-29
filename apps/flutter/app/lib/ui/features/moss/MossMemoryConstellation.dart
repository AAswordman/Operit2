// ignore_for_file: file_names
import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'MossPress.dart';

typedef _Cluster = ({String id, String label, int count, int last});

/// Each highlighted cluster opens one real directory. Decorative stars
/// are separate from the number of confirmed memories.
class MossMemoryConstellation extends StatefulWidget {
  const MossMemoryConstellation({
    super.key,
    required this.stats,
    required this.labels,
    required this.onBrowse,
    required this.onHistory,
    required this.historyLabel,
  });
  final Map<String, ({int count, int last})> stats;
  final Map<String, String> labels;
  final ValueChanged<String> onBrowse;
  final VoidCallback onHistory;
  final String historyLabel;
  @override
  State<MossMemoryConstellation> createState() => _ConstellationState();
}

const _hues = [
  Color(0xff81e8e0),
  Color(0xffffc995),
  Color(0xffc3afff),
  Color(0xff90c7ff),
  Color(0xffffacc9),
  Color(0xffc0e69b),
];

Offset _anchor(int index, int count, double side) {
  final angle = -math.pi / 2 + index * 2 * math.pi / count;
  return Offset(
    side * (.5 + math.cos(angle) * .33),
    side * (.48 + math.sin(angle) * .33),
  );
}

class _ConstellationState extends State<MossMemoryConstellation> {
  int _page = 0;
  @override
  Widget build(BuildContext context) {
    final zh = Localizations.localeOf(context).languageCode == 'zh';
    final stars =
        <_Cluster>[
          for (final row in widget.stats.entries)
            if (row.value.count > 0 && widget.labels.containsKey(row.key))
              (
                id: row.key,
                label: widget.labels[row.key]!,
                count: row.value.count,
                last: row.value.last,
              ),
        ]..sort(
          (a, b) => a.last == b.last
              ? a.id.compareTo(b.id)
              : b.last.compareTo(a.last),
        );
    final total = stars.fold<int>(0, (sum, e) => sum + e.count);
    final pages = math.max(1, (stars.length / 6).ceil());
    final page = math.min(_page, pages - 1);
    final visible = stars.skip(page * 6).take(6).toList();
    Widget turn(int step) => MossPress(
      minimumSize: 38,
      label: step < 0
          ? MaterialLocalizations.of(context).previousPageTooltip
          : MaterialLocalizations.of(context).nextPageTooltip,
      onTap: () => setState(() => _page = (page + pages + step) % pages),
      child: Icon(
        step < 0 ? Icons.chevron_left_rounded : Icons.chevron_right_rounded,
        color: const Color(0xffbdd3dc),
        size: 21,
      ),
    );
    return Column(
      children: [
        Expanded(
          child: LayoutBuilder(
            builder: (context, box) {
              final side = math.min(box.maxWidth, box.maxHeight);
              final labelWidth = (side * .27).clamp(48.0, 116.0);
              return Center(
                child: SizedBox.square(
                  dimension: side,
                  child: Stack(
                    clipBehavior: Clip.none,
                    children: [
                      Positioned.fill(
                        child: RepaintBoundary(
                          child: TweenAnimationBuilder<double>(
                            duration: MediaQuery.disableAnimationsOf(context)
                                ? Duration.zero
                                : const Duration(milliseconds: 720),
                            curve: Curves.easeOutCubic,
                            tween: Tween(begin: 0, end: 1),
                            builder: (context, t, _) =>
                                CustomPaint(painter: _Sky(visible, t)),
                          ),
                        ),
                      ),
                      Align(
                        alignment: const Alignment(0, -.04),
                        child: MossPress(
                          key: const ValueKey('moss-sky-history'),
                          onTap: widget.onHistory,
                          label: widget.historyLabel,
                          sceneGlow: const Color(0x5562d5ff),
                          child: SizedBox.square(
                            dimension: side * .30,
                            child: FittedBox(
                              fit: BoxFit.scaleDown,
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Text(
                                    '$total',
                                    style: TextStyle(
                                      fontSize: side * .104,
                                      color: const Color(0xfff0ffff),
                                      height: 1.03,
                                      fontWeight: FontWeight.w300,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(height: 5),
                                  Text(
                                    zh ? '有效记忆' : 'Memories',
                                    style: const TextStyle(
                                      fontSize: 11,
                                      color: Color(0xffa8e3ef),
                                      letterSpacing: 1.6,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                      for (var i = 0; i < visible.length; i++)
                        Positioned(
                          left:
                              _anchor(i, visible.length, side).dx -
                              labelWidth / 2,
                          top: _anchor(i, visible.length, side).dy - 20,
                          width: labelWidth,
                          height: 64,
                          child: MossPress(
                            key: ValueKey('moss-star-${visible[i].id}'),
                            label: '${visible[i].label} · ${visible[i].count}',
                            sceneGlow: _hues[i].withValues(alpha: .26),
                            onTap: () => widget.onBrowse(visible[i].id),
                            child: Align(
                              alignment: Alignment.bottomCenter,
                              child: SizedBox(
                                height: 26,
                                child: FittedBox(
                                  fit: BoxFit.scaleDown,
                                  child: Text(
                                    '${visible[i].label}  ${visible[i].count}',
                                    style: const TextStyle(
                                      fontSize: 13,
                                      color: Color(0xfff5faff),
                                      fontWeight: FontWeight.w500,
                                      shadows: [
                                        Shadow(
                                          blurRadius: 5,
                                          color: Color(0xff001933),
                                        ),
                                      ],
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
        SizedBox(
          height: 42,
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              if (pages > 1) turn(-1),
              Flexible(
                child: MossPress(
                  label: zh ? '浏览记忆' : 'Browse memories',
                  minimumSize: 36,
                  onTap: () => widget.onBrowse(''),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    child: FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        total == 0
                            ? (zh
                                  ? '确认第一条记忆，点亮星图'
                                  : 'Confirm a memory to light up the sky')
                            : (zh
                                      ? '记忆星图  ·  ${stars.length} 个领域'
                                      : 'Memory sky  ·  ${stars.length} topics') +
                                  (pages == 1 ? '' : '   ${page + 1} / $pages'),
                        style: const TextStyle(
                          color: Color(0xffb8ccde),
                          fontSize: 12,
                          letterSpacing: .55,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
              if (pages > 1) turn(1),
            ],
          ),
        ),
      ],
    );
  }
}

class _Sky extends CustomPainter {
  const _Sky(this.stars, this.t);
  final List<_Cluster> stars;
  final double t;
  @override
  void paint(Canvas canvas, Size size) {
    final s = size.shortestSide;
    if (s <= 0) return;
    final center = Offset(s * .5, s * .48);
    final brush = Paint();
    void halo(Offset at, double radius, Color color) {
      final r = Rect.fromCircle(center: at, radius: radius);
      brush.shader = RadialGradient(
        colors: [color, color.withValues(alpha: 0)],
      ).createShader(r);
      canvas.drawCircle(at, radius, brush);
      brush.shader = null;
    }

    void line(Offset a, Offset b, Color color) {
      canvas.drawLine(
        a,
        b,
        brush
          ..color = color
          ..strokeWidth = .65,
      );
    }

    final random = math.Random(7561);
    halo(center, s * .5, const Color(0x391886ac));
    for (int i = 0; i < 255; i++) {
      final point = Offset(random.nextDouble() * s, random.nextDouble() * s);
      final radius = random.nextDouble();
      canvas.drawCircle(
        point,
        .25 + radius * radius * .66,
        brush
          ..color = const Color(
            0xffbadfff,
          ).withValues(alpha: .15 + radius * .33),
      );
    }
    final arc = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = .7;
    for (int ring = 0; ring < 4; ring++) {
      final r = s * [.187, .22, .33, .451][ring];
      canvas.drawCircle(center, r, arc..color = const Color(0x2f95cced));
      final n = ring.isEven ? 84 : 128;
      for (var j = 0; j < n; j++) {
        final a = j * 2 * math.pi / n;
        final dir = Offset(math.cos(a), math.sin(a));
        if (ring == 3 && j % 4 != 0) continue;
        final major = j % 8 == 0;
        line(
          center + dir * r,
          center + dir * (r + (major ? s * .017 : s * .006)),
          major ? const Color(0x7a8fbddd) : const Color(0x349ecfea),
        );
      }
    }
    halo(center, s * .20, const Color(0x434fd8dc));
    for (int i = 0; i < 3; i++) {
      canvas.drawArc(
        Rect.fromCircle(center: center, radius: s * (.166 + .007 * i)),
        (i + .5) * 2.095 + t * .24,
        1.24 * t,
        false,
        arc
          ..strokeWidth = 1.4
          ..color = _hues[i].withValues(alpha: .68),
      );
    }
    for (int i = 0; i < stars.length; i++) {
      final star = stars[i];
      final at = _anchor(i, stars.length, s);
      final c = _hues[i];
      final vector = at - center;
      final tangent = Offset(vector.dy, -vector.dx);
      canvas.drawPath(
        Path()
          ..moveTo(center.dx, center.dy)
          ..quadraticBezierTo(
            center.dx + vector.dx * .49 + tangent.dx * .4,
            center.dy + vector.dy * .49 + tangent.dy * .4,
            at.dx,
            at.dy,
          ),
        arc
          ..strokeWidth = .9
          ..color = c.withValues(alpha: .17 * t),
      );
      final radius =
          s * (.058 + math.min(.041, math.log(star.count + 1) * .009)) * t;
      if (radius <= 0) continue;
      halo(at, radius * 1.25, c.withValues(alpha: .32));
      final jitter = math.Random(
        star.id.codeUnits.fold<int>(17, (a, b) => a * 31 + b),
      );
      final n = math.min(20, star.count);
      var prev = at;
      for (int j = 1; j < n; j++) {
        final angle = j * 2.399 + jitter.nextDouble() * .38;
        final p =
            at +
            Offset(math.cos(angle), math.sin(angle) * .62) *
                radius *
                (.34 + .64 * jitter.nextDouble());
        if (j < 9) line(prev, p, c.withValues(alpha: .52));
        canvas.drawCircle(p, j < 6 ? 1.5 : 1, brush..color = c);
        prev = p;
      }
      final glow = s * .028 * t;
      final sparkle = Path();
      for (int k = 0; k < 8; k++) {
        final a = k * math.pi / 4;
        final p =
            at +
            Offset(math.cos(a), math.sin(a)) * (k.isEven ? glow : glow * .24);
        if (k == 0) {
          sparkle.moveTo(p.dx, p.dy);
        } else {
          sparkle.lineTo(p.dx, p.dy);
        }
      }
      canvas.drawPath(sparkle..close(), brush..color = c);
      canvas.drawCircle(at, 2.5 * t, brush..color = Colors.white);
    }
  }

  @override
  bool shouldRepaint(covariant _Sky old) => t != old.t || stars != old.stars;
}
