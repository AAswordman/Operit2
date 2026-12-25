// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart';
import '../../core/application/OperitBuildIdentity.dart';
import 'package:operit2/l10n/AppLocalization.dart';

/// Desktop windows share one navigation surface around their content panel.
bool get usesDesktopWindowChrome =>
    !kIsWeb &&
    (defaultTargetPlatform == TargetPlatform.macOS ||
        defaultTargetPlatform == TargetPlatform.windows ||
        defaultTargetPlatform == TargetPlatform.linux);

/// Owns the native caption appearance and its unscaled content inset per engine.
class DesktopWindowChrome extends StatefulWidget {
  const DesktopWindowChrome({
    super.key,
    required this.themeMode,
    required this.lightColorScheme,
    required this.darkColorScheme,
    required this.child,
  });

  final ThemeMode themeMode;
  final ColorScheme lightColorScheme;
  final ColorScheme darkColorScheme;
  final Widget child;

  @override
  State<DesktopWindowChrome> createState() => _DesktopWindowChromeState();
}

class _DesktopWindowChromeState extends State<DesktopWindowChrome>
    with WidgetsBindingObserver {
  static const _channel = MethodChannel('operit/window_chrome');
  double _topInset = 0;
  bool _maximized = false;

  @override
  void initState() {
    super.initState();
    if (usesDesktopWindowChrome) {
      WidgetsBinding.instance.addObserver(this);
      _channel.setMethodCallHandler(_handleNativeCall);
      unawaited(_configure());
    }
  }

  @override
  void didUpdateWidget(DesktopWindowChrome oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (usesDesktopWindowChrome &&
        (widget.themeMode != oldWidget.themeMode ||
            widget.lightColorScheme != oldWidget.lightColorScheme ||
            widget.darkColorScheme != oldWidget.darkColorScheme)) {
      unawaited(_configure());
    }
  }

  @override
  void didChangePlatformBrightness() => unawaited(_configure());

  Future<void> _configure() async {
    final dark = switch (widget.themeMode) {
      ThemeMode.dark => true,
      ThemeMode.light => false,
      ThemeMode.system =>
        WidgetsBinding.instance.platformDispatcher.platformBrightness ==
            Brightness.dark,
    };
    final scheme = dark ? widget.darkColorScheme : widget.lightColorScheme;
    try {
      final inset = await _channel.invokeMethod<num>('configure', {
        'dark': dark,
        'backgroundColor': scheme.surfaceContainerLow.toARGB32(),
        'foregroundColor': scheme.onSurface.toARGB32(),
      });
      if (mounted && inset != null) _updateInset(inset);
    } on MissingPluginException {
      // Widget previews and an older native runner keep their normal caption.
    }
  }

  Future<void> _handleNativeCall(MethodCall call) async {
    if (call.method == 'topInsetChanged' && call.arguments is num) {
      _updateInset(call.arguments as num);
    } else if (call.method == 'maximizedChanged' && call.arguments is bool) {
      _updateMaximized(call.arguments as bool);
    }
  }

  void _updateInset(num value) {
    final inset = value.toDouble();
    if (mounted && inset.isFinite && inset >= 0 && inset != _topInset) {
      setState(() => _topInset = inset);
    }
  }

  /// Stores the native zoom state that chooses the caption's maximize action.
  void _updateMaximized(bool maximized) {
    if (mounted && maximized != _maximized) {
      setState(() => _maximized = maximized);
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    if (usesDesktopWindowChrome) _channel.setMethodCallHandler(null);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _DesktopCaptionInset(
    topInset: _topInset,
    maximized: _maximized,
    child: widget.child,
  );
}

class _DesktopCaptionInset extends InheritedWidget {
  const _DesktopCaptionInset({
    required this.topInset,
    required this.maximized,
    required super.child,
  });

  final double topInset;
  final bool maximized;

  @override
  bool updateShouldNotify(_DesktopCaptionInset oldWidget) =>
      topInset != oldWidget.topInset || maximized != oldWidget.maximized;
}

/// Shares one surrounding material across the caption, navigation and content margins.
class DesktopWindowFrame extends StatefulWidget {
  /// Creates the desktop surround independently of private sidebar backgrounds.
  const DesktopWindowFrame({
    super.key,
    required this.child,
    this.snapshot = ThemePreferenceDefaults.snapshot,
    this.zoom = 1,
  });

  final Widget child;
  final ThemePreferenceSnapshot snapshot;
  final double zoom;

  /// Retains the inner panel's geometry while routes and window dimensions change.
  @override
  State<DesktopWindowFrame> createState() => _DesktopWindowFrameState();
}

class _DesktopWindowFrameState extends State<DesktopWindowFrame> {
  final _geometry = _DesktopFrameGeometry();

  /// Paints the surrounding material only outside the clipped content panel.
  @override
  Widget build(BuildContext context) {
    if (!usesDesktopWindowChrome) return widget.child;
    final topInset =
        (context
                .dependOnInheritedWidgetOfExactType<_DesktopCaptionInset>()
                ?.topInset ??
            0) /
        widget.zoom;
    final snapshot = widget.snapshot;
    final style = snapshot.surfaceStyleFor(ThemeSurfaceRegion.sidebar);
    final surround = Theme.of(context).colorScheme.surfaceContainerLow;
    return _DesktopFrameGeometryScope(
      geometry: _geometry,
      child: Stack(
        key: _geometry.frameKey,
        fit: StackFit.expand,
        children: [
          Positioned.fill(
            child: ClipPath(
              clipper: _DesktopSurroundClipper(_geometry),
              child: ThemeGlassSurface(
                color:
                    snapshot.useBackgroundImage &&
                        style == ThemeSurfaceStyle.normal
                    ? surround.withValues(alpha: 0.28)
                    : surround,
                surfaceStyle: style,
                layer: ThemeGlassSurfaceLayer.panel,
                transparentAlpha: 0.24,
                clip: false,
                child: const SizedBox.expand(),
              ),
            ),
          ),
          LayoutBuilder(
            builder: (context, constraints) {
              final captionHeight = constraints.hasBoundedHeight
                  ? math.min(topInset, constraints.maxHeight)
                  : topInset;
              return Column(
                children: [
                  SizedBox(
                    height: captionHeight,
                    child:
                        !kIsWeb &&
                            defaultTargetPlatform == TargetPlatform.windows &&
                            captionHeight > 0
                        ? ClipRect(
                            child: OverflowBox(
                              alignment: Alignment.topCenter,
                              minHeight: topInset,
                              maxHeight: topInset,
                              child: const _DesktopWindowCaption(),
                            ),
                          )
                        : null,
                  ),
                  Expanded(
                    child: topInset > 0
                        ? MediaQuery.removePadding(
                            context: context,
                            removeTop: true,
                            child: widget.child,
                          )
                        : widget.child,
                  ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }

  /// Releases frame geometry after its render markers leave the tree.
  @override
  void dispose() {
    _geometry.dispose();
    super.dispose();
  }
}

/// Shares actual panel bounds without duplicating adaptive layout dimensions.
class _DesktopFrameGeometry extends ChangeNotifier {
  final frameKey = GlobalKey();
  _RenderDesktopPanelBounds? panel;

  /// Invalidates the surrounding clip after the inner panel has completed layout.
  void updatePanel(_RenderDesktopPanelBounds value) {
    panel = value;
    notifyListeners();
  }

  /// Removes only the marker that still owns the visible panel cutout.
  void removePanel(_RenderDesktopPanelBounds value) {
    if (panel != value) return;
    panel = null;
    notifyListeners();
  }

  /// Prevents detached render markers from retaining a disposed frame.
  @override
  void dispose() {
    panel = null;
    super.dispose();
  }
}

class _DesktopFrameGeometryScope extends InheritedWidget {
  /// Publishes one desktop surround's layout owner to its content panel.
  const _DesktopFrameGeometryScope({
    required this.geometry,
    required super.child,
  });

  final _DesktopFrameGeometry geometry;

  /// Rebinds markers only when their owning desktop frame changes.
  @override
  bool updateShouldNotify(_DesktopFrameGeometryScope oldWidget) =>
      geometry != oldWidget.geometry;
}

class _DesktopSurroundClipper extends CustomClipper<Path> {
  /// Repaints the shared shell when the actual content panel changes bounds.
  _DesktopSurroundClipper(this.geometry) : super(reclip: geometry);

  final _DesktopFrameGeometry geometry;

  /// Leaves the inner panel's background available to its own independent materials.
  @override
  Path getClip(Size size) {
    final outside = Path()..addRect(Offset.zero & size);
    final panel = geometry.panel;
    final frame = geometry.frameKey.currentContext?.findRenderObject();
    if (panel == null || !panel.attached || frame is! RenderBox) return outside;
    final bounds = MatrixUtils.transformRect(
      panel.getTransformTo(frame),
      Offset.zero & panel.size,
    );
    final inside = Path()
      ..addRRect(DesktopContentPanel.innerBorderRadius.toRRect(bounds));
    return Path.combine(PathOperation.difference, outside, inside);
  }

  /// Reuses the clip until its geometry notifier reports a layout change.
  @override
  bool shouldReclip(_DesktopSurroundClipper oldClipper) =>
      geometry != oldClipper.geometry;
}

class _DesktopPanelBounds extends SingleChildRenderObjectWidget {
  /// Registers the exact interior of a desktop panel, below its border and margin.
  const _DesktopPanelBounds({required this.geometry, required super.child});

  final _DesktopFrameGeometry geometry;

  /// Creates a layout marker rather than copying sidebar width or caption metrics.
  @override
  RenderObject createRenderObject(BuildContext context) =>
      _RenderDesktopPanelBounds(geometry);

  /// Moves an existing marker to the new desktop frame owner.
  @override
  void updateRenderObject(
    BuildContext context,
    _RenderDesktopPanelBounds renderObject,
  ) {
    renderObject.geometry = geometry;
  }
}

class _RenderDesktopPanelBounds extends RenderProxyBox {
  /// Retains the frame owner while the content panel is attached.
  _RenderDesktopPanelBounds(this._geometry);

  _DesktopFrameGeometry _geometry;

  /// Removes stale ownership before registering with a replacement frame.
  set geometry(_DesktopFrameGeometry value) {
    if (_geometry == value) return;
    _geometry.removePanel(this);
    _geometry = value;
    markNeedsLayout();
  }

  /// Restores ownership when a retained panel returns without another layout pass.
  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _geometry.updatePanel(this);
  }

  /// Updates the cutout before the surrounding layer paints this frame.
  @override
  void performLayout() {
    super.performLayout();
    _geometry.updatePanel(this);
  }

  /// Stops clipping around a panel that is no longer visible.
  @override
  void detach() {
    _geometry.removePanel(this);
    super.detach();
  }
}

/// Keeps all four content corners visible against the navigation background.
class DesktopContentPanel extends StatelessWidget {
  /// Keeps the inner surface separate from the surrounding desktop material.
  const DesktopContentPanel({super.key, required this.child});

  final Widget child;

  static const EdgeInsets margin = EdgeInsets.fromLTRB(0, 6, 8, 8);
  static const double borderWidth = 1;
  static const borderRadius = BorderRadius.all(Radius.circular(14));
  static const innerBorderRadius = BorderRadius.all(Radius.circular(13));

  /// Aligns neighboring navigation with the actual interior of the panel.
  static EdgeInsets get contentInsets => usesDesktopWindowChrome
      ? margin + const EdgeInsets.all(borderWidth)
      : EdgeInsets.zero;

  @override
  Widget build(BuildContext context) {
    if (!usesDesktopWindowChrome) return child;
    final geometry = context
        .dependOnInheritedWidgetOfExactType<_DesktopFrameGeometryScope>()
        ?.geometry;
    return Padding(
      padding: margin,
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: borderRadius,
          border: Border.all(
            width: borderWidth,
            color: Theme.of(
              context,
            ).colorScheme.outlineVariant.withValues(alpha: 0.45),
          ),
        ),
        // AppKit excludes Flutter foreground paint bounds from native hit
        // testing, including the empty interior of a stroked border. Paint the
        // frame below the platform view and expose it through a one-pixel inset.
        child: Padding(
          padding: const EdgeInsets.all(borderWidth),
          child: ClipRRect(
            borderRadius: innerBorderRadius,
            child: geometry == null
                ? child
                : _DesktopPanelBounds(geometry: geometry, child: child),
          ),
        ),
      ),
    );
  }
}

/// Draws the Windows caption over the shared background while the host owns window actions.
class _DesktopWindowCaption extends StatelessWidget {
  /// Creates the caption hosted in the inset reported by the native window.
  const _DesktopWindowCaption();

  static const _channel = MethodChannel('operit/window_chrome');

  /// Dispatches a window operation to the native owner of this Flutter engine.
  Future<void> _act(String action) => _channel.invokeMethod<void>(action);

  /// Keeps dragging separate from the caption's accessible window buttons.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final foreground = Theme.of(context).colorScheme.onSurface;
    final maximized =
        context
            .dependOnInheritedWidgetOfExactType<_DesktopCaptionInset>()
            ?.maximized ??
        false;
    return Material(
      type: MaterialType.transparency,
      child: Row(
        children: [
          Expanded(
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onPanStart: (_) => unawaited(_act('startDragging')),
              onDoubleTap: () => unawaited(_act('toggleMaximize')),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: Text(
                    operitAppDisplayName,
                    style: TextStyle(fontSize: 12, color: foreground),
                  ),
                ),
              ),
            ),
          ),
          for (final action in [
            (
              method: 'minimize',
              icon: Icons.remove,
              label: l10n.windowMinimize,
            ),
            (
              method: 'toggleMaximize',
              icon: maximized ? Icons.filter_none : Icons.crop_square,
              label: l10n.windowMaximizeRestore,
            ),
            (method: 'close', icon: Icons.close, label: l10n.close),
          ])
            SizedBox(
              width: 46,
              height: double.infinity,
              child: IconButton(
                key: ValueKey('window-caption-${action.method}'),
                padding: EdgeInsets.zero,
                iconSize: 16,
                style: IconButton.styleFrom(
                  shape: const RoundedRectangleBorder(),
                  foregroundColor: foreground,
                  hoverColor: action.method == 'close'
                      ? Colors.red.withValues(alpha: 0.75)
                      : foreground.withValues(alpha: 0.12),
                ),
                onPressed: () => unawaited(_act(action.method)),
                icon: Icon(action.icon, semanticLabel: action.label),
              ),
            ),
        ],
      ),
    );
  }
}
