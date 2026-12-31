// ignore_for_file: file_names
import 'dart:async';

import 'package:floating_windows/floating_windows.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show applyOperitMaterial3;
import '../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../core/errors/UnhandledErrorReporter.dart';
import '../../core/host/RuntimeWindowCamera.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../features/packages/screens/ToolPkgUiLauncherScreen.dart';
import '../theme/OperitTheme.dart' show operitColorScheme;
import 'FloatingWindowFrame.dart';
import 'FloatingWindowScope.dart';

/// Hosts an ordinary live plugin UI session on a transparent, undecorated root.
class FloatingWindowApp extends StatefulWidget {
  /// Creates a transparent host for the launched plugin route.
  const FloatingWindowApp({
    super.key,
    required this.launch,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
  });
  final FloatingWindowLaunch launch;
  final GeneratedCoreProxyClients clients;

  /// Owns the plugin session and its appearance subscription.
  @override
  State<FloatingWindowApp> createState() => _FloatingWindowAppState();
}

class _FloatingWindowAppState extends State<FloatingWindowApp>
    with WidgetsBindingObserver {
  final _session = ToolPkgUiSessionController();
  late final _preferences = UserPreferencesManager(
    clients: widget.clients,
  ).windowPreferencesFlow();

  RuntimeWindowCamera? _camera;
  final _frame = GlobalKey<FloatingWindowFrameState>();

  /// Sends geometry and camera commands to the active window without remounting its route.
  Future<Object?> _contentCommand(String name) async {
    if (name == windowCameraCaptureCommand) return _camera?.capture();
    if (name == windowCameraStopCommand) {
      await _camera?.stop();
      return null;
    }
    final layout = switch (name) {
      'window.fullscreen.enter' => FloatingWindowLayout.fullscreen,
      'window.fullscreen.exit' => FloatingWindowLayout.floating,
      'window.bottomHalf' => FloatingWindowLayout.bottomHalf,
      'window.bubble' => FloatingWindowLayout.bubble,
      _ => throw ArgumentError('Unknown window content command: $name'),
    };
    final frame = _frame.currentState;
    if (frame == null) throw StateError('Window content is not ready');
    await frame.setLayout(layout);
    return null;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.hidden ||
        state == AppLifecycleState.paused ||
        state == AppLifecycleState.detached) {
      unawaited(_camera?.stop());
    }
  }

  @override
  void initState() {
    super.initState();
    if (windowCameraSupported &&
        (!windowCameraNeedsActivity ||
            widget.launch.onBeforeCloseChanged != null)) {
      _camera = RuntimeWindowCamera();
      WidgetsBinding.instance.addObserver(this);
    }
    FloatingWindows.setContentCommandHandler(widget.launch, _contentCommand);
    FloatingWindows.setBeforeClose(widget.launch, () async {
      final stopping = _camera?.stop();
      await _session.close();
      await stopping;
    });
  }

  @override
  void dispose() {
    FloatingWindows.setBeforeClose(widget.launch, null);
    FloatingWindows.setContentCommandHandler(widget.launch, null);
    if (_camera != null) {
      WidgetsBinding.instance.removeObserver(this);
      _camera?.dispose();
    }
    super.dispose();
  }

  /// Waits for the committed palette before mounting the plugin's first frame.
  @override
  Widget build(BuildContext context) {
    return StreamBuilder<
      ({ThemePreferenceSnapshot appearance, AppLanguage language})
    >(
      stream: _preferences,
      builder: (context, preferences) {
        if (preferences.hasError) {
          Error.throwWithStackTrace(
            preferences.error!,
            preferences.stackTrace!,
          );
        }
        final snapshot = preferences.data;
        if (snapshot == null) return const SizedBox.shrink();
        return _buildWindow(snapshot.appearance, snapshot.language);
      },
    );
  }

  /// Applies the selected app palette while keeping the window surface clear.
  Widget _buildWindow(
    ThemePreferenceSnapshot appearance,
    AppLanguage language,
  ) {
    final payload = widget.launch.payload;
    final plugin = core_proxy.ToolPkgContainerRuntime.fromJson(
      (payload['plugin'] as Map).cast<String, Object?>(),
    );

    /// Matches the main app's colors for either system brightness.
    ThemeData transparentTheme(Brightness brightness) => applyOperitMaterial3(
      ThemeData(
        useMaterial3: true,
        colorScheme: operitColorScheme(brightness, appearance),
        scaffoldBackgroundColor: Colors.transparent,
        canvasColor: Colors.transparent,
      ),
    );

    final launcher = ToolPkgUiLauncherScreen(
      clients: widget.clients,
      plugin: plugin,
      initialRouteId: payload['route'] as String,
      showLauncherChrome: false,
      showLoadingIndicator: false,
      sessionController: _session,
      initialState: (payload['state'] as Map).cast<String, Object?>(),
    );

    return MaterialApp(
      debugShowCheckedModeBanner: false,
      color: Colors.transparent,
      locale: language.locale,
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      theme: transparentTheme(Brightness.light),
      darkTheme: transparentTheme(Brightness.dark),
      themeMode: appearance.themeMode,
      themeAnimationDuration: Duration.zero,
      home: UnhandledErrorHost(
        child: Material(
          type: MaterialType.transparency,
          child: FloatingWindowFrame(
            key: _frame,
            launch: widget.launch,
            builder: (fullscreen, toolbar, resizeHandle) => FloatingWindowScope(
              camera: _camera,
              appearance: appearance,
              fullscreen: fullscreen,
              toolbar: toolbar,
              resizeHandle: resizeHandle,
              child: launcher,
            ),
          ),
        ),
      ),
    );
  }
}
