// ignore_for_file: file_names

import 'dart:async';
import 'dart:collection';
import 'dart:convert';

import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../proxy/generated/CoreProxyModels.g.dart';

/// Uses the generated Core browser event directly in the Flutter browser UI.
typedef BrowserSessionEvent = RuntimeBrowserStreamEvent;

class _BrowserSurfaceInteraction {
  /// Creates one browser compositor interaction envelope.
  const _BrowserSurfaceInteraction({
    required this.sessionId,
    required this.payload,
  });

  final String sessionId;
  final Map<String, Object?> payload;
}

class BrowserSessions {
  /// Creates a Core-only browser session client.
  BrowserSessions({
    this.targetNodeId,
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
  }) : _clients = clients;

  final GeneratedCoreProxyClients _clients;
  final String? targetNodeId;
  late final String surfaceConsumerId =
      '${DateTime.now().microsecondsSinceEpoch}-${identityHashCode(this)}';
  StreamController<RuntimeBrowserCommand>? _interactionInput;
  final Queue<_BrowserSurfaceInteraction> _orderedInteractions =
      Queue<_BrowserSurfaceInteraction>();
  Timer? _motionTimer;
  final _pendingSurfaceFeedback =
      <(String, String), _BrowserSurfaceInteraction>{};
  bool _interactionDraining = false;

  GeneratedServicesRuntimeBrowserServiceCoreProxy get _browser =>
      _clients.servicesRuntimeBrowserService;

  /// Lists sessions owned by the runtime app browser host.
  Future<List<RuntimeBrowserSessionInfo>> listSessions() {
    return _browser.listBrowserSessions(targetNodeId: targetNodeId);
  }

  /// Creates a session in the runtime app browser host.
  Future<RuntimeBrowserSessionInfo> createSession({
    required String initialUrl,
    String? userAgent,
    Map<String, String> headers = const <String, String>{},
  }) {
    return _browser.createBrowserSession(
      targetNodeId: targetNodeId,
      initialUrl: initialUrl,
      userAgent: userAgent,
      headers: headers,
    );
  }

  /// Updates request metadata for one owner browser session.
  Future<RuntimeBrowserSessionInfo> updateSession({
    required String sessionId,
    required String? userAgent,
    Map<String, String> headers = const <String, String>{},
  }) {
    return _browser.updateBrowserSession(
      targetNodeId: targetNodeId,
      sessionId: sessionId,
      userAgent: userAgent,
      headers: headers,
    );
  }

  /// Reads a compositor attach descriptor from the real owner WebView.
  Future<RuntimeBrowserCommandResult> getSnapshot(
    String sessionId, {
    required Map<String, Object?> displayIntent,
  }) {
    return _submit(
      action: 'snapshot',
      sessionId: sessionId,
      payloadJson: jsonEncode(displayIntent),
    );
  }

  /// Watches semantic state and surface events for one browser session.
  Stream<BrowserSessionEvent> watchEvents(String sessionId) {
    return _browser.browserSessionEvents(
      sessionId: sessionId,
      consumerId: surfaceConsumerId,
      targetNodeId: targetNodeId,
    );
  }

  /// Activates one owner browser session.
  Future<RuntimeBrowserCommandResult> activate(String sessionId) {
    return _submit(action: 'select', sessionId: sessionId);
  }

  /// Navigates one owner browser session.
  Future<RuntimeBrowserCommandResult> navigate(String sessionId, String url) {
    return _submit(action: 'navigate', sessionId: sessionId, url: url);
  }

  /// Hands an explicit application link to the browser owner's operating system.
  Future<RuntimeBrowserCommandResult> openExternal(
    String sessionId,
    String url,
  ) => _submit(action: 'openExternal', sessionId: sessionId, url: url);

  /// Navigates one owner browser session backward.
  Future<RuntimeBrowserCommandResult> goBack(String sessionId) {
    return _submit(action: 'back', sessionId: sessionId);
  }

  /// Navigates one owner browser session forward.
  Future<RuntimeBrowserCommandResult> goForward(String sessionId) {
    return _submit(action: 'forward', sessionId: sessionId);
  }

