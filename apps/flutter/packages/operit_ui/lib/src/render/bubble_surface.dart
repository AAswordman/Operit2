// ignore_for_file: file_names

import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';

import '../assets/theme_asset_resolver.dart';
import '../model/theme_preference_defaults.dart';
import '../model/theme_surface_style.dart';
import 'liquid_glass.dart';
import 'theme_glass_surface.dart';

class BubbleImageStyle {
  /// Creates image slicing parameters for a bubble surface asset.
  const BubbleImageStyle({
    required this.imagePath,
    this.cropLeftRatio = 0,
    this.cropTopRatio = 0,
    this.cropRightRatio = 0,
    this.cropBottomRatio = 0,
    this.repeatXStartRatio = 0.35,
    this.repeatXEndRatio = 0.65,
    this.repeatYStartRatio = 0.35,
    this.repeatYEndRatio = 0.65,
    this.imageScale = 1,
    this.renderMode =
        ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE,
    this.showSliceGuides = false,
  });

  final String imagePath;
  final double cropLeftRatio;
  final double cropTopRatio;
  final double cropRightRatio;
  final double cropBottomRatio;
  final double repeatXStartRatio;
  final double repeatXEndRatio;
  final double repeatYStartRatio;
  final double repeatYEndRatio;
  final double imageScale;
  final String renderMode;
  final bool showSliceGuides;
}

class BubbleSurface extends StatelessWidget {
  /// Creates a bubble surface with optional imported image decoration.
  const BubbleSurface({
    super.key,
    required this.color,
    required this.borderRadius,
    required this.child,
    this.imageStyle,
    this.surfaceStyle = ThemeSurfaceStyle.normal,
  });

  final Color color;
  final BorderRadius borderRadius;
  final Widget child;
  final BubbleImageStyle? imageStyle;
  final ThemeSurfaceStyle surfaceStyle;

  /// Paints imported image decorations or the shared liquid material.
  @override
  Widget build(BuildContext context) {
    final useImage = imageStyle != null;
    final useMaterial = surfaceStyle != ThemeSurfaceStyle.normal;
    final surfaceColor = useMaterial ? Colors.transparent : color;
    final decoration = BoxDecoration(
      color: surfaceColor,
      borderRadius: borderRadius,
    );
    final content = Stack(
      children: <Widget>[
        if (useImage)
          Positioned.fill(
            child: BubbleImageBackgroundSurface(
              imageStyle: imageStyle!,
              fallbackColor: color,
            ),
          )
        else
          Positioned.fill(child: DecoratedBox(decoration: decoration)),
        child,
        if (useImage && imageStyle!.showSliceGuides)
          Positioned.fill(
            child: IgnorePointer(
              child: _BubbleDestinationSliceGuides(imageStyle: imageStyle!),
            ),
          ),
      ],
    );
    if (useMaterial && !useImage) {
      if (surfaceStyle == ThemeSurfaceStyle.frosted) {
        return ThemeGlassSurface(
          color: color,
          surfaceStyle: ThemeSurfaceStyle.frosted,
          borderRadius: borderRadius,
          child: child,
        );
      }
      return ClipRRect(
        borderRadius: borderRadius,
        child: LiquidGlassSurface(
          borderRadius: borderRadius,
          tint: color.withValues(alpha: 0.025),
          child: child,
        ),
      );
    }
    return ClipRRect(borderRadius: borderRadius, child: content);
  }
}

class BubbleImageBackgroundSurface extends StatelessWidget {
  /// Creates a painted bubble image background from an imported theme asset.
  const BubbleImageBackgroundSurface({
    super.key,
    required this.imageStyle,
    this.fallbackColor,
  });

  final BubbleImageStyle imageStyle;
  final Color? fallbackColor;

  @override
  Widget build(BuildContext context) {
    return _ResolvedBubbleImageSurface(
      resolver: ThemeAssetScope.of(context),
      imageStyle: imageStyle,
      fallbackColor: fallbackColor,
    );
  }
}

/// Shows the full source image with a crop boundary and a standard nine-slice grid.
class BubbleSliceSourceGuide extends StatelessWidget {
  /// Creates the source-image guide used while adjusting a bubble image.
  const BubbleSliceSourceGuide({super.key, required this.imageStyle});

  final BubbleImageStyle imageStyle;

  @override
  Widget build(BuildContext context) {
    return _ResolvedBubbleImageSurface(
      resolver: ThemeAssetScope.of(context),
      imageStyle: imageStyle,
      view: _BubbleImageView.sourceGuide,
    );
  }
}

class _BubbleDestinationSliceGuides extends StatelessWidget {
  /// Creates the red destination guides drawn above bubble content.
  const _BubbleDestinationSliceGuides({required this.imageStyle});

