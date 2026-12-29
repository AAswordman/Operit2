// ignore_for_file: file_names
import 'dart:async';
import 'dart:collection';
import 'dart:ui' as ui;
import 'package:flutter/foundation.dart';
import 'package:fvp/fvp.dart';
import '../../l10n/AppLocalization.dart';
import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../link/CoreLinkProtocol.dart';
import '../link/CoreLinkCodec.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../proxy/generated/CoreProxyModels.g.dart';

/// Retains native cursor planes outside the video decoder and widget rebuild path.
class DeviceSurfaceCursor {
  /// Binds a source position to immutable color and inversion images.
  const DeviceSurfaceCursor(this.state, this.image, this.invert);
  final RuntimeDeviceVideoCursor state;
  final ui.Image? image, invert;
}

/// Owns the video and manual input for one explicit target at a time.
class DeviceSurfaceController extends ChangeNotifier {
  /// Binds calls to the artifact owner and starts with the chosen desktop or window.
  DeviceSurfaceController({
    required this.nodeId,
    required String? windowId,
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
    FvpLiveVideo Function()? createPresenter,
    bool useSnapshots = false,
  }) : _windowId = windowId,
       _useSnapshots = useSnapshots,
       _service = clients.servicesRuntimeDeviceSurfaceService,
       _createPresenter = createPresenter ?? FvpLiveVideo.new;

  final String? nodeId;
  String? _windowId;
  String? get windowId => _windowId;
  final GeneratedServicesRuntimeDeviceSurfaceServiceCoreProxy _service;
  final FvpLiveVideo Function() _createPresenter;
  FvpLiveVideo? presenter;
  bool _useSnapshots;
  bool get useSnapshots => _useSnapshots;
  final snapshot = ValueNotifier<ui.Image?>(null);
  final cursor = ValueNotifier<DeviceSurfaceCursor?>(null);
  String cursorMode = 'embedded';
  RuntimeDeviceVideoCursor? _sourceCursor;
  ui.Image? _cursorImage, _cursorInvert;
  int _cursorGeneration = 0;
  RuntimeDeviceSurfaceCapabilities? capabilities;
  int sourceWidth = 0, sourceHeight = 0;
  int maxWidth = 2560, maxFps = 60, bandwidthKbps = 12000;
  int _effectiveFps = 60, _effectiveBitrateKbps = 12000;
  int _thermalStatus = 0;

  /// Captures the current native target independently of the live video stream.
  Future<RuntimeDeviceFrame> captureFrame() => _service.captureDeviceFrame(
    windowId: windowId,
    maxWidth: maxWidth,
    quality: 90,
    targetNodeId: nodeId,
  );

  /// Switches between the native video stream and periodic native screenshots.
  void setSnapshotMode(bool enabled) {
    if (_disposed || _useSnapshots == enabled) return;
    _useSnapshots = enabled;
    _setSnapshot(null);
    presenter = null;
    unawaited(stopControl());
    retry();
  }

  /// Bounds requested FPS by the owning device's capture contract.
  int get frameRateLimit => (capabilities?.maxFps ?? 120).clamp(1, 120);

  /// Preserves device and thermal limits when settings change during playback.
  int get _frameRateBudget => maxFps
      .clamp(1, frameRateLimit)
      .clamp(
        1,
        _thermalStatus >= 4
            ? 8
            : _thermalStatus >= 3
            ? 15
            : frameRateLimit,
      );
  String? error;
  String? controlError;
  bool _interactive = true,
      switchingWindow = false,
      _paused = true,
      _disposed = false,
      _capturing = false;
  Timer? _inputTimer;
  StreamIterator<RuntimeDeviceVideoEvent>? _video;
  VoidCallback? _sendVideoFeedback;
  int _generation = 0;
  StreamController<Uint8List>? _input;
  Future<void>? _controlCompletion;
  int _inputBatch = 0;
  final Stopwatch _motionLog = Stopwatch();
  String? _rejectedInputReason;

