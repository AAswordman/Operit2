// ignore_for_file: file_names

part of '../ToolPkgUiLauncherScreen.dart';

/// Advances animated commands on the render thread's frame schedule without rebuilding DSL nodes.
class _AnimatedComposeCanvas extends StatefulWidget {
  /// Keeps one local animation clock per mounted drawing surface.
  const _AnimatedComposeCanvas({required this.commands});
  final List<Map<String, Object?>> commands;

  /// Binds the motion clock to this subtree's ticker mode.
  @override
  State<_AnimatedComposeCanvas> createState() => _AnimatedComposeCanvasState();
}

class _AnimatedComposeCanvasState extends State<_AnimatedComposeCanvas>
    with SingleTickerProviderStateMixin {
  late final _clock = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 1),
  )..repeat();

  final _motion = <int, _ContourMotion>{};

  /// Discards tracks when their drawing command leaves the canvas.
  @override
  void didUpdateWidget(_AnimatedComposeCanvas oldWidget) {
    super.didUpdateWidget(oldWidget);
    _motion.removeWhere(
      (i, _) =>
          i >= widget.commands.length ||
          oldWidget.commands[i]['type'] != widget.commands[i]['type'],
    );
  }

  /// Stops the frame source when the host removes this Canvas.
  @override
  void dispose() {
    _clock.dispose();
    super.dispose();
  }

  /// Isolates the animated paint from static controls and scrollable text.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return RepaintBoundary(
      child: CustomPaint(
        willChange: true,
        painter: _ComposeCanvasPainter(
          commands: widget.commands,
          colorScheme: theme.colorScheme,
          textTheme: theme.textTheme,
          clock: _clock,
          motion: _motion,
        ),
      ),
    );
  }
}

/// Geometry shared by the gradient circles and their animated ribbon contours.
typedef _Contour = ({
  Offset center,
  double radius,
  double amplitude,
  double width,
  double angle,
  double tilt,
  double phase,
  double speed,
  Gradient field,
});

/// Keeps the last painted pose, independently of how often the DSL sends samples.
class _ContourMotion {
  /// Starts a newly mounted contour at the requested pose.
  _ContourMotion(_Contour initial, double now)
    : _from = initial,
      _to = initial,
      _visible = initial,
      _lastTime = now;

  _Contour _from, _to, _visible;
  double _lastTime;
  double _started = -1;
  double _travel = 0;
  double _sampled = -1;
  late double _sampleRadius, _sampleAmplitude;

  /// Morph from the visible shape, even when a second transition interrupts the first.
  _Contour frame(_Contour next, double now) {
    if (next != _to) {
      final samePose =
          next.center == _to.center &&
          next.width == _to.width &&
          next.angle == _to.angle &&
          next.tilt == _to.tilt &&
          next.phase == _to.phase &&
          next.speed == _to.speed &&
          next.field == _to.field;
      if (samePose) {
        // Meter samples arrive faster than the pose transition. Smooth their
        // target separately so a new sample never restarts the motion.
        final s = _sampleProgress(now);
        _sampleRadius = s == 1
            ? _to.radius
            : _mix(_sampleRadius, _to.radius, s);
        _sampleAmplitude = s == 1
            ? _to.amplitude
            : _mix(_sampleAmplitude, _to.amplitude, s);
        _sampled = now;
      } else {
        _from = _visible;
        _started = now;
        _sampled = -1;
      }
      _to = next;
    }
    final t = Curves.easeInOut.transform(
      ((now - _started) / .38).clamp(0.0, 1.0),
    );
    final s = _sampleProgress(now);
    final radius = s == 1 ? next.radius : _mix(_sampleRadius, next.radius, s);
    final amplitude = s == 1
        ? next.amplitude
        : _mix(_sampleAmplitude, next.amplitude, s);
    final speed = _mix(_from.speed, next.speed, t);
    // Integrate angular velocity so a change of direction cannot rewind the clock.
    _travel += (now - _lastTime) * (_visible.speed + speed) * .5;
    _lastTime = now;
    _visible = (
      center: Offset.lerp(_from.center, next.center, t)!,
      radius: _mix(_from.radius, radius, t),
      amplitude: _mix(_from.amplitude, amplitude, t),
      width: _mix(_from.width, next.width, t),
      angle: _mix(_from.angle, next.angle, t),
      tilt: _mix(_from.tilt, next.tilt, t),
      phase: _mix(_from.phase, next.phase, t),
      speed: speed,
      field: t == 1 ? next.field : Gradient.lerp(_from.field, next.field, t)!,
    );
    return _visible;
  }

