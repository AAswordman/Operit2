// ignore_for_file: file_names

import 'dart:async';
import 'dart:collection';

import 'package:flutter/foundation.dart';

/// Keeps compressed browser pixels separate from semantic session events.
class RuntimeBrowserSurfacePacket {
  /// Creates one independently decodable compositor image.
  const RuntimeBrowserSurfacePacket(this.data, this.width, this.height);

  final Uint8List data;
  final int width;
  final int height;
}

class _SurfaceViewer {
  final outstanding = Queue<({int sequence, int bytes})>();
  int bytes = 0, lastSent = 0, retired = 0, lastFeedbackMs = 0;
}

/// Shares capture while bounding each viewer's unretired binary Link payloads.
class RuntimeBrowserSurfaceStream {
  /// Injects the native source and existing browser event publisher.
  RuntimeBrowserSurfaceStream({
    required this.start,
    required this.stop,
    required this.publish,
    required this.reportError,
    int Function()? nowMillis,
  }) : _nowMillis = nowMillis;

  final Future<void> Function() start;
  final Future<void> Function() stop;
  final Future<void> Function(RuntimeBrowserSurfacePacket, int, List<String>)
  publish;
  final Future<void> Function(Object, List<String>) reportError;
  static const maxFrameBytes = 2 * 1024 * 1024;
  static const maxOutstandingBytes = 4 * 1024 * 1024;
  static const maxOutstandingFrames = 3;
  final _viewers = <String, _SurfaceViewer>{};
  final _clock = Stopwatch()..start();
  final int Function()? _nowMillis;

  /// Uses a local monotonic clock, allowing lease tests to control elapsed time.
  int get _now => _nowMillis?.call() ?? _clock.elapsedMilliseconds;
  RuntimeBrowserSurfacePacket? _latest;
  int _sequence = 0;
  bool _running = false, _publishing = false, _closed = false;
  Future<void> _lifecycle = Future<void>.value();
  Timer? _leaseTimer;

  /// Adds a visible viewer without restarting an existing native capture.
  Future<void> attach(String id) {
    if (_closed) throw StateError('Browser surface stream is closed');
    _viewers.putIfAbsent(id, _SurfaceViewer.new).lastFeedbackMs = _now;
    _leaseTimer ??= Timer.periodic(const Duration(seconds: 1), (_) => expire());
    _drain();
    return _synchronize();
  }

  /// Removes a viewer's credits immediately, even while publication is pending.
  Future<void> detach(String id) {
    _viewers.remove(id);
    return _synchronize();
  }

  /// Accepts cumulative decode retirement only for a frame admitted to this viewer.
  void feedback(String id, int sequence) {
    final viewer = _viewers[id];
    if (viewer == null) return;
    if (sequence > viewer.retired) {
      if (!viewer.outstanding.any((frame) => frame.sequence == sequence)) {
        throw StateError('Browser feedback acknowledges an unsent frame');
      }
      while (viewer.outstanding.isNotEmpty &&
          viewer.outstanding.first.sequence <= sequence) {
        viewer.bytes -= viewer.outstanding.removeFirst().bytes;
      }
      viewer.retired = sequence;
    }
    viewer.lastFeedbackMs = _now;
    _drain();
  }

  /// Retains only the latest independent image while network credits are exhausted.
  void offer(RuntimeBrowserSurfacePacket packet) {
    if (_closed || !_running || _viewers.isEmpty) return;
    if (packet.data.isEmpty ||
        packet.data.length > maxFrameBytes ||
        packet.width <= 0 ||
        packet.height <= 0) {
      unawaited(
        fail(StateError('Invalid or oversized browser compositor frame')),
      );
      return;
    }
    _latest = packet;
    ++_sequence;
    _drain();
  }

  /// Stops abandoned viewers after disconnect, including a static browser page.
  void expire() {
    final now = _now;
    final expired = _viewers.entries
        .where((entry) => now - entry.value.lastFeedbackMs >= 8000)
        .map((entry) => entry.key)
        .toList();
    for (final id in expired) {
      _viewers.remove(id);
    }
    if (expired.isNotEmpty) {
      unawaited(
        _report(StateError('Browser viewer feedback timed out'), expired),
      );
    }
    unawaited(_synchronize());
  }

  /// Terminates failed capture explicitly and reports it to its attached viewers.
  Future<void> fail(Object error) async {
    final viewers = _viewers.keys.toList();
    _viewers.clear();
    _latest = null;
    await _report(error, viewers);
    unawaited(_synchronize());
  }

  /// Reports terminal failures without letting a broken publisher prevent native cleanup.
  Future<void> _report(Object error, List<String> viewers) async {
    try {
      await reportError(error, viewers);
    } catch (reportFailure, stack) {
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: reportFailure,
          stack: stack,
          library: 'browser surface stream',
          context: ErrorDescription(
            'reporting a failed browser compositor stream',
          ),
        ),
      );
    }
  }

  /// Serializes native start/stop across rapid visibility changes.
  Future<void> _synchronize() {
    _lifecycle = _lifecycle
        .then((_) async {
          final wanted = !_closed && _viewers.isNotEmpty;
          if (!wanted) {
            _latest = null;
            _leaseTimer?.cancel();
            _leaseTimer = null;
          }
          if (_running == wanted) return;
          _running = wanted;
          if (wanted) {
            await start();
          } else {
            await stop();
          }
        })
        .catchError((Object error) async {
          await fail(error);
        });
    return _lifecycle;
  }

  /// Admits a single binary publication for all viewers with independent credits.
  void _drain() {
    if (_publishing || _closed) return;
    _publishing = true;
    unawaited(_publishLatest());
  }

  /// Never queues historical images behind a slow route or decoder.
  Future<void> _publishLatest() async {
    try {
      while (!_closed) {
        final packet = _latest;
        final sequence = _sequence;
        if (packet == null) return;
        final viewers = <String>[];
        for (final entry in _viewers.entries) {
          final viewer = entry.value;
          if (viewer.lastSent >= sequence ||
              viewer.outstanding.length >= maxOutstandingFrames ||
              viewer.bytes + packet.data.length > maxOutstandingBytes) {
            continue;
          }
          viewer.outstanding.add((
            sequence: sequence,
            bytes: packet.data.length,
          ));
          viewer.bytes += packet.data.length;
          viewer.lastSent = sequence;
          viewers.add(entry.key);
        }
        if (viewers.isEmpty) return;
        await publish(packet, sequence, viewers);
      }
    } catch (error) {
      await fail(error);
    } finally {
      _publishing = false;
    }
  }

  /// Cancels capture and all leases before the owning browser is released.
  Future<void> close() {
    _closed = true;
    _viewers.clear();
    _latest = null;
    _leaseTimer?.cancel();
    _leaseTimer = null;
    return _synchronize();
  }
}