  /// Decodes a bounded cursor plane without reading back the video texture.
  Future<ui.Image> _cursorPlane(Uint8List bytes, int width, int height) {
    final completion = Completer<ui.Image>();
    ui.decodeImageFromPixels(
      bytes,
      width,
      height,
      ui.PixelFormat.rgba8888,
      completion.complete,
    );
    return completion.future;
  }

  /// Keeps position events independent of shape decoding and session replacement.
  Future<void> _updateCursor(RuntimeDeviceVideoCursor state) async {
    _sourceCursor = state;
    if (state.rgba.isNotEmpty) {
      if (state.width <= 0 ||
          state.height <= 0 ||
          state.width > 256 ||
          state.height > 256 ||
          state.rgba.length != state.width * state.height * 4 ||
          state.invert.length != state.rgba.length) {
        throw StateError('Invalid source cursor shape');
      }
      final generation = ++_cursorGeneration;
      final image = await _cursorPlane(state.rgba, state.width, state.height);
      final inverted = await _cursorPlane(
        state.invert,
        state.width,
        state.height,
      );
      if (_disposed || generation != _cursorGeneration) {
        image.dispose();
        inverted.dispose();
        return;
      }
      _cursorImage?.dispose();
      _cursorInvert?.dispose();
      _cursorImage = image;
      _cursorInvert = inverted;
    }
    if (!_disposed)
      cursor.value = DeviceSurfaceCursor(
        _sourceCursor!,
        _cursorImage,
        _cursorInvert,
      );
  }

  /// Releases cursor images when the owning capture subscription ends.
  void _clearCursor() {
    ++_cursorGeneration;
    _sourceCursor = null;
    _cursorImage?.dispose();
    _cursorImage = null;
    _cursorInvert?.dispose();
    _cursorInvert = null;
    if (!_disposed) cursor.value = null;
  }

  /// Identifies the owner and capture target consistently in input diagnostics.
  String get _inputTarget =>
      'node=${nodeId ?? "local"} window=${windowId?.startsWith('moss-codex:') == true ? "Codex" : windowId ?? "desktop"}';

  /// Indicates that the generated input channel is listening for this target.
  bool get controlling => _input?.hasListener == true;

  /// Indicates that the viewer is waiting for the input channel to open.
  bool get connectingControl => _input != null && !controlling;

  /// Prevents another takeover until the previous reverse stream has completed cleanup.
  bool get releasingControl => _input == null && _controlCompletion != null;
  final Queue<Map<String, Object?>> _ordered = Queue();
  Map<String, Object?>? _move;

  /// Allows short focus changes to release pressed input without restarting video.
  void setInteractive(bool interactive) {
    if (_disposed || _interactive == interactive) return;
    _interactive = interactive;
    if (!interactive) releaseInput();
  }

  /// Changes the window only after the old target has returned its input lease.
  Future<bool> switchWindow(String? windowId) async {
    if (_disposed || switchingWindow || _windowId == windowId) return false;
    switchingWindow = true;
    ++_generation;
    _cancelVideo();
    presenter = null;
    _setSnapshot(null);
    notifyListeners();
    await stopControl();
    if (_disposed) return false;
    _windowId = windowId;
    error = null;
    controlError = null;
    switchingWindow = false;
    unawaited(_capture());
    notifyListeners();
    return true;
  }

  /// Stops invisible capture and returns manual input ownership to automation.
  void setActive(bool active) {
    if (_disposed || _paused == !active) return;
    _paused = !active;
    ++_generation;
    _cancelVideo();
    if (_paused) {
      _setSnapshot(null);
      unawaited(stopControl());
    } else if (error == null) {
      unawaited(_capture());
    }
    notifyListeners();
  }

  /// Restarts only after an explicit retry following a route or provider failure.
  void retry() {
    error = null;
    ++_generation;
    _cancelVideo();
    if (!_paused) unawaited(_capture());
    notifyListeners();
  }

  /// Reopens the negotiated resolution while applying rate changes to the running encoder.
  void applyVideoSettings({required int previousWidth}) {
    maxFps = maxFps.clamp(1, frameRateLimit);
    if (maxWidth != previousWidth) {
      ++_generation;
      _cancelVideo();
      if (!_paused) unawaited(_capture());
    }
    _effectiveFps = _frameRateBudget;
    _effectiveBitrateKbps = bandwidthKbps;
    _sendVideoFeedback?.call();
    notifyListeners();
  }