  /// Accumulated rotation excludes the interpolated initial phase.
  double get travel => _travel;

  /// Interpolates scalar command values in resolved canvas coordinates.
  static double _mix(double a, double b, double t) => a + (b - a) * t;

  /// Tracks the existing 100 ms sampling interval independently of the shape.
  double _sampleProgress(double now) =>
      Curves.easeOut.transform(((now - _sampled) / .1).clamp(0.0, 1.0));
}

class _ComposeCanvasPainter extends CustomPainter {
  /// Creates the compose canvas painter instance.
  const _ComposeCanvasPainter({
    required this.commands,
    required this.colorScheme,
    required this.textTheme,
    this.clock,
    this.motion,
  }) : super(repaint: clock);

  final AnimationController? clock;
  final Map<int, _ContourMotion>? motion;

  final List<Map<String, Object?>> commands;
  final ColorScheme colorScheme;
  final TextTheme textTheme;

  /// Resolves paint for the Compose DSL renderer.
  @override
  void paint(Canvas canvas, Size size) {
    for (final (index, command) in commands.indexed) {
      final type = _normalizeToken(
        _string(command['type'] ?? command['command']),
      );
      switch (type) {
        case 'drawribbon':
          _drawRibbon(canvas, size, command, index);
          break;
        case 'line':
        case 'drawline':
          _drawLine(canvas, size, command);
          break;
        case 'rect':
        case 'drawrect':
          _drawRect(canvas, size, command);
          break;
        case 'roundrect':
        case 'drawroundrect':
          _drawRoundRect(canvas, size, command);
          break;
        case 'circle':
        case 'drawcircle':
          _drawCircle(canvas, size, command, index);
          break;
        case 'text':
        case 'drawtext':
          _drawText(canvas, size, command);
          break;
        case 'icon':
        case 'drawicon':
          _drawIcon(canvas, size, command);
          break;
        case 'path':
        case 'drawpath':
          _drawPath(canvas, size, command);
          break;
      }
    }
  }

  /// Resolves draw line for the Compose DSL renderer.
  void _drawLine(Canvas canvas, Size size, Map<String, Object?> command) {
    final paint = _paint(command, stroke: true);
    canvas.drawLine(
      Offset(
        _canvasNumber(command['x1'], size.width),
        _canvasNumber(command['y1'], size.height),
      ),
      Offset(
        _canvasNumber(command['x2'], size.width),
        _canvasNumber(command['y2'], size.height),
      ),
      paint,
    );
  }

  /// Resolves draw rect for the Compose DSL renderer.
  void _drawRect(Canvas canvas, Size size, Map<String, Object?> command) {
    final rect = Rect.fromLTWH(
      _canvasNumber(command['x'], size.width),
      _canvasNumber(command['y'], size.height),
      _canvasNumber(command['width'], size.width),
      _canvasNumber(command['height'], size.height),
    );
    canvas.drawRect(
      rect,
      _paint(command, stroke: _isStroke(command), bounds: rect),
    );
  }

  /// Resolves draw round rect for the Compose DSL renderer.
  void _drawRoundRect(Canvas canvas, Size size, Map<String, Object?> command) {
    final rect = Rect.fromLTWH(
      _canvasNumber(command['x'], size.width),
      _canvasNumber(command['y'], size.height),
      _canvasNumber(command['width'], size.width),
      _canvasNumber(command['height'], size.height),
    );
    final radius = _canvasNumber(
      command['radius'] ?? command['cornerRadius'],
      size.shortestSide,
    );
    canvas.drawRRect(
      RRect.fromRectAndRadius(rect, Radius.circular(radius)),
      _paint(command, stroke: _isStroke(command), bounds: rect),
    );
  }

