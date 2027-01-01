import 'dart:async';
import 'dart:ui' show PlatformDispatcher;

import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:desktop_widgets/desktop_widgets.dart';
import 'package:floating_windows/floating_windows.dart';
import 'package:fvp/fvp.dart' as fvp;
import 'package:operit_keep_alive/operit_keep_alive.dart';
import 'package:operit_ui/operit_ui.dart'
    show prepareLiquidGlass, OperitDesignCaptureScope;

import 'core/application/CoreApplicationService.dart';
import 'core/application/WorkActivityPresentationService.dart';
import 'core/application/OperitBuildIdentity.dart';
import 'core/bridge/PlatformCoreProxy.dart';
import 'ui/rescue/DataRescueApp.dart';
import 'core/errors/UnhandledErrorReporter.dart';
import 'core/logging/ClientLogger.dart';
import 'core/notifications/NotificationActivationService.dart';
import 'core/host/DesktopIdentityWindows.dart';
import 'core/host/IncomingAttachmentService.dart';
import 'core/host/HostInteractionProfile.dart';
import 'core/runtime/RuntimeBootstrapManager.dart';
import 'ui/features/packages/screens/GitHubOAuthLoginCallback.dart';
import 'ui/main/OperitApp.dart';
import 'ui/window/DetachedChatWindowApp.dart';
import 'ui/window/DesktopWidgetWindowApp.dart';
import 'ui/window/FloatingWindowApp.dart';
import 'ui/window/OperitWindowArguments.dart';
import 'ui/window/OperitWindowPlatform.dart';

const String _appStartupLogTag = 'AppStartup';

/// Runs the application startup sequence with structured diagnostics.
void main(List<String> arguments) async {
  late Zone startupZone;
  var applicationStarted = false;
  await runZonedGuarded(
    () async {
      startupZone = Zone.current;
      final startupStopwatch = Stopwatch()..start();
      final bindingStopwatch = Stopwatch()..start();
      WidgetsFlutterBinding.ensureInitialized();
      await HostInteraction.initialize();
      final launch =
          await platformCoreProxy.dataRescue({'operation': 'launchMode'})
              as Map;
      final clientOnly = launch['clientOnly'] == true;
      final rescueRequested = isDataRescueLaunch(
        arguments: arguments,
        route: PlatformDispatcher.instance.defaultRouteName,
        uri: Uri.base,
        hostRequested: launch['rescue'] == true,
      );
      final admission = rescueRequested
          ? null
          : await platformCoreProxy.dataRescue({
              'operation': 'runtimeLease',
              'checkBootstrap': true,
            });
      if (rescueRequested ||
          (admission is Map && admission['rescue'] == true)) {
        runApp(
          OperitDesignCaptureScope(
            name: 'Operit Data Rescue',
            child: DataRescueApp(
              startupError: admission is Map
                  ? admission['reason'] as String?
                  : null,
              canStopNormalProcess: launch['canStopNormalProcess'] == true,
              canManageFiles: launch['canManageFiles'] == true,
              canMoveSelectedFile: launch['canMoveSelectedFile'] == true,
            ),
          ),
        );
        applicationStarted = true;
        return;
      }
      fvp.registerWith();
      consumeGitHubOAuthWebCallbackAtStartup();
      final bindingElapsedMs = bindingStopwatch.elapsedMilliseconds;
      final loggerStopwatch = Stopwatch()..start();
      await ClientLogger.initialize();
      FloatingWindows.onDiagnostic = (message) =>
          ClientLogger.i(message, tag: 'FloatingWindows');
      ClientLogger.v(
        'widgets binding initialized elapsedMs=$bindingElapsedMs',
        tag: _appStartupLogTag,
        verboseLevel: VerboseLevel.level1,
      );
      ClientLogger.v(
        'client logger initialized elapsedMs=${loggerStopwatch.elapsedMilliseconds}',
        tag: _appStartupLogTag,
        verboseLevel: VerboseLevel.level1,
      );
      final hooksStopwatch = Stopwatch()..start();
      _installClientLogHooks();
      ClientLogger.v(
        'client log hooks installed elapsedMs=${hooksStopwatch.elapsedMilliseconds}',
        tag: _appStartupLogTag,
        verboseLevel: VerboseLevel.level1,
      );
      final startsDetachedChatWindow =
          _startsDetachedChatWindow(arguments) ||
          FloatingWindows.parseLaunch(arguments) != null ||
          DesktopWidgets.parseLaunch(arguments) != null;
      final windows =
          !clientOnly && !kIsWeb && HostInteraction.usesDesktopInteraction
          ? DesktopIdentityWindows(
              (await LocalRuntimeStorageBridge.defaultPaths()).runtimeRoot,
            )
          : null;
      if (startsDetachedChatWindow) {
        ClientLogger.v(
          'skip process-owned startup for detached chat window',
          tag: _appStartupLogTag,
          verboseLevel: VerboseLevel.level1,
        );
        await RuntimeBootstrapManager.instance.initializeForDetachedWindow(
          windows: windows,
        );
        ClientLogger.v(
          'detached runtime bootstrap state loaded',
          tag: _appStartupLogTag,
          verboseLevel: VerboseLevel.level1,
        );
      } else {
        NotificationActivationService.instance.initialize(arguments);
        IncomingAttachmentService.instance.initialize();
        final runtimeStopwatch = Stopwatch()..start();
        if (!await RuntimeBootstrapManager.instance.initialize(
          windows: windows,
        )) {
          return;
        }
        ClientLogger.v(
          'runtime bootstrap initialized elapsedMs=${runtimeStopwatch.elapsedMilliseconds}',
          tag: _appStartupLogTag,
          verboseLevel: VerboseLevel.level1,
        );
      }
      final glassStopwatch = Stopwatch()..start();
      await prepareLiquidGlass();
      ClientLogger.v(
        'liquid glass initialized elapsedMs=${glassStopwatch.elapsedMilliseconds}',
        tag: _appStartupLogTag,
        verboseLevel: VerboseLevel.level1,
      );
      await FloatingWindows.run(
        arguments: arguments,
        windowBuilder: (launch) {
          applicationStarted = true;
          return FloatingWindowApp(launch: launch);
        },
        application: () async {
          await DesktopWidgets.run(
            arguments: arguments,
            widgetBuilder: (launch) {
              applicationStarted = true;
              return OperitDesignCaptureScope(
                name: 'Operit Desktop Widget',
                child: DesktopWidgetWindowApp(launch: launch),
              );
            },
            application: () async {
              final windowStopwatch = Stopwatch()..start();
              final windowArguments = await readOperitWindowArguments();
              ClientLogger.v(
                'window arguments read type=${windowArguments.runtimeType} elapsedMs=${windowStopwatch.elapsedMilliseconds}',
                tag: _appStartupLogTag,
                verboseLevel: VerboseLevel.level1,
              );
              switch (windowArguments) {
                case MainWindowArguments():
                  // Only the main window owns Android's Activity platform handler.
                  // Overlay engines cannot complete SystemChrome requests.
                  await SystemChrome.setEnabledSystemUIMode(
                    SystemUiMode.edgeToEdge,
                  );
                  if (!clientOnly) {
                    windows?.bind();
                    await OperitKeepAlive.instance.initialize(
                      KeepAliveOptions(
                        applicationName: operitAppDisplayName,
                        androidServiceClassName: 'app.operit.OperitCoreService',
                        menuLabels: WorkActivityPresentationService.trayLabels,
                      ),
                    );
                  }
                  final coreStopwatch = Stopwatch()..start();
                  CoreApplicationService.instance.initialize(
                    ownsRuntime: !clientOnly,
                  );
                  ClientLogger.v(
                    'core application initialize dispatched elapsedMs=${coreStopwatch.elapsedMilliseconds}',
                    tag: _appStartupLogTag,
                    verboseLevel: VerboseLevel.level1,
                  );
                  _runMainWindow();
                  applicationStarted = true;
                  await windows?.ready();
                case final DetachedChatWindowArguments detachedArguments:
                  _runDetachedChatWindow(detachedArguments);
                  applicationStarted = true;
              }
            },
          );
        },
      );
      ClientLogger.i(
        'startup done elapsedMs=${startupStopwatch.elapsedMilliseconds}',
        tag: _appStartupLogTag,
      );
    },
    (error, stackTrace) {
      startupZone.runGuarded(() {
        if (ClientLogger.isInitialized) {
          ClientLogger.e(
            'Uncaught zone error',
            tag: _appStartupLogTag,
            error: error,
            stackTrace: stackTrace,
          );
        }
        UnhandledErrorReporter.report(
          source: 'Zone',
          error: error,
          stackTrace: stackTrace,
        );
        if (!applicationStarted) {
          runApp(
            const OperitDesignCaptureScope(
              name: 'Operit Startup Error',
              child: StartupErrorApplication(),
            ),
          );
        }
      });
    },
  );
}