  /// Propagates asynchronous hardware decoder failures and releases manual input ownership.
  void _decoderChanged() {
    if (_disposed) return;
    if (presenter?.error != null) {
      error = presenter!.error;
      _cancelVideo();
      unawaited(stopControl());
    }
    notifyListeners();
  }

  /// Cancels a static or stalled Watch immediately, without waiting for another frame.
  void _cancelVideo() {
    final video = _video;
    _video = null;
    if (video != null) unawaited(video.cancel());
  }

  /// Collects continuously pushed access units with independent, coalesced decoder feedback.
  Future<void> _capture() async {
    if (_disposed || _paused || switchingWindow || _capturing || error != null) {
      return;
    }
    _capturing = true;
    final generation = _generation;
    if (_useSnapshots) {
      await _captureSnapshots(generation);
      return;
    }
    FvpLiveVideo? renderer;
    StreamIterator<RuntimeDeviceVideoEvent>? video;
    StreamController<RuntimeDeviceVideoFeedback>? feedback;
    Future<void>? feedbackCompletion;
    Timer? feedbackTimer;
    final pending = Queue<({int sequence, int ticket})>();
    var submitted = 0, retired = 0;
    int? epoch;
    var waitingForKey = true;
    bool active() =>
        !_disposed && !_paused && generation == _generation && error == null;
    try {
      capabilities ??= await _service.deviceSurfaceCapabilities(
        targetNodeId: nodeId,
      );
      if (!active()) return;
      maxFps = maxFps.clamp(1, frameRateLimit);
      _thermalStatus = 0;
      _effectiveFps = _frameRateBudget;
      _effectiveBitrateKbps = bandwidthKbps;
      video = StreamIterator(
        _service.watchDeviceVideo(
          windowId: windowId,
          maxWidth: maxWidth,
          fps: _effectiveFps,
          bitrateKbps: _effectiveBitrateKbps,
          targetNodeId: nodeId,
        ),
      );
      _video = video;
      while (active() && await video.moveNext()) {
        if (!active()) break;
        final event = video.current;
        switch (event.kind) {
          case 'opened':
            if (renderer != null)
              throw StateError('Duplicate video open notification');
            final session = event.session!;
            final native = _createPresenter();
            renderer = native;
            native.addListener(_decoderChanged);
            await native.open(
              codec: session.codec,
              width: session.width,
              height: session.height,
            );
            if (native.error != null) throw StateError(native.error!);
            if (!active()) break;
            cursorMode = session.cursorMode;
            sourceWidth = session.sourceWidth;
            sourceHeight = session.sourceHeight;
            presenter = native;
            final clock = Stopwatch()..start();
            var lastSent = -1000,
                lastRetired = -1,
                lastKey = false,
                lastFps = 0,
                lastBitrate = 0;
            var lastProgress = native.progress;
            final updates = StreamController<RuntimeDeviceVideoFeedback>();
            feedback = updates;

            /// Emits only the latest progress while the reverse-stream writer has capacity.
            void sendFeedback() {
              if (!active() ||
                  updates.isClosed ||
                  !updates.hasListener ||
                  updates.isPaused)
                return;
              final int consumed;
              try {
                consumed = native.retiredPackets;
              } catch (failure) {
                error = '$failure';
                _cancelVideo();
                unawaited(stopControl());
                notifyListeners();
                return;
              }
              while (pending.isNotEmpty &&
                  (pending.first.ticket == 0 ||
                      pending.first.ticket <= consumed)) {
                retired = pending.removeFirst().sequence;
              }
              final needsKey = waitingForKey || native.needsKeyFrame;
              final progress = native.progress;
              if (progress == lastProgress &&
                  retired == lastRetired &&
                  needsKey == lastKey &&
                  _effectiveFps == lastFps &&
                  _effectiveBitrateKbps == lastBitrate &&
                  clock.elapsedMilliseconds - lastSent < 1000)
                return;
              lastProgress = progress;
              lastRetired = retired;
              lastKey = needsKey;
              lastFps = _effectiveFps;
              lastBitrate = _effectiveBitrateKbps;
              lastSent = clock.elapsedMilliseconds;
              updates.add(
                RuntimeDeviceVideoFeedback(
                  ready: true,
                  retiredSequence: retired,
                  decodedOutputs: native.progress.outputs,
                  submittedOutputs: native.progress.submitted,
                  coalescedOutputs: native.progress.coalesced,
                  decoderResets: native.progress.resets,
                  discardedOutputs: native.progress.dropped,
                  decoderQueueMs: native.queuedMilliseconds,
                  requestKeyFrame: needsKey,
                  fps: lastFps,
                  bitrateKbps: lastBitrate,
                ),
              );
            }
            updates.onListen = () => scheduleMicrotask(sendFeedback);
            updates.onResume = () => scheduleMicrotask(sendFeedback);
            _sendVideoFeedback = sendFeedback;
            native.onProgress = sendFeedback;
            feedbackCompletion = _service
                .submitDeviceVideoFeedback(
                  sessionId: session.sessionId,
                  feedbackToken: event.feedbackToken!,
                  feedback: updates.stream,
                  targetNodeId: nodeId,
                )
                .catchError((Object failure, StackTrace stack) {
                  if (active()) {
                    error = '$failure';
                    _cancelVideo();
                    unawaited(stopControl());
                  }
                });
            feedbackTimer = Timer.periodic(
              const Duration(seconds: 1),
              (_) => sendFeedback(),
            );
            notifyListeners();
          case 'packet':
            final native = renderer;
            if (native == null || feedback == null)
              throw StateError('Video arrived before decoder readiness');
            if (epoch != event.epoch) {
              if (epoch != null) native.reset();
              epoch = event.epoch;
              waitingForKey = true;
            }
            final packet = event.packet!;
            if (waitingForKey && !packet.keyFrame) {
              pending.add((sequence: packet.sequence, ticket: 0));
            } else {
              native.append(
                packet.data,
                ptsUs: packet.ptsUs,
                keyFrame: packet.keyFrame,
              );
              pending.add((sequence: packet.sequence, ticket: ++submitted));
              waitingForKey = false;
              if (sourceWidth != event.sourceWidth ||
                  sourceHeight != event.sourceHeight) {
                sourceWidth = event.sourceWidth;
                sourceHeight = event.sourceHeight;
                notifyListeners();
              }
            }
            _thermalStatus = event.thermalStatus;
            _effectiveFps = _frameRateBudget;
            _sendVideoFeedback?.call();
          case 'cursor':
            await _updateCursor(event.cursor!);
          case 'failed':
            throw StateError(event.error ?? 'Device video failed');
          default:
            throw StateError('Unknown video notification: ${event.kind}');
        }
      }
      if (active()) throw StateError('Device video subscription ended');
    } catch (failure) {
      if (active()) error = '$failure';
      if (!_disposed && generation == _generation && error != null) {
        unawaited(stopControl());
        notifyListeners();
      }
    } finally {
      feedbackTimer?.cancel();
      _clearCursor();
      _sendVideoFeedback = null;
      if (identical(_video, video)) {
        _video = null;
        await video?.cancel();
      }
      if (feedback != null) unawaited(feedback.close());
      if (identical(presenter, renderer)) presenter = null;
      if (renderer != null) {
        renderer.onProgress = null;
        renderer.removeListener(_decoderChanged);
        try {
          await renderer.close();
        } catch (failure) {
          if (!_disposed) {
            error = AppLocalizationContext.current
                .deviceSurfaceReleaseDecoderFailed('$failure');
          }
        } finally {
          renderer.dispose();
        }
      }
      _capturing = false;
      if (!_disposed && !_paused && !switchingWindow && error == null)
        unawaited(_capture());
      if (!_disposed) notifyListeners();
      // A draining feedback writer must not hold the local decoder or prevent a new target.
      await feedbackCompletion;
    }
  }

