import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:async';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:operit2/core/device/DeviceSurfaceController.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/ui/window/OperitWindowPlatform.dart';
import '../WorkspaceArtifactOwner.dart';
import 'DeviceSurfaceGeometry.dart';
import 'DeviceSurfaceKeyboard.dart';
import 'WorkspaceDeviceSurfacePicker.dart';

/// Presents an existing desktop/window artifact without acquiring its source lifetime.
class WorkspaceDeviceSurfaceContent extends StatefulWidget {
  /// Opens the artifact on its owner, retaining the same target when expanded into a page.
  const WorkspaceDeviceSurfaceContent({
    super.key,
    required this.owner,
    required this.windowId,
    required this.title,
    this.onTargetChanged,
    this.onBrowserScreenshot,
    this.onReselectBrowser,
    this.lockedWindow = false,
    this.createController = _createController,
  });
  final WorkspaceArtifactOwner? owner;
  final String? windowId;
  final String title;
  /// A single application window, with no desktop or alternate window picker.
  final bool lockedWindow;
  final void Function(String? windowId, String title)? onTargetChanged;
  /// Opens the browser presentation with a fixed native window and screenshot action.
  final Future<void> Function(Uint8List bytes)? onBrowserScreenshot;
  final Future<WorkspaceDeviceSurfaceSelection?> Function()? onReselectBrowser;
  final DeviceSurfaceController Function(String? nodeId, String? windowId)
  createController;

  /// Opens the generated proxy for the artifact's owner and target.
  static DeviceSurfaceController _createController(
    String? nodeId,
    String? windowId,
  ) => DeviceSurfaceController(nodeId: nodeId, windowId: windowId);

  /// Retains the controller while the artifact is moved or expanded.
  @override
  State<WorkspaceDeviceSurfaceContent> createState() =>
      _WorkspaceDeviceSurfaceContentState();
}

class _WorkspaceDeviceSurfaceContentState
    extends State<WorkspaceDeviceSurfaceContent>
    with WidgetsBindingObserver {
  late final DeviceSurfaceController _controller;
  late final ValueNotifier<String> _title;
  late final ValueNotifier<bool> _fixed;
  ValueListenable<TickerModeData>? _visibility;
  bool _visibilityUpdateScheduled = false;
  bool _standalone = false;
  bool _foreground = true;
  String? _shownControlError;

  /// Creates one connection per artifact instead of one per page mount.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _title = ValueNotifier(widget.title);
    _fixed = ValueNotifier(!operitUsesDesktopLayout);
    _controller = widget.createController(
      widget.owner?.nodeId,
      widget.windowId,
    );
    // Windows virtual desktops without a graphics adapter cannot open the
    // hardware D3D11 video path. Their GDI surface frames remain available.
    if (widget.owner?.platform.toLowerCase() == 'windows' &&
        !_controller.useSnapshots) {
      _controller.setSnapshotMode(true);
    }
    _controller.addListener(_showControlError);
  }

  /// Reports input failures without covering or restarting the video surface.
  void _showControlError() {
    final error = _controller.controlError;
    if (error == _shownControlError) return;
    _shownControlError = error;
    if (error != null) {
      AppToastController.instance.show(
        context.l10n.uiWorkspaceDeviceSurfaceContentShowControlError(
          (error).toString(),
        ),
      );
    }
  }

  /// Suspends work when the workspace tab is retained offscreen.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final notifier = TickerMode.getValuesNotifier(context);
    if (!identical(notifier, _visibility)) {
      _visibility?.removeListener(_scheduleVisibilityUpdate);
      _visibility = notifier;
      notifier.addListener(_scheduleVisibilityUpdate);
    }
    _scheduleVisibilityUpdate();
  }

  /// Applies ticker notifications after the current build and layout have finished.
  void _scheduleVisibilityUpdate() {
    if (_visibilityUpdateScheduled) return;
    _visibilityUpdateScheduled = true;
    scheduleMicrotask(() {
      _visibilityUpdateScheduled = false;
      _visibilityChanged();
    });
  }

  /// Keeps a detached page active while its originating workspace is covered.
  void _visibilityChanged() {
    if (!mounted) return;
    _controller.setActive(
      _foreground && (_standalone || (_visibility?.value.enabled ?? false)),
    );
  }

  /// Releases pressed input on blur, and stops capture only when no longer visible.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _controller.setInteractive(state == AppLifecycleState.resumed);
    _foreground =
        state == AppLifecycleState.resumed ||
        state == AppLifecycleState.inactive;
    _visibilityChanged();
  }

  /// Retains a window selection across docking, navigation and workspace tab moves.
  void _targetChanged(String? windowId, String title) {
    _title.value = title;
    widget.onTargetChanged?.call(windowId, title);
  }

  /// Opens the same connection in a dedicated page and returns it to its artifact afterward.
  Future<void> _openPage() async {
    setState(() => _standalone = true);
    _visibilityChanged();
    await Navigator.of(context, rootNavigator: true).push<void>(
      MaterialPageRoute(
        builder: (context) => _DeviceSurfaceViewer(
          controller: _controller,
          title: _title,
          fixed: _fixed,
          owner: widget.owner,
          onTargetChanged: _targetChanged,
        ),
      ),
    );
    if (!mounted) return;
    setState(() => _standalone = false);
    _visibilityChanged();
  }

  /// Renders the same target in a docked tab or an independently navigable page.
  @override
  Widget build(BuildContext context) => _standalone
      ? Center(child: Text(context.l10n.uiWorkspaceDeviceSurfaceContentChild))
      : _DeviceSurfaceViewer(
          controller: _controller,
          title: _title,
          fixed: _fixed,
          owner: widget.owner,
          onTargetChanged: _targetChanged,
          onOpenPage: widget.onBrowserScreenshot == null && !widget.lockedWindow ? _openPage : null,
          lockedWindow: widget.lockedWindow,
          onBrowserScreenshot: widget.onBrowserScreenshot,
          onReselectBrowser: widget.onReselectBrowser,
        );

  /// Closes the viewing connection without closing native windows or stopping applications.
  @override
  void dispose() {
    _visibility?.removeListener(_scheduleVisibilityUpdate);
    WidgetsBinding.instance.removeObserver(this);
    _controller.dispose();
    _title.dispose();
    _fixed.dispose();
    super.dispose();
  }
}

enum _TwoFingerGesture { pending, scroll, transform }

enum _DeviceSurfaceAction {
  control,
  screen,
  lockWindow,
  desktop,
  trackpad,
  shortcuts,
  settings,
  fixed,
  resetZoom,
  openPage,
}