  /// Resolves fractions and fixed coordinates before blending them in one space.
  _Contour _contour(Size size, Map<String, Object?> command, int index) {
    final axis = size.shortestSide;
    final ribbon = command['type'] == 'DrawRibbon';
    final target = (
      center: Offset(
        _canvasNumber(command['cx'] ?? command['x'], size.width),
        _canvasNumber(command['cy'] ?? command['y'], size.height),
      ),
      radius: _canvasNumber(command['radius'] ?? command['r'], axis),
      amplitude: _canvasNumber(command['amplitude'], axis),
      width: _canvasNumber(command['width'], axis),
      angle: ribbon ? (command['angle'] as num).toDouble() : 0.0,
      tilt: ribbon ? (command['tilt'] as num).toDouble() : 0.0,
      phase: ribbon ? (command['phase'] as num).toDouble() : 0.0,
      speed: ribbon ? (command['speed'] as num).toDouble() : 0.0,
      field: _composeGradient(colorScheme, _stringMap(command['brush'])),
    );
    if (clock == null) return target;
    final now =
        (clock!.lastElapsedDuration ?? Duration.zero).inMicroseconds / 1e6;
    final track = motion!.putIfAbsent(index, () => _ContourMotion(target, now));
    return track.frame(target, now);
  }

  /// Keeps gradient circles in step with the animated contours above them.
  void _drawCircle(
    Canvas canvas,
    Size size,
    Map<String, Object?> command,
    int index,
  ) {
    if (motion != null && command['brush'] is Map && !_isStroke(command)) {
      final circle = _contour(size, command, index);
      final bounds = Rect.fromCircle(
        center: circle.center,
        radius: circle.radius,
      );
      canvas.drawCircle(
        circle.center,
        circle.radius,
        Paint()..shader = circle.field.createShader(bounds),
      );
      return;
    }
    final center = Offset(
      _canvasNumber(command['cx'] ?? command['x'], size.width),
      _canvasNumber(command['cy'] ?? command['y'], size.height),
    );
    final radius = _canvasNumber(
      command['radius'] ?? command['r'],
      size.shortestSide,
    );
    canvas.drawCircle(
      center,
      radius,
      _paint(
        command,
        stroke: _isStroke(command),
        bounds: Rect.fromCircle(center: center, radius: radius),
      ),
    );
  }

  /// Samples a closed ring once and reuses its unit directions across frames.
  static final _ring = List.generate(96, (i) {
    final a = i * math.pi / 48;
    return (angle: a, x: math.cos(a), y: math.sin(a));
  });

