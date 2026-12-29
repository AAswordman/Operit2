// ignore_for_file: file_names
import 'dart:ui';
import 'dart:math' as math;

/// Maps letterboxed and zoomed viewer coordinates to the original native input surface.
class DeviceSurfaceGeometry {
  /// Computes a contained source rectangle without treating display pixels as input pixels.
  DeviceSurfaceGeometry({
    required this.viewport,
    required this.source,
    bool fill = false,
    double zoom = 1,
    Offset pan = Offset.zero,
  }) {
    final fit = fill ? math.max : math.min;
    final scale =
        fit(viewport.width / source.width, viewport.height / source.height) *
        zoom;
    final size = Size(source.width * scale, source.height * scale);
    if (fill) {
      final maxX = math.max(0.0, (size.width - viewport.width) / 2);
      final maxY = math.max(0.0, (size.height - viewport.height) / 2);
      pan = Offset(pan.dx.clamp(-maxX, maxX), pan.dy.clamp(-maxY, maxY));
    }
    rect = Rect.fromCenter(
      center: viewport.center(Offset.zero) + pan,
      width: size.width,
      height: size.height,
    );
  }
  final Size viewport, source;
  late final Rect rect;

  /// Rejects letterbox input and retains exact source coordinates after resizing or zooming.
  Offset? toSource(Offset point, {bool clamp = false}) {
    if (!clamp && !rect.contains(point)) return null;
    return Offset(
      ((point.dx - rect.left) / rect.width * source.width).clamp(
        0,
        source.width - 1,
      ),
      ((point.dy - rect.top) / rect.height * source.height).clamp(
        0,
        source.height - 1,
      ),
    );
  }

  /// Places the local trackpad cursor in the same transformed rectangle as the frame.
  Offset toViewer(Offset point) => Offset(
    rect.left + point.dx / source.width * rect.width,
    rect.top + point.dy / source.height * rect.height,
  );
}
