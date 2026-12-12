import 'dart:typed_data';

import 'package:video_player/video_player.dart';

import 'video_player_mdk.dart'
    if (dart.library.js_interop) 'video_player_dummy.dart';

/// Owns a controller and the seekable platform file backing its input stream.
class FvpStreamVideoSource {
  /// Transfers platform file ownership to the playback request.
  FvpStreamVideoSource(this.controller, this.disposeSource);
  final VideoPlayerController controller;
  final Future<void> Function() disposeSource;

  /// Stages bounded VFS frames through the existing platform video adapter.
  static Future<FvpStreamVideoSource> open(Stream<Uint8List> bytes) =>
      MdkVideoPlayerPlatform.createStreamVideoSource(bytes);
}