  /// Reloads one owner browser session.
  Future<RuntimeBrowserCommandResult> reload(String sessionId) {
    return _submit(action: 'reload', sessionId: sessionId);
  }

  /// Stops one owner browser session load.
  Future<RuntimeBrowserCommandResult> stop(String sessionId) {
    return _submit(action: 'stop', sessionId: sessionId);
  }

  /// Sets the semantic zoom factor of one owner browser session.
  Future<RuntimeBrowserCommandResult> setZoomFactor(
    String sessionId,
    double zoomFactor,
  ) {
    return _submit(
      action: 'zoom',
      sessionId: sessionId,
      payloadJson: jsonEncode(<String, double>{'value': zoomFactor}),
    );
  }

  /// Sends one compositor surface interaction to the real owner WebView.
  Future<void> interact(String sessionId, Map<String, Object?> payload) {
    _enqueueInteraction(
      _BrowserSurfaceInteraction(sessionId: sessionId, payload: payload),
    );
    return Future<void>.value();
  }

  /// Evaluates a script in the real owner WebView session.
  Future<RuntimeBrowserCommandResult> evaluate(
    String sessionId,
    String script,
  ) {
    return _submit(action: 'evaluate', sessionId: sessionId, script: script);
  }

  /// Clears cookies owned by the runtime app WebView implementation.
  Future<RuntimeBrowserCommandResult> clearCookies(String sessionId) {
    return _submit(action: 'clearCookies', sessionId: sessionId);
  }

  /// Reads or controls authoritative downloads on the browser owner.
  Future<RuntimeBrowserCommandResult> downloads(
    String sessionId, {
    String operation = 'list',
    String? url,
  }) {
    return _submit(
      action: 'downloads',
      sessionId: sessionId,
      url: url,
      payloadJson: jsonEncode(<String, String>{'operation': operation}),
    );
  }

  /// Closes one owner browser session through Core.
  Future<void> close(String sessionId) {
    return _browser.closeBrowserSession(
      sessionId: sessionId,
      targetNodeId: targetNodeId,
    );
  }

  /// Submits a complete typed browser command through Core Link.
  Future<RuntimeBrowserCommandResult> _submit({
    required String action,
    String? sessionId,
    String? url,
    String? script,
    String payloadJson = '',
  }) async {
    final result = await _browser.submitBrowserCommand(
      targetNodeId: targetNodeId,
      command: RuntimeBrowserCommand(
        action: action,
        sessionId: sessionId,
        url: url,
        script: script,
        payloadJson: payloadJson,
        userAgent: null,
        headers: const <String, String>{},
      ),
    );
    if (!result.success) {
      throw StateError(
        'Browser command "$action" failed (session: $sessionId): '
        '${result.error}',
      );
    }
    return result;
  }

  /// Opens the generated reverse stream for compositor interactions.
  StreamController<RuntimeBrowserCommand> _interactionStream() {
    final current = _interactionInput;
    if (current != null) {
      return current;
    }
    final input = StreamController<RuntimeBrowserCommand>(
      onListen: () => scheduleMicrotask(_scheduleInteractionDrain),
      onResume: _scheduleInteractionDrain,
    );
    _interactionInput = input;
    unawaited(_runInteractionStream(input));
    return input;
  }

  /// Retires failed input without replaying gestures or credits on a new stream.
  Future<void> _runInteractionStream(
    StreamController<RuntimeBrowserCommand> input,
  ) async {
    try {
      await _browser.submitBrowserInteractions(
        commands: input.stream,
        targetNodeId: targetNodeId,
      );
    } catch (error, stack) {
      ClientLogger.w(
        'Browser interaction stream failed for node $targetNodeId',
        tag: 'BrowserSessions',
        error: error,
        stackTrace: stack,
      );
    } finally {
      _interactionInput = null;
      _motionTimer?.cancel();
      _motionTimer = null;
      _orderedInteractions.clear();
      _pendingSurfaceFeedback.clear();
      unawaited(input.close());
    }
  }

