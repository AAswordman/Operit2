// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../data/preferences/UserPreferencesManager.dart';
import 'package:operit_keep_alive/operit_keep_alive.dart';

import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../logging/ClientLogger.dart';
import '../notifications/NotificationActivationService.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import 'OperitBuildIdentity.dart';

/// Connects process work information to native system surfaces.
class WorkActivityPresentationService with WidgetsBindingObserver {
  /// Creates the main process's work presentation coordinator.
  WorkActivityPresentationService._();

  static final WorkActivityPresentationService instance =
      WorkActivityPresentationService._();
  static const GeneratedCoreProxyClients _clients = GeneratedCoreProxyClients(
    ProxyCoreRuntimeBridge(),
  );
  static WorkPresentationLabels labels = _labelsFor(
    AppLocalizationContext.current,
  );
  String? _localeName;

  /// Resolves desktop process actions using the active application language.
  static KeepAliveMenuLabels get trayLabels {
    final text = AppLocalizationContext.current;
    return (
      openLabel: text.trayOpenApp(operitAppDisplayName),
      newWindowLabel: text.trayOpenNewWindow,
      exitKeepCoreLabel: text.trayExitKeepCore,
      exitLabel: text.trayExitApp(operitAppDisplayName),
    );
  }

  /// Builds complete display wording from the application's resolved locale.
  static WorkPresentationLabels _labelsFor(AppLocalizations text) =>
      WorkPresentationLabels(
        open: text.backgroundWorkOpen,
        review: text.backgroundWorkReview,
        stop: text.backgroundWorkStop,
        idle: text.backgroundWorkIdle,
        running: text.backgroundWorkRunningCount,
        waiting: text.backgroundWorkWaiting,
        waitingCount: text.backgroundWorkWaitingCount,
        completed: text.backgroundWorkCompleted,
        failed: text.backgroundWorkFailed,
        cancelled: text.backgroundWorkCancelled,
        phases: {
          'processing': text.backgroundWorkProcessing,
          'connecting': text.backgroundWorkConnecting,
          'receiving': text.backgroundWorkReceiving,
          'executingTool': text.backgroundWorkTool,
          'processingToolResult': text.backgroundWorkToolResult,
          'summarizing': text.backgroundWorkSummarizing,
          'executingPlan': text.backgroundWorkPlan,
        },
      );

  /// Updates system wording when Flutter reports a change in the device locales.
  @override
  void didChangeLocales(List<Locale>? locales) {
    _refreshLanguage();
  }

  /// Uses the same explicit or system language as the application root.
  void _refreshLanguage() {
    _configureLocalizations(AppLocalizationContext.current);
  }

  /// Applies the resolved locale to future and currently displayed system information.
  void _configureLocalizations(AppLocalizations text) {
    if (_localeName == text.localeName) return;
    _localeName = text.localeName;
    labels = _labelsFor(text);
    _refreshTrayLabels();
    final current = snapshot.value;
    final host = capabilities.value;
    if (current != null &&
        host != null &&
        host.updatesOwner == WorkUpdatesOwner.client &&
        host.surface != WorkSystemSurface.none) {
      unawaited(
        OperitKeepAlive.instance.publishWork(current, labels).catchError((
          Object cause,
          StackTrace stackTrace,
        ) {
          _reportError(cause, stackTrace);
        }),
      );
    }
  }

  /// Refreshes the host menu even when there are no work items to publish.
  void _refreshTrayLabels() {
    if (capabilities.value?.surface != WorkSystemSurface.tray) return;
    unawaited(
      OperitKeepAlive.instance
          .updateMenuLabels(trayLabels)
          .catchError(_reportError),
    );
  }

  final ValueNotifier<WorkActivitySnapshot?> snapshot = ValueNotifier(null);
  final ValueNotifier<String?> error = ValueNotifier(null);
  final ValueNotifier<WorkPresentationCapabilities?> capabilities =
      ValueNotifier(null);
  final _screen = WorkScreenAwake(OperitKeepAlive.instance.setKeepScreenOn);
  StreamSubscription<bool>? _screenPreferences;
  Future<void>? _initialization;
  StreamSubscription<void>? _updates;
  StreamSubscription<void>? _actions;
  StreamSubscription<String>? _presentationErrors;

  /// Installs one process subscription and acknowledges native action readiness once.
  Future<void> initialize({bool ownsRuntime = true}) =>
      _initialization ??= _initialize(ownsRuntime);

