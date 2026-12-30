// ignore_for_file: file_names

import 'dart:async';
import 'PluginHotReload.dart';
import 'WorkActivityPresentationService.dart';
import 'AppVisibilityService.dart';

import 'package:flutter/foundation.dart';
import 'package:operit_keep_alive/operit_keep_alive.dart';
import 'package:flutter/widgets.dart';

import '../backup/ChatBackupService.dart';
import '../bridge/PlatformCoreProxy.dart';
import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../host/RuntimeHostInteractionSubscriber.dart';
import '../logging/ClientLogger.dart';
import '../notifications/AppNotificationService.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../proxy/generated/CoreProxyModels.g.dart';
import '../runtime/RuntimeBootstrapManager.dart';
import '../runtime/RuntimeDeviceInfoProvider.dart';

class CoreApplicationService with WidgetsBindingObserver {
  CoreApplicationService._();

  static final CoreApplicationService instance = CoreApplicationService._();
  static const String _logTag = 'CoreApplication';
  static const GeneratedCoreProxyClients _coreClients =
      GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final RuntimeBootstrapManager _runtimeManager =
      RuntimeBootstrapManager.instance;
  final StreamController<Object> _startupErrors =
      StreamController<Object>.broadcast();

  bool _initialized = false;
  bool _ownsRuntime = true;
  AppLifecycleState? _lastEmittedLifecycleState;
  AppVisibility? _lastEmittedVisibility;
  Future<void> _visibilityDelivery = Future.value();
  KeepAliveLease? _coreResidency;
  bool _restoringResidency = false;
  bool _stoppingCore = false;
  StreamSubscription<KeepAliveExitRequest>? _exitActions;
  Future<void>? _runtimeServicesStart;
  Object? _pendingStartupError;
  String? _activeIdentityId;

  Stream<Object> get startupErrors => _startupErrors.stream;

  /// Returns and clears the latest unpresented Core startup error.
  Object? consumeStartupError() {
    final error = _pendingStartupError;
    _pendingStartupError = null;
    return error;
  }

