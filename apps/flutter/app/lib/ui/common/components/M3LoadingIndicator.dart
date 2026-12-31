// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/physics.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeUiEngineScope;

import 'M3LoadingShapes.dart';
import 'm3e_shapes/shapes.dart' as polygon;

/// The M3 Expressive morphing loader used by md3Music's playlist loading page.
///
/// The animation uses the same seven shape sequence, 650 ms spring morphs,
/// quarter-turn per morph, and 4666 ms continuous rotation as M3ELoadingIndicator.
class M3LoadingIndicator extends StatelessWidget {
  const M3LoadingIndicator({
    super.key,
    this.size,
    this.color,
    // Kept for call-site compatibility with CircularProgressIndicator. The M3E
    // loader is a filled shape and does not use a stroke width.
    this.strokeWidth,
    this.semanticsLabel,
  });

  /// Defaults to the M3E indicator's 48 dp size. Tight parent constraints still
  /// shrink it for compact button and inline loading states.
  final double? size;
  final Color? color;
  final double? strokeWidth;
  final String? semanticsLabel;

  @override
  Widget build(BuildContext context) {
    if (!ThemeUiEngineScope.isMiuixOf(context)) return _MaterialLoader(this);
    return LayoutBuilder(
      builder: (context, constraints) {
        final size = math.min(
          this.size ?? 48.0,
          constraints.biggest.shortestSide,
        );
        final colors = MiuixTheme.of(context).colors;
        final foreground = color ?? colors.primary;
        return Semantics(
          label: semanticsLabel,
          liveRegion: true,
          child: RepaintBoundary(
            child: SizedBox.square(
              dimension: size,
              child: Center(
                child: MiuixCircularProgressIndicator(
                  size: math.max(12, math.min(size, 40)),
                  strokeWidth: strokeWidth != null && strokeWidth! > 0
                      ? math.min(strokeWidth!, 5)
                      : 3.2,
                  colors: MiuixProgressIndicatorColors(
                    foregroundColor: foreground,
                    disabledForegroundColor: foreground.withValues(alpha: 0.38),
                    backgroundColor: colors.secondaryContainer,
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

class _MaterialLoader extends StatefulWidget {
  const _MaterialLoader(this.config);
  final M3LoadingIndicator config;
  @override
  State<_MaterialLoader> createState() => _M3LoadingIndicatorState();
}

class _M3LoadingIndicatorState extends State<_MaterialLoader>
    with TickerProviderStateMixin {
  static const int _rotationDurationMs = 4666;
  static const int _morphIntervalMs = 650;
  static const double _fullRotation = 360;
  static const double _quarterRotation = _fullRotation / 4;
  static const double _activeSize = 38;

  static final List<polygon.RoundedPolygon> _polygons =
      createM3ExpressiveLoadingPolygons();
  static final List<polygon.Morph> _morphs = List.generate(
    _polygons.length,
    (index) => polygon.Morph(
      _polygons[index],
      _polygons[(index + 1) % _polygons.length],
    ),
  );
  static final double _shapeScale = _calculateScaleFactor(_polygons);

  late final AnimationController _morphController;
  late final AnimationController _rotationController;
  Timer? _morphTimer;
  int _morphIndex = 0;
  double _morphRotationTarget = _quarterRotation;

  static final SpringSimulation _morphSpring = SpringSimulation(
    SpringDescription.withDampingRatio(ratio: 0.6, stiffness: 200, mass: 1),
    0,
    1,
    5,
    snapToEnd: true,
  );

  @override
  void initState() {
    super.initState();
    _morphController = AnimationController.unbounded(vsync: this);
    _rotationController = AnimationController(
      duration: const Duration(milliseconds: _rotationDurationMs),
      vsync: this,
    )..repeat();
    _morphTimer = Timer.periodic(
      const Duration(milliseconds: _morphIntervalMs),
      (_) => _startMorphCycle(),
    );
    _startMorphCycle();
  }

  @override
  void dispose() {
    _morphTimer?.cancel();
    _morphController.dispose();
    _rotationController.dispose();
    super.dispose();
  }

  void _startMorphCycle() {
    if (!mounted) return;
    _morphIndex = (_morphIndex + 1) % _morphs.length;
    _morphRotationTarget =
        (_morphRotationTarget + _quarterRotation) % _fullRotation;
    _morphController
      ..value = 0
      ..animateWith(_morphSpring);
  }

  @override
  Widget build(BuildContext context) {
    final color = widget.config.color ?? Theme.of(context).colorScheme.primary;
    return LayoutBuilder(
      builder: (context, constraints) {
        var size = widget.config.size ?? 48;
        if (constraints.hasBoundedWidth) {
          size = math.min(size, constraints.maxWidth);
        }
        if (constraints.hasBoundedHeight) {
          size = math.min(size, constraints.maxHeight);
        }
        size = math.max(0, size);
        final scale = _shapeScale * (_activeSize / 48);

        return Semantics(
          label: widget.config.semanticsLabel,
          liveRegion: true,
          child: RepaintBoundary(
            child: SizedBox.square(
              dimension: size,
              child: AnimatedBuilder(
                animation: Listenable.merge([
                  _morphController,
                  _rotationController,
                ]),
                builder: (context, _) {
                  final progress = _morphController.value.clamp(0.0, 1.0);
                  final rotation =
                      (progress * _quarterRotation +
                          _morphRotationTarget +
                          _rotationController.value * _fullRotation) *
                      (math.pi / 180);
                  return Transform.rotate(
                    angle: rotation,
                    child: CustomPaint(
                      painter: _M3ExpressiveMorphPainter(
                        morph: _morphs[_morphIndex],
                        progress: progress,
                        color: color,
                        scaleFactor: scale,
                        repaint: Listenable.merge([
                          _morphController,
                          _rotationController,
                        ]),
                      ),
                      child: const SizedBox.expand(),
                    ),
                  );
                },
              ),
            ),
          ),
        );
      },
    );
  }

  static double _calculateScaleFactor(List<polygon.RoundedPolygon> polygons) {
    var scaleFactor = 1.0;
    for (final shape in polygons) {
      final bounds = shape.calculateBounds();
      final maxBounds = shape.calculateMaxBounds();
      final scaleX = (bounds[2] - bounds[0]) / (maxBounds[2] - maxBounds[0]);
      final scaleY = (bounds[3] - bounds[1]) / (maxBounds[3] - maxBounds[1]);
      scaleFactor = math.min(scaleFactor, math.max(scaleX, scaleY));
    }
    return scaleFactor;
  }
}

class _M3ExpressiveMorphPainter extends CustomPainter {
  const _M3ExpressiveMorphPainter({
    required this.morph,
    required this.progress,
    required this.color,
    required this.scaleFactor,
    super.repaint,
  });

  final polygon.Morph morph;
  final double progress;
  final Color color;
  final double scaleFactor;

  @override
  void paint(Canvas canvas, Size size) {
    final path = morph.toPath(progress: progress);
    final matrix = Matrix4.diagonal3Values(
      size.width * scaleFactor,
      size.height * scaleFactor,
      1,
    );
    final scaledPath = path.transform(matrix.storage);
    final translation =
        Offset(size.width / 2, size.height / 2) - scaledPath.getBounds().center;
    canvas.drawPath(
      scaledPath.shift(translation),
      Paint()
        ..style = PaintingStyle.fill
        ..color = color,
    );
  }

  @override
  bool shouldRepaint(_M3ExpressiveMorphPainter oldDelegate) =>
      oldDelegate.morph != morph ||
      oldDelegate.progress != progress ||
      oldDelegate.color != color ||
      oldDelegate.scaleFactor != scaleFactor;
}

class M3LoadingPane extends StatelessWidget {
  const M3LoadingPane({super.key, this.size = 48});

  final double size;

  @override
  Widget build(BuildContext context) =>
      Center(child: M3LoadingIndicator(size: size));
}

class M3LoadingOverlay extends StatelessWidget {
  const M3LoadingOverlay({super.key});

  @override
  Widget build(BuildContext context) => const M3LoadingPane(size: 32);
}

class M3LoadingFooter extends StatelessWidget {
  const M3LoadingFooter({super.key});

  @override
  Widget build(BuildContext context) =>
      const Center(child: M3LoadingIndicator(size: 24));
}
