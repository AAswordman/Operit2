// ignore_for_file: file_names
import 'dart:async';
import 'dart:convert';
import 'package:floating_windows/floating_windows.dart';
import 'package:flutter/foundation.dart';
import '../../data/preferences/UserPreferencesManager.dart';
import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../../ui/main/navigation/ToolPkgCatalogChangeBus.dart';
import 'RuntimeWindowRecording.dart';
import 'RuntimeWindowCamera.dart';
import 'RuntimeWindowCameraFrameStore.dart';

const _windowRequestTimeout = Duration(seconds: 5);

class _OwnedFloatingWindow {
  _OwnedFloatingWindow(
    this.window,
    this.route,
    this.fill,
    this.applicationOnly,
    this.options,
    this.state,
  );
  final FloatingWindow window;
  final String route;
  final bool fill;
  final bool applicationOnly;
  FloatingWindowOptions options;
  Map<String, Object?> state;
  bool visible = true;
  RuntimeWindowRecording? recording;

  /// Reports measured geometry separately from the validated configuration.
  Future<Map<String, Object?>> info(String id) async {
    final bounds = await window.getBounds().timeout(_windowRequestTimeout);
    return {
      'id': id,
      'route': route,
      'visible': visible,
      'options': {
        ...options.toMap(),
        'x': bounds.x,
        'y': bounds.y,
        'width': bounds.width,
        'height': bounds.height,
      },
    };
  }
}