  /// Projects the two sides of a twisting band and moves a light along its rim.
  void _drawRibbon(
    Canvas canvas,
    Size size,
    Map<String, Object?> command,
    int index,
  ) {
    final axis = size.shortestSide;
    final shape = _contour(size, command, index);
    final radius = shape.radius;
    if (radius <= 0) return;
    final amplitude = shape.amplitude;
    final phase = shape.phase + (motion?[index]?.travel ?? 0);
    final breath = math.sin(phase);
    final tilt = shape.tilt + .23 * math.cos(phase);
    final bank = math.cos(tilt), depth = math.sin(tilt);
    final spread = shape.width * (1 + .24 * math.sin(phase * 2));
    final base = radius * (1 + .075 * breath);
    final field = shape.field;
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeJoin = StrokeJoin.round
      ..shader = field.createShader(
        Rect.fromCircle(center: Offset.zero, radius: radius * 1.26),
      );
    canvas.save();
    canvas.translate(shape.center.dx, shape.center.dy);
    canvas.rotate(shape.angle - .23 * bank * breath);
    // A soft reflection moves under the contours, following the ribbon plane.
    final reflection = Rect.fromCircle(
      center: Offset(math.cos(phase), bank * breath) * (radius * .76),
      radius: radius * .68,
    );
    final tint = Color.lerp(
      field.colors.first,
      field.colors.last,
      .5 + .5 * breath,
    )!;
    final light = Paint()
      ..shader = RadialGradient(
        colors: [
          tint.withValues(alpha: tint.a * .52),
          tint.withValues(alpha: 0),
        ],
      ).createShader(reflection);
    canvas.drawOval(reflection, light);
    final path = Path();
    // Keep the filament count stable when only the radius changes.
    final layers = (axis * .09).round().clamp(9, 24);
    for (var layer = 0; layer <= layers; layer++) {
      final t = layer / layers;
      final fold = phase + t * (3.23 + .64 * breath);
      final cross = 1.36 * t - phase;
      final track = base + spread * (t - .5);
      path.reset();
      for (final point in _ring) {
        // Let the outline coil around the more slowly undulating plane.
        final wave = 2 * point.angle + fold;
        final ripple = 3 * point.angle + cross;
        final r =
            track +
            amplitude *
                (.79 * math.sin(wave + phase) +
                    .33 * math.cos(ripple + 3 * phase));
        final z =
            radius * (.35 * math.cos(wave + t * .8) + .14 * math.sin(ripple));
        final y = r * point.y;
        final scale =
            1 /
            (1 - ((y * depth + z * bank) / (radius * 5.6)).clamp(-.85, .85));
        final x = r * point.x * scale;
        final projectedY = (y * bank - z * depth) * scale;
        if (point.angle == 0) {
          path.moveTo(x, projectedY);
        } else {
          path.lineTo(x, projectedY);
        }
      }
      path.close();
      final rim = layer == layers;
      paint
        ..strokeWidth = math.max(.42, radius * (rim ? .021 : .0095))
        ..color = Colors.white.withValues(alpha: rim ? .94 : .21 + .48 * t);
      canvas.drawPath(path, paint);
    }
    final edge = path.computeMetrics().first;
    final spot = edge
        .getTangentForOffset(edge.length * ((phase / (math.pi * 2)) % 1))!
        .position;
    final glow = Rect.fromCircle(center: spot, radius: radius * .30);
    light
      ..shader = const RadialGradient(
        colors: [
          Colors.white,
          Color(0x8CFFFFFF),
          Color(0x23FFFFFF),
          Color(0x00FFFFFF),
        ],
        stops: [0, .09, .46, 1],
      ).createShader(glow);
    canvas.drawOval(glow, light);
    light
      ..style = PaintingStyle.stroke
      ..strokeWidth = math.max(.7, radius * .023)
      ..shader = const RadialGradient(
        colors: [Colors.white, Color(0x00FFFFFF)],
      ).createShader(glow.inflate(radius * .55));
    canvas.drawPath(path, light);
    canvas.restore();
  }

  /// Resolves draw text for the Compose DSL renderer.
  void _drawText(Canvas canvas, Size size, Map<String, Object?> command) {
    final text = _string(command['text']);
    if (text.isEmpty) {
      return;
    }
    final painter =
        TextPainter(
          text: TextSpan(
            text: text,
            style: textTheme.bodyMedium!.copyWith(
              color: _canvasColor(command['color']) ?? colorScheme.onSurface,
              fontWeight: _fontWeight(_string(command['fontWeight'])),
            ),
          ),
          textScaler: TextScaler.linear(
            _canvasNumber(command['fontSize'], size.shortestSide, base: 14) /
                textTheme.bodyMedium!.fontSize!,
          ),
          maxLines: _int(command['maxLines']),
          textDirection: TextDirection.ltr,
        )..layout(
          minWidth: _canvasNumber(command['minWidth'], size.width),
          maxWidth: _canvasNumber(
            command['maxWidth'],
            size.width,
            base: size.width <= 0 ? double.infinity : size.width,
          ),
        );
    painter.paint(
      canvas,
      Offset(
        _canvasNumber(command['x'], size.width),
        _canvasNumber(command['y'], size.height),
      ),
    );
  }

