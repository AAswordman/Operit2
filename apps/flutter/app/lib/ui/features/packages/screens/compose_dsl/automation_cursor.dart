import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

/// A single native gesture. Only targets cross the plugin boundary, never frames.
class ComposeAutomationCursor extends StatelessWidget {
  const ComposeAutomationCursor({
    super.key,
    required this.sequence,
    this.target,
    this.end,
    this.holdMillis = 0,
    this.source,
  });

  final int sequence;
  final Offset? target, end;
  final int holdMillis;
  final Size? source;

  @override
  Widget build(BuildContext context) {
    final mac = defaultTargetPlatform == TargetPlatform.macOS;
    final density = mac ? 1.0 : View.of(context).devicePixelRatio;
    final reduced = MediaQuery.disableAnimationsOf(context);
    return IgnorePointer(
      child: LayoutBuilder(
        builder: (context, constraints) {
          final size = constraints.biggest;
          final input = source;
          Offset project(Offset p) {
            if (input == null) return p / density;
            final scale = size.width / input.width;
            // AppKit's preview crops the title bar, keeping the bottom aligned.
            return Offset(
              p.dx * scale,
              mac
                  ? size.height - (input.height - p.dy) * scale
                  : p.dy * size.height / input.height,
            );
          }

          if (target == null || size.isEmpty || !size.isFinite) {
            return const SizedBox.expand();
          }
          return _PointerMotion(
            viewport: size,
            sequence: sequence,
            target: project(target!),
            end: end == null ? null : project(end!),
            hold: holdMillis.toDouble(),
            reduced: reduced,
          );
        },
      ),
    );
  }
}

class _PointerMotion extends StatefulWidget {
  const _PointerMotion({
    required this.sequence,
    required this.viewport,
    required this.target,
    required this.end,
    required this.hold,
    required this.reduced,
  });

  final int sequence;
  final Size viewport;
  final Offset target;
  final Offset? end;
  final double hold;
  final bool reduced;

  @override
  State<_PointerMotion> createState() => _PointerMotionState();
}

double _unit(double t) => t.clamp(0.0, 1.0);
double _smooth(double t) => t * t * (3 - 2 * t);

/// Smoothstep supplies zero endpoint speeds. A decaying tangent carries
/// velocity through a mid-flight retarget without carrying the old destination.
class _Flight {
  _Flight(
    this.from,
    this.to,
    Offset velocity,
    this.end,
    this.hold,
    Size viewport,
  ) {
    final delta = to - from;
    final d = delta.distance;
    travel = d < 1 ? 0 : (80 + 12 * math.sqrt(d)).clamp(110.0, 390.0);
    final bend = math.min(62.0, d * .13);
    var bow = d < 1 ? Offset.zero : Offset(delta.dy, -delta.dx) * (bend / d);
    // The quadratic control point is twice the midpoint deviation. Bend
    // inwards near an edge so the entire curve stays inside the viewport.
    final middle = (from + to) / 2;
    final area = Offset.zero & viewport;
    if (!area.contains(middle + bow * 2)) bow = -bow;
    final control = middle + bow * 2;
    arc =
        (Offset(
              control.dx.clamp(0.0, viewport.width),
              control.dy.clamp(0.0, viewport.height),
            ) -
            middle) /
        2;
    final tangent = velocity * travel;
    carry = tangent.distance > d * 2
        ? tangent * (d * 2 / tangent.distance)
        : tangent;
  }

  final Offset from, to;
  final Offset? end;
  final double hold;
  late final double travel;
  late final Offset arc, carry;
  double get release => travel + hold;

  Offset at(double ms) {
    if (ms >= travel) {
      if (end == null || hold == 0) return end ?? to;
      return Offset.lerp(to, end, _smooth(_unit((ms - travel) / hold)))!;
    }
    final t = _unit(ms / travel);
    final u = _smooth(t);
    final rest = 1 - t;
    return Offset.lerp(from, to, u)! +
        arc * (4 * u * (1 - u)) +
        carry * (t * rest * rest * rest);
  }
}

class _PointerMotionState extends State<_PointerMotion>
    with SingleTickerProviderStateMixin {
  late final _clock = AnimationController.unbounded(vsync: this, value: 0);
  late _Flight _flight;
  // Preserve earlier ripples through rapid and repeated clicks.
  final _echoes = <(Offset, double)>[];

  @override
  void initState() {
    super.initState();
    _start(widget.target, Offset.zero);
  }

  @override
  void didUpdateWidget(_PointerMotion oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.sequence == oldWidget.sequence &&
        widget.reduced == oldWidget.reduced &&
        widget.target == oldWidget.target &&
        widget.end == oldWidget.end) {
      return;
    }
    final ms = _clock.value;
    final tip = _flight.at(ms);
    final velocity = tip - _flight.at(math.max(0, ms - 1));
    final old = _echoes
        .map((e) => (e.$1, e.$2 + ms))
        .where((e) => e.$2 < 440)
        .toList();
    _echoes
      ..clear()
      ..addAll(old);
    final age = ms - _flight.travel;
    if (age < 440 && !widget.reduced) {
      _echoes.add((_flight.to, math.max(0.0, age)));
      if (_echoes.length > 4) _echoes.removeAt(0);
    }
    _start(tip, velocity);
  }

  void _start(Offset from, Offset velocity) {
    _clock.value = 0;
    final goal = widget.end ?? widget.target;
    _flight = widget.reduced
        ? _Flight(goal, goal, Offset.zero, null, 0, widget.viewport)
        : _Flight(
            from,
            widget.target,
            velocity,
            widget.end,
            widget.hold,
            widget.viewport,
          );
    // Keep the final frame until the operation closes its surface. A resting
    // pointer needs neither a ticker nor a timer during model inference.
    if (widget.reduced) return;
    final stop = _flight.release + 450;
    _clock.animateTo(stop, duration: Duration(milliseconds: stop.ceil()));
  }

  @override
  void dispose() {
    _clock.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => RepaintBoundary(
    child: CustomPaint(
      painter: _PointerPainter(_clock, _flight, _echoes, widget.reduced),
      size: Size.infinite,
    ),
  );
}

