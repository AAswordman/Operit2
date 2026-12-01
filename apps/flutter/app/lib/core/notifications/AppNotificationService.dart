// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../../l10n/generated/app_localizations.dart';
import '../../data/preferences/UserPreferencesManager.dart';
import '../bridge/ProxyCoreRuntimeBridge.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';
import '../proxy/generated/CoreProxyModels.g.dart';

/// Delivers application events through the active system-notification host.
class AppNotificationService with WidgetsBindingObserver {
  /// Creates notification delivery over the selected runtime clients.
  AppNotificationService({GeneratedCoreProxyClients? clients})
    : _clients =
          clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  /// Returns the process-wide application notification service.
  static final AppNotificationService instance = AppNotificationService();

  static const String _logTag = 'AppNotification';
  static const MethodChannel _runtimeChannel = MethodChannel('operit/runtime');
  final GeneratedCoreProxyClients _clients;

  StreamSubscription<RuntimeHostInteractionRequest>? _subscription;
  bool _isForeground = true;
  final _activeRequests = <String>{};
  int _generation = 0;

  /// Starts lifecycle tracking and application-notification event delivery.
  void initialize() {
    if (_subscription != null) {
      return;
    }
    _isForeground =
        WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    _subscription = _clients.servicesRuntimeHostInteractionService
        .ownerHostInteractionEvents(
          kinds: <RuntimeHostInteractionKind>[
            RuntimeHostInteractionKind.appNotification,
          ],
        )
        .listen(
          (event) => unawaited(_handleRequest(event)),
          onError: (Object error, StackTrace stackTrace) {
            ClientLogger.e(
              'application notification event stream failed',
              tag: _logTag,
              error: error,
              stackTrace: stackTrace,
            );
          },
        );
    ClientLogger.i('application notification service started', tag: _logTag);
  }

  /// Updates foreground state used to decide whether system notification is needed.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _isForeground = state == AppLifecycleState.resumed;
  }

  /// Routes one notification-related owner-host request.
  Future<void> _handleRequest(RuntimeHostInteractionRequest request) async {
    switch (request.kind) {
      case RuntimeHostInteractionKind.appNotification:
        await _handleAppNotification(request);
      case RuntimeHostInteractionKind.browserAutomation:
      case RuntimeHostInteractionKind.browserSession:
      case RuntimeHostInteractionKind.webVisit:
      case RuntimeHostInteractionKind.composeWebViewController:
      case RuntimeHostInteractionKind.composeFilePicker:
      case RuntimeHostInteractionKind.composeFileSave:
      case RuntimeHostInteractionKind.systemCaptureScreenshot:
      case RuntimeHostInteractionKind.systemLanguageCode:
      case RuntimeHostInteractionKind.systemRecognizeText:
      case RuntimeHostInteractionKind.systemOperation:
      case RuntimeHostInteractionKind.systemVideoRead:
      case RuntimeHostInteractionKind.fileOpen:
      case RuntimeHostInteractionKind.fileShare:
      case RuntimeHostInteractionKind.audioPlay:
      case RuntimeHostInteractionKind.musicPlayback:
      case RuntimeHostInteractionKind.bluetooth:
      case RuntimeHostInteractionKind.ttsSynthesis:
      case RuntimeHostInteractionKind.ttsPlayback:
      case RuntimeHostInteractionKind.localInference:
        throw StateError(
          'unexpected application notification kind: ${request.kind.name}',
        );
    }
  }

  /// Delivers one non-blocking application notification and acknowledges its event.
  Future<void> _handleAppNotification(
    RuntimeHostInteractionRequest request,
  ) async {
    if (!_activeRequests.add(request.requestId)) return;
    final generation = _generation;
    try {
      final payload = request.appNotification;
      if (payload == null) {
        throw StateError('application notification payload is missing');
      }
      // Core sends a neutral title; the localized status suffix is added here.
      final title = payload.notificationType == 'ai_message_completed'
          ? '${payload.title} · ${_localizations().completed}'
          : payload.title;
      await _sendWhenBackground(title, payload.message, chatId: payload.chatId);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'application notification delivery failed requestId=${request.requestId}',
        tag: _logTag,
        error: error,
        stackTrace: stackTrace,
      );
    } finally {
      if (generation == _generation) await _acknowledge(request.requestId);
      _activeRequests.remove(request.requestId);
    }
  }

  /// Releases event delivery and lifecycle tracking when the service is stopped.
  Future<void> dispose() async {
    _generation++;
    WidgetsBinding.instance.removeObserver(this);
    await _subscription?.cancel();
    _subscription = null;
  }

  /// Resubscribes identity-scoped event delivery after an identity switch.
  Future<void> rebindIdentity() async {
    await dispose();
    initialize();
  }

  /// Resolves notification wording against the selected application language.
  AppLocalizations _localizations() =>
      lookupAppLocalizations(UserPreferencesManager.resolvedAppLocale);

  /// Sends one system notification only while this application is not foregrounded.
  Future<void> _sendWhenBackground(
    String title,
    String message, {
    required String? chatId,
  }) async {
    if (await _isApplicationForeground()) {
      ClientLogger.v(
        'notification suppressed applicationForeground=true',
        tag: _logTag,
        verboseLevel: VerboseLevel.level5,
      );
      return;
    }
    if (!kIsWeb && defaultTargetPlatform == TargetPlatform.macOS) {
      final snapshot = await _runtimeChannel.invokeMapMethod<String, Object?>(
        'hostOnboardingPermissionSnapshot',
        <String, Object?>{'hostId': 'macos'},
      );
      final permission = snapshot?['macos.notifications'];
      if (permission is! Map || permission['status'] is! String) {
        throw StateError('macOS notification permission snapshot is missing');
      }
      if (permission['status'] != 'Satisfied') {
        ClientLogger.i(
          'notification suppressed permission=${permission['status']}',
          tag: _logTag,
        );
        return;
      }
    }
    await _clients.servicesRuntimeHostInteractionService.sendSystemNotification(
      title: title,
      message: message,
      chatId: chatId,
    );
  }

  /// Returns whether the application currently owns the user's foreground window.
  Future<bool> _isApplicationForeground() async {
    if (!kIsWeb && defaultTargetPlatform == TargetPlatform.windows) {
      final isForeground = await _runtimeChannel.invokeMethod<bool>(
        'applicationIsForeground',
      );
      if (isForeground == null) {
        throw StateError('application foreground response is missing');
      }
      return isForeground;
    }
    return _isForeground;
  }

  /// Removes one consumed non-blocking application notification event.
  Future<void> _acknowledge(String requestId) async {
    try {
      await _clients.servicesRuntimeHostInteractionService
          .acknowledgeOwnerHostInteraction(requestId: requestId);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'application notification acknowledgement failed requestId=$requestId',
        tag: _logTag,
        error: error,
        stackTrace: stackTrace,
      );
    }
  }
}