class _DeviceSurfaceViewer extends StatefulWidget {
  /// Attaches presentation and gestures to the artifact's existing connection.
  const _DeviceSurfaceViewer({
    required this.controller,
    required this.title,
    required this.fixed,
    required this.owner,
    required this.onTargetChanged,
    this.lockedWindow = false,
    this.onOpenPage,
    this.onBrowserScreenshot,
    this.onReselectBrowser,
  });
  final DeviceSurfaceController controller;
  final ValueListenable<String> title;
  final ValueNotifier<bool> fixed;
  final WorkspaceArtifactOwner? owner;
  final void Function(String? windowId, String title) onTargetChanged;
  final VoidCallback? onOpenPage;
  final bool lockedWindow;
  final Future<void> Function(Uint8List bytes)? onBrowserScreenshot;
  final Future<WorkspaceDeviceSurfaceSelection?> Function()? onReselectBrowser;

  /// Keeps gesture and keyboard focus state local to the viewing page.
  @override
  State<_DeviceSurfaceViewer> createState() => _DeviceSurfaceViewerState();
}

class _DeviceSurfaceViewerState extends State<_DeviceSurfaceViewer>
    with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  final FocusNode _focus = FocusNode(debugLabel: 'device-surface');
  late final DeviceSurfaceKeyboard _keyboard;
  bool _keyboardVisible = false;
  late final AnimationController _spring;
  double _springZoom = 1;
  Offset _springPan = Offset.zero, _springTargetPan = Offset.zero;
  bool _trackpad = false, _touchDown = false;
  bool _cursorInitialized = false;
  double _zoom = 1, _gestureZoom = 1;
  Offset _pan = Offset.zero,
      _gesturePan = Offset.zero,
      _gestureOrigin = Offset.zero,
      _cursor = Offset.zero;
  DeviceSurfaceGeometry? _geometry;
  final ValueNotifier<int> _viewChanges = ValueNotifier(0);
  _TwoFingerGesture _twoFingerGesture = _TwoFingerGesture.pending;
  Offset _scrollPosition = Offset.zero;
  double _gestureScale = 1;
  int _gesturePointers = 0;
  ScaleUpdateDetails? _pendingScale;
  bool _scaleFrameScheduled = false;
  final Map<int, int> _buttons = {};
  final Set<PhysicalKeyboardKey> _imeKeys = {};
  final Map<int, Offset> _touches = {};
  final Map<int, Offset> _gestureTouches = {};
  Offset _touchAnchor = Offset.zero;
  Offset? _touchOrigin;
  Offset? _heldOrigin;
  DeviceSurfaceController get controller => widget.controller;
  bool get _windowView => widget.lockedWindow || widget.onBrowserScreenshot != null;
  bool get _snapshotOnly => widget.lockedWindow || widget.owner?.platform.toLowerCase() == 'windows';
  bool? _focusViewOverride;
  bool _takingScreenshot = false;

  bool get _focusView {
    if (!_windowView) return false;
    return _focusViewOverride ??
        (const {TargetPlatform.android, TargetPlatform.iOS}.contains(
              defaultTargetPlatform,
            ) &&
            MediaQuery.orientationOf(context) == Orientation.portrait);
  }

  /// Forwards direct touches as native presses while the fitted picture is pinned.
  bool get _fixedTouch => widget.fixed.value && !_trackpad;

  /// Owns the short elastic return independently of the native video stream.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _keyboard = DeviceSurfaceKeyboard(controller);
    widget.fixed.addListener(_fixedChanged);
    _spring = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 220),
    )..addListener(_springTick);
  }

  /// Ends the previous gesture before changing between local and remote manipulation.
  void _fixedChanged() {
    controller.releaseInput();
    _buttons.clear();
    _touches.clear();
    _gestureTouches.clear();
    _pendingScale = null;
    _touchDown = false;
    _touchOrigin = null;
    _heldOrigin = null;
    if (widget.fixed.value) _resetZoom();
    setState(() {});
  }

  /// Detaches the IME before another application can receive local keyboard input.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) _keyboard.close();
  }

  /// Reads the owning view because Scaffold consumes keyboard insets from its body.
  @override
  void didChangeMetrics() {
    if (!mounted) return;
    final visible = View.of(context).viewInsets.bottom > 0;
    if (visible != _keyboardVisible) {
      setState(() => _keyboardVisible = visible);
    }
  }

  /// Returns an undersized picture smoothly to its minimum viewing scale.
  void _springTick() {
    final progress = Curves.easeOutCubic.transform(_spring.value);
    _zoom = _springZoom + (1 - _springZoom) * progress;
    _pan = Offset.lerp(_springPan, _springTargetPan, progress)!;
    _updateView();
  }

  /// Releases physical modifiers before keyboard focus moves back to local application UI.
  void _focusChanged(bool focused) {
    if (!focused) {
      _keyboard.close();
      _imeKeys.clear();
      controller.releaseInput();
      _buttons.clear();
      _touchDown = false;
      _touchOrigin = null;
      _heldOrigin = null;
    }
  }

  /// Maps modifiers physically, allowing the owning OS to apply its own keyboard layout.
  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (!controller.controlling) return KeyEventResult.ignored;
    // IME editing keys have logical identities but may carry synthetic physical codes.
    final usage = switch (event.logicalKey) {
      LogicalKeyboardKey.backspace => PhysicalKeyboardKey.backspace.usbHidUsage,
      LogicalKeyboardKey.delete => PhysicalKeyboardKey.delete.usbHidUsage,
      _ => event.physicalKey.usbHidUsage,
    };
    if ((usage >> 16) != 7) return KeyEventResult.ignored;
    if (event is KeyUpEvent && _imeKeys.remove(event.physicalKey)) {
      return KeyEventResult.ignored;
    }
    final modifiers = HardwareKeyboard.instance;
    if (_keyboard.attached &&
        !modifiers.isControlPressed &&
        !modifiers.isAltPressed &&
        !modifiers.isMetaPressed &&
        (_keyboard.composing ||
            ((event.character?.isNotEmpty ?? false) &&
                !const {40, 41, 42, 43, 76}.contains(usage & 0xffff)))) {
      _imeKeys.add(event.physicalKey);
      return KeyEventResult.ignored;
    }
    if (controller.capabilities?.physicalKeyboard != true) {
      if (const {40, 42, 76, 79, 80}.contains(usage & 0xffff)) {
        if (event is! KeyUpEvent) _keyboard.sendKey(usage & 0xffff);
        return KeyEventResult.handled;
      }
      final action = switch (usage & 0xffff) {
        41 => 'BACK',
        74 => 'HOME',
        _ => null,
      };
      if (action == null ||
          !controller.capabilities!.systemKeys.contains(action)) {
        return KeyEventResult.ignored;
      }
      if (event is! KeyUpEvent) _action('press_key', {'key_code': action});
      return KeyEventResult.handled;
    }
    controller.send({
      'type': 'key',
      'usage': usage & 0xffff,
      'down': event is! KeyUpEvent,
    });
    return KeyEventResult.handled;
  }

  /// Sends pointer coordinates only from the displayed image, excluding letterbox bars.
  void _pointer(Offset local, String phase, int button, {bool clamp = false}) {
    if (!controller.controlling) return;
    final point = _geometry?.toSource(local, clamp: clamp);
    if (point == null) return;
    if (phase == 'down') _keyboard.reset();
    final changed = _cursor != point;
    _cursor = point;
    if (_trackpad && changed) _viewChanges.value++;
    controller.send({
      'type': 'pointer',
      'x': point.dx,
      'y': point.dy,
      'phase': phase,
      'button': button,
    });
  }

  /// Moves the trackpad cursor immediately, independently of touch gesture recognition.
  void _moveCursor(Offset delta) {
    final geometry = _geometry;
    if (geometry == null || !controller.controlling) return;
    _cursor = Offset(
      (_cursor.dx + delta.dx * geometry.source.width / geometry.rect.width)
          .clamp(0, geometry.source.width - 1),
      (_cursor.dy + delta.dy * geometry.source.height / geometry.rect.height)
          .clamp(0, geometry.source.height - 1),
    );
    _viewChanges.value++;
    controller.send({
      'type': 'pointer',
      'x': _cursor.dx,
      'y': _cursor.dy,
      'phase': 'move',
      'button': 0,
    });
  }

  /// Records the initial touch before recognizers decide between tapping and dragging.
  void _pointerDown(PointerDownEvent event) {
    if (event.kind == PointerDeviceKind.touch) {
      _spring.stop();
      final firstTouch = _touches.isEmpty;
      _touches[event.pointer] = event.localPosition;
      _gestureTouches
        ..clear()
        ..addAll(_touches);
      _touchAnchor =
          _touches.values.reduce((a, b) => a + b) / _touches.length.toDouble();
      _touchOrigin = firstTouch ? event.localPosition : null;
      if (!firstTouch) {
        _heldOrigin = null;
        _endTouchDrag();
      }
      if (_fixedTouch &&
          firstTouch &&
          controller.checkInputReady() &&
          _geometry?.toSource(event.localPosition) != null) {
        _focus.requestFocus();
        _buttons[event.pointer] = 0;
        _pointer(event.localPosition, 'down', 0);
      }
      return;
    }
    if (!controller.checkInputReady()) return;
    _focus.requestFocus();
    final button = event.buttons & kSecondaryMouseButton != 0
        ? 1
        : event.buttons & kMiddleMouseButton != 0
        ? 2
        : 0;
    if (_geometry?.toSource(event.localPosition) == null) return;
    _buttons[event.pointer] = button;
    _pointer(event.localPosition, 'down', button);
  }

  /// Clears touch tracking and releases mouse buttons even outside the picture.
  void _pointerUp(PointerUpEvent event) {
    _touches.remove(event.pointer);
    _gestureTouches
      ..clear()
      ..addAll(_touches);
    if (_touches.isEmpty) {
      scheduleMicrotask(_returnToMinimum);
    } else {
      _touchAnchor =
          _touches.values.reduce((a, b) => a + b) / _touches.length.toDouble();
    }
    final button = _buttons.remove(event.pointer);
    if (button != null) {
      _pointer(event.localPosition, 'up', button, clamp: true);
    }
  }

  /// Cancels a native press if the OS interrupts the corresponding gesture.
  void _pointerCancel(PointerCancelEvent event) {
    if (_touches.remove(event.pointer) != null) {
      _touchOrigin = null;
      _heldOrigin = null;
      _endTouchDrag();
      if (_touches.isEmpty) scheduleMicrotask(_returnToMinimum);
    }
    if (_buttons.remove(event.pointer) != null) controller.releaseInput();
  }

  /// Converts wheel signals in source pixels without changing the owner's viewport size.
  void _wheel(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || !controller.controlling) return;
    final point = _geometry?.toSource(event.localPosition);
    if (point == null) return;
    GestureBinding.instance.pointerSignalResolver.register(event, (_) {
      controller.send({
        'type': 'scroll',
        'x': point.dx,
        'y': point.dy,
        'dx': event.scrollDelta.dx,
        'dy': event.scrollDelta.dy,
      });
    });
  }

  /// Sends a gesture-level action through the same explicit native target as automation.
  void _action(String operation, Map<String, Object?> parameters) =>
      controller.send({
        'type': 'action',
        'action': {'operation': operation, 'parameters': parameters},
      });

  /// Uses direct touch for target coordinates and trackpad mode for relative cursor movement.
  void _tap(Offset position, {bool long = false}) {
    final origin = _touchOrigin;
    if (origin == null || !controller.checkInputReady()) return;
    _focus.requestFocus();
    final geometry = _geometry;
    if (!_trackpad && geometry?.toSource(origin) == null) return;
    final point = _trackpad ? _cursor : geometry?.toSource(position);
    if (point == null) return;
    _keyboard.reset();
    if (long) {
      if (controller.capabilities?.physicalKeyboard == true) {
        controller.send({
          'type': 'pointer',
          'x': point.dx,
          'y': point.dy,
          'phase': 'down',
          'button': 1,
        });
        controller.send({
          'type': 'pointer',
          'x': point.dx,
          'y': point.dy,
          'phase': 'up',
          'button': 1,
        });
      } else {
        _action('long_press', {'x': point.dx, 'y': point.dy});
      }
      return;
    }
    controller.send({
      'type': 'pointer',
      'x': point.dx,
      'y': point.dy,
      'phase': 'down',
      'button': 0,
    });
    controller.send({
      'type': 'pointer',
      'x': point.dx,
      'y': point.dy,
      'phase': 'up',
      'button': 0,
    });
  }

  /// Updates input geometry and paint listeners without rebuilding or laying out the viewer.
  void _updateView() {
    final previous = _geometry;
    if (previous != null) {
      _geometry = DeviceSurfaceGeometry(
        viewport: previous.viewport,
        source: previous.source,
        fill: _focusView,
        zoom: _zoom,
        pan: _pan,
      );
    }
    _viewChanges.value++;
  }

  /// Rebases whenever fingers enter or leave so neither the canvas nor cursor jumps.
  void _beginGesture(Offset focalPoint, int pointers, double scale) {
    _gestureZoom = _zoom;
    final geometry = _geometry;
    _gesturePan = geometry == null
        ? _pan
        : geometry.rect.center - geometry.viewport.center(Offset.zero);
    _gestureOrigin = focalPoint;
    _scrollPosition = focalPoint;
    _gestureScale = scale;
    _gesturePointers = pointers;
    _twoFingerGesture = _TwoFingerGesture.pending;
  }

  /// Anchors the gesture before the first movement is claimed by a recognizer.
  void _scaleStart(ScaleStartDetails details) {
    _beginGesture(_touchAnchor, details.pointerCount, 1);
  }

  /// Combines finger samples before updating local transforms or remote scrolling.
  void _scaleUpdate(ScaleUpdateDetails details) {
    if (details.pointerCount < 2) {
      _pendingScale = null;
      _applyScaleUpdate(details);
      return;
    }
    // Judge simultaneous finger movement together, independent of packet arrival order.
    _pendingScale = details;
    if (_scaleFrameScheduled) return;
    _scaleFrameScheduled = true;
    SchedulerBinding.instance.scheduleFrameCallback((_) {
      _scaleFrameScheduled = false;
      final pending = _pendingScale;
      _pendingScale = null;
      if (mounted && _touches.length >= 2 && pending != null) {
        _applyScaleUpdate(pending);
      }
    });
  }

  /// Applies one coherent sample after the frame has received both finger positions.
  void _applyScaleUpdate(ScaleUpdateDetails details) {
    if (_fixedTouch) return;
    if (details.pointerCount != _gesturePointers) {
      _beginGesture(
        details.localFocalPoint,
        details.pointerCount,
        details.scale,
      );
      return;
    }
    if (details.pointerCount < 2) {
      if (!_trackpad) {
        _pan = _gesturePan + details.localFocalPoint - _gestureOrigin;
        _updateView();
      }
      return;
    }
    final scale = details.scale / _gestureScale;
    if (controller.controlling &&
        _twoFingerGesture == _TwoFingerGesture.pending) {
      // Compare both fingers after their separately delivered packets are combined.
      final movement = [
        for (final entry in _gestureTouches.entries)
          if (_touches[entry.key] case final Offset position)
            position - entry.value,
      ];
      if (movement.length != 2) return;
      final bothMoving = movement.every((delta) => delta.distance >= 3);
      final parallel =
          bothMoving &&
          (movement[0].dx * movement[1].dx + movement[0].dy * movement[1].dy) /
                  (movement[0].distance * movement[1].distance) >
              .7;
      if (parallel &&
          (details.localFocalPoint - _gestureOrigin).distance >= kTouchSlop) {
        // Direct touch keeps nonvertical pans on the local canvas.
        final vertical = movement.every((d) => d.dy.abs() > d.dx.abs());
        _twoFingerGesture = _trackpad || vertical
            ? _TwoFingerGesture.scroll
            : _TwoFingerGesture.transform;
      } else if (!parallel && (scale - 1).abs() >= .08) {
        _twoFingerGesture = _TwoFingerGesture.transform;
      } else {
        return;
      }
    }
    if (_twoFingerGesture == _TwoFingerGesture.scroll) {
      final delta = details.localFocalPoint - _scrollPosition;
      _scrollPosition = details.localFocalPoint;
      final point = _trackpad ? _cursor : _geometry?.toSource(_gestureOrigin);
      if (!controller.controlling || point == null || delta == Offset.zero) {
        return;
      }
      controller.send({
        'type': 'scroll',
        'x': point.dx,
        'y': point.dy,
        'dx': _trackpad ? -delta.dx : 0.0,
        'dy': -delta.dy,
      });
      return;
    }
    if (widget.fixed.value) return;
    final geometry = _geometry;
    if (geometry == null) return;
    final startingZoom = _gestureZoom < 1
        ? 1 - (1 - _gestureZoom) / .3
        : _gestureZoom;
    final requested = startingZoom * scale;
    _zoom = requested < 1
        ? 1 - (1 - requested).clamp(0, 1) * .3
        : requested.clamp(1, 5);
    final center = geometry.viewport.center(Offset.zero);
    _pan =
        details.localFocalPoint -
        center -
        (_gestureOrigin - center - _gesturePan) * (_zoom / _gestureZoom);
    _updateView();
  }

  /// Releases remote input and springs back after the last finger leaves the picture.
  void _scaleEnd(ScaleEndDetails details) {
    _pendingScale = null;
    _endTouchDrag();
  }

  /// Settles even when the final stationary finger does not emit a scale-end callback.
  void _returnToMinimum() {
    if (!mounted || _touches.isNotEmpty || _zoom >= 1 || _spring.isAnimating) {
      return;
    }
    _springZoom = _zoom;
    _springPan = _pan;
    _springTargetPan = Offset.zero;
    _spring.forward(from: 0);
  }

  /// Reserves a held finger for dragging remote content while ordinary swipes pan the view.
  void _holdStart(LongPressStartDetails details) {
    if (!controller.controlling || _touchOrigin == null) return;
    final point = _trackpad
        ? _cursor
        : _geometry?.toSource(details.localPosition);
    if (point == null) return;
    _heldOrigin = point;
    _focus.requestFocus();
  }

  /// Starts the native drag at the held position before forwarding its movement.
  void _holdMove(LongPressMoveUpdateDetails details) {
    final origin = _heldOrigin;
    final geometry = _geometry;
    if (origin == null || geometry == null || !controller.controlling) return;
    if (!_touchDown) {
      controller.send({
        'type': 'pointer',
        'phase': 'down',
        'button': 0,
        'x': origin.dx,
        'y': origin.dy,
      });
      _touchDown = true;
    }
    if (_trackpad) {
      _cursor = Offset(
        (origin.dx +
                details.offsetFromOrigin.dx *
                    geometry.source.width /
                    geometry.rect.width)
            .clamp(0, geometry.source.width - 1),
        (origin.dy +
                details.offsetFromOrigin.dy *
                    geometry.source.height /
                    geometry.rect.height)
            .clamp(0, geometry.source.height - 1),
      );
      controller.send({
        'type': 'pointer',
        'phase': 'move',
        'button': 0,
        'x': _cursor.dx,
        'y': _cursor.dy,
      });
      _viewChanges.value++;
    } else {
      _pointer(details.localPosition, 'move', 0, clamp: true);
    }
  }

  /// Completes a held drag or invokes a stationary long press on the remote target.
  void _holdEnd(LongPressEndDetails details) {
    if (_touchDown) {
      _endTouchDrag();
    } else if (_heldOrigin != null) {
      _tap(details.localPosition, long: true);
    }
    _heldOrigin = null;
  }

  /// Returns the native mouse button before ending a drag or starting a pinch.
  void _endTouchDrag() {
    if (!_touchDown) return;
    controller.send({
      'type': 'pointer',
      'x': _cursor.dx,
      'y': _cursor.dy,
      'phase': 'up',
      'button': 0,
    });
    _touchDown = false;
  }

  /// Opens the system keyboard directly over the remote editing surface.
  void _text() {
    controller.releaseInput();
    _focus.requestFocus();
    _keyboard.show(
      viewId: View.of(context).viewId,
      brightness: Theme.of(context).brightness,
    );
  }

  /// Updates the native encoder budget and renegotiates geometry when resolution changes.
  Future<void> _settings() async {
    controller.releaseInput();
    final previousWidth = controller.maxWidth;
    await showDialog<void>(
      context: context,
      builder: (context) => StatefulBuilder(
        builder: (context, update) => AlertDialog(
          title: Text(context.l10n.uiWorkspaceDeviceSurfaceContentTitle),
          content: SizedBox(
            width: 340,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  context.l10n.uiWorkspaceDeviceSurfaceContentChildren(
                    (controller.maxFps).toString(),
                  ),
                ),
                Slider(
                  value: controller.maxFps
                      .clamp(1, controller.frameRateLimit)
                      .toDouble(),
                  min: 1,
                  max: controller.frameRateLimit.toDouble(),
                  divisions: controller.frameRateLimit > 1
                      ? controller.frameRateLimit - 1
                      : null,
                  onChanged: controller.frameRateLimit > 1
                      ? (v) => update(() => controller.maxFps = v.round())
                      : null,
                ),
                Text(
                  context.l10n.uiWorkspaceDeviceSurfaceContentChildren2(
                    (controller.maxWidth).toString(),
                  ),
                ),
                Slider(
                  value: controller.maxWidth.toDouble(),
                  min: 640,
                  max: 3840,
                  divisions: 20,
                  onChanged: (v) =>
                      update(() => controller.maxWidth = v.round()),
                ),
                Text(
                  context.l10n.uiWorkspaceDeviceSurfaceContentChildren3(
                    (controller.bandwidthKbps).toString(),
                  ),
                ),
                Slider(
                  value: controller.bandwidthKbps.toDouble(),
                  min: 500,
                  max: 50000,
                  divisions: 99,
                  onChanged: (v) =>
                      update(() => controller.bandwidthKbps = v.round()),
                ),
                Text(
                  context.l10n.uiWorkspaceDeviceSurfaceContentChildren4,
                  style: TextStyle(fontSize: 12),
                ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(context.l10n.completed),
            ),
          ],
        ),
      ),
    );
    controller.applyVideoSettings(previousWidth: previousWidth);
  }

  /// Switches video and input together to one attached screen on the same owner.
  Future<void> _selectScreen() async {
    final target = await showWorkspaceDeviceScreenPicker(
      context,
      nodeId: controller.nodeId,
      windowId: controller.windowId,
    );
    if (target != null && mounted) {
      await _switchTarget(target.windowId, target.title);
    }
  }

  /// Pins video and input to a window on this artifact's existing owner.
  Future<void> _lockWindow() async {
    final target = await showWorkspaceDeviceWindowPicker(
      context,
      nodeId: controller.nodeId,
      windowId: controller.windowId,
    );
    if (target != null && mounted) {
      await _switchTarget(target.windowId, target.title);
    }
  }

  Future<void> _reselectBrowser() async {
    final selection = await widget.onReselectBrowser!();
    if (!mounted || selection == null) return;
    final surface = selection.surface;
    final title = surface.title.isEmpty ? surface.packageName : surface.title;
    if (surface.windowId == controller.windowId) {
      widget.onTargetChanged(surface.windowId, title);
      controller.retry();
      return;
    }
    await _switchTarget(surface.windowId, title);
  }

  /// Clears local gesture state as the controller releases the old native target.
  Future<void> _switchTarget(String? windowId, String title) async {
    if (controller.windowId == windowId) return;
    _keyboard.close();
    _pendingScale = null;
    _touches.clear();
    _gestureTouches.clear();
    _geometry = null;
    _buttons.clear();
    _touchDown = false;
    _touchOrigin = null;
    _cursorInitialized = false;
    _resetZoom();
    final onChanged = widget.onTargetChanged;
    if (await controller.switchWindow(windowId)) onChanged(windowId, title);
  }

  /// Restores the full fitted picture after a local zoom or target change.
  void _resetZoom() {
    _spring.stop();
    _zoom = 1;
    _pan = Offset.zero;
    _updateView();
  }

  /// Keeps repeated navigation and modifier shortcuts within thumb reach.
  Future<void> _shortcuts() async {
    _keyboard.close();
    controller.releaseInput();
    final names = {
      'BACK': context.l10n.uiWorkspaceDeviceSurfaceContentShortcuts,
      'HOME': 'Home',
      'RECENTS': context.l10n.uiWorkspaceDeviceSurfaceContentShortcuts2,
      'ENTER': context.l10n.uiWorkspaceDeviceSurfaceContentShortcuts3,
      'TAB': 'Tab',
      'ESCAPE': 'Esc',
      'BACKSPACE': context.l10n.uiWorkspaceDeviceSurfaceContentShortcuts4,
      'DELETE': context.l10n.delete,
      'END': 'End',
      'LEFT': '←',
      'UP': '↑',
      'RIGHT': '→',
      'DOWN': '↓',
      'NOTIFICATIONS': context.l10n.uiWorkspaceDeviceSurfaceContentShortcuts5,
      'QUICK_SETTINGS': context.l10n.uiWorkspaceDeviceSurfaceContentShortcuts6,
    };
    const chords = {
      'Ctrl+C': [224, 6],
      'Ctrl+V': [224, 25],
      'Ctrl+X': [224, 27],
      'Ctrl+A': [224, 4],
      'Ctrl+Z': [224, 29],
      'Alt+Tab': [226, 43],
      'Cmd+C': [227, 6],
      'Cmd+V': [227, 25],
    };
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (context) => SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        context.l10n.uiWorkspaceDeviceSurfaceContentChild2,
                        style: Theme.of(context).textTheme.titleMedium,
                      ),
                    ),
                    IconButton(
                      tooltip: context.l10n.close,
                      onPressed: () => Navigator.pop(context),
                      icon: const Icon(Icons.close),
                    ),
                  ],
                ),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    for (final key
                        in controller.capabilities?.systemKeys ?? <String>[])
                      OutlinedButton(
                        style: OutlinedButton.styleFrom(
                          minimumSize: const Size(64, 48),
                        ),
                        onPressed: () =>
                            _action('press_key', {'key_code': key}),
                        child: Text(names[key] ?? key),
                      ),
                  ],
                ),
                if (controller.capabilities?.physicalKeyboard == true) ...[
                  const Padding(
                    padding: EdgeInsets.symmetric(vertical: 12),
                    child: Divider(height: 1),
                  ),
                  Wrap(
                    spacing: 8,
                    runSpacing: 8,
                    children: [
                      for (final chord in chords.entries)
                        OutlinedButton(
                          style: OutlinedButton.styleFrom(
                            minimumSize: const Size(88, 48),
                          ),
                          onPressed: () {
                            controller.releaseInput();
                            for (final key in chord.value) {
                              controller.send({
                                'type': 'key',
                                'usage': key,
                                'down': true,
                              });
                            }
                            for (final key in chord.value.reversed) {
                              controller.send({
                                'type': 'key',
                                'usage': key,
                                'down': false,
                              });
                            }
                          },
                          child: Text(chord.key),
                        ),
                    ],
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// Dispatches menu commands and returns keyboard focus to the picture in control mode.
  Future<void> _selectAction(_DeviceSurfaceAction action) async {
    switch (action) {
      case _DeviceSurfaceAction.control:
        _keyboard.close();
        if (controller.controlling || controller.connectingControl) {
          _touchDown = false;
          _touchOrigin = null;
          _buttons.clear();
          await controller.stopControl();
        } else {
          controller.startControl();
        }
      case _DeviceSurfaceAction.screen:
        await _selectScreen();
      case _DeviceSurfaceAction.lockWindow:
        await _lockWindow();
      case _DeviceSurfaceAction.desktop:
        await _switchTarget(
          null,
          context.l10n.uiWorkspaceDeviceSurfaceContentSelectAction,
        );
      case _DeviceSurfaceAction.trackpad:
        controller.releaseInput();
        _touchDown = false;
        _touchOrigin = null;
        setState(() => _trackpad = !_trackpad);
      case _DeviceSurfaceAction.shortcuts:
        await _shortcuts();
      case _DeviceSurfaceAction.settings:
        await _settings();
      case _DeviceSurfaceAction.fixed:
        widget.fixed.value = !widget.fixed.value;
      case _DeviceSurfaceAction.resetZoom:
        _resetZoom();
      case _DeviceSurfaceAction.openPage:
        widget.onOpenPage?.call();
    }
    if (mounted && (controller.controlling || controller.connectingControl)) {
      _focus.requestFocus();
    }
  }

  /// Changes only the local framing of the existing target.
  void _toggleFraming() {
    final focused = !_focusView;
    controller.releaseInput();
    _buttons.clear();
    _touchDown = false;
    _touchOrigin = null;
    _heldOrigin = null;
    _pendingScale = null;
    setState(() => _focusViewOverride = focused);
    _resetZoom();
  }

  Future<void> _takeScreenshot() async {
    final showScreenshot = widget.onBrowserScreenshot;
    if (_takingScreenshot || showScreenshot == null) return;
    controller.releaseInput();
    _keyboard.close();
    setState(() => _takingScreenshot = true);
    try {
      final frame = await controller.captureFrame();
      if (mounted) await showScreenshot(frame.data);
    } catch (error) {
      if (mounted) AppToastController.instance.show('截图失败 · $error');
    } finally {
      if (mounted) setState(() => _takingScreenshot = false);
    }
  }

  /// Reserves space for controls so the entire remote picture remains accessible.
  @override
  Widget build(BuildContext context) {
    final content = Column(
      children: [
        Expanded(
          child: _windowView
              ? Padding(
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(16),
                    child: _buildPicture(),
                  ),
                )
              : _buildPicture(),
        ),
        _buildControls(),
      ],
    );
    if (widget.onOpenPage != null) {
      return content;
    }
    return Scaffold(
      backgroundColor: const Color(0xff121212),
      appBar: AppBar(
        title: ValueListenableBuilder(
          valueListenable: widget.title,
          builder: (_, title, _) {
            final owner = widget.owner?.deviceName ?? '本设备';
            if (!_windowView) {
              return Text(context.l10n.uiWorkspaceDeviceSurfaceContentBuilder(title, owner), overflow: TextOverflow.ellipsis);
            }
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, maxLines: 1, overflow: TextOverflow.ellipsis),
                Text(owner, style: Theme.of(context).textTheme.labelMedium),
              ],
            );
          },
        ),
        actions: [
          if (_windowView && !_snapshotOnly)
            ListenableBuilder(
              listenable: controller,
              builder: (context, _) => PopupMenuButton<bool>(
                tooltip: '画面模式',
                icon: Icon(
                  controller.useSnapshots
                      ? Icons.image_outlined
                      : Icons.videocam_outlined,
                ),
                onSelected: (snapshots) {
                  _keyboard.close();
                  _buttons.clear();
                  _touchDown = false;
                  _heldOrigin = null;
                  controller.setSnapshotMode(snapshots);
                },
                itemBuilder: (_) => [
                  CheckedPopupMenuItem(
                    value: false,
                    checked: !controller.useSnapshots,
                    child: const Text('实时视频'),
                  ),
                  CheckedPopupMenuItem(
                    value: true,
                    checked: controller.useSnapshots,
                    child: const Text('截图视图'),
                  ),
                ],
              ),
            ),
          if (_windowView)
            IconButton(
              tooltip: _focusView ? '切换到完整视图' : '切换到聚焦视图',
              onPressed: _toggleFraming,
              icon: Icon(_focusView ? Icons.fit_screen : Icons.crop_free),
            ),
          if (widget.onBrowserScreenshot != null)
            IconButton(
              tooltip: '截图',
              onPressed: _takingScreenshot ? null : _takeScreenshot,
              icon: const Icon(Icons.photo_camera_outlined),
            ),
        ],
      ),
      body: content,
    );
  }

  /// Keeps frequent controls above the keyboard and inside the device safe area.
  Widget _buildControls() => ListenableBuilder(
    listenable: Listenable.merge([controller, _keyboard]),
    builder: (context, _) {
      final theme = Theme.of(context);
      final keyboardVisible = _keyboard.attached && _keyboardVisible;
      final controlLabel = switch (controller) {
        _ when controller.connectingControl =>
          context.l10n.uiWorkspaceDeviceSurfaceContentBuilder2,
        _ when controller.releasingControl =>
          context.l10n.uiWorkspaceDeviceSurfaceContentBuilder3,
        _ when controller.controlling =>
          context.l10n.uiWorkspaceDeviceSurfaceContentBuilder4,
        _ when controller.controlError != null =>
          context.l10n.uiWorkspaceDeviceSurfaceContentBuilder5,
        _ => context.l10n.uiWorkspaceDeviceSurfaceContentBuilder6,
      };
      final canControl =
          !controller.switchingWindow &&
          !controller.releasingControl &&
          (controller.controlling ||
              controller.connectingControl ||
              ((controller.presenter != null ||
                      controller.snapshot.value != null) &&
                  controller.error == null));
      return Material(
        color: theme.colorScheme.surface.withValues(alpha: 0.75),
        child: SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
            child: Row(
              children: [
                Expanded(
                  child: TextButton.icon(
                    style: TextButton.styleFrom(minimumSize: const Size(0, 48)),
                    onPressed: canControl
                        ? () => _selectAction(_DeviceSurfaceAction.control)
                        : null,
                    icon: Icon(
                      controller.controlling
                          ? Icons.pause_circle_outline
                          : Icons.control_camera,
                      size: 20,
                    ),
                    label: Text(
                      controlLabel,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ),
                Expanded(
                  child: TextButton.icon(
                    style: TextButton.styleFrom(minimumSize: const Size(0, 48)),
                    onPressed: controller.controlling
                        ? () {
                            if (keyboardVisible) {
                              _keyboard.close();
                            } else {
                              _text();
                            }
                          }
                        : null,
                    icon: Icon(
                      keyboardVisible
                          ? Icons.keyboard_hide
                          : Icons.keyboard_outlined,
                      size: 20,
                    ),
                    label: Text(
                      keyboardVisible
                          ? context.l10n.noticeCollapse
                          : context.l10n.settingsDataInputTokens,
                    ),
                  ),
                ),
                Expanded(
                  child: TextButton.icon(
                    style: TextButton.styleFrom(minimumSize: const Size(0, 48)),
                    onPressed: controller.controlling
                        ? () => _selectAction(_DeviceSurfaceAction.shortcuts)
                        : null,
                    icon: const Icon(Icons.space_bar, size: 20),
                    label: Text(
                      context.l10n.uiWorkspaceDeviceSurfaceContentChild2,
                    ),
                  ),
                ),
                _buildMenu(),
              ],
            ),
          ),
        ),
      );
    },
  );

  /// Groups viewing, target selection, and manual control in a single menu.
  Widget _buildMenu() => ListenableBuilder(
    listenable: controller,
    builder: (context, _) => PopupMenuButton<_DeviceSurfaceAction>(
      tooltip: controller.controlling
          ? context.l10n.uiWorkspaceDeviceSurfaceContentTooltip
          : context.l10n.uiWorkspaceDeviceSurfaceContentTooltip2,
      icon: Icon(
        Icons.more_vert,
        color: controller.controlling
            ? Theme.of(context).colorScheme.primary
            : null,
      ),
      enabled: !controller.switchingWindow,
      onSelected: _selectAction,
      position: PopupMenuPosition.over,
      itemBuilder: (_) => [
        if (!_windowView) ...[
          PopupMenuItem(
            value: _DeviceSurfaceAction.screen,
            child: Text(context.l10n.uiWorkspaceDeviceSurfaceContentChild3),
          ),
          PopupMenuItem(
            value: _DeviceSurfaceAction.lockWindow,
            child: Text(
              controller.windowId == null ||
                      controller.windowId!.startsWith('display:')
                  ? context.l10n.uiWorkspaceDeviceSurfaceContentChild4
                  : context.l10n.uiWorkspaceDeviceSurfaceContentChild5,
            ),
          ),
          if (controller.windowId != null)
            PopupMenuItem(
              value: _DeviceSurfaceAction.desktop,
              child: Text(context.l10n.uiWorkspaceDeviceSurfaceContentChild6),
            ),
        ],
        if (widget.onOpenPage != null)
          PopupMenuItem(
            value: _DeviceSurfaceAction.openPage,
            child: Text(context.l10n.uiWorkspaceDeviceSurfaceContentChild7),
          ),
        const PopupMenuDivider(),
        CheckedPopupMenuItem(
          value: _DeviceSurfaceAction.fixed,
          checked: widget.fixed.value,
          child: Text(context.l10n.uiWorkspaceDeviceSurfaceFixed),
        ),
        if (controller.controlling) ...[
          PopupMenuItem(
            value: _DeviceSurfaceAction.trackpad,
            child: Text(
              _trackpad
                  ? context.l10n.uiWorkspaceDeviceSurfaceContentChild8
                  : context.l10n.uiWorkspaceDeviceSurfaceContentChild9,
            ),
          ),
        ],
        if (_zoom != 1 || _pan != Offset.zero)
          PopupMenuItem(
            value: _DeviceSurfaceAction.resetZoom,
            child: Text(context.l10n.attachmentResetZoom),
          ),
        if (!controller.useSnapshots)
          PopupMenuItem(
            value: _DeviceSurfaceAction.settings,
            child: Text(context.l10n.uiWorkspaceDeviceSurfaceContentTitle),
          ),
      ],
    ),
  );

  /// Lays out the native texture only when the geometry, viewer state or target changes.
  Widget _buildPicture() => Focus(
    focusNode: _focus,
    onFocusChange: _focusChanged,
    onKeyEvent: _key,
    child: ListenableBuilder(
      listenable: controller,
      builder: (context, _) => LayoutBuilder(
        builder: (context, constraints) {
          if (controller.error != null && !controller.switchingWindow) {
            _geometry = null;
            return Center(
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Padding(
                      padding: const EdgeInsets.all(16),
                      child: SelectableText(controller.error!),
                    ),
                    TextButton(
                      onPressed: controller.retry,
                      child: Text(context.l10n.retry),
                    ),
                    if (widget.onReselectBrowser != null)
                      TextButton(
                        onPressed: _reselectBrowser,
                        child: const Text('重新选择窗口'),
                      ),
                  ],
                ),
              ),
            );
          }
          final presenter = controller.presenter;
          final hasFrame = controller.useSnapshots
              ? controller.snapshot.value != null
              : presenter != null;
          if (!hasFrame || controller.switchingWindow) {
            _geometry = null;
            return Center(
              child: Text(
                controller.switchingWindow
                    ? context.l10n.uiWorkspaceDeviceSurfaceContentChild10
                    : context.l10n.uiWorkspaceDeviceSurfaceContentChild11,
              ),
            );
          }
          if (constraints.biggest.isEmpty) {
            _geometry = null;
            return const SizedBox.shrink();
          }
          final geometry = DeviceSurfaceGeometry(
            viewport: constraints.biggest,
            source: Size(
              controller.sourceWidth.toDouble(),
              controller.sourceHeight.toDouble(),
            ),
            fill: _focusView,
            zoom: _zoom,
            pan: _pan,
          );
          _geometry = geometry;
          if (!_cursorInitialized) {
            _cursor = Offset(
              controller.sourceWidth / 2,
              controller.sourceHeight / 2,
            );
            _cursorInitialized = true;
          }
          final localCursor = _trackpad && controller.controlling;
          return ClipRect(
            child: Listener(
              onPointerDown: _pointerDown,
              onPointerHover: (e) {
                if (e.kind != PointerDeviceKind.touch) {
                  _pointer(e.localPosition, 'move', 0);
                }
              },
              onPointerMove: (e) {
                if (_touches.containsKey(e.pointer)) {
                  _touches[e.pointer] = e.localPosition;
                  if (_trackpad &&
                      _touches.length == 1 &&
                      _heldOrigin == null) {
                    _moveCursor(e.localDelta);
                  }
                }
                if (_buttons.containsKey(e.pointer)) {
                  _pointer(
                    e.localPosition,
                    'move',
                    _buttons[e.pointer]!,
                    clamp: true,
                  );
                }
              },
              onPointerUp: _pointerUp,
              onPointerCancel: _pointerCancel,
              onPointerSignal: _wheel,
              child: GestureDetector(
                behavior: HitTestBehavior.opaque,
                supportedDevices: const {PointerDeviceKind.touch},
                dragStartBehavior: DragStartBehavior.down,
                onTapUp: _fixedTouch ? null : (d) => _tap(d.localPosition),
                onLongPressStart: _fixedTouch ? null : _holdStart,
                onLongPressMoveUpdate: _fixedTouch ? null : _holdMove,
                onLongPressEnd: _fixedTouch ? null : _holdEnd,
                onScaleStart: _fixedTouch ? null : _scaleStart,
                onScaleUpdate: _fixedTouch ? null : _scaleUpdate,
                onScaleEnd: _fixedTouch ? null : _scaleEnd,
                child: RepaintBoundary(
                  child: SizedBox.fromSize(
                    size: constraints.biggest,
                    child: Stack(
                      clipBehavior: Clip.hardEdge,
                      children: [
                        const Positioned.fill(
                          child: ColoredBox(color: Color(0xff121212)),
                        ),
                        Positioned.fill(
                          child: Flow(
                            delegate: _DeviceViewportFlow(
                              changes: _viewChanges,
                              geometry: () => _geometry,
                              fittedSize: DeviceSurfaceGeometry(
                                viewport: geometry.viewport,
                                source: geometry.source,
                              ).rect.size,
                            ),
                            children: [
                              RepaintBoundary(
                                child: controller.useSnapshots
                                    ? ValueListenableBuilder(
                                        valueListenable: controller.snapshot,
                                        builder: (context, image, _) =>
                                            RawImage(
                                              image: image,
                                              fit: BoxFit.fill,
                                            ),
                                      )
                                    : presenter!.buildView(),
                              ),
                            ],
                          ),
                        ),
                        Positioned.fill(
                          child: IgnorePointer(
                            child: CustomPaint(
                              key: const ValueKey('device-pointer-overlay'),
                              painter: _DeviceFramePainter(
                                changes: localCursor
                                    ? _viewChanges
                                    : Listenable.merge([
                                        _viewChanges,
                                        controller.cursor,
                                      ]),
                                geometry: () => _geometry,
                                remoteCursor: () =>
                                    localCursor ? null : controller.cursor.value,
                                cursor: () => localCursor ? _cursor : null,
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    ),
  );

  /// Returns held keys before the remote input surface loses its focus node.
  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    widget.fixed.removeListener(_fixedChanged);
    controller.releaseInput();
    _keyboard.dispose();
    _spring.dispose();
    _viewChanges.dispose();
    _focus.dispose();
    super.dispose();
  }
}

/// Keeps the texture's layout fixed while composing viewport motion at display refresh cadence.
class _DeviceViewportFlow extends FlowDelegate {
  /// Listens only for local paint changes, independently of the network and video decoder.
  _DeviceViewportFlow({
    required Listenable changes,
    required this.geometry,
    required this.fittedSize,
  }) : super(repaint: changes);
  final DeviceSurfaceGeometry? Function() geometry;
  final Size fittedSize;

  /// Allocates the fitted texture once per viewport or source-size change.
  @override
  BoxConstraints getConstraintsForChild(int i, BoxConstraints constraints) =>
      BoxConstraints.tight(fittedSize);

  /// Translates and scales the retained child layer without repeating video layout or builds.
  @override
  void paintChildren(FlowPaintingContext context) {
    final current = geometry();
    if (current == null) return;
    final rect = current.rect;
    context.paintChild(
      0,
      transform: Matrix4.identity()
        ..translateByDouble(rect.left, rect.top, 0, 1)
        ..scaleByDouble(
          rect.width / fittedSize.width,
          rect.height / fittedSize.height,
          1,
          1,
        ),
    );
  }

  /// Recomputes fitted constraints only when the viewport or source aspect ratio changes.
  @override
  bool shouldRelayout(covariant _DeviceViewportFlow oldDelegate) =>
      oldDelegate.fittedSize != fittedSize;

  /// Refreshes the transform when the controller replaces presentation or geometry.
  @override
  bool shouldRepaint(covariant _DeviceViewportFlow oldDelegate) => true;
}

class _DeviceFramePainter extends CustomPainter {
  /// Repaints the cursor independently of video layout and viewing controls.
  _DeviceFramePainter({
    required Listenable changes,
    required DeviceSurfaceGeometry? Function() geometry,
    required Offset? Function() cursor,
    required DeviceSurfaceCursor? Function() remoteCursor,
  }) : _remoteCursor = remoteCursor,
       _geometry = geometry,
       _cursor = cursor,
       super(repaint: changes);
  final DeviceSurfaceGeometry? Function() _geometry;
  final Offset? Function() _cursor;
  final DeviceSurfaceCursor? Function() _remoteCursor;

  /// Exposes the current cursor without retaining an obsolete gesture snapshot.
  Offset? get cursor => _cursor();

  /// Paints source pixels in exactly the rectangle used for input coordinate conversion.
  @override
  void paint(Canvas canvas, Size size) {
    final source = cursor;
    final geometry = _geometry();
    final remote = _remoteCursor();
    if (geometry != null &&
        remote != null &&
        remote.state.visible &&
        remote.image != null) {
      final state = remote.state;
      final origin = geometry.toViewer(
        Offset(
          (state.x - state.hotspotX).toDouble(),
          (state.y - state.hotspotY).toDouble(),
        ),
      );
      final scale = geometry.rect.width / geometry.source.width;
      final rect = Rect.fromLTWH(
        origin.dx,
        origin.dy,
        state.width * scale,
        state.height * scale,
      );
      final imageRect = Rect.fromLTWH(
        0,
        0,
        state.width.toDouble(),
        state.height.toDouble(),
      );
      canvas.save();
      canvas.clipRect(geometry.rect);
      canvas.drawImageRect(remote.image!, imageRect, rect, Paint());
      if (remote.invert != null)
        canvas.drawImageRect(
          remote.invert!,
          imageRect,
          rect,
          Paint()..blendMode = BlendMode.difference,
        );
      canvas.restore();
    }
    if (source != null && geometry != null) {
      final point = geometry.toViewer(source);
      canvas.drawCircle(point, 8, Paint()..color = Colors.black54);
      canvas.drawCircle(point, 4, Paint()..color = Colors.white);
    }
  }

  /// Refreshes visibility when the viewing mode or presentation changes.
  @override
  bool shouldRepaint(covariant _DeviceFramePainter oldDelegate) => true;
}