/// The owner engine serializes lifecycle changes and indexes plugin-local IDs.
class RuntimeFloatingWindowController {
  static const _clients = GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());
  static final _windows = <String, _OwnedFloatingWindow>{};
  static final _owners = <String, String>{};
  static final _ids = <String, String>{};
  static final _tails = <String, Future<void>>{};
  static Timer? _audit;
  static StreamSubscription<void>? _catalog;
  static RuntimeWindowRecording? _activeRecording;
  static int _serial = 0;

  /// Records lifecycle boundaries at info level and routine updates at debug level.
  static void _log(String message, {bool routine = false}) {
    if (!ClientLogger.isInitialized) return;
    if (routine) {
      ClientLogger.d(message, tag: 'RuntimeFloatingWindow');
    } else {
      ClientLogger.i(message, tag: 'RuntimeFloatingWindow');
    }
  }

  /// Preserve mutation order within an owner without blocking other plugins.
  static Future<T> _serialize<T>(String owner, Future<T> Function() action) {
    final previous = _tails[owner] ?? Future<void>.value();
    final work = previous.then((_) => action());
    final tail = work.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    _tails[owner] = tail;
    unawaited(
      tail.then((_) {
        if (identical(_tails[owner], tail)) _tails.remove(owner);
      }),
    );
    return work;
  }

  /// Keep permission dialogs, read-only probes and media waits out of mutation queues.
  static Future<Object?> command(Map<String, Object?> request) {
    final owner = request['packageName'];
    if (owner is! String || owner.isEmpty) {
      return Future.error(ArgumentError('Missing authenticated window owner'));
    }
    final serial = ++_serial;
    final waiting = Stopwatch()..start();
    final identity =
        'command=$serial owner=${request['packageName']} '
        'operation=${request['operation']} id=${request['id']}';
    _log('$identity queued', routine: true);

    /// Log actual dispatch separately from time spent awaiting earlier mutations.
    Future<Object?> dispatch() async {
      final elapsed = Stopwatch()..start();
      _log(
        '$identity begin queueWaitMs=${waiting.elapsedMilliseconds}',
        routine: waiting.elapsedMilliseconds < 250,
      );
      try {
        final result = await _command(owner, request);
        _log(
          '$identity done elapsedMs=${elapsed.elapsedMilliseconds} '
          'totalMs=${waiting.elapsedMilliseconds}',
          routine: elapsed.elapsedMilliseconds < 250,
        );
        return result;
      } catch (error, stack) {
        if (ClientLogger.isInitialized) {
          ClientLogger.e(
            '$identity failed elapsedMs=${elapsed.elapsedMilliseconds} '
            'totalMs=${waiting.elapsedMilliseconds}',
            tag: 'RuntimeFloatingWindow',
            error: error,
            stackTrace: stack,
          );
        }
        rethrow;
      }
    }

    final work = switch (request['operation']) {
      'capabilities' || 'requestPermission' => dispatch(),
      'list' => (_tails[owner] ?? Future<void>.value()).then((_) => dispatch()),
      _ => _serialize(owner, dispatch),
    };
    return work.then((value) async {
      if (value case (
        final _OwnedFloatingWindow window,
        final _CameraCaptureRequest _,
      )) {
        return _captureCameraFrame(window);
      }
      if (value is! (_OwnedFloatingWindow, RuntimeWindowRecording)) {
        return value;
      }
      final (window, capture) = value;
      try {
        final audio = await capture.result;
        if (audio == null) return null;
        return {
          'audio': audio.bytes,
          'fileName': audio.fileName,
          'contentType': audio.contentType,
        };
      } finally {
        if (identical(_activeRecording, capture)) _activeRecording = null;
        if (identical(window.recording, capture)) window.recording = null;
      }
    });
  }

  /// Confirms a cross-application presentation before releasing an assistant launch.
  static bool hasVisibleSystemWindow(String owner) => _owned(owner).values.any(
    (owned) => owned.visible && !owned.window.isApplicationWindow,
  );

  /// Discards any microphone capture when the owner connection is uninstalled.
  static void cancelRecording() {
    final capture = _activeRecording;
    if (capture != null) unawaited(capture.finish(discard: true));
  }

  static bool _applicationOnly(Map<String, Object?> request) {
    final value = request['applicationOnly'];
    if (value != null && value is! bool) {
      throw ArgumentError('applicationOnly must be a boolean');
    }
    return value == true;
  }

  static Future<Map<String, Object?>> _capabilities({
    required bool applicationOnly,
  }) async {
    final support = await FloatingWindows.capabilities(
      applicationOnly: applicationOnly,
    ).timeout(_windowRequestTimeout);
    final native = applicationOnly
        ? await FloatingWindows.capabilities().timeout(_windowRequestTimeout)
        : support;
    return {
      ...support,
      'recordingEchoCancellation': native['recordingEchoCancellation'],
      'systemOverlay': native['systemOverlay'],
      'cameraSupported': windowCameraSupported,
      'cameraRequiresApplicationWindow': windowCameraNeedsActivity,
    };
  }

  /// Applies an authenticated request within its plugin's namespace.
  static Future<Object?> _command(
    String owner,
    Map<String, Object?> request,
  ) async {
    final operation = request['operation'];
    if (operation == 'capabilities') {
      return _capabilities(applicationOnly: _applicationOnly(request));
    }
    if (operation == 'requestPermission') {
      return FloatingWindows.requestPermission();
    }
    if (operation == 'list') {
      final snapshot = _owned(owner);
      if (snapshot.isEmpty) return [];
      final live = await FloatingWindows.liveIds().timeout(
        _windowRequestTimeout,
      );
      return Future.wait([
        for (final entry in snapshot.entries)
          if (identical(_windows[entry.key], entry.value) &&
              live.contains(entry.value.window.id))
            entry.value.info(_ids[entry.key]!),
      ]);
    }
    if (operation == 'open' ||
        (operation == 'set' && request['visible'] == true)) {
      await _prune(owner);
    }
    final id = request['id'];
    if (id is! String || id.isEmpty || id.trim() != id || id.length > 128) {
      throw ArgumentError(
        'Window id must be a trimmed string of 1–128 characters',
      );
    }
    final key = jsonEncode([owner, id]);
    if (operation == 'set') return _set(owner, id, key, request);
    if (operation == 'open') {
      if (_windows.containsKey(key)) {
        throw StateError('Window already exists: $id');
      }
      return (await _open(owner, id, key, request)).info(id);
    }
    final owned = _windows[key];
    if (owned == null) {
      throw StateError('Unknown window owned by this plugin: $id');
    }
    switch (operation) {
      case 'update':
        await _update(owned, request);
      case 'show':
        await owned.window.show().timeout(_windowRequestTimeout);
        owned.visible = true;
      case 'hide':
        owned.visible = false;
        await owned.window
            .contentCommand(windowCameraStopCommand)
            .timeout(_windowRequestTimeout);
        await owned.window.hide().timeout(_windowRequestTimeout);
        _discardRecording(owned);
      case 'close':
        await _close(key, owned);
        return null;
      case 'setBottomHalf':
      case 'setBubble':
        if (!owned.fill || owned.window.isApplicationWindow) {
          throw StateError('Docking requires a full-display system window');
        }
        await owned.window
            .contentCommand(
              operation == 'setBubble' ? 'window.bubble' : 'window.bottomHalf',
            )
            .timeout(_windowRequestTimeout);
        return null;
      case 'setFullscreen':
        final fullscreen = request['fullscreen'];
        if (fullscreen is! bool) {
          throw ArgumentError('fullscreen must be a boolean');
        }
        await owned.window
            .contentCommand(
              fullscreen ? 'window.fullscreen.enter' : 'window.fullscreen.exit',
            )
            .timeout(_windowRequestTimeout);
        return null;
      case 'captureCameraFrame':
        if (!owned.visible || !windowCameraSupported) return null;
        return (owned, const _CameraCaptureRequest());
      case 'record':
        if (!owned.visible) throw StateError('The recording window is hidden');
        final maxDuration =
            _duration(request, 'maxDurationMs', 1000, 20000) ?? 15000;
        final silence = _duration(request, 'silenceMs', 300, 3000);
        final echoCancellation = request['echoCancellation'] == true;
        final capabilities = await FloatingWindows.capabilities().timeout(
          _windowRequestTimeout,
        );
        if (echoCancellation && capabilities['recordingEchoCancellation'] != true) {
          throw UnsupportedError('Recording echo cancellation is unavailable');
        }
        if (_activeRecording != null) {
          throw StateError('A floating window is already recording');
        }
        final capture = RuntimeWindowRecording(
          maxDuration,
          silence,
          echoCancellation: echoCancellation,
          foregroundMicrophone: !owned.window.isApplicationWindow &&
              capabilities['recordingRequiresForegroundService'] == true,
        );
        _activeRecording = capture;
        owned.recording = capture;
        return (owned, capture);
      case 'recordingLevel':
        return owned.recording?.level ?? 0.0;
      case 'recordingHasSpeech':
        return owned.recording?.hasSpeech ?? false;
      case 'finishRecording':
      case 'cancelRecording':
        final capture = owned.recording;
        if (capture != null && identical(_activeRecording, capture)) {
          unawaited(capture.finish(discard: operation == 'cancelRecording'));
        }
        return null;
      default:
        throw ArgumentError('Unknown floating window operation: $operation');
    }
    return owned.info(id);
  }

  /// Captures generic media without selecting a chat or sending a message.
  static Future<Map<String, Object?>?> _captureCameraFrame(
    _OwnedFloatingWindow owned,
  ) async {
    final bytes = await owned.window
        .contentCommand(windowCameraCaptureCommand)
        .timeout(const Duration(seconds: 5));
    if (bytes == null) return null;
    if (bytes is! Uint8List) throw StateError('Invalid camera frame');
    return const RuntimeWindowCameraFrameStore().save(
      bytes,
      isVisible: () => owned.visible && _windows.containsValue(owned),
    );
  }

  /// Reconciles desired content without exposing handle or permission bookkeeping to creators.
  static Future<String> _set(
    String owner,
    String id,
    String key,
    Map<String, Object?> request,
  ) async {
    final visible = request['visible'];
    if (visible is! bool) {
      throw ArgumentError('Window visibility must be a boolean');
    }
    final owned = _windows[key];
    if (!visible) {
      if (owned != null) await _close(key, owned);
      return 'closed';
    }
    final route = request['route'];
    if (route is! String || route.isEmpty) {
      throw ArgumentError('Window route is required');
    }
    if (owned != null &&
        (owned.route != route ||
            (request.containsKey('applicationOnly') &&
                owned.applicationOnly != _applicationOnly(request)) ||
            (request['fill'] != null && owned.fill != request['fill']))) {
      throw StateError(
        'Close the window before changing its route or fill mode',
      );
    }
    final support = await _capabilities(
      applicationOnly: owned?.applicationOnly ?? _applicationOnly(request),
    );
    final String? unavailable = support['supported'] != true
        ? 'unsupported'
        : support['permissionGranted'] != true
        ? 'permission_required'
        : null;
    if (unavailable != null) {
      _log('set unavailable owner=$owner id=$id reason=$unavailable');
      if (owned != null) await _close(key, owned);
      return unavailable;
    }
    if (owned == null) {
      await _open(owner, id, key, request);
    } else {
      await _update(owned, request);
      if (!owned.visible) {
        await owned.window.show().timeout(_windowRequestTimeout);
        owned.visible = true;
      }
    }
    return 'shown';
  }

  /// Creates one live route session after ownership and duplicate checks.
  static Future<_OwnedFloatingWindow> _open(
    String owner,
    String id,
    String key,
    Map<String, Object?> request,
  ) async {
    final stopwatch = Stopwatch()..start();
    _log('open.begin owner=$owner id=$id route=${request['route']}');
    if (_owners.values.where((value) => value == owner).length >= 16) {
      throw StateError('A plugin may own at most 16 floating windows');
    }
    final options = FloatingWindowOptions.fromMap(
      ((request['options'] as Map?) ?? {}).cast<String, Object?>(),
    );
    final fill = (request['fill'] as bool?) ?? false;
    final route = request['route'] as String;
    final applicationOnly = _applicationOnly(request);
    final support = await _capabilities(applicationOnly: applicationOnly);
    if ((options.x != null ||
            options.y != null ||
            options.screenBounds != null) &&
        support['positioning'] != true) {
      throw UnsupportedError(
        'This host does not support absolute window positioning',
      );
    }
    if (request['state'] != null && request['state'] is! Map) {
      throw ArgumentError('Window state must be an object');
    }
    final opening = FloatingWindows.open(
      applicationOnly: applicationOnly,
      backgroundBlur: request['backgroundBlur'] == true,
      payload: {
        'plugin': request['plugin'],
        'route': route,
        'state': request['state'] ?? {},
        'windowId': id,
        'locale': UserPreferencesManager.resolvedAppLocale.languageCode,
      },
      options: options,
      fill: fill,
    );
    // A native create can outlive the caller. Never publish a late handle.
    final window = await opening.timeout(
      const Duration(seconds: 40),
      onTimeout: () {
        unawaited(
          opening.then<void>(
            (lateWindow) => lateWindow.close(),
            onError: (Object _, StackTrace _) {},
          ),
        );
        throw TimeoutException('Floating window creation timed out: $id');
      },
    );
    final owned = _OwnedFloatingWindow(
      window,
      route,
      fill,
      applicationOnly,
      FloatingWindowOptions.defaults.merge(options),
      Map<String, Object?>.from((request['state'] as Map?) ?? {}),
    );
    _windows[key] = owned;
    _owners[key] = owner;
    _ids[key] = id;
    _startAudit();
    _log(
      'open.done owner=$owner id=$id nativeId=${window.id} '
      'elapsedMs=${stopwatch.elapsedMilliseconds}',
    );
    return owned;
  }

  /// Updates only supplied options and state without resetting the live session.
  static Future<void> _update(
    _OwnedFloatingWindow owned,
    Map<String, Object?> request,
  ) async {
    final patch = FloatingWindowOptions.fromMap(
      ((request['options'] as Map?) ?? {}).cast<String, Object?>(),
    );
    final rawState = request['state'];
    if (rawState != null && rawState is! Map) {
      throw ArgumentError('Window state must be an object');
    }
    final state = rawState == null
        ? null
        : {...owned.state, ...Map<String, Object?>.from(rawState as Map)};
    await owned.window
        .update(patch, payload: state == null ? null : {'state': state})
        .timeout(_windowRequestTimeout);
    owned.options = owned.options.merge(patch);
    if (state != null) owned.state = state;
  }

  /// Closes the native surface before releasing its plugin-local identity.
  static Future<void> _close(String key, _OwnedFloatingWindow owned) async {
    owned.visible = false;
    final stopwatch = Stopwatch()..start();
    final identity =
        'owner=${_owners[key]} id=${_ids[key]} nativeId=${owned.window.id}';
    _log('close.begin $identity');
    _discardRecording(owned);
    await owned.window.close().timeout(const Duration(seconds: 18));
    _remove(key);
    _log('close.done $identity elapsedMs=${stopwatch.elapsedMilliseconds}');
  }

  /// Validates a supplied capture interval without rounding or clamping it.
  static int? _duration(
    Map<String, Object?> request,
    String field,
    int min,
    int max,
  ) {
    final value = request[field];
    if (value == null) return null;
    if (value is! int || value < min || value > max) {
      throw ArgumentError('$field must be an integer between $min and $max');
    }
    return value;
  }

  /// Stops capture for a window without waiting on a permission dialog.
  static void _discardRecording(_OwnedFloatingWindow owned) {
    final capture = owned.recording;
    owned.recording = null;
    if (capture != null && identical(_activeRecording, capture)) {
      unawaited(capture.finish(discard: true));
    }
  }

  /// Removes registry entries and stops observers when no windows remain.
  static void _remove(String key) {
    final owned = _windows.remove(key);
    if (owned != null) _discardRecording(owned);
    _owners.remove(key);
    _ids.remove(key);
    if (_windows.isEmpty) {
      _audit?.cancel();
      _audit = null;
      _catalog?.cancel();
      _catalog = null;
    }
  }

  /// Snapshot only the authenticated owner's handles before asynchronous reads.
  static Map<String, _OwnedFloatingWindow> _owned(String owner) => {
    for (final entry in _windows.entries)
      if (_owners[entry.key] == owner) entry.key: entry.value,
  };

  /// Prune only inside the owner's mutation queue.
  static Future<void> _prune(String owner) async {
    final windows = _owned(owner);
    if (windows.isEmpty) return;
    final live = await FloatingWindows.liveIds().timeout(_windowRequestTimeout);
    for (final entry in windows.entries) {
      if (!live.contains(entry.value.window.id)) _remove(entry.key);
    }
  }

  /// Query Core and native liveness without holding a command queue.
  @visibleForTesting
  static Future<void> auditOwners(Future<Set<String>> enabledOwners) async {
    final snapshot = Map.of(_windows);
    final enabled = await enabledOwners.timeout(_windowRequestTimeout);
    final live = await FloatingWindows.liveIds().timeout(_windowRequestTimeout);
    await Future.wait([
      for (final entry in snapshot.entries)
        if (identical(_windows[entry.key], entry.value) &&
            (!live.contains(entry.value.window.id) ||
                !enabled.contains(_owners[entry.key])))
          _serialize(_owners[entry.key]!, () async {
            if (!identical(_windows[entry.key], entry.value)) return;
            if (live.contains(entry.value.window.id)) {
              await _close(entry.key, entry.value);
            } else {
              _remove(entry.key);
            }
          }),
    ]);
  }

  /// Releases windows belonging to disabled or uninstalled packages.
  static void _startAudit() {
    if (_audit != null) return;
    var running = false;

    /// Coalesce timer and catalog notifications into one outstanding audit.
    Future<void> reconcile() async {
      if (running || _windows.isEmpty) return;
      running = true;
      final serial = ++_serial;
      _log('audit=$serial begin', routine: true);
      try {
        await auditOwners(
          _clients.application
              .packageManager()
              .getEnabledToolPkgContainerRuntimes()
              .then(
                (plugins) =>
                    plugins.map((plugin) => plugin.packageName).toSet(),
              ),
        );
        _log('audit=$serial done', routine: true);
      } catch (error, stack) {
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: error,
            stack: stack,
            library: 'floating windows',
            context: ErrorDescription(
              'reconciling plugin windows audit=$serial',
            ),
          ),
        );
      } finally {
        running = false;
      }
    }

    _audit = Timer.periodic(const Duration(seconds: 5), (_) => reconcile());
    _catalog = ToolPkgCatalogChangeBus.listen(reconcile);
  }
}

/// Marks capture work that runs outside the window lifecycle queue.
class _CameraCaptureRequest {
  const _CameraCaptureRequest();
}
