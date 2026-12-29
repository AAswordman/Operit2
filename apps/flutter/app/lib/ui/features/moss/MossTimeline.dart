// ignore_for_file: file_names
import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'MossMemoryControls.dart';

const mossMint = Color(0xff93e4d3);
const mossSky = Color(0xffa7ccff);
const mossGold = MemoryInk.brass;
const mossRose = Color(0xffffb4a4);
const mossLilac = Color(0xffd1bbff);
const mossMuted = Color(0xffabc1d9);
const mossWhite = Color(0xfff0f6ff);

ThemeData mossNightTheme(BuildContext context) {
  final base = Theme.of(context);
  const scheme = ColorScheme.dark(
    primary: mossGold,
    onPrimary: MemoryInk.shadow,
    secondary: mossMint,
    surface: Color(0xff112438),
    onSurface: mossWhite,
    onSurfaceVariant: mossMuted,
    outline: Color(0xff5b758f),
    error: mossRose,
  );
  return base.copyWith(
    colorScheme: scheme,
    scaffoldBackgroundColor: const Color(0xff081626),
    textTheme: base.textTheme.apply(
      bodyColor: mossWhite,
      displayColor: mossWhite,
    ),
    iconTheme: const IconThemeData(color: mossMuted),
    dividerColor: const Color(0x26c3deff),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: const Color(0x77061525),
      contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 15),
      labelStyle: const TextStyle(color: mossMuted),
      hintStyle: const TextStyle(color: mossMuted),
      enabledBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(16),
        borderSide: const BorderSide(color: Color(0x40bfdeff)),
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: BorderRadius.circular(16),
        borderSide: const BorderSide(color: mossGold),
      ),
      border: OutlineInputBorder(borderRadius: BorderRadius.circular(16)),
    ),
    dialogTheme: base.dialogTheme.copyWith(
      backgroundColor: scheme.surface,
      surfaceTintColor: Colors.transparent,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(26),
        side: const BorderSide(color: Color(0x40aacdea)),
      ),
    ),
    filledButtonTheme: FilledButtonThemeData(
      style: FilledButton.styleFrom(
        backgroundColor: mossGold,
        foregroundColor: MemoryInk.shadow,
        padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 12),
      ),
    ),
    textButtonTheme: TextButtonThemeData(
      style: TextButton.styleFrom(foregroundColor: mossSky),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(
      style: OutlinedButton.styleFrom(
        foregroundColor: mossWhite,
        side: const BorderSide(color: Color(0x44b4cee8)),
      ),
    ),
  );
}

String mossClock(int stamp) {
  final t = DateTime.fromMillisecondsSinceEpoch(stamp);
  return '${t.hour.toString().padLeft(2, '0')}:${t.minute.toString().padLeft(2, '0')}';
}

String mossDay(BuildContext context, int stamp) {
  final date = DateTime.fromMillisecondsSinceEpoch(stamp);
  final today = DateUtils.dateOnly(DateTime.now());
  final l = MaterialLocalizations.of(context);
  if (DateUtils.isSameDay(date, today)) return l.currentDateLabel;
  if (Localizations.localeOf(context).languageCode == 'zh') {
    if (DateUtils.isSameDay(date, DateUtils.addDaysToDate(today, -1))) {
      return '昨天';
    }
    return '${date.year == today.year ? '' : '${date.year}年'}${date.month}月${date.day}日';
  }
  return date.year == today.year
      ? l.formatMediumDate(date)
      : l.formatShortDate(date);
}