  final BubbleImageStyle imageStyle;

  @override
  Widget build(BuildContext context) {
    return _ResolvedBubbleImageSurface(
      resolver: ThemeAssetScope.of(context),
      imageStyle: imageStyle,
      view: _BubbleImageView.destinationGuides,
    );
  }
}

enum _BubbleImageView { background, destinationGuides, sourceGuide }

class _ResolvedBubbleImageSurface extends StatefulWidget {
  const _ResolvedBubbleImageSurface({
    required this.resolver,
    required this.imageStyle,
    this.view = _BubbleImageView.background,
    this.fallbackColor,
  });

  final ThemeAssetResolver resolver;
  final BubbleImageStyle imageStyle;
  final _BubbleImageView view;
  final Color? fallbackColor;

  @override
  State<_ResolvedBubbleImageSurface> createState() =>
      _BubbleImageBackgroundSurfaceState();
}

class _BubbleImageBackgroundSurfaceState
    extends State<_ResolvedBubbleImageSurface> {
  BubbleImageStyle? _loadedStyle;

  @override
  Widget build(BuildContext context) => ResolvedThemeImage(
    resolver: widget.resolver,
    reference: widget.imageStyle.imagePath,
    purpose: ThemeAssetPurpose.bubble,
    builder: (context, image, isCurrent) {
      if (isCurrent) _loadedStyle = widget.imageStyle;
      if (image == null) {
        if (widget.view != _BubbleImageView.background) {
          return const SizedBox.expand();
        }
        final color =
            widget.fallbackColor ??
            Theme.of(context).colorScheme.surfaceContainerHighest;
        return ColoredBox(color: color.withValues(alpha: 1));
      }
      final style = _loadedStyle!;
      return CustomPaint(
        painter: switch (widget.view) {
          _BubbleImageView.background => _BubbleImagePainter(
            image: image,
            style: style,
          ),
          _BubbleImageView.destinationGuides => _BubbleDestinationGuidePainter(
            image: image,
            style: style,
          ),
          _BubbleImageView.sourceGuide => _BubbleSourceGuidePainter(
            image: image,
            style: style,
          ),
        },
        child: widget.view == _BubbleImageView.background
            ? null
            : const SizedBox.expand(),
      );
    },
  );
}

class _BubbleSliceLayout {
  const _BubbleSliceLayout({
    required this.srcX,
    required this.srcY,
    required this.srcWidth,
    required this.srcHeight,
    required this.leftCapWidth,
    required this.centerWidth,
    required this.rightCapWidth,
    required this.topCapHeight,
    required this.centerHeight,
    required this.bottomCapHeight,
  });

  final int srcX;
  final int srcY;
  final int srcWidth;
  final int srcHeight;
  final int leftCapWidth;
  final int centerWidth;
  final int rightCapWidth;
  final int topCapHeight;
  final int centerHeight;
  final int bottomCapHeight;
}

/// One axis of a nine-slice image. Only the middle span takes free space.
class _BubbleAxis {
  _BubbleAxis(
    int origin,
    int leading,
    int middle,
    int trailing,
    int extent,
    double scale,
    bool tiled,
  ) {
    int scaled(int pixels) =>
        pixels == 0 ? 0 : math.max(1, (pixels * scale).round());
    final first = scaled(leading);
    final last = scaled(trailing);
    // If the decorations meet, clip their inner edges at a shared boundary.
    // Keep the outer edges anchored and the artwork at its chosen zoom.
    final split = first + last > extent
        ? (extent * first / (first + last)).round()
        : null;
    final start = split ?? first;
    final end = split ?? extent - last;
    source = [
      origin,
      origin + leading,
      origin + leading + middle,
      origin + leading + middle + trailing,
    ];
    destination = [0, start, end, extent];
    offsets = [0, start, extent - last];
    steps = [first, tiled ? scaled(middle) : end - start, last];
  }

  late final List<int> source;
  late final List<int> destination;
  late final List<int> offsets;
  late final List<int> steps;
}

class _BubbleImagePainter extends CustomPainter {
  const _BubbleImagePainter({required this.image, required this.style});

  final ui.Image image;
  final BubbleImageStyle style;

  (_BubbleAxis, _BubbleAxis) _axes(Size size) {
    final layout = _buildSliceLayout(image, style);
    // Normalize imported assets to one line (16 logical pixels + 12 on each
    // side). The preview and every message use the same source pixel density.
    const lineHeightWithPadding = 40.0;
    final scale =
        math.min(1.0, lineHeightWithPadding / layout.srcHeight) *
        style.imageScale.clamp(0.2, 3.0);
    final tiled =
        style.renderMode !=
        ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH;
    return (
      _BubbleAxis(
        layout.srcX,
        layout.leftCapWidth,
        layout.centerWidth,
        layout.rightCapWidth,
        size.width.round(),
        scale,
        tiled,
      ),
      _BubbleAxis(
        layout.srcY,
        layout.topCapHeight,
        layout.centerHeight,
        layout.bottomCapHeight,
        size.height.round(),
        scale,
        tiled,
      ),
    );
  }