  /// Resolves draw icon for the Compose DSL renderer.
  void _drawIcon(Canvas canvas, Size size, Map<String, Object?> command) {
    final icon = _iconData(_string(command['name'] ?? command['icon']));
    final fontSize = _canvasNumber(
      command['size'],
      size.shortestSide,
      base: 24,
    );
    final painter = TextPainter(
      text: TextSpan(
        text: String.fromCharCode(icon.codePoint),
        style: TextStyle(
          fontFamily: icon.fontFamily,
          color:
              _canvasColor(command['color'] ?? command['tint']) ??
              colorScheme.onSurface,
        ),
      ),
      textScaler: TextScaler.linear(fontSize / textTheme.bodyMedium!.fontSize!),
      textDirection: TextDirection.ltr,
    )..layout();
    painter.paint(
      canvas,
      Offset(
        _canvasNumber(command['x'], size.width),
        _canvasNumber(command['y'], size.height),
      ),
    );
  }

  /// Resolves draw path for the Compose DSL renderer.
  void _drawPath(Canvas canvas, Size size, Map<String, Object?> command) {
    final ops = command['path'];
    if (ops is! List<Object?>) {
      return;
    }
    final path = Path();
    for (final rawOp in ops.whereType<Map<Object?, Object?>>()) {
      final op = _string(rawOp['op'] ?? rawOp['type'] ?? rawOp['command']);
      switch (_normalizeToken(op)) {
        case 'moveto':
          path.moveTo(
            _canvasNumber(rawOp['x'], size.width),
            _canvasNumber(rawOp['y'], size.height),
          );
          break;
        case 'lineto':
          path.lineTo(
            _canvasNumber(rawOp['x'], size.width),
            _canvasNumber(rawOp['y'], size.height),
          );
          break;
        case 'quadto':
          path.quadraticBezierTo(
            _canvasNumber(rawOp['x1'], size.width),
            _canvasNumber(rawOp['y1'], size.height),
            _canvasNumber(rawOp['x2'], size.width),
            _canvasNumber(rawOp['y2'], size.height),
          );
          break;
        case 'cubicto':
          path.cubicTo(
            _canvasNumber(rawOp['x1'], size.width),
            _canvasNumber(rawOp['y1'], size.height),
            _canvasNumber(rawOp['x2'], size.width),
            _canvasNumber(rawOp['y2'], size.height),
            _canvasNumber(rawOp['x3'], size.width),
            _canvasNumber(rawOp['y3'], size.height),
          );
          break;
        case 'close':
          path.close();
          break;
      }
    }
    canvas.drawPath(path, _paint(command, stroke: _isStroke(command)));
  }

  /// Resolves the geometry brush once against the exact bounds being painted.
  Paint _paint(
    Map<String, Object?> command, {
    required bool stroke,
    Rect? bounds,
  }) {
    final paint = Paint()
      ..isAntiAlias = true
      ..style = stroke ? PaintingStyle.stroke : PaintingStyle.fill
      ..strokeWidth = _number(command['strokeWidth']) ?? 1;
    if (command['brush'] case final Map brush when bounds != null) {
      paint.shader = _composeGradient(
        colorScheme,
        _stringMap(brush),
      ).createShader(bounds);
    } else {
      paint.color = _canvasColor(command['color']) ?? colorScheme.primary;
    }
    return paint;
  }

  /// Evaluates is stroke for the Compose DSL renderer.
  bool _isStroke(Map<String, Object?> command) =>
      _normalizeToken(_string(command['style'])) == 'stroke' ||
      _number(command['strokeWidth']) != null;

  /// Resolves canvas color for the Compose DSL renderer.
  Color? _canvasColor(Object? raw) => _colorForScheme(colorScheme, raw);

  /// Resolves canvas number for the Compose DSL renderer.
  double _canvasNumber(Object? raw, double axis, {double base = 0}) {
    if (raw is Map<Object?, Object?>) {
      final value = _number(raw['value']) ?? base;
      final unit = _string(raw['unit']).toLowerCase();
      return unit == 'fraction' ? value * axis : value;
    }
    return _number(raw) ?? base;
  }

  /// Evaluates should repaint for the Compose DSL renderer.
  @override
  bool shouldRepaint(covariant _ComposeCanvasPainter oldDelegate) =>
      oldDelegate.clock != clock ||
      oldDelegate.commands != commands ||
      oldDelegate.colorScheme != colorScheme ||
      oldDelegate.textTheme != textTheme;
}