/// Identifies a detached chat engine from the launch contract before startup services run.
bool _startsDetachedChatWindow(List<String> arguments) {
  if (arguments.length < 3 || arguments[0] != 'multi_window') {
    return false;
  }
  try {
    return OperitWindowArguments.parse(arguments[2])
        is DetachedChatWindowArguments;
  } catch (_) {
    return false;
  }
}

/// Starts the main application window without touching runtime services.
void _runMainWindow() {
  ClientLogger.v(
    'run main window',
    tag: _appStartupLogTag,
    verboseLevel: VerboseLevel.level1,
  );
  runApp(
    FloatingWindowsHost(
      windowBuilder: (launch) => FloatingWindowApp(launch: launch),
      child: const OperitDesignCaptureScope(child: OperitApp()),
    ),
  );
}

/// Starts a detached chat window after runtime configuration is loaded.
void _runDetachedChatWindow(DetachedChatWindowArguments arguments) {
  ClientLogger.v(
    'run detached chat window',
    tag: _appStartupLogTag,
    verboseLevel: VerboseLevel.level1,
  );
  runApp(
    OperitDesignCaptureScope(
      name: 'Operit Detached Chat',
      child: DetachedChatWindowApp(arguments: arguments),
    ),
  );
}

/// Routes Flutter framework diagnostics through the client logger.
void _installClientLogHooks() {
  debugPrint = (String? message, {int? wrapWidth}) {
    if (message != null && message.isNotEmpty) {
      ClientLogger.v(
        message,
        verboseLevel: VerboseLevel.level6,
        tag: 'FlutterDebugPrint',
      );
    }
  };

  FlutterError.onError = (FlutterErrorDetails details) {
    ClientLogger.e(
      details.toString(),
      tag: 'FlutterFramework',
      error: details.exception,
      stackTrace: details.stack,
    );
    FlutterError.presentError(details);
  };

  PlatformDispatcher.instance.onError = (error, stackTrace) {
    ClientLogger.e(
      'Uncaught platform error',
      tag: 'PlatformDispatcher',
      error: error,
      stackTrace: stackTrace,
    );
    UnhandledErrorReporter.report(
      source: 'Platform dispatcher',
      error: error,
      stackTrace: stackTrace,
    );
    return true;
  };
}
