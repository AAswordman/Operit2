// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';

import 'TopBarCapsuleModels.dart';

/// Shows live chat status in a stable slot beside the chat title.
class TopBarDynamicCapsule extends StatelessWidget {
  /// Creates the status button and its menu entry point.
  const TopBarDynamicCapsule({
    super.key,
    required this.presentation,
    required this.isOpen,
    required this.onPressed,
    this.syncing = false,
  });

  final TopBarCapsulePresentation presentation;
  final bool isOpen;
  final VoidCallback onPressed;
  final bool syncing;

  /// Keeps status updates inside the same bounds for the current viewport.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final labelStyle = theme.textTheme.labelSmall?.copyWith(
      color: colors.onSurfaceVariant,
      fontFeatures: const <FontFeature>[FontFeature.tabularFigures()],
    );
    final screenWidth = MediaQuery.sizeOf(context).width;
    final capsuleWidth = (screenWidth * 0.30).clamp(118.0, 148.0);
    final capsuleHeight = math.max(
      28.0,
      MediaQuery.textScalerOf(context).scale(12) + 10,
    );
    final accent = _iconColor(presentation.tone, colors);
    final hasStatusTint = presentation.tone != TopBarCapsuleTone.idle;
    final label = screenWidth < 600 ? presentation.compactLabel : null;
    final containerColor = hasStatusTint
        ? Color.alphaBlend(
            accent.withValues(alpha: 0.09),
            colors.surfaceContainerLow,
          )
        : colors.surfaceContainerLow;

    final status = syncing
        ? '${presentation.tooltip} · ${context.l10n.runtimeActivitySyncing}'
        : presentation.tooltip;
    final capsule = Tooltip(
      message: status,
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 240),
        width: capsuleWidth,
        height: capsuleHeight,
        decoration: ShapeDecoration(
          color: containerColor,
          shape: StadiumBorder(
            side: BorderSide(
              color: accent.withValues(alpha: isOpen ? 0.40 : 0.22),
            ),
          ),
        ),
        child: Material(
          type: MaterialType.transparency,
          child: InkWell(
            onTap: onPressed,
            customBorder: const StadiumBorder(),
            child: Stack(
              fit: StackFit.expand,
              children: <Widget>[
                if (presentation.progressFraction case final fraction?)
                  PositionedDirectional(
                    start: 12,
                    end: 12,
                    bottom: 3,
                    height: 1,
                    child: AnimatedFractionallySizedBox(
                      alignment: AlignmentDirectional.centerStart,
                      duration: const Duration(milliseconds: 360),
                      curve: Curves.easeOutCubic,
                      widthFactor: fraction.clamp(0.0, 1.0),
                      child: ColoredBox(
                        color: colors.onSurfaceVariant.withValues(alpha: 0.35),
                      ),
                    ),
                  ),
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 7),
                  child: Row(
                    children: <Widget>[
                      SizedBox.square(
                        dimension: 14,
                        child: Center(
                          child: _KineticCapsuleIcon(
                            iconKey: presentation.iconKey,
                            kind: presentation.iconKind,
                            accent: accent,
                            trackColor: colors.onSurface.withValues(
                              alpha: 0.18,
                            ),
                            percentage: presentation.contextPercentage,
                          ),
                        ),
                      ),
                      const SizedBox(width: 4),
                      Expanded(
                        child: Text(
                          label ?? presentation.label,
                          maxLines: 1,
                          textAlign: TextAlign.center,
                          overflow: TextOverflow.ellipsis,
                          style: labelStyle,
                        ),
                      ),
                      if (syncing)
                        TweenAnimationBuilder<double>(
                          tween: Tween(begin: 0.0, end: 1.0),
                          duration: MediaQuery.disableAnimationsOf(context)
                              ? Duration.zero
                              : const Duration(milliseconds: 1100),
                          curve: Curves.easeOutCubic,
                          builder: (context, turns, child) => Transform.rotate(
                            angle: turns * 2 * math.pi,
                            child: child,
                          ),
                          child: Icon(
                            Icons.sync_rounded,
                            size: 13,
                            color: colors.primary,
                          ),
                        ),
                      const SizedBox(width: 2),
                      AnimatedRotation(
                        turns: isOpen ? 0.5 : 0.0,
                        duration: const Duration(milliseconds: 180),
                        curve: Curves.easeOutCubic,
                        child: Icon(
                          Icons.expand_more_rounded,
                          size: 14,
                          color: colors.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    return Semantics(
      container: true,
      excludeSemantics: true,
      button: true,
      label: context.l10n.chatContextStatsAndDevices,
      value: status,
      expanded: isOpen,
      onTap: onPressed,
      onExpand: isOpen ? null : onPressed,
      onCollapse: isOpen ? onPressed : null,
      child: capsule,
    );
  }

  /// Selects the accent for the icon and the capsule's light tint.
  Color _iconColor(TopBarCapsuleTone tone, ColorScheme colors) =>
      switch (tone) {
        TopBarCapsuleTone.idle => colors.onSurfaceVariant,
        TopBarCapsuleTone.active => colors.primary,
        TopBarCapsuleTone.success =>
          colors.brightness == Brightness.dark
              ? Colors.green.shade400
              : Colors.green.shade700,
        TopBarCapsuleTone.warning =>
          colors.brightness == Brightness.dark
              ? Colors.amber.shade300
              : Colors.orange.shade800,
        TopBarCapsuleTone.error => colors.error,
      };
}

class _KineticCapsuleIcon extends StatefulWidget {
  const _KineticCapsuleIcon({
    required this.iconKey,
    required this.kind,
    required this.accent,
    required this.trackColor,
    required this.percentage,
  });

  final String iconKey;
  final TopBarCapsuleIconKind kind;
  final Color accent;
  final Color trackColor;
  final double? percentage;

  @override
  State<_KineticCapsuleIcon> createState() => _KineticCapsuleIconState();
}

class _KineticCapsuleIconState extends State<_KineticCapsuleIcon>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller;

  bool get _shouldLoop => switch (widget.kind) {
    TopBarCapsuleIconKind.compacting ||
    TopBarCapsuleIconKind.routingFiber ||
    TopBarCapsuleIconKind.executingCompute => true,
    _ => false,
  };

  bool get _shouldPlayOnce =>
      widget.kind == TopBarCapsuleIconKind.completedBurst ||
      widget.kind == TopBarCapsuleIconKind.linkAlert;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(
      vsync: this,
      duration: _durationForKind(widget.kind),
    );
    _syncAnimation(resetIfOneShot: true);
  }

  @override
  void didUpdateWidget(covariant _KineticCapsuleIcon oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.kind != widget.kind || oldWidget.iconKey != widget.iconKey) {
      _controller.duration = _durationForKind(widget.kind);
      _syncAnimation(resetIfOneShot: true);
    }
  }

  Duration _durationForKind(TopBarCapsuleIconKind kind) => switch (kind) {
    TopBarCapsuleIconKind.compacting => const Duration(milliseconds: 900),
    TopBarCapsuleIconKind.completedBurst => const Duration(milliseconds: 700),
    TopBarCapsuleIconKind.routingFiber => const Duration(milliseconds: 1500),
    TopBarCapsuleIconKind.executingCompute => const Duration(
      milliseconds: 1800,
    ),
    TopBarCapsuleIconKind.linkAlert => const Duration(milliseconds: 520),
    TopBarCapsuleIconKind.usageRing => const Duration(milliseconds: 350),
  };

  void _syncAnimation({required bool resetIfOneShot}) {
    if (_shouldLoop) {
      _controller.repeat();
    } else if (_shouldPlayOnce) {
      if (resetIfOneShot) {
        _controller.forward(from: 0);
      }
    } else {
      _controller.stop();
      _controller.value = 1;
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (widget.kind == TopBarCapsuleIconKind.usageRing) {
      final fraction = ((widget.percentage ?? 0) / 100).clamp(0.0, 1.0);
      return TweenAnimationBuilder<double>(
        tween: Tween<double>(end: fraction),
        duration: const Duration(milliseconds: 420),
        curve: Curves.easeOutCubic,
        builder: (context, value, _) {
          return CustomPaint(
            size: const Size.square(13),
            painter: _UsageRingIconPainter(
              fraction: widget.percentage == null ? null : value,
              accent: widget.accent,
              trackColor: widget.trackColor,
            ),
          );
        },
      );
    }

    return AnimatedBuilder(
      animation: _controller,
      builder: (context, _) {
        final t = _controller.value;
        return CustomPaint(
          size: const Size.square(14),
          painter: switch (widget.kind) {
            TopBarCapsuleIconKind.compacting => _CompactingIconPainter(
              t: t,
              accent: widget.accent,
            ),
            TopBarCapsuleIconKind.completedBurst => _CompletedBurstPainter(
              t: t,
              accent: widget.accent,
            ),
            TopBarCapsuleIconKind.routingFiber => _RoutingFiberIconPainter(
              t: t,
              accent: widget.accent,
            ),
            TopBarCapsuleIconKind.executingCompute => _ExecutingComputePainter(
              t: t,
              accent: widget.accent,
            ),
            TopBarCapsuleIconKind.linkAlert => _LinkAlertPainter(
              t: t,
              accent: widget.accent,
            ),
            TopBarCapsuleIconKind.usageRing => _UsageRingIconPainter(
              fraction: 0,
              accent: widget.accent,
              trackColor: widget.trackColor,
            ),
          },
        );
      },
    );
  }
}

/// Paints a shared routing pulse that fully leaves the fiber before restarting.
void paintRoutingFiberPulse(
  Canvas canvas,
  Path path, {
  required double phase,
  required Color color,
  double trailFraction = 0.32,
  double? strokeWidth,
  double? photonRadius,
}) {
  final metric = path.computeMetrics().first;
  final head = phase * (1 + trailFraction);
  final tail = (head - trailFraction).clamp(0.0, 1.0);
  final end = head.clamp(0.0, 1.0);
  const fadeDistance = 0.12;

  if (strokeWidth != null && tail < end) {
    final opacity = math
        .min(head / fadeDistance, (1 + trailFraction - head) / fadeDistance)
        .clamp(0.0, 1.0);
    canvas.drawPath(
      metric.extractPath(metric.length * tail, metric.length * end),
      Paint()
        ..color = color.withValues(
          alpha: color.a * Curves.easeInOut.transform(opacity),
        )
        ..style = PaintingStyle.stroke
        ..strokeWidth = strokeWidth
        ..strokeCap = StrokeCap.round,
    );
  }

  if (photonRadius == null || head <= 0 || head >= 1) return;
  final opacity = Curves.easeInOut.transform(
    math.min(head, 1 - head).clamp(0.0, fadeDistance) / fadeDistance,
  );
  final position = metric.getTangentForOffset(metric.length * head)!.position;
  canvas.drawCircle(
    position,
    photonRadius * 1.8,
    Paint()..color = color.withValues(alpha: color.a * opacity * 0.28),
  );
  canvas.drawCircle(
    position,
    photonRadius,
    Paint()..color = color.withValues(alpha: color.a * opacity),
  );
}

class _UsageRingIconPainter extends CustomPainter {
  const _UsageRingIconPainter({
    required this.fraction,
    required this.accent,
    required this.trackColor,
  });

  final double? fraction;
  final Color accent;
  final Color trackColor;

  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final radius = size.shortestSide / 2 - 1.6;
    final trackPaint = Paint()
      ..color = trackColor
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2.1
      ..strokeCap = StrokeCap.round;
    canvas.drawCircle(center, radius, trackPaint);
    final activeFraction = fraction;
    if (activeFraction == null || activeFraction <= 0) return;
    final arcPaint = Paint()
      ..color = accent
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2.1
      ..strokeCap = StrokeCap.round;
    canvas.drawArc(
      Rect.fromCircle(center: center, radius: radius),
      -math.pi / 2,
      math.pi * 2 * activeFraction.clamp(0.04, 1.0),
      false,
      arcPaint,
    );
  }

  @override
  bool shouldRepaint(covariant _UsageRingIconPainter oldDelegate) =>
      oldDelegate.fraction != fraction ||
      oldDelegate.accent != accent ||
      oldDelegate.trackColor != trackColor;
}

class _CompactingIconPainter extends CustomPainter {
  const _CompactingIconPainter({required this.t, required this.accent});

  final double t;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    final squeeze = 0.5 - 0.5 * math.cos(t * math.pi * 2);
    final w = size.width;
    final h = size.height;
    final stroke = Paint()
      ..color = accent
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.7
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final topOffset = squeeze * 2.2;
    final botOffset = -squeeze * 2.2;
    canvas.drawLine(
      Offset(w * 0.22, h * 0.24 + topOffset),
      Offset(w * 0.78, h * 0.24 + topOffset),
      stroke,
    );
    final topChevron = Path()
      ..moveTo(w * 0.36, h * 0.08 + topOffset)
      ..lineTo(w * 0.50, h * 0.21 + topOffset)
      ..lineTo(w * 0.64, h * 0.08 + topOffset);
    canvas.drawPath(topChevron, stroke);

    final halfCore = w * (0.34 - squeeze * 0.14);
    canvas.drawLine(
      Offset(w * 0.5 - halfCore, h * 0.5),
      Offset(w * 0.5 + halfCore, h * 0.5),
      stroke,
    );

    canvas.drawLine(
      Offset(w * 0.22, h * 0.76 + botOffset),
      Offset(w * 0.78, h * 0.76 + botOffset),
      stroke,
    );
    final botChevron = Path()
      ..moveTo(w * 0.36, h * 0.92 + botOffset)
      ..lineTo(w * 0.50, h * 0.79 + botOffset)
      ..lineTo(w * 0.64, h * 0.92 + botOffset);
    canvas.drawPath(botChevron, stroke);
  }

  @override
  bool shouldRepaint(covariant _CompactingIconPainter oldDelegate) =>
      oldDelegate.t != t || oldDelegate.accent != accent;
}

class _CompletedBurstPainter extends CustomPainter {
  const _CompletedBurstPainter({required this.t, required this.accent});

  final double t;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    final center = size.center(Offset.zero);
    final baseRadius = size.shortestSide * 0.38;

    // Expanding ripple ring
    final ringT = Curves.easeOut.transform(t);
    final ripplePaint = Paint()
      ..color = accent.withValues(alpha: (1 - ringT) * 0.75)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.4;
    canvas.drawCircle(center, baseRadius * (0.7 + ringT * 0.6), ripplePaint);

    // Subtle static ring
    canvas.drawCircle(
      center,
      baseRadius,
      Paint()
        ..color = accent.withValues(alpha: 0.28)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.4,
    );

    // Self-drawing check path
    final drawT = ((t - 0.1) / 0.55).clamp(0.0, 1.0);
    final check = Path()
      ..moveTo(size.width * 0.31, size.height * 0.52)
      ..lineTo(size.width * 0.45, size.height * 0.66)
      ..lineTo(size.width * 0.71, size.height * 0.37);
    final metrics = check.computeMetrics().toList(growable: false);
    if (metrics.isEmpty || metrics.first.length <= 0) return;
    final metric = metrics.first;
    final subPath = metric.extractPath(0, metric.length * drawT);
    canvas.drawPath(
      subPath,
      Paint()
        ..color = accent
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.85
        ..strokeCap = StrokeCap.round
        ..strokeJoin = StrokeJoin.round,
    );
  }

  @override
  bool shouldRepaint(covariant _CompletedBurstPainter oldDelegate) =>
      oldDelegate.t != t || oldDelegate.accent != accent;
}