  @override
  void paint(Canvas canvas, Size size) {
    final (x, y) = _axes(size);
    final paint = Paint()
      ..isAntiAlias = false
      ..filterQuality = FilterQuality.none;
    for (var row = 0; row < 3; row++) {
      for (var col = 0; col < 3; col++) {
        final cell = Rect.fromLTRB(
          x.destination[col].toDouble(),
          y.destination[row].toDouble(),
          x.destination[col + 1].toDouble(),
          y.destination[row + 1].toDouble(),
        );
        if (cell.isEmpty) continue;
        final source = Rect.fromLTRB(
          x.source[col].toDouble(),
          y.source[row].toDouble(),
          x.source[col + 1].toDouble(),
          y.source[row + 1].toDouble(),
        );
        final width = x.steps[col];
        final height = y.steps[row];
        // Clip the final partial tile instead of rescaling it to fill the gap.
        canvas.save();
        canvas.clipRect(cell, doAntiAlias: false);
        for (var top = y.offsets[row]; top < cell.bottom; top += height) {
          for (var left = x.offsets[col]; left < cell.right; left += width) {
            canvas.drawImageRect(
              image,
              source,
              Rect.fromLTWH(
                left.toDouble(),
                top.toDouble(),
                width.toDouble(),
                height.toDouble(),
              ),
              paint,
            );
          }
        }
        canvas.restore();
      }
    }
  }

  @override
  bool shouldRepaint(covariant _BubbleImagePainter oldDelegate) {
    return oldDelegate.image != image || oldDelegate.style != style;
  }

  _BubbleSliceLayout _buildSliceLayout(
    ui.Image bitmap,
    BubbleImageStyle config,
  ) {
    final width = math.max(1, bitmap.width);
    final height = math.max(1, bitmap.height);

    final cropLeft = config.cropLeftRatio.clamp(0.0, 0.45);
    final cropTop = config.cropTopRatio.clamp(0.0, 0.45);
    final cropRight = config.cropRightRatio.clamp(0.0, 0.45);
    final cropBottom = config.cropBottomRatio.clamp(0.0, 0.45);

    final srcLeft = (width * cropLeft).round().clamp(0, width - 1);
    final srcTop = (height * cropTop).round().clamp(0, height - 1);
    final srcRight = (width * (1 - cropRight)).round().clamp(
      srcLeft + 1,
      width,
    );
    final srcBottom = (height * (1 - cropBottom)).round().clamp(
      srcTop + 1,
      height,
    );

    final croppedWidth = math.max(1, srcRight - srcLeft);
    final croppedHeight = math.max(1, srcBottom - srcTop);

    // Preserve the exact slice ratios, including Android .9.png markers near
    // the image edge. Pixel bounds below keep a non-empty center and caps.
    final repeatXStart = config.repeatXStartRatio.clamp(0.0, 1.0);
    final repeatXEnd = config.repeatXEndRatio.clamp(repeatXStart, 1.0);
    final repeatYStart = config.repeatYStartRatio.clamp(0.0, 1.0);
    final repeatYEnd = config.repeatYEndRatio.clamp(repeatYStart, 1.0);
    final repeatStartXPx = croppedWidth < 3
        ? 0
        : (croppedWidth * repeatXStart).round().clamp(1, croppedWidth - 2);
    final repeatEndXPx = croppedWidth < 3
        ? croppedWidth
        : (croppedWidth * repeatXEnd).round().clamp(
            repeatStartXPx + 1,
            croppedWidth - 1,
          );
    final repeatStartYPx = croppedHeight < 3
        ? 0
        : (croppedHeight * repeatYStart).round().clamp(1, croppedHeight - 2);
    final repeatEndYPx = croppedHeight < 3
        ? croppedHeight
        : (croppedHeight * repeatYEnd).round().clamp(
            repeatStartYPx + 1,
            croppedHeight - 1,
          );

    return _BubbleSliceLayout(
      srcX: srcLeft,
      srcY: srcTop,
      srcWidth: croppedWidth,
      srcHeight: croppedHeight,
      leftCapWidth: repeatStartXPx,
      centerWidth: math.max(1, repeatEndXPx - repeatStartXPx),
      rightCapWidth: math.max(0, croppedWidth - repeatEndXPx),
      topCapHeight: repeatStartYPx,
      centerHeight: math.max(1, repeatEndYPx - repeatStartYPx),
      bottomCapHeight: math.max(0, croppedHeight - repeatEndYPx),
    );
  }

