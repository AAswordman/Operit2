// ignore_for_file: file_names
part of 'MossWelcome.dart';

typedef _Press = MossPress;

enum _Surface { glass, group, selected, track, primary, disabled, avatar }

class _Panel extends StatelessWidget {
  const _Panel(this.surface, {required this.child});
  final _Surface surface;
  final Widget child;

  @override
  Widget build(BuildContext context) => CustomPaint(
    painter: _PanelPaint(
      surface,
      Theme.of(context).brightness == Brightness.dark,
    ),
    child: child,
  );
}

class _PanelPaint extends CustomPainter {
  const _PanelPaint(this.kind, this.dark);
  final _Surface kind;
  final bool dark;

  @override
  void paint(Canvas canvas, Size size) {
    final rect = Offset.zero & size;
    final shape = RRect.fromRectAndRadius(
      rect.deflate(.5),
      Radius.circular(kind == _Surface.group ? 25 : size.shortestSide / 2),
    );
    final primary = kind == _Surface.primary;
    final clear = kind == _Surface.avatar;
    final selected = kind == _Surface.selected;
    final base = switch (kind) {
      _Surface.primary => const Color(0xff176fea),
      _Surface.selected =>
        dark ? const Color(0xff3b4049) : const Color(0xffe1eeff),
      _Surface.track || _Surface.disabled =>
        dark ? const Color(0xff202329) : const Color(0xffe4e9f1),
      _Surface.avatar =>
        dark ? const Color(0x112c8ce8) : const Color(0x36ffffff),
      _ => dark ? const Color(0xff202329) : const Color(0xfaffffff),
    };
    if (kind != _Surface.track && kind != _Surface.disabled) {
      canvas.drawRRect(
        shape.shift(Offset(0, primary ? 5 : 3)),
        Paint()
          ..color = primary ? const Color(0x351567ee) : const Color(0x0c183158)
          ..maskFilter = MaskFilter.blur(BlurStyle.normal, primary ? 11 : 6),
      );
    }
    canvas.drawRRect(
      shape,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            primary
                ? const Color(0xff358fff)
                : Color.alphaBlend(
                    Colors.white.withValues(alpha: clear ? .08 : .035),
                    base,
                  ),
            base,
          ],
        ).createShader(rect),
    );
    if (kind == _Surface.track || kind == _Surface.disabled) return;
    canvas.drawRRect(
      shape,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..shader = LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: [
            selected && !dark
                ? const Color(0x97529eff)
                : Colors.white.withValues(alpha: dark || primary ? .22 : .85),
            selected && !dark
                ? const Color(0x774a98ff)
                : (dark ? const Color(0x12ffffff) : const Color(0x15134a85)),
          ],
        ).createShader(rect),
    );
  }

  @override
  bool shouldRepaint(_PanelPaint old) => kind != old.kind || dark != old.dark;
}

/// All marks share a 24-unit grid, round joins and a 1.8-unit stroke.
enum _Mark {
  chat,
  devices,
  memory,
  clock,
  globe,
  file,
  arrow,
  menu,
  back,
  refresh,
  on,
  off,
}

class _Glyph extends StatelessWidget {
  const _Glyph(this.mark, this.color, [this.side = 20]);
  final _Mark mark;
  final Color color;
  final double side;
  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: side,
    child: CustomPaint(painter: _GlyphPaint(mark, color)),
  );
}

class _GlyphPaint extends CustomPainter {
  const _GlyphPaint(this.mark, this.color);
  final _Mark mark;
  final Color color;