class _RoutingFiberIconPainter extends CustomPainter {
  const _RoutingFiberIconPainter({required this.t, required this.accent});

  final double t;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.isEmpty) return;
    final p0 = Offset(size.width * 0.16, size.height * 0.68);
    final p1 = Offset(size.width * 0.84, size.height * 0.32);

    final fiber = Path()
      ..moveTo(p0.dx, p0.dy)
      ..cubicTo(
        size.width * 0.38,
        size.height * 0.16,
        size.width * 0.62,
        size.height * 0.84,
        p1.dx,
        p1.dy,
      );
    final secondary = Path()
      ..moveTo(p0.dx, p0.dy)
      ..cubicTo(
        size.width * 0.42,
        size.height * 0.84,
        size.width * 0.58,
        size.height * 0.16,
        p1.dx,
        p1.dy,
      );

    canvas.drawPath(
      fiber,
      Paint()
        ..color = accent.withValues(alpha: 0.25)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2.6
        ..strokeCap = StrokeCap.round,
    );
    canvas.drawPath(
      secondary,
      Paint()
        ..color = accent.withValues(alpha: 0.22)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.4
        ..strokeCap = StrokeCap.round,
    );

    paintRoutingFiberPulse(
      canvas,
      fiber,
      phase: t,
      color: accent,
      trailFraction: 0.36,
      strokeWidth: 1.7,
      photonRadius: 2.1,
    );

    canvas.drawCircle(p0, 1.8, Paint()..color = accent);
    canvas.drawCircle(
      p1,
      2.0,
      Paint()
        ..color = accent
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.5,
    );
    canvas.drawCircle(
      p1,
      1.8 + t * 3.4,
      Paint()
        ..color = accent.withValues(
          alpha: math.pow(math.sin(t * math.pi), 2) * 0.7,
        )
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.1,
    );
  }

  @override
  bool shouldRepaint(covariant _RoutingFiberIconPainter oldDelegate) =>
      oldDelegate.t != t || oldDelegate.accent != accent;
}

