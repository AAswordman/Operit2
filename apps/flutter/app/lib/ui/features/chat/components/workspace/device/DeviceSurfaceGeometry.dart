// ignore_for_file: file_names
import 'dart:ui';
import 'dart:math' as math;

/// Maps letterboxed and zoomed viewer coordinates to the original native input surface.
class DeviceSurfaceGeometry {
  /// Computes a contained source rectangle without treating display pixels as input pixels.
  DeviceSurfaceGeometry({
    required this.viewport,
    required this.source,
    double zoom = 1,
    Offset pan = Offset.zero,
  }) {
    final scale =
        math.min(
          viewport.width / source.width,
          viewport.height / source.height,
        ) *
        zoom;
    final size = Size(source.width * scale, source.height * scale);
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

  /// Reveals the area ahead of the cursor without panning past the source edges.
  Offset followCursor(Offset sourcePoint) {
    final point = toViewer(sourcePoint);

    /// Moves only the portion inside the edge margin that has content to reveal.
    double shift(double position, double extent, double start, double end) {
      final margin = math.min(48.0, extent * .12);
      if (position < margin && start < 0) {
        return math.min(margin - position, -start);
      }
      if (position > extent - margin && end > extent) {
        return math.max(extent - margin - position, extent - end);
      }
      return 0;
    }

    return Offset(
      shift(point.dx, viewport.width, rect.left, rect.right),
      shift(point.dy, viewport.height, rect.top, rect.bottom),
    );
  }

  /// Places the local trackpad cursor in the same transformed rectangle as the frame.
  Offset toViewer(Offset point) => Offset(
    rect.left + point.dx / source.width * rect.width,
    rect.top + point.dy / source.height * rect.height,
  );
}
