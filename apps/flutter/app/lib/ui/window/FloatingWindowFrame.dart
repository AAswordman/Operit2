import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:async';

import 'package:floating_windows/floating_windows.dart';
import 'package:flutter/material.dart';

/// Native bounds used by an expanded, docked or movable surface.
enum FloatingWindowLayout { floating, fullscreen, bottomHalf, bubble }

/// Changes only the host geometry; its child keeps the live UI and camera.
class FloatingWindowFrame extends StatefulWidget {
  const FloatingWindowFrame({
    super.key,
    required this.launch,
    required this.builder,
  });
  final FloatingWindowLaunch launch;
  final Widget Function(bool fullscreen, Widget toolbar, Widget? resizeHandle)
  builder;

  @override
  State<FloatingWindowFrame> createState() => FloatingWindowFrameState();
}

class FloatingWindowFrameState extends State<FloatingWindowFrame>
    with WidgetsBindingObserver {
  late FloatingWindowLayout _layout = widget.launch.fill
      ? FloatingWindowLayout.fullscreen
      : FloatingWindowLayout.floating;

  /// Keeps toolbar state consistent with the current native bounds.
  bool get _fullscreen => _layout == FloatingWindowLayout.fullscreen;
  Size? _dockedDisplay;

  /// Reads the display behind the window, independent of the current view height.
  Size get _displaySize {
    final display = View.of(context).display;
    return display.size / display.devicePixelRatio;
  }

  /// Repositions a docked surface when the display rotates or changes density.
  @override
  void didChangeMetrics() {
    if (_dockedDisplay != null && _dockedDisplay != _displaySize) {
      unawaited(setLayout(_layout));
    }
  }

  /// Releases the display observer with the live content.
  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  bool _busy = false;
  Future<void> _geometry = Future<void>.value();
  String? _error;
  FloatingWindowOptions _restore = const FloatingWindowOptions(
    x: 24,
    y: 48,
    width: 340,
    height: 460,
  );
  Future<void>? _resizing;
  Offset? _resizeAnchor;
  Offset? _resizePosition;
  bool _resizeReleased = false;
  int? _resizePointer;

  /// Serializes UI and plugin requests against the same live geometry.
  Future<void> setLayout(FloatingWindowLayout layout) {
    final next = _geometry.then((_) => _applyLayout(layout));
    _geometry = next.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return next;
  }

  /// Applies a single native resize so uncovered content immediately receives input.
  Future<void> _applyLayout(FloatingWindowLayout layout) async {
    final resizing = _resizing;
    if (resizing != null) await resizing;
    if (!mounted) throw StateError('Window content has closed');
    final display = switch (layout) {
      FloatingWindowLayout.bottomHalf ||
      FloatingWindowLayout.bubble => _displaySize,
      _ => null,
    };
    if (layout == _layout && display == _dockedDisplay) return;
    final fullscreen = layout == FloatingWindowLayout.fullscreen;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      if (fullscreen && _dockedDisplay == null) {
        _restore = await FloatingWindows.currentBounds(widget.launch);
      }
      const side = 60.0;
      final options = switch (display) {
        final Size size when layout == FloatingWindowLayout.bubble =>
          FloatingWindowOptions(
            x: size.width - side - 12,
            y: size.height - side - 80,
            width: side,
            height: side,
            draggable: true,
          ),
        final Size size => FloatingWindowOptions(
          x: 0,
          y: size.height / 2,
          width: size.width,
          height: size.height / 2,
          draggable: false,
        ),
        null when fullscreen => const FloatingWindowOptions(draggable: false),
        null => _restore.merge(const FloatingWindowOptions(draggable: true)),
      };
      await FloatingWindows.updateCurrent(
        widget.launch,
        options,
        fill: fullscreen,
        backgroundBlur: switch (layout) {
          FloatingWindowLayout.bubble => false,
          _ when _layout == FloatingWindowLayout.bubble => true,
          _ => null,
        },
      );
      if (!mounted) return;
      if (_dockedDisplay == null && display != null) {
        WidgetsBinding.instance.addObserver(this);
      } else if (display == null) {
        WidgetsBinding.instance.removeObserver(this);
      }
      setState(() {
        _layout = layout;
        _dockedDisplay = display;
      });
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
      rethrow;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _toggleFullscreen() async {
    try {
      await setLayout(
        _fullscreen
            ? FloatingWindowLayout.floating
            : FloatingWindowLayout.fullscreen,
      );
    } catch (_) {
      // The toolbar displays geometry errors; public callers receive them above.
    }
  }

  void _beginResize(PointerDownEvent event) {
    if (_busy || _fullscreen || _resizing != null) return;
    _resizePointer = event.pointer;
    _resizeAnchor = _resizePosition = event.position;
    _resizeReleased = false;
    // Stop the host's whole-window drag before this pointer crosses its threshold.
    _resizing = _resize();
  }

  Future<void> _resize() async {
    try {
      await FloatingWindows.updateCurrent(
        widget.launch,
        const FloatingWindowOptions(draggable: false),
      );
      final start = await FloatingWindows.currentBounds(widget.launch);
      Offset? applied;
      while (mounted) {
        final position = _resizePosition!;
        if (position != applied) {
          final delta = position - _resizeAnchor!;
          final bounds = FloatingWindowOptions(
            width: (start.width! + delta.dx).clamp(260.0, 4096.0),
            height: (start.height! + delta.dy).clamp(360.0, 4096.0),
          );
          await FloatingWindows.updateCurrent(widget.launch, bounds);
          applied = position;
        }
        if (_resizeReleased && applied == _resizePosition) break;
        await WidgetsBinding.instance.endOfFrame;
      }
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      try {
        if (mounted) {
          await FloatingWindows.updateCurrent(
            widget.launch,
            const FloatingWindowOptions(draggable: true),
          );
        }
      } catch (error) {
        if (mounted) setState(() => _error = error.toString());
      }
      _resizing = null;
      _resizePointer = null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final toolbar = Material(
      color: Theme.of(context).colorScheme.surface.withValues(alpha: 0.45),
      borderRadius: BorderRadius.circular(24),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          IconButton(
            key: const ValueKey('window-toggle-fullscreen'),
            tooltip: _fullscreen
                ? context.l10n.uiFloatingWindowFrameTooltip
                : context.l10n.uiFloatingWindowFrameTooltip2,
            onPressed: _busy ? null : () => unawaited(_toggleFullscreen()),
            icon: Icon(_fullscreen ? Icons.fullscreen_exit : Icons.fullscreen),
          ),
          if (!_fullscreen)
            const Padding(
              padding: EdgeInsets.only(right: 10),
              child: Icon(Icons.drag_indicator, size: 18),
            ),
          if (_error != null)
            Tooltip(message: _error!, child: const Icon(Icons.error_outline)),
        ],
      ),
    );
    final handle = _fullscreen
        ? null
        : Listener(
            onPointerDown: _beginResize,
            onPointerMove: (event) {
              if (event.pointer == _resizePointer) {
                _resizePosition = event.position;
              }
            },
            onPointerUp: (event) {
              if (event.pointer == _resizePointer) _resizeReleased = true;
            },
            onPointerCancel: (event) {
              if (event.pointer == _resizePointer) _resizeReleased = true;
            },
            child: MouseRegion(
              cursor: SystemMouseCursors.resizeDownRight,
              child: GestureDetector(
                key: const ValueKey('window-resize-handle'),
                behavior: HitTestBehavior.opaque,
                onPanUpdate: (_) {},
                child: Tooltip(
                  message: context.l10n.uiFloatingWindowFrameMessage,
                  child: const SizedBox(
                    width: 36,
                    height: 36,
                    child: Icon(Icons.open_in_full, size: 18),
                  ),
                ),
              ),
            ),
          );
    return widget.builder(_fullscreen, toolbar, handle);
  }
}
