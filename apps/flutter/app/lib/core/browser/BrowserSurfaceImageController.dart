// ignore_for_file: file_names

import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';

/// Decodes one compressed image at a time and coalesces pending independent frames.
class BrowserSurfaceImageController extends ChangeNotifier {
  /// Injects decode retirement feedback independently of Flutter frame building.
  BrowserSurfaceImageController({
    required this.onRetired,
    required this.onError,
    Future<ui.Image> Function(Uint8List)? decode,
  }) : _decode = decode ?? _decodeImage;

  final void Function(int) onRetired;
  final void Function(Object) onError;
  final Future<ui.Image> Function(Uint8List) _decode;
  ({Uint8List data, int sequence})? _pending;
  bool _decoding = false, _active = false, _disposed = false;
  int _generation = 0;
  ui.Image? image;

  /// Decodes compressed bytes without expanding them on the sending Host.
  static Future<ui.Image> _decodeImage(Uint8List data) async {
    final codec = await ui.instantiateImageCodec(data);
    try {
      return (await codec.getNextFrame()).image;
    } finally {
      codec.dispose();
    }
  }

  /// Invalidates late decode completions when the surface is hidden or resumed.
  void setActive(bool active) {
    if (_disposed || _active == active) return;
    _active = active;
    ++_generation;
    _pending = null;
  }

  /// Replaces pending independent images without starting concurrent GPU uploads.
  void offer(Uint8List data, int sequence) {
    if (!_active || _disposed) return;
    _pending = (data: data, sequence: sequence);
    if (_decoding) return;
    _decoding = true;
    unawaited(_drain());
  }

  /// Retires only completed work; a skipped pending image retires with its successor.
  Future<void> _drain() async {
    try {
      while (_active && !_disposed && _pending != null) {
        final frame = _pending!;
        _pending = null;
        final generation = _generation;
        final ui.Image decoded;
        try {
          decoded = await _decode(frame.data);
        } catch (_) {
          if (_disposed || !_active || generation != _generation) continue;
          rethrow;
        }
        if (_disposed || !_active || generation != _generation) {
          decoded.dispose();
          continue;
        }
        final previous = image;
        image = decoded;
        notifyListeners();
        previous?.dispose();
        onRetired(frame.sequence);
      }
    } catch (error) {
      if (!_disposed && _active) {
        _active = false;
        _pending = null;
        onError(error);
      }
    } finally {
      _decoding = false;
    }
  }

  /// Releases retained pixels and prevents publication after widget disposal.
  @override
  void dispose() {
    _disposed = true;
    _pending = null;
    image?.dispose();
    image = null;
    super.dispose();
  }
}
