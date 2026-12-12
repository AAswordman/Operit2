import 'dart:typed_data';
import 'dart:collection';
import 'dart:js_interop';
import 'dart:ui_web' as ui_web;
import 'package:flutter/widgets.dart';
import 'package:web/web.dart' as web;
import 'package:video_player/video_player.dart';

import 'media_info_dummy.dart';
import 'live_video.dart';
import 'stream_video_source.dart';

/// Owns a browser decoder and canvas while leaving decoded frames in browser-managed memory.
class _BrowserLiveVideo extends FvpLiveVideo {
  /// Registers one reusable Flutter platform-view factory rather than one factory per session.
  _BrowserLiveVideo() : super.platform() {
    if (!_registered) {
      ui_web.platformViewRegistry.registerViewFactory('fvp.live.video',
          (int viewId, {Object? params}) => _surfaces[params]!);
      _registered = true;
    }
  }
  static bool _registered = false;
  static int _nextId = 0;
  static final _surfaces = <int, web.HTMLCanvasElement>{};
  final _id = _nextId++;
  web.VideoDecoder? _native;
  web.HTMLCanvasElement? _canvas;
  web.CanvasRenderingContext2D? _drawing;
  String? _error, _profile;
  bool _closed = false;
  final Stopwatch _clock = Stopwatch()..start();
  int _outputs = 0, _resets = 0, _dropped = 0;
  bool _needsKey = true;
  int _accepted = 0, _retired = 0;
  final _pending = Queue<({int ticket, int pts, int arrived})>();
  @override
  int? get textureId => null;
  @override
  String? get error => _error;
  @override
  String? get decoder => _profile == null ? null : 'WebCodecs $_profile';

  /// Allocates the video target without waiting for an encoded frame or reading pixels back.
  @override
  Future<void> open(
      {required String codec, required int width, required int height}) async {
    if (_closed || _native != null)
      throw StateError('Video presenter is already opened or closed');
    if (codec != 'h264')
      throw UnsupportedError('The browser presenter requires H.264');
    final canvas = web.HTMLCanvasElement()
      ..width = width
      ..height = height;
    canvas.style.width = '100%';
    canvas.style.height = '100%';
    canvas.style.pointerEvents = 'none';
    _canvas = canvas;
    _drawing = canvas.getContext(
            '2d', {'alpha': false, 'desynchronized': true}.jsify())
        as web.CanvasRenderingContext2D;
    _surfaces[_id] = canvas;
    _native = web.VideoDecoder(web.VideoDecoderInit(
      output: ((web.VideoFrame frame) {
        try {
          if (!_closed) {
            ++_outputs;
            _drawing!.drawImage(frame, 0, 0, canvas.width, canvas.height);
            while (
                _pending.isNotEmpty && _pending.first.pts <= frame.timestamp) {
              _retired = _pending.removeFirst().ticket;
            }
            onProgress?.call();
          }
        } finally {
          frame.close();
        }
      }).toJS,
      error: ((web.DOMException failure) {
        if (_closed) return;
        _error = '${failure.name}: ${failure.message}';
        notifyListeners();
      }).toJS,
    ));
  }

  /// Reads the AVC profile from Annex-B SPS bytes without guessing codec compatibility.
  String _configuration(Uint8List bytes) {
    for (var offset = 0; offset + 7 < bytes.length; offset++) {
      if (bytes[offset] != 0 || bytes[offset + 1] != 0) continue;
      final int header;
      if (bytes[offset + 2] == 1) {
        header = offset + 3;
      } else if (bytes[offset + 2] == 0 && bytes[offset + 3] == 1) {
        header = offset + 4;
      } else {
        continue;
      }
      if (header + 3 < bytes.length && bytes[header] & 31 == 7) {
        return 'avc1.${bytes.sublist(header + 1, header + 4).map((byte) => byte.toRadixString(16).padLeft(2, '0')).join()}';
      }
    }
    throw StateError(
        'A random-access video packet must contain H.264 SPS configuration');
  }

  /// Submits Annex-B access units with their original capture presentation timestamps.
  @override
  void append(Uint8List bytes, {required int ptsUs, required bool keyFrame}) {
    final native = _native;
    if (_closed || native == null)
      throw StateError('Video presenter is closed');
    if (_pending.length >= 8 || queuedMilliseconds > 250) reset();
    final ticket = ++_accepted;
    if (_needsKey && !keyFrame) {
      _retired = ticket;
      onProgress?.call();
      return;
    }
    if (_profile == null) {
      if (!keyFrame)
        throw StateError('The first video packet must be a key frame');
      _profile = _configuration(bytes);
      native.configure(web.VideoDecoderConfig(
          codec: _profile!,
          codedWidth: _canvas!.width,
          codedHeight: _canvas!.height,
          hardwareAcceleration: 'prefer-hardware',
          optimizeForLatency: true));
    }
    _needsKey = false;
    _pending
        .add((ticket: ticket, pts: ptsUs, arrived: _clock.elapsedMilliseconds));
    native.decode(web.EncodedVideoChunk(web.EncodedVideoChunkInit(
        type: keyFrame ? 'key' : 'delta', timestamp: ptsUs, data: bytes.toJS)));
  }