class _ExecutingComputePainter extends CustomPainter {
  const _ExecutingComputePainter({required this.t, required this.accent});

  final double t;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    final center = size.center(Offset.zero);
    final outerR = size.shortestSide * 0.40;
    final innerR = size.shortestSide * 0.24;
    final angle = t * math.pi * 2;

    final outerPaint = Paint()
      ..color = accent
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.6
      ..strokeCap = StrokeCap.round;
    canvas.drawArc(
      Rect.fromCircle(center: center, radius: outerR),
      angle,
      math.pi * 0.75,
      false,
      outerPaint,
    );
    canvas.drawArc(
      Rect.fromCircle(center: center, radius: outerR),
      angle + math.pi,
      math.pi * 0.75,
      false,
      outerPaint,
    );

    final innerPaint = Paint()
      ..color = accent.withValues(alpha: 0.7)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.5
      ..strokeCap = StrokeCap.round;
    canvas.drawArc(
      Rect.fromCircle(center: center, radius: innerR),
      -angle,
      math.pi * 1.1,
      false,
      innerPaint,
    );
    canvas.drawCircle(center, 1.8, Paint()..color = accent);
  }

  @override
  bool shouldRepaint(covariant _ExecutingComputePainter oldDelegate) =>
      oldDelegate.t != t || oldDelegate.accent != accent;
}