  /// Requests one bounded image at a time while the snapshot viewer is visible.
  Future<void> _captureSnapshots(int generation) async {
    bool active() => !_disposed && !_paused && generation == _generation;
    final firstFrame = Stopwatch()..start();
    try {
      capabilities ??= await _service.deviceSurfaceCapabilities(
        targetNodeId: nodeId,
      );
      while (active()) {
        final frame = await _service.captureDeviceFrame(
          windowId: windowId,
          maxWidth: 1280,
          quality: 76,
          targetNodeId: nodeId,
        );
        if (!active()) return;
        if (frame.sourceWidth <= 0 || frame.sourceHeight <= 0) {
          throw StateError('Invalid device screenshot geometry');
        }
        final codec = await ui.instantiateImageCodec(frame.data);
        final ui.Image image;
        try {
          image = (await codec.getNextFrame()).image;
        } finally {
          codec.dispose();
        }
        if (!active()) {
          image.dispose();
          return;
        }
        final geometryChanged =
            snapshot.value == null ||
            sourceWidth != frame.sourceWidth ||
            sourceHeight != frame.sourceHeight;
        sourceWidth = frame.sourceWidth;
        sourceHeight = frame.sourceHeight;
        _setSnapshot(image);
        if (firstFrame.isRunning) {
          firstFrame.stop();
          ClientLogger.i(
            'First snapshot $_inputTarget elapsedMs=${firstFrame.elapsedMilliseconds} '
            'source=${frame.sourceWidth}x${frame.sourceHeight}',
            tag: 'DeviceSurface',
          );
        }
        if (geometryChanged) notifyListeners();
        await Future<void>.delayed(const Duration(milliseconds: 350));
      }
    } catch (failure) {
      if (active()) {
        error = failure is CoreLinkError ? failure.message : '$failure';
        ClientLogger.e(
          'Snapshot failed $_inputTarget beforeFirstFrame=${firstFrame.isRunning}',
          tag: 'DeviceSurface',
          error: failure,
        );
        _setSnapshot(null);
        unawaited(stopControl());
        notifyListeners();
      }
    } finally {
      _capturing = false;
      if (!_disposed && !_paused && !switchingWindow && error == null) {
        unawaited(_capture());
      }
    }
  }