  /// Paints only the red destination cell boundaries.
  void paintSliceGuides(Canvas canvas, Size size) {
    final (x, y) = _axes(size);
    for (final i in [1, 2]) {
      final dx = x.destination[i].toDouble();
      final dy = y.destination[i].toDouble();
      _drawSliceGuideLine(canvas, Offset(dx, 0), Offset(dx, size.height));
      _drawSliceGuideLine(canvas, Offset(0, dy), Offset(size.width, dy));
    }
  }
}

class _BubbleDestinationGuidePainter extends CustomPainter {
  /// Creates a painter for the red cell boundaries on the rendered bubble.
  const _BubbleDestinationGuidePainter({
    required this.image,
    required this.style,
  });

  final ui.Image image;
  final BubbleImageStyle style;

  @override
  void paint(Canvas canvas, Size size) {
    _BubbleImagePainter(
      image: image,
      style: style,
    ).paintSliceGuides(canvas, size);
  }

  @override
  bool shouldRepaint(covariant _BubbleDestinationGuidePainter oldDelegate) {
    return oldDelegate.image != image || oldDelegate.style != style;
  }
}

class _BubbleSourceGuidePainter extends CustomPainter {
  /// Creates a painter for the crop boundary and nine regions on the source image.
  const _BubbleSourceGuidePainter({required this.image, required this.style});

  final ui.Image image;
  final BubbleImageStyle style;

  @override
  void paint(Canvas canvas, Size size) {
    final imageSize = Size(image.width.toDouble(), image.height.toDouble());
    final fitted = applyBoxFit(BoxFit.contain, imageSize, size);
    final destination = Alignment.center.inscribe(
      fitted.destination,
      Offset.zero & size,
    );
    final source = Alignment.center.inscribe(
      fitted.source,
      Offset.zero & imageSize,
    );
    canvas.drawImageRect(
      image,
      source,
      destination,
      Paint()..filterQuality = FilterQuality.medium,
    );

    // Use the renderer's pixel-rounded slices so the editor matches the bubble.
    final layout = _BubbleImagePainter(
      image: image,
      style: style,
    )._buildSliceLayout(image, style);
    final scaleX = destination.width / image.width;
    final scaleY = destination.height / image.height;
    final crop = Rect.fromLTRB(
      destination.left + layout.srcX * scaleX,
      destination.top + layout.srcY * scaleY,
      destination.left + (layout.srcX + layout.srcWidth) * scaleX,
      destination.top + (layout.srcY + layout.srcHeight) * scaleY,
    );
    final left = crop.left + layout.leftCapWidth * scaleX;
    final right = crop.right - layout.rightCapWidth * scaleX;
    final top = crop.top + layout.topCapHeight * scaleY;
    final bottom = crop.bottom - layout.bottomCapHeight * scaleY;
    canvas.drawPath(
      Path()
        ..fillType = PathFillType.evenOdd
        ..addRect(destination)
        ..addRect(crop),
      Paint()..color = const Color(0x88000000),
    );
    canvas.drawRect(
      crop,
      Paint()
        ..color = const Color(0xFFFFFFFF)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1,
    );
    // Each cut crosses the entire retained image, producing all nine regions.
    const gridColor = Color(0xFF29B6F6);
    _drawSliceGuideLine(
      canvas,
      Offset(left, crop.top),
      Offset(left, crop.bottom),
      color: gridColor,
    );
    _drawSliceGuideLine(
      canvas,
      Offset(right, crop.top),
      Offset(right, crop.bottom),
      color: gridColor,
    );
    _drawSliceGuideLine(
      canvas,
      Offset(crop.left, top),
      Offset(crop.right, top),
      color: gridColor,
    );
    _drawSliceGuideLine(
      canvas,
      Offset(crop.left, bottom),
      Offset(crop.right, bottom),
      color: gridColor,
    );
  }

  @override
  bool shouldRepaint(covariant _BubbleSourceGuidePainter oldDelegate) {
    return oldDelegate.image != image || oldDelegate.style != style;
  }
}

/// Paints one nine-slice boundary in red with a white edge so it stays visible.
void _drawSliceGuideLine(
  Canvas canvas,
  Offset start,
  Offset end, {
  Color color = const Color(0xFFFF1744),
}) {
  final halo = Paint()
    ..color = const Color(0xFFFFFFFF)
    ..strokeWidth = 3
    ..style = PaintingStyle.stroke
    ..strokeCap = StrokeCap.square;
  final line = Paint()
    ..color = color
    ..strokeWidth = 1.6
    ..style = PaintingStyle.stroke
    ..strokeCap = StrokeCap.square;
  canvas.drawLine(start, end, halo);
  canvas.drawLine(start, end, line);
}
