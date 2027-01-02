// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../../core/proxy/generated/CoreProxyModels.g.dart'
    show LocalRedactionRecord;

/// Plots local preprocessing time against the text seen by TinyBERT.
class RedactionTimingChart extends StatelessWidget {
  /// Uses the entire history window, independent of the list's visible page.
  const RedactionTimingChart({super.key, required this.records});

  final List<LocalRedactionRecord> records;

  /// Fits milliseconds per token, centering inputs before computing covariance.
  @override
  Widget build(BuildContext context) {
    final samples = [
      for (final record in records)
        if (record case LocalRedactionRecord(
          inputTokens: final tokens?,
          elapsedMicros: final micros?,
        ))
          Offset(tokens.toDouble(), micros / 1000),
    ];
    if (samples.isEmpty) return const SizedBox.shrink();

    final mean = samples.reduce((a, b) => a + b) / samples.length.toDouble();
    var xx = 0.0;
    var xy = 0.0;
    for (final point in samples) {
      final d = point - mean;
      xx += d.dx * d.dx;
      xy += d.dx * d.dy;
    }
    final slope = xx == 0 ? null : xy / xx;
    final left = slope == null
        ? 0.0
        : samples.map((p) => p.dx).reduce(math.min);
    final right = slope == null
        ? math.max(1.0, 2 * mean.dx)
        : samples.map((p) => p.dx).reduce(math.max);
    final peak = samples.map((p) => p.dy).reduce(math.max);
    final top = math.max(0.01, (peak * 100).ceil() / 100);

    /// Maps the observed token range and a zero-based time axis to unit coordinates.
    Offset project(Offset p) =>
        Offset((p.dx - left) / (right - left), 1 - p.dy / top);

    final l10n = context.l10n;
    final number = l10n.settingsRedactionNumber;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final tick = theme.textTheme.labelSmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final caption = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final change = slope == null ? null : (slope * 1000000).round() / 1000;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(l10n.settingsRedactionTimeAxis, style: theme.textTheme.labelLarge),
        const SizedBox(height: 6),
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              height: 136,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  for (final y in [top, top / 2, 0])
                    Text(number(y), style: tick),
                ],
              ),
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      vertical: 8,
                      horizontal: 4,
                    ),
                    child: CustomPaint(
                      size: const Size(double.infinity, 120),
                      painter: _TimingPlot(
                        points: samples.map(project).toList(),
                        line: slope == null
                            ? null
                            : (
                                project(
                                  Offset(
                                    left,
                                    mean.dy + slope * (left - mean.dx),
                                  ),
                                ),
                                project(
                                  Offset(
                                    right,
                                    mean.dy + slope * (right - mean.dx),
                                  ),
                                ),
                              ),
                        colors: colors,
                      ),
                    ),
                  ),
                  Row(
                    children: [
                      Text(number(left), style: tick),
                      Expanded(
                        child: Text(
                          l10n.settingsRedactionTokenAxis,
                          textAlign: TextAlign.center,
                          style: tick,
                        ),
                      ),
                      Text(number(right), style: tick),
                    ],
                  ),
                ],
              ),
            ),
          ],
        ),
        const SizedBox(height: 10),
        Row(
          children: [
            Icon(Icons.show_chart_rounded, size: 18, color: colors.tertiary),
            const SizedBox(width: 6),
            Expanded(
              child: Text(
                change == null
                    ? l10n.settingsRedactionTrendPending
                    : l10n.settingsRedactionTrend(
                        '${change > 0 ? '+' : ''}${number(change)}',
                      ),
                style: theme.textTheme.labelMedium?.copyWith(
                  color: colors.tertiary,
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: 4),
        Text(l10n.settingsRedactionPlotHint, style: caption),
        const Divider(height: 20),
      ],
    );
  }
}

/// Draws the regression only over the measured range and clips negative predictions.
class _TimingPlot extends CustomPainter {
  /// Receives normalized positions so the plot follows the available width.
  const _TimingPlot({
    required this.points,
    required this.line,
    required this.colors,
  });

  final List<Offset> points;
  final (Offset, Offset)? line;
  final ColorScheme colors;

  /// Keeps the actual measurements visible above the fitted line.
  @override
  void paint(Canvas canvas, Size size) {
    /// Converts unit coordinates to pixels within the chart.
    Offset pixel(Offset p) => Offset(p.dx * size.width, p.dy * size.height);
    final pen = Paint()
      ..color = colors.outlineVariant
      ..strokeWidth = 0.8;
    for (final y in [0.0, size.height / 2, size.height]) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), pen);
    }
    if (line case (final start, final end)) {
      canvas.save();
      canvas.clipRect(Offset.zero & size);
      canvas.drawLine(
        pixel(start),
        pixel(end),
        pen
          ..color = colors.tertiary
          ..strokeWidth = 2,
      );
      canvas.restore();
    }
    pen.color = colors.primary.withValues(alpha: 0.78);
    for (final point in points) {
      canvas.drawCircle(pixel(point), 3.3, pen);
    }
  }

  /// Refreshes when the history snapshot or theme changes.
  @override
  bool shouldRepaint(_TimingPlot oldDelegate) =>
      oldDelegate.points != points || oldDelegate.colors != colors;
}