  void _setSnapshot(ui.Image? image) {
    final previous = snapshot.value;
    snapshot.value = image;
    previous?.dispose();
  }

  /// Opens one ordered input stream; the owner Host grants exclusive manual control.
  void startControl() {
    if (_disposed ||
        !_interactive ||
        switchingWindow ||
        _controlCompletion != null ||
        _paused ||
        error != null) {
      ClientLogger.w(
        'Takeover ignored $_inputTarget interactive=$_interactive paused=$_paused '
        'switching=$switchingWindow pending=${_controlCompletion != null} error=$error',
        tag: 'DeviceSurface',
      );
      return;
    }
    ClientLogger.i('Opening input $_inputTarget', tag: 'DeviceSurface');
    _inputBatch = 0;
    _motionLog.reset();
    _rejectedInputReason = null;
    late final StreamController<Uint8List> input;
    input = StreamController<Uint8List>(
      onListen: () => scheduleMicrotask(() {
        if (_disposed || !identical(_input, input)) return;
        ClientLogger.i(
          'Input channel listening $_inputTarget',
          tag: 'DeviceSurface',
        );
        notifyListeners();
      }),
      onResume: _flush,
    );
    _input = input;
    controlError = null;
    _controlCompletion = _service
        .submitDeviceInputs(
          windowId: windowId,
          batches: input.stream,
          targetNodeId: nodeId,
        )
        .catchError((Object failure, StackTrace stack) {
          if (!_disposed) {
            ClientLogger.e(
              'Device input stream failed $_inputTarget batch=$_inputBatch',
              tag: 'DeviceSurface',
              error: failure,
              stackTrace: stack,
            );
            controlError = failure is CoreLinkError
                ? failure.message
                : '$failure';
          }
        })
        .whenComplete(() {
          ClientLogger.i(
            'Input channel closed $_inputTarget batch=$_inputBatch',
            tag: 'DeviceSurface',
          );
          _controlCompletion = null;
          _detachInput();
          if (!_disposed) notifyListeners();
        });
    notifyListeners();
  }

