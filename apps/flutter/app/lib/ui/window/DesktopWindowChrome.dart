// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import '../../core/application/OperitBuildIdentity.dart';
import '../../l10n/generated/app_localizations.dart';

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
    }
  }

  void _updateInset(num value) {
    final inset = value.toDouble();
    if (mounted && inset.isFinite && inset >= 0 && inset != _topInset) {
      setState(() => _topInset = inset);
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    if (usesDesktopWindowChrome) _channel.setMethodCallHandler(null);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      _DesktopCaptionInset(topInset: _topInset, child: widget.child);
}

class _DesktopCaptionInset extends InheritedWidget {
  const _DesktopCaptionInset({required this.topInset, required super.child});

  final double topInset;

  @override
  bool updateShouldNotify(_DesktopCaptionInset oldWidget) =>
      topInset != oldWidget.topInset;
}

/// Reserves caption space without painting over the application's background.
class DesktopWindowFrame extends StatelessWidget {
  const DesktopWindowFrame({super.key, required this.child, this.zoom = 1});

  final Widget child;
  final double zoom;

  @override
  Widget build(BuildContext context) {
    if (!usesDesktopWindowChrome) return child;
    final topInset =
        (context
                .dependOnInheritedWidgetOfExactType<_DesktopCaptionInset>()
                ?.topInset ??
            0) /
        zoom;
    return Column(
      children: [
        SizedBox(
          height: topInset,
          child:
              !kIsWeb &&
                  defaultTargetPlatform == TargetPlatform.windows &&
                  topInset > 0
              ? const _DesktopWindowCaption()
              : null,
        ),
        Expanded(
          child: topInset > 0
              ? MediaQuery.removePadding(
                  context: context,
                  removeTop: true,
                  child: child,
                )
              : child,
        ),
      ],
    );
  }
}

/// Keeps all four content corners visible against the navigation background.
class DesktopContentPanel extends StatelessWidget {
  const DesktopContentPanel({
    super.key,
    required this.child,
    this.edgeToEdge = false,
  });

  final Widget child;
  final bool edgeToEdge;

  static const EdgeInsets margin = EdgeInsets.fromLTRB(0, 6, 8, 8);
  static const double borderWidth = 1;

  /// Aligns neighboring navigation with the actual interior of the panel.
  static EdgeInsets get contentInsets => usesDesktopWindowChrome
      ? margin + const EdgeInsets.all(borderWidth)
      : EdgeInsets.zero;

  @override
  Widget build(BuildContext context) {
    if (!usesDesktopWindowChrome || edgeToEdge) return child;
    const radius = BorderRadius.all(Radius.circular(14));
    return Padding(
      padding: margin,
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: radius,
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
            borderRadius: const BorderRadius.all(Radius.circular(13)),
            child: child,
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
    final l10n = AppLocalizations.of(context)!;
    final foreground = Theme.of(context).colorScheme.onSurface;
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
              icon: Icons.filter_none,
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