  /// Installs process-level Core lifecycle listeners.
  void initialize({bool ownsRuntime = true}) {
    if (_initialized) {
      ClientLogger.v(
        'initialize skipped alreadyInitialized=true',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      return;
    }
    final stopwatch = Stopwatch()..start();
    ClientLogger.v(
      'initialize start',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
    _initialized = true;
    _ownsRuntime = ownsRuntime;
    if (_ownsRuntime) {
      OperitKeepAlive.instance.report.addListener(_handleResidencyChanged);
      _exitActions ??= OperitKeepAlive.instance.exitActions.listen(
        (action) { unawaited(_handleTrayExitAction(action)); },
        onError: (Object error) {
          ClientLogger.e(
            'invalid tray exit request',
            tag: _logTag,
            error: error,
          );
        },
      );
    }
    PluginHotReload.register(_coreClients);
    WidgetsBinding.instance.addObserver(this);
    AppVisibilityService.instance.addListener(_handleVisibilityChanged);
    unawaited(AppVisibilityService.instance.initialize());
    _runtimeManager.addListener(_handleRuntimeBootstrapChanged);
    _activeIdentityId = _runtimeManager.activeIdentity.id;
    _runtimeManager.prepareIdentitySwitch = _prepareIdentitySwitch;
    _runtimeManager.finishIdentitySwitch = _finishIdentitySwitch;
    unawaited(_syncHostSubscriber());
    unawaited(_startRuntimeServices());
    ClientLogger.v(
      'initialize done elapsedMs=${stopwatch.elapsedMilliseconds}',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
  }

  /// Delivers product visibility in order; raw Flutter events remain independent diagnostics.
  void _handleVisibilityChanged() {
    unawaited(_emitVisibility(AppVisibilityService.instance.value));
  }

  Future<void> _emitVisibility(AppVisibility visibility) {
    if (!_runtimeManager.runtimeConfigured ||
        visibility == AppVisibility.unknown) {
      return Future.value();
    }
    final occurredAt = DateTime.now().millisecondsSinceEpoch;
    final work = _visibilityDelivery.then((_) async {
      if (_lastEmittedVisibility == visibility) return;
      await _coreClients.application.ingestRuntimeEvent(
        event: RuntimeEvent(
          domain: RuntimeEventDomain.host,
          source: RuntimeEventSource.flutterLifecycle,
          topic: RuntimeEventTopic.appVisibilityChanged,
          platform: _runtimeEventPlatform,
          payload: {'visibility': visibility.name},
          occurredAtMillis: occurredAt,
        ),
      );
      _lastEmittedVisibility = visibility;
    });
    _visibilityDelivery = work.catchError((Object error, StackTrace stack) {
      ClientLogger.e(
        'product visibility delivery failed',
        tag: _logTag,
        error: error,
        stackTrace: stack,
      );
    });
    return _visibilityDelivery;
  }

  /// Forwards Flutter lifecycle changes through the normalized runtime event ingress.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    ClientLogger.i(
      'lifecycle received platform=${_runtimeEventPlatform.name} '
      'previous=${_lastEmittedLifecycleState?.name} state=${state.name} '
      'configured=${_runtimeManager.runtimeConfigured} ownsRuntime=$_ownsRuntime',
      tag: _logTag,
    );
    if (!_runtimeManager.runtimeConfigured) return;
    if (state == AppLifecycleState.inactive || state == AppLifecycleState.resumed) {
      _restoreLostProtection();
    }
    if (state == AppLifecycleState.resumed) {
      unawaited(_syncHostSubscriber());
      if (_ownsRuntime) {
        unawaited(
          WorkActivityPresentationService.instance.refreshCapabilities(),
        );
      }
    }
    unawaited(_emitLifecycleEvent(state));
  }

  /// Emits one lifecycle event after the selected runtime becomes callable.
  Future<void> _emitLifecycleEvent(AppLifecycleState state) async {
    if (!_runtimeManager.runtimeConfigured ||
        _lastEmittedLifecycleState == state) {
      return;
    }
    _lastEmittedLifecycleState = state;
    final stopwatch = Stopwatch()..start();
    final timestamp = DateTime.now().millisecondsSinceEpoch;
    final topic = switch (state) {
      AppLifecycleState.resumed => RuntimeEventTopic.appLifecycleResumed,
      AppLifecycleState.inactive => RuntimeEventTopic.appLifecycleInactive,
      AppLifecycleState.paused => RuntimeEventTopic.appLifecyclePaused,
      AppLifecycleState.detached => RuntimeEventTopic.appLifecycleDetached,
      AppLifecycleState.hidden => RuntimeEventTopic.appLifecycleHidden,
    };
    try {
      await _coreClients.application.ingestRuntimeEvent(
        event: RuntimeEvent(
          domain: RuntimeEventDomain.host,
          source: RuntimeEventSource.flutterLifecycle,
          topic: topic,
          platform: _runtimeEventPlatform,
          payload: <String, Object?>{'state': state.name},
          occurredAtMillis: timestamp,
        ),
      );
      ClientLogger.i(
        'lifecycle delivered platform=${_runtimeEventPlatform.name} '
        'state=${state.name} occurredAtMillis=$timestamp '
        'elapsedMs=${stopwatch.elapsedMilliseconds}',
        tag: _logTag,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'lifecycle event delivery failed state=${state.name}',
        tag: _logTag,
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  /// Returns the stable runtime platform identifier for this Flutter process.
  RuntimeEventPlatform get _runtimeEventPlatform {
    if (kIsWeb) {
      return RuntimeEventPlatform.web;
    }
    final platform = defaultTargetPlatform;
    if (platform.name == 'ohos') {
      return RuntimeEventPlatform.ohos;
    }
    if (platform == TargetPlatform.android) {
      return RuntimeEventPlatform.android;
    }
    if (platform == TargetPlatform.iOS) {
      return RuntimeEventPlatform.ios;
    }
    if (platform == TargetPlatform.linux) {
      return RuntimeEventPlatform.linux;
    }
    if (platform == TargetPlatform.macOS) {
      return RuntimeEventPlatform.macos;
    }
    if (platform == TargetPlatform.windows) {
      return RuntimeEventPlatform.windows;
    }
    throw UnsupportedError(
      'Runtime events are not supported on ${platform.name}',
    );
  }

  /// Starts Core services when runtime configuration becomes usable.
  void _handleRuntimeBootstrapChanged() {
    ClientLogger.i(
      'runtime bootstrap changed configured=${_runtimeManager.runtimeConfigured}',
      tag: _logTag,
    );
    _rebindIdentityScopedServices();
    unawaited(_startRuntimeServices());
  }

  /// Resubscribes the memoized identity-scoped services after an in-process
  /// identity switch re-points the gateway client. The first notification only
  /// records the baseline; subsequent ones rebind on an actual identity change.
  void _rebindIdentityScopedServices() {
    final activeIdentityId = _runtimeManager.activeIdentity.id;
    if (_activeIdentityId == null) {
      _activeIdentityId = activeIdentityId;
      return;
    }
    if (activeIdentityId == _activeIdentityId) {
      return;
    }
    _activeIdentityId = activeIdentityId;
    ClientLogger.i(
      'identity switched in process targetIdentityId=$activeIdentityId; rebinding identity-scoped services',
      tag: _logTag,
    );
    _lastEmittedLifecycleState = null;
    _lastEmittedVisibility = null;
  }

  /// Retires old owner deliveries before the shared dispatch client changes identities.
  Future<void> _prepareIdentitySwitch() async {
    await ChatBackupService.instance.prepareIdentitySwitch();
    await _runtimeServicesStart;
    await RuntimeHostInteractionSubscriber.retireIdentity();
    await AppNotificationService.instance.dispose();
    await WorkActivityPresentationService.instance.dispose();
  }

  /// Restores subscriptions against whichever identity owns dispatch after the transaction.
  Future<void> _finishIdentitySwitch() async {
    ChatBackupService.instance.finishIdentitySwitch();
    if (!_runtimeManager.runtimeConfigured) return;
    RuntimeHostInteractionSubscriber.install();
    AppNotificationService.instance.initialize();
    await WorkActivityPresentationService.instance.rebindIdentity(
      ownsRuntime: _ownsRuntime,
    );
  }

  /// Serializes process-level Core service startup.
  Future<void> _startRuntimeServices() {
    final activeStart = _runtimeServicesStart;
    if (activeStart != null) {
      ClientLogger.v(
        'runtime services start already active',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      return activeStart;
    }
    ClientLogger.v(
      'runtime services start scheduled',
      tag: _logTag,
      verboseLevel: VerboseLevel.level1,
    );
    final start = _startRuntimeServicesOnce();
    _runtimeServicesStart = start;
    return start.whenComplete(() {
      if (identical(_runtimeServicesStart, start)) {
        _runtimeServicesStart = null;
      }
    });
  }

  /// Starts host subscriptions and configured node listeners outside the widget lifecycle.
  Future<void> _startRuntimeServicesOnce() async {
    final stopwatch = Stopwatch()..start();
    try {
      if (!_runtimeManager.runtimeConfigured) return;
      ClientLogger.attachPersistentStorage();
      await _syncHostSubscriber();
      final lifecycle = WidgetsBinding.instance.lifecycleState;
      if (lifecycle != null) await _emitLifecycleEvent(lifecycle);
      await _emitVisibility(AppVisibilityService.instance.value);
      if (!_ownsRuntime) {
        AppNotificationService.instance.initialize();
        await WorkActivityPresentationService.instance.initialize(
          ownsRuntime: false,
        );
        return;
      }
      ClientLogger.v(
        'runtime services start localConfirmed=${_runtimeManager.config.confirmed}',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      await _retainCoreRuntime();
      AppNotificationService.instance.initialize();
      await WorkActivityPresentationService.instance.initialize();
      final deviceInfo = await RuntimeDeviceInfoProvider.current();
      Future<void> spaceStep(
        String operation,
        Future<void> Function() run,
      ) async {
        try {
          await run();
        } catch (error, stackTrace) {
          ClientLogger.e(
            operation,
            tag: _logTag,
            error: error,
            stackTrace: stackTrace,
          );
        }
      }

      await spaceStep('Initialize Space device presentation', () async {
        await _coreClients.server.runtimeRemoteLinkService.initializeDeviceInfo(
          supplied: deviceInfo,
        );
      });
      await spaceStep('Update Space device user name', () async {
        await _coreClients.server.runtimeRemoteLinkService
            .updateCurrentDeviceUserName(
              userName: _runtimeManager.activeIdentity.name,
            );
      });
      // 配置和监听生命周期归 runtime；Dart 只调用生成的类型化 Proxy。
      final peerService = _coreClients.server.runtimeRemoteLinkService;
      final config = await peerService.localHostConfig();
      if (config == null) {
        throw StateError('Runtime listener preferences were not initialized');
      }
      // Activate only configured transports whose inbound Host operation exists.
      final capabilities = await peerService.listenerCapabilities();
      final transports = config.transports
          .where(capabilities.transports.contains)
          .toList();
      final relayServer = await peerService.relayServer();
      if (transports.isNotEmpty ||
          config.discovery != null ||
          relayServer.isNotEmpty) {
        await peerService.startListening(transports: transports);
      }
      await spaceStep('Start Space synchronization', () async {
        await _coreClients.server.runtimeRemoteLinkService.startSpaceSync();
      });
      ClientLogger.i(
        'runtime services start done elapsedMs=${stopwatch.elapsedMilliseconds}',
        tag: _logTag,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Core application service failed during startup',
        tag: _logTag,
        error: error,
        stackTrace: stackTrace,
      );
      if (_startupErrors.hasListener) {
        _startupErrors.add(error);
      } else {
        _pendingStartupError = error;
      }
    }
  }

  /// Retains the process-owned Core independently of pages and window visibility.
  Future<void> _retainCoreRuntime() async {
    if (_coreResidency != null) return;
    final lease = await OperitKeepAlive.instance.acquire(
      reason: 'Core runtime',
    );
    _coreResidency = lease;
    ClientLogger.i(
      'Core residency protection=${lease.report.protection.name} '
      'closeToTray=${lease.report.closeToTray} detail=${lease.report.detail}',
      tag: _logTag,
    );
  }

  /// Records actual host protection changes, including expiration and native resource loss.
  void _handleResidencyChanged() {
    final report = OperitKeepAlive.instance.report.value;
    if (report == null) return;
    _restoreLostProtection();
    ClientLogger.i(
      'Core residency changed protection=${report.protection.name} '
      'leases=${report.activeLeases} detail=${report.detail}',
      tag: _logTag,
    );
  }

  // Android can detach the foreground service while Flutter still owns its
  // lease. A stale lease does not protect the next background tool round.
  void _restoreLostProtection() {
    if (kIsWeb || defaultTargetPlatform != TargetPlatform.android ||
        !_ownsRuntime || _stoppingCore || _restoringResidency ||
        !_runtimeManager.runtimeConfigured || _coreResidency == null ||
        OperitKeepAlive.instance.report.value?.protection != KeepAliveProtection.unavailable) {
      return;
    }
    _restoringResidency = true;
    unawaited(_replaceResidency(_coreResidency!));
  }

  Future<void> _replaceResidency(KeepAliveLease old) async {
    try {
      final lease = await OperitKeepAlive.instance.acquire(reason: 'Core runtime');
      if (_stoppingCore || lease.report.protection == KeepAliveProtection.unavailable) {
        await lease.release();
        return;
      }
      _coreResidency = lease;
      await old.release();
    } catch (error, stack) {
      ClientLogger.e('Android Core protection recovery failed', tag: _logTag,
          error: error, stackTrace: stack);
    } finally {
      _restoringResidency = false;
    }
  }

  /// Handles the tray's explicit stop-core exit: shuts the gateway down (best
  /// effort — a gateway that is already gone must not block quitting) and
  /// then quits through the native residency owner. Plain frontend exits
  /// never touch the gateway; it keeps serving whatever attaches next.
  Future<void> _handleTrayExitAction(KeepAliveExitRequest action) async {
    switch (action.mode) {
      case KeepAliveExitMode.stopCore:
        _stoppingCore = true;
        ClientLogger.i('tray exit requested mode=stopCore', tag: _logTag);
        await _runtimeManager.leaveDesktopWindow();
        try {
          await platformCoreProxy.stopGateway();
        } catch (error) {
          ClientLogger.e(
            'gateway stop during tray exit failed',
            tag: _logTag,
            error: error,
          );
        }
        await OperitKeepAlive.instance.quit();
    }
  }


  /// Synchronizes owner-host event handling with the selected runtime role.
  Future<void> _syncHostSubscriber() async {
    final shouldInstall = _runtimeManager.runtimeConfigured;
    final installed = RuntimeHostInteractionSubscriber.isInstalled;
    if (shouldInstall && !installed) {
      final subscriberStopwatch = Stopwatch()..start();
      ClientLogger.v(
        'host subscriber install start',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      RuntimeHostInteractionSubscriber.install();
      ClientLogger.v(
        'host subscriber install done elapsedMs=${subscriberStopwatch.elapsedMilliseconds}',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      return;
    }
    if (!shouldInstall && installed) {
      final subscriberStopwatch = Stopwatch()..start();
      ClientLogger.v(
        'host subscriber uninstall start',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
      await RuntimeHostInteractionSubscriber.uninstall();
      ClientLogger.v(
        'host subscriber uninstall done elapsedMs=${subscriberStopwatch.elapsedMilliseconds}',
        tag: _logTag,
        verboseLevel: VerboseLevel.level1,
      );
    }
  }
}