  /// Closes the caller-owned stream and waits for the owner to release held input.
  Future<void> stopControl() async {
    if (_detachInput() && !_disposed) notifyListeners();
    await _controlCompletion;
  }

  /// Clears the pending inputs and closes the stream exactly once.
  bool _detachInput() {
    final input = _input;
    if (input == null) return false;
    _input = null;
    _inputTimer?.cancel();
    _inputTimer = null;
    _ordered.clear();
    _move = null;
    unawaited(input.close());
    return true;
  }

  /// Explains an attempted interaction that cannot enter the input channel.
  bool checkInputReady() {
    if (_disposed) return false;
    if (controlling && _interactive) {
      _rejectedInputReason = null;
      return true;
    }
    final l10n = AppLocalizationContext.current;
    final reason = !_interactive
        ? l10n.deviceSurfaceInactiveReason
        : connectingControl
        ? l10n.deviceSurfaceConnectingControlReason
        : releasingControl
        ? l10n.deviceSurfaceReleasingControlReason
        : controlError ?? l10n.deviceSurfaceViewOnlyReason;
    if (_rejectedInputReason != reason) {
      _rejectedInputReason = reason;
      ClientLogger.w(
        'Input ignored $_inputTarget reason=$reason',
        tag: 'DeviceSurface',
      );
    }
    return false;
  }

  /// Coalesces motion while preserving every button and key transition in order.
  void send(Map<String, Object?> event) {
    if (!controlling || (!_interactive && event['type'] != 'release')) {
      if (event['type'] != 'release') checkInputReady();
      return;
    }
    if (event['type'] == 'pointer' && event['phase'] == 'move') {
      _move = event;
    } else {
      if (_move != null) {
        _ordered.add(_move!);
        _move = null;
      }
      _ordered.add(event);
    }
    if (_ordered.length > 120) {
      controlError =
          AppLocalizationContext.current.deviceSurfaceInputChannelBlocked;
      unawaited(stopControl());
      return;
    }
    if (event['type'] == 'release') {
      _inputTimer?.cancel();
      _inputTimer = null;
      _flush();
      return;
    }
    _inputTimer ??= Timer(const Duration(milliseconds: 4), () {
      _inputTimer = null;
      _flush();
    });
  }

  /// Sends bounded batches only while the generated reverse stream accepts input.
  void _flush() {
    final input = _input;
    if (input == null ||
        input.isPaused ||
        input.isClosed ||
        !input.hasListener) {
      return;
    }
    final events = <Map<String, Object?>>[];
    while (_ordered.isNotEmpty && events.length < 120) {
      events.add(_ordered.removeFirst());
    }
    if (_move != null) {
      events.add(_move!);
      _move = null;
    }
    if (events.isNotEmpty) {
      ++_inputBatch;
      final transitions = events.any(
        (event) =>
            event['type'] != 'scroll' &&
            (event['type'] != 'pointer' || event['phase'] != 'move'),
      );
      if (transitions ||
          !_motionLog.isRunning ||
          _motionLog.elapsedMilliseconds >= 1000) {
        ClientLogger.i(
          'Sending input $_inputTarget batch=$_inputBatch events=${events.length} '
          'kinds=${events.map((event) => event['type'] == 'pointer' ? 'pointer:${event['phase']}' : event['type']).join(",")}',
          tag: 'DeviceSurface',
        );
        _motionLog
          ..reset()
          ..start();
      }
      input.add(encodeCoreLink(events));
    }
  }

  /// Releases held local modifiers when focus leaves the remote surface.
  void releaseInput() => send({'type': 'release'});

  /// Disposes only this viewer connection, leaving source windows and applications running.
  @override
  void dispose() {
    _disposed = true;
    ++_generation;
    _cancelVideo();
    unawaited(stopControl());
    _clearCursor();
    cursor.dispose();
    snapshot.value?.dispose();
    snapshot.dispose();
    super.dispose();
  }
}