  /// Coalesces motion for one short input interval, flushing transitions immediately.
  void _enqueueInteraction(_BrowserSurfaceInteraction interaction) {
    final payload = interaction.payload;
    final type = payload['type'];
    if (type == 'surfaceFeedback') {
      _pendingSurfaceFeedback[(
            interaction.sessionId,
            payload['viewerId'] as String,
          )] =
          interaction;
    } else if (type == 'scroll' || _isPointerMoveInteraction(interaction)) {
      _enqueueMotion(interaction);
      _motionTimer ??= Timer(
        const Duration(milliseconds: 8),
        _scheduleInteractionDrain,
      );
      return;
    } else {
      if (type == 'surfaceStop') {
        _pendingSurfaceFeedback.remove((
          interaction.sessionId,
          payload['viewerId'] as String,
        ));
      }
      _orderedInteractions.add(interaction);
    }
    _scheduleInteractionDrain();
  }

  /// Combines only adjacent events from the same session and pointer or scroll direction.
  void _enqueueMotion(_BrowserSurfaceInteraction next) {
    final last = _orderedInteractions.lastOrNull;
    final payload = next.payload;
    if (last != null && last.sessionId == next.sessionId) {
      final previous = last.payload;
      if (_isPointerMoveInteraction(next) &&
          _isPointerMoveInteraction(last) &&
          previous['pointer'] == payload['pointer']) {
        _orderedInteractions.removeLast();
      } else if (previous['type'] == 'scroll' && payload['type'] == 'scroll') {
        final dx = payload['dx'] as num, dy = payload['dy'] as num;
        final lastX = previous['dx'] as num, lastY = previous['dy'] as num;
        if (dx.sign == lastX.sign && dy.sign == lastY.sign) {
          _orderedInteractions.removeLast();
          next = _BrowserSurfaceInteraction(
            sessionId: next.sessionId,
            payload: {'type': 'scroll', 'dx': lastX + dx, 'dy': lastY + dy},
          );
        }
      }
    }
    _orderedInteractions.add(next);
  }

  /// Schedules the browser interaction drain.
  void _scheduleInteractionDrain() {
    _motionTimer?.cancel();
    _motionTimer = null;
    if (_interactionDraining || (_interactionInput?.isPaused ?? false)) {
      return;
    }
    _interactionDraining = true;
    unawaited(_drainInteractions());
  }

  /// Drains browser interactions through the generated reverse stream.
  Future<void> _drainInteractions() async {
    try {
      while (_hasQueuedInteractions) {
        if (_interactionStream().isPaused) return;
        final interaction = _takeInteraction();
        if (interaction == null) {
          return;
        }
        await _sendInteraction(interaction);
      }
    } finally {
      _interactionDraining = false;
      if (_hasQueuedInteractions && !(_interactionInput?.isPaused ?? false)) {
        _scheduleInteractionDrain();
      }
    }
  }

  /// Sends one browser interaction through the generated reverse stream.
  Future<void> _sendInteraction(_BrowserSurfaceInteraction interaction) async {
    final input = _interactionStream();
    input.add(
      RuntimeBrowserCommand(
        action: 'interact',
        sessionId: interaction.sessionId,
        url: null,
        script: null,
        payloadJson: jsonEncode(interaction.payload),
        userAgent: null,
        headers: const <String, String>{},
      ),
    );
    await Future<void>.value();
  }

  /// Returns whether any browser interaction is waiting to be sent.
  bool get _hasQueuedInteractions =>
      _orderedInteractions.isNotEmpty || _pendingSurfaceFeedback.isNotEmpty;

  /// Returns decode credits before queued motion can stall the next frame.
  _BrowserSurfaceInteraction? _takeInteraction() {
    if (_pendingSurfaceFeedback.isNotEmpty) {
      return _pendingSurfaceFeedback.remove(_pendingSurfaceFeedback.keys.first);
    }
    return _orderedInteractions.isEmpty
        ? null
        : _orderedInteractions.removeFirst();
  }

  /// Returns whether one browser interaction is a pointer move.
  bool _isPointerMoveInteraction(_BrowserSurfaceInteraction interaction) {
    final payload = interaction.payload;
    return payload['type'] == 'pointer' && payload['eventType'] == 'move';
  }
}