  @override
  void paint(Canvas c, Size size) {
    c.scale(size.width / 24);
    final line = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.8
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    final fill = Paint()..color = color;
    void box(double x, double y, double w, double h, double radius) =>
        c.drawRRect(
          RRect.fromRectAndRadius(
            Rect.fromLTWH(x, y, w, h),
            Radius.circular(radius),
          ),
          line,
        );
    void path(Path p) => c.drawPath(p, line);
    const center = Offset(12, 12);
    switch (mark) {
      case _Mark.chat:
        path(
          Path()
            ..moveTo(6, 17)
            ..cubicTo(-2, 10, 5, 3, 12, 3)
            ..cubicTo(25, 3, 25, 19, 12, 19)
            ..lineTo(10, 19)
            ..lineTo(5, 21)
            ..close(),
        );
        for (final x in [8.0, 12.0, 16.0]) {
          c.drawCircle(Offset(x, 11), 1.1, fill);
        }
      case _Mark.devices:
        path(
          Path()
            ..moveTo(11, 16)
            ..lineTo(4, 16)
            ..quadraticBezierTo(2, 16, 2, 14)
            ..lineTo(2, 6)
            ..quadraticBezierTo(2, 4, 4, 4)
            ..lineTo(17, 4)
            ..quadraticBezierTo(19, 4, 19, 6)
            ..lineTo(19, 7)
            ..moveTo(9, 16)
            ..lineTo(9, 20)
            ..moveTo(6, 20)
            ..lineTo(11, 20),
        );
        box(14, 9, 8, 12, 2);
        c.drawCircle(const Offset(18, 18.2), .8, fill);
      case _Mark.memory:
        path(
          Path()
            ..moveTo(12, 21)
            ..cubicTo(10, 19, 2, 14, 2, 9)
            ..cubicTo(2, 3, 9, 1, 12, 7)
            ..cubicTo(15, 1, 22, 3, 22, 9)
            ..cubicTo(22, 14, 14, 19, 12, 21)
            ..close(),
        );
      case _Mark.clock:
        c.drawCircle(center, 9, line);
        path(
          Path()
            ..moveTo(12, 6.5)
            ..lineTo(12, 12)
            ..lineTo(16, 14.5),
        );
      case _Mark.globe:
        c.drawCircle(center, 9, line);
        c.drawOval(const Rect.fromLTWH(8, 3, 8, 18), line);
        c.drawLine(const Offset(3, 12), const Offset(21, 12), line);
      case _Mark.file:
        path(
          Path()
            ..moveTo(5, 21)
            ..lineTo(5, 3)
            ..lineTo(13, 3)
            ..lineTo(19, 9)
            ..lineTo(19, 21)
            ..close()
            ..moveTo(13, 3)
            ..lineTo(13, 9)
            ..lineTo(19, 9)
            ..moveTo(9, 13)
            ..lineTo(15, 13)
            ..moveTo(9, 17)
            ..lineTo(13, 17),
        );
      case _Mark.arrow:
        path(
          Path()
            ..moveTo(4, 12)
            ..lineTo(20, 12)
            ..moveTo(13, 5)
            ..lineTo(20, 12)
            ..lineTo(13, 19),
        );
      case _Mark.menu:
        path(
          Path()
            ..moveTo(4, 8)
            ..lineTo(20, 8)
            ..moveTo(4, 16)
            ..lineTo(15, 16),
        );
      case _Mark.back:
        path(
          Path()
            ..moveTo(15, 5)
            ..lineTo(8, 12)
            ..lineTo(15, 19),
        );
      case _Mark.refresh:
        c.drawArc(const Rect.fromLTWH(4, 4, 16, 16), .4, 5.2, false, line);
        path(
          Path()
            ..moveTo(19, 3)
            ..lineTo(19, 8)
            ..lineTo(14, 8),
        );
      case _Mark.on:
        c.drawCircle(center, 10, fill);
        line
          ..color = Colors.white
          ..strokeWidth = 2.2;
        path(
          Path()
            ..moveTo(7, 12)
            ..lineTo(10.5, 15.5)
            ..lineTo(17, 8.5),
        );
      case _Mark.off:
        c.drawCircle(center, 9.1, line);
    }
  }

  @override
  bool shouldRepaint(_GlyphPaint old) => color != old.color || mark != old.mark;
}
