// ignore_for_file: file_names

import 'dart:async';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/core/browser/BrowserSurfaceImageController.dart';

import '../WorkspaceBrowserViewStore.dart';
import '../../../../../../common/components/M3LoadingIndicator.dart';

class WorkspaceBrowserCompositorSurface extends StatefulWidget {
  /// Creates a workspace view over the owner WebView composition surface.
  const WorkspaceBrowserCompositorSurface({
    super.key,
    required this.tab,
    required this.store,
  });

  final WorkspaceBrowserTabState tab;
  final WorkspaceBrowserViewStore store;

  /// Creates the mutable state for the shared compositor surface.
  @override
  State<WorkspaceBrowserCompositorSurface> createState() =>
      _WorkspaceBrowserCompositorSurfaceState();
}

class _WorkspaceBrowserCompositorSurfaceState
    extends State<WorkspaceBrowserCompositorSurface>
    with WidgetsBindingObserver {
  final FocusNode _focusNode = FocusNode();
  Size? _reportedSize;
  double? _reportedScaleFactor;
  ValueListenable<TickerModeData>? _visibility;
  ValueNotifier<WorkspaceBrowserSurfaceFrame?>? _frames;
  late final BrowserSurfaceImageController _images;
  Timer? _heartbeat;
  String? _viewerId;
  int _viewerGeneration = 0, _retired = 0;
  bool _foreground = true;

  /// Creates one bounded image decoder for this mounted browser viewer.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _images = BrowserSurfaceImageController(onRetired: _retire, onError: _fail);
    widget.tab.addListener(_tabChanged);
  }

  /// Observes descriptors and readiness even outside browser chrome, such as web visits.
  void _tabChanged() {
    if (mounted) setState(() {});
  }

  /// Returns the old viewer lease before reusing this surface for another session.
  @override
  void didUpdateWidget(covariant WorkspaceBrowserCompositorSurface oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(widget.tab, oldWidget.tab) ||
        !identical(widget.store, oldWidget.store)) {
      _stopViewer(oldWidget.tab, oldWidget.store);
      oldWidget.tab.removeListener(_tabChanged);
      widget.tab.addListener(_tabChanged);
      _reportedSize = null;
      _reportedScaleFactor = null;
    }
  }

  /// Observes retained-page visibility even when its build scope is parked.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visibility = TickerMode.getValuesNotifier(context);
    if (!identical(visibility, _visibility)) {
      _visibility?.removeListener(_visibilityChanged);
      _visibility = visibility;
      visibility.addListener(_visibilityChanged);
    }
    scheduleMicrotask(_visibilityChanged);
  }

  /// Releases capture while the application is backgrounded.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground =
        state == AppLifecycleState.resumed ||
        state == AppLifecycleState.inactive;
    _visibilityChanged();
  }

  /// Starts a fresh viewer lease only while its pixels can be seen.
  void _visibilityChanged() {
    if (!mounted) return;
    final active =
        _foreground &&
        (_visibility?.value.enabled ?? false) &&
        !widget.tab.isDisposed &&
        widget.tab.errorText == null &&
        widget.tab.surfaceStreamReady;
    if (active == (_viewerId != null)) return;
    if (!active) {
      _stopViewer(widget.tab, widget.store);
      return;
    }
    final id =
        '${widget.store.surfaceConsumerId}::${identityHashCode(this)}-${++_viewerGeneration}';
    _viewerId = id;
    _retired = 0;
    _images.setActive(true);
    _frames = widget.tab.attachSurfaceViewer(id)..addListener(_frameChanged);
    widget.store.setSurfaceActive(widget.tab.id, id, true);
    _heartbeat = Timer.periodic(
      const Duration(seconds: 1),
      (_) => _sendFeedback(),
    );
  }

  /// Stops local work synchronously and cancels remote capture through the input stream.
  void _stopViewer(
    WorkspaceBrowserTabState tab,
    WorkspaceBrowserViewStore store,
  ) {
    final id = _viewerId;
    _viewerId = null;
    _heartbeat?.cancel();
    _heartbeat = null;
    _images.setActive(false);
    if (id == null) return;
    if (!tab.isDisposed) {
      _frames?.removeListener(_frameChanged);
      tab.detachSurfaceViewer(id);
      store.setSurfaceActive(tab.id, id, false);
    }
    _frames = null;
  }

  /// Sends only compressed JPEG to the single active decoder.
  void _frameChanged() {
    final frame = _frames?.value;
    if (frame == null) return;
    if (frame.codec != 'image/jpeg') {
      _fail(StateError('Unexpected browser compositor codec: ${frame.codec}'));
      return;
    }
    _images.offer(frame.data, frame.sequence);
  }

  /// Releases the complete prefix including superseded pending images.
  void _retire(int sequence) {
    _retired = sequence;
    _sendFeedback();
  }

  /// Renews the static-page lease without claiming physical display completion.
  void _sendFeedback() {
    final id = _viewerId;
    if (id != null && !widget.tab.isDisposed) {
      widget.store.retireSurfaceFrame(widget.tab.id, id, _retired);
    }
  }

  /// Surfaces decode errors and stops the failed source without automatic substitution.
  void _fail(Object error) {
    _stopViewer(widget.tab, widget.store);
    if (!widget.tab.isDisposed) widget.tab.update(errorText: '$error');
  }

  /// Releases local resources when the widget is destroyed.
  @override
  void dispose() {
    _stopViewer(widget.tab, widget.store);
    widget.tab.removeListener(_tabChanged);
    _visibility?.removeListener(_visibilityChanged);
    WidgetsBinding.instance.removeObserver(this);
    _images.dispose();
    _focusNode.dispose();
    super.dispose();
  }

  /// Builds the shared texture and forwards pointer input to the owner.
  @override
  Widget build(BuildContext context) {
    scheduleMicrotask(_visibilityChanged);
    final errorText = widget.tab.errorText;
    if (errorText != null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Text(errorText, textAlign: TextAlign.center),
        ),
      );
    }
    final descriptor = widget.tab.surfaceDescriptor;
    if (descriptor == null) {
      return const Center(child: M3LoadingIndicator());
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        final size = Size(constraints.maxWidth, constraints.maxHeight);
        final scaleFactor = View.of(context).devicePixelRatio;
        _scheduleResizeReport(size, scaleFactor);
        return KeyboardListener(
          focusNode: _focusNode,
          onKeyEvent: _handleKeyEvent,
          child: Listener(
            behavior: HitTestBehavior.opaque,
            onPointerMove: (event) => _sendPointerEvent('move', event),
            onPointerDown: (event) {
              _focusNode.requestFocus();
              _sendPointerEvent('down', event);
            },
            onPointerUp: (event) => _sendPointerEvent('up', event),
            onPointerCancel: (event) => _sendPointerEvent('cancel', event),
            onPointerSignal: _handlePointerSignal,
            onPointerPanZoomUpdate: _handlePointerPanZoomUpdate,
            child: MouseRegion(
              cursor: SystemMouseCursors.basic,
              child: _buildSurfaceContent(descriptor),
            ),
          ),
        );
      },
    );
  }

  /// Builds the compositor content for the negotiated transport.
  Widget _buildSurfaceContent(WorkspaceBrowserSurfaceDescriptor descriptor) {
    switch (descriptor.transport) {
      case 'encodedStream':
        final streamId = descriptor.streamId;
        if (streamId == null || streamId.isEmpty) {
          throw StateError('Invalid encoded browser surface descriptor');
        }
        return ListenableBuilder(
          listenable: _images,
          builder: (context, _) => _images.image == null
              ? const ColoredBox(color: Colors.black)
              : RawImage(
                  image: _images.image,
                  fit: BoxFit.fill,
                  filterQuality: FilterQuality.none,
                ),
        );
      default:
        throw StateError('Invalid browser surface transport');
    }
  }

  /// Schedules a compositor resize after Flutter finishes layout.
  void _scheduleResizeReport(Size size, double scaleFactor) {
    if (_reportedSize == size && _reportedScaleFactor == scaleFactor) {
      return;
    }
    _reportedSize = size;
    _reportedScaleFactor = scaleFactor;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      unawaited(widget.store.resizeSurface(widget.tab.id, size, scaleFactor));
    });
  }

  /// Sends one raw Flutter pointer event to the owner compositor.
  void _sendPointerEvent(String eventType, PointerEvent event) {
    widget.store.pointerSurface(
      widget.tab.id,
      eventType: eventType,
      pointer: event.pointer,
      position: event.localPosition,
      buttons: event.buttons,
    );
  }

  /// Registers browser wheel input with Flutter's pointer signal resolver.
  void _handlePointerSignal(PointerSignalEvent event) {
    if (event is PointerScrollEvent) {
      GestureBinding.instance.pointerSignalResolver.register(
        event,
        _handleResolvedPointerScroll,
      );
    }
  }

  /// Sends a resolved mouse wheel event to the owner compositor.
  void _handleResolvedPointerScroll(PointerSignalEvent event) {
    final scrollEvent = event as PointerScrollEvent;
    _sendScrollDelta(-scrollEvent.scrollDelta.dx, -scrollEvent.scrollDelta.dy);
  }

  /// Sends the dominant touchpad pan axis to the owner compositor.
  void _handlePointerPanZoomUpdate(PointerPanZoomUpdateEvent event) {
    final delta = event.panDelta;
    if (delta.dx.abs() > delta.dy.abs()) {
      _sendScrollDelta(-delta.dx, 0);
      return;
    }
    _sendScrollDelta(0, delta.dy);
  }

  /// Sends one normalized scroll delta to the owner compositor.
  void _sendScrollDelta(double dx, double dy) {
    widget.store.scrollSurface(widget.tab.id, dx, dy);
  }

  /// Forwards one Flutter key event to the owner browser surface.
  void _handleKeyEvent(KeyEvent event) {
    widget.store.keySurface(widget.tab.id, _browserKeyPayload(event));
  }

  /// Builds one Chrome DevTools key payload from a Flutter key event.
  Map<String, Object?> _browserKeyPayload(KeyEvent event) {
    final isUp = event is KeyUpEvent;
    final character = isUp ? null : event.character;
    return <String, Object?>{
      'keyEventType': isUp ? 'keyUp' : 'keyDown',
      'key': _browserKey(event.logicalKey, character),
      'code': _browserCode(event.physicalKey),
      'windowsVirtualKeyCode': _windowsVirtualKeyCode(event.logicalKey),
      'nativeVirtualKeyCode': _windowsVirtualKeyCode(event.logicalKey),
      'modifiers': _keyboardModifiers(),
      'text': character,
      'unmodifiedText': character,
    };
  }

  /// Returns the browser key name for a logical key.
  String _browserKey(LogicalKeyboardKey key, String? character) {
    final named = _browserKeyNames[key];
    if (named != null) {
      return named;
    }
    if (character != null && character.length == 1) {
      return character;
    }
    return key.keyLabel;
  }

  /// Returns the browser physical code for a physical key.
  String _browserCode(PhysicalKeyboardKey key) {
    final usage = key.usbHidUsage;
    if (usage >= 0x00070004 && usage <= 0x0007001d) {
      final letter = String.fromCharCode(
        'A'.codeUnitAt(0) + usage - 0x00070004,
      );
      return 'Key$letter';
    }
    if (usage >= 0x0007001e && usage <= 0x00070026) {
      return 'Digit${usage - 0x0007001d}';
    }
    if (usage == 0x00070027) {
      return 'Digit0';
    }
    return _browserCodes[usage] ?? key.debugName ?? '';
  }

  /// Returns the Windows virtual-key code for a logical key.
  int _windowsVirtualKeyCode(LogicalKeyboardKey key) {
    final mapped = _windowsVirtualKeyCodes[key];
    if (mapped != null) {
      return mapped;
    }
    final label = key.keyLabel;
    if (label.length == 1) {
      return label.toUpperCase().codeUnitAt(0);
    }
    return 0;
  }

  /// Returns the Chrome modifier bitmask for currently pressed modifiers.
  int _keyboardModifiers() {
    var modifiers = 0;
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isAltPressed) {
      modifiers |= 1;
    }
    if (keyboard.isControlPressed) {
      modifiers |= 2;
    }
    if (keyboard.isMetaPressed) {
      modifiers |= 4;
    }
    if (keyboard.isShiftPressed) {
      modifiers |= 8;
    }
    return modifiers;
  }

  static final Map<LogicalKeyboardKey, String> _browserKeyNames =
      <LogicalKeyboardKey, String>{
        LogicalKeyboardKey.enter: 'Enter',
        LogicalKeyboardKey.tab: 'Tab',
        LogicalKeyboardKey.backspace: 'Backspace',
        LogicalKeyboardKey.delete: 'Delete',
        LogicalKeyboardKey.escape: 'Escape',
        LogicalKeyboardKey.arrowLeft: 'ArrowLeft',
        LogicalKeyboardKey.arrowRight: 'ArrowRight',
        LogicalKeyboardKey.arrowUp: 'ArrowUp',
        LogicalKeyboardKey.arrowDown: 'ArrowDown',
        LogicalKeyboardKey.home: 'Home',
        LogicalKeyboardKey.end: 'End',
        LogicalKeyboardKey.pageUp: 'PageUp',
        LogicalKeyboardKey.pageDown: 'PageDown',
        LogicalKeyboardKey.space: ' ',
      };

  static const Map<int, String> _browserCodes = <int, String>{
    0x00070028: 'Enter',
    0x00070029: 'Escape',
    0x0007002a: 'Backspace',
    0x0007002b: 'Tab',
    0x0007002c: 'Space',
    0x0007004a: 'Home',
    0x0007004b: 'PageUp',
    0x0007004c: 'Delete',
    0x0007004d: 'End',
    0x0007004e: 'PageDown',
    0x0007004f: 'ArrowRight',
    0x00070050: 'ArrowLeft',
    0x00070051: 'ArrowDown',
    0x00070052: 'ArrowUp',
  };

  static final Map<LogicalKeyboardKey, int> _windowsVirtualKeyCodes =
      <LogicalKeyboardKey, int>{
        LogicalKeyboardKey.backspace: 0x08,
        LogicalKeyboardKey.tab: 0x09,
        LogicalKeyboardKey.enter: 0x0d,
        LogicalKeyboardKey.escape: 0x1b,
        LogicalKeyboardKey.space: 0x20,
        LogicalKeyboardKey.pageUp: 0x21,
        LogicalKeyboardKey.pageDown: 0x22,
        LogicalKeyboardKey.end: 0x23,
        LogicalKeyboardKey.home: 0x24,
        LogicalKeyboardKey.arrowLeft: 0x25,
        LogicalKeyboardKey.arrowUp: 0x26,
        LogicalKeyboardKey.arrowRight: 0x27,
        LogicalKeyboardKey.arrowDown: 0x28,
        LogicalKeyboardKey.delete: 0x2e,
      };
}