  /// Clears browser reference pictures and requires a replacement key frame.
  @override
  void reset() {
    if (_closed) return;
    _native?.reset();
    ++_resets;
    _dropped += _pending.length;
    _pending.clear();
    _retired = _accepted;
    _profile = null;
    _needsKey = true;
    onProgress?.call();
  }

  /// Exposes browser overload recovery to the remote feedback loop.
  @override
  bool get needsKeyFrame => _needsKey;

  /// Measures pending media time without allocating decoded image buffers in Dart.
  @override
  int get queuedMilliseconds => _pending.isEmpty
      ? 0
      : (_clock.elapsedMilliseconds - _pending.first.arrived).clamp(0, 60000);

  /// Reports output progress separately from explicit prediction-chain discards.
  @override
  ({int outputs, int resets, int dropped, int outstanding, int submitted, int coalesced}) get progress => (
        outputs: _outputs,
        resets: _resets,
        dropped: _dropped,
        outstanding: _pending.length, submitted: _outputs, coalesced: 0
      );

  /// Reports actual browser output or explicit decoder discards as cumulative input retirement.
  @override
  int get retiredPackets => _retired;

  /// Embeds the browser canvas inside the same input geometry used by native texture viewers.
  @override
  Widget buildView() =>
      HtmlElementView(viewType: 'fvp.live.video', creationParams: _id);

  /// Releases browser codec ownership and removes the canvas from the shared view registry.
  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    onProgress = null;
    if (_native != null && _native!.state != 'closed') _native!.close();
    _native = null;
    _surfaces.remove(_id);
    _canvas?.remove();
    _canvas = null;
    _drawing = null;
  }
}

/// A dummy class for web
class MdkVideoPlayerPlatform {
  /// Writes VFS frames to OPFS and lets the browser decoder retain the file object.
  static Future<FvpStreamVideoSource> createStreamVideoSource(Stream<Uint8List> bytes) async {
    final root = await web.window.navigator.storage.getDirectory().toDart;
    final name = 'fvp-stream-${web.window.crypto.randomUUID()}';
    final file = await root.getFileHandle(name, web.FileSystemGetFileOptions(create: true)).toDart;
    try {
      final writer = await file.createWritable().toDart;
      try {
        await for (final chunk in bytes) { await writer.write(chunk.toJS).toDart; }
        await writer.close().toDart;
      } catch (_) {
        await writer.abort().toDart;
        rethrow;
      }
      final url = web.URL.createObjectURL(await file.getFile().toDart);
      return FvpStreamVideoSource(
        VideoPlayerController.networkUrl(Uri.parse(url), videoPlayerOptions: VideoPlayerOptions(allowBackgroundPlayback: true)),
        () async { web.URL.revokeObjectURL(url); await root.removeEntry(name).toDart; },
      );
    } catch (_) {
      await root.removeEntry(name).toDart;
      rethrow;
    }
  }
  /// Presents timestamped video through the browser's native low-latency codec API.
  static FvpLiveVideo createLiveVideo() => _BrowserLiveVideo();
  static void registerVideoPlayerPlatformsWith({dynamic options}) {}

  // for FVPController
  bool isLive(int playerId) {
    return false;
  }

  MediaInfo? getMediaInfo(int playerId) {
    return null;
  }

  void setProperty(int playerId, String name, String value) {}

  void setAudioDecoders(int playerId, List<String> value) {}

  void setVideoDecoders(int playerId, List<String> value) {}

  void record(int playerId, {String? to, String? format}) {}

  Future<Uint8List?> snapshot(int playerId, {int? width, int? height}) async {
    return null;
  }

  void setRange(int playerId, {required int from, int to = -1}) {}

  void setBufferRange(
    int playerId, {
    int min = -1,
    int max = -1,
    bool drop = false,
  }) {}

  Future<void> fastSeekTo(int playerId, Duration position) async {}

  Future<void> step(int playerId, int frames) async {}

  void setBrightness(int playerId, double value) {}

  void setContrast(int playerId, double value) {}

  void setHue(int playerId, double value) {}

  void setSaturation(int playerId, double value) {}

  void setProgram(int playerId, int programId) {}

  void setAudioTracks(int playerId, List<int> value) {}

  List<int>? getActiveAudioTracks(int playerId) {
    return null;
  }

  void setVideoTracks(int playerId, List<int> value) {}

  List<int>? getActiveVideoTracks(int playerId) {
    return null;
  }

  void setSubtitleTracks(int playerId, List<int> value) {}

  List<int>? getActiveSubtitleTracks(int playerId) {
    return null;
  }

  void setExternalAudio(int playerId, String uri) {}

  void setExternalVideo(int playerId, String uri) {}

  void setExternalSubtitle(int playerId, String uri) {}

  void onSubtitleText(
    int playerId,
    void Function(double start, double end, List<String> text)? callback,
  ) {}
}
