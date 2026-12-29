import 'dart:async';

import 'package:video_player/video_player.dart';

final _videoOnly = Object();

/// Open a silent preview with the requested short edge in physical pixels.
/// Scope both options to this initialization, even with concurrent players.
Future<void> initializeSilentPreview(
  VideoPlayerController controller, {
  required int shortEdgePixels,
}) {
  if (shortEdgePixels <= 0) {
    throw ArgumentError.value(shortEdgePixels, 'shortEdgePixels');
  }
  return runZoned(
    controller.initialize,
    zoneValues: {_videoOnly: shortEdgePixels},
  );
}

int? get silentPreviewPixels => Zone.current[_videoOnly] as int?;
