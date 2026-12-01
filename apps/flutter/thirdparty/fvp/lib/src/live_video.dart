import 'dart:typed_data';
import 'package:flutter/widgets.dart';
import 'video_player_mdk.dart'
    if (dart.library.js_interop) 'video_player_dummy.dart'
    if (dart.library.html) 'video_player_dummy.dart';

/// Presents externally supplied H.264 access units through the platform video backend.
abstract class FvpLiveVideo extends ChangeNotifier {
  /// Creates a presenter through the plugin's existing platform distribution boundary.
  factory FvpLiveVideo() => MdkVideoPlayerPlatform.createLiveVideo();

  /// Allows a platform implementation to own the decoder and native rendering surface.
  FvpLiveVideo.platform();

  /// Delivers decoder progress independently of widget rebuild notifications.
  VoidCallback? onProgress;

  /// Separates codec output and discarded chains from input retirement.
  ({int outputs, int resets, int dropped, int outstanding, int submitted, int coalesced}) get progress =>
      (outputs: 0, resets: 0, dropped: 0, outstanding: 0, submitted: 0, coalesced: 0);

  int? get textureId;
  String? get error;
  String? get decoder;

  /// Configures hardware-only low-latency decode without waiting for the first packet.
  Future<void> open(
      {required String codec, required int width, required int height});

  /// Submits compressed data while retaining native decoder backpressure.
  void append(Uint8List bytes, {required int ptsUs, required bool keyFrame});

  /// Clears prediction references when a source stream discontinuity is reported.
  void reset();

  /// Requests an IDR after the receiver discards an overloaded prediction chain.
  bool get needsKeyFrame;

  /// Reports the local age of unresolved compressed input for receiver feedback.
  int get queuedMilliseconds;

  /// Counts compressed inputs consumed or discarded by the decoder, independently of presentation.
  int get retiredPackets;

  /// Builds the native video surface without copying decoded pixels into Dart.
  Widget buildView();

  /// Stops the decoder and awaits native texture release.
  Future<void> close();
}