class _LinkAlertPainter extends CustomPainter {
  const _LinkAlertPainter({required this.t, required this.accent});

  final double t;
  final Color accent;

  @override
  void paint(Canvas canvas, Size size) {
    final jitter = math.sin(t * math.pi * 6) * (1 - t) * 1.2;
    canvas.save();
    canvas.translate(jitter, 0);
    final stroke = Paint()
      ..color = accent
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.7
      ..strokeCap = StrokeCap.round;
    final left = Path()
      ..moveTo(size.width * 0.14, size.height * 0.62)
      ..quadraticBezierTo(
        size.width * 0.30,
        size.height * 0.44,
        size.width * 0.44,
        size.height * 0.56,
      );
    final right = Path()
      ..moveTo(size.width * 0.58, size.height * 0.42)
      ..quadraticBezierTo(
        size.width * 0.72,
        size.height * 0.54,
        size.width * 0.86,
        size.height * 0.36,
      );
    canvas.drawPath(left, stroke);
    canvas.drawPath(right, stroke);
    canvas.drawLine(
      Offset(size.width * 0.44, size.height * 0.36),
      Offset(size.width * 0.58, size.height * 0.64),
      stroke,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _LinkAlertPainter oldDelegate) =>
      oldDelegate.t != t || oldDelegate.accent != accent;
}