class MossTimelinePage extends StatelessWidget {
  const MossTimelinePage({
    super.key,
    required this.bar,
    required this.body,
    this.busy = false,
    this.maxWidth = 1040,
  });
  final Widget bar, body;
  final bool busy;
  final double maxWidth;
  @override
  Widget build(BuildContext context) => Theme(
    data: mossNightTheme(context),
    child: Scaffold(
      body: MemoryLandscape(
        scenic: true,
        child: SafeArea(
          top: false,
          child: Column(
            children: [
              bar,
              SizedBox(height: 2, child: busy ? const MemoryProgress() : null),
              Expanded(
                child: Align(
                  alignment: Alignment.topCenter,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(maxWidth: maxWidth),
                    child: Padding(
                      padding: EdgeInsets.symmetric(
                        horizontal: MediaQuery.sizeOf(context).width < 600
                            ? 12
                            : 26,
                      ),
                      child: body,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    ),
  );
}

class MossTimelineHeader extends StatelessWidget {
  const MossTimelineHeader({
    super.key,
    required this.title,
    required this.subtitle,
    required this.filters,
    this.results = false,
    this.accessory,
  });
  final String title, subtitle;
  final Widget filters;
  final Widget? accessory;
  final bool results;
  @override
  Widget build(BuildContext context) {
    final tint = results ? mossMint : mossGold;
    final narrow = MediaQuery.sizeOf(context).width < 500;
    return Container(
      margin: const EdgeInsets.only(top: 8, bottom: 20),
      clipBehavior: Clip.antiAlias,
      decoration: MemoryInk.shell(radius: 26),
      child: CustomPaint(
        painter: _SkyChart(results, tint),
        child: Padding(
          padding: EdgeInsets.fromLTRB(
            narrow ? 14 : 24,
            narrow ? 15 : 22,
            narrow ? 10 : 16,
            narrow ? 9 : 14,
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: EdgeInsetsDirectional.only(end: narrow ? 70 : 140),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      title,
                      style: TextStyle(
                        color: mossWhite,
                        fontSize: narrow ? 20 : 26,
                        fontWeight: FontWeight.w700,
                        height: 1.3,
                      ),
                    ),
                    const SizedBox(height: 7),
                    Text(
                      subtitle,
                      style: TextStyle(
                        color: tint,
                        fontSize: narrow ? 12 : 13,
                        height: 1.55,
                        fontWeight: FontWeight.w500,
                      ),
                    ),
                  ],
                ),
              ),
              SizedBox(height: narrow ? 8 : 16),
              filters,
              ?accessory,
            ],
          ),
        ),
      ),
    );
  }
}

/// A clock face and a small stack of illuminated sheets share the same sky.
class _SkyChart extends CustomPainter {
  const _SkyChart(this.results, this.tint);
  final bool results;
  final Color tint;
  @override
  void paint(Canvas c, Size size) {
    final s = math.min(1.0, size.width / 525);
    c.translate(size.width - 117 * s, 78 * s + 8);
    c.scale(s);
    final pen = Paint()
      ..strokeWidth = 1.1
      ..strokeCap = StrokeCap.round;
    void haze(Offset p, double radius, double opacity) {
      c.drawCircle(
        p,
        radius,
        Paint()
          ..shader = RadialGradient(
            colors: [
              tint.withValues(alpha: opacity),
              tint.withValues(alpha: 0),
            ],
          ).createShader(Rect.fromCircle(center: p, radius: radius)),
      );
    }

    haze(Offset.zero, 222, .18);
    pen.style = PaintingStyle.stroke;
    for (int i = 0; i < 4; i++) {
      pen.color = tint.withValues(alpha: .11 - i * .018);
      c.drawCircle(Offset.zero, 80 + i * 23, pen);
    }
    final rng = math.Random(27);
    for (int i = 0; i < 44; i++) {
      final p = Offset(
        rng.nextDouble() * 470 - 360,
        rng.nextDouble() * 180 - 90,
      );
      if (p.distance < 62) continue;
      c.drawCircle(
        p,
        rng.nextDouble() * 1.15 + .25,
        Paint()..color = tint.withValues(alpha: rng.nextDouble() * .5),
      );
    }
    c.save();
    c.rotate(-.34);
    pen.color = tint.withValues(alpha: .24);
    c.drawOval(
      Rect.fromCenter(center: Offset.zero, width: 415, height: 85),
      pen,
    );
    c.restore();
    for (final p in const [
      Offset(73, -30),
      Offset(-104, 68),
      Offset(-67, -62),
    ]) {
      haze(p, 16, .65);
      c.drawCircle(p, 2, Paint()..color = mossWhite);
      pen.color = tint;
      c.drawLine(p.translate(-6, 0), p.translate(6, 0), pen);
      c.drawLine(p.translate(0, -6), p.translate(0, 6), pen);
    }
    haze(Offset.zero, 85, .27);
    if (results) {
      c.save();
      c.rotate(-.21);
      for (int i = 2; i >= 0; i--) {
        final o = Offset(i * -10.0, i * 10.0 - 10);
        final rect = Rect.fromCenter(center: o, width: 100, height: 72);
        final shape = RRect.fromRectAndRadius(rect, const Radius.circular(11));
        c.drawRRect(
          shape,
          Paint()
            ..shader = LinearGradient(
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
              colors: [
                i == 0 ? tint : const Color(0xff497e8c),
                const Color(0xe6183959),
              ],
            ).createShader(rect),
        );
        pen.color = tint.withValues(alpha: .93 - i * .2);
        c.drawRRect(shape, pen);
        if (i == 0) {
          final ridge = Path()
            ..moveTo(-44, 17)
            ..lineTo(-15, -15)
            ..lineTo(2, 2)
            ..lineTo(18, -23)
            ..lineTo(45, 17)
            ..close();
          c.drawPath(ridge, Paint()..color = const Color(0x6afffff2));
          c.drawCircle(
            const Offset(-26, -28),
            7,
            Paint()..color = const Color(0xffffebbd),
          );
        }
      }
      c.restore();
    } else {
      c.drawCircle(Offset.zero, 56, Paint()..color = const Color(0xb313273b));
      pen.color = tint;
      c.drawCircle(Offset.zero, 56, pen);
      for (int i = 0; i < 60; i++) {
        c.rotate(math.pi / 30);
        pen.color = tint.withValues(alpha: i % 5 == 0 ? .94 : .48);
        c.drawLine(
          const Offset(0, -51),
          Offset(0, i % 5 == 0 ? -44 : -48),
          pen,
        );
      }
      pen
        ..color = tint
        ..strokeWidth = 3;
      c.drawLine(const Offset(-21, -18), Offset.zero, pen);
      c.drawLine(Offset.zero, const Offset(32, -25), pen);
      c.drawCircle(Offset.zero, 4, Paint()..color = mossWhite);
      haze(Offset.zero, 22, .55);
    }
  }

  @override
  bool shouldRepaint(_SkyChart old) =>
      old.results != results || old.tint != tint;
}

class MossTimelineEntry extends StatelessWidget {
  const MossTimelineEntry({
    super.key,
    required this.stamp,
    required this.first,
    required this.last,
    required this.color,
    required this.child,
  });
  final int? stamp;
  final bool first, last;
  final Color color;
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final wide =
        MediaQuery.sizeOf(context).width >= 704 &&
        MediaQuery.textScalerOf(context).scale(14) < 19;
    final x = wide ? 94.0 : 8.0;
    final at = stamp;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (first && at != null)
          Padding(
            padding: EdgeInsets.only(left: wide ? 0 : 4, top: 9, bottom: 14),
            child: Row(
              children: [
                Text(
                  mossDay(context, at),
                  style: const TextStyle(
                    color: mossWhite,
                    fontWeight: FontWeight.w600,
                    fontSize: 16,
                  ),
                ),
                const SizedBox(width: 14),
                const Expanded(
                  child: Divider(height: 1, color: Color(0x30a7c8e4)),
                ),
              ],
            ),
          ),
        Stack(
          children: [
            Positioned(
              left: x,
              top: first ? 26 : 0,
              bottom: 0,
              width: 1,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  gradient: LinearGradient(
                    begin: Alignment.topCenter,
                    end: Alignment.bottomCenter,
                    colors: [
                      color.withValues(alpha: .54),
                      color.withValues(alpha: last ? 0 : .2),
                    ],
                  ),
                ),
              ),
            ),
            Positioned(
              left: x - 5.5,
              top: 21,
              child: Container(
                width: 12,
                height: 12,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: const Color(0xff13283e),
                  border: Border.all(color: color, width: 2.5),
                  boxShadow: [
                    BoxShadow(
                      color: color.withValues(alpha: .4),
                      blurRadius: 11,
                    ),
                  ],
                ),
              ),
            ),
            if (wide && at != null)
              Positioned(
                left: 0,
                top: 15,
                child: Text(
                  mossClock(at),
                  style: const TextStyle(
                    fontSize: 16,
                    fontWeight: FontWeight.w600,
                    color: mossMuted,
                    fontFeatures: [FontFeature.tabularFigures()],
                  ),
                ),
              ),
            Padding(
              padding: EdgeInsets.only(left: x + (wide ? 26 : 16), bottom: 16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (!wide && at != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 15, bottom: 9),
                      child: Text(
                        mossClock(at),
                        style: TextStyle(
                          color: color,
                          fontSize: 14,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                  child,
                ],
              ),
            ),
          ],
        ),
      ],
    );
  }
}

