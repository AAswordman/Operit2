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
        ),
      ),
    );
  }
}

class _ComposeCanvasPainter extends CustomPainter {
  /// Creates the compose canvas painter instance.
  const _ComposeCanvasPainter({
    required this.commands,
    required this.colorScheme,
    required this.textTheme,
    this.clock,
  }) : super(repaint: clock);

  final AnimationController? clock;

  final List<Map<String, Object?>> commands;
  final ColorScheme colorScheme;
  final TextTheme textTheme;

  /// Resolves paint for the Compose DSL renderer.
  @override
  void paint(Canvas canvas, Size size) {
    for (final command in commands) {
      final type = _normalizeToken(
        _string(command['type'] ?? command['command']),
      );
      switch (type) {
        case 'drawribbon':
          _drawRibbon(canvas, size, command);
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
          _drawCircle(canvas, size, command);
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

  /// Resolves draw circle for the Compose DSL renderer.
  void _drawCircle(Canvas canvas, Size size, Map<String, Object?> command) {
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

  /// Projects a folded strip in perspective, with the outer contour defining its rim.
  void _drawRibbon(Canvas canvas, Size size, Map<String, Object?> command) {
    final axis = size.shortestSide;
    final radius = _canvasNumber(command['radius'], axis);
    if (radius <= 0) return;
    final width = _canvasNumber(command['width'], axis);
    final amplitude = _canvasNumber(command['amplitude'], axis);
    final time = (clock?.lastElapsedDuration?.inMicroseconds ?? 0) / 1e6;
    final motion = time * (command['speed'] as num);
    final phase = (command['phase'] as num) + motion;
    final tilt = (command['tilt'] as num) + .19 * math.sin(phase);
    final bank = math.cos(tilt), depth = math.sin(tilt);
    final field = _composeGradient(colorScheme, _stringMap(command['brush']));
    final paint = Paint()
      ..style = PaintingStyle.stroke
      ..strokeJoin = StrokeJoin.round
      ..shader = field.createShader(
        Rect.fromCircle(center: Offset.zero, radius: radius * 1.3),
      );
    canvas.save();
    canvas.translate(
      _canvasNumber(command['cx'], size.width),
      _canvasNumber(command['cy'], size.height),
    );
    canvas.rotate((command['angle'] as num) + motion * .21);
    final path = Path();
    for (var layer = 0; layer <= 28; layer++) {
      final t = layer / 28;
      final fold = phase + t * math.pi * .95;
      path.reset();
      for (final point in _ring) {
        final wave = math.sin(2 * point.angle + fold);
        final r = radius + width * (t - .45) + amplitude * wave;
        final z =
            radius *
            (.39 * math.cos(2 * point.angle + fold + t * .75) +
                .16 * math.sin(point.angle + fold));
        final y = r * point.y;
        final scale =
            1 /
            (1 - ((y * depth + z * bank) / (radius * 4.4)).clamp(-.85, .85));
        final x = r * point.x * scale;
        final projectedY = (y * bank - z * depth) * scale;
        if (point.angle == 0) {
          path.moveTo(x, projectedY);
        } else {
          path.lineTo(x, projectedY);
        }
      }
      path.close();
      paint
        ..strokeWidth = math.max(.38, radius * (layer == 28 ? .016 : .007))
        ..color = Colors.white.withValues(alpha: .18 + .64 * t);
      canvas.drawPath(path, paint);
    }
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