class _PointerPainter extends CustomPainter {
  _PointerPainter(this.clock, this.flight, this.echoes, this.reduced)
    : super(repaint: clock);

  final Animation<double> clock;
  final _Flight flight;
  final List<(Offset, double)> echoes;
  final bool reduced;
  static const _blue = Color(0xFF576CFF);
  static const _mint = Color(0xFF74FFF0);

  // The white keyline extends to the hotspot. The concave shoulders and
  // translucent facet stay legible over both dark and light surfaces.
  static final _arrow = Path()
    ..moveTo(1.5, 1.5)
    ..quadraticBezierTo(2.3, .8, 3.8, 1.7)
    ..lineTo(25.4, 14.5)
    ..cubicTo(27.6, 15.9, 27.1, 18.1, 24.6, 18.5)
    ..lineTo(15.1, 19.6)
    ..quadraticBezierTo(13.9, 19.8, 13.2, 20.9)
    ..lineTo(8.8, 28.1)
    ..cubicTo(7.5, 30.3, 5.1, 29.7, 4.8, 27.2)
    ..lineTo(1.1, 3.6)
    ..quadraticBezierTo(.9, 2.1, 1.5, 1.5)
    ..close();
  static final _facet = Path()
    ..moveTo(2.7, 3.2)
    ..lineTo(13.8, 19.4)
    ..lineTo(8.2, 27.2)
    ..quadraticBezierTo(7, 29, 6.2, 27)
    ..close();
  static final _fill = const LinearGradient(
    begin: Alignment.topLeft,
    end: Alignment.bottomRight,
    colors: [Color(0xFF35DDFB), Color(0xFF446AFF), Color(0xFF833CF3)],
    stops: [0, .51, 1],
  ).createShader(const Rect.fromLTWH(0, 0, 25, 26));
  void _ripple(Canvas canvas, Offset point, double age) {
    if (age < 0 || age >= 440) return;
    final t = age / 440;
    final alpha = (1 - t) * (1 - t);
    final r = 4 + 30 * (1 - (1 - t) * (1 - t) * (1 - t));
    final paint = Paint()..color = _blue.withValues(alpha: alpha * .21);
    canvas.drawCircle(point, r, paint);
    paint
      ..style = PaintingStyle.stroke
      ..strokeWidth = 4 * (1 - t)
      ..color = _blue.withValues(alpha: .95 * alpha);
    canvas.drawCircle(point, r, paint);
    paint
      ..strokeWidth = 1.6
      ..color = Colors.white.withValues(alpha: alpha);
    canvas.drawCircle(point, r - 1.4, paint);
    paint.color = _mint.withValues(alpha: alpha);
    canvas.drawCircle(point, r * .62, paint);
  }

  void _drawArrow(Canvas canvas, Offset tip, Size size, double scale) {
    canvas.save();
    canvas.translate(tip.dx, tip.dy);
    // Turn the tail inward gradually as the tip approaches a screen edge.
    final right = _smooth(_unit((68 - size.width + tip.dx) / 40));
    final bottom = _smooth(_unit((68 - size.height + tip.dy) / 40));
    canvas.rotate(math.pi / 2 * (right - bottom + 2 * right * bottom));
    canvas.scale(scale);
    canvas.drawShadow(_arrow, const Color(0xDD0E1445), 4, false);
    canvas.drawPath(
      _arrow,
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeJoin = StrokeJoin.round
        ..strokeWidth = 4.2
        ..color = Colors.white,
    );
    canvas.drawPath(_arrow, Paint()..shader = _fill);
    canvas.drawPath(_facet, Paint()..color = const Color(0x42FFFFFF));
    canvas.restore();
  }

  @override
  void paint(Canvas canvas, Size size) {
    final ms = clock.value;
    final age = ms - flight.travel;
    final released = ms - flight.release;
    // Scale the artwork around each target, keeping the tip in source coordinates.
    final factor = (size.shortestSide / 216).clamp(.62, 1.0).toDouble();
    canvas.save();
    canvas.scale(factor);
    final tip = flight.at(ms) / factor;
    var scale = 1.0;
    if (!reduced) {
      for (final echo in echoes) {
        _ripple(canvas, echo.$1 / factor, ms + echo.$2);
      }
      _ripple(canvas, flight.to / factor, age);
      if (flight.hold > 0 && released >= 0) {
        _ripple(canvas, (flight.end ?? flight.to) / factor, released);
      }
      if (age >= 0) {
        if (released < 0) {
          scale = 1 - .16 * _smooth(_unit(age / 70));
          canvas.drawCircle(
            tip,
            12,
            Paint()..color = _blue.withValues(alpha: .27),
          );
          canvas.drawArc(
            Rect.fromCircle(center: tip, radius: 14),
            -math.pi / 2,
            math.pi * 2 * age / flight.hold,
            false,
            Paint()
              ..style = PaintingStyle.stroke
              ..strokeWidth = 2.4
              ..color = _blue,
          );
        } else {
          final t = _unit((released + (flight.hold > 0 ? 65 : 0)) / 300);
          scale = 1 - .24 * math.sin(t * math.pi * 2) * (1 - t) * (1 - t);
        }
      }
    }
    _drawArrow(canvas, tip, size / factor, scale);
    canvas.restore();
  }

  @override
  bool shouldRepaint(_PointerPainter oldDelegate) =>
      oldDelegate.flight != flight;
}