class MossTag extends StatelessWidget {
  const MossTag(this.text, this.color, {super.key, this.icon});
  final String text;
  final Color color;
  final IconData? icon;
  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
    decoration: BoxDecoration(
      borderRadius: BorderRadius.circular(22),
      color: color.withValues(alpha: .095),
      border: Border.all(color: color.withValues(alpha: .24)),
    ),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (icon != null) ...[
          Icon(icon, color: color, size: 15),
          const SizedBox(width: 6),
        ],
        Flexible(
          child: Text(
            text,
            style: TextStyle(
              color: color,
              fontSize: 12,
              height: 1.35,
              fontWeight: FontWeight.w600,
            ),
          ),
        ),
      ],
    ),
  );
}

BoxDecoration mossPlate(Color tint) => BoxDecoration(
  borderRadius: BorderRadius.circular(23),
  border: Border.all(color: tint.withValues(alpha: .25)),
  gradient: LinearGradient(
    begin: Alignment.topLeft,
    end: Alignment.bottomRight,
    colors: [
      Color.alphaBlend(tint.withValues(alpha: .10), const Color(0xff152940)),
      const Color(0xf011243a),
      const Color(0xf00c1e32),
    ],
  ),
  boxShadow: const [
    BoxShadow(blurRadius: 16, offset: Offset(0, 5), color: Color(0x24040c17)),
  ],
);