  /// Connects common Core state to the presentation owner declared by the host.
  Future<void> _initialize(bool ownsRuntime) async {
    if (ownsRuntime) {
      WidgetsBinding.instance.addObserver(this);
      UserPreferencesManager.appLanguage.addListener(_refreshLanguage);
      _refreshLanguage();
      capabilities.value = await OperitKeepAlive.instance
          .workPresentationCapabilities();
      _refreshTrayLabels();
      _presentationErrors = OperitKeepAlive.instance.workErrors.listen((
        message,
      ) {
        _reportError(StateError(message), StackTrace.current);
      });
      _actions = OperitKeepAlive.instance.workActions
          .asyncMap(_handleAction)
          .listen((_) {}, onError: _reportError);
    }
    _screenPreferences = const UserPreferencesManager()
        .keepScreenOnDuringWorkFlow()
        .listen((enabled) {
          UserPreferencesManager.keepScreenOnDuringWork.value = enabled;
          unawaited(_screen.configure(enabled).catchError(_reportError));
        }, onError: _reportError);
    _updates = _clients.servicesWorkActivityService
        .workUpdatesFlow()
        .map(WorkActivitySnapshot.fromJson)
        .handleError((Object error, StackTrace stack) {
          _clearScreen();
          _reportError(error, stack);
        })
        .asyncMap(_receive)
        .listen((_) {}, onError: _reportError, onDone: _clearScreen);
    if (ownsRuntime) await OperitKeepAlive.instance.enableWorkActions();
  }

  /// Applies complete revisions in order and lets the declared owner render system information.
  Future<void> _receive(WorkActivitySnapshot next) async {
    final previous = snapshot.value;
    if (previous != null && next.revision <= previous.revision) return;
    snapshot.value = next;
    unawaited(_screen.update(next).catchError(_reportError));
    final host = capabilities.value;
    if (host == null) return;
    if (host.updatesOwner == WorkUpdatesOwner.client &&
        host.surface != WorkSystemSurface.none) {
      await OperitKeepAlive.instance.publishWork(next, labels);
      error.value = null;
    }
  }

  /// Routes native actions using exact work identity and an explicit conversation destination.
  Future<void> _handleAction(WorkAction action) async {
    switch (action.action) {
      case 'open':
        await NotificationActivationService.instance.receive(action.activation);
      case 'stop':
        await stop(action.workId);
      default:
        throw StateError('Unsupported work action: ${action.action}');
    }
  }

  /// Stops a selected execution through the Core controller that originally started it.
  Future<void> stop(String workId) =>
      _clients.servicesWorkActivityService.stopWork(workId: workId);

  /// Refreshes notification authorization after an actual application foreground transition.
  Future<void> refreshCapabilities() async {
    if (_initialization == null) return;
    await _initialization;
    capabilities.value = await OperitKeepAlive.instance
        .workPresentationCapabilities();
    final current = snapshot.value;
    final host = capabilities.value!;
    if (current != null &&
        host.updatesOwner == WorkUpdatesOwner.client &&
        host.surface != WorkSystemSurface.none) {
      await OperitKeepAlive.instance.publishWork(current, labels);
    }
  }

  /// Records transport, schema, presentation, and system-action errors.
  void _reportError(Object cause, StackTrace stackTrace) {
    error.value = cause.toString();
    ClientLogger.e(
      'Work presentation failed',
      tag: 'WorkActivity',
      error: cause,
      stackTrace: stackTrace,
    );
  }

  /// Ends protection when the work stream no longer reports live state.
  void _clearScreen() {
    snapshot.value = null;
    unawaited(_screen.update(null).catchError(_reportError));
  }

  /// Releases main-engine subscriptions when the process coordinator is explicitly disposed.
  Future<void> dispose() async {
    WidgetsBinding.instance.removeObserver(this);
    UserPreferencesManager.appLanguage.removeListener(_refreshLanguage);
    await _updates?.cancel();
    await _screenPreferences?.cancel();
    _screenPreferences = null;
    await _screen.reset().catchError(_reportError);
    await _actions?.cancel();
    await _presentationErrors?.cancel();
    _updates = null;
    _actions = null;
    _presentationErrors = null;
  }

  /// Resubscribes identity-scoped work updates after an identity switch.
  Future<void> rebindIdentity({required bool ownsRuntime}) async {
    await dispose();
    snapshot.value = null;
    error.value = null;
    _initialization = null;
    await initialize(ownsRuntime: ownsRuntime);
  }
}

/// Serializes screen changes independently of notification publishing.
class WorkScreenAwake {
  /// Uses the process host to apply each change in order.
  WorkScreenAwake(this._apply);

  final Future<void> Function(bool) _apply;
  bool _enabled = false;
  bool _running = false;
  bool _requested = false;
  Future<void> _pending = Future.value();

  /// Applies the committed setting even during an existing execution.
  Future<void> configure(bool enabled) {
    _enabled = enabled;
    return _sync();
  }

  /// Waiting for human input and retained results do not require a lit display.
  Future<void> update(WorkActivitySnapshot? snapshot) {
    _running =
        snapshot != null &&
        snapshot.works.any((work) => work.status == WorkStatus.running);
    return _sync();
  }

  /// Releases protection before switching identities.
  Future<void> reset() {
    _enabled = false;
    return update(null);
  }

  /// Coalesces identical revisions and preserves ordering across asynchronous hosts.
  Future<void> _sync() {
    final next = _enabled && _running;
    if (next == _requested) return _pending;
    _requested = next;
    final change = _pending.then((_) => _apply(next));
    _pending = change.catchError((Object _) {});
    return change;
  }
}
